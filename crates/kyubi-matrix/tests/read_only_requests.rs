// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of the shell around a read-only room (component 102;
//! [verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)),
//! which no proof sees: what a started actor asks of the homeserver when the
//! window sends it a command in a room, or as an account, that only reads.
//!
//! It is written from
//! [D350](../../../docs/architecture.md#decision-records) alone. [`deed`]
//! names every command of the window in a `match` with no wildcard, and
//! [`Held`], [`Free`] and [`Soft`] name what the commands do that changes
//! something at the homeserver. A command added later does not compile until
//! somebody says which deed it is, and a deed not until somebody says how it
//! is driven. What counts is the requests the mock homeserver recorded, not
//! what the actor answered. Each deed is also driven where nothing is
//! read-only, and has to arrive there, so a command that never sends
//! anything proves nothing.

use std::collections::{BTreeMap, BTreeSet};

use kyubi_core::account_edit::{DEACTIVATE_WORD, DeedOutcome, DeedStage};
use kyubi_core::attachment::NameMode;
use kyubi_core::history_share::ShareYes;
use kyubi_core::layout::AcctRef;
use kyubi_core::membership::JoinRule;
use kyubi_core::moderation::{Act as PeopleAct, History};
use kyubi_core::room_list::{ParentAsk, space_add_permit, space_edit_permit};
use kyubi_core::send::{
    FocusFacts, PanelContext, ReceiptKind, ReceiptPermit, ReceiptWatch, TypingStop, receipt_permit,
};
use kyubi_core::several_rooms::{Edited, Row, Setting, Subject as Ticked, Value as NewValue, plan};
use kyubi_core::space::{BrowserContext, hierarchy_permit};
use kyubi_matrix::account::actor::{AccountHandle as _, Command, StickerSend};
use kyubi_matrix::account::attachments::{
    Attachment, AttachmentSend, Item, Reviewed, ReviewedFile,
};
use kyubi_matrix::account::bots::BotCommandSend;
use kyubi_matrix::account::broadcast::{BroadcastCommand, BroadcastSend};
use kyubi_matrix::account::crypto::{
    CryptoError, FlowKey, InviteKey, Invitee, OtherUser, VerificationStep,
};
use kyubi_matrix::account::deed::{DeedAsk, DeedMove, deed_line};
use kyubi_matrix::account::deleting::{self, Which};
use kyubi_matrix::account::device::{RemoveNameCommand, RenameCommand, name_dialog};
use kyubi_matrix::account::devices::DevicesCommand;
use kyubi_matrix::account::drafts::DraftCommand;
use kyubi_matrix::account::edits::{Change, ChangeMessage, Place};
use kyubi_matrix::account::exposure::ExposureCommand;
use kyubi_matrix::account::focused::FocusCommand;
use kyubi_matrix::account::history_share::HistoryCommand as ShareCommand;
use kyubi_matrix::account::identities::IdentityCommand;
use kyubi_matrix::account::identity_reset::ResetMove;
use kyubi_matrix::account::image_packs::{PackImage, Stated};
use kyubi_matrix::account::knocking::{self, KnockCommand};
use kyubi_matrix::account::links::LinkCommand;
use kyubi_matrix::account::mark_read::{MarkRead, ReadRoom};
use kyubi_matrix::account::members::MembersCommand;
use kyubi_matrix::account::membership::{ChangeMembership, MembershipAsk};
use kyubi_matrix::account::message_acts::{MessagesAct, MessagesCommand};
use kyubi_matrix::account::moderation::{Answer, Batch, ModerationCommand, Pair, stopper};
use kyubi_matrix::account::new_room::{CreateRoom, Encrypts, NewRoomKind};
use kyubi_matrix::account::own_member::OwnChange;
use kyubi_matrix::account::person::PersonCommand;
use kyubi_matrix::account::pins::PinCommand;
use kyubi_matrix::account::poll_start::AnswerRef;
use kyubi_matrix::account::polls::{NewPollKind, PollCommand, PollNames};
use kyubi_matrix::account::previews::PreviewKey;
use kyubi_matrix::account::quiet::QuietCommand;
use kyubi_matrix::account::read_only::HeldBack;
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::reporting::{ReportCommand, Subject};
use kyubi_matrix::account::room_admin::{
    EditAnswer, LevelChange, LevelName, RoomChange, RoomEdit, ServersEdit,
};
use kyubi_matrix::account::room_info::RoomInfoCommand;
use kyubi_matrix::account::room_preview::{PreviewCommand, PreviewOf};
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::saved::SavedCommand;
use kyubi_matrix::account::search::SearchCommand;
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::several_rooms::{LineAnswer, Names, RoomRun};
use kyubi_matrix::account::space_edits::SpaceEdit;
use kyubi_matrix::account::spaces::SpaceTarget;
use kyubi_matrix::account::threads::{ThreadCommand, ThreadError, ThreadKey};
use kyubi_matrix::account::unread::UnreadCommand;
use kyubi_media::Prepared;
use matrix_sdk::ruma::{OwnedUserId, UserId};
use matrix_sdk_base::crypto::vodozemac::sas::Sas;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::read_only_rig::{
    ATTIC, BEN, BOT_COMMAND, CAROL, CAROLS, CHILD, DAN, DIRECT, EVE, FAY, Got, INVITED, KNOCKED,
    LEAVING, ME, NEW, OPEN, QUIET, ReadOnlyIs, Rig, SHELF, UNWANTED, WELCOME, id,
};

/// What D350 says is refused where an account only reads: "messages,
/// replies, reactions, attachments, polls and votes, pins, invitations,
/// changes to a space's list of rooms, and making a room or a direct chat",
/// and, from "A room the user keeps read-only" in the record of acting on
/// people, "every act and every edit there".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Held {
    Text,
    Attachment,
    Sticker,
    /// A command to a bot (D920).
    BotCommand,
    Reply,
    ThreadReply,
    ToSeveral,
    Edit,
    Deletion,
    /// Several messages deleted together (D468).
    DeleteSeveral,
    SendAgain,
    Reaction,
    ReactToSeveral,
    PollStart,
    Vote,
    PollEnd,
    Pin,
    Unpin,
    Invite,
    InviteAgain,
    InviteUnshared,
    /// Older messages' keys given to somebody in the room.
    ShareHistory,
    ListInSpace,
    ActOnPeople,
    /// A change from the page that changes several rooms (D1020).
    ChangeSeveralRooms,
    /// The name the account is shown with in one room (D469).
    ShowOwnAs,
    ChangeRoom,
    /// The room's encrypted state for those who lack its key (D1094).
    SendStateAgain,
    NewRoom,
    NewChat,
    ChatByLink,
}

impl Held {
    fn next(self) -> Option<Self> {
        Some(match self {
            Self::Text => Self::Attachment,
            Self::Attachment => Self::Sticker,
            Self::Sticker => Self::BotCommand,
            Self::BotCommand => Self::Reply,
            Self::Reply => Self::ThreadReply,
            Self::ThreadReply => Self::ToSeveral,
            Self::ToSeveral => Self::Edit,
            Self::Edit => Self::Deletion,
            Self::Deletion => Self::DeleteSeveral,
            Self::DeleteSeveral => Self::SendAgain,
            Self::SendAgain => Self::Reaction,
            Self::Reaction => Self::ReactToSeveral,
            Self::ReactToSeveral => Self::PollStart,
            Self::PollStart => Self::Vote,
            Self::Vote => Self::PollEnd,
            Self::PollEnd => Self::Pin,
            Self::Pin => Self::Unpin,
            Self::Unpin => Self::Invite,
            Self::Invite => Self::InviteAgain,
            Self::InviteAgain => Self::InviteUnshared,
            Self::InviteUnshared => Self::ShareHistory,
            Self::ShareHistory => Self::ListInSpace,
            Self::ListInSpace => Self::ActOnPeople,
            Self::ActOnPeople => Self::ChangeSeveralRooms,
            Self::ChangeSeveralRooms => Self::ShowOwnAs,
            Self::ShowOwnAs => Self::ChangeRoom,
            Self::ChangeRoom => Self::SendStateAgain,
            Self::SendStateAgain => Self::NewRoom,
            Self::NewRoom => Self::NewChat,
            Self::NewChat => Self::ChatByLink,
            Self::ChatByLink => return None,
        })
    }

    fn all() -> impl Iterator<Item = Self> {
        std::iter::successors(Some(Self::Text), |held| held.next())
    }

    /// Whether these rooms have what it would send: no keys of older messages
    /// and no encrypted state are in them. `history_share_tests` and
    /// `resend_state` have them go out.
    fn has_something_to_send(self) -> bool {
        !matches!(self, Self::ShareHistory | Self::SendStateAgain)
    }

    /// Whether it makes a room, so that no room's setting is read for it but
    /// the account's.
    fn makes_a_room(self) -> bool {
        matches!(self, Self::NewRoom | Self::NewChat | Self::ChatByLink)
    }
}

/// What D350 says stays possible there: "Joining and leaving ...;
/// reporting ...; verifying a device or a person, and everything the
/// encryption needs ...; and naming the account's devices". Following a
/// thread and signing out are the account's own affairs, which no member
/// sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Free {
    Join,
    Accept,
    Decline,
    Withdraw,
    JoinChild,
    JoinByLink,
    /// The same as one of several (`/join`).
    JoinByAddress,
    JoinPreviewed,
    /// A room the account was in before.
    JoinAgain,
    AskToJoin,
    Leave,
    LeaveSpace,
    Report,
    ReportSeveral,
    AskToVerify,
    AskMemberToVerify,
    AskOwnDevices,
    AcceptAsk,
    StartEmoji,
    AcceptEmoji,
    ConfirmEmoji,
    CancelAsk,
    SetUpRecovery,
    NewRecoveryKey,
    UseRecoveryKey,
    ResetIdentity,
    RenameDevice,
    UnnameDevice,
    /// Another device of the account's.
    SignOutDevice,
    FollowThread,
    /// The order of the account's spaces, in its own account data.
    ArrangeRail,
    /// The account's own profile loses its time zone (D591).
    ClearTimeZone,
    Deactivate,
    SignOut,
}

impl Free {
    fn next(self) -> Option<Self> {
        Some(match self {
            Self::Join => Self::Accept,
            Self::Accept => Self::Decline,
            Self::Decline => Self::Withdraw,
            Self::Withdraw => Self::JoinChild,
            Self::JoinChild => Self::JoinByLink,
            Self::JoinByLink => Self::JoinByAddress,
            Self::JoinByAddress => Self::JoinPreviewed,
            Self::JoinPreviewed => Self::JoinAgain,
            Self::JoinAgain => Self::AskToJoin,
            Self::AskToJoin => Self::Leave,
            Self::Leave => Self::LeaveSpace,
            Self::LeaveSpace => Self::Report,
            Self::Report => Self::ReportSeveral,
            Self::ReportSeveral => Self::AskToVerify,
            Self::AskToVerify => Self::AskMemberToVerify,
            Self::AskMemberToVerify => Self::AskOwnDevices,
            Self::AskOwnDevices => Self::AcceptAsk,
            Self::AcceptAsk => Self::StartEmoji,
            Self::StartEmoji => Self::AcceptEmoji,
            Self::AcceptEmoji => Self::ConfirmEmoji,
            Self::ConfirmEmoji => Self::CancelAsk,
            Self::CancelAsk => Self::SetUpRecovery,
            Self::SetUpRecovery => Self::NewRecoveryKey,
            Self::NewRecoveryKey => Self::UseRecoveryKey,
            Self::UseRecoveryKey => Self::ResetIdentity,
            Self::ResetIdentity => Self::RenameDevice,
            Self::RenameDevice => Self::UnnameDevice,
            Self::UnnameDevice => Self::SignOutDevice,
            Self::SignOutDevice => Self::FollowThread,
            Self::FollowThread => Self::ArrangeRail,
            Self::ArrangeRail => Self::ClearTimeZone,
            Self::ClearTimeZone => Self::Deactivate,
            Self::Deactivate => Self::SignOut,
            Self::SignOut => return None,
        })
    }

    fn all() -> impl Iterator<Item = Self> {
        std::iter::successors(Some(Self::Join), |free| free.next())
    }
}

/// What D350 says goes out so that no member sees it, or not at all: "A
/// typing notice is not sent, and a read receipt goes out private".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Soft {
    /// The automatic read receipt and typing notice of a panel, and the end
    /// of a notice.
    Automatic,
    ThreadRead,
    MarkRead,
}

/// What a command of the window changes at the homeserver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Deed {
    Held(Held),
    Free(Free),
    Soft(Soft),
}

/// What `command` changes at the homeserver; `None` where it changes
/// nothing there: it opens, reads or loads, or what it changes stays on this
/// machine.
fn deed(command: &Command) -> Option<Deed> {
    use Deed::{Free as F, Held as H, Soft as S};
    Some(match command {
        Command::SendText { .. } => H(Held::Text),
        Command::SendAttachment { .. } => H(Held::Attachment),
        Command::SendSticker(_) => H(Held::Sticker),
        Command::SendToBot(_) => H(Held::BotCommand),
        Command::SendReply { .. } => H(Held::Reply),
        Command::React { .. } => H(Held::Reaction),
        Command::Messages(MessagesCommand { act, .. }) => match act {
            MessagesAct::React { .. } => H(Held::ReactToSeveral),
            MessagesAct::Report { .. } => F(Free::ReportSeveral),
        },
        Command::ChangeMessage(ChangeMessage { change, .. }) => match change {
            Change::Edit { .. } => H(Held::Edit),
            Change::Delete { unsent: false, .. } => H(Held::Deletion),
            Change::SendAgain { .. } => H(Held::SendAgain),
            // It was never sent, and now it never is.
            Change::Delete { unsent: true, .. } | Change::GiveUp { .. } => return None,
        },
        Command::Broadcast(command) => match command {
            BroadcastCommand::Send(_) => H(Held::ToSeveral),
            BroadcastCommand::Rooms { .. }
            | BroadcastCommand::Quiet { .. }
            | BroadcastCommand::Carry { .. } => return None,
        },
        Command::Polls(command) => match command {
            PollCommand::Create { .. } => H(Held::PollStart),
            PollCommand::Respond { .. } => H(Held::Vote),
            PollCommand::End { .. } => H(Held::PollEnd),
            PollCommand::Room { .. } => return None,
        },
        Command::Threads(command) => match command {
            ThreadCommand::Send { .. } => H(Held::ThreadReply),
            ThreadCommand::MarkRead { .. } => S(Soft::ThreadRead),
            ThreadCommand::SetSubscription { .. } => F(Free::FollowThread),
            ThreadCommand::HideThreaded { .. }
            | ThreadCommand::RoomActive { .. }
            | ThreadCommand::Open { .. }
            | ThreadCommand::Close { .. }
            | ThreadCommand::Page { .. }
            | ThreadCommand::OpenList { .. }
            | ThreadCommand::Paginate { .. }
            | ThreadCommand::CloseList { .. }
            | ThreadCommand::Resolve { .. }
            | ThreadCommand::Find { .. } => return None,
        },
        Command::Pins(command) => match command {
            PinCommand::Pin { .. } => H(Held::Pin),
            PinCommand::Unpin { .. } => H(Held::Unpin),
            PinCommand::OpenList { .. }
            | PinCommand::CloseList { .. }
            | PinCommand::Locate { .. } => return None,
        },
        Command::Invite { .. } => H(Held::Invite),
        Command::RetryInvite { .. } => H(Held::InviteAgain),
        Command::InviteWithoutHistory { .. } => H(Held::InviteUnshared),
        Command::ShareHistory(command) => match command {
            ShareCommand::Share { .. } => H(Held::ShareHistory),
            // Taking an offer brings keys; the rest stays on this machine.
            ShareCommand::Take { .. }
            | ShareCommand::NotNow { .. }
            | ShareCommand::Visited { .. }
            | ShareCommand::Left { .. }
            | ShareCommand::AheadRooms { .. }
            | ShareCommand::KeepMissing { .. } => return None,
        },
        Command::EditSpaceChild { .. } => H(Held::ListInSpace),
        Command::Moderation(command) => match command {
            ModerationCommand::Act { .. } => H(Held::ActOnPeople),
            ModerationCommand::Edit { dry: false, .. } => H(Held::ChangeRoom),
            ModerationCommand::EditSeveral { .. } => H(Held::ChangeSeveralRooms),
            ModerationCommand::DeleteMessages { .. } => H(Held::DeleteSeveral),
            ModerationCommand::Own { .. } => H(Held::ShowOwnAs),
            ModerationCommand::ResendState { .. } => H(Held::SendStateAgain),
            ModerationCommand::Edit { dry: true, .. }
            | ModerationCommand::FindMessages { .. }
            | ModerationCommand::FollowSeveral { .. }
            | ModerationCommand::Person { .. }
            | ModerationCommand::Plan { .. }
            | ModerationCommand::Rights { .. }
            | ModerationCommand::Follow { .. }
            | ModerationCommand::Unfollow { .. } => return None,
        },
        Command::CreateRoom(_) => H(Held::NewRoom),
        Command::Members(command) => match command {
            MembersCommand::StartChat { .. } => H(Held::NewChat),
            MembersCommand::Open { .. }
            | MembersCommand::Refresh { .. }
            | MembersCommand::Close { .. }
            | MembersCommand::Mentionable { .. }
            | MembersCommand::Everybody { .. }
            | MembersCommand::OpenChat { .. } => return None,
        },
        Command::Links(command) => match command {
            // "A link to a room may join, and a link to a person may start a
            // chat", once the user was asked.
            LinkCommand::Open {
                href, confirmed: true, ..
            } => {
                if href.contains("/#/@") {
                    H(Held::ChatByLink)
                } else {
                    F(Free::JoinByLink)
                }
            }
            LinkCommand::Join { .. } => F(Free::JoinByAddress),
            LinkCommand::Open { confirmed: false, .. }
            | LinkCommand::Replied { .. }
            | LinkCommand::Answered { .. }
            | LinkCommand::Look { .. }
            | LinkCommand::Person { .. }
            | LinkCommand::Locate { .. }
            | LinkCommand::Permalink { .. } => return None,
        },
        Command::Join { .. } => F(Free::Join),
        Command::JoinChild { .. } => F(Free::JoinChild),
        Command::Rejoin { .. } => F(Free::JoinAgain),
        Command::Knock(KnockCommand::Ask { .. }) => F(Free::AskToJoin),
        Command::RoomPreview(PreviewCommand::Join { .. }) => F(Free::JoinPreviewed),
        Command::LeaveSpace { .. } => F(Free::LeaveSpace),
        Command::ChangeMembership(command) => F(match command.ask {
            MembershipAsk::Accept => Free::Accept,
            MembershipAsk::Decline => Free::Decline,
            MembershipAsk::Leave => Free::Leave,
            MembershipAsk::Withdraw => Free::Withdraw,
        }),
        Command::Report(_) => F(Free::Report),
        Command::RequestVerification { .. } => F(Free::AskToVerify),
        Command::RequestMemberVerification { .. } => F(Free::AskMemberToVerify),
        Command::RequestOwnVerification { .. } => F(Free::AskOwnDevices),
        Command::AcceptVerification { .. } => F(Free::AcceptAsk),
        Command::StartSas { .. } => F(Free::StartEmoji),
        Command::AcceptSas { .. } => F(Free::AcceptEmoji),
        Command::ConfirmSas { .. } => F(Free::ConfirmEmoji),
        Command::CancelVerification { .. } => F(Free::CancelAsk),
        Command::EnableRecovery { .. } => F(Free::SetUpRecovery),
        Command::RenewRecoveryKey { .. } => F(Free::NewRecoveryKey),
        Command::Recover { .. } => F(Free::UseRecoveryKey),
        Command::ResetIdentity { .. } => F(Free::ResetIdentity),
        Command::RenameDevice(_) => F(Free::RenameDevice),
        Command::RemoveDeviceName(_) => F(Free::UnnameDevice),
        Command::Deed(command) => F(match command.ask {
            DeedAsk::SignOut { .. } => Free::SignOutDevice,
            DeedAsk::Deactivate => Free::Deactivate,
        }),
        Command::ArrangeSpace { .. } => F(Free::ArrangeRail),
        Command::Exposure(ExposureCommand::ClearTimeZone { .. }) => F(Free::ClearTimeZone),
        Command::SignOut { .. } => F(Free::SignOut),
        Command::Receipts(ReceiptCommand::Permitted(_) | ReceiptCommand::StopTyping(_)) => {
            S(Soft::Automatic)
        }
        Command::MarkRead(_) => S(Soft::MarkRead),
        // It opens, reads or loads.
        Command::OpenTimeline { .. }
        | Command::CloseTimeline { .. }
        | Command::FetchTimelines
        | Command::Paginate { .. }
        | Command::FetchSentEvent { .. }
        | Command::LookForKey { .. }
        | Command::LookFurther(_)
        | Command::Reach(_)
        | Command::PlayAttachment { .. }
        | Command::PlayImage { .. }
        | Command::PlayFile { .. }
        | Command::DrawCode { .. }
        | Command::ViewDrawing { .. }
        | Command::PreviewTexts { .. }
        | Command::ViewText { .. }
        | Command::LookAtFiles { .. }
        | Command::LocateFile { .. }
        | Command::Quotes(_)
        | Command::OlderPhotos(_)
        | Command::History(_)
        | Command::LoadBotCommands { .. }
        | Command::HeldImagePacks { .. }
        | Command::Devices(DevicesCommand::List { .. } | DevicesCommand::Marks { .. } | DevicesCommand::Page { .. })
        | Command::Exposure(ExposureCommand::Read { .. } | ExposureCommand::Check { .. })
        | Command::Knock(KnockCommand::Look { .. })
        | Command::RoomPreview(
            PreviewCommand::Open { .. }
            | PreviewCommand::Show { .. }
            | PreviewCommand::Ask { .. }
            | PreviewCommand::Close { .. },
        )
        | Command::CollectNetworkMap { .. }
        | Command::LeaveNetworkMap
        | Command::WatchNetworkPulses { .. }
        | Command::WatchNetworkChanges { .. }
        | Command::FetchMembers(_)
        | Command::LoadAvatars { .. }
        | Command::LoadPreviews { .. }
        | Command::LoadImagePacks { .. }
        | Command::FetchFile { .. }
        | Command::ViewImage { .. }
        | Command::BrowseTab { .. }
        | Command::IdentityStatus { .. }
        | Command::RefreshServerFacts { .. }
        | Command::WatchRoomFacts { .. }
        | Command::UnwatchRoomFacts { .. }
        | Command::OpenHierarchy { .. }
        | Command::PageHierarchy { .. }
        | Command::PreviewChild { .. }
        | Command::PrepareLeave { .. }
        | Command::CancelLeave { .. }
        | Command::CloseHierarchy { .. }
        | Command::JoinedRooms { .. }
        | Command::SpaceEditor { .. }
        | Command::SpaceParentEditor { .. }
        | Command::ReadInvitation { .. }
        | Command::ReadKeyLoss { .. }
        | Command::Focus(
            FocusCommand::Open { .. } | FocusCommand::Close { .. } | FocusCommand::Paginate { .. },
        )
        | Command::RoomInfo(RoomInfoCommand::Open { .. } | RoomInfoCommand::Close { .. })
        | Command::Person(
            PersonCommand::Open { .. }
            | PersonCommand::Ask { .. }
            | PersonCommand::Close { .. }
            | PersonCommand::Look { .. }
            | PersonCommand::LookAsk { .. }
            | PersonCommand::EndLook { .. }
            // Whom the account trusts is kept on this machine.
            | PersonCommand::Block { .. }
            | PersonCommand::BlockTurn { .. }
            | PersonCommand::EndBlock { .. },
        )
        | Command::Search(
            SearchCommand::Open { .. }
            | SearchCommand::Query { .. }
            | SearchCommand::Older { .. }
            | SearchCommand::Locate { .. }
            | SearchCommand::Close { .. },
        )
        | Command::Unread(UnreadCommand::Receipt { .. } | UnreadCommand::Place { .. })
        // It runs a module's own services, which get the account's client.
        // No module had one on 2026-12-23. One that writes in a room passes
        // no gate, and has to be driven here.
        | Command::StartServices { .. }
        | Command::StopServices { .. }
        // It asks the account's own Tor helper.
        | Command::TorCircuits { .. }
        // What it changes stays on this machine.
        | Command::PrepareAttachment { .. }
        | Command::SameFile(_)
        | Command::DiscardAttachment { .. }
        | Command::RefreshRoomSettings
        | Command::WatchSpaceSetting { .. }
        | Command::PinSpace { .. }
        | Command::RestoreRoomSetting { .. }
        | Command::TypeRoomSettings { .. }
        | Command::ReloadRoomSettings
        | Command::Identities(
            IdentityCommand::Settle { .. }
            | IdentityCommand::Block { .. }
            | IdentityCommand::BlockPerson { .. }
            | IdentityCommand::NoteOwn { .. },
        )
        | Command::PutOutSeen(_)
        | Command::DeletionsSeen(_)
        | Command::LookAtReactionUses
        | Command::CountWaiting { .. }
        | Command::ChangeRoomSettings { .. }
        | Command::ResetRoomSettings { .. }
        | Command::ReportRoomSettings { .. }
        | Command::DiscardRoomSettings { .. }
        // A mute is one of them; the other two read.
        | Command::Quiet(
            QuietCommand::Mute { .. } | QuietCommand::Message { .. } | QuietCommand::Room { .. },
        )
        | Command::Drafts(
            DraftCommand::Load { .. }
            | DraftCommand::Store { .. }
            | DraftCommand::Settle { .. }
            | DraftCommand::FindReply { .. },
        )
        | Command::Saved(SavedCommand::Name { .. } | SavedCommand::Find { .. })
        | Command::Shutdown
        | Command::Stop { .. }
        | Command::Wake => return None,
    })
}

/// What a command was answered with: nothing, or the text of its error.
type Told = Result<(), String>;

fn told<T, E: std::fmt::Display>(answer: Result<T, E>) -> Told {
    answer.map(|_done| ()).map_err(|error| error.to_string())
}

/// Sends the actor a command that answers on `$done`, and gives the answer.
/// The command has to be the deed the test says it is.
macro_rules! ask {
    ($rig:expr, $deed:expr, |$done:ident| $command:expr) => {{
        let ($done, answer) = oneshot::channel();
        let command = $command;
        assert_eq!(deed(&command), Some($deed), "the command is this deed");
        $rig.command(command);
        $rig.answer(answer).await
    }};
}

fn user(id: &str) -> OwnedUserId {
    UserId::parse(id).expect("a user ID")
}

/// What failed in a room while the account could still write there.
#[derive(Clone, Copy)]
struct Failed {
    message: u64,
    invites: [InviteKey; 2],
}

/// Has the homeserver refuse a message and two invitations in `room`, all
/// sent while nothing was read-only.
#[expect(clippy::panic, reason = "an invitation that went out fails the test")]
async fn fail_in(rig: &mut Rig, room: &str) -> Failed {
    let refused = vec![("/send/", 403), ("/invite", 403)];
    *rig.home.refuses.lock().expect("lock") = refused;
    let key = rig.room(room);
    let send_as = SendAs::new(rig.handle.acct());
    let sent = ask!(rig, Deed::Held(Held::Text), |done| Command::SendText {
        send_as,
        room: key,
        body: "failed".into(),
        done,
    });
    sent.expect("it is queued");
    let message = rig
        .until("the message fails", |rig| rig.held.get(&key).map(|h| h.id))
        .await;
    let mut invites = Vec::new();
    for _ in 0..2 {
        let answer = ask!(rig, Deed::Held(Held::Invite), |done| Command::Invite {
            room: key,
            user: Invitee(user(NEW)),
            reason: None,
            own: None,
            done,
        });
        match answer {
            Err(CryptoError::InviteFailed(invite)) => invites.push(invite),
            other => panic!("the invitation fails: {other:?}"),
        }
    }
    rig.home.refuses.lock().expect("lock").clear();
    Failed {
        message,
        invites: [invites[0], invites[1]],
    }
}

/// The request a deed makes: its method and a part of its path.
type Request = (&'static str, String);

/// Drives `held` in `room`, in each of the ways the window can, and gives
/// for each way what it is, the answer, and the request it makes where it is
/// allowed.
#[expect(clippy::too_many_lines, reason = "one arm a deed")]
async fn write(
    rig: &mut Rig,
    held: Held,
    room: &'static str,
    failed: Failed,
) -> Vec<(String, Told, Request)> {
    let deed = Deed::Held(held);
    let key = rig.room(room);
    let acct = rig.handle.acct();
    let send_as = SendAs::new(acct);
    let target = Target { acct, room: key };
    let thread = rig.threads[&key];
    let names = PollNames::Unstable;
    let sends = |kind: &str| ("PUT", format!("/rooms/{room}/send/{kind}/"));
    let state = |kind: &str| ("PUT", format!("/rooms/{room}/state/{kind}"));
    let change = |thread: Option<ThreadKey>, row: RowKey, change: Change, done| {
        Command::ChangeMessage(ChangeMessage {
            send_as,
            target,
            place: Place {
                room: key,
                thread,
                row,
            },
            change,
            done,
        })
    };
    let one = |answer: Told, request: Request| vec![(format!("{held:?}"), answer, request)];
    match held {
        Held::Text => {
            let answer = ask!(rig, deed, |done| Command::SendText {
                send_as,
                room: key,
                body: "a text".into(),
                done,
            });
            one(told(answer), sends("m.room.message"))
        }
        Held::Attachment => {
            // Getting the file ready sends nothing, and may go on.
            let (done, review) = oneshot::channel();
            rig.command(Command::PrepareAttachment {
                room: key,
                attachment: Attachment {
                    bytes: b"a note".to_vec(),
                    name: "note.txt".to_owned(),
                },
                thread: None,
                original_quality: None,
                done,
            });
            let review = rig.answer(review).await.expect("it is prepared");
            let confirmed = review.findings.iter().map(|f| f.id).collect();
            let answer = ask!(rig, deed, |done| Command::SendAttachment {
                send_as,
                room: key,
                send: AttachmentSend {
                    item: review.item,
                    caption: Some("a file".to_owned()),
                    name: NameMode::Neutral,
                    confirmed,
                },
                target,
                thread: None,
                answers: None,
                notify: false,
                confirmed: true,
                done,
            });
            one(told(answer), ("POST", "/upload".to_owned()))
        }
        Held::Sticker => {
            let row = rig.row(room, "last");
            let mut all = Vec::new();
            for (what, thread, answers) in [
                ("a sticker", None, None),
                ("a sticker that answers a message", None, Some(row)),
                ("a sticker in a thread", Some(thread), None),
            ] {
                let answer = ask!(rig, deed, |done| Command::SendSticker(StickerSend {
                    send_as,
                    room: key,
                    target,
                    thread,
                    answers,
                    image: Box::new(PackImage {
                        uri: "mxc://hs.test/nap".into(),
                        picture: PreviewKey(1),
                        shortcode: "nap".into(),
                        description: "a nap".into(),
                        emoji: false,
                        sticker: true,
                        stated: Stated::default(),
                    }),
                    notify: false,
                    confirmed: true,
                    done,
                }));
                all.push((what.to_owned(), told(answer), sends("m.sticker")));
            }
            all
        }
        Held::BotCommand => {
            let answer = ask!(rig, deed, |done| Command::SendToBot(BotCommandSend {
                send_as,
                room: key,
                target,
                thread: None,
                bot: rig.user(CAROL),
                name: BOT_COMMAND.into(),
                parameters: Vec::new().into(),
                arguments: Vec::new(),
                body: format!("/{BOT_COMMAND}"),
                hidden: false,
                confirmed: true,
                button: None,
                done,
            }));
            one(told(answer), sends("m.room.message"))
        }
        Held::Reply => {
            let row = rig.row(room, "last");
            let answer = ask!(rig, deed, |done| Command::SendReply {
                send_as,
                room: key,
                row,
                target,
                body: "a reply".into(),
                notify: false,
                confirmed: true,
                done,
            });
            one(told(answer), sends("m.room.message"))
        }
        Held::ThreadReply => {
            let answer = ask!(rig, deed, |done| Command::Threads(ThreadCommand::Send {
                send_as,
                target,
                room: key,
                thread,
                body: "a thread's reply".into(),
                confirmed: true,
                done,
            }));
            one(told(answer), sends("m.room.message"))
        }
        Held::ToSeveral => {
            let step = kyubi_matrix::account::attachments::settings(
                kyubi_matrix::account::attachments::RoomAttachments::DEFAULTS,
                None,
                kyubi_core::egress::NetworkPolicy::Direct,
            );
            let item = Prepared::new(crate::attachments::photo(), &step).expect("a photo");
            let confirmed = item.inventory().findings.iter().map(|f| f.id).collect();
            let file = ReviewedFile {
                item: Item::Made(Reviewed::new("The plan.jpg", [0; 32], item)),
                name: NameMode::Neutral,
                confirmed,
            };
            let mut all = Vec::new();
            for (what, thread, file) in [
                ("a message to several rooms", None, None),
                ("a message to several threads", Some(thread), None),
                ("a file to several rooms", None, Some(file)),
            ] {
                let answer = ask!(rig, deed, |done| Command::Broadcast(
                    BroadcastCommand::Send(BroadcastSend {
                        send_as,
                        room: key,
                        thread,
                        body: what.to_owned().into(),
                        file,
                        again: true,
                        done,
                    })
                ));
                all.push((what.to_owned(), told(answer), sends("m.room.message")));
            }
            all
        }
        Held::Edit => {
            let edit = || Change::Edit {
                text: "edited".into(),
                markdown: true,
            };
            let row = rig.row(room, "mine");
            let answer = ask!(rig, deed, |done| change(None, row, edit(), done));
            one(told(answer), sends("m.room.message"))
        }
        Held::Deletion => {
            let row = rig.row(room, "regretted");
            let delete = Change::Delete {
                confirmed: true,
                unsent: false,
                reason: None,
            };
            let answer = ask!(rig, deed, |done| change(None, row, delete, done));
            let request = format!("/rooms/{room}/redact/{}/", id("regretted", room));
            one(told(answer), ("PUT", request))
        }
        Held::DeleteSeveral => {
            let doomed = [("doomed", ME), ("doomed too", CAROL)];
            let list = doomed.map(|(text, by)| Which::Row {
                room: key,
                row: rig.row(room, text),
                by: rig.user(by),
                own: by == ME,
                pooled: false,
            });
            let (answers, mut heard) = mpsc::unbounded_channel();
            let (_stopper, stop) = stopper();
            let command = Command::Moderation(ModerationCommand::DeleteMessages {
                batch: deleting::Batch {
                    list: list.into(),
                    reason: None,
                    agreed: Some(doomed.len()),
                    yes: false,
                    unasked: Vec::new(),
                },
                stop,
                answers,
            });
            assert_eq!(self::deed(&command), Some(deed));
            rig.command(command);
            let mut all = Vec::new();
            for (text, _) in doomed {
                let (_, answer) = heard.recv().await.expect("an answer");
                let answer = match answer {
                    deleting::Answer::Done => Ok(()),
                    deleting::Answer::Failed(failure) => Err(failure.to_string()),
                    other => Err(other.name().to_owned()),
                };
                let event = id(&text.replace(' ', "-"), room);
                let request = format!("/rooms/{room}/redact/{event}/");
                all.push((text.to_owned(), answer, ("PUT", request)));
            }
            all
        }
        Held::SendAgain => {
            let again = Change::SendAgain {
                held: failed.message,
            };
            let answer = ask!(rig, deed, |done| change(None, RowKey(0), again, done));
            one(told(answer), sends("m.room.message"))
        }
        Held::Reaction => {
            let mut all = Vec::new();
            for (what, text, request) in [
                ("a reaction", "last", sends("m.reaction")),
                (
                    "a reaction taken back",
                    "liked",
                    ("PUT", format!("/rooms/{room}/redact/{}/", id("like", room))),
                ),
            ] {
                let row = rig.row(room, text);
                let answer = ask!(rig, deed, |done| Command::React {
                    send_as,
                    room: key,
                    thread: None,
                    row,
                    target,
                    key: "+".to_owned(),
                    confirmed: true,
                    done,
                });
                all.push((what.to_owned(), told(answer), request));
            }
            all
        }
        Held::ReactToSeveral => {
            let act = MessagesAct::React {
                key: "*".to_owned(),
                adds: true,
                send_as,
                target,
            };
            let rows = vec![rig.row(room, "last"), rig.row(room, "root")];
            let answers = act_on_messages(rig, key, rows, act, deed).await;
            let answers = answers.into_iter();
            answers
                .map(|answer| ("a reaction".to_owned(), answer, sends("m.reaction")))
                .collect()
        }
        Held::PollStart => {
            let answer = ask!(rig, deed, |done| Command::Polls(PollCommand::Create {
                send_as,
                room: key,
                names,
                question: "Dinner?".to_owned(),
                answers: vec!["Yes".to_owned(), "No".to_owned()],
                kind: NewPollKind::Disclosed,
                max_selections: 1,
                done,
            }));
            one(told(answer), sends("org.matrix.msc3381.poll.start"))
        }
        Held::Vote => {
            let row = rig.poll(room);
            let answer = ask!(rig, deed, |done| Command::Polls(PollCommand::Respond {
                send_as,
                target,
                room: key,
                thread: None,
                row,
                names,
                answer: AnswerRef::Number(1),
                done,
            }));
            one(told(answer), sends("org.matrix.msc3381.poll.response"))
        }
        Held::PollEnd => {
            let row = rig.poll(room);
            let answer = ask!(rig, deed, |done| Command::Polls(PollCommand::End {
                send_as,
                target,
                room: key,
                thread: None,
                row,
                names,
                done,
            }));
            one(told(answer), sends("org.matrix.msc3381.poll.end"))
        }
        Held::Pin => {
            let row = rig.row(room, "last");
            let answer = ask!(rig, deed, |done| Command::Pins(PinCommand::Pin {
                room: key,
                rows: vec![row],
                confirmed: true,
                done,
            }));
            one(told(answer), state("m.room.pinned_events"))
        }
        Held::Unpin => {
            let row = rig.row(room, "pinned");
            let answer = ask!(rig, deed, |done| Command::Pins(PinCommand::Unpin {
                room: key,
                rows: vec![row],
                confirmed: true,
                done,
            }));
            one(told(answer), state("m.room.pinned_events"))
        }
        Held::Invite => {
            let answer = ask!(rig, deed, |done| Command::Invite {
                room: key,
                user: Invitee(user(NEW)),
                reason: None,
                own: None,
                done,
            });
            one(told(answer), ("POST", format!("/rooms/{room}/invite")))
        }
        Held::InviteAgain => {
            let answer = ask!(rig, deed, |done| Command::RetryInvite {
                invite: failed.invites[0],
                done,
            });
            one(told(answer), ("POST", format!("/rooms/{room}/invite")))
        }
        Held::InviteUnshared => {
            let answer = ask!(rig, deed, |done| Command::InviteWithoutHistory {
                invite: failed.invites[1],
                done,
            });
            one(told(answer), ("POST", format!("/rooms/{room}/invite")))
        }
        Held::ShareHistory => {
            let user = rig.user(CAROL);
            let answer = ask!(rig, deed, |done| Command::ShareHistory(
                ShareCommand::Share {
                    room: key,
                    user,
                    yes: ShareYes::NotAsked,
                    done,
                }
            ));
            one(told(answer), ("PUT", "/sendToDevice/".to_owned()))
        }
        Held::ListInSpace => {
            // The room as the child of a space the account writes in, and as
            // the one that lists: "either being read-only refuses it".
            let mut all = Vec::new();
            for (what, space, child, parent) in [
                ("the room's space gets it", SHELF, room, true),
                ("the room lists another", room, LEAVING, false),
            ] {
                let answer = list_in(rig, space, child, parent, true).await;
                let request = format!("/rooms/{space}/state/m.space.child/{child}");
                all.push((what.to_owned(), answer, ("PUT", request)));
            }
            let answer = list_in(rig, ATTIC, room, false, false).await;
            let request = format!("/rooms/{ATTIC}/state/m.space.child/{room}");
            all.push((
                "the room's space loses it".to_owned(),
                answer,
                ("PUT", request),
            ));
            all
        }
        Held::ActOnPeople => {
            let mut all = Vec::new();
            for (what, act, who, request) in [
                (
                    "set_level",
                    PeopleAct::SetLevel(50),
                    FAY,
                    state("m.room.power_levels"),
                ),
                (
                    "invite",
                    PeopleAct::Invite,
                    NEW,
                    ("POST", format!("/rooms/{room}/invite")),
                ),
                (
                    "remove",
                    PeopleAct::Remove,
                    BEN,
                    ("POST", format!("/rooms/{room}/kick")),
                ),
                (
                    "ban",
                    PeopleAct::Ban,
                    DAN,
                    ("POST", format!("/rooms/{room}/ban")),
                ),
                (
                    "unban",
                    PeopleAct::Unban,
                    EVE,
                    ("POST", format!("/rooms/{room}/unban")),
                ),
            ] {
                let answer = act_on(rig, key, act, who).await;
                all.push((what.to_owned(), answer, request));
            }
            all
        }
        Held::ChangeSeveralRooms => {
            let answer = edit_as_one_of_several(rig, key).await;
            one(answer, state("m.room.topic"))
        }
        Held::ShowOwnAs => {
            let (_stopper, stop) = stopper();
            let answer = ask!(rig, deed, |done| Command::Moderation(
                ModerationCommand::Own {
                    room: key,
                    change: OwnChange::Name("Al".to_owned()),
                    stop,
                    done,
                }
            ));
            one(told(answer), state(&format!("m.room.member/{ME}")))
        }
        Held::SendStateAgain => {
            let (_stopper, stop) = stopper();
            let answer = ask!(rig, deed, |done| Command::Moderation(
                ModerationCommand::ResendState {
                    room: key,
                    stop,
                    done,
                }
            ));
            one(told(answer), state("m.room.encrypted"))
        }
        Held::ChangeRoom => {
            let mut all = Vec::new();
            for edit in edits() {
                let what = format!("{edit:?}");
                let request = match &edit {
                    RoomEdit::Name(_) => state("m.room.name"),
                    RoomEdit::Topic(_) => state("m.room.topic"),
                    RoomEdit::Encrypt | RoomEdit::EncryptState => state("m.room.encryption"),
                    RoomEdit::Join(..) => state("m.room.join_rules"),
                    RoomEdit::History(_) => state("m.room.history_visibility"),
                    RoomEdit::Listed(_) => ("PUT", format!("/directory/list/room/{room}")),
                    RoomEdit::Levels(_) => state("m.room.power_levels"),
                    RoomEdit::Servers(_) => state("m.room.server_acl"),
                };
                let answer = edit_room(rig, key, edit).await;
                all.push((what, answer, request));
            }
            all
        }
        Held::NewRoom => {
            let mut all = Vec::new();
            for kind in [
                NewRoomKind::Room {
                    encrypts: Encrypts::Messages,
                },
                NewRoomKind::Room {
                    encrypts: Encrypts::Nothing,
                },
                NewRoomKind::Space,
            ] {
                let answer = ask!(rig, deed, |done| Command::CreateRoom(CreateRoom {
                    name: "Tea".to_owned(),
                    kind,
                    done,
                }));
                let request = ("POST", "/createRoom".to_owned());
                all.push(("a new room or space".to_owned(), told(answer), request));
            }
            all
        }
        Held::NewChat => {
            let member = rig.user(BEN);
            let answer = ask!(rig, deed, |done| Command::Members(
                MembersCommand::StartChat {
                    member,
                    own: None,
                    done
                }
            ));
            one(told(answer), ("POST", "/createRoom".to_owned()))
        }
        Held::ChatByLink => {
            let answer = ask!(rig, deed, |done| Command::Links(LinkCommand::Open {
                href: format!("https://matrix.to/#/{DAN}"),
                confirmed: true,
                reason: None,
                own: None,
                done,
            }));
            one(told(answer), ("POST", "/createRoom".to_owned()))
        }
    }
}

/// Does `act` to each of `rows`, and gives the answer of each: where nothing
/// begins, the one that says so.
async fn act_on_messages(
    rig: &mut Rig,
    room: RoomKey,
    rows: Vec<RowKey>,
    act: MessagesAct,
    deed: Deed,
) -> Vec<Told> {
    let (_stopper, stop) = stopper();
    let (answers, mut heard) = mpsc::unbounded_channel();
    let begun = ask!(rig, deed, |done| Command::Messages(MessagesCommand {
        room,
        rows,
        act,
        confirmed: true,
        stop,
        answers,
        done,
    }));
    if begun.is_err() {
        return vec![told(begun)];
    }
    let mut all = Vec::new();
    while let Some((_, answer)) = heard.recv().await {
        all.push(told(answer));
    }
    all
}

/// Gives `room` another topic as the page that changes several rooms does:
/// it reads the room, lists the change and has it made.
async fn edit_as_one_of_several(rig: &mut Rig, room: RoomKey) -> Told {
    let names = Names::default();
    let (answers, mut heard) = mpsc::unbounded_channel();
    rig.command(Command::Moderation(ModerationCommand::FollowSeveral {
        rooms: vec![room],
        names: names.clone(),
        answers,
    }));
    let mut read = None;
    loop {
        let news = heard.recv().await.expect("a reading");
        read = news.rooms.into_iter().next().or(read);
        if !news.asking {
            break;
        }
    }
    let read = read.expect("the room was read");
    let new = NewValue::Other(names.topic_number("Soup"));
    let row = Row {
        subject: Ticked {
            setting: Setting::Topic,
            only_rooms: false,
        },
        edited: Some(Edited {
            new,
            allowed: vec![room.0],
            left_out: Vec::new(),
        }),
    };
    let facts = [read.facts(&names, &[LevelName::UsersDefault])];
    let changes = plan(&facts, &[row]).agreed().into_iter();
    let rooms: Vec<RoomRun> = changes
        .map(|changes| RoomRun {
            warnings: read.warnings(&names, &[(Setting::Topic, new)]),
            changes,
        })
        .collect();
    assert_eq!(rooms.len(), 1, "the topic is another one");
    let (answers, mut heard) = mpsc::unbounded_channel();
    let (_stopper, stop) = stopper();
    let command = Command::Moderation(ModerationCommand::EditSeveral {
        rooms,
        names,
        stop,
        answers,
    });
    assert_eq!(deed(&command), Some(Deed::Held(Held::ChangeSeveralRooms)));
    rig.command(command);
    let (_, answer) = heard.recv().await.expect("an answer");
    match answer {
        LineAnswer::Edit(EditAnswer::Done) => Ok(()),
        LineAnswer::Edit(EditAnswer::Failed(failure)) => Err(failure.to_string()),
        other => Err(format!("{other:?}")),
    }
}

/// Every kind of change of what a room is set to, encryption last.
fn edits() -> Vec<RoomEdit> {
    fn next(edit: &RoomEdit) -> Option<RoomEdit> {
        Some(match edit {
            RoomEdit::Name(_) => RoomEdit::Topic("Tea".to_owned()),
            RoomEdit::Topic(_) => RoomEdit::Join(JoinRule::Public, Vec::new()),
            RoomEdit::Join(..) => RoomEdit::History(History::Joined),
            RoomEdit::History(_) => RoomEdit::Listed(true),
            RoomEdit::Listed(_) => RoomEdit::Levels(vec![LevelChange {
                name: LevelName::Invite,
                level: Some(50),
            }]),
            RoomEdit::Levels(_) => RoomEdit::Servers(ServersEdit {
                deny_add: vec!["bad.example".to_owned()],
                ..ServersEdit::default()
            }),
            RoomEdit::Servers(_) => RoomEdit::Encrypt,
            RoomEdit::Encrypt => RoomEdit::EncryptState,
            RoomEdit::EncryptState => return None,
        })
    }
    std::iter::successors(Some(RoomEdit::Name("Den".to_owned())), next).collect()
}

/// Adds `child` to `space`, as its canonical parent too with `parent`, or
/// takes it out.
async fn list_in(rig: &mut Rig, space: &str, child: &str, parent: bool, add: bool) -> Told {
    let account = AcctRef::new(1);
    let (space, child) = (rig.space(space), rig.space(child));
    let (done, editor) = oneshot::channel();
    rig.command(Command::SpaceEditor {
        space: space.clone(),
        done,
    });
    let editor = [rig.answer(editor).await.facts(account)];
    let edit = if add {
        let (done, in_child) = oneshot::channel();
        rig.command(Command::SpaceParentEditor {
            child: child.clone(),
            done,
        });
        let in_child = rig.answer(in_child).await.facts(account);
        let ask = if parent {
            ParentAsk::Canonical
        } else {
            ParentAsk::ChildOnly
        };
        let permit = space_add_permit(1, &editor, account, 2, Some(in_child), ask).ok();
        SpaceEdit::Add(permit.expect("the account may add the room"))
    } else {
        SpaceEdit::Remove(space_edit_permit(1, &editor, account).expect("a permit"))
    };
    let deed = Deed::Held(Held::ListInSpace);
    told(ask!(rig, deed, |done| Command::EditSpaceChild {
        space,
        child,
        edit,
        done
    }))
}

/// Acts on `who` in `room`, agreeing to what is asked first.
async fn act_on(rig: &mut Rig, room: RoomKey, act: PeopleAct, who: &str) -> Told {
    let mut agreed = None;
    loop {
        let (answers, mut heard) = mpsc::unbounded_channel();
        let (_stopper, stop) = stopper();
        let command = Command::Moderation(ModerationCommand::Act {
            batch: Batch {
                act,
                pairs: vec![Pair {
                    room,
                    user: rig.user(who),
                    agreed,
                    own: None,
                }],
                reason: None,
                answers: false,
                pattern: false,
                yes: false,
                unshared: false,
                ahead: Vec::new(),
            },
            stop,
            answers,
        });
        assert_eq!(deed(&command), Some(Deed::Held(Held::ActOnPeople)));
        rig.command(command);
        let (_, answer) = heard.recv().await.expect("an answer");
        return match answer {
            Answer::Done => Ok(()),
            Answer::Asks(question) if agreed.is_none() => {
                agreed = Some(question);
                continue;
            }
            Answer::Failed(failure) => Err(failure.to_string()),
            other => Err(other.name().to_owned()),
        };
    }
}

/// Changes what `room` is set to, agreeing to what is asked first.
async fn edit_room(rig: &mut Rig, room: RoomKey, edit: RoomEdit) -> Told {
    let mut agreed = None;
    loop {
        let (answers, mut heard) = mpsc::unbounded_channel();
        let (_stopper, stop) = stopper();
        let command = Command::Moderation(ModerationCommand::Edit {
            changes: vec![RoomChange {
                room,
                edit: edit.clone(),
                agreed: agreed.clone(),
            }],
            dry: false,
            stop,
            answers,
        });
        assert_eq!(deed(&command), Some(Deed::Held(Held::ChangeRoom)));
        rig.command(command);
        let (_, answer) = heard.recv().await.expect("an answer");
        return match answer {
            // The room's setting went out. What becomes of the state that is
            // sent again after it is `resend_state.rs`'s to test.
            EditAnswer::Done | EditAnswer::StateLeft(_) => Ok(()),
            EditAnswer::Asks(question) if agreed.is_none() => {
                agreed = Some(question);
                continue;
            }
            EditAnswer::Failed(failure) => Err(failure.to_string()),
            other => Err(other.name().to_owned()),
        };
    }
}

/// D350, "What it means" and "Unread fails closed": where `says` makes
/// [`QUIET`] read-only, or where nobody can tell, no command makes the
/// account do there what others would see. Not one request goes out, and
/// the answer is `why`. The same commands do arrive in [`OPEN`], which is no
/// read-only room. What makes a room asks for the account.
async fn holds_back(name: &str, says: ReadOnlyIs, why: HeldBack, account_reads: bool) {
    let mut rig = Rig::start(name, false).await;
    for room in [QUIET, OPEN] {
        rig.open(room).await;
        rig.command(Command::Polls(PollCommand::Room {
            room: rig.room(room),
            active: true,
        }));
        rig.command(Command::FetchTimelines);
        rig.command(Command::LoadBotCommands {
            room: rig.room(room),
        });
    }
    let quiet = fail_in(&mut rig, QUIET).await;
    let open = fail_in(&mut rig, OPEN).await;
    rig.read_only(says);
    rig.settle().await;

    rig.mark().await;
    for held in Held::all().filter(|held| account_reads || !held.makes_a_room()) {
        for (what, answer, _) in write(&mut rig, held, QUIET, quiet).await {
            assert_eq!(answer, Err(why.to_string()), "{held:?}: {what}");
        }
        rig.settle().await;
        let seen = rig.changes().await;
        assert!(seen.is_empty(), "{held:?} sent {seen:#?}");
    }

    // Sending again comes first, since what failed holds up the rest.
    let mut deeds = vec![Held::SendAgain];
    deeds.extend(Held::all().filter(|held| *held != Held::SendAgain));
    deeds.retain(|held| !(account_reads && held.makes_a_room()));
    for held in deeds {
        rig.mark().await;
        let mut wanted: BTreeMap<Request, usize> = BTreeMap::new();
        for (what, answer, request) in write(&mut rig, held, OPEN, open).await {
            if !held.has_something_to_send() {
                assert_ne!(answer, Err(why.to_string()), "{held:?}: {what}");
                continue;
            }
            assert_eq!(answer, Ok(()), "{held:?}: {what}");
            *wanted.entry(request).or_default() += 1;
        }
        for ((method, path), times) in wanted {
            rig.went(method, &path, times).await;
        }
        let elsewhere: Vec<Got> = rig.changes().await;
        let elsewhere = elsewhere.iter().filter(|got| got.path.contains(QUIET));
        assert_eq!(elsewhere.count(), 0, "{held:?} reached the other room");
    }
    rig.stop().await;
}

/// One read-only room of an account that writes elsewhere.
fn one_room(value: Option<Value>) -> ReadOnlyIs {
    ReadOnlyIs {
        rooms: vec![(QUIET, value)],
        ..ReadOnlyIs::off()
    }
}

/// An account that only reads but for some rooms: "an account can be
/// read-only but for one room".
fn all_but(value: Option<Value>) -> ReadOnlyIs {
    let off = Some(json!(false));
    ReadOnlyIs {
        account: value,
        rooms: [OPEN, SHELF, ATTIC, LEAVING]
            .map(|room| (room, off.clone()))
            .into(),
        ..ReadOnlyIs::off()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_room_sends_nothing_others_would_see() {
    let says = one_room(Some(json!(true)));
    holds_back("one-room", says, HeldBack::ReadOnly, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_whose_setting_cannot_be_read_sends_nothing_others_would_see() {
    holds_back("room-unread", one_room(None), HeldBack::Unread, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_account_sends_nothing_others_would_see() {
    let says = all_but(Some(json!(true)));
    holds_back("account", says, HeldBack::ReadOnly, true).await;
}

/// A value that is no yes or no is one that was not read.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_whose_setting_cannot_be_read_sends_nothing_others_would_see() {
    let says = all_but(Some(json!("true")));
    holds_back("account-unread", says, HeldBack::Unread, true).await;
}

/// D350: "an edit of a space writes in the space and may name the space in
/// the child room, so either being read-only refuses it", and "a space ...
/// counts as read-only where the setting is on for it as a room or as a
/// space".
#[tokio::test(flavor = "multi_thread")]
async fn a_space_is_read_only_as_a_space_or_as_a_room() {
    let (on, off) = (Some(json!(true)), Some(json!(false)));
    let mut rig = Rig::start("spaces", false).await;
    let is = |as_space: Option<Value>, as_room: Option<Value>| ReadOnlyIs {
        rooms: vec![(ATTIC, as_room)],
        as_spaces: vec![(ATTIC, as_space)],
        ..ReadOnlyIs::off()
    };
    for (says, why) in [
        (is(on.clone(), off.clone()), HeldBack::ReadOnly),
        (is(off.clone(), on.clone()), HeldBack::ReadOnly),
        (is(on.clone(), on), HeldBack::ReadOnly),
        (is(None, off.clone()), HeldBack::Unread),
        (is(off.clone(), None), HeldBack::Unread),
    ] {
        let case = format!("{says:?}");
        rig.read_only(says);
        rig.mark().await;
        // The space lists another room, stops listing one, and is listed.
        for (space, child, parent, add) in [
            (ATTIC, LEAVING, false, true),
            (ATTIC, LEAVING, true, true),
            (ATTIC, QUIET, false, false),
            (SHELF, ATTIC, false, true),
            (SHELF, ATTIC, true, true),
        ] {
            let answer = list_in(&mut rig, space, child, parent, add).await;
            assert_eq!(answer, Err(why.to_string()), "{case}: {space} {child}");
        }
        rig.settle().await;
        let seen = rig.changes().await;
        assert!(seen.is_empty(), "{case}: {seen:#?}");
    }
    rig.read_only(is(off.clone(), off));
    let answer = list_in(&mut rig, ATTIC, LEAVING, false, true).await;
    assert_eq!(answer, Ok(()));
    rig.went(
        "PUT",
        &format!("/rooms/{ATTIC}/state/m.space.child/{LEAVING}"),
        1,
    )
    .await;
    rig.stop().await;
}

/// The focus of a panel on `room`, or on its `thread`, whose composer holds
/// a draft.
fn focus(rig: &Rig, room: &str, thread: Option<ThreadKey>) -> (FocusFacts, PanelContext) {
    let context = PanelContext {
        account: AcctRef::new(1),
        acct: kyubi_core::key_pool::AcctId::new(rig.handle.acct().as_u128()),
        room: rig.room(room).0,
        thread: thread.map(|thread| thread.0),
    };
    let facts = FocusFacts {
        panel: Some(context),
        composer_focused: true,
        draft_nonempty: true,
        at_tail: true,
        window_active: true,
        covered: false,
    };
    (facts, context)
}

/// The permit a panel gets for `kind`.
fn permit(rig: &Rig, room: &str, thread: Option<ThreadKey>, kind: ReceiptKind) -> ReceiptPermit {
    let (facts, context) = focus(rig, room, thread);
    receipt_permit(facts, context, kind).expect("a permit")
}

/// The end of the typing notice that a panel's draft began, now that the
/// draft is gone.
fn stopped(rig: &Rig, room: &str) -> TypingStop {
    let (facts, _) = focus(rig, room, None);
    let mut watch = ReceiptWatch::idle();
    assert!(watch.step(facts, None, true).typing.is_some());
    let emptied = FocusFacts {
        draft_nonempty: false,
        ..facts
    };
    let ended = watch.step(emptied, None, true).stop_typing;
    ended.expect("the notice ends")
}

/// The ways the window has the account type and read in a room, in the
/// order they are driven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Types,
    StopsTyping,
    ReadsTheRoom,
    ReadsTheThread,
    MarksTheThread,
    MarksTheRoom,
}

/// Has `rig` type and read in `room` in the way `way`, with something new
/// to read there, and gives the requests of it.
async fn reads(rig: &mut Rig, room: &'static str, way: Way) -> Vec<Got> {
    let key = rig.room(room);
    let thread = rig.threads[&key];
    let new = format!("news {way:?}");
    let mut content = json!({ "msgtype": "m.text", "body": new });
    let in_thread = matches!(way, Way::ReadsTheThread | Way::MarksTheThread);
    if in_thread {
        content["m.relates_to"] = json!({ "rel_type": "m.thread", "event_id": id("root", room) });
    }
    rig.sync(
        room,
        &json!([{
            "type": "m.room.message", "event_id": id(&format!("{way:?}"), room), "sender": CAROL,
            "origin_server_ts": now(), "content": content,
        }]),
    );
    rig.until("the news", |rig| {
        if in_thread {
            rig.find_in_thread(thread, &new)
        } else {
            rig.find(key, &new)
        }
    })
    .await;
    rig.mark().await;
    let mut marked = None;
    let (command, soft) = match way {
        Way::Types => {
            let permit = permit(rig, room, None, ReceiptKind::Typing);
            (
                Command::Receipts(ReceiptCommand::Permitted(permit)),
                Soft::Automatic,
            )
        }
        Way::StopsTyping => {
            let stop = ReceiptCommand::StopTyping(stopped(rig, room));
            (Command::Receipts(stop), Soft::Automatic)
        }
        Way::ReadsTheRoom => {
            let permit = permit(rig, room, None, ReceiptKind::Read);
            (
                Command::Receipts(ReceiptCommand::Permitted(permit)),
                Soft::Automatic,
            )
        }
        Way::ReadsTheThread => {
            let permit = permit(rig, room, Some(thread), ReceiptKind::Read);
            (
                Command::Receipts(ReceiptCommand::Permitted(permit)),
                Soft::Automatic,
            )
        }
        Way::MarksTheThread => {
            let (done, _answer) = oneshot::channel();
            let mark = ThreadCommand::MarkRead {
                room: key,
                thread,
                done,
            };
            (Command::Threads(mark), Soft::ThreadRead)
        }
        Way::MarksTheRoom => {
            let (done, answer) = mpsc::unbounded_channel();
            marked = Some(answer);
            let rooms = vec![ReadRoom {
                room: key,
                threads: Vec::new(),
            }];
            (
                Command::MarkRead(MarkRead {
                    rooms,
                    turn: None,
                    stop: None,
                    done,
                }),
                Soft::MarkRead,
            )
        }
    };
    assert_eq!(deed(&command), Some(Deed::Soft(soft)));
    rig.command(command);
    if let Some(mut marked) = marked {
        let marked = marked.recv().await.expect("the room was marked");
        assert!(marked.read.is_ok(), "every receipt went out");
    }
    rig.served().await;
    rig.settle().await;
    rig.changes().await
}

/// D350: "A typing notice is not sent, and a read receipt goes out private
/// whatever `privacy.activity.read_receipts` says". Each way to read or type is
/// driven in [`QUIET`], which `value` makes read-only or which nobody can
/// tell of, and in [`OPEN`].
async fn reads_in_silence(name: &str, value: Option<Value>) {
    let mut rig = Rig::start(name, false).await;
    for room in [QUIET, OPEN] {
        rig.open(room).await;
    }
    rig.read_only(one_room(value));
    for (room, kind) in [(QUIET, "m.read.private"), (OPEN, "m.read")] {
        for way in [
            Way::Types,
            Way::StopsTyping,
            Way::ReadsTheRoom,
            Way::ReadsTheThread,
            Way::MarksTheThread,
            Way::MarksTheRoom,
        ] {
            let got = reads(&mut rig, room, way).await;
            if matches!(way, Way::Types | Way::StopsTyping) {
                let typing: Vec<&Value> = got.iter().map(|got| &got.body["typing"]).collect();
                let on = json!(way == Way::Types);
                let wanted = if room == OPEN { vec![&on] } else { Vec::new() };
                assert_eq!(typing, wanted, "{room} {way:?}: {got:#?}");
                continue;
            }
            assert!(!got.is_empty(), "{way:?} reads in {room}");
            let path = format!("/rooms/{room}/receipt/{kind}/");
            let all = got.iter().all(|got| got.path.contains(&path));
            assert!(all, "{way:?}: {got:#?}");
        }
    }
    rig.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_room_is_read_in_private_and_without_a_typing_notice() {
    reads_in_silence("silence", Some(json!(true))).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_whose_setting_cannot_be_read_is_read_in_private() {
    reads_in_silence("silence-unread", None).await;
}

/// D350: "A `[thread]` block holds for what is sent, voted and marked read
/// in a thread; a reaction and a pin follow the room".
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_can_be_read_only_alone_and_its_room_alone() {
    let mut rig = Rig::start("thread", false).await;
    rig.open(QUIET).await;
    let key = rig.room(QUIET);
    let thread = rig.threads[&key];
    let acct = rig.handle.acct();
    let send_as = SendAs::new(acct);
    let target = Target { acct, room: key };
    for in_thread in [true, false] {
        let room = json!(!in_thread);
        rig.read_only(ReadOnlyIs {
            rooms: vec![(QUIET, Some(room))],
            threads: vec![(QUIET, Some(json!(in_thread)))],
            ..ReadOnlyIs::off()
        });
        rig.mark().await;
        let no = Err(HeldBack::ReadOnly.to_string());
        let (of_thread, of_room) = if in_thread {
            (no, Ok(()))
        } else {
            (Ok(()), no)
        };
        let reply = ask!(rig, Deed::Held(Held::ThreadReply), |done| {
            Command::Threads(ThreadCommand::Send {
                send_as,
                target,
                room: key,
                thread,
                body: "to the thread".into(),
                confirmed: true,
                done,
            })
        });
        assert_eq!(told(reply), of_thread, "a thread's reply");
        let text = ask!(rig, Deed::Held(Held::Text), |done| Command::SendText {
            send_as,
            room: key,
            body: "to the room".into(),
            done,
        });
        assert_eq!(told(text), of_room, "a message");
        // The thread has no poll, so one that may vote finds none.
        let row = rig.row(QUIET, "last");
        let vote = ask!(rig, Deed::Held(Held::Vote), |done| {
            Command::Polls(PollCommand::Respond {
                send_as,
                target,
                room: key,
                thread: Some(thread),
                row,
                names: PollNames::Unstable,
                answer: AnswerRef::Number(1),
                done,
            })
        });
        let vote = told(vote);
        assert_eq!(vote == of_thread, in_thread, "a vote: {vote:?}");
        let react = ask!(rig, Deed::Held(Held::Reaction), |done| Command::React {
            send_as,
            room: key,
            thread: None,
            row,
            target,
            key: "+".to_owned(),
            confirmed: true,
            done,
        });
        assert_eq!(told(react), of_room, "a reaction");
        let sent = rig.went("PUT", "/send/m.room.message/", 1).await;
        let wanted = if in_thread {
            "to the room"
        } else {
            "to the thread"
        };
        assert!(
            sent.iter().all(|got| got.body["body"] == wanted),
            "{sent:#?}"
        );

        rig.mark().await;
        let permit = permit(&rig, QUIET, Some(thread), ReceiptKind::Read);
        rig.command(Command::Receipts(ReceiptCommand::Permitted(permit)));
        rig.served().await;
        let kind = if in_thread {
            "m.read.private"
        } else {
            "m.read"
        };
        rig.went("POST", &format!("/receipt/{kind}/"), 1).await;
    }
    rig.stop().await;
}

/// A typing notice that was on when the room became read-only is ended by
/// the next key, not kept up.
#[tokio::test(flavor = "multi_thread")]
async fn a_typing_notice_ends_once_the_room_is_read_only() {
    let mut rig = Rig::start("typing-ends", false).await;
    rig.open(QUIET).await;
    rig.mark().await;
    for (value, sent) in [(json!(false), 1), (json!(true), 2)] {
        rig.read_only(one_room(Some(value)));
        let permit = permit(&rig, QUIET, None, ReceiptKind::Typing);
        rig.command(Command::Receipts(ReceiptCommand::Permitted(permit)));
        // The setting is read beside the commands that follow.
        let _sent = rig.went("PUT", "/typing/", sent).await;
    }
    let sent = rig.went("PUT", "/typing/", 2).await;
    let sent: Vec<&Value> = sent.iter().map(|got| &got.body["typing"]).collect();
    assert_eq!(sent, [&json!(true), &json!(false)]);
    rig.stop().await;
}

/// D350, "What was sent before is sent": "A message that waits in the send
/// queue, because the account was offline, still goes out after the setting
/// was turned on".
#[tokio::test(flavor = "multi_thread")]
async fn what_waited_in_the_queue_still_goes_out() {
    let mut rig = Rig::start("waited", false).await;
    rig.open(QUIET).await;
    let key = rig.room(QUIET);
    let send_as = SendAs::new(rig.handle.acct());
    *rig.home.refuses.lock().expect("lock") = vec![("/send/", 503)];
    let sent = ask!(rig, Deed::Held(Held::Text), |done| Command::SendText {
        send_as,
        room: key,
        body: "written before".into(),
        done,
    });
    sent.expect("it is queued");
    while rig.asked("/send/").await == 0 {
        rig.settle().await;
    }
    rig.read_only(one_room(Some(json!(true))));
    rig.mark().await;
    rig.home.refuses.lock().expect("lock").clear();
    let sent = ask!(rig, Deed::Held(Held::Text), |done| Command::SendText {
        send_as,
        room: key,
        body: "written after".into(),
        done,
    });
    assert_eq!(told(sent), Err(HeldBack::ReadOnly.to_string()));
    rig.went("PUT", "/send/m.room.message/", 1).await;
    rig.settle().await;
    let sent = rig.changes().await;
    assert!(
        sent.iter().all(|got| got.body["body"] == "written before"),
        "{sent:#?}"
    );
    rig.stop().await;
}

/// A message that was never sent may still be dropped in a room that has
/// become read-only: nobody else learns of it. None of it is sent later.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_never_sent_can_be_dropped() {
    let mut rig = Rig::start("dropped", false).await;
    rig.open(QUIET).await;
    let key = rig.room(QUIET);
    let acct = rig.handle.acct();
    let send_as = SendAs::new(acct);
    for given_up in [true, false] {
        rig.read_only(ReadOnlyIs::off());
        let failed = fail_in(&mut rig, QUIET).await;
        let row = rig.until("the row", |rig| rig.find(key, "failed")).await;
        rig.read_only(one_room(Some(json!(true))));
        rig.mark().await;
        let (done, answer) = oneshot::channel();
        let command = Command::ChangeMessage(ChangeMessage {
            send_as,
            target: Target { acct, room: key },
            place: Place {
                room: key,
                thread: None,
                row,
            },
            change: if given_up {
                Change::GiveUp {
                    held: failed.message,
                }
            } else {
                Change::Delete {
                    confirmed: true,
                    unsent: true,
                    reason: None,
                }
            },
            done,
        });
        assert_eq!(deed(&command), None);
        rig.command(command);
        assert_eq!(told(rig.answer(answer).await), Ok(()));
        rig.settle().await;
        assert!(!rig.held.contains_key(&key), "nothing is held back");
        let seen = rig.changes().await;
        assert!(seen.is_empty(), "{seen:#?}");
    }
    rig.stop().await;
}

/// Whether other members see what `got` asks for, by its path.
fn is_seen(got: &Got) -> bool {
    let seen = [
        "/send/",
        "/state/",
        "/redact/",
        "/invite",
        "/createRoom",
        "/receipt/",
        "/typing/",
        "/read_markers",
        "/kick",
        "/ban",
        "/unban",
        "/upload",
        "/directory/",
        "/join",
        "/leave",
        "/knock",
        "/report",
        "/sendToDevice/",
        "/upgrade",
    ];
    // An upload of keys is the encryption's own.
    !got.path.contains("/keys/") && seen.iter().any(|part| got.path.contains(part))
}

/// Notes that `free` was done: that the request `wanted` names went out,
/// and nothing else that others see.
async fn did(rig: &mut Rig, driven: &mut BTreeSet<Free>, free: Free, wanted: (&str, &str)) {
    let (method, path) = wanted;
    rig.went(method, path, 1).await;
    rig.settle().await;
    for got in rig.changes().await {
        let own = got.method == method && got.path.contains(path);
        assert!(own || !is_seen(&got), "{free:?} also sent {got:?}");
    }
    driven.insert(free);
    rig.mark().await;
}

/// Now, as an event's time.
fn now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let ms = since.expect("after 1970").as_millis();
    u64::try_from(ms).expect("a time")
}

/// Has Carol's device send `content` of a verification in the direct room.
fn carol_says(rig: &Rig, number: u32, kind: &str, content: &Value) {
    rig.sync(
        DIRECT,
        &json!([{
            "type": kind, "event_id": format!("$carol{number}:hs.test"), "sender": CAROL,
            "origin_server_ts": now(), "content": content,
        }]),
    );
}

/// Waits until the flow `flow` is at the step `name`.
async fn reaches(rig: &mut Rig, flow: FlowKey, name: &str) {
    rig.until(name, |rig| {
        let mut flows = rig.flows.iter();
        flows
            .find(|(key, step)| *key == flow && step.name() == name)
            .map(|_| ())
    })
    .await;
}

/// D350, "What stays possible": an account that `says` makes read-only
/// everywhere, or of which nobody can tell, joins, leaves, reports, verifies,
/// keeps its keys and names its device, and signs out.
async fn stays_possible(name: &str, value: Option<Value>) {
    let mut rig = Rig::start(name, false).await;
    rig.open(QUIET).await;
    rig.read_only(ReadOnlyIs {
        account: value,
        ..ReadOnlyIs::off()
    });
    rig.settle().await;
    rig.mark().await;
    let mut driven = BTreeSet::new();
    arranges(&mut rig, &mut driven).await;
    memberships(&mut rig, &mut driven).await;
    reports(&mut rig, &mut driven).await;
    verifications(&mut rig, &mut driven).await;
    own_affairs(&mut rig, &mut driven).await;
    // `an_own_device_can_be_asked` drives it: it needs another account.
    driven.insert(Free::AskOwnDevices);
    // `an_account_can_be_deactivated` drives it: nothing comes after it.
    driven.insert(Free::Deactivate);
    assert_eq!(driven, Free::all().collect(), "every deed was driven");
    rig.stop().await;
}

/// Moves the second space of the rail to its top, while there are two.
async fn arranges(rig: &mut Rig, driven: &mut BTreeSet<Free>) {
    let space = rig.room(SHELF);
    let arranged = ask!(rig, Deed::Free(Free::ArrangeRail), |done| {
        Command::ArrangeSpace { space, to: 0, done }
    });
    assert!(arranged.is_ok(), "{arranged:?}");
    let path = ("PUT", "/account_data/org.matrix.msc3230.space_order");
    did(rig, driven, Free::ArrangeRail, path).await;
}

async fn memberships(rig: &mut Rig, driven: &mut BTreeSet<Free>) {
    let room = rig.room(INVITED);
    ask!(rig, Deed::Free(Free::Join), |done| Command::Join {
        room,
        done
    })
    .expect("it joins");
    did(rig, driven, Free::Join, ("POST", "/join")).await;
    for (free, ask, room, path) in [
        (Free::Accept, MembershipAsk::Accept, WELCOME, "/join"),
        (Free::Decline, MembershipAsk::Decline, UNWANTED, "/leave"),
        (Free::Withdraw, MembershipAsk::Withdraw, KNOCKED, "/leave"),
        (Free::Leave, MembershipAsk::Leave, LEAVING, "/leave"),
    ] {
        let room = rig.room(room);
        let answer = ask!(rig, Deed::Free(free), |done| {
            Command::ChangeMembership(ChangeMembership {
                room,
                ask,
                confirmed: true,
                stop: None,
                reason: None,
                done,
            })
        });
        assert!(answer.is_ok(), "{free:?}: {answer:?}");
        did(rig, driven, free, ("POST", path)).await;
    }

    let answer = ask!(rig, Deed::Free(Free::JoinByLink), |done| {
        Command::Links(LinkCommand::Open {
            href: "https://matrix.to/#/!linked:hs.test?via=hs.test".to_owned(),
            confirmed: true,
            reason: None,
            own: None,
            done,
        })
    });
    assert!(answer.is_ok(), "the link joins: {answer:?}");
    did(
        rig,
        driven,
        Free::JoinByLink,
        ("POST", "/join/!linked:hs.test"),
    )
    .await;
    more_ways_in(rig, driven).await;

    let account = AcctRef::new(1);
    let mut browser = 0;
    for (space, free) in [(SHELF, Free::JoinChild), (ATTIC, Free::LeaveSpace)] {
        browser += 1;
        let context = BrowserContext {
            account,
            space: browser,
        };
        rig.command(Command::OpenHierarchy {
            browser,
            target: SpaceTarget::Room(rig.room(space)),
            account,
            space: browser,
        });
        let permit = hierarchy_permit(Some(context), account, browser).expect("a permit");
        rig.command(Command::PageHierarchy { browser, permit });
        if free == Free::JoinChild {
            let child = |rig: &Rig| rig.children.iter().next().map(|child| child.room);
            let room = rig.until("the space's child", child).await;
            let answer = ask!(rig, Deed::Free(free), |done| Command::JoinChild {
                browser,
                room,
                done
            });
            answer.expect("it joins");
            did(rig, driven, free, ("POST", &format!("/join/{CHILD}"))).await;
        } else {
            let (done, answer) = oneshot::channel();
            rig.command(Command::PrepareLeave { browser, done });
            rig.answer(answer).await.expect("the leave is ready");
            let answer = ask!(rig, Deed::Free(free), |done| Command::LeaveSpace {
                browser,
                rooms: Vec::new(),
                reason: None,
                done
            });
            answer.expect("it leaves");
            did(
                rig,
                driven,
                free,
                ("POST", &format!("/rooms/{ATTIC}/leave")),
            )
            .await;
        }
    }
}

/// The ways into a room that came after the first ones.
async fn more_ways_in(rig: &mut Rig, driven: &mut BTreeSet<Free>) {
    let link = |room: &str| format!("https://matrix.to/#/!{room}:hs.test?via=hs.test");
    let room = rig.room(LEAVING);
    let answer = ask!(rig, Deed::Free(Free::JoinAgain), |done| Command::Rejoin {
        room,
        done
    });
    assert!(answer.is_ok(), "the room left before: {answer:?}");
    let path = format!("/join/{LEAVING}");
    did(rig, driven, Free::JoinAgain, ("POST", &path)).await;

    let (_stopper, stop) = stopper();
    let answer = ask!(rig, Deed::Free(Free::JoinByAddress), |done| {
        Command::Links(LinkCommand::Join {
            href: link("listed"),
            reason: None,
            stop,
            done,
        })
    });
    assert!(answer.is_ok(), "one of several: {answer:?}");
    let path = "/join/!listed:hs.test";
    did(rig, driven, Free::JoinByAddress, ("POST", path)).await;

    let answer = ask!(rig, Deed::Free(Free::AskToJoin), |done| {
        Command::Knock(KnockCommand::Ask {
            place: knocking::Place::Link(link("door")),
            named: None,
            reason: String::new(),
            confirmed: true,
            done,
        })
    });
    assert!(answer.is_ok(), "the request: {answer:?}");
    let path = "/knock/!door:hs.test";
    did(rig, driven, Free::AskToJoin, ("POST", path)).await;

    let (done, found) = oneshot::channel();
    rig.command(Command::RoomPreview(PreviewCommand::Open {
        preview: 1,
        of: PreviewOf::Link(link("previewed")),
        done,
    }));
    let found = rig.answer(found).await;
    assert!(found.is_ok(), "the preview: {found:?}");
    let answer = ask!(rig, Deed::Free(Free::JoinPreviewed), |done| {
        Command::RoomPreview(PreviewCommand::Join { preview: 1, done })
    });
    assert!(answer.is_ok(), "the previewed room: {answer:?}");
    let path = "/join/!previewed:hs.test";
    did(rig, driven, Free::JoinPreviewed, ("POST", path)).await;
}

async fn reports(rig: &mut Rig, driven: &mut BTreeSet<Free>) {
    let row = rig.row(QUIET, "last");
    let person = format!("/users/{CAROL}/report");
    for (subject, path) in [
        (Subject::Room, format!("/rooms/{QUIET}/report")),
        (
            Subject::Event(row),
            format!("/rooms/{QUIET}/report/{}", id("last", QUIET)),
        ),
        (Subject::Sender(row), person.clone()),
        (Subject::Member(rig.user(CAROL)), person),
    ] {
        let room = rig.room(QUIET);
        let answer = ask!(rig, Deed::Free(Free::Report), |done| {
            Command::Report(ReportCommand {
                room,
                subject,
                reason: "spam".to_owned(),
                confirmed: true,
                done,
            })
        });
        assert!(answer.is_ok(), "{subject:?}: {answer:?}");
        did(rig, driven, Free::Report, ("POST", &path)).await;
    }
    let (room, act) = (
        rig.room(QUIET),
        MessagesAct::Report {
            reason: "spam".to_owned(),
        },
    );
    let deed = Deed::Free(Free::ReportSeveral);
    let answers = act_on_messages(rig, room, vec![row], act, deed).await;
    assert_eq!(answers, [Ok(())]);
    let path = format!("/rooms/{QUIET}/report/{}", id("last", QUIET));
    did(rig, driven, Free::ReportSeveral, ("POST", &path)).await;
}

/// Every step of a verification that a command of the window takes: the
/// account asks Carol, starts and calls off, and then Carol asks, starts and
/// the emoji are confirmed.
async fn verifications(rig: &mut Rig, driven: &mut BTreeSet<Free>) {
    let says = |kind: &str| format!("/rooms/{DIRECT}/send/m.key.verification.{kind}/");
    let asks = format!("/rooms/{DIRECT}/send/m.room.message/");
    let about = |request: &str| json!({ "rel_type": "m.reference", "event_id": request });

    let flow = ask!(rig, Deed::Free(Free::AskToVerify), |done| {
        Command::RequestVerification {
            user: OtherUser(user(CAROL)),
            done,
        }
    });
    let flow = flow.expect("Carol is asked");
    did(rig, driven, Free::AskToVerify, ("PUT", &asks)).await;
    // The homeserver numbers the events it takes.
    let request = rig.home.last_sent();
    let ready = json!({
        "from_device": CAROLS, "methods": ["m.sas.v1"], "m.relates_to": about(&request),
    });
    carol_says(rig, 1, "m.key.verification.ready", &ready);
    reaches(rig, flow, "ready").await;
    ask!(rig, Deed::Free(Free::StartEmoji), |done| {
        Command::StartSas { flow, done }
    })
    .expect("it starts");
    did(rig, driven, Free::StartEmoji, ("PUT", &says("start"))).await;
    ask!(rig, Deed::Free(Free::CancelAsk), |done| {
        Command::CancelVerification { flow, done }
    })
    .expect("it is called off");
    did(rig, driven, Free::CancelAsk, ("PUT", &says("cancel"))).await;

    let ask = json!({
        "msgtype": "m.key.verification.request", "body": "Verify me", "to": ME,
        "from_device": CAROLS, "methods": ["m.sas.v1"],
    });
    carol_says(rig, 2, "m.room.message", &ask);
    let flow = rig
        .until("Carol's request", |rig| {
            let asked =
                |step: &VerificationStep| matches!(step, VerificationStep::Requested { .. });
            rig.flows
                .iter()
                .find(|(_, step)| asked(step))
                .map(|(flow, _)| *flow)
        })
        .await;
    ask!(rig, Deed::Free(Free::AcceptAsk), |done| {
        Command::AcceptVerification { flow, done }
    })
    .expect("it is accepted");
    did(rig, driven, Free::AcceptAsk, ("PUT", &says("ready"))).await;
    let start = json!({
        "from_device": CAROLS, "method": "m.sas.v1", "hashes": ["sha256"],
        "key_agreement_protocols": ["curve25519-hkdf-sha256"],
        "message_authentication_codes": ["hkdf-hmac-sha256.v2"],
        "short_authentication_string": ["decimal", "emoji"],
        "m.relates_to": about("$carol2:hs.test"),
    });
    carol_says(rig, 3, "m.key.verification.start", &start);
    reaches(rig, flow, "sas_started").await;
    ask!(rig, Deed::Free(Free::AcceptEmoji), |done| {
        Command::AcceptSas { flow, done }
    })
    .expect("the emoji are accepted");
    did(rig, driven, Free::AcceptEmoji, ("PUT", &says("accept"))).await;
    let key = json!({
        "key": Sas::new().public_key().to_base64(), "m.relates_to": about("$carol2:hs.test"),
    });
    carol_says(rig, 4, "m.key.verification.key", &key);
    reaches(rig, flow, "emoji").await;
    rig.went("PUT", &says("key"), 1).await;
    rig.mark().await;
    ask!(rig, Deed::Free(Free::ConfirmEmoji), |done| {
        Command::ConfirmSas { flow, done }
    })
    .expect("the emoji are confirmed");
    did(rig, driven, Free::ConfirmEmoji, ("PUT", &says("mac"))).await;
    ask!(rig, Deed::Free(Free::CancelAsk), |done| {
        Command::CancelVerification { flow, done }
    })
    .expect("it is called off");
    did(rig, driven, Free::CancelAsk, ("PUT", &says("cancel"))).await;

    let carol = rig.user(CAROL);
    let flow = ask!(rig, Deed::Free(Free::AskMemberToVerify), |done| {
        Command::RequestMemberVerification {
            user: carol,
            shown: None,
            done,
        }
    });
    flow.expect("Carol is asked");
    did(rig, driven, Free::AskMemberToVerify, ("PUT", &asks)).await;
}

/// Does what `ask` asks for, with `word` typed into its question.
async fn deeds(
    rig: &mut Rig,
    driven: &mut BTreeSet<Free>,
    free: Free,
    ask: DeedAsk,
    word: &str,
    wanted: (&str, &str),
) {
    let (command, mut line) = deed_line(ask);
    let command = Command::Deed(command);
    assert_eq!(deed(&command), Some(Deed::Free(free)));
    rig.command(command);
    let begun = rig.answer(line.begun).await;
    assert_eq!(begun, Ok(()), "{free:?}");
    let yes = DeedMove::Confirm {
        typed: word.to_owned(),
        erase: false,
    };
    assert!(line.moves.send(yes).is_ok(), "{free:?}");
    let mut stages = Vec::new();
    while let Some(stage) = line.stages.recv().await {
        stages.push(stage);
    }
    let done = DeedStage::Ended(DeedOutcome::Done);
    assert_eq!(stages.last(), Some(&done), "{free:?}: {stages:?}");
    did(rig, driven, free, wanted).await;
}

/// The account's keys, its device's name and its session.
async fn own_affairs(rig: &mut Rig, driven: &mut BTreeSet<Free>) {
    let kept = ("PUT", "/account_data/m.secret_storage.");
    ask!(rig, Deed::Free(Free::SetUpRecovery), |done| {
        Command::EnableRecovery { done }
    })
    .expect("recovery is set up");
    did(rig, driven, Free::SetUpRecovery, kept).await;
    let key = ask!(rig, Deed::Free(Free::NewRecoveryKey), |done| {
        Command::RenewRecoveryKey { done }
    });
    let key = key.expect("a new key");
    did(rig, driven, Free::NewRecoveryKey, kept).await;
    // It reads the secrets, and uploads the device's signature.
    let key = key.expose().to_owned().into();
    ask!(rig, Deed::Free(Free::UseRecoveryKey), |done| {
        Command::Recover { key, done }
    })
    .expect("the key fits");
    did(
        rig,
        driven,
        Free::UseRecoveryKey,
        ("POST", "/keys/signatures/upload"),
    )
    .await;
    ask!(rig, Deed::Free(Free::ResetIdentity), |done| {
        Command::ResetIdentity {
            by_user: ResetMove::Confirm,
            done,
        }
    })
    .expect("the reset begins");
    did(
        rig,
        driven,
        Free::ResetIdentity,
        ("POST", "/keys/device_signing/upload"),
    )
    .await;

    let mut dialog = name_dialog(rig.handle.acct());
    assert!(dialog.go_on());
    let ask = dialog.ask("Desk".to_owned(), false).expect("a name");
    let answer = ask!(rig, Deed::Free(Free::RenameDevice), |done| {
        Command::RenameDevice(RenameCommand {
            device: None,
            ask,
            done,
        })
    });
    assert!(answer.is_ok(), "{answer:?}");
    did(rig, driven, Free::RenameDevice, ("PUT", "/devices/")).await;
    let mut dialog = name_dialog(rig.handle.acct());
    assert!(dialog.go_on() && dialog.propose_removal());
    let ask = dialog.confirm_removal().expect("the question is open");
    // The mock homeserver keeps every name, so what comes of it says nothing.
    let _named = ask!(rig, Deed::Free(Free::UnnameDevice), |done| {
        Command::RemoveDeviceName(RemoveNameCommand {
            device: None,
            ask,
            done,
        })
    });
    did(rig, driven, Free::UnnameDevice, ("PUT", "/devices/")).await;

    let (done, list) = oneshot::channel();
    rig.command(Command::Devices(DevicesCommand::List { done }));
    let list = rig.answer(list).await.expect("the devices");
    let listed: Vec<_> = list.devices.iter().map(|device| device.key).collect();
    let signs_out = DeedAsk::SignOut { listed, one: None };
    let path = ("POST", "/delete_devices");
    deeds(rig, driven, Free::SignOutDevice, signs_out, "", path).await;

    let cleared = ask!(rig, Deed::Free(Free::ClearTimeZone), |done| {
        Command::Exposure(ExposureCommand::ClearTimeZone { done })
    });
    assert!(cleared, "the time zone goes");
    let path = ("DELETE", "/profile/");
    did(rig, driven, Free::ClearTimeZone, path).await;

    // The mock homeserver has no thread subscriptions, so nothing can go
    // out: all this says is that it is not the setting that holds it back.
    let room = rig.room(QUIET);
    let thread = rig.threads[&room];
    let answer = ask!(rig, Deed::Free(Free::FollowThread), |done| {
        Command::Threads(ThreadCommand::SetSubscription {
            room,
            thread,
            subscribed: true,
            done,
        })
    });
    assert!(
        matches!(answer, Err(ThreadError::Unavailable)),
        "{answer:?}"
    );
    driven.insert(Free::FollowThread);

    let out = ask!(rig, Deed::Free(Free::SignOut), |done| Command::SignOut {
        done
    });
    assert!(out, "it signs out");
    did(rig, driven, Free::SignOut, ("POST", "/logout")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_account_still_joins_leaves_reports_and_verifies() {
    stays_possible("possible", Some(json!(true))).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_whose_setting_cannot_be_read_still_joins_leaves_reports_and_verifies() {
    stays_possible("possible-unread", None).await;
}

/// The same for asking the account's own other device, which only an account
/// with an identity from there can do.
#[tokio::test(flavor = "multi_thread")]
async fn an_own_device_can_be_asked() {
    for value in [Some(json!(true)), None] {
        let mut rig = Rig::start("own-device", true).await;
        rig.read_only(ReadOnlyIs {
            account: value,
            ..ReadOnlyIs::off()
        });
        rig.mark().await;
        let flow = ask!(rig, Deed::Free(Free::AskOwnDevices), |done| {
            Command::RequestOwnVerification { done }
        });
        flow.expect("the other device is asked");
        let mut driven = BTreeSet::new();
        let to = ("PUT", "/sendToDevice/m.key.verification.request/");
        did(&mut rig, &mut driven, Free::AskOwnDevices, to).await;
        rig.stop().await;
    }
}

/// Giving the account up is the user's own affair too.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_can_be_deactivated() {
    for value in [Some(json!(true)), None] {
        let mut rig = Rig::start("deactivated", false).await;
        rig.read_only(ReadOnlyIs {
            account: value,
            ..ReadOnlyIs::off()
        });
        rig.mark().await;
        let mut driven = BTreeSet::new();
        let (ask, path) = (DeedAsk::Deactivate, ("POST", "/account/deactivate"));
        let free = Free::Deactivate;
        deeds(&mut rig, &mut driven, free, ask, DEACTIVATE_WORD, path).await;
        rig.stop().await;
    }
}
