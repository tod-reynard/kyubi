// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How each command of an account waits
//! ([D1360, D1363, D1364, D1369](../../../../docs/architecture.md#decision-records)).
//!
//! Anything that may take long goes through Tasks. Nothing can see from the
//! outside that a new command does not, so each says here how it waits. The
//! `match`es have no catch-all: a command that is added does not compile
//! until somebody has said it, and a job does not without the [`Stop`] that
//! Tasks steers it with.

use super::actor::Command;
use super::broadcast::BroadcastCommand;
use super::exposure::ExposureCommand;
use super::file_facts::OlderPhotosAsk;
use super::history_share::HistoryCommand as ShareCommand;
use super::moderation::ModerationCommand;
use super::quiet::QuietCommand;
use super::steer::Stop;

/// How a command waits.
#[derive(Clone, Copy, Debug)]
pub enum Pace<'a> {
    /// It is answered on this computer.
    Here,
    /// The user waits for it: a request or a few, that go at once.
    Awaited,
    /// It follows what is on screen, or what the user just did there: what is
    /// drawn is loaded, what was read is told. Nobody waits for it.
    Aside,
    /// It is a job, listed in Tasks and steered by this.
    Job(&'a Stop),
    /// It is one step of a job that Tasks lists, whose worker asks for each
    /// step by itself and so stops between two.
    Step,
    /// It may take long, and runs in a way of its own. The account tells of
    /// it, and Tasks lists it by that.
    Told,
}

impl Command {
    /// How it waits.
    #[must_use]
    pub const fn pace(&self) -> Pace<'_> {
        pace(self)
    }
}

const fn pace(command: &Command) -> Pace<'_> {
    match command {
        Command::Moderation(command) => moderation(command),
        Command::Messages(command) => Pace::Job(&command.stop),
        Command::MarkRead(command) => match &command.stop {
            Some(stop) => Pace::Job(stop),
            // One room, as the user leaves or reads it.
            None => Pace::Aside,
        },
        Command::ShareHistory(command) => share(command),
        Command::Broadcast(command) => match command {
            BroadcastCommand::Rooms { .. }
            | BroadcastCommand::Quiet { .. }
            | BroadcastCommand::Carry { .. } => Pace::Here,
            BroadcastCommand::Send(_) => Pace::Step,
        },
        Command::OlderPhotos(ask) => match ask {
            OlderPhotosAsk::Count | OlderPhotosAsk::Stop => Pace::Here,
            OlderPhotosAsk::Check => Pace::Told,
        },
        Command::Exposure(command) => match command {
            ExposureCommand::Read { .. } => Pace::Here,
            ExposureCommand::Check { .. } | ExposureCommand::ClearTimeZone { .. } => Pace::Awaited,
        },
        Command::Quiet(command) => match command {
            QuietCommand::Mute { .. }
            | QuietCommand::Message { .. }
            | QuietCommand::Level { .. }
            | QuietCommand::Room { .. } => Pace::Here,
        },

        // Each of several files that are saved too.
        Command::FetchFile { .. } => Pace::Step,

        Command::FetchMembers(command) => Pace::Job(&command.stop),

        // The keys of a whole backup (D1366, D1368), and an upload, by what
        // its room's send queue says (D1365).
        Command::EnableRecovery { .. }
        | Command::Recover { .. }
        | Command::SendAttachment { .. } => Pace::Told,

        // Read and written on this computer, and what begins or ends.
        Command::CloseTimeline { .. }
        | Command::PrepareAttachment { .. }
        | Command::SameFile(_)
        | Command::DiscardAttachment { .. }
        | Command::CancelUpload { .. }
        | Command::PlayAttachment { .. }
        | Command::DrawCode { .. }
        | Command::ViewDrawing { .. }
        | Command::LocateFile { .. }
        | Command::HeldImagePacks { .. }
        | Command::BrowseTab { .. }
        | Command::IdentityStatus { .. }
        | Command::CountWaiting { .. }
        | Command::WatchRoomFacts { .. }
        | Command::UnwatchRoomFacts { .. }
        | Command::ChangeRoomSettings { .. }
        | Command::RestoreRoomSetting { .. }
        | Command::ResetRoomSettings { .. }
        | Command::TypeRoomSettings { .. }
        | Command::ReloadRoomSettings
        | Command::ReportRoomSettings { .. }
        | Command::DiscardRoomSettings { .. }
        | Command::RefreshRoomSettings
        | Command::WatchSpaceSetting { .. }
        | Command::PinSpace { .. }
        | Command::StartServices { .. }
        | Command::StopServices { .. }
        | Command::OpenHierarchy { .. }
        | Command::CloseHierarchy { .. }
        | Command::JoinedRooms { .. }
        | Command::SpaceEditor { .. }
        | Command::SpaceParentEditor { .. }
        | Command::ReadInvitation { .. }
        | Command::TorCircuits { .. }
        | Command::PutOutSeen(_)
        | Command::DeletionsSeen(_)
        | Command::LookAtReactionUses
        | Command::Saved(_)
        | Command::Drafts(_)
        | Command::CollectNetworkMap { .. }
        | Command::LeaveNetworkMap
        | Command::WatchNetworkPulses { .. }
        | Command::WatchNetworkChanges { .. }
        // It pauses or ends the fetching, which is a task of its own.
        | Command::History(_)
        | Command::Shutdown
        | Command::Stop { .. }
        | Command::Wake => Pace::Here,

        // A message goes to its room's send queue, which is not Tasks'
        // (D1360), and is answered once it is in it.
        Command::SendText { .. }
        | Command::SendSticker(_)
        | Command::SendToBot(_)
        | Command::SendReply { .. }
        | Command::React { .. }
        | Command::ChangeMessage(_)
        | Command::Polls(_)
        | Command::Threads(_)
        | Command::Pins(_)
        // What the user opened or asked for.
        | Command::OpenTimeline { .. }
        | Command::FetchTimelines
        | Command::Paginate { .. }
        | Command::FetchSentEvent { .. }
        | Command::LookForKey { .. }
        | Command::ViewImage { .. }
        | Command::ViewText { .. }
        | Command::PlayFile { .. }
        | Command::PlayImage { .. }
        | Command::PageHierarchy { .. }
        | Command::PreviewChild { .. }
        | Command::PrepareLeave { .. }
        | Command::Focus(_)
        | Command::Members(_)
        | Command::RoomInfo(_)
        | Command::Person(_)
        | Command::RoomPreview(_)
        | Command::Search(_)
        | Command::Links(_)
        | Command::Reach(_)
        | Command::Knock(_)
        | Command::Devices(_)
        | Command::ReadKeyLoss { .. }
        // One room, one person or the account itself.
        | Command::Join { .. }
        | Command::JoinChild { .. }
        | Command::Rejoin { .. }
        | Command::EditSpaceChild { .. }
        | Command::CreateRoom(_)
        | Command::ChangeMembership(_)
        | Command::Invite { .. }
        | Command::RetryInvite { .. }
        | Command::InviteWithoutHistory { .. }
        | Command::Report(_)
        | Command::RequestVerification { .. }
        | Command::RequestOwnVerification { .. }
        | Command::RequestMemberVerification { .. }
        | Command::AcceptVerification { .. }
        | Command::StartSas { .. }
        | Command::AcceptSas { .. }
        | Command::ConfirmSas { .. }
        | Command::CancelVerification { .. }
        | Command::RenewRecoveryKey { .. }
        | Command::ResetIdentity { .. }
        | Command::Identities(_)
        | Command::RenameDevice(_)
        | Command::RemoveDeviceName(_)
        | Command::Deed(_)
        | Command::SignOut { .. } => Pace::Awaited,

        Command::LoadAvatars { .. }
        | Command::LoadPreviews { .. }
        | Command::PreviewTexts { .. }
        | Command::LookAtFiles { .. }
        | Command::Quotes(_)
        | Command::LoadImagePacks { .. }
        | Command::LoadBotCommands { .. }
        | Command::RefreshServerFacts { .. }
        | Command::ArrangeSpace { .. }
        | Command::Receipts(_)
        | Command::ReadElsewhere(_)
        | Command::Unread(_)
        | Command::LookFurther(_) => Pace::Aside,
    }
}

const fn moderation(command: &ModerationCommand) -> Pace<'_> {
    match command {
        ModerationCommand::Act { stop, .. }
        | ModerationCommand::FindMessages { stop, .. }
        | ModerationCommand::FindArrivals { stop, .. }
        | ModerationCommand::DeleteMessages { stop, .. }
        | ModerationCommand::Edit { stop, .. }
        | ModerationCommand::Upgrade { stop, .. }
        | ModerationCommand::EditSeveral { stop, .. } => Pace::Job(stop),
        // A question waits for the first, and somebody for the others.
        ModerationCommand::Plan { .. }
        | ModerationCommand::Own { .. }
        | ModerationCommand::LookUpgrade { .. }
        | ModerationCommand::ReadHistory { .. }
        | ModerationCommand::ResendState { .. }
        // Each asks the homeserver what the store lacks of a room.
        | ModerationCommand::Follow { .. }
        | ModerationCommand::FollowSeveral { .. } => Pace::Awaited,
        ModerationCommand::Person { .. }
        | ModerationCommand::Rights { .. }
        | ModerationCommand::CleanPicture { .. }
        | ModerationCommand::Unfollow { .. } => Pace::Here,
    }
}

const fn share(command: &ShareCommand) -> Pace<'_> {
    match command {
        ShareCommand::Share { .. }
        | ShareCommand::Take { .. }
        | ShareCommand::AheadRooms { .. } => Pace::Awaited,
        ShareCommand::Visited { .. } => Pace::Aside,
        ShareCommand::NotNow { .. }
        | ShareCommand::Left { .. }
        | ShareCommand::KeepMissing { .. } => Pace::Here,
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;

    use super::super::mark_read::MarkRead;
    use super::super::steer::stopper;
    use super::*;

    fn marking(stop: Option<Stop>) -> Command {
        Command::MarkRead(MarkRead {
            rooms: Vec::new(),
            alone: false,
            turn: None,
            stop,
            done: mpsc::unbounded_channel().0,
        })
    }

    /// Many rooms that are marked read are a job, which names what steers
    /// it; one alone has nothing that could.
    #[test]
    fn a_job_names_what_steers_it() {
        let (_stopper, stop) = stopper();
        assert!(matches!(marking(Some(stop)).pace(), Pace::Job(_)));
        assert!(matches!(marking(None).pace(), Pace::Aside));
    }
}
