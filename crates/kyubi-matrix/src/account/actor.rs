// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account actor: the tokio tasks that own one account's `Client`, its
//! `SyncService`, its `RoomListService` and its open `Timeline`s, and talk to
//! the UI over channels
//! ([architecture.md](../../../docs/architecture.md#runtimes-and-threads)).
//!
//! The UI sends [`Command`]s through an [`AccountHandle`] and drains
//! [`AccountEvent`]s: the account's state, and room-list and timeline
//! changes as `VectorDiff`s of kyubi-owned [`RoomEntry`]s and
//! [`TimelineRow`]s. No SDK type, stream or tokio handle reaches a view.
//!
//! The code here is async glue and conversion only (D18): it awaits SDK
//! calls, converts what they return with [`super::rows`] and forwards it.
//! It makes no decision over the data. The account's state is the core's
//! (`kyubi_core::account_state`, verification.md §18): the sync task, the
//! session task and the shutdown each hand what happened to the account's
//! [`StateCell`], which asks the core for the next state and publishes it.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eyeball_im::VectorDiff;
use futures_util::StreamExt as _;
use kyubi_core::attachment::Unstrippable;
use kyubi_core::bot_button::Why;
use kyubi_core::identity_reset::OwnKeysInput;
use kyubi_core::invite::{self, InviteAction, InviteInput, PendingInvites};
use kyubi_core::key_backup::stays_here;
use kyubi_core::key_verification::{self, FlowAction, Party, RequestPermit, RequestStep};
use kyubi_core::levels::RoomLevel;
use kyubi_core::long_message::Encryption;
use kyubi_core::message_arrivals::Came;
use kyubi_core::notify::SharedEvent;
use kyubi_core::own_master::NamedKey;
use kyubi_core::quick_reactions::{Counting, counting};
use kyubi_core::same_file::{SameFileFacts, SameFilePermit, same_file_for_all, same_file_permit};
use kyubi_core::send::{PrivacyRead, SendPermit};
use kyubi_core::timeline::{DiffKind, asks_for_first_screen, refills_first_screen};
use kyubi_decoder::{Decoder, Palette};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::encryption::identities::RequestVerificationError;
use matrix_sdk::encryption::verification::{SasState, SasVerification, VerificationRequest};
use matrix_sdk::event_handler::EventHandlerHandle;
use matrix_sdk::room::reply::ReplyError;
use matrix_sdk::ruma::api::client::room::get_room_event;
use matrix_sdk::ruma::events::Mentions;
use matrix_sdk::ruma::events::key::verification::request::ToDeviceKeyVerificationRequestEvent;
use matrix_sdk::ruma::events::receipt::ReceiptThread;
use matrix_sdk::ruma::events::room::message::{
    MessageType, OriginalSyncRoomMessageEvent, RoomMessageEventContentWithoutRelation,
};
use matrix_sdk::ruma::events::space::child::SyncSpaceChildEvent;
use matrix_sdk::ruma::events::sticker::StickerEventContent;
use matrix_sdk::ruma::presence::PresenceState;
use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk::{Client, Room, RoomState};
use matrix_sdk_ui::room_list_service::filters::{BoxedFilterFn, new_filter_non_left};
use matrix_sdk_ui::room_list_service::{RoomListItem, RoomListLoadingState};
use matrix_sdk_ui::spaces::{SpaceFilter, SpaceService};
use matrix_sdk_ui::sync_service::{State as SyncState, SyncService};
use matrix_sdk_ui::timeline::{
    EventTimelineItem, Timeline, TimelineBuilder, TimelineFocus, TimelineItem,
    TimelineReadReceiptTracking,
};
use secrecy::SecretString;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tracing::Instrument as _;

use super::arrivals;
use super::attachments::{
    self, Answering, Attachment, AttachmentSend, Drawn, FileRelation, Item, Items, NotSent,
    PrepareError, Review, RoomAttachments,
};
use super::avatars::{AvatarAsk, AvatarImage, AvatarKey, AvatarWant, Avatars, Profile};
use super::backup_rooms::{self, BackupParts};
use super::bots::{BotCommandSend, Bots, ButtonPress, Invocation, Listing, RoomCommands};
use super::broadcast::{
    self as broadcasts, BroadcastCommand, BroadcastError, BroadcastSend, Queued, Ready, SEND_WAIT,
    file_wait,
};
use super::buttons::{Allowed, Buttons, UnderWay, off_text};
use super::crypto::{
    self, Agreed, BackupStatus, CryptoError, CryptoOutcome, DeviceStatus, Flow, FlowKey,
    FlowOutcome, IdentityOutcome, Incoming, InviteKey, Invitee, OtherUser, RecoveryKey,
    RecoveryOutcome, RecoveryStatus, VerificationStep,
};
use super::deed::{self, DeedCommand};
use super::deleting;
use super::device::{self, RemoveNameCommand, RenameCommand};
use super::devices::{self, DevicesCommand};
use super::downloads::{Downloads, FileKey, NotFetched, ReceivedFile};
use super::drafts::{Answers, DraftCommand, DraftStore, FoundReply, GivenDraft};
use super::edits::{self, Change, ChangeMessage, RedactRights, RightsWatch};
use super::encrypted_state::{self, TurnsOn};
use super::everyone::MentionMarks;
use super::exposure::{self, ExposureCommand};
use super::facts::{RoomFactsData, SendType, ServerFactsData};
use super::file_facts::{FileAnswer, FileLooks, FileWant, OlderPhotos, OlderPhotosAsk};
use super::filter::{self, TimelineClaims};
use super::focused::{FocusCommand, FocusEvent, FocusTarget, Focused};
use super::heard::Heard;
use super::held::{self, Held, HeldSends};
use super::history::{self, History, HistoryCommand, HistoryNow, Loads, ProfileIndexes};
use super::history_share::ahead::{AheadNote, AheadRun, LackingKeys};
use super::history_share::offers::OfferedHistory;
use super::history_share::{
    self, History as Sharing, HistoryCommand as ShareCommand, HistoryParts,
};
use super::identities::{Identities, IdentityCommand, IdentityNotice};
use super::identity_reset::{self, RecoveryAct, ResetMove, ResetReport};
use super::image_packs::{ImagePack, PackImage, Packs};
use super::key_export::{self, KeyFileCommand, KeyFileError};
use super::knocking::{self, KnockCommand, Place};
use super::late;
use super::levels::Levels;
use super::linked::Linked;
use super::links::{self, LinkCommand, LinkedEvent};
use super::long_messages::{self, Composed, LongMessage, TextFile, TooLarge};
use super::mark_read::{MarkRead, MarkReader};
use super::members::{Members, MembersCommand, MembersEvent};
use super::membership::{self as room_membership, ChangeMembership, Invitation};
use super::mentions::{self, DraftText};
use super::message_acts::{self, MessagesAct, MessagesCommand};
use super::message_index::{Following, MessageIndex};
use super::moderation::{Failure, Moderation, ModerationCommand, ModerationEvent, Stop};
use super::network_changes;
use super::network_map::{self, NetworkMapSnapshot, NetworkPulse};
use super::network_members::{self, FetchMembers, FetchedLists};
use super::new_room::{self, CreateRoom};
use super::notify::{self, NotifyFacts, ProfileIds, ReadPart, ThreadsActive};
use super::own_deleted::{self, DeletedByOther, OwnDeleted};
use super::own_reads::KeptNews;
use super::own_users::ProfileUsers;
use super::person::{People, PersonCommand, PersonEvent};
use super::pictures::Pictures;
use super::pins::{PinCommand, PinEvent, Pins};
use super::polls::{PollCommand, PollWatch, Polls};
use super::previews::{PlayAnswer, PlayWant, PreviewAnswer, PreviewKey, PreviewWant, Previews};
use super::put_out::{self, OutOf, PutOut};
use super::quiet::{self, Mutes, Quiet, QuietCommand, Shown};
use super::quotes::{QuoteCommand, answer_mentions};
use super::reach::{OwnAsked, ReachStep, Reaches};
use super::reaction_uses::{self, ReactionUses};
use super::reactions::{self, Reacted};
use super::read_only::{self, ReadOnly};
use super::read_together::{self, ReadElsewhere, ReadThere};
use super::readers::{MemberChanges, ReadBy, next_members, person_in};
use super::receipts::{ReceiptCommand, Receipts, Receiving};
use super::received;
use super::recovering;
use super::removal::KeyLossFacts;
use super::reporting::{self, ReportCommand, Subject};
use super::requests::{self, Answered, Requests, RoomRequests};
use super::resend_state::Invited;
use super::room_info::{RoomInfoCommand, RoomInfoEvent, RoomInfos};
use super::room_preview::{self, PreviewCommand, PreviewOf, PreviewState, RoomPreviews};
use super::room_settings::{
    Discarded, LookupFor, OwnPlace, RoomChange, RoomEditKind, RoomSettingValues, RoomSettingsError,
    RoomSettingsLookups, SealedRooms, SpaceSetting, TypedText, read_inputs, read_inputs_for,
};
use super::rows::{
    self, Keys, Person, RoomActivity, RoomEntry, RoomKey, RowKey, SpaceTab, TimelineRow, UserKey,
};
use super::runtime::spawn_owner;
use super::same_file::{self, SameFile, SameFileAsk, SameReview};
use super::sealed_changes::{NewKeys, SealedChanges};
use super::search::{self, SearchCommand, SearchEvent, Searches};
use super::send_as::{Asked, Confirms, SendAs, SendChecks, SendRefusal, Target, read_as};
use super::services::ServiceStart;
use super::space_children::space_children;
use super::space_edits::{self, EditorLocal, SpaceEdit, SpaceEditError};
use super::space_list;
use super::spaces::{
    self, ChildPreview, Hierarchies, HierarchyError, HierarchyUpdate, JoinedRoom, LeaveRoom,
    SpaceRef, SpaceTarget,
};
use super::steer::Turns;
use super::streams::Streamed;
use super::texts::{NoText, TextHead, TextWant, Texts, WholeText};
use super::threads::ThreadKeys;
use super::threads::{
    Roots, ThreadCommand, ThreadError, ThreadEvent, ThreadKey, ThreadMessage, Threads, next_generic,
};
use super::tor_service::{AccountTor, CircuitAsker, Hop};
use super::trust::{self, Compared, TrustStore};
use super::typing::Typists;
use super::unread::{self, UnreadCommand};
use super::uploads::{Follower, UploadNow, Uploads};
use super::waits::{SlowWaits, WaitNow, WaitsFor};
use super::{BackupDownload, ReceiveFrom, Threading};
use crate::fault::{self, Cause, Fault};
use crate::key_pool::{self, KeyLookup, KeyPool, Seat};
use crate::log_events;
use crate::reason::Reason;
use crate::storage::{AcctId, SecretStore, StoreKey, StoredSession};

mod bridge;
#[cfg(test)]
mod forward_tests;
mod gate;
mod halt;
mod own_keys;
mod quoted;
mod rail;
mod resend;
mod restart;
mod session;
mod space_lists;
mod space_settings;
mod state;
pub(super) mod sync;

use gate::GateInputs;
pub use gate::{FactsTimer, SERVER_FACTS_PERIOD};
pub use halt::{Halt, Halts};
pub use kyubi_core::sync_restart::RestartBounds;
use rail::Rail;
use resend::Resend;
use restart::{Restart, SyncSignal};
use session::SessionTask;
use space_lists::SpaceLists;
pub use state::{AccountState, StateCell, Stepped, state_name};
use sync::AccountSync;

/// A command from the UI.
#[derive(Debug)]
pub enum Command {
    /// Open the live timeline of a room and stream its rows, with the claim
    /// set its filter is built around
    /// ([`crate::account::filter`]). Opening a room whose timeline is open
    /// with the same claim set sends its rows again; with another claim set
    /// the timeline is built again, and its rows come with new keys.
    ///
    /// The rows are those the account's store holds. Nothing is asked of
    /// the homeserver before [`Command::FetchTimelines`].
    OpenTimeline {
        /// The room.
        room: RoomKey,
        /// The claims of the modules active for the room.
        claims: TimelineClaims,
    },
    /// Close a room's live timeline, which no panel shows any more: its
    /// rows stop, and the room leaves the account's room subscriptions
    /// (`subscribe_rooms`) at the next [`Command::FetchTimelines`]. Opened
    /// again, it is built anew, its rows under new keys. A room whose
    /// timeline is not open is left as it is.
    CloseTimeline {
        /// The room.
        room: RoomKey,
    },
    /// Ask the homeserver for what the timelines opened since the last such
    /// command lack: their first screen and their rooms' members. The room
    /// subscriptions follow what is open, which starts the sync request
    /// anew where they changed. With nothing opened or closed since, it asks
    /// nothing.
    ///
    /// It is a command of its own so that the UI can say when: one action
    /// may open and close timelines of several accounts, and their
    /// homeservers are not asked in one instant (D11, D332, B472).
    FetchTimelines,
    /// Load older rows of a room's open timeline: [`PAGE`] events back
    /// (`Timeline::paginate_backwards`), on a task of its own so the
    /// commands after it are not held up. The rows arrive as ordinary
    /// diffs. The answer says how the request ended, a room whose timeline
    /// is not open included: the UI asks when the core's `PageWatch` says
    /// so and reports every answer to it (verification.md §36, TL-11 to
    /// TL-13).
    Paginate {
        /// The room.
        room: RoomKey,
        /// Answered when the page is loaded or the request failed.
        done: oneshot::Sender<PageAnswer>,
    },
    /// Ask the account's homeserver for a row's event as it was sent
    /// (`GET /rooms/{roomId}/event/{eventId}`, egress row 1), on a task of
    /// its own, so the commands after it are not held up. For an encrypted
    /// event that is the `m.room.encrypted` event the account decrypted,
    /// which the SDK does not keep once it has decrypted it: the source
    /// panel shows it beside the decrypted event (D136). The UI names the
    /// row, never the event; the room's timeline must be open.
    FetchSentEvent {
        /// The room.
        room: RoomKey,
        /// The row.
        row: RowKey,
        /// Answered with the event, or why there is none.
        done: oneshot::Sender<SentEvent>,
    },
    /// Ask the account's own key backup for the key of an undecryptable
    /// row, because the user asked for it (D773).
    LookForKey {
        /// The room.
        room: RoomKey,
        /// Which of the room's open timelines shows the row.
        shown_in: ShownIn,
        /// The row.
        row: RowKey,
        /// Answered when the request has ended, or why there was none.
        done: oneshot::Sender<KeyLookup>,
    },
    /// Send a text message through the room's timeline and send
    /// queue, under the send-as check (`super::send_as`). The reply comes
    /// once the message is queued, with its local echo in the timeline.
    SendText {
        /// The composer's account, and the user's confirmation.
        send_as: SendAs,
        /// The room; its timeline must be open.
        room: RoomKey,
        /// The text, and whom it mentions.
        body: DraftText,
        /// Answered when queued.
        done: oneshot::Sender<Result<(), SendError>>,
    },
    /// A step of sending one message to several rooms, for this account
    /// alone (`super::broadcast`, D132).
    Broadcast(BroadcastCommand),
    /// Run `kyubi-media`'s processing step on a file the user attached in
    /// a room's panel, on a task of its own, and keep the item for a
    /// [`Command::SendAttachment`] (`super::attachments`). Nothing leaves
    /// the machine. The answer is what the review panel shows.
    PrepareAttachment {
        /// The room the panel shows.
        room: RoomKey,
        /// The thread, for a file attached in a thread's panel: its settings
        /// are a thread's.
        thread: Option<ThreadKey>,
        /// The file as the user gave it.
        attachment: Attachment,
        /// Whether the review panel asks for original quality; `None` before
        /// the user touched its toggle, and the room's
        /// `privacy.attachments.original_quality` is taken.
        original_quality: Option<bool>,
        /// Answered when the step has run.
        done: oneshot::Sender<PrepareOutcome>,
    },
    /// Upload a prepared item and queue its media event, under the send-as
    /// check and the core's attachment permit (AT-6, AT-7). The item is
    /// kept until it is queued, so the user can confirm or try again.
    SendAttachment {
        /// The composer's account, and the user's confirmation.
        send_as: SendAs,
        /// The room; its timeline, or its thread's, must be open.
        room: RoomKey,
        /// The context of the panel it is sent from, or of the row it
        /// answers.
        target: Target,
        /// The thread it goes to.
        thread: Option<ToThread>,
        /// The row it answers, of the room's timeline or of the thread's.
        answers: Option<RowKey>,
        /// What the user chose in the review panel.
        send: AttachmentSend,
        /// Whether it notifies the person it answers: the bell's choice for
        /// such a reply (D695).
        notify: bool,
        /// Whether the user confirmed answering a pooled row.
        confirmed: bool,
        /// Answered when queued.
        done: oneshot::Sender<Result<(), SendError>>,
    },
    /// Ask whether a received file may be forwarded as it is, and keep it
    /// for a [`Command::SendAttachment`] if so (`super::same_file`, D1372).
    /// Nothing is fetched, and nothing leaves the machine.
    SameFile(SameFileAsk),
    /// Forget a prepared item the user dropped.
    DiscardAttachment {
        /// Its handle.
        item: u64,
    },
    /// The avatars that one frame draws and the UI has no image of. Each that
    /// is asked for is loaded only as `privacy.media.autoload` and the
    /// homeserver's settings allow (`kyubi_core::egress::media_loads`), and
    /// is answered with [`AccountEvent::Avatar`]; one that is held back or
    /// fails is not answered. What the last frame drew goes first, and where
    /// too many wait the oldest are put off
    /// ([`AccountEvent::AvatarsPutOff`], D1155).
    LoadAvatars {
        /// The avatars, and the room each is shown for.
        asks: Vec<AvatarAsk>,
    },
    /// Load the previews of images the UI draws. Each is loaded only as
    /// `kyubi_core::egress::preview_fetch` and `media_loads` allow, and is
    /// answered with [`AccountEvent::Preview`], also when it does not load.
    LoadPreviews {
        /// The previews, and the room each is shown in.
        wants: Vec<PreviewWant>,
    },
    /// Draw code blocks tagged `svg` that the UI shows (D932). Each is drawn
    /// only as `media_loads` allows, and is answered with
    /// [`AccountEvent::Preview`], also when it is not.
    DrawCode {
        /// The code blocks.
        wants: Vec<super::drawings::CodeWant>,
    },
    /// Load the beginnings of the text files whose cards the UI draws (D570).
    /// Each is loaded only as `kyubi_core::text_file::text_fetch` and
    /// `media_loads` allow, and is answered with
    /// [`AccountEvent::TextPreview`], also when it does not load.
    PreviewTexts {
        /// The files, and the room each is shown in.
        wants: Vec<TextWant>,
    },
    /// Look at the files of messages the UI draws for what they give away
    /// (D580). Each is looked at only as `kyubi_core::exposure::look` says,
    /// and is answered with [`AccountEvent::FileFacts`], also when it is not.
    LookAtFiles {
        /// The files, the room each is shown in, and whether the user asked.
        wants: Vec<FileWant>,
    },
    /// Ask the account's homeserver for a message that a reply answers and
    /// this device does not hold (`super::quotes`, D690).
    Quotes(QuoteCommand),
    /// Count, check or stop checking the account's own older pictures
    /// (D584). Answered with [`AccountEvent::OlderPhotos`].
    OlderPhotos(OlderPhotosAsk),
    /// Take an upload back, with the message that shows it. Answered with
    /// [`AccountEvent::Upload`] once that is done.
    CancelUpload {
        /// Its number, as the event names it.
        id: u64,
    },
    /// Say where the newest message of a room is that holds a file which was
    /// looked at, for the UI to go to it.
    LocateFile {
        /// The file.
        file: FileKey,
        /// The room.
        room: RoomKey,
        /// Answered with the room and the message's place, or `None` where
        /// the account has no such message any more.
        done: oneshot::Sender<Option<(RoomKey, LinkedEvent)>>,
    },
    /// Read the image packs a room's custom emoji and stickers come from
    /// (`super::image_packs`, D511). Answered with
    /// [`AccountEvent::ImagePacks`] at once, and again when asking the
    /// homeserver for the older-named ones brought any.
    LoadImagePacks {
        /// The room.
        room: RoomKey,
        /// Whether nobody asked for them: a reaction was drawn that they
        /// name.
        drawn: bool,
    },
    /// The same from what the account holds alone, for a most used reaction
    /// that may be one (D515): nothing is asked of the homeserver.
    HeldImagePacks {
        /// The room.
        room: RoomKey,
    },
    /// Send a pack's picture as a sticker, under the send-as check.
    SendSticker(StickerSend),
    /// Read the commands the bots of a room describe (`super::bots`, D920).
    /// Answered with [`AccountEvent::BotCommands`] at once, and again when
    /// asking the homeserver changed them.
    LoadBotCommands {
        /// The room.
        room: RoomKey,
    },
    /// Send a bot's command, as a message or without one, under the send-as
    /// check (D920).
    SendToBot(BotCommandSend),
    /// Show this tab's rooms in [`AccountEvent::TabRooms`]: the rooms
    /// outside any space, or one joined space's rooms (the navigator, D38).
    /// Nothing leaves the machine: the tab is an SDK room-list filter over
    /// what sync already holds.
    BrowseTab {
        /// The tab.
        tab: Tab,
    },
    /// Join a room the account was invited to. An invitee's client must be
    /// the one that joins for it to accept the inviter's MSC4268 history
    /// bundle.
    Join {
        /// The room.
        room: RoomKey,
        /// Answered when joined.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Invite a user, sharing the room's history first (MSC4268). A failed
    /// invite is kept as an [`AccountEvent::InviteFailed`] until
    /// [`Command::RetryInvite`] or [`Command::InviteWithoutHistory`] (Q70):
    /// an invite goes out without history only by that choice. What each of
    /// the three commands sends is `kyubi_core::invite`'s decision.
    Invite {
        /// The room.
        room: RoomKey,
        /// Whom to invite.
        user: Invitee,
        /// Why, which the person and everyone in the room can read (D463).
        /// A failed invite keeps it for the next try.
        reason: Option<Reason>,
        /// What the user agreed to, where the answer before was
        /// [`CryptoError::AsksOwn`]. A failed invite keeps it too.
        own: Option<OwnAsked>,
        /// Answered when sent, or with [`CryptoError::AsksOwn`] when it was
        /// not, or with [`CryptoError::ReasonNotSent`] when
        /// it was sent without its reason, or with
        /// [`CryptoError::InviteFailed`], or
        /// with [`CryptoError::OutOfInviteKeys`] when nothing was sent, or
        /// with [`CryptoError::UnknownRoom`], keeping nothing, when the key
        /// names no room the account knows.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Send a failed invite again, sharing history again (Q70).
    RetryInvite {
        /// The failed invite.
        invite: InviteKey,
        /// Answered when sent, or with [`CryptoError::InviteFailed`], or
        /// with [`CryptoError::UnknownInvite`] when the key names no failed
        /// invite.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Send a failed invite without sharing history (Q70).
    InviteWithoutHistory {
        /// The failed invite.
        invite: InviteKey,
        /// Answered when sent, or with [`CryptoError::InviteFailed`], or
        /// with [`CryptoError::UnknownInvite`] when the key names no failed
        /// invite.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Ask another user to verify: fetch their identity from the account's
    /// homeserver (`/keys/query`), then send the request in the direct room
    /// shared with them (`UserIdentity::request_verification`; the spec has
    /// two users verify in a room). With no such room the answer is
    /// [`CryptoError::NoDirectRoom`] and nothing is made or sent, until the
    /// wait of D47 is built. The answer names the new flow, whose steps
    /// follow as [`AccountEvent::Verification`] from the other side's
    /// acceptance on.
    RequestVerification {
        /// The other user.
        user: OtherUser,
        /// Answered with the flow once the request is sent.
        done: oneshot::Sender<FlowOutcome>,
    },
    /// Ask the account's own other devices to verify this one: fetch the
    /// account's identity and devices from its homeserver (`/keys/query`),
    /// then send the request to each device the identity has signed, by
    /// to-device message (`UserIdentity::request_verification`). With no
    /// such device the answer is [`CryptoError::NoOtherDevice`], and while
    /// a verification between the account's devices is going it is
    /// [`CryptoError::AlreadyVerifying`]; no request is sent then. Once the flow is done the SDK asks the other device
    /// for the account's secrets, the backup's key among them, and with it
    /// downloads the backup as after [`Command::Recover`].
    RequestOwnVerification {
        /// Answered with the flow once the request is sent.
        done: oneshot::Sender<FlowOutcome>,
    },
    /// Whether the account trusts another user's identity, from the
    /// account's own store; nothing is sent.
    IdentityStatus {
        /// The other user.
        user: OtherUser,
        /// Answered with the status.
        done: oneshot::Sender<IdentityOutcome>,
    },
    /// [`Command::RequestVerification`] for a user the UI names by the
    /// actor's key, as a members view does: the actor finds the user ID,
    /// which never reaches the UI. A key the actor did not make is answered
    /// with [`CryptoError::UnknownUser`], and nothing is sent.
    RequestMemberVerification {
        /// The other user, as the actor interned them.
        user: UserKey,
        /// The identity a notice showed, where the user asks from one
        /// (D870): nothing is sent where it is another one by now.
        shown: Option<kyubi_core::identity_change::Seen>,
        /// Answered with the flow once the request is sent.
        done: oneshot::Sender<FlowOutcome>,
    },
    /// Accept an incoming verification request. This command and the four
    /// after it are answered with [`CryptoError::NotAllowed`], and send
    /// nothing, when the flow does not take them at the step it has reached
    /// (`kyubi_core::key_verification`).
    AcceptVerification {
        /// The flow.
        flow: FlowKey,
        /// Answered when the acceptance is sent.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Start emoji (SAS) verification on a ready flow.
    StartSas {
        /// The flow.
        flow: FlowKey,
        /// Answered when the start is sent.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Accept the emoji verification the other side started.
    AcceptSas {
        /// The flow.
        flow: FlowKey,
        /// Answered when the acceptance is sent.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Confirm that the emoji match. Answered with
    /// [`CryptoError::OtherEmoji`], and the flow cancelled, when those shown
    /// are not those of the comparison it would confirm (KV-26).
    ConfirmSas {
        /// The flow.
        flow: FlowKey,
        /// The emoji the user saw, by their numbers (`SasEmoji::number`).
        shown: Vec<u8>,
        /// Answered when the confirmation is sent.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Cancel a verification flow, for example because the emoji differ.
    CancelVerification {
        /// The flow.
        flow: FlowKey,
        /// Answered when the cancellation is sent.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Set up recovery: secret storage and a backup. The answer carries the
    /// recovery key, the one time it is given out; kyubi never stores it.
    EnableRecovery {
        /// Answered with the recovery key once every key is backed up.
        done: oneshot::Sender<RecoveryOutcome>,
    },
    /// Make a new recovery key for recovery that is set up, with
    /// `Recovery::reset_key`: the identity and the backup stay, and the old
    /// key stops working. Answered with [`CryptoError::NoRecovery`] where
    /// this device does not hold every secret.
    RenewRecoveryKey {
        /// Answered with the new key, the one time it is given out.
        done: oneshot::Sender<RecoveryOutcome>,
    },
    /// The user's next move in a reset of the account's identity (D390,
    /// `super::identity_reset`). Where the reset stands comes as
    /// [`AccountEvent::IdentityReset`], and the new recovery key at its end
    /// as [`AccountEvent::NewRecoveryKey`].
    ResetIdentity {
        /// The move.
        by_user: ResetMove,
        /// Answered once the move is taken or refused, not when the reset
        /// ends.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Recover this device with the recovery key: import the cross-signing
    /// keys and the backup key from secret storage. The SDK then downloads
    /// the whole backup once (`OneShot`, accounts-and-crypto.md, Backups and
    /// their download) before it answers.
    Recover {
        /// The recovery key the user typed.
        key: SecretString,
        /// Answered when recovered.
        done: oneshot::Sender<CryptoOutcome>,
    },
    /// Reply to a row with a text message, through the room's
    /// timeline (`Timeline::send_reply`), under the send-as check. A row
    /// shown from the key pool is refused unless `confirmed`, and so is a
    /// reply in a thread whose root is, unless `thread` says that this was
    /// confirmed: the core's `needs_confirmation` (KS-24).
    SendReply {
        /// The composer's account, and the user's confirmation.
        send_as: SendAs,
        /// The room; its timeline must be open, or the thread's.
        room: RoomKey,
        /// The thread, for a row of a thread's timeline: the reply stands in
        /// the thread and answers that message of it (D1437).
        thread: Option<ToThread>,
        /// The row replied to.
        row: RowKey,
        /// The context of the panel the row was selected in.
        target: Target,
        /// The text, and whom it mentions.
        body: DraftText,
        /// Whether it notifies the person it answers: the bell's choice for
        /// this reply (D695).
        notify: bool,
        /// Whether the user confirmed acting on a pooled row.
        confirmed: bool,
        /// Answered when queued.
        done: oneshot::Sender<Result<(), SendError>>,
    },
    /// Send a reaction to a row, or take back the account's own that mean
    /// the same (D513), asking the core as [`Command::SendReply`] does.
    React {
        /// The panel's account, and the user's confirmation.
        send_as: SendAs,
        /// The room; its timeline must be open, or the thread's.
        room: RoomKey,
        /// The thread, for a row of a thread's timeline (D614).
        thread: Option<ThreadKey>,
        /// The row reacted to.
        row: RowKey,
        /// The context of the panel the row was selected in.
        target: Target,
        /// The reaction key, such as an emoji.
        key: String,
        /// Whether the user confirmed acting on a pooled row.
        confirmed: bool,
        /// Answered when the reaction is queued or removed.
        done: oneshot::Sender<Result<(), SendError>>,
    },
    /// Edit or delete a message of a room's or a thread's open timeline
    /// (`super::edits`, D250), under the send-as check.
    ChangeMessage(ChangeMessage),
    /// Count what of the account waits to be sent, in every room, for the
    /// question before it is paused (D594).
    CountWaiting {
        /// Answered with how many messages, edits, reactions and deletions
        /// wait.
        done: oneshot::Sender<usize>,
    },
    /// Read the account's server facts again and send
    /// [`AccountEvent::ServerFacts`] if they differ from the last ones sent
    /// (features-and-mscs.md, When the gate is re-evaluated). The UI sends
    /// it when the account starts and after a module endpoint answers
    /// `M_UNRECOGNIZED`; the actor repeats it with the same inputs when
    /// sync recovers from an error.
    RefreshServerFacts {
        /// The account's network policy, carried into the facts.
        policy: kyubi_core::egress::NetworkPolicy,
        /// The `/capabilities` keys the compiled-in modules' gates name.
        /// Empty, as for every first-release module, makes no request.
        capabilities: Vec<String>,
    },
    /// Send [`AccountEvent::RoomFacts`] for a room now and whenever its
    /// state changes (create, power levels, encryption, join rules,
    /// tombstone), until [`Command::UnwatchRoomFacts`]. Read from local
    /// state only: watching sends nothing.
    WatchRoomFacts {
        /// The room.
        room: RoomKey,
        /// The types whose required power levels the facts carry.
        send: Vec<SendType>,
        /// The room-scope settings to resolve for the room (D54): sent as
        /// [`AccountEvent::RoomSettings`] now and whenever the room's
        /// settings inputs change or [`Command::RefreshRoomSettings`] asks.
        /// Empty, or an account started without a lookup route, sends none.
        settings: Vec<String>,
    },
    /// Change a room's or a space's own settings (D146), and resolve every
    /// watched room's settings again.
    ChangeRoomSettings {
        /// The room or space.
        room: RoomKey,
        /// The changes, applied together.
        changes: Vec<RoomChange>,
        /// Told once the change is on disk and in force.
        done: oneshot::Sender<Result<(), RoomSettingsError>>,
    },
    /// Take away what rooms and spaces set for one setting (D592), and
    /// resolve every watched room's settings again.
    RestoreRoomSetting {
        /// The setting.
        key: String,
        /// The rooms and spaces.
        rooms: Vec<OwnPlace>,
        /// Told in how many of them it was taken away, once that is on disk
        /// and in force.
        done: oneshot::Sender<usize>,
    },
    /// Take away everything a room or a space sets of its own, and resolve
    /// every watched room's settings again.
    ResetRoomSettings {
        /// The room or space.
        room: RoomKey,
        /// Told once the change is on disk and in force.
        done: oneshot::Sender<Result<(), RoomSettingsError>>,
    },
    /// Take `typed`, a text the user edited outside kyubi, as everything a
    /// room or a space sets of its own (D622), and resolve every watched
    /// room's settings again.
    TypeRoomSettings {
        /// The room or space.
        room: RoomKey,
        /// The text.
        typed: TypedText,
        /// Told once it is on disk and in force.
        done: oneshot::Sender<Result<(), RoomSettingsError>>,
    },
    /// Read the account's sealed room settings again: another program may
    /// have changed them.
    ReloadRoomSettings,
    /// Have the settings store report where the values of a room's or a
    /// space's settings come from, for the settings editor. Read from local
    /// state only: it sends nothing.
    ReportRoomSettings {
        /// The room or space.
        room: RoomKey,
        /// Told once the report is there.
        done: oneshot::Sender<Result<(), RoomSettingsError>>,
    },
    /// Set the account's room settings aside and start again without any:
    /// what the user does about ones that cannot be read.
    DiscardRoomSettings {
        /// Told once none is in force, or the file could be read after all.
        done: oneshot::Sender<Result<Discarded, RoomSettingsError>>,
    },
    /// Resolve every watched room's settings again: the settings changed.
    RefreshRoomSettings,
    /// Report what a setting is in every space the account has joined, as
    /// [`AccountEvent::SpaceSettings`], now and whenever it may have changed
    /// (D450). Read from local state only: watching sends nothing. An
    /// account started without a lookup route reports none.
    WatchSpaceSetting {
        /// The setting.
        key: String,
    },
    /// Move a space to a place on the space rail (D940), as the core
    /// arranges it. With `interface.navigator.share_space_order` on, the order of
    /// top-level spaces goes to the account's homeserver too. A place or a
    /// space that is not on the rail changes nothing.
    ArrangeSpace {
        /// The space.
        space: RoomKey,
        /// Its place afterwards, from 0.
        to: usize,
        /// Told once the move is on disk, and the rail reported with it.
        done: oneshot::Sender<Result<(), RoomSettingsError>>,
    },
    /// Give a space a tab on the space rail, or take its tab away (D940).
    /// Nothing is sent.
    PinSpace {
        /// The space.
        space: RoomKey,
        /// Whether it is to have a tab.
        pinned: bool,
        /// Told once the choice is on disk, and the rail reported with it.
        done: oneshot::Sender<Result<(), RoomSettingsError>>,
    },
    /// Stop watching a room's facts.
    UnwatchRoomFacts {
        /// The room.
        room: RoomKey,
    },
    /// Run a feature module's background services for this account, until
    /// [`Command::StopServices`] or the account stops. A module whose
    /// services already run is left as it is.
    StartServices {
        /// The module's ID.
        module: &'static str,
        /// Its services.
        services: Vec<ServiceStart>,
    },
    /// Stop a module's services: each is asked to stop, then aborted.
    StopServices {
        /// The module's ID.
        module: &'static str,
    },
    /// Open a space browser on a space, for the context (`account`,
    /// `space`) the UI's layout gave the panel, and stream its hierarchy as
    /// [`AccountEvent::Hierarchy`]. Nothing is requested until a page is
    /// asked for with a permit (features-and-mscs.md, Spaces).
    OpenHierarchy {
        /// The browser's number, unique in the window: its panel.
        browser: u64,
        /// The space.
        target: SpaceTarget,
        /// The panel's account, as the layout interns it.
        account: kyubi_core::layout::AcctRef,
        /// The panel's space, as the UI interns it.
        space: u64,
    },
    /// Load the next page of a browser's hierarchy, under the core's
    /// permit for the browser's own account (`kyubi_core::space`, SH-1).
    PageHierarchy {
        /// The browser.
        browser: u64,
        /// The permit, taken by value.
        permit: kyubi_core::space::HierarchyPermit,
    },
    /// Join a child a browser lists, through this account, over the `via`
    /// servers of its `m.space.child` event.
    JoinChild {
        /// The browser.
        browser: u64,
        /// The child.
        room: RoomKey,
        /// Answered when joined, or with why not.
        done: oneshot::Sender<Result<(), HierarchyError>>,
    },
    /// Fetch a message's file whole, because the user wants to save it
    /// (D300). Dropping the receiver of `done` gives it up.
    FetchFile {
        /// The file.
        file: FileKey,
        /// The room it is shown in.
        room: RoomKey,
        /// Answered with the file, or with why not.
        done: oneshot::Sender<Result<ReceivedFile, NotFetched>>,
    },
    /// Fetch a message's image whole, to look at it in the media viewer
    /// (D301). Dropping the receiver of `done` gives it up.
    ViewImage {
        /// The image.
        file: FileKey,
        /// The room it is shown in.
        room: RoomKey,
        /// The colours of the reader's theme, for a drawing (D933).
        palette: Palette,
        /// Answered with its pixels, or with why there are none.
        done: oneshot::Sender<PreviewAnswer>,
    },
    /// Draw a code block tagged `svg` large, to look at it in the media viewer
    /// (D932). Dropping the receiver of `done` gives it up.
    ViewDrawing {
        /// The code.
        text: super::drawings::CodeText,
        /// The room it is shown in.
        room: RoomKey,
        /// The colours of the reader's theme.
        palette: Palette,
        /// Answered with its pixels, or with why there are none.
        done: oneshot::Sender<PreviewAnswer>,
    },
    /// Fetch a message's video or sound to play it (D851): answered as soon as
    /// it begins to arrive. Dropping the receiver of `done`, or what it gets,
    /// gives it up.
    PlayFile {
        /// The file.
        file: FileKey,
        /// The room it is shown in.
        room: RoomKey,
        /// Answered with what a player reads it from, or with why not.
        done: oneshot::Sender<Result<Streamed, NotFetched>>,
    },
    /// Open a message's animated image to play it (D751). Dropping the
    /// receiver of `done` gives it up.
    PlayImage {
        /// The image, and why it is to play.
        want: PlayWant,
        /// Answered with its frames, or with why there are none.
        done: oneshot::Sender<PlayAnswer>,
    },
    /// Open a prepared attachment's animated image to play it, as it would be
    /// sent (D750).
    PlayAttachment {
        /// The item, by its handle.
        item: u64,
        /// Answered with its frames, or with why there are none.
        done: oneshot::Sender<PlayAnswer>,
    },
    /// Fetch a message's text file whole, to read it in the media viewer
    /// (D570). Dropping the receiver of `done` gives it up.
    ViewText {
        /// The file.
        file: FileKey,
        /// The room it is shown in.
        room: RoomKey,
        /// Answered with its text, or with why there is none.
        done: oneshot::Sender<Result<WholeText, NoText>>,
    },
    /// A summary of a child a browser lists, through this account
    /// (`spaces::Preview`).
    PreviewChild {
        /// The browser.
        browser: u64,
        /// The child.
        room: RoomKey,
        /// Answered with the summary, or with why not.
        done: oneshot::Sender<Result<ChildPreview, HierarchyError>>,
    },
    /// Open the leave question for a browser's space: the rooms under it
    /// that this account has joined (`spaces::Leave`).
    PrepareLeave {
        /// The browser.
        browser: u64,
        /// Answered with the rooms, or with why not.
        done: oneshot::Sender<Result<Vec<LeaveRoom>, HierarchyError>>,
    },
    /// Close a space browser.
    CloseHierarchy {
        /// The browser.
        browser: u64,
    },
    /// The rooms this account has joined, from local state alone
    /// (`super::spaces::joined_rooms`; D11).
    JoinedRooms {
        /// Answered with them, in the SDK's order.
        done: oneshot::Sender<Vec<JoinedRoom>>,
    },
    /// What this account knows of a space for an edit of its children,
    /// from local state alone (`super::space_edits`).
    SpaceEditor {
        /// The space.
        space: SpaceRef,
        /// Answered with the report.
        done: oneshot::Sender<EditorLocal>,
    },
    /// What this account knows of a room it may add to a space, for making
    /// that space the room's canonical parent (RL-21), from local state
    /// alone.
    SpaceParentEditor {
        /// The room.
        child: SpaceRef,
        /// Answered with the report.
        done: oneshot::Sender<EditorLocal>,
    },
    /// Add a child to a space, or remove one, through this account, under
    /// the core's permit (RL-15, RL-22), taken by value.
    EditSpaceChild {
        /// The space.
        space: SpaceRef,
        /// The child.
        child: SpaceRef,
        /// Add or remove, with the core's permit for this account.
        edit: SpaceEdit,
        /// Answered when made, or with why not.
        done: oneshot::Sender<Result<(), SpaceEditError>>,
    },
    /// A poll command (features-and-mscs.md, Limits of the module path).
    Polls(PollCommand),
    /// A thread command (features-and-mscs.md, Threads).
    Threads(ThreadCommand),
    /// A pins command (features-and-mscs.md, Pinned events).
    Pins(PinCommand),
    /// Open or close an event-focused timeline (D68, `super::focused`).
    Focus(FocusCommand),
    /// Settle what was said of somebody's changed identity, or of the
    /// account's own (D870, D872, `super::identities`).
    Identities(IdentityCommand),
    /// A member-list command, for the members view (`super::members`):
    /// follow a room's member list, read it again, stop, or find a
    /// member's direct room.
    Members(MembersCommand),
    /// Act on people in rooms, or read or change what a room is set to
    /// (D470 to D473, `super::moderation`).
    Moderation(ModerationCommand),
    /// Follow what a room is, for the room info view, or stop
    /// (`super::room_info`, D362).
    RoomInfo(RoomInfoCommand),
    /// Follow what the account knows of a person, for the person panel, ask
    /// the homeserver more, or stop (`super::person`, D440, D441).
    Person(PersonCommand),
    /// Read a room the account is not in, ask more of it, join it or stop
    /// (`super::room_preview`, D730, D731).
    RoomPreview(PreviewCommand),
    /// A search of the account's messages (`super::search`, D360, D361).
    Search(SearchCommand),
    /// Do one thing to several messages of a room, one request after the
    /// other (`super::message_acts`, D1011).
    Messages(MessagesCommand),
    /// Pause, go on with or cancel the fetching of the account's old messages
    /// (`super::history`, D893).
    History(HistoryCommand),
    /// Send a report to the account's homeserver (features-and-mscs.md,
    /// Reporting).
    Report(ReportCommand),
    /// Rename this account's device on its homeserver (`super::device`):
    /// to a name the user generated or typed after the warning that device
    /// names are public, checked with the core's `typed_permit` first.
    RenameDevice(RenameCommand),
    /// Take a device's name away, as the user answered the question about
    /// it (`super::device`, D545).
    RemoveDeviceName(RemoveNameCommand),
    /// Read or ask what the account gives away, for the privacy dashboard
    /// (`super::exposure`, D590, D591).
    Exposure(ExposureCommand),
    /// Which Tor circuits the account's open connections use, from the
    /// memory of kyubi's own Tor (`bridge`, D1350). Sends nothing.
    TorCircuits {
        /// Answered with each circuit's hops in order, that of the newest
        /// connection first; dropped where nobody can tell.
        done: oneshot::Sender<Vec<Vec<Hop>>>,
    },
    /// The account's devices, and the server's own page for them
    /// (`super::devices`).
    Devices(DevicesCommand),
    /// Sign other devices out, or deactivate the account (`super::deed`).
    Deed(DeedCommand),
    /// An automatic read receipt or typing notice under the core's permit,
    /// or the end of a typing notice (`super::receipts`, D11, D61).
    Receipts(ReceiptCommand),
    /// Say where the account stopped reading a room (`super::unread`).
    Unread(UnreadCommand),
    /// Find what a Matrix link in a message names (`super::links`).
    Links(LinkCommand),
    /// Load an open timeline back to an event the UI goes to
    /// (`super::links`, D435).
    Reach(links::Reach),
    /// Mute a room or the account for a while, or ask what notifies
    /// (`super::quiet`, D340, D342).
    Quiet(QuietCommand),
    /// The user has seen that they were put out of these rooms
    /// (`super::put_out`, D438).
    PutOutSeen(Vec<RoomKey>),
    /// The user has seen that somebody else deleted these messages, by their
    /// numbers (`super::own_deleted`, D1081).
    DeletionsSeen(Vec<u64>),
    /// Join a room again that the account was put out of (D438).
    Rejoin {
        /// The room.
        room: RoomKey,
        /// Answered with what came of it.
        done: oneshot::Sender<room_membership::MembershipOutcome>,
    },
    /// Create a room or a space the user named (`super::new_room`, D177).
    CreateRoom(CreateRoom),
    /// Accept or decline an invitation, leave a room or withdraw a request
    /// to join (`super::membership`, D280).
    ChangeMembership(ChangeMembership),
    /// Read how the account gets into a room, or ask to join one
    /// (`super::knocking`, D740).
    Knock(KnockCommand),
    /// Give a room's older messages to somebody in it, or take those that
    /// somebody offers (D1100, D1101).
    ShareHistory(ShareCommand),
    /// Mark rooms read without opening them (D431).
    MarkRead(MarkRead),
    /// Another account of the profile has read this (`super::read_together`,
    /// D1249).
    ReadElsewhere(ReadElsewhere),
    /// Look further back for unread messages of a room, for the inbox
    /// (`super::look`, D434).
    LookFurther(super::look::LookFurther),
    /// Read a room's invitation from the account's store
    /// (`super::membership::Invitation`).
    ReadInvitation {
        /// The room.
        room: RoomKey,
        /// Answered with the invitation, or with none where the account is
        /// not invited.
        done: oneshot::Sender<Option<Invitation>>,
    },
    /// Name rooms and threads for a saved layout, or find a saved layout's
    /// again, from local state alone (`super::saved`, D110).
    Saved(super::saved::SavedCommand),
    /// Read or store the account's drafts (`super::drafts`, D412).
    Drafts(DraftCommand),
    /// Read again whether the account counts the reactions it sends, since
    /// its settings changed, and delete the counts where it does not (D516).
    LookAtReactionUses,
    /// Stop syncing and end every task.
    Shutdown,
    /// Read what the key-loss check of "Remove account" needs
    /// (`super::removal::KeyLossFacts`): whether this is the account's last
    /// device and whether recovery is set up, each `None` when it could not
    /// be read.
    ReadKeyLoss {
        /// Answered with what was read.
        done: oneshot::Sender<KeyLossFacts>,
    },
    /// Save the account's room keys to a file, or take some from one.
    KeyFile(KeyFileCommand),
    /// Sign this device out (`Client::logout`): the first step of "Remove
    /// account", under its ticket (`super::removal::sign_out`).
    SignOut {
        /// Answered `true` once the server accepted it.
        done: oneshot::Sender<bool>,
    },
    /// Read this account's local synced rooms, spaces, cached members and
    /// indexed message activity for the profile network map (D1070). Makes
    /// zero Matrix HTTP requests.
    CollectNetworkMap {
        /// Earliest event timestamp in milliseconds since Unix epoch (`0` for
        /// all locally indexed history).
        cutoff_ms: u64,
        /// Answered with this account's opaque local snapshot.
        done: oneshot::Sender<NetworkMapSnapshot>,
    },
    /// The network map closed: forget the members that were read for it
    /// (D1282).
    LeaveNetworkMap,
    /// Enable or disable forwarding live synced message signals as
    /// [`AccountEvent::NetworkPulse`] while a network map panel is open
    /// (D1070).
    WatchNetworkPulses {
        /// Whether live message pulses should be forwarded.
        enabled: bool,
    },
    /// Say with [`AccountEvent::NetworkChanged`] when what the network map
    /// reads may have changed, while one is open (D1272).
    WatchNetworkChanges {
        /// Whether to say it.
        enabled: bool,
    },
    /// Fetch the whole member lists of rooms, when the user asks for it on
    /// the network map (D1071, D1270).
    FetchMembers(FetchMembers),
    /// Stop as [`Command::Shutdown`] does, and answer once every task has
    /// ended and the key pool was told: a removal's `StopActor` step
    /// (`super::removal::stop_actor`), and an account "require Tor" refuses
    /// (NP-4). [`ActorHandle`] gives the actor its [`Halt`] with it, so the
    /// command being carried out and the ones before it are dropped.
    Stop {
        /// Answered when the actor has stopped.
        done: oneshot::Sender<()>,
    },
    /// The machine resumed from sleep or its network changed: an account
    /// whose sync stopped tries again within a short delay of its own
    /// (D107, `kyubi_core::sync_restart::after_wake`). The app sends it to
    /// every account on each report of `kyubi-platform`'s wake watch
    /// ([`super::wake::wake_all`]).
    Wake,
}

/// What an actor is started with beside its client.
#[derive(Debug, Default)]
pub struct Options {
    /// The key pool the account takes part in (D46); none for an account
    /// outside any pool.
    pub pool: Option<KeyPool>,
    /// The `security.encryption.receive_from` the account's client was built with.
    pub receive_from: ReceiveFrom,
    /// The `security.encryption.backup_download` the account's client was built with:
    /// whether the account fetches single keys from its backup (KS-42).
    /// Only an account in a key pool does, since the pool's seat is what
    /// sees its rows; the account manager gives every account one.
    pub backup_download: BackupDownload,
    /// The `security.encryption.send_to` the account's client was built with, which
    /// the person panel tells each device's answer by.
    pub send_to: super::SendTo,
    /// Where room-scope settings lookups go (D54); none, and watched rooms
    /// get no [`AccountEvent::RoomSettings`].
    pub room_settings: Option<RoomSettingsLookups>,
    /// The interner of the account's profile, for the desktop notification
    /// facts (D62, `super::notify`); none, and the account reports no
    /// [`AccountEvent::Notification`].
    pub notify: Option<ProfileIds>,
    /// The timer of the account's periodic reading of its server facts,
    /// with the seed drawn for that account and that timer (D11,
    /// [features-and-mscs.md, When the gate is re-evaluated](../../../../docs/features-and-mscs.md#when-the-gate-is-re-evaluated));
    /// none, and the facts are read only at the other triggers. The account
    /// manager gives every account one.
    pub facts_timer: Option<FactsTimer>,
    /// The user IDs of the accounts of the account's profile
    /// (`super::own_users`), none of which a request or a flow verifies
    /// with (KV-13 to KV-16); none, and the account knows no other account,
    /// as before the list existed.
    pub own_users: Option<ProfileUsers>,
    /// Where the account records what others could link it to the user's
    /// other accounts by (`super::linked`, D590); none, and it records
    /// nothing.
    pub linked: Option<Linked>,
    /// The bounds of the delays before the account's sync starts again
    /// after an error (D107); none, and the core's
    /// `kyubi_core::sync_restart::RESTART_BOUNDS`. The send queue's tries
    /// take the same ones (D320). Only a test passes others.
    pub restart_bounds: Option<RestartBounds>,
    /// How many times faster than the time the waits of fetching old messages
    /// pass (`super::history`). Only a test passes one.
    pub history_times: Option<u32>,
    /// The threading support the account's client was built with, which
    /// the client does not give back.
    pub threading: Threading,
    /// For a `tor` account: its slots and gate, which its client was built
    /// with. The actor holds them for as long as it runs, reports the gate
    /// to the account's state (AS-11), and lets go of them before it
    /// answers a [`Command::Stop`].
    pub tor: Option<AccountTor>,
    /// A signal that ends this account beside its handle's own, which it
    /// may share with others: the account manager's for the accounts logged
    /// in to a profile, which "require Tor" ends (NP-4). Given before the
    /// start, the account's sync never starts.
    pub halt: Option<Halt>,
    /// The message index that follows the event cache of the account's
    /// client (D890), which the actor attends and stops; none, and every
    /// search says that it could not look. The account manager gives every
    /// account one.
    pub index: Option<MessageIndex>,
    /// What sharing history needs (D1103); none, and the account shares and
    /// takes none. The account manager gives every account one.
    pub sharing: Option<HistoryParts>,
    /// Which rooms' keys go to the key backup (D1421), asked by the store the
    /// account's client holds; none, and nothing is said of it.
    pub backup: Option<BackupParts>,
    /// The account's key store with Kyubi's record beside it (D1414); none,
    /// and trust is not judged a second time. The account manager gives every
    /// account one.
    pub trust: Option<Arc<TrustStore>>,
    /// The index files of the profile's accounts, whose space one setting
    /// limits (D893); none, and they count as empty. The account manager
    /// gives every account those of its profile.
    pub indexes: Option<ProfileIndexes>,
    /// What decodes the pictures the account receives (D850); the default
    /// one decodes none. The account manager gives every account the
    /// application's.
    pub decoder: Decoder,
}

/// How a [`Command::Paginate`] ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageAnswer {
    /// The page loaded.
    Loaded {
        /// Whether it hit the start of the timeline, as
        /// `paginate_backwards` reports it.
        reached_start: bool,
    },
    /// The request failed, or the room's timeline is not open.
    Failed,
}

/// How many events one request for older rows asks for
/// (ui-and-keyboard.md, Back-pagination).
pub const PAGE: u16 = 20;

/// A reply channel for [`Command::Paginate`].
pub fn page_reply() -> (oneshot::Sender<PageAnswer>, oneshot::Receiver<PageAnswer>) {
    oneshot::channel()
}

/// A space tab of the navigator (D38).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// The first pinned tab: joined rooms that are no space's descendant,
    /// no spaces themselves and no direct chats.
    Outside,
    /// The second pinned tab: the direct chats, in a space or not (D176).
    Direct,
    /// A top-level joined space: its direct children.
    Space(RoomKey),
}

impl From<Tab> for kyubi_core::room_list::Tab {
    fn from(tab: Tab) -> Self {
        match tab {
            Tab::Outside => Self::Outside,
            Tab::Direct => Self::Direct,
            Tab::Space(space) => Self::Space(space.0),
        }
    }
}

impl From<kyubi_core::room_list::Tab> for Tab {
    fn from(tab: kyubi_core::room_list::Tab) -> Self {
        match tab {
            kyubi_core::room_list::Tab::Outside => Self::Outside,
            kyubi_core::room_list::Tab::Direct => Self::Direct,
            kyubi_core::room_list::Tab::Space(space) => Self::Space(RoomKey(space)),
        }
    }
}

/// A sticker to send ([`Command::SendSticker`], D512).
#[derive(Debug)]
pub struct StickerSend {
    /// The composer's account, and the user's confirmation.
    pub send_as: SendAs,
    /// The room; its timeline, or its thread's, must be open.
    pub room: RoomKey,
    /// The context of the panel it is sent from.
    pub target: Target,
    /// The thread it goes to.
    pub thread: Option<ToThread>,
    /// The row it answers, of the room's timeline or of the thread's.
    pub answers: Option<RowKey>,
    /// The picture.
    pub image: Box<PackImage>,
    /// Whether it notifies the person it answers: the bell's choice for such
    /// a reply (D695).
    pub notify: bool,
    /// Whether the user confirmed answering a pooled row.
    pub confirmed: bool,
    /// Answered when queued.
    pub done: oneshot::Sender<Result<(), SendError>>,
}

/// The receiving end of an actor's events, which the UI drains.
pub type Events = mpsc::UnboundedReceiver<AccountEvent>;

/// What the actor tells the UI.
#[derive(Debug)]
pub enum AccountEvent {
    /// The account's state changed.
    State(AccountState),
    /// Where a reset of the account's identity stands.
    IdentityReset(ResetReport),
    /// What changed about the fetching of the account's old messages (D893).
    History(HistoryNow),
    /// The recovery key a reset ended with, the one time it is given out.
    NewRecoveryKey(RecoveryKey),
    /// When the messages of rows came in, where that is known (D709): of a
    /// row once it is shown, and as messages come.
    Arrived(Vec<(RowKey, Came)>),
    /// The room list changed.
    Rooms(Vec<VectorDiff<RoomEntry>>),
    /// The image packs a room's custom emoji and stickers come from, in the
    /// order they are listed.
    ImagePacks {
        /// The room.
        room: RoomKey,
        /// The packs.
        packs: Vec<ImagePack>,
    },
    /// The commands the bots of a room offer, in the order they are listed.
    BotCommands {
        /// The room.
        room: RoomKey,
        /// The commands.
        commands: Arc<RoomCommands>,
        /// How far the homeserver was heard about them.
        listing: Listing,
    },
    /// The reactions the account sent most from this computer, the most used
    /// first, each with its plain key (D516): at the start where there are
    /// any, and whenever the counts changed.
    ReactionUses(Vec<Arc<str>>),
    /// The older messages people offer in a room whose timeline is open
    /// changed (D1101): all that the room shows now.
    OfferedHistory {
        /// The room.
        room: RoomKey,
        /// The offers.
        offers: Vec<OfferedHistory>,
    },
    /// People who joined a room of a space the account invited them to, and
    /// lack keys of it that Kyubi did not give them (D1105): all that the
    /// room's notice says now, whether or not its timeline is open.
    LackingKeys {
        /// The room.
        room: RoomKey,
        /// The people; none, and there is no notice.
        people: Vec<LackingKeys>,
    },
    /// The history of a space's rooms goes out along with invitations to the
    /// space (D1104).
    SharingAhead(AheadRun),
    /// An invitation to a space went out, but there was no place to note what
    /// is shared with it, so nothing is.
    AheadNotNoted {
        /// The space.
        space: RoomKey,
    },
    /// The account's top-level joined spaces changed: the navigator's
    /// space tabs, the pinned subspaces among them, in the user's order
    /// (D940).
    Spaces(Vec<VectorDiff<SpaceTab>>),
    /// The top-level spaces the user took off the rail, which the Rooms tab
    /// lists (D940). It comes before the [`AccountEvent::Spaces`] it belongs
    /// to.
    OutsideSpaces(Vec<RoomKey>),
    /// The homeserver did not take the order of a space the user moved. The
    /// order stays on this computer.
    SpaceOrderNotShared,
    /// The browsed tab's rooms changed; a new tab starts with a reset.
    TabRooms {
        /// The tab the actor was browsing when it sent these changes, so
        /// the UI shows a list only once it belongs to the tab chosen.
        tab: Tab,
        /// The changes, in order.
        diffs: Vec<VectorDiff<RoomEntry>>,
    },
    /// An open timeline changed.
    Timeline {
        /// The room.
        room: RoomKey,
        /// The changes, in order.
        diffs: Vec<VectorDiff<TimelineRow>>,
        /// The rows of these changes that stand for an event another row
        /// of the room's live timeline stood for, as (that row's key, the
        /// new row's key): a timeline built again gives its rows new keys
        /// (`Keys::carry`), so the UI moves what it held by the old keys.
        carried: Vec<(RowKey, RowKey)>,
    },
    /// The other people typing in a room whose timeline is open changed
    /// (D186): everyone who is now, in the server's order.
    Typing {
        /// The room.
        room: RoomKey,
        /// Who.
        people: Vec<Person>,
    },
    /// What the account may redact in a room whose timeline is open, when
    /// the timeline opens and when the room's power levels change (D250).
    RedactRights {
        /// The room.
        room: RoomKey,
        /// The rights.
        rights: RedactRights,
    },
    /// What holds back a room's sends changed (D251): a request that
    /// failed, or nothing any more. Said for every room, open or not.
    Held {
        /// The room.
        room: RoomKey,
        /// What holds it back.
        held: Option<Held>,
    },
    /// What an opened room says of its members' identities changed (D870).
    IdentityNotice {
        /// The room.
        room: RoomKey,
        /// What it says.
        notice: Option<IdentityNotice>,
    },
    /// Whether the account's own identity was replaced by one this device
    /// does not trust (D872), or by which, changed; it was not before the
    /// first of these.
    OwnIdentity {
        /// The number of the new one, which an answer gives back.
        replaced: Option<u64>,
    },
    /// The joined spaces and the rooms the account knows that each lists as
    /// a direct child, when first read and when the space graph changes:
    /// what the navigator's room tree nests by. Each space's children are
    /// in its own order (D175).
    SpaceChildren(Vec<(RoomKey, Vec<RoomKey>)>),
    /// The account's own profile, read once the account has started.
    Profile(Profile),
    /// An avatar the UI asked for with [`Command::LoadAvatars`].
    Avatar {
        /// Which.
        avatar: AvatarKey,
        /// The image.
        image: AvatarImage,
    },
    /// Avatars that were asked for and no longer wait, since too many do: the
    /// UI may ask for them again.
    AvatarsPutOff {
        /// Which, and for which room each.
        wants: Vec<AvatarWant>,
    },
    /// A message changed that a stored draft of `room` answers and the
    /// room's timeline has not loaded: `DraftCommand::FindReply` says what
    /// is known of it now (D692).
    Quotes {
        /// The room.
        room: RoomKey,
    },
    /// What came of a preview the UI asked for with
    /// [`Command::LoadPreviews`].
    Preview {
        /// Which.
        preview: PreviewKey,
        /// The room it was asked for in.
        room: RoomKey,
        /// The image, or why there is none.
        answer: PreviewAnswer,
    },
    /// What came of a text file's beginning the UI asked for with
    /// [`Command::PreviewTexts`].
    TextPreview {
        /// Which.
        file: FileKey,
        /// The room it was asked for in.
        room: RoomKey,
        /// Its first lines, or why there are none.
        answer: Result<TextHead, NoText>,
    },
    /// What came of a look at a file the UI asked for with
    /// [`Command::LookAtFiles`]. It comes again when an own picture that
    /// waited to be downloaded was.
    FileFacts {
        /// Which.
        file: FileKey,
        /// The room it was asked for in.
        room: RoomKey,
        /// What it gives away, or why that is not known.
        answer: FileAnswer,
    },
    /// What a check of the account's older pictures would do, or does, after
    /// [`Command::OlderPhotos`] and whenever a number changes.
    OlderPhotos(OlderPhotos),
    /// How an upload stands: as it is queued, now and then while it is sent,
    /// and as it ends (D1365).
    Upload(UploadNow),
    /// The user waits for something that turned out to be slow, or no longer
    /// does (D1367).
    Waits(WaitNow),
    /// The setting up of recovery saves the account's room keys
    /// ([`Command::EnableRecovery`]), and is so far (D1366).
    KeysSaved {
        /// How many are saved.
        saved: usize,
        /// Of how many.
        all: usize,
    },
    /// A verification flow moved on.
    Verification {
        /// The flow.
        flow: FlowKey,
        /// Where it stands.
        step: VerificationStep,
    },
    /// The account's recovery state changed.
    Recovery(RecoveryStatus),
    /// The account's key-backup state changed.
    Backup(BackupStatus),
    /// Whether this device is verified by the account's identity changed.
    Device(DeviceStatus),
    /// Somebody's identity, or whether the account has verified them, changed:
    /// what a window says of it is read again.
    Identities,
    /// An invite failed and was not sent: the history share or the invite
    /// request failed (matrix-sdk 0.20 reports both as one error). It waits
    /// for [`Command::RetryInvite`] or [`Command::InviteWithoutHistory`];
    /// nothing happens without one (Q70).
    InviteFailed {
        /// The failed invite.
        invite: InviteKey,
        /// Its room.
        room: RoomKey,
    },
    /// The account was not started: `network.tor.required` is on and its
    /// network policy does not use Tor (NP-4). Its state becomes `Stopped`
    /// next.
    TorRequired,
    /// The account was not started: one of its databases is gone although a
    /// copy of it is still there, or was not safely on the disk yet, and it
    /// is not made anew (Q920). Its state becomes `Stopped` next.
    DatabaseShut,
    /// The account's server facts, after [`Command::RefreshServerFacts`]
    /// or a sync recovery, when they differ from the last ones sent.
    ServerFacts(ServerFactsData),
    /// A watched room's facts, when they are first read and when they
    /// change.
    RoomFacts {
        /// The room.
        room: RoomKey,
        /// Its facts.
        facts: RoomFactsData,
    },
    /// A watched room's room-scope settings, resolved by the settings
    /// store for the room's inputs (D54): when first read, when the inputs
    /// change and after [`Command::RefreshRoomSettings`].
    RoomSettings {
        /// The room.
        room: RoomKey,
        /// The values of the keys the watch named, for the room.
        values: RoomSettingValues,
        /// Their values for the room's threads, where `[thread]` blocks
        /// hold.
        in_thread: RoomSettingValues,
    },
    /// The notification level of every joined room (D500), when the account
    /// starts and when one changed. A room that is missing has none that
    /// could be read. After a change of a room's or a space's settings it
    /// comes before the change's answer. An account started without a lookup
    /// route reports none.
    Levels(Vec<(RoomKey, RoomLevel)>),
    /// The joined rooms where a message to everyone (`@room`) is an ordinary
    /// one (D506), when the account starts and when that changed; in any
    /// other it is a mention. It comes as [`Self::Levels`] does.
    RoomMentions(Vec<RoomKey>),
    /// Whether the account's own level is `mute` (D504), when that changed;
    /// it is not until this says so. [`Self::Levels`] has what it does to
    /// the joined rooms; this is for what has no level, an invitation.
    AccountMuted(bool),
    /// What the setting of [`Command::WatchSpaceSetting`] is in each space
    /// the account has joined; a space not named here is no longer one. After
    /// a change of a space's settings it comes before the change's answer.
    SpaceSettings {
        /// The setting.
        key: String,
        /// Each space, with its own value and the one that applies.
        values: Vec<(RoomKey, SpaceSetting)>,
    },
    /// An open space browser's hierarchy changed.
    Hierarchy {
        /// The browser.
        browser: u64,
        /// What changed.
        update: HierarchyUpdate,
    },
    /// Something about threads changed (features-and-mscs.md, Threads).
    Threads(ThreadEvent),
    /// The account's push rules flagged an event, with the facts the
    /// desktop notification is decided on (D62, `super::notify`).
    Notification(Box<NotifyFacts>),
    /// The account's own read receipt moved, here or on another device: the
    /// user has read this part of the room up to an event of this time, in
    /// milliseconds since the Unix epoch (`super::notify`, D430).
    ReadUpTo {
        /// The room.
        room: RoomKey,
        /// The part of it.
        part: ReadPart,
        /// The time of the event the receipt names.
        at: u64,
    },
    /// What the account has now read of a room or of a thread, for the
    /// profile's other accounts (`super::read_together`, D1249). It goes to
    /// them alone and is never stored.
    ReadThere(ReadThere),
    /// An event was deleted (`super::notify`, D430).
    Deleted(SharedEvent),
    /// A message that waited before the session started, for the inbox
    /// alone: no desktop notification is posted of it (`super::look`, D434).
    Unread(Box<NotifyFacts>),
    /// How the looks for such messages stand (`super::look`, D434).
    Looks(super::look::LookEvent),
    /// What the inbox knows of rooms beside their entries, for each room
    /// the next [`AccountEvent::Rooms`] adds or changes (D430).
    Activity(Vec<(RoomKey, RoomActivity)>),
    /// The account's timed mutes, when it starts with any and when one
    /// changes (D340).
    Mutes(Mutes),
    /// The rooms somebody removed the account from or banned it from, the
    /// latest first, when it starts with any and when the list changes
    /// (D438).
    PutOut(Vec<OutOf>),
    /// The latest of these, where a desktop notification is asked for. Its
    /// `body` is empty: the window has the entry to say it from.
    PutOutNotifies(Box<NotifyFacts>),
    /// An invitation that came while the account was connected, or since it
    /// was last (D1248).
    Invited(Box<super::invited::Invitation>),
    /// The account's messages that somebody else deleted, the latest first,
    /// when it starts with any and when the list changes (D1081).
    DeletedByOthers(Vec<DeletedByOther>),
    /// A room's pinned-events list changed (features-and-mscs.md, Pinned
    /// events).
    Pins(PinEvent),
    /// A followed room's member list was read (`super::members`).
    Members(MembersEvent),
    /// What a followed room is set to was read (`super::moderation`).
    Moderation(ModerationEvent),
    /// Who asks to join a room, where this account may answer them
    /// (`super::requests`, D742): all of the room's list, each time it
    /// changed.
    Requests(RoomRequests),
    /// This account's own request to join a room came to an end
    /// (`super::requests`, D741).
    Answered(Answered),
    /// What a followed room is changed (`super::room_info`).
    RoomInfo(RoomInfoEvent),
    /// What the account knows of a followed person changed
    /// (`super::person`).
    Person(PersonEvent),
    /// How a preview of a room the account is not in stands
    /// (`super::room_preview`); its rows come as [`Self::Focused`].
    RoomPreview(PreviewState),
    /// A search's results changed (`super::search`).
    Search(SearchEvent),
    /// An event-focused timeline's rows changed, or it could not open
    /// (D68, `super::focused`).
    Focused(FocusEvent),
    /// A live synced message signal for the profile network map (D1070),
    /// sent only while [`Command::WatchNetworkPulses`] is enabled.
    NetworkPulse(NetworkPulse),
    /// What [`Command::CollectNetworkMap`] reads may have changed (D1272),
    /// sent only while [`Command::WatchNetworkChanges`] is enabled.
    NetworkChanged,
    /// A module's background service reported a status: a written-out
    /// word, never data.
    ServiceStatus {
        /// The module's ID.
        module: &'static str,
        /// The service's name.
        service: &'static str,
        /// The status.
        status: &'static str,
    },
}

/// Which open timeline of a room shows a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShownIn {
    /// The room's own.
    Room,
    /// A thread's.
    Thread(ThreadKey),
    /// The focused timeline of this number.
    Event(u64),
}

/// What [`Command::FetchSentEvent`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SentEvent {
    /// The event's JSON, as the homeserver holds it.
    Fetched(Arc<str>),
    /// The room's timeline is not open.
    NotOpen,
    /// The row is not in the open timeline, or is no event the server
    /// holds yet (a local echo).
    NoSuchRow,
    /// The homeserver did not answer with the event.
    Failed,
}

/// Why a send failed.
#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// The room's timeline is not open.
    #[error("the room's timeline is not open")]
    NotOpen,
    /// The send queue refused the message.
    #[error("the message could not be queued")]
    Queue(#[source] Box<matrix_sdk_ui::timeline::Error>),
    /// The row was decrypted with another account's keys, and acting on it
    /// needs the user's confirmation, which the command did not carry.
    #[error("acting on a row decrypted with another account's keys needs confirmation")]
    NeedsConfirmation,
    /// The same of the root of the thread that the message goes to.
    #[error("answering a thread decrypted with another account's keys needs confirmation")]
    RootNeedsConfirmation,
    /// The row is not in the open timeline, or is not an event.
    #[error("the row is not in the timeline")]
    NoSuchRow,
    /// The message is not one the account may edit.
    #[error("this message cannot be edited")]
    NotEditable,
    /// The message is not one the account may delete.
    #[error("this account may not delete this message")]
    NotDeletable,
    /// The bot a command is for, or a person, a room or an event that one of
    /// its values names, is not one the account can name.
    #[error("the bot, or something the command names, is not known")]
    NotNamed,
    /// The bot of a command is not in the room any more or is ignored now, or
    /// it does not offer the command as it was when it was read.
    #[error("the bot has left or changed this command")]
    BotChanged,
    /// A press on this button does nothing now, for the core's reason (D921).
    #[error("{}", off_text(*.0))]
    ButtonOff(Why),
    /// What was to be sent again or given up holds nothing back any more.
    #[error("it no longer waits to be sent")]
    NothingFailed,
    /// The SDK still deletes something in the room and lets nothing else in
    /// (D794); nothing was done.
    #[error("the homeserver has not finished a deletion in this room yet; try again in a while")]
    Busy,
    /// The user was asked about a message that had not been sent, and it
    /// has been since; nothing was redacted.
    #[error("it has been sent meanwhile, so deleting it asks again")]
    SentMeanwhile,
    /// `writing.composer.markdown` is not what it was when the edit began, so its
    /// text would go out in a form it was not written for; nothing was sent.
    #[error("writing.composer.markdown has changed since the edit began: cancel it and edit again")]
    MarkdownChanged,
    /// `writing.composer.confirm_send` asks the user to confirm the send, in a
    /// dialog that names the account, and the command carried no
    /// confirmation for its own account.
    #[error("the send needs a confirmation that names the account")]
    ConfirmSend,
    /// The send-as check refused the command.
    #[error("the send-as check refused the send: {0}")]
    Refused(SendRefusal),
    /// `writing.composer.confirm_send` could not be read for the room; nothing
    /// was sent.
    #[error("writing.composer.confirm_send could not be read")]
    SettingUnread,
    /// `writing.composer.markdown` could not be read for the room; nothing was sent.
    #[error("writing.composer.markdown could not be read")]
    MarkdownUnread,
    /// The message hides text and is too long to go out formatted; nothing
    /// was sent.
    #[error(transparent)]
    SpoilerTooLong(#[from] crate::markdown::SpoilerTooLong),
    /// The message is long, and the user is asked whether it goes as a file
    /// (D670); nothing was sent.
    #[error("the message is long, and the user is asked first")]
    Long(LongMessage),
    /// It does not fit into one Matrix event; nothing was sent.
    #[error("{0}")]
    TooLarge(TooLarge),
    /// No prepared attachment of that handle waits for this room.
    #[error("the attachment is no longer prepared")]
    NoSuchAttachment,
    /// The core issued no attachment permit (AT-6).
    #[error("{0}")]
    NotSent(NotSent),
    /// The room's attachment settings, `privacy.attachments.unstrippable`
    /// among them, could not be read for the room; nothing was sent.
    #[error("the room's attachment settings could not be read")]
    UnstrippableUnread,
    /// A received file may not go into the room as it is any more (D1372):
    /// the setting was turned off meanwhile, or the room refuses what was not
    /// looked through.
    #[error("the same file may not be sent there any more: cancel, then forward the message again")]
    NotTheSameFile,
    /// The attachment permit names another account, room or item than the
    /// send it came with.
    #[error("the attachment permit does not name this send")]
    PermitMismatch,
    /// The room, or the account, is read-only (D350), or whether it is could
    /// not be read; nothing was sent.
    #[error(transparent)]
    HeldBack(#[from] read_only::HeldBack),
    /// The actor has stopped.
    #[error("the account is not connected")]
    Gone,
}

/// The actor has stopped and takes no more commands.
#[derive(Debug, thiserror::Error)]
#[error("the account is not connected")]
pub struct ActorGone;

/// The UI's only view of an account (architecture.md, Runtimes and
/// threads). View tests use a fake that implements it.
pub trait AccountHandle: Send + Sync {
    /// The account's `acct-id`.
    fn acct(&self) -> AcctId;

    /// Sends a command to the actor; it never blocks.
    ///
    /// # Errors
    ///
    /// [`ActorGone`] when the actor has stopped.
    fn command(&self, command: Command) -> Result<(), ActorGone>;

    /// How many operations the UI waits on are in flight (a send, a
    /// timeline opening), for the idle signal. The sync long poll is not
    /// counted.
    fn busy(&self) -> usize;

    /// What the actor's keys name, for the account's next actor to go on
    /// with (D541). A handle that is no actor's has none.
    fn table(&self) -> Option<KeyTable> {
        None
    }

    /// The number room `room` of this account has for every account of its
    /// profile, so that a room two of them are in is told as one (D830).
    /// None before its actor runs and for a room it does not know.
    fn shared_room(&self, _room: RoomKey) -> Option<u64> {
        None
    }

    /// The number person `user` of this account has for every account of its
    /// profile, so that the network map shows them once (D1070). None before
    /// its actor runs and for somebody it does not know.
    fn shared_user(&self, _user: UserKey) -> Option<u64> {
        None
    }

    /// The number the root of thread `thread` of this account has as an event
    /// for every account of its profile (D508). None before its actor runs
    /// and for a thread it does not know.
    fn shared_root(&self, _thread: ThreadKey) -> Option<u64> {
        None
    }
}

/// What an actor's keys name: its rooms, people, threads, files and devices.
/// The account's next actor goes on with it, so that what the window holds
/// keeps its meaning over a restart in place (D541). `Debug` shows none of
/// it.
#[derive(Clone, Default)]
pub struct KeyTable {
    keys: Keys,
    threads: ThreadKeys,
    links: links::Links,
    found: Arc<std::sync::Mutex<search::Numbers>>,
    previewed: Arc<std::sync::Mutex<room_preview::Previewed>>,
}

impl KeyTable {
    /// The table for the account's next actor, once this one has ended.
    #[must_use]
    pub(super) fn next(self) -> Self {
        Self {
            keys: self.keys.next(),
            ..self
        }
    }
}

impl std::fmt::Debug for KeyTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyTable").finish_non_exhaustive()
    }
}

/// What numbers an account's rooms for its whole profile, once its actor
/// runs.
#[derive(Clone, Default)]
struct RoomNumbers(Arc<std::sync::OnceLock<ProfileIds>>);

impl std::fmt::Debug for RoomNumbers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomNumbers").finish_non_exhaustive()
    }
}

/// What asks kyubi's own Tor for the account's circuits, once the actor of a
/// `tor` account runs.
type Circuits = Arc<std::sync::OnceLock<CircuitAsker>>;

/// A counter of operations in flight, raised by a [`BusyGuard`].
#[derive(Clone, Default, Debug)]
pub struct Busy(Arc<AtomicUsize>);

impl Busy {
    /// Raises the counter until the guard drops.
    pub fn raise(&self) -> BusyGuard {
        self.0.fetch_add(1, Ordering::SeqCst);
        BusyGuard(Arc::clone(&self.0))
    }

    /// The current count.
    pub fn get(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

/// Lowers its [`Busy`] counter on drop.
#[derive(Debug)]
pub struct BusyGuard(Arc<AtomicUsize>);

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The handle of a running actor.
#[derive(Clone, Debug)]
pub struct ActorHandle {
    acct: AcctId,
    commands: mpsc::UnboundedSender<Command>,
    busy: Busy,
    halt: Halt,
    table: KeyTable,
    numbers: RoomNumbers,
    circuits: Circuits,
}

impl AccountHandle for ActorHandle {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        // Straight to its runner while that runs: the actor may be waiting
        // for the homeserver's answer to an earlier command.
        let command = match command {
            Command::Quotes(command) if !self.halt.given() => {
                match self.table.keys.quotes().command(command) {
                    None => return Ok(()),
                    Some(command) => Command::Quotes(command),
                }
            }
            // The homeserver has no part in the answer.
            Command::TorCircuits { done } => match self.circuits.get() {
                Some(asker) => {
                    asker.ask(done);
                    return Ok(());
                }
                None => Command::TorCircuits { done },
            },
            command => command,
        };
        let stops = matches!(command, Command::Stop { .. });
        let sent = self.commands.send(command).map_err(|_closed| ActorGone);
        if stops {
            // After the command, so that the actor finds it when it hears
            // the signal, and answers it.
            self.halt.give();
        }
        sent
    }

    fn busy(&self) -> usize {
        self.busy.get()
    }

    fn table(&self) -> Option<KeyTable> {
        Some(self.table.clone())
    }

    fn shared_room(&self, room: RoomKey) -> Option<u64> {
        let ids = self.numbers.0.get()?;
        self.table.keys.room_id(room).map(|room| ids.room(&room))
    }

    fn shared_user(&self, user: UserKey) -> Option<u64> {
        let ids = self.numbers.0.get()?;
        self.table.keys.user_id(user).map(|user| ids.user(&user))
    }

    fn shared_root(&self, thread: ThreadKey) -> Option<u64> {
        let ids = self.numbers.0.get()?;
        let (room, root) = self.table.threads.root(thread)?;
        Some(ids.event(&room, &root).id)
    }
}

/// Where a refreshed session is written: the keyring entry or
/// `session.enc` of the account (D14), through `storage::session::persist`.
pub struct SessionWriter {
    /// The secret store the account's entries are in.
    pub store: Arc<dyn SecretStore>,
    /// `<data>`.
    pub data: PathBuf,
    /// The account.
    pub acct: AcctId,
    /// The account's store key, which seals `session.enc`.
    pub key: Arc<StoreKey>,
}

impl SessionWriter {
    /// Writes `session` on a blocking thread, as keyring calls block.
    async fn write(&self, session: StoredSession) {
        let store = Arc::clone(&self.store);
        let data = self.data.clone();
        let acct = self.acct;
        let key = Arc::clone(&self.key);
        let written = tokio::task::spawn_blocking(move || {
            crate::storage::session::persist(store.as_ref(), &data, acct, &key, &session)
        })
        .await;
        let why = fault::blocked(&written);
        log_events::ended!(
            why.is_none(), debug | error,
            name: log_events::ACCOUNT_SESSION_PERSISTED,
            ok = why.is_none(), why
        );
    }
}

/// Starting the actor failed.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The sync service could not be built.
    #[error("the sync service could not be built")]
    Sync(#[source] matrix_sdk_ui::sync_service::Error),
    /// The room list could not be opened.
    #[error("the room list could not be opened")]
    RoomList(#[source] matrix_sdk_ui::room_list_service::Error),
}

/// Starts the actor for a client whose session is restored: privacy
/// defaults first, then `SyncService` and its `RoomListService` (D13), then
/// the tasks that forward state and room-list changes, write refreshed
/// sessions, forward the encryption states and incoming verification
/// requests, and serve commands.
///
/// # Errors
///
/// When the sync service or the room list cannot be built.
pub async fn start(
    acct: AcctId,
    client: Client,
    sessions: SessionWriter,
) -> Result<(ActorHandle, mpsc::UnboundedReceiver<AccountEvent>), StartError> {
    start_with(acct, client, sessions, Options::default()).await
}

/// Starts the actor as [`start`] does, with `options`: in a key pool, the
/// account's seat is taken once the actor runs, and its asker, decryption
/// server and room-key watcher run beside its other tasks.
///
/// # Errors
///
/// When the sync service or the room list cannot be built.
pub async fn start_with(
    acct: AcctId,
    client: Client,
    sessions: SessionWriter,
    options: Options,
) -> Result<(ActorHandle, mpsc::UnboundedReceiver<AccountEvent>), StartError> {
    let (handle, pending, events_rx) = prepare(acct);
    // The account's one state, which starts as the core says (AS-8).
    let state = StateCell::starting(pending.events());
    // It is large, and whoever awaits this need not hold it.
    Box::pin(start_prepared(pending, state, client, sessions, options)).await?;
    Ok((handle, events_rx))
}

/// An actor's channels, made before the actor runs: the handle the UI holds
/// works from the start, and its commands wait in the channel until the
/// actor serves them. What a restore at application start makes for each
/// account of the registry, whose actor starts after its delay, or never in
/// this run when the account is paused or locked: its commands are then
/// answered [`ActorGone`].
pub struct Pending {
    acct: AcctId,
    events: mpsc::UnboundedSender<AccountEvent>,
    commands: Commands,
    busy: Busy,
    halt: Halt,
    table: KeyTable,
    numbers: RoomNumbers,
    circuits: Circuits,
}

/// An account's commands: its end of their channel, those taken out of it
/// before the actor ran, and the stops still to be answered.
///
/// Dropped, it answers them, and so the caller first drops what it made of
/// the account. When something is left of the account even then, the caller
/// that ends it takes them over ([`Pending::leave_stops`]).
struct Commands {
    channel: mpsc::UnboundedReceiver<Command>,
    /// Commands taken out of the channel while the actor waited to start,
    /// served first once it runs.
    held: VecDeque<Command>,
    owed: Vec<oneshot::Sender<()>>,
    left: Option<oneshot::Sender<Stops>>,
}

impl Commands {
    fn new(channel: mpsc::UnboundedReceiver<Command>) -> Self {
        Self {
            channel,
            held: VecDeque::new(),
            owed: Vec::new(),
            left: None,
        }
    }

    /// The commands of no account: none ever comes.
    fn none() -> Self {
        Self::new(mpsc::unbounded_channel().1)
    }

    /// The next command, in the order sent; none once every handle is gone.
    async fn recv(&mut self) -> Option<Command> {
        match self.held.pop_front() {
            Some(command) => Some(command),
            None => self.channel.recv().await,
        }
    }

    /// The next command that has come already, if there is one.
    fn ready(&mut self) -> Option<Command> {
        let held = self.held.pop_front();
        held.or_else(|| self.channel.try_recv().ok())
    }
}

impl Drop for Commands {
    fn drop(&mut self) {
        let stops = Stops {
            channel: std::mem::replace(&mut self.channel, mpsc::unbounded_channel().1),
            owed: std::mem::take(&mut self.owed),
        };
        let stops = match self.left.take() {
            Some(left) => left.send(stops).err(),
            None => Some(stops),
        };
        if let Some(stops) = stops {
            stops.answer();
        }
    }
}

/// The [`Command::Stop`]s of an account that has ended: those it took, and
/// those that still arrive.
pub(super) struct Stops {
    channel: mpsc::UnboundedReceiver<Command>,
    owed: Vec<oneshot::Sender<()>>,
}

impl Stops {
    /// Answers them, and takes no further command.
    pub(super) fn answer(mut self) {
        self.channel.close();
        while let Ok(command) = self.channel.try_recv() {
            if let Command::Stop { done } = command {
                self.owed.push(done);
            }
        }
        for done in self.owed {
            let _answered = done.send(());
        }
    }
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pending")
            .field("acct", &self.acct)
            .field("held", &self.commands.held.len())
            .finish_non_exhaustive()
    }
}

/// How waiting for a start ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waited {
    /// The wait ended; the actor may start.
    Done,
    /// A [`Command::Stop`] came first, as a removal sends it: the actor
    /// never starts, and the stop is answered when the [`Pending`] is
    /// dropped.
    Stopped,
}

impl Pending {
    /// Has the account's stops, those still to come too, left here once its
    /// actor has ended or this is dropped, instead of answered.
    pub(super) fn leave_stops(&mut self) -> oneshot::Receiver<Stops> {
        let (last, left) = oneshot::channel();
        self.commands.left = Some(last);
        left
    }

    /// What the account's actor ends for: its handle's signal, and `shared`.
    pub(super) fn halts(&self, shared: Option<Halt>) -> Halts {
        Halts {
            own: self.halt.clone(),
            shared,
        }
    }

    /// Where the account's events go, for its [`StateCell`].
    #[must_use]
    pub fn events(&self) -> mpsc::UnboundedSender<AccountEvent> {
        self.events.clone()
    }

    /// Waits for `until` while holding the commands that arrive. A
    /// [`Command::Stop`] ends the wait at once: the state steps as at the
    /// actor's shutdown, and every held command is dropped, which answers
    /// its sender as a gone actor would. The stop itself is answered when
    /// this [`Pending`] is dropped, so the caller drops what it made for
    /// the account before it.
    pub async fn hold<F: Future>(
        &mut self,
        state: &StateCell,
        until: F,
    ) -> (Waited, Option<F::Output>) {
        let mut until = std::pin::pin!(until);
        let mut open = true;
        loop {
            tokio::select! {
                biased;
                output = &mut until => return (Waited::Done, Some(output)),
                command = self.commands.channel.recv(), if open => match command {
                    Some(Command::Stop { done }) => {
                        let _stepped = state.stopped();
                        self.commands.held.clear();
                        self.commands.owed.push(done);
                        return (Waited::Stopped, None);
                    }
                    Some(command) => self.commands.held.push_back(command),
                    // The handle is gone; nothing more arrives.
                    None => open = false,
                },
            }
        }
    }
}

/// Makes an actor's handle and channels before the actor starts; see
/// [`Pending`].
#[must_use]
pub fn prepare(acct: AcctId) -> (ActorHandle, Pending, mpsc::UnboundedReceiver<AccountEvent>) {
    prepare_with(acct, KeyTable::default())
}

/// As [`prepare`], for an actor whose keys go on from `table`.
pub(super) fn prepare_with(
    acct: AcctId,
    table: KeyTable,
) -> (ActorHandle, Pending, mpsc::UnboundedReceiver<AccountEvent>) {
    let (events, events_rx) = mpsc::unbounded_channel();
    let (commands, commands_rx) = mpsc::unbounded_channel();
    let busy = Busy::default();
    let halt = Halt::default();
    let numbers = RoomNumbers::default();
    let circuits = Circuits::default();
    let handle = ActorHandle {
        acct,
        commands,
        busy: busy.clone(),
        halt: halt.clone(),
        table: table.clone(),
        numbers: numbers.clone(),
        circuits: Arc::clone(&circuits),
    };
    let pending = Pending {
        acct,
        events,
        commands: Commands::new(commands_rx),
        busy,
        halt,
        table,
        numbers,
        circuits,
    };
    (handle, pending, events_rx)
}

/// Starts the actor of `pending` as [`start_with`] does, in the state
/// `state` holds, which the caller made on [`Pending::events`] and stepped
/// to `Starting`. The commands held while it waited are served first.
///
/// # Errors
///
/// When the sync service or the room list cannot be built.
pub async fn start_prepared(
    pending: Pending,
    state: StateCell,
    client: Client,
    sessions: SessionWriter,
    options: Options,
) -> Result<(), StartError> {
    let Pending {
        acct,
        events,
        commands,
        busy,
        halt,
        table,
        numbers,
        circuits,
    } = pending;
    if let Some(tor) = &options.tor {
        let _first = circuits.set(tor.lease().circuit_asker());
    }
    let halts = Halts {
        own: halt,
        shared: options.halt.clone(),
    };
    // Presence offline before the first sync (privacy-and-security.md,
    // Defaults); `immediate: false` sends nothing, it sets what sync sends.
    let span = tracing::span!(
        tracing::Level::INFO,
        log_events::ACCOUNT_SPAN,
        acct = %acct
    );
    // Before any task below asks for a room's settings.
    let rooms = SealedRooms::new(
        options.room_settings.clone(),
        sessions.data.clone(),
        acct,
        Arc::clone(&sessions.key),
    );
    rooms.load().instrument(span.clone()).await;
    let presence_offline = client
        .set_presence(PresenceState::Offline, None, false)
        .await
        .is_ok();
    let sync = SyncService::builder(client.clone())
        .build()
        .await
        .map_err(StartError::Sync)?;
    let sync = Arc::new(AccountSync::new(sync));
    let room_list = sync
        .room_list_service()
        .all_rooms()
        .await
        .map_err(StartError::RoomList)?;
    // A second view of the same list, for the navigator's browsed tab.
    let tab_list = sync
        .room_list_service()
        .all_rooms()
        .await
        .map_err(StartError::RoomList)?;
    let KeyTable {
        keys,
        threads: ids,
        links,
        found,
        previewed,
    } = table;
    links.look_up_with(acct, options.room_settings.clone());
    keys.link_servers().tell(
        acct,
        options.room_settings.clone(),
        options.own_users.clone(),
    );
    if let Some(own) = client.user_id() {
        keys.set_own(own);
    }
    if let Some(ids) = options.notify.clone() {
        let _first = numbers.0.set(ids);
    }
    let notify_ids = options.notify.clone().unwrap_or_default();
    // The store key also seals the thread memory (`threads`) and the
    // drafts (`drafts`).
    let thread_key = Arc::clone(&sessions.key);

    let mut tasks: Vec<JoinHandle<()>> = Vec::new();
    // The send queue's updates are heard from before the first request can
    // fail. A step of the account's state into `Syncing` asks the command
    // loop to switch the queue on (D320, `resend`).
    let send_updates = client.send_queue().subscribe();
    let (switch_queue, switch_queue_rx) = mpsc::unbounded_channel();
    let sync_switch_queue = switch_queue.clone();
    // Sync state. A return to running after an error or going offline asks
    // the actor to read the server facts again (features-and-mscs.md, When
    // the gate is re-evaluated), and one after going offline to ask again
    // for the polls whose back-fill failed (PL-26). Each report then goes to the command loop,
    // which asks the core whether and when the service starts again (D107,
    // `restart`).
    let mut states = sync.state();
    let sync_state = state.clone();
    let (recovered, recovered_rx) = mpsc::unbounded_channel::<Stepped>();
    let (signals, signals_rx) = mpsc::unbounded_channel();
    let sync_recovered = recovered.clone();
    let sync_signals = signals.clone();
    tasks.push(tokio::spawn(
        async move {
            let mut failing = Vec::new();
            while let Some(reported) = states.next().await {
                sync_state.log_failure(&reported, &mut failing);
                // The state after the report, and whether the step asks for
                // the facts again, are the core's (AS-5, GT-13).
                let report = state::report_of(&reported);
                let stepped = sync_state.sync_reported(report);
                if stepped.refresh_facts || stepped.returned {
                    let _asked = sync_recovered.send(stepped);
                }
                if stepped.switch_queue {
                    let _asked = sync_switch_queue.send(());
                }
                if !stepped.heard || sync_signals.send(SyncSignal::Report(report)).is_err() {
                    break;
                }
            }
        }
        .instrument(span.clone()),
    ));
    // The room list's state: one stored after a sync response says that sync
    // works (AS-16), and every one goes to the command loop, whose core resets
    // its count of failures on it (D107). After an error only a response
    // brings the account back to `Syncing`, and with it the facts refresh.
    let mut list_states = sync.room_list_service().state();
    let list_state_cell = state.clone();
    tasks.push(tokio::spawn(
        async move {
            while let Some(reported) = list_states.next().await {
                let list = notify::list_state(&reported);
                if kyubi_core::sync_restart::responded(list) {
                    let stepped = list_state_cell.responded();
                    if stepped.refresh_facts || stepped.returned {
                        let _asked = recovered.send(stepped);
                    }
                    if stepped.switch_queue {
                        let _asked = switch_queue.send(());
                    }
                    if !stepped.heard {
                        break;
                    }
                }
                if signals.send(SyncSignal::List(list)).is_err() {
                    break;
                }
            }
        }
        .instrument(span.clone()),
    ));
    // A restore's questions are answered once the room list is complete
    // for this run (`saved::list_complete`, D110): the room list service's
    // states are read against the server's count of every room and the
    // rooms the store holds, and the actor is told once.
    let (loaded, list_loaded) = mpsc::unbounded_channel();
    let (whole, list_whole) = oneshot::channel();
    let room_lists = sync.room_list_service();
    let service_states = room_lists.state();
    let all_rooms = room_lists.all_rooms().await.ok();
    drop(room_lists);
    let counted = client.clone();
    let backup_rooms = options.backup.as_ref().map(|b| b.rooms().clone());
    tasks.push(tokio::spawn(
        async move {
            let Some(all_rooms) = all_rooms else {
                return;
            };
            let mut service = service_states.get();
            let mut states = std::pin::pin!(service_states);
            let mut loading = std::pin::pin!(all_rooms.loading_state());
            let mut list = RoomListLoadingState::NotLoaded;
            loop {
                tokio::select! {
                    Some(state) = states.next() => service = state,
                    Some(state) = loading.next() => list = state,
                    else => return,
                }
                if super::saved::list_complete(&service, &list, counted.rooms().len()) {
                    let _told = loaded.send(());
                    let _told = whole.send(());
                    if let Some(rooms) = &backup_rooms {
                        rooms.rooms_listed();
                    }
                    return;
                }
            }
        }
        .instrument(span.clone()),
    ));
    // Whether the client counts a room without its threads.
    let threaded = !matches!(options.threading, Threading::Off);
    // The room list: every room not left, in the SDK's order.
    let list_events = events.clone();
    let list_keys = keys.clone();
    tasks.push(tokio::spawn(
        async move {
            let (stream, controller) = room_list.entries_with_dynamic_adapters(WHOLE_LIST);
            controller.set_filter(Box::new(new_filter_non_left()));
            let mut stream = std::pin::pin!(stream);
            while let Some(diffs) = stream.next().await {
                let mut activity = Vec::new();
                for diff in &diffs {
                    diff.clone()
                        .map(|item| activity.push(rows::activity(&list_keys, &item)));
                }
                let diffs = rows::entries(&list_keys, threaded, diffs).await;
                let _sent = list_events.send(AccountEvent::Activity(activity));
                if list_events.send(AccountEvent::Rooms(diffs)).is_err() {
                    break;
                }
            }
        }
        .instrument(span.clone()),
    ));
    // The space graph the SDK keeps over synced state (no request).
    let spaces = Arc::new(SpaceService::new(client.clone()).await);
    // The browsed tab's rooms: a second view of the room list whose SDK
    // filter follows the tab, rebuilt when the space graph changes.
    let (tabs, tab_choices) = mpsc::unbounded_channel();
    tasks.push(tokio::spawn(
        browse_tabs(
            tab_list,
            client.clone(),
            Arc::clone(&spaces),
            keys.clone(),
            threaded,
            events.clone(),
            tab_choices,
        )
        .instrument(span.clone()),
    ));
    // Sessions: write every refreshed session at once (skill gotcha 21).
    let changes = client.subscribe_to_session_changes();
    let sessions = Arc::new(sessions);
    let session_client = client.clone();
    let session_state = state.clone();
    let session_pool = options.pool.clone();
    // Kept apart from `tasks`: it is stopped before the pool is told the
    // actor stopped, so no rejection it reports outlives the stop.
    let session_task = SessionTask::spawn(
        changes,
        move || {
            let (client, sessions) = (session_client.clone(), Arc::clone(&sessions));
            async move {
                if let Some(session) = super::login::stored_session(&client) {
                    sessions.write(session).await;
                }
            }
        },
        move |soft_logout| {
            // Whether the sign-out is soft or hard is the core's answer,
            // from the state the rejection met (AS-1).
            let _stepped = session_state.token_rejected(soft_logout);
            // The pool notes it, seat or no seat; the account is no longer
            // signed in, so it stops being a candidate (KS-36, KS-39).
            if let Some(pool) = &session_pool {
                pool.token_rejected(acct);
            }
        },
        span.clone(),
    );
    // What holds back a room's sends (D251), whatever is open.
    let (held, looks) = HeldSends::new();
    let watch = held::Watch::new(
        client.clone(),
        keys.clone(),
        events.clone(),
        (held.clone(), looks),
    );
    let held_watch = tokio::spawn(watch.run().instrument(span.clone()));
    // How much of each file is sent (D1365).
    let (follower, uploads) = Follower::new(client.clone(), keys.clone(), events.clone());
    tasks.push(tokio::spawn(follower.run().instrument(span.clone())));
    // Whose identity changed (D870), from before the first sync on.
    let (identities, watch) = Identities::new(
        client.clone(),
        keys.clone(),
        options.send_to,
        events.clone(),
        Arc::clone(&thread_key),
        options.trust.clone(),
    );
    tasks.push(tokio::spawn(watch.run().instrument(span.clone())));
    // The second answer about who is trusted (D1414).
    let trust = options.trust.clone();
    if let Some(watch) = trust
        .clone()
        .and_then(|trust| trust::Watch::new(client.clone(), trust, options.send_to))
    {
        tasks.push(tokio::spawn(watch.run().instrument(span.clone())));
    }
    // Encryption: the recovery, backup and own-device states, and incoming
    // verification requests, which the SDK hands to event handlers: to-device
    // requests between devices, and in-room requests from other users.
    tasks.push(tokio::spawn(
        crypto::watch_status(client.clone(), events.clone()).instrument(span.clone()),
    ));
    tasks.push(tokio::spawn(
        crypto::watch_identities(client.clone(), Some(&identities), events.clone())
            .instrument(span.clone()),
    ));
    let (incoming, incoming_rx) = mpsc::unbounded_channel();
    tasks.push(tokio::spawn(
        own_keys::watch(client.clone(), incoming.clone()).instrument(span.clone()),
    ));
    let imported = options.sharing.as_ref().map(HistoryParts::imported);
    let requests = Arc::new(late::Requests::default());
    tasks.push(tokio::spawn(
        late::watch(client.clone(), Arc::clone(&sync), Arc::clone(&requests))
            .instrument(span.clone()),
    ));
    let to_device = incoming.clone();
    let in_room = incoming.clone();
    let seen = Arc::clone(&requests);
    let network_pulses = Arc::new(AtomicBool::new(false));
    let pulse_live = Arc::new(AtomicBool::new(false));
    let (pulse_tx, pulse_rx) = mpsc::channel::<NetworkPulse>(64);
    {
        let pulse_live = Arc::clone(&pulse_live);
        let mut states = sync.room_list_service().state();
        tasks.push(tokio::spawn(
            async move {
                while let Some(state) = states.next().await {
                    let running = matches!(
                        notify::list_state(&state),
                        kyubi_core::notify::ListState::Running
                    );
                    pulse_live.store(running, Ordering::Relaxed);
                }
            }
            .instrument(span.clone()),
        ));
    }
    let pulse_watch = Arc::clone(&network_pulses);
    let pulse_ids = notify_ids.clone();
    // The messages that replies answer (D690): what a sync says of one
    // counts from the first sync on.
    let mut handlers = keys.quotes().listen(&client);
    handlers.extend([
        client.add_event_handler(move |event: OriginalSyncRoomMessageEvent, room: Room| {
            let pulse_watch = Arc::clone(&pulse_watch);
            let pulse_live = Arc::clone(&pulse_live);
            let pulse_ids = pulse_ids.clone();
            let pulse_tx = pulse_tx.clone();
            async move {
                if !pulse_watch.load(Ordering::Relaxed)
                    || !pulse_live.load(Ordering::Relaxed)
                    || room.state() != RoomState::Joined
                {
                    return;
                }
                let pulse = NetworkPulse {
                    room_shared_id: pulse_ids.room(room.room_id()),
                    sender_shared_id: pulse_ids.user(&event.sender),
                    sender_colour_seed: super::avatars::seed(event.sender.as_str()),
                };
                // Bounded lossy channel (capacity 64): overflow is dropped so
                // a reconnect or burst never stalls sync or floods the UI.
                let _dropped = pulse_tx.try_send(pulse);
            }
        }),
        client.add_event_handler(
            move |event: ToDeviceKeyVerificationRequestEvent, client: Client| {
                let to_device = to_device.clone();
                async move {
                    if let Some(request) = client
                        .encryption()
                        .get_verification_request(&event.sender, &event.content.transaction_id)
                        .await
                    {
                        let _sent = to_device.send(Incoming::Request(request));
                    }
                }
            },
        ),
        client.add_event_handler(move |event: OriginalSyncRoomMessageEvent, client: Client| {
            let in_room = in_room.clone();
            let seen = Arc::clone(&seen);
            async move {
                if let MessageType::VerificationRequest(_) = &event.content.msgtype
                    && let Some(request) = client
                        .encryption()
                        .get_verification_request(&event.sender, &event.event_id)
                        .await
                {
                    seen.add(request.clone());
                    let _sent = in_room.send(Incoming::Request(request));
                }
            }
        }),
    ]);

    // When messages come in, heard from the first answer on (D709).
    let arrivals = arrivals::watch(arrivals::Parts {
        client: client.clone(),
        keys: keys.clone(),
        events: events.clone(),
        key: Arc::clone(&thread_key),
        starts: sync.starts(),
        clock: notify::now_ms,
    });
    tasks.push(tokio::spawn(arrivals.instrument(span.clone())));
    let left_spaces = space_list::forget_left(client.clone(), Arc::clone(&thread_key));
    tasks.push(tokio::spawn(left_spaces.instrument(span.clone())));

    let threads_active = ThreadsActive::default();
    let levels = Levels::new(client.clone(), acct, options.room_settings.clone());
    // The mutes are read before any event is reported (D340).
    let quiet = Quiet::start(quiet::Parts {
        client: client.clone(),
        acct,
        keys: keys.clone(),
        ids: options.notify.clone(),
        lookups: options.room_settings.clone(),
        levels: levels.clone(),
        threads: threads_active.clone(),
        events: events.clone(),
        key: Arc::clone(&thread_key),
    })
    .await;

    // Who deleted a message of the account's is heard of from the first sync
    // on (D1081).
    let mut own_deleted = None;
    let mut own_deleted_task = None;
    let mut hears = None;
    if let Some(ids) = options.notify.clone() {
        let parts = own_deleted::Parts {
            client: client.clone(),
            acct,
            keys: keys.clone(),
            ids,
            own_users: options.own_users.clone(),
            lookups: options.room_settings.clone(),
            events: events.clone(),
            key: Arc::clone(&thread_key),
        };
        let (list, passes, handler, follow) = OwnDeleted::start(parts).await;
        own_deleted = Some(list);
        hears = Some(passes);
        handlers.push(handler);
        own_deleted_task = Some(tokio::spawn(follow.instrument(span.clone())));
    }

    // Desktop notifications: the handler is registered before sync starts,
    // so every flagged event reaches the core's session, which reports none
    // that arrives before the session's first completed sync (NT-10).
    let (kept, kept_receipts) = KeptNews::new();
    let (look_further, further) = mpsc::unbounded_channel();
    if let Some(ids) = options.notify.clone() {
        // The room list's states tell the core's session when a sync of
        // the session has completed (NT-10).
        let list_states = sync
            .room_list_service()
            .state()
            .map(|state| notify::list_state(&state));
        let reported = notify::watch(
            notify::Watch {
                acct,
                client: client.clone(),
                keys: keys.clone(),
                ids,
                own_users: options.own_users.clone(),
                lookups: options.room_settings.clone(),
                levels: levels.clone(),
                threads: threads_active.clone(),
                threading: options.threading,
                quiet: Some(quiet.clone()),
                further,
                events: events.clone(),
                kept: kept_receipts,
                deletions: hears,
            },
            list_states,
        );
        tasks.push(tokio::spawn(reported.instrument(span.clone())));
    }

    let read_only = ReadOnly::new(
        client.clone(),
        keys.clone(),
        acct,
        options.room_settings.clone(),
    )
    .with_identities(identities.clone());
    let (join_requests, watched) = Requests::start(requests::Parts {
        acct,
        client: client.clone(),
        keys: keys.clone(),
        ids: options.notify.clone(),
        lookups: options.room_settings.clone(),
        read_only: read_only.clone(),
        events: events.clone(),
    });
    handlers.extend(watched);

    // Names and topics that are encrypted are read before any list shows a
    // room, and from the first sync on (D1090).
    let updates = client.subscribe_to_all_room_updates();
    let sealed_state = encrypted_state::Reader::start(encrypted_state::Parts {
        client: client.clone(),
        keys: keys.clone(),
        key: Arc::clone(&thread_key),
        busy: busy.clone(),
        imported: imported.clone(),
    })
    .await;
    tasks.push(tokio::spawn(
        sealed_state.run(updates).instrument(span.clone()),
    ));

    // Before sync starts, so that no answer is missed.
    let list_states = sync.room_list_service().state();
    let (heard, listens) = Heard::listen(&client, list_states);
    tasks.push(tokio::spawn(listens.instrument(span.clone())));

    // Who removed the account from a room is heard of from the first sync
    // on, against what the store had before it (D438).
    let put_out = match options.notify.clone() {
        Some(ids) => {
            let parts = put_out::Parts {
                client: client.clone(),
                acct,
                keys: keys.clone(),
                ids,
                own_users: options.own_users.clone(),
                lookups: options.room_settings.clone(),
                levels: levels.clone(),
                quiet: quiet.clone(),
                events: events.clone(),
                key: Arc::clone(&thread_key),
            };
            Some(PutOut::start(parts).await)
        }
        None => None,
    };
    if let Some(put_out) = put_out.clone() {
        let list_states = sync
            .room_list_service()
            .state()
            .map(|state| notify::list_state(&state));
        tasks.push(tokio::spawn(
            put_out
                .follow(list_states, list_whole)
                .instrument(span.clone()),
        ));
    }

    let (settled, settling) = crypto::Settled::after_start(client.clone());
    tasks.push(tokio::spawn(settling.instrument(span.clone())));
    let turns = Turns::default();
    let waits = SlowWaits::told(events.clone());
    let loads = Loads::at(&turns, &waits);
    // Before the first sync, so that the index hears of every one (D893).
    let index = options.index.clone().unwrap_or_else(MessageIndex::none);
    let following = index.follow(&client).await;
    sync.tell(following.asks());
    // And what says which room keys go to the backup, which a sync asks for.
    if let Some(backup) = &options.backup {
        let serving = backup
            .rooms()
            .serve(client.clone(), acct, options.room_settings.clone());
        tasks.push(tokio::spawn(serving.instrument(span.clone())));
    }
    // An account told to end while it started sends nothing: the command
    // loop hears the same signal first and stops the actor.
    if !halts.given() {
        sync.start().await;
    }
    span.in_scope(|| tracing::info!(name: log_events::ACCOUNT_STARTED, presence_offline));
    // The key pool: the seat is taken once sync runs, so a candidate that
    // becomes available is asked for the rows that wait. Taking it
    // subscribes the account's room-key stream first.
    let seat = match &options.pool {
        Some(pool) if !halts.given() => {
            key_pool::take_seat(pool, acct, options.receive_from, &client, imported.as_ref()).await
        }
        _ => None,
    };
    let seat = seat.map(|(seat, seat_tasks)| {
        let _entered = span.enter();
        tasks.extend(key_pool::spawn(
            &seat,
            seat_tasks,
            acct,
            &client,
            options.backup_download,
            &keys,
        ));
        seat
    });
    let quotes = keys.quotes().runner(
        client.clone(),
        keys.clone(),
        state.clone(),
        seat.clone(),
        events.clone(),
        imported.clone(),
    );
    if let Some(quotes) = quotes {
        tasks.push(tokio::spawn(quotes.run().instrument(span.clone())));
    }
    let polls = Polls::new(client.clone(), keys.clone(), state.clone());
    let threads = Threads::new(
        client.clone(),
        keys.clone(),
        events.clone(),
        Arc::clone(&thread_key),
    )
    .with_ids(ids)
    .with_active(threads_active)
    .with_busy(busy.clone())
    .with_polls(polls.watch())
    .with_seat(seat.clone())
    .with_numbers(options.notify.clone())
    .with_loads(loads.clone())
    .with_kept(Some(kept.clone()))
    .with_settings(acct, options.room_settings.clone())
    .with_levels(levels.clone(), threaded);
    let drafts = DraftStore::new(
        client.clone(),
        keys.clone(),
        threads.ids().clone(),
        Arc::clone(&thread_key),
    );
    let reaction_uses = ReactionUses::new(client.clone(), Arc::clone(&thread_key));
    let member_lists = FetchedLists::new(Arc::clone(&thread_key));
    let pins = Pins::new(client.clone(), keys.clone(), events.clone()).at(&turns, &read_only);
    let reaches = Reaches::new(acct, options.own_users.clone(), keys.clone());
    let members = Members::new(
        client.clone(),
        keys.clone(),
        reaches.clone(),
        events.clone(),
        busy.clone(),
    );
    let room_infos = RoomInfos::new(client.clone(), keys.clone(), events.clone(), busy.clone())
        .with_backup(options.backup.clone());
    let room_previews =
        RoomPreviews::new(client.clone(), keys.clone(), events.clone(), busy.clone())
            .with_rooms(previewed);
    let people = People::new(
        client.clone(),
        keys.clone(),
        events.clone(),
        busy.clone(),
        options.send_to,
    )
    .with_identities(identities.clone());
    let reader = options.sharing.clone().map(|parts| history_share::Reader {
        read_only: Some(read_only.clone()),
        client: client.clone(),
        keys: keys.clone(),
        parts,
        send_to: options.send_to,
        identities: Some(identities.clone()),
    });
    let (sharing, sharing_tasks) = Sharing::new(
        reader,
        events.clone(),
        Arc::clone(&thread_key),
        busy.clone(),
        read_only.clone(),
        turns.behind(),
    );
    links.tell(sharing.own_joins());
    if let Some(sharing) = sharing_tasks {
        tasks.push(tokio::spawn(sharing.offers.run().instrument(span.clone())));
        tasks.push(tokio::spawn(sharing.ahead.run().instrument(span.clone())));
    }
    index.attend(client.clone());
    let searches = Searches::new(
        client.clone(),
        keys.clone(),
        events.clone(),
        busy.clone(),
        index.clone(),
    )
    .with_numbers(found)
    .with_shares(acct, options.indexes.clone())
    .with_loads(loads.clone());
    let focused = Focused::new(client.clone(), keys.clone(), events.clone())
        .with_seat(seat.clone())
        .with_loads(loads.clone());
    let threaded = !matches!(options.threading, Threading::Off);
    let receipts = Receipts::new(client.clone(), acct, options.room_settings.clone())
        .with_kept(threaded, Some(kept.clone()));
    let marks = MarkReader {
        client: client.clone(),
        keys: keys.clone(),
        ids: options.notify.clone(),
        settings: options
            .room_settings
            .clone()
            .map(|lookups| (acct.to_string(), lookups)),
        threaded,
        news: Some(kept),
        sent: receipts.sent(),
    };
    let (read_elsewhere, elsewhere) = mpsc::unbounded_channel();
    let follows = tokio::spawn(
        read_together::run(
            read_together::Parts {
                client: client.clone(),
                settings: marks.settings.clone(),
                threaded,
                news: marks.news.clone(),
            },
            elsewhere,
        )
        .instrument(span.clone()),
    );
    let send_checks = SendChecks::new(acct, options.room_settings.clone());
    let history = {
        let _entered = span.enter();
        History::start(history::Parts {
            client: client.clone(),
            acct,
            keys: keys.clone(),
            events: events.clone(),
            index: index.clone(),
            lookups: options.room_settings.clone(),
            indexes: options.indexes.clone(),
            turns: turns.behind(),
            loads: loads.clone(),
            sync: sync.state(),
            answers: sync.room_list_service().state(),
            times: options.history_times,
        })
    };
    let pictures = Pictures::new(options.decoder.clone());
    let moderation = Moderation::new(
        client.clone(),
        acct,
        keys.clone(),
        (read_only.clone(), reaches.clone()),
        events.clone(),
        busy.clone(),
        turns.clone(),
    )
    .decoding(pictures.clone())
    .with_ahead(sharing.ahead());
    // Somebody the user has invited may get the room's state with the next
    // message there (D1094).
    let messages = client.send_queue().subscribe();
    tasks.push(tokio::spawn(
        moderation
            .resend_parts()
            .follow(messages)
            .instrument(span.clone()),
    ));
    let avatars = Avatars::new(
        client.clone(),
        acct,
        keys.clone(),
        events.clone(),
        options.room_settings.clone(),
        pictures.clone(),
    )
    .recording(options.linked.clone());
    let previews = Previews::new(
        client.clone(),
        acct,
        keys.clone(),
        events.clone(),
        options.room_settings.clone(),
        pictures.clone(),
    )
    .with_seat(seat.clone());
    let packs = Packs::new(
        client.clone(),
        keys.clone(),
        Arc::clone(&spaces),
        events.clone(),
        busy.clone(),
    );
    let bots = Bots::new(client.clone(), keys.clone(), events.clone(), busy.clone());
    let downloads = Downloads::new(
        client.clone(),
        acct,
        keys.clone(),
        busy.clone(),
        options.room_settings.clone(),
        pictures.clone(),
    )
    .with_seat(seat.clone());
    let texts = Texts::new(
        client.clone(),
        acct,
        keys.clone(),
        events.clone(),
        busy.clone(),
        options.room_settings.clone(),
    )
    .with_seat(seat.clone());
    let file_looks = FileLooks::new(
        client.clone(),
        acct,
        keys.clone(),
        events.clone(),
        busy.clone(),
        options.room_settings.clone(),
        &downloads,
    );
    tasks.push(tokio::spawn(avatars.own_profile().instrument(span.clone())));
    let mut gate = GateInputs::new(
        recovered_rx,
        acct,
        options.room_settings.clone(),
        options.facts_timer,
    );
    if options.room_settings.is_some() {
        let _entered = span.enter();
        gate.watch_levels(levels, keys.clone(), events.clone());
    }
    let rail = Rail::start(
        client.clone(),
        keys.clone(),
        Arc::clone(&spaces),
        events.clone(),
        gate.lookups(),
        gate.refreshed(),
    )
    .instrument(span.clone())
    .await;
    spawn_owner(
        serve(Actor {
            client,
            sync,
            sync_rests: None,
            settled,
            recovering: recovering::Work::default(),
            keys,
            acct,
            naming: device::Turns::default(),
            busy,
            events,
            timelines: HashMap::new(),
            unfilled: Vec::new(),
            again: Vec::new(),
            unbuilt: Vec::new(),
            closed: HashMap::new(),
            tasks,
            held_watch,
            identities,
            broadcast_waits: Vec::new(),
            session_task,
            state,
            restart: Restart::new(options.restart_bounds, signals_rx),
            halts,
            resend: Resend::new(options.restart_bounds, send_updates, switch_queue_rx),
            tabs,
            commands,
            incoming,
            incoming_rx,
            handlers,
            flows: HashMap::new(),
            requests,
            reset: identity_reset::Reset::new(),
            deed: None,
            asking: own_keys::Asking::new(),
            invite_reasons: HashMap::new(),
            invite_agreed: HashMap::new(),
            flow_rooms: HashMap::new(),
            invites: PendingInvites::empty(),
            seat,
            rooms,
            gate,
            rail,
            hierarchies: Hierarchies::keeping(Arc::clone(&thread_key)),
            spaces,
            pins,
            members,
            moderation,
            turns,
            loads,
            waits,
            history,
            following: Some(following),
            join_requests,
            room_infos,
            backup: options.backup.clone(),
            people,
            room_previews,
            searches,
            index,
            notify_ids,
            network_pulses,
            network_known: Arc::default(),
            pulse_rx,
            network_changes: None,
            focused,
            links,
            threads,
            polls,
            receipts,
            heard,
            marks,
            look_further,
            read_elsewhere,
            follows,
            quiet,
            put_out,
            own_deleted,
            own_deleted_task,
            send_checks,
            held,
            read_only,
            avatars,
            previews,
            texts,
            packs,
            bots,
            pressed: UnderWay::default(),
            downloads,
            file_looks,
            uploads,
            items: Items::default(),
            pictures,
            own_users: options.own_users.clone(),
            linked: options.linked.clone(),
            reaches,
            finds: super::saved::Finds::default(),
            drafts,
            reaction_uses,
            member_lists,
            sharing,
            trust,
            list_loaded,
            put_off: PutOff::new(),
            bridge: bridge::Bridge::new(options.tor),
        })
        .instrument(span),
    );
    Ok(())
}

/// What came of sending one invite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InviteSent {
    /// It did not go out.
    No,
    /// It went out, but the request that gives its reason after it failed.
    WithoutReason,
    /// All of it went out.
    Yes,
}

/// An open timeline and the route to its forwarding task.
struct OpenTimeline {
    timeline: Arc<Timeline>,
    /// Asks the forwarding task to send its rows again as a reset.
    resend: mpsc::UnboundedSender<()>,
    /// The claim set its filter was built with.
    claims: TimelineClaims,
    /// Whether it was built to hide the replies in threads.
    hides: bool,
    /// How many times the room's timeline was built before this one: its
    /// rows' keys are made with it.
    generation: u64,
    /// The forwarding task, stopped when the timeline is built again.
    forward: tokio::task::AbortHandle,
    /// What that task says of the people typing, which ends with it.
    typists: Arc<Typists>,
    /// Whether the homeserver was asked for the room's members, since when
    /// the room is among the account's room subscriptions. A timeline built
    /// again keeps it.
    known: bool,
    /// Whether the account's turn to ask for its first screen has come
    /// (D333). Its forwarding task reads it, and asks for none before.
    fetched: Arc<AtomicBool>,
    /// Held by what loads page after page until a message shows.
    seeking: Seeking,
}

struct Actor {
    incoming: mpsc::UnboundedSender<Incoming>,
    incoming_rx: mpsc::UnboundedReceiver<Incoming>,
    handlers: Vec<EventHandlerHandle>,
    flows: HashMap<FlowKey, Flow>,
    /// The same requests, for the readings of late messages (D395).
    requests: Arc<late::Requests>,
    /// The reset of the account's identity (D390).
    reset: identity_reset::Reset,
    /// The last deed that began (`super::deed`), one of [`Self::tasks`].
    deed: Option<tokio::task::AbortHandle>,
    /// The requests for the account's own keys (D393).
    asking: own_keys::Asking,
    /// The reasons of the invites in flight or failed that have one, by the invite's key.
    invite_reasons: HashMap<u64, Reason>,
    /// What the user agreed to about the invites in flight or failed that
    /// go to another account of theirs, by the invite's key.
    invite_agreed: HashMap<u64, OwnAsked>,
    /// The direct room of each running in-room flow, subscribed to while
    /// the flow runs.
    flow_rooms: HashMap<FlowKey, OwnedRoomId>,
    /// The invites in flight or failed, as `kyubi_core::invite` keeps them.
    invites: PendingInvites,
    client: Client,
    sync: Arc<AccountSync>,
    /// Whether sync rests while a reset offers new keys to the server, and
    /// if so whether it starts again after ([`Actor::resume_sync`]).
    sync_rests: Option<bool>,
    /// The end of what the SDK does for the account's encryption at a start.
    settled: crypto::Settled,
    /// The work on its recovery (D1368).
    recovering: recovering::Work,
    keys: Keys,
    /// The account, for the core's permits on a device's name.
    acct: AcctId,
    /// Whose turn it is to change a device's name or take it away.
    naming: device::Turns,
    busy: Busy,
    events: mpsc::UnboundedSender<AccountEvent>,
    timelines: HashMap<RoomKey, OpenTimeline>,
    /// The open timelines whose first screen was not asked for yet, in the
    /// order they were opened ([`Command::FetchTimelines`]).
    unfilled: Vec<RoomKey>,
    /// The open timelines that were opened once more, whose rooms' members
    /// the next [`Command::FetchTimelines`] asks for where they are still
    /// missing and somebody is warned of.
    again: Vec<RoomKey>,
    /// The timelines to open at the next [`Command::FetchTimelines`], since
    /// building them asks the homeserver.
    unbuilt: Vec<(RoomKey, TimelineClaims)>,
    /// The generation each closed timeline's next opening builds its row
    /// keys with, so its rows never take the keys of the rows it had.
    closed: HashMap<RoomKey, u64>,
    tasks: Vec<JoinHandle<()>>,
    /// What follows the send queue (`held::Watch`). It may switch a room's
    /// queue on.
    held_watch: JoinHandle<()>,
    /// Whose identity changed, and what that holds back.
    identities: Identities,
    /// The waits for the messages of broadcasts. Each may switch its room's
    /// queue on.
    broadcast_waits: Vec<JoinHandle<()>>,
    /// The task that follows the client's session changes: it writes
    /// refreshed tokens and reports rejected ones.
    session_task: SessionTask,
    /// The account's state, shared with the sync task and the session
    /// task.
    state: StateCell,
    /// When the account's sync starts again after an error (D107).
    restart: Restart,
    /// When the account's send queue is switched on again (D320).
    resend: Resend,
    /// What ends the actor at once.
    halts: Halts,
    /// The account's seat in the key pool, if it is in one.
    seat: Option<Seat>,
    tabs: mpsc::UnboundedSender<Tab>,
    commands: Commands,
    /// The rooms' and spaces' own settings, sealed in the account's file.
    rooms: SealedRooms,
    /// What the feature-module gate reads, and the modules' services.
    gate: GateInputs,
    /// The space rail (D940).
    rail: Rail,
    /// The open space browsers' hierarchies.
    hierarchies: Hierarchies,
    /// The account's space service, which the navigator's tabs also
    /// follow; leaving a space asks it for the rooms under the space.
    spaces: Arc<SpaceService>,
    /// The open pinned-events lists.
    pins: Pins,
    /// The followed member lists.
    members: Members,
    moderation: Moderation,
    /// The turns of what acts on many rooms or people (D681).
    turns: Turns,
    /// When the user loads messages, which the fetching of old ones gives
    /// way to.
    loads: Loads,
    /// Tells what the user waits for, once it is slow.
    waits: SlowWaits,
    /// What fetches the account's old messages (D893).
    history: History,
    /// The message index's hold on the syncs of this run.
    following: Option<Following>,
    /// Who asks to join the account's rooms, and its own requests (D742).
    join_requests: Requests,
    /// The rooms the room info views follow.
    room_infos: RoomInfos,
    backup: Option<BackupParts>,
    /// The people the person panels follow.
    people: People,
    /// The open previews of rooms the account is not in.
    room_previews: RoomPreviews,
    /// The open searches.
    searches: Searches,
    /// What the searches look in.
    index: MessageIndex,
    /// Profile-wide opaque interner shared with [`AccountHandle::shared_room`].
    notify_ids: ProfileIds,
    /// Whether synced messages emit [`AccountEvent::NetworkPulse`].
    network_pulses: Arc<AtomicBool>,
    /// The rooms' members, while the network map is open.
    network_known: Arc<tokio::sync::Mutex<network_map::Known>>,
    /// Bounded lossy queue carrying live synced message pulses (capacity 64).
    pulse_rx: mpsc::Receiver<NetworkPulse>,
    /// Says when the network map has to read again, while one is open; gone
    /// with its value.
    network_changes: Option<network_changes::Watch>,
    /// The open event-focused timelines (D68).
    focused: Focused,
    /// The events Matrix links named that were not loaded.
    links: links::Links,
    /// Thread timelines, thread lists and the thread memory.
    threads: Threads,
    /// The relations of the polls shown, and poll sends.
    polls: Polls,
    /// Automatic read receipts and typing notices.
    receipts: Receipts,
    /// The first sync answer, which a question for the receipt waits for
    /// (D520).
    heard: Heard,
    /// What a room is marked read with (D431).
    marks: MarkReader,
    /// Where the rooms to look further back through go (D434).
    look_further: mpsc::UnboundedSender<super::look::LookFurther>,
    /// Where goes what the profile's other accounts have read (D1249).
    read_elsewhere: mpsc::UnboundedSender<ReadElsewhere>,
    /// What counts that as read.
    follows: JoinHandle<()>,
    /// The mutes, and what "Does this notify?" is answered from.
    quiet: Quiet,
    /// The rooms the account was put out of; `None` where the account
    /// reports no notifications.
    put_out: Option<PutOut>,
    /// The account's messages that others deleted; `None` as above.
    own_deleted: Option<OwnDeleted>,
    /// What takes in the deletions heard of. It ends by itself.
    own_deleted_task: Option<JoinHandle<()>>,
    /// The send-as check's state.
    send_checks: SendChecks,
    /// What holds back each room's sends (D251).
    held: HeldSends,
    /// The gate of read-only rooms (D350).
    read_only: ReadOnly,
    /// The avatars the UI asks for.
    avatars: Avatars,
    /// The image previews the UI asks for.
    previews: Previews,
    /// The text files the UI asks for.
    texts: Texts,
    /// The image packs of its rooms.
    packs: Packs,
    bots: Bots,
    /// The buttons whose press is on its way.
    pressed: UnderWay,
    /// The files the user saves or views.
    downloads: Downloads,
    /// What the files the UI draws give away.
    file_looks: FileLooks,
    /// Follows the uploads.
    uploads: Uploads,
    /// The prepared attachments, by handle.
    items: Items,
    /// The account's way to the decoder of pictures.
    pictures: Pictures,
    /// The user IDs of the profile's accounts, read at each verification
    /// ask.
    own_users: Option<ProfileUsers>,
    /// Where it records what the user's accounts have in common.
    linked: Option<Linked>,
    /// What an invitation to one of the user's accounts is held back by.
    reaches: Reaches,
    /// A restore's questions, held until the room list is complete (D110).
    finds: super::saved::Finds,
    /// The account's stored drafts.
    drafts: DraftStore,
    /// How often the account sent each reaction from here (D516).
    reaction_uses: ReactionUses,
    /// The rooms whose member list was fetched whole (D1271).
    member_lists: FetchedLists,
    /// What it shares of rooms' older messages, and is offered.
    sharing: Sharing,
    /// Kyubi's own record of the account's keys (D1414).
    trust: Option<Arc<TrustStore>>,
    /// Told once, when the room list is complete for this run.
    list_loaded: mpsc::UnboundedReceiver<()>,
    put_off: PutOff,
    /// The account's connect gate, for a `tor` account.
    bridge: bridge::Bridge,
}

/// Spends a request permit for `step`, taken by the account `acct`, and
/// gives the user it names, as the SDK's calls take it: the bytes the permit
/// was asked about, which are a user ID's. Fails for a permit another
/// account asked for, or one for another step (KV-17), and never for a user
/// the permit was asked about as a `UserId`.
fn permitted_user(
    permit: RequestPermit<'_>,
    acct: AcctId,
    step: RequestStep,
) -> Result<&UserId, CryptoError> {
    let user = permit
        .spend(kyubi_core::key_pool::AcctId::new(acct.as_u128()), step)
        .ok_or(CryptoError::NotAllowed)?;
    std::str::from_utf8(user)
        .ok()
        .and_then(|text| <&UserId>::try_from(text).ok())
        .ok_or(CryptoError::UnknownUser)
}

/// Streams the browsed tab's rooms. The tab's SDK filter is rebuilt when
/// the tab changes and when the space graph does, since the rooms outside
/// any space and a space's children both depend on it. Starts on
/// [`Tab::Outside`]. `threaded` says whether the client counts threads apart.
async fn browse_tabs(
    list: matrix_sdk_ui::room_list_service::RoomList,
    client: Client,
    spaces: Arc<SpaceService>,
    keys: Keys,
    threaded: bool,
    events: mpsc::UnboundedSender<AccountEvent>,
    mut choices: mpsc::UnboundedReceiver<Tab>,
) {
    let (stream, controller) = list.entries_with_dynamic_adapters(WHOLE_LIST);
    let mut stream = std::pin::pin!(stream);
    let (initial, filter_stream) = spaces.subscribe_to_space_filters().await;
    let mut lists = SpaceLists::new(initial);
    let mut filter_stream = std::pin::pin!(filter_stream);
    let mut tab = Tab::Outside;
    // A space's child events order its rooms (D175). The SDK's filters hold
    // a space's rooms by room ID and do not change with that order, so the
    // events are followed themselves. Only the last one waits here, which
    // is enough: each reads every space again from the store.
    let child_events = client.observe_events::<SyncSpaceChildEvent, ()>();
    let mut child_events = child_events.subscribe();
    let mut children = space_children(&client, &spaces, &keys).await;
    controller.set_filter(tab_filter(tab, lists.whole(), &children, &keys));
    if events
        .send(AccountEvent::SpaceChildren(children.clone()))
        .is_err()
    {
        return;
    }
    loop {
        tokio::select! {
            diffs = stream.next() => {
                let Some(diffs) = diffs else { break };
                let diffs = rows::entries(&keys, threaded, diffs).await;
                if events.send(AccountEvent::TabRooms { tab, diffs }).is_err() {
                    break;
                }
            }
            choice = choices.recv() => {
                let Some(choice) = choice else { break };
                tab = choice;
                controller.set_filter(tab_filter(tab, lists.whole(), &children, &keys));
            }
            changed = filter_stream.next() => {
                let Some(changed) = changed else { break };
                if !lists.take(changed) {
                    continue;
                }
                children = space_children(&client, &spaces, &keys).await;
                controller.set_filter(tab_filter(tab, lists.whole(), &children, &keys));
                if events.send(AccountEvent::SpaceChildren(children.clone())).is_err() {
                    break;
                }
            }
            Some(_) = child_events.next() => {
                let now = space_children(&client, &spaces, &keys).await;
                if now != children {
                    children = now;
                    if matches!(tab, Tab::Space(_)) {
                        controller.set_filter(tab_filter(tab, lists.whole(), &children, &keys));
                    }
                    if events.send(AccountEvent::SpaceChildren(children.clone())).is_err() {
                        break;
                    }
                }
            }
        }
    }
}

/// The SDK room-list filter that shows a tab's rooms: one closure that
/// converts each room into the core's `RoomFacts` and asks
/// `kyubi_core::room_list::tab_lists` (RL-11, RL-12), with the space lists
/// converted from the SDK's `SpaceFilter`s when the tab or the space graph
/// changes. A level-0 filter is a top-level space's list, its direct
/// children; a level-1 filter lists all of a subspace's descendants
/// (matrix-sdk-ui 0.20.0 `SpaceFilter`). A pinned subspace's tab (D940)
/// lists its direct children as a top-level space's does, from `children`,
/// since no filter of the SDK's has them. Which of the SDK's memberships
/// count as having left a room is the core's `room_facts` (RL-17). Every
/// room is interned on sight, so a room the keys have not seen is converted
/// like any other.
fn tab_filter(
    tab: Tab,
    filters: &eyeball_im::Vector<SpaceFilter>,
    children: &[(RoomKey, Vec<RoomKey>)],
    keys: &Keys,
) -> BoxedFilterFn {
    let mut lists: Vec<kyubi_core::room_list::SpaceList> = filters
        .iter()
        .map(|f| kyubi_core::room_list::SpaceList {
            space: keys.room(&f.space_room.room_id).0,
            top_level: f.level == 0,
            rooms: f.descendants.iter().map(|room| keys.room(room).0).collect(),
        })
        .collect();
    if let Tab::Space(space) = tab
        && !lists.iter().any(|l| l.top_level && l.space == space.0)
    {
        let below = children.iter().filter(|(parent, _)| *parent == space);
        lists.extend(below.map(|(_, rooms)| kyubi_core::room_list::SpaceList {
            space: space.0,
            top_level: true,
            rooms: rooms.iter().map(|room| room.0).collect(),
        }));
    }
    let tab = tab.into();
    let keys = keys.clone();
    Box::new(move |item: &RoomListItem| {
        let room = kyubi_core::room_list::room_facts(
            keys.room(item.room_id()).0,
            membership(item.state()),
            item.is_space(),
            item.direct_targets_length() != 0,
        );
        kyubi_core::room_list::tab_lists(tab, room, &lists)
    })
}

/// The SDK's membership of a room as the core names it: the variant of the
/// same name.
pub(super) fn membership(state: RoomState) -> kyubi_core::room_list::Membership {
    use kyubi_core::room_list::Membership;
    match state {
        RoomState::Joined => Membership::Joined,
        RoomState::Left => Membership::Left,
        RoomState::Invited => Membership::Invited,
        RoomState::Knocked => Membership::Knocked,
        RoomState::Banned => Membership::Banned,
    }
}

/// The commands that open a room or a thread whose send queue the SDK keeps
/// locked (D794): a timeline is built from that queue, and the account would
/// wait with it. Each comes back once the queue answers.
struct PutOff {
    again: mpsc::UnboundedSender<Command>,
    commands: mpsc::UnboundedReceiver<Command>,
    waiting: HashMap<(RoomKey, Option<ThreadKey>), tokio::task::AbortHandle>,
    /// The rooms among them that were to be fetched for meanwhile
    /// ([`Command::FetchTimelines`]).
    fetched: HashSet<RoomKey>,
}

impl PutOff {
    fn new() -> Self {
        let (again, commands) = mpsc::unbounded_channel();
        Self {
            again,
            commands,
            waiting: HashMap::new(),
            fetched: HashSet::new(),
        }
    }
}

/// The command loop. What the SDK's event handlers hand over is taken
/// first, so a flow's SAS is held before the UI, which hears of it only
/// afterwards, can send a command for it.
async fn run(actor: &mut Actor) -> Option<oneshot::Sender<()>> {
    actor.look_at_reaction_uses().await;
    loop {
        let mut late = false;
        let command = tokio::select! {
            biased;
            incoming = actor.incoming_rx.recv() => {
                if let Some(incoming) = incoming {
                    actor.take(incoming).await;
                }
                continue;
            }
            Some(stepped) = actor.gate.recovered.recv() => {
                actor.own_keys(OwnKeysInput::Online).await;
                if stepped.returned {
                    actor.polls.returned();
                }
                if stepped.refresh_facts {
                    actor.refresh_server_facts();
                }
                continue;
            }
            Some(()) = actor.list_loaded.recv() => {
                actor.join_requests.loaded();
                actor
                    .finds
                    .completed(&actor.client, &actor.keys, actor.threads.ids());
                if actor.resend.rooms_are_known() {
                    actor.switch_queue_if_due().await;
                }
                continue;
            }
            () = gate::facts_due(&mut actor.gate.timer) => {
                actor.refresh_server_facts();
                continue;
            }
            Some(signal) = actor.restart.signals.recv() => {
                actor.restart.take(signal);
                actor.own_keys_first_answer(signal).await;
                continue;
            }
            () = restart::due(&mut actor.asking.timer) => {
                actor.own_keys_wait_over().await;
                continue;
            }
            () = restart::due(&mut actor.restart.timer) => {
                actor.restart.timer = None;
                actor.restart_if_due().await;
                continue;
            }
            open = actor.bridge.changed() => {
                actor.bridge_changed(open).await;
                continue;
            }
            report = resend::heard(&mut actor.resend.updates) => {
                actor.resend.take(report);
                continue;
            }
            answer = actor.rail.answered() => {
                let _busy = actor.busy.raise();
                actor.order_answered(answer).await;
                continue;
            }
            Some(()) = actor.resend.asked.recv() => {
                actor.keys.quotes().online();
                actor.switch_queue_if_due().await;
                continue;
            }
            () = restart::due(&mut actor.resend.timer) => {
                actor.resend.timer = None;
                actor.switch_queue_if_due().await;
                continue;
            }
            Some((room, question)) = actor.heard.due.recv() => {
                let _busy = actor.busy.raise();
                actor.heard.settle(room);
                actor.unread(question).await;
                continue;
            }
            Some(pulse) = actor.pulse_rx.recv() => {
                if actor.network_pulses.load(Ordering::Relaxed) {
                    let _closed = actor.events.send(AccountEvent::NetworkPulse(pulse));
                }
                continue;
            }
            Some(put_off) = actor.put_off.commands.recv() => {
                late = true;
                Some(put_off)
            }
            command = actor.commands.recv() => command,
        };
        let command = command?;
        // One asked for anew waits for a new turn of the account.
        if let Command::OpenTimeline { room, .. } | Command::CloseTimeline { room } = &command
            && !late
        {
            actor.put_off.fetched.remove(room);
        }
        let Some(command) = actor.put_off_opening(command).await else {
            continue;
        };
        let flows = &actor.flows;
        let of_own_device = |flow| {
            flows
                .get(&flow)
                .is_some_and(|held| held.request.is_self_verification())
        };
        let Some(command) = actor.recovering.holds(command, of_own_device) else {
            continue;
        };
        // A read-only room or account refuses here what others would see
        // (D350). Counted as busy until the command is carried out, so the
        // idle signal does not fall in between.
        let _asking = read_only::is_asked(&command).then(|| actor.busy.raise());
        let invites = &actor.invites;
        let Some(command) = actor
            .read_only
            .admit(command, |key| invites.get(key).map(|i| RoomKey(i.room)))
            .await
        else {
            continue;
        };
        match command {
            Command::OpenTimeline { room, claims } => {
                let _busy = actor.busy.raise();
                actor.open_timeline(room, claims).await;
                actor.look_at_timeline(room);
                if actor.put_off.fetched.remove(&room) {
                    actor.fetch_late(room).await;
                }
            }
            Command::CloseTimeline { room } => {
                let _busy = actor.busy.raise();
                actor.close_timeline(room);
            }
            Command::FetchTimelines => {
                let _busy = actor.busy.raise();
                actor.fetch_timelines().await;
            }
            Command::Paginate { room, done } => actor.paginate(room, done),
            Command::FetchSentEvent { room, row, done } => {
                actor.fetch_sent_event(room, row, done).await;
            }
            Command::LookForKey {
                room,
                shown_in,
                row,
                done,
            } => actor.look_for_key(room, shown_in, row, done),
            Command::SendText {
                send_as,
                room,
                body,
                done,
            } => {
                let _busy = actor.busy.raise();
                let result = actor.check_and_send(send_as, room, &body).await;
                let _answered = done.send(sent_logged(result));
            }
            Command::Broadcast(command) => actor.broadcast(command).await,
            Command::PrepareAttachment {
                room,
                thread,
                attachment,
                original_quality,
                done,
            } => {
                let target = LookupFor::of(thread.as_ref());
                actor
                    .prepare_attachment((room, target), attachment, original_quality, done)
                    .await;
            }
            Command::SameFile(ask) => {
                let _busy = actor.busy.raise();
                actor.same_file(ask).await;
            }
            Command::DiscardAttachment { item } => actor.items.discard(item),
            Command::BrowseTab { tab } => {
                let _sent = actor.tabs.send(tab);
            }
            Command::LoadAvatars { asks } => actor.avatars.load(&asks),
            Command::LoadPreviews { wants } => actor.previews.load(wants),
            Command::PlayImage { want, done } => actor.previews.play(want, done),
            Command::PlayAttachment { item, done } => {
                actor.previews.play_item(actor.items.reviewed(item), done);
            }
            Command::DrawCode { wants } => actor.previews.draw(wants),
            Command::PreviewTexts { wants } => actor.texts.load(wants),
            Command::ViewText { file, room, done } => actor.texts.view(file, room, done),
            Command::LookAtFiles { wants } => actor.file_looks.look(wants),
            // One given before the runner ran.
            Command::Quotes(command) => {
                let _unheard = actor.keys.quotes().command(command);
            }
            // Before the arms of the same three, which look in the timeline.
            command @ (Command::SendReply { .. }
            | Command::SendSticker(_)
            | Command::SendAttachment { .. })
                if actor.answers_held(&command) =>
            {
                Box::pin(actor.send_held(command)).await;
            }
            Command::OlderPhotos(ask) => actor.file_looks.older(ask),
            Command::CancelUpload { id } => actor.uploads.cancel(id),
            Command::LoadImagePacks { room, drawn } => {
                let online = matches!(actor.sync.state().get(), SyncState::Running);
                actor.packs.load(room, drawn, online);
            }
            Command::LoadBotCommands { room } => {
                let online = matches!(actor.sync.state().get(), SyncState::Running);
                actor.bots.load(room, online);
            }
            Command::SendToBot(mut send) => {
                let _busy = actor.busy.raise();
                let result = match send.button.take() {
                    None => actor.bot_command(&send).await,
                    Some(button) => actor.press_button(&send, button).await,
                };
                let _answered = send.done.send(sent_logged(result));
            }
            Command::HeldImagePacks { room } => actor.packs.load(room, true, false),
            Command::SendAttachment {
                send_as,
                room,
                target,
                thread,
                answers,
                send,
                notify,
                confirmed,
                done,
            } => {
                let _busy = actor.busy.raise();
                let result = match (thread, answers) {
                    (Some(thread), None) => {
                        let file = InThread::File(send);
                        actor
                            .send_in_thread(send_as, room, thread, target, file)
                            .await
                    }
                    (thread, Some(row)) => {
                        let action = RowAction::File { send, notify };
                        let (place, confirmed) = answering(room, thread, row, confirmed);
                        actor
                            .check_and_act(send_as, place, target, action, confirmed)
                            .await
                    }
                    (None, None) => actor.attachment(send_as, room, target, &send).await,
                };
                let _answered = done.send(sent_logged(result));
            }
            Command::SendSticker(send) => {
                let _busy = actor.busy.raise();
                let StickerSend {
                    send_as,
                    room,
                    target,
                    thread,
                    answers,
                    image,
                    notify,
                    confirmed,
                    done,
                } = send;
                let sticker = Box::new(image.as_sticker());
                let result = match (thread, answers) {
                    (Some(thread), None) => {
                        let sticker = InThread::Sticker(sticker);
                        actor
                            .send_in_thread(send_as, room, thread, target, sticker)
                            .await
                    }
                    (thread, Some(row)) => {
                        let action = RowAction::Sticker { sticker, notify };
                        let (place, confirmed) = answering(room, thread, row, confirmed);
                        actor
                            .check_and_act(send_as, place, target, action, confirmed)
                            .await
                    }
                    (None, None) => actor.sticker(send_as, room, target, sticker).await,
                };
                let _answered = done.send(sent_logged(result));
            }
            Command::FetchFile { file, room, done } => actor.downloads.fetch(file, room, done),
            Command::ViewImage {
                file,
                room,
                palette,
                done,
            } => actor.downloads.view(file, room, palette, done),
            Command::ViewDrawing {
                text,
                room,
                palette,
                done,
            } => actor.downloads.view_drawing(text, room, palette, done),
            Command::PlayFile { file, room, done } => actor.downloads.play(file, room, done),
            Command::Join { room, done } => {
                let _busy = actor.busy.raise();
                let _answered = done.send(logged("join", actor.join(room).await));
            }
            Command::Invite {
                room,
                user,
                reason,
                own,
                done,
            } => {
                let _busy = actor.busy.raise();
                // A key that names no room the client knows is no input to
                // the core: there is nothing to invite into, so nothing is
                // kept as failed (Q70).
                // Nor is one the user has to agree to first (D821).
                let result = if actor.known_room(room).is_none() {
                    Err(CryptoError::UnknownRoom)
                } else if let Err(asked) = actor.may_invite(&user.0, own) {
                    Err(CryptoError::AsksOwn(asked))
                } else {
                    let user = actor.keys.user(&user.0);
                    actor
                        .invite(
                            InviteInput::UserInvite {
                                room: room.0,
                                user: user.0,
                            },
                            (reason, own),
                        )
                        .await
                };
                let _answered = done.send(result);
            }
            Command::RetryInvite { invite, done } => {
                let _busy = actor.busy.raise();
                let result = actor
                    .invite(InviteInput::UserRetry { key: invite.0 }, (None, None))
                    .await;
                let _answered = done.send(result);
            }
            Command::InviteWithoutHistory { invite, done } => {
                let _busy = actor.busy.raise();
                let result = actor
                    .invite(
                        InviteInput::UserWithoutHistory { key: invite.0 },
                        (None, None),
                    )
                    .await;
                let _answered = done.send(result);
            }
            Command::RequestVerification { user, done } => {
                let _busy = actor.busy.raise();
                // A request makes a new flow: the core's flow steps have
                // nothing to ask before it, and `request_verification` asks
                // its `request_permit` before each call (KV-14).
                let result = actor.request_verification(&user.0, None).await;
                let _answered = done.send(logged("request_verification", result));
            }
            Command::RequestMemberVerification { user, shown, done } => {
                let _busy = actor.busy.raise();
                // As for `RequestVerification` above.
                let result = match actor.keys.user_id(user) {
                    Some(id) => actor.request_verification(&id, shown).await,
                    None => Err(CryptoError::UnknownUser),
                };
                let _answered = done.send(logged("request_verification", result));
            }
            Command::RequestOwnVerification { done } => {
                let _busy = actor.busy.raise();
                // As for `RequestVerification` above.
                let result = actor.request_own_verification().await;
                let _answered = done.send(logged("request_own_verification", result));
            }
            Command::IdentityStatus { user, done } => {
                let result = actor.identity_status(&user.0).await;
                let _answered = done.send(logged("identity_status", result));
            }
            Command::AcceptVerification { flow, done } => {
                let result = actor.accept_verification(flow).await;
                let _answered = done.send(logged("accept_verification", result));
            }
            Command::StartSas { flow, done } => {
                let result = match actor.permitted(flow, FlowAction::StartSas) {
                    Ok((request, _sas)) => request
                        .start_sas()
                        .await
                        .map(|_sas| ())
                        .map_err(CryptoError::at("emoji verification start")),
                    Err(e) => Err(e),
                };
                let _answered = done.send(logged("start_sas", result));
            }
            Command::AcceptSas { flow, done } => {
                let result = match actor.permitted(flow, FlowAction::AcceptSas) {
                    Ok((_request, Some(sas))) => sas
                        .accept()
                        .await
                        .map_err(CryptoError::at("emoji verification acceptance")),
                    // `AcceptSas` is permitted only at a SAS's step (KV-8).
                    Ok((_request, None)) => Err(CryptoError::NotAllowed),
                    Err(e) => Err(e),
                };
                let _answered = done.send(logged("accept_sas", result));
            }
            Command::ConfirmSas { flow, shown, done } => {
                let result = match actor.permitted(flow, FlowAction::Confirm) {
                    Ok((_request, Some(sas))) => actor.confirm_sas(flow, &sas, shown).await,
                    // `Confirm` is permitted only at a SAS's step (KV-8).
                    Ok((_request, None)) => Err(CryptoError::NotAllowed),
                    Err(e) => Err(e),
                };
                let _answered = done.send(logged("confirm_sas", result));
            }
            Command::CancelVerification { flow, done } => {
                let result = match actor.permitted(flow, FlowAction::Cancel) {
                    Ok((request, _sas)) => request
                        .cancel()
                        .await
                        .map_err(CryptoError::at("verification cancellation")),
                    Err(e) => Err(e),
                };
                let _answered = done.send(logged("cancel_verification", result));
            }
            Command::EnableRecovery { done } => {
                actor.work_on_recovery(recovering::Ask::SetUp(done));
            }
            Command::RenewRecoveryKey { done } => {
                actor.work_on_recovery(recovering::Ask::NewKey(done));
            }
            Command::ResetIdentity { by_user, done } => {
                let result = actor.reset_move(by_user).await;
                let _answered = done.send(logged("reset_identity", result));
            }
            Command::Recover { key, done } => {
                actor.work_on_recovery(recovering::Ask::UseKey(key, done));
            }
            Command::SendReply {
                send_as,
                room,
                thread,
                row,
                target,
                body,
                notify,
                confirmed,
                done,
            } => {
                let _busy = actor.busy.raise();
                let action = RowAction::Reply { body, notify };
                let (place, confirmed) = answering(room, thread, row, confirmed);
                let result = actor
                    .check_and_act(send_as, place, target, action, confirmed)
                    .await;
                let _answered = done.send(sent_logged(result));
            }
            Command::React {
                send_as,
                room,
                thread,
                row,
                target,
                key,
                confirmed,
                done,
            } => {
                let _busy = actor.busy.raise();
                let (sent, added) = oneshot::channel();
                let action = RowAction::React(Press { key, sent });
                let place = edits::Place { room, thread, row };
                // It writes nothing that answers the thread.
                let confirmed = Confirmed {
                    row: confirmed,
                    root: false,
                };
                let result = actor
                    .check_and_act(send_as, place, target, action, confirmed)
                    .await;
                let _answered = done.send(sent_logged(result));
                // After the answer: whoever waits for it waits for no setting.
                if let Ok(key) = added.await {
                    let target = LookupFor::of(place.thread.as_ref());
                    actor.count_reaction(room, target, &key).await;
                }
            }
            Command::ChangeMessage(ChangeMessage {
                send_as,
                target,
                place,
                change,
                done,
            }) => {
                let _busy = actor.busy.raise();
                let scope = match change {
                    Change::Edit { .. } | Change::SendAgain { .. } => Confirms::Session,
                    Change::Delete { .. } | Change::GiveUp { .. } => Confirms::Itself,
                };
                let asked = Asked {
                    scope,
                    target: LookupFor::of(place.thread.as_ref()),
                };
                let result = actor
                    .check_and_change(send_as, asked, target, place, change)
                    .await;
                let _answered = done.send(sent_logged(result));
            }
            Command::RefreshServerFacts {
                policy,
                capabilities,
            } => {
                actor.gate.set_facts_inputs(policy, capabilities);
                actor.refresh_server_facts();
            }
            Command::CountWaiting { done } => {
                let _answered = done.send(held::count(&actor.client).await);
            }
            Command::WatchRoomFacts {
                room,
                send,
                settings,
            } => actor.watch_room_facts(room, send, settings),
            Command::ChangeRoomSettings {
                room,
                changes,
                done,
            } => {
                let _busy = actor.busy.raise();
                let kind = RoomEditKind::Change(changes);
                let result = actor.edit_room_settings(room, kind).await;
                let _answered = done.send(result);
            }
            Command::RestoreRoomSetting { key, rooms, done } => {
                let _busy = actor.busy.raise();
                let _answered = done.send(actor.restore_room_setting(&key, rooms).await);
            }
            Command::ResetRoomSettings { room, done } => {
                let _busy = actor.busy.raise();
                let result = actor.edit_room_settings(room, RoomEditKind::Clear).await;
                let _answered = done.send(result);
            }
            Command::TypeRoomSettings { room, typed, done } => {
                let _busy = actor.busy.raise();
                let kind = RoomEditKind::Text(typed);
                let result = actor.edit_room_settings(room, kind).await;
                let _answered = done.send(result);
            }
            Command::ReloadRoomSettings => {
                let _busy = actor.busy.raise();
                if matches!(actor.rooms.reload().await, Ok(true)) {
                    actor.settings_changed();
                    actor.gate.report_spaces().await;
                }
            }
            Command::ReportRoomSettings { room, done } => {
                let _busy = actor.busy.raise();
                let _answered = done.send(actor.report_room_settings(room).await);
            }
            Command::DiscardRoomSettings { done } => {
                let _busy = actor.busy.raise();
                let result = actor.rooms.discard().await;
                actor.settings_changed();
                let _answered = done.send(result);
            }
            Command::RefreshRoomSettings => actor.settings_changed(),
            Command::WatchSpaceSetting { key } => actor.watch_space_setting(key),
            Command::ArrangeSpace { space, to, done } => {
                let _busy = actor.busy.raise();
                let _answered = done.send(actor.arrange_space(space, to).await);
            }
            Command::PinSpace {
                space,
                pinned,
                done,
            } => {
                let _busy = actor.busy.raise();
                let _answered = done.send(actor.pin_space(space, pinned).await);
            }
            Command::UnwatchRoomFacts { room } => actor.gate.unwatch(room),
            Command::StartServices { module, services } => {
                actor.start_services(module, &services);
            }
            Command::StopServices { module } => actor.gate.stop_services(module),
            Command::OpenHierarchy {
                browser,
                target,
                account,
                space,
            } => {
                let result = actor
                    .hierarchies
                    .open(
                        &actor.client,
                        &actor.keys,
                        &actor.events,
                        browser,
                        target,
                        kyubi_core::space::BrowserContext { account, space },
                    )
                    .await;
                hierarchy_logged("open_hierarchy", &result);
            }
            Command::PageHierarchy { browser, permit } => {
                let page = actor.hierarchies.page(&actor.events, browser, permit);
                actor.asked_beside(async move {
                    hierarchy_logged("page_hierarchy", &page.await);
                });
            }
            Command::JoinChild {
                browser,
                room,
                done,
            } => {
                let join = actor
                    .hierarchies
                    .join(&actor.client, &actor.keys, browser, room);
                let join = actor.joining(room, join);
                actor.asked_beside(async move {
                    let result = join.await;
                    hierarchy_logged("join_child", &result);
                    let _answered = done.send(result);
                });
            }
            Command::PreviewChild {
                browser,
                room,
                done,
            } => {
                let preview = actor
                    .hierarchies
                    .preview(&actor.client, &actor.keys, browser, room);
                actor.asked_beside(async move {
                    let result = preview.await;
                    hierarchy_logged("preview_child", &result);
                    let _answered = done.send(result);
                });
            }
            Command::PrepareLeave { browser, done } => {
                let _busy = actor.busy.raise();
                let spaces = Arc::clone(&actor.spaces);
                let result = actor
                    .hierarchies
                    .prepare_leave(&spaces, &actor.keys, browser)
                    .await;
                hierarchy_logged("prepare_leave", &result);
                let _answered = done.send(result);
            }
            Command::CloseHierarchy { browser } => actor.hierarchies.close(browser),
            Command::JoinedRooms { done } => {
                let _answered = done.send(spaces::joined_rooms(&actor.client, &actor.keys));
            }
            Command::Drafts(command) => {
                let _busy = actor.busy.raise();
                actor.draft_command(command).await;
            }
            Command::LookAtReactionUses => {
                let _busy = actor.busy.raise();
                actor.look_at_reaction_uses().await;
            }
            Command::Saved(super::saved::SavedCommand::Name {
                rooms,
                threads,
                people,
                done,
            }) => {
                let ids = actor.threads.ids();
                let names = super::saved::name(&actor.keys, ids, &rooms, &threads, &people);
                let _answered = done.send(names);
            }
            Command::Saved(super::saved::SavedCommand::Find {
                rooms,
                threads,
                people,
                done,
            }) => {
                // Answered once the room list is complete for this run, and
                // held until then: a store that has not synced every room
                // cannot say that one is gone (D110).
                actor.finds.ask(
                    &actor.client,
                    &actor.keys,
                    actor.threads.ids(),
                    super::saved::Asked {
                        rooms,
                        threads,
                        people,
                    },
                    done,
                );
            }
            Command::SpaceEditor { space, done } => {
                let _answered = done.send(space_edits::editor(&actor.client, &space).await);
            }
            Command::SpaceParentEditor { child, done } => {
                let _answered = done.send(space_edits::parent_editor(&actor.client, &child).await);
            }
            Command::EditSpaceChild {
                space,
                child,
                edit,
                done,
            } => {
                let _busy = actor.busy.raise();
                let result =
                    space_edits::edit(&actor.client, &actor.keys, &space, &child, edit).await;
                let _answered = done.send(result);
            }
            Command::Polls(command) => {
                let _busy = actor.busy.raise();
                match actor
                    .module_send_permit(
                        command.send_check(),
                        LookupFor::of(command.thread().as_ref()),
                    )
                    .await
                {
                    Ok(permit) => {
                        if let PollCommand::Room { room, active: true } = &command
                            && let Some(id) = actor.keys.room_id(*room)
                        {
                            actor.polls.watch().wait_for_new(&id);
                        }
                        // A row of a thread panel is looked for in the
                        // thread's open timeline, in its own key space.
                        let room = command.room();
                        let timeline = match command.thread() {
                            Some(thread) => actor.threads.open_timeline(room, thread),
                            None => actor
                                .timelines
                                .get(&room)
                                .map(|open| (Arc::clone(&open.timeline), open.generation)),
                        };
                        actor.polls.command(command, timeline, permit).await;
                    }
                    Err(refusal) => command.refuse(refusal),
                }
            }
            Command::Threads(ThreadCommand::Page { room, thread, done }) => {
                let busy = actor.busy.raise();
                actor.threads.page(room, thread, done, Some(busy));
            }
            Command::Threads(command) => {
                let _busy = actor.busy.raise();
                // The key pool's question comes before the send-as check.
                let timelines = &actor.timelines;
                let main = |room| timelines.get(&room).map(|open| Arc::clone(&open.timeline));
                if actor.threads.asks_first(&command, main).await {
                    command.refuse_with(ThreadError::NeedsConfirmation);
                    continue;
                }
                // Next the message's length, as in `Actor::check_and_send`.
                let composed = match command.message() {
                    Some((room, text)) => {
                        let composed = actor.compose(room, LookupFor::Thread, text).await;
                        match asked_first(composed) {
                            Ok(composed) => Some(composed),
                            Err(asks) => {
                                command.refuse(asks);
                                continue;
                            }
                        }
                    }
                    None => None,
                };
                let checked = match actor
                    .module_send_permit(command.send_check(), LookupFor::Thread)
                    .await
                {
                    Ok(permit) => permit
                        .zip(composed)
                        .map(|(permit, composed)| {
                            let acct = actor.send_checks.acct();
                            let room = RoomKey(permit.room());
                            let message = ThreadMessage::of(composed?, acct, room)?;
                            Ok((permit, message))
                        })
                        .transpose(),
                    Err(refusal) => Err(refusal),
                };
                match checked {
                    Ok(send) => {
                        if let ThreadCommand::Open { room, .. } = &command {
                            actor.look_at_sends(*room);
                        }
                        let timelines = &actor.timelines;
                        actor
                            .threads
                            .command(
                                command,
                                |room| {
                                    timelines
                                        .get(&room)
                                        .map(|open| (Arc::clone(&open.timeline), open.generation))
                                },
                                send,
                            )
                            .await;
                        actor.follow_threads().await;
                    }
                    Err(refusal) => command.refuse(refusal),
                }
            }
            Command::Pins(command) => {
                let busy = actor.busy.raise();
                let in_thread = match command.row() {
                    Some((room, row)) => actor.threads.timeline_with(room, row).await,
                    None => None,
                };
                let timelines = &actor.timelines;
                actor
                    .pins
                    .command_in(
                        command,
                        |room| {
                            in_thread.clone().or_else(|| {
                                timelines
                                    .get(&room)
                                    .map(|open| (Arc::clone(&open.timeline), open.generation))
                            })
                        },
                        actor.seat.as_ref(),
                        busy,
                    )
                    .await;
            }
            Command::Focus(FocusCommand::Open {
                room,
                target,
                focus,
            }) => {
                let _busy = actor.busy.raise();
                // The event the UI's target names, resolved here so no
                // event ID leaves the actor.
                let event = match target {
                    // Kept for the panel's next opening, after a restart in
                    // place (D541): the list it was picked from is gone then.
                    FocusTarget::Pinned(entry) => {
                        let event = actor.pins.event_of_entry(room, entry).await;
                        actor.keys.opened(entry, event)
                    }
                    FocusTarget::Thread(thread) => actor
                        .threads
                        .root_of(thread)
                        .filter(|(room_id, _)| actor.keys.room_id(room).as_ref() == Some(room_id))
                        .map(|(_, root)| root),
                    FocusTarget::Link(key) => actor.links.event(key, room),
                };
                actor.focused.open(room, focus, event).await;
            }
            Command::Focus(FocusCommand::Close { focus }) => actor.focused.close(focus),
            Command::Identities(IdentityCommand::Settle {
                answer,
                people,
                done,
            }) => {
                let _busy = actor.busy.raise();
                let result = actor.identities.answer(answer, people).await;
                let _answered = done.send(logged("settle_identity", result));
            }
            Command::Identities(IdentityCommand::Block { people, done }) => {
                let _busy = actor.busy.raise();
                let result = actor.identities.block(people).await;
                let _answered = done.send(logged("settle_identity_by_block", result));
            }
            Command::Identities(IdentityCommand::BlockPerson { who, act, done }) => {
                let _busy = actor.busy.raise();
                let result = actor.identities.block_person(who, act).await;
                let _answered = done.send(logged("block_person", result));
            }
            Command::Identities(IdentityCommand::NoteOwn { shown, done }) => {
                let _busy = actor.busy.raise();
                let result = actor.identities.note_own(shown).await;
                let _answered = done.send(logged("note_own_identity", result));
            }
            Command::Focus(FocusCommand::Paginate { focus, done }) => {
                actor.focused.paginate(focus, done, actor.busy.raise());
            }
            Command::Members(command) => actor.members.command(command),
            Command::Moderation(mut command) => {
                if let ModerationCommand::DeleteMessages { batch, .. } = &mut command {
                    batch.unasked = actor.unasked_of(batch).await;
                }
                actor.moderation.command(command);
            }
            Command::Messages(command) => actor.act_on_messages(command).await,
            Command::RoomInfo(command) => actor.room_infos.command(command),
            Command::Person(command) => actor.people.command(command),
            Command::LocateFile { file, room, done } => {
                let _busy = actor.busy.raise();
                let timelines = &actor.timelines;
                let answer = match actor.file_looks.message(file, room).await {
                    Some(event) => {
                        let live = |room| {
                            timelines.get(&room).map(|open: &OpenTimeline| {
                                (Arc::clone(&open.timeline), open.generation)
                            })
                        };
                        let links = &mut actor.links;
                        let place = links::locate(&actor.keys, links, &live, room, event).await;
                        Some((room, place))
                    }
                    None => None,
                };
                let _gone = done.send(answer);
            }
            Command::History(command) => actor.history.command(command),
            Command::RoomPreview(command) => match command {
                PreviewCommand::Open { preview, of, done } => {
                    let target = match of {
                        PreviewOf::Link(href) => links::room_target(&href),
                        PreviewOf::Child { browser, room } => {
                            actor.hierarchies.target(&actor.keys, browser, room)
                        }
                        PreviewOf::Room(room) => {
                            room_preview::target_of_room(&actor.client, &actor.keys, room).await
                        }
                        PreviewOf::Again => actor.room_previews.target(preview),
                    };
                    actor.room_previews.open(preview, target, done);
                }
                PreviewCommand::Show { preview } => actor.room_previews.show(preview),
                PreviewCommand::Ask { preview, act } => actor.room_previews.ask(preview, act),
                PreviewCommand::Join { preview, done } => actor.join_previewed(preview, done),
                PreviewCommand::Close { preview } => actor.room_previews.close(preview),
            },
            Command::Search(command) => match command {
                SearchCommand::Open { search, scope } => actor.searches.open(search, scope),
                SearchCommand::Query {
                    search,
                    asked,
                    text,
                    bounds,
                } => actor.searches.query(search, asked, text, bounds),
                SearchCommand::Older { search } => actor.searches.older(search),
                SearchCommand::Close { search } => actor.searches.close(search),
                SearchCommand::Locate { hit, done } => {
                    let _busy = actor.busy.raise();
                    let timelines = &actor.timelines;
                    let answer = match actor.searches.event(hit) {
                        Some((room, event)) => {
                            let live = |room| {
                                timelines.get(&room).map(|open: &OpenTimeline| {
                                    (Arc::clone(&open.timeline), open.generation)
                                })
                            };
                            let place =
                                links::locate(&actor.keys, &mut actor.links, &live, room, event)
                                    .await;
                            Some((room, place))
                        }
                        None => None,
                    };
                    let _gone = done.send(answer);
                }
            },
            Command::ReadElsewhere(read) => {
                // Where nothing notifies, nothing is counted.
                let _told = actor.read_elsewhere.send(read);
            }
            Command::LookFurther(ask) => {
                // Where nothing notifies, nothing is looked for.
                let _asked = actor.look_further.send(ask);
            }
            Command::Exposure(command) => actor.exposure(command),
            Command::TorCircuits { done } => actor.bridge.tell_circuits(done),
            Command::RenameDevice(command) => {
                let (client, keys) = (actor.client.clone(), actor.keys.clone());
                let (acct, turn) = (actor.acct, actor.naming.give());
                actor.start(async move {
                    let _over = turn.come().await;
                    device::rename(&client, acct, &keys, command, device::local_names()).await;
                });
            }
            Command::RemoveDeviceName(command) => {
                let (client, keys) = (actor.client.clone(), actor.keys.clone());
                let (acct, turn) = (actor.acct, actor.naming.give());
                actor.start(async move {
                    let _over = turn.come().await;
                    device::remove_name(&client, acct, &keys, command).await;
                });
            }
            Command::Devices(command) => {
                // A new recovery key that is not out yet counts like a reset.
                let resetting = actor.reset.under_way() || actor.recovering.makes_key();
                let work =
                    devices::command(actor.client.clone(), actor.keys.clone(), resetting, command);
                actor.start(work);
            }
            Command::Deed(command) => {
                let busy = actor.deed.as_ref().is_some_and(|task| !task.is_finished());
                let counter = actor.busy.clone();
                if let Some(deed) = deed::begin(&actor.client, &actor.keys, busy, counter, command)
                {
                    // Busy while a request is out, not for as long as a
                    // question is open.
                    let task = tokio::spawn(deed.run().in_current_span());
                    actor.deed = Some(task.abort_handle());
                    actor.tasks.retain(|task| !task.is_finished());
                    actor.tasks.push(task);
                }
            }
            Command::Report(command) => {
                let _busy = actor.busy.raise();
                let shown = match command.subject {
                    Subject::Event(row) | Subject::Sender(row) => {
                        actor.timeline_with(command.room, row).await
                    }
                    Subject::Room | Subject::Member(_) => None,
                };
                let unsupported = reporting::send_in(
                    &actor.client,
                    &actor.keys,
                    command,
                    |_room| shown.clone(),
                    actor.seat.as_ref(),
                )
                .await;
                // A module endpoint answered `M_UNRECOGNIZED`: the server
                // facts are read again (features-and-mscs.md, When the gate
                // is re-evaluated).
                if unsupported {
                    actor.refresh_server_facts();
                }
            }
            Command::Quiet(command) => actor.quiet(command).await,
            Command::Rejoin { room, done } => actor.rejoin(room, done),
            Command::PutOutSeen(rooms) => {
                if let Some(put_out) = &actor.put_out {
                    put_out.seen(&rooms).await;
                }
            }
            Command::DeletionsSeen(events) => {
                if let Some(own_deleted) = &actor.own_deleted {
                    own_deleted.seen(&events).await;
                }
            }
            Command::Receipts(command) => actor.receipt(command).await,
            Command::Unread(command) => {
                let _busy = actor.busy.raise();
                actor.unread(command).await;
            }
            Command::Links(LinkCommand::Join {
                href,
                reason,
                stop,
                done,
            }) => {
                actor.join_listed(href, reason, stop, done);
            }
            Command::Links(LinkCommand::Permalink { room, row, done }) => {
                actor.permalink(room, row, done).await;
            }
            Command::Links(command) => {
                let _busy = actor.busy.raise();
                let (timelines, threads) = (&actor.timelines, &actor.threads);
                let focused = &actor.focused;
                links::command(
                    &actor.client,
                    &actor.keys,
                    actor.marks.ids.as_ref(),
                    &mut actor.links,
                    (&actor.read_only, &actor.reaches),
                    |room, shown| match shown {
                        Shown::Room => timelines
                            .get(&room)
                            .map(|open| (Arc::clone(&open.timeline), open.generation)),
                        Shown::Thread(thread) => threads.open_timeline(room, thread),
                        Shown::Event(focus) => focused.open_timeline(focus),
                    },
                    command,
                )
                .await;
            }
            Command::Reach(command) => actor.reach(command),
            Command::CreateRoom(command) => actor.create_room(command),
            Command::ChangeMembership(command) => actor.change_membership(command),
            Command::Knock(command) => actor.knock(command).await,
            Command::ShareHistory(command) => actor.share_history(command),
            Command::MarkRead(command) => actor.mark_read(command),
            Command::ReadInvitation { room, done } => actor.read_invitation(room, done),
            Command::ReadKeyLoss { done } => {
                let _busy = actor.busy.raise();
                let _answered = done.send(actor.read_key_loss().await);
            }
            Command::KeyFile(command) => actor.key_file(command),
            Command::SignOut { done } => {
                let _busy = actor.busy.raise();
                let ok = tokio::time::timeout(SIGN_OUT_LIMIT, actor.client.logout())
                    .await
                    .is_ok_and(|answer| answer.is_ok());
                log_events::ended!(
                    ok, info | warn,
                    name: log_events::ACCOUNT_SIGNED_OUT,
                    ok
                );
                let _answered = done.send(ok);
            }
            Command::CollectNetworkMap {
                cutoff_ms,
                mut done,
            } => {
                let client = actor.client.clone();
                let index = actor.index.clone();
                let ids = actor.notify_ids.clone();
                let keys = actor.keys.clone();
                let lists = actor.member_lists.clone();
                let known = Arc::clone(&actor.network_known);
                actor.tasks.retain(|task| !task.is_finished());
                actor.tasks.push(tokio::spawn(async move {
                    let collected = async {
                        let mut known = known.lock().await;
                        network_map::collect(
                            &client, &index, &ids, &keys, &mut known, &lists, cutoff_ms,
                        )
                        .await
                    };
                    // A map that has closed waits for no answer.
                    let snap = tokio::select! {
                        biased;
                        () = done.closed() => return,
                        snap = collected => snap,
                    };
                    let _answered = done.send(snap);
                }));
            }
            Command::LeaveNetworkMap => {
                actor.network_known = Arc::default();
            }
            Command::WatchNetworkPulses { enabled } => {
                actor.network_pulses.store(enabled, Ordering::Relaxed);
                if !enabled {
                    while actor.pulse_rx.try_recv().is_ok() {}
                }
            }
            Command::WatchNetworkChanges { enabled } => {
                actor.network_changes = enabled.then(|| {
                    network_changes::Watch::start(&actor.client, &actor.index, actor.events.clone())
                });
            }
            Command::FetchMembers(command) => actor.fetch_members(command),
            Command::Stop { done } => return Some(done),
            Command::Wake => {
                actor.restart.wake();
                actor.history.wake();
            }
            Command::Shutdown => return None,
        }
    }
}

/// How long a stopping actor lets the waits of broadcasts finish.
const STOP_WAITS: Duration = Duration::from_millis(250);

/// How long a stopping actor lets the list of own messages that somebody else
/// deleted take in what it heard of (D1081).
const LAST_DELETIONS: Duration = Duration::from_secs(2);

/// How long a stopping actor waits for its databases to close.
const STOP_STORES: Duration = Duration::from_secs(5);

/// Runs the command loop until it ends or the actor is told to end at once
/// ([`Halts`]), which drops the command being carried out and those that
/// wait, but for the drafts given before the stop, the uploads taken back and what
/// was asked of the fetching of old messages; then ends everything the
/// actor started, and answers each [`Command::Stop`] last.
async fn serve(mut actor: Actor) {
    let halts = actor.halts.clone();
    let stopped = tokio::select! {
        biased;
        () = halts.wait() => None,
        stopped = run(&mut actor) => stopped,
    };
    actor.stop_recovery().await;
    // Each stop goes back to the commands at once: they outlive this
    // function when the account's runtime ends in the middle of it.
    let mut found = stopped.is_some();
    actor.commands.owed.extend(stopped);
    // The handle sends its `Stop` before it gives the signal.
    while !found && halts.own.given() {
        match actor.commands.recv().await {
            Some(Command::Stop { done }) => {
                actor.commands.owed.push(done);
                found = true;
            }
            Some(Command::Drafts(
                command @ (DraftCommand::Store { .. } | DraftCommand::Settle { .. }),
            )) => actor.draft_command(command).await,
            Some(Command::History(command)) => actor.history.command(command),
            Some(Command::CancelUpload { id }) => actor.uploads.cancel(id),
            Some(_dropped) => {}
            None => break,
        }
    }
    // A signal it shares with others comes without a stop, and a pause of the
    // fetching that was sent before it holds all the same.
    while let Some(command) = actor.commands.ready() {
        match command {
            Command::Stop { done } => actor.commands.owed.push(done),
            Command::History(command) => actor.history.command(command),
            Command::CancelUpload { id } => actor.uploads.cancel(id),
            _dropped => {}
        }
    }
    // An actor whose handles are gone counts as told to stop too.
    actor.halts.own.give();
    // What the send queue keeps stays in the store, and a room's sending
    // task takes no further request.
    actor.switch_queues_off().await;
    // A receipt that waits for its time does not go out while the rest stops.
    actor.follows.abort();
    let _ended = (&mut actor.follows).await;
    actor.drafts.finish().await;
    actor.hierarchies.close_all();
    actor.threads.stop();
    actor.polls.stop();
    actor.pins.stop();
    actor.members.stop();
    actor.moderation.stop();
    actor.join_requests.stop();
    actor.room_infos.stop().await;
    actor.people.stop().await;
    actor.room_previews.stop().await;
    actor.searches.stop().await;
    actor.history.stop().await;
    actor.focused.stop();
    actor.avatars.stop().await;
    actor.previews.stop().await;
    actor.texts.stop().await;
    actor.packs.stop().await;
    actor.bots.stop().await;
    actor.downloads.stop().await;
    actor.file_looks.stop().await;
    actor.gate.stop_all().await;
    actor.rail.stop().await;
    actor.sync.stop().await;
    // The session task is stopped, and waited for, before the pool hears of
    // the stop: a token rejection it reported after the stop would be noted
    // on the account's next actor (KS-39). It runs until sync has stopped
    // and ends after the write it is in, so a token refreshed while sync
    // stops is still written, and nothing is written once a `Stop` is
    // answered, when a removal deletes the account's secrets.
    actor.session_task.end().await;
    for handler in actor.handlers.drain(..) {
        actor.client.remove_event_handler(handler);
    }
    for task in &actor.tasks {
        task.abort();
    }
    // The seat's asker is among them: once they have ended, none of the
    // account's own rows can reach the pool after its stop (KS-40).
    for task in actor.tasks.drain(..) {
        let _ended = task.await;
    }
    // No sync brings a deletion twice, so what was heard is kept first. Whoever
    // could tell it of more is gone.
    if let Some(mut task) = actor.own_deleted_task.take() {
        let ended = tokio::time::timeout(LAST_DELETIONS, &mut task).await;
        if ended.is_err() {
            task.abort();
            let _ended = task.await;
        }
    }
    // Nothing writes to the event cache any more. The index lets go of the
    // client here.
    actor.index.stop().await;
    actor.asking.drop_request().await;
    if let Some(seat) = &actor.seat {
        seat.leave();
    }
    // What a stopped actor's state is called is the core's (AS-6): a
    // signed-out account stays signed out.
    let _stepped = actor.state.stopped();
    // Every connection of the databases closes here, in order, so that
    // SQLite writes its log back and removes it, and the keys and pages it
    // held go with them. One that does not close in time closes with the
    // runtime.
    let _closed = tokio::time::timeout(STOP_STORES, actor.client.pause()).await;
    // The client and everything else the actor holds go before a `Stop`
    // is answered, so a removal's deletions come after them. A connection
    // still open closes on a background thread (deadpool-sync 0.2.0's
    // `SyncWrapper::drop`), which the deletions wait out
    // (`super::removal`).
    let commands = std::mem::replace(&mut actor.commands, Commands::none());
    let following = actor.following.take();
    // The links outlive this run in the account's handle, and hold the client
    // for telling of rooms joined by one (B1422).
    actor.links.tell(None);
    drop(actor);
    // Once the last clone of the client is gone, no sync is still being
    // handled (D893). The index's own connection closes here.
    if let Some(following) = following {
        following.end().await;
    }
    // Answers them, those that came while the actor was ending too, or
    // leaves them to who ends the account's runtime.
    drop(commands);
}

/// The page size of the actor's room-list views: every room. The UI needs
/// the whole list, since the navigator's tree draws a space's children only
/// from the rooms listed and the room picker searches the list.
/// matrix-sdk-ui's dynamic adapters show only the first `page_size` rooms
/// of the sorted list until `add_one_page` is called (matrix-sdk-ui
/// 0.20.0, `RoomList::entries_with_dynamic_adapters`); a page of 200 hid
/// the least recent rooms of a larger account, and with them a space's
/// quiet children (audit finding RL-1). The SDK already filters and sorts
/// every room it holds; the page only cuts what it sends on. Paging by
/// viewport is the performance plan's item 6
/// (performance-and-responsiveness.md).
const WHOLE_LIST: usize = usize::MAX;

/// How long the server may take over a sign-out: an OAuth server is asked
/// without the SDK's own limits, and the actor serves nothing else
/// meanwhile.
const SIGN_OUT_LIMIT: Duration = Duration::from_secs(60);

/// How long the question whether keys are at stake waits for the ones that
/// are on their way to the key backup.
const KEYS_SENT_WITHIN: Duration = Duration::from_secs(5);

/// Logs a failed send by its reason and what was beneath it, and passes the
/// result on.
fn sent_logged(result: Result<(), SendError>) -> Result<(), SendError> {
    if let Err(e) = &result {
        let reason = match e {
            SendError::NotOpen => "not_open",
            SendError::Queue(_) => "queue",
            SendError::NeedsConfirmation => "needs_confirmation",
            SendError::RootNeedsConfirmation => "root_needs_confirmation",
            SendError::NoSuchRow => "no_such_row",
            SendError::NotEditable => "not_editable",
            SendError::NotDeletable => "not_deletable",
            SendError::NotNamed => "not_named",
            SendError::BotChanged => "bot_changed",
            SendError::ButtonOff(_) => "button_off",
            SendError::NothingFailed => "nothing_failed",
            SendError::Busy => "busy",
            SendError::SentMeanwhile => "sent_meanwhile",
            SendError::MarkdownChanged => "markdown_changed",
            SendError::ConfirmSend => "confirm_send",
            SendError::Refused(SendRefusal::NotOwnAccount) => "not_own_account",
            SendError::Refused(SendRefusal::NotJoined) => "not_joined",
            SendError::Refused(SendRefusal::CrossContext) => "cross_context",
            SendError::SettingUnread => "setting_unread",
            SendError::HeldBack(why) => why.name(),
            SendError::MarkdownUnread => "markdown_unread",
            SendError::SpoilerTooLong(_) => "spoiler_too_long",
            SendError::Long(_) => "long",
            SendError::TooLarge(TooLarge::Edit) => "edit_too_large",
            SendError::TooLarge(TooLarge::File) => "file_too_large",
            SendError::TooLarge(TooLarge::Several) => "broadcast_too_large",
            SendError::NoSuchAttachment => "no_such_attachment",
            SendError::NotSent(NotSent::ParseFailed) => "attachment_parse_failed",
            SendError::NotSent(NotSent::Refused) => "attachment_refused",
            SendError::NotSent(NotSent::Unconfirmed) => "attachment_unconfirmed",
            SendError::NotSent(NotSent::NoName) => "attachment_no_name",
            SendError::UnstrippableUnread => "unstrippable_unread",
            SendError::NotTheSameFile => "not_the_same_file",
            SendError::PermitMismatch => "permit_mismatch",
            SendError::Gone => "gone",
        };
        let Cause { why, status, code } = fault::cause(e);
        tracing::warn!(name: log_events::ACCOUNT_SEND_FAILED, reason, why, status, code);
    }
    result
}

/// Logs what the processing step did with an attachment, by written-out
/// words and a count only.
fn prepared_logged(answer: Result<&Review, &PrepareError>) {
    use kyubi_media::{Done, MediaError};
    let broke = matches!(answer, Err(e) if !matches!(e, PrepareError::Stopped));
    let (outcome, findings) = match answer {
        Ok(review) => (
            match review.done {
                Done::Processed => "processed",
                Done::ReEncoded => "re_encoded",
                Done::AsIs => "as_is",
                Done::Ask => "ask",
                Done::Refused => "refused",
            },
            review.findings.len(),
        ),
        Err(e) => (
            match e {
                PrepareError::Media(MediaError::Decode) => "decode",
                PrepareError::Media(MediaError::Colour) => "colour",
                PrepareError::Media(MediaError::Encode) => "encode",
                PrepareError::Media(MediaError::Parts) => "parts",
                PrepareError::Media(MediaError::Tags) => "tags",
                PrepareError::Media(MediaError::Size) => "size",
                PrepareError::Media(MediaError::NoStep) => "no_step",
                PrepareError::SettingUnread => "setting_unread",
                PrepareError::NoPolicy => "no_policy",
                PrepareError::NotDrawnNow => "not_drawn_now",
                PrepareError::Stopped => "stopped",
                PrepareError::Gone => "gone",
                PrepareError::Altered => "altered",
            },
            0,
        ),
    };
    log_events::ended!(
        !broke, debug | warn,
        name: log_events::ACCOUNT_ATTACHMENT_PREPARED,
        outcome,
        findings
    );
}

/// What a [`Command::PrepareAttachment`] is answered with.
pub type PrepareOutcome = Result<Review, PrepareError>;

/// The channel a [`Command::PrepareAttachment`] is answered on, so a caller
/// needs no tokio of its own to make one.
pub fn prepare_reply() -> (
    oneshot::Sender<PrepareOutcome>,
    oneshot::Receiver<PrepareOutcome>,
) {
    oneshot::channel()
}

/// The thread a message goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToThread {
    /// The thread.
    pub thread: ThreadKey,
    /// Whether the user confirmed answering its root, which another
    /// account's keys decrypted (KS-24).
    pub confirmed: bool,
}

/// What the user confirmed of the messages that an act answers, which other
/// accounts' keys decrypted (KS-24).
#[derive(Clone, Copy)]
struct Confirmed {
    /// Acting on the row.
    row: bool,
    /// Answering the thread's root.
    root: bool,
}

/// Row `row` of `room`, or of `thread` of it, and what the user confirmed of
/// an answer to it.
fn answering(
    room: RoomKey,
    thread: Option<ToThread>,
    row: RowKey,
    confirmed: bool,
) -> (edits::Place, Confirmed) {
    let place = edits::Place {
        room,
        thread: thread.map(|to| to.thread),
        row,
    };
    let confirmed = Confirmed {
        row: confirmed,
        root: thread.is_some_and(|to| to.confirmed),
    };
    (place, confirmed)
}

/// What the user does with a row, as the actor carries it out. `notify` is
/// the bell's choice for a reply (D695).
enum RowAction {
    /// Reply with this text.
    Reply { body: DraftText, notify: bool },
    /// Toggle this reaction.
    React(Press),
    /// Reply with this sticker.
    Sticker {
        sticker: Box<StickerEventContent>,
        notify: bool,
    },
    /// Reply with this prepared file.
    File { send: AttachmentSend, notify: bool },
}

impl RowAction {
    /// Whether it sends a message, which stands in the thread of the row.
    const fn writes(&self) -> bool {
        match self {
            Self::Reply { .. } | Self::Sticker { .. } | Self::File { .. } => true,
            Self::React(_) => false,
        }
    }
}

/// What is sent in a thread beside the text of its composer.
enum InThread {
    /// A sticker.
    Sticker(Box<StickerEventContent>),
    /// A prepared file.
    File(AttachmentSend),
}

/// The press of a reaction.
struct Press {
    /// The reaction's key, in any form.
    key: String,
    /// Told the plain key where the press sent the reaction, and dropped
    /// where it took one back or failed (D516).
    sent: oneshot::Sender<String>,
}

/// Logs a failed command by its name and its [`Fault`], and passes the
/// result on.
pub(super) fn logged<T>(
    command: &'static str,
    result: Result<T, CryptoError>,
) -> Result<T, CryptoError> {
    if let Err(error) = &result {
        fault::failed(command, error);
    }
    result
}

/// Logs a hierarchy command that was refused here, by its name and the
/// reason. A failed request was logged where it was made.
fn hierarchy_logged<T>(command: &'static str, result: &Result<T, HierarchyError>) {
    if let Err(why) = result
        && *why != HierarchyError::Failed
    {
        fault::failed_by(command, why.name());
    }
}

impl Actor {
    /// The room or space `room` names, if the account still holds it.
    fn settings_room(&self, room: RoomKey) -> Result<Room, RoomSettingsError> {
        self.keys
            .room_id(room)
            .and_then(|id| self.client.get_room(&id))
            .ok_or(RoomSettingsError::UnknownRoom)
    }

    /// A setting of the account or of its rooms changed: what depends on one
    /// is worked out again.
    fn settings_changed(&self) {
        self.gate.refresh_room_settings();
        self.join_requests.settings_changed();
        self.history.settings_changed();
        if let Some(backup) = &self.backup {
            backup.rooms().settings_changed();
        }
    }

    /// [`Command::ChangeRoomSettings`], [`Command::ResetRoomSettings`] and
    /// [`Command::TypeRoomSettings`].
    async fn edit_room_settings(
        &self,
        room: RoomKey,
        kind: RoomEditKind,
    ) -> Result<(), RoomSettingsError> {
        let room = self.settings_room(room)?;
        let edited = self
            .rooms
            .edit(room.room_id().to_owned(), room.is_space(), kind)
            .await;
        // An edit that is refused has read the file first, where another
        // program may have changed it.
        self.settings_changed();
        edited?;
        self.gate.report_levels().await;
        if room.is_space() {
            self.gate.report_spaces().await;
            self.rail.report().await;
        }
        Ok(())
    }

    /// [`Command::RestoreRoomSetting`]. A room that refuses does not keep
    /// the others from it.
    async fn restore_room_setting(&self, key: &str, rooms: Vec<OwnPlace>) -> usize {
        let mut restored = 0;
        let mut spaces = false;
        for place in rooms {
            let Ok(id) = RoomId::parse(&place.id) else {
                continue;
            };
            let kind = RoomEditKind::Change(vec![RoomChange {
                key: key.to_owned(),
                value: None,
            }]);
            if self.rooms.edit(id, place.space, kind).await.is_ok() {
                restored += 1;
                spaces |= place.space;
            }
        }
        self.settings_changed();
        if spaces {
            self.gate.report_spaces().await;
            self.rail.report().await;
        }
        restored
    }

    /// [`Command::ReportRoomSettings`].
    async fn report_room_settings(&self, key: RoomKey) -> Result<(), RoomSettingsError> {
        let room = self.settings_room(key)?;
        let inputs = read_inputs(&self.client, &room).await;
        self.rooms.report(key, room.is_space(), inputs).await
    }

    /// Holds what an event handler or a flow's watcher handed over: a new
    /// request gets a key and a watcher; a SAS joins its flow; a flow that
    /// ended drops its room subscription.
    async fn take(&mut self, incoming: Incoming) {
        match incoming {
            Incoming::Request(request) => {
                let _flow = self.hold(request).await;
            }
            Incoming::Sas(flow, sas) => {
                if let Some(held) = self.flows.get_mut(&flow) {
                    held.sas = Some(sas);
                }
            }
            Incoming::Compared(flow, covered) => self.compared(flow, covered).await,
            Incoming::Reset(answer) => {
                self.resume_sync().await;
                let turn = self.reset.answer(answer);
                self.reset_turn(turn).await;
            }
            Incoming::RecoveryOver(ended, _busy) => {
                self.recovery_over(ended.map(|ended| *ended)).await;
            }
            Incoming::OwnKeysMoved => self.own_keys(OwnKeysInput::Read).await,
            Incoming::OwnKeysAnswered(number) => self.own_keys_answered(number).await,
            Incoming::ServerFacts(number, read) => self.server_facts_read(number, read),
            Incoming::Ended(flow) => {
                if self.flow_rooms.remove(&flow).is_some() {
                    self.subscribe_rooms().await;
                }
                self.own_keys(OwnKeysInput::Read).await;
            }
        }
    }

    /// Gives a request a key and a watcher, once: a room subscription
    /// delivers an in-room request's event again, and the SDK then hands
    /// back the request it already holds, which keeps its key.
    ///
    /// An in-room flow's direct room is subscribed to while the flow runs.
    /// The room list carries each room's latest event only (`timeline_limit`
    /// 1, matrix-sdk-ui 0.20 `room_list_service::DEFAULT_LIST_TIMELINE_LIMIT`)
    /// and the SDK sees a verification event only in a sync response, so of
    /// two events the other side sends back to back, such as its MAC and its
    /// done, the first could go unseen. A room subscription carries up to 20.
    async fn hold(&mut self, request: VerificationRequest) -> FlowKey {
        if let Some((&flow, _)) = self.flows.iter().find(|(_, held)| {
            held.request.flow_id() == request.flow_id()
                && held.request.other_user_id() == request.other_user_id()
        }) {
            return flow;
        }
        self.requests.add(request.clone());
        let flow = FlowKey(self.keys.fresh());
        self.tasks.push(tokio::spawn(
            crypto::watch_flow(
                flow,
                request.clone(),
                self.events.clone(),
                self.incoming.clone(),
                (self.client.clone(), Arc::clone(&self.sync)),
            )
            .in_current_span(),
        ));
        if let Some(room) = request.room_id() {
            self.flow_rooms.insert(flow, room.to_owned());
            self.subscribe_rooms().await;
        }
        self.flows.insert(
            flow,
            Flow {
                request,
                sas: None,
                agreed: None,
            },
        );
        flow
    }

    /// Sets the room list's subscriptions: the direct rooms of the in-room
    /// flows that are running, and the rooms whose live timeline is open
    /// ("opening a room starts that one account's room subscription",
    /// ui-and-keyboard.md, Where an open lands). The SDK replaces the whole
    /// set, so this is its one writer. A subscription brings the room's
    /// state the room list does not ask for, such as
    /// `m.room.pinned_events`, which `Room::pin_event` and the
    /// pinned-events list read from the room's info.
    async fn subscribe_rooms(&self) {
        let flows: BTreeSet<&RoomId> = self.flow_rooms.values().map(AsRef::as_ref).collect();
        let open: Vec<OwnedRoomId> = self
            .timelines
            .iter()
            .filter(|(_, open)| open.known)
            .filter_map(|(room, _)| self.keys.room_id(*room))
            .collect();
        let mut rooms = flows.clone();
        rooms.extend(open.iter().map(|r| &**r));
        let rooms: Vec<&RoomId> = rooms.into_iter().collect();
        self.sync
            .room_list_service()
            .set_room_subscriptions(&rooms)
            .await;
        tracing::debug!(name: log_events::ACCOUNT_VERIFICATION_ROOMS, rooms = flows.len());
        tracing::debug!(name: log_events::ACCOUNT_ROOMS_SUBSCRIBED, rooms = rooms.len());
    }

    /// Whether the account trusts `user`'s identity, from its own store.
    async fn identity_status(&self, user: &UserId) -> IdentityOutcome {
        self.client
            .encryption()
            .get_user_identity(user)
            .await
            .map(|identity| crypto::identity_status(identity.as_ref()))
            .map_err(CryptoError::at("identity lookup"))
    }

    /// Fetches the other user's identity from the account's homeserver and
    /// asks them to verify in a direct room. The core's `request_permit` is
    /// asked before each of the two calls, with the user's accounts as they
    /// are then (KV-14, "When the shell asks"), and each call is made for
    /// the user its permit names: a request to another of the user's
    /// accounts reaches no homeserver.
    async fn request_verification(
        &mut self,
        user: &UserId,
        shown: Option<kyubi_core::identity_change::Seen>,
    ) -> FlowOutcome {
        self.none_going_with(user)?;
        let own = self.own_users();
        let step = RequestStep::KeyQuery;
        let to = permitted_user(
            self.request_permit(user, &own, step)?,
            self.own_acct(),
            step,
        )?;
        let identity = self
            .client
            .encryption()
            .request_user_identity(to)
            .await
            .map_err(CryptoError::at("identity query"))?
            .ok_or(CryptoError::NoIdentity)?;
        // `request_verification` sends into the direct room the SDK finds
        // with `get_dm_room`, or makes one and sends at once, before the
        // other user could join, which D47 rules out: kyubi is to make the
        // room and wait for the join and `m.direct`. When the wait ends and
        // what a cancel undoes are core decisions not yet specified
        // (TODO.md, "The wait before a verification request in a new direct
        // room"), so until then a request needs a direct room the SDK
        // already knows, found by the same lookup, and none is made.
        if self.client.get_dm_room(identity.user_id()).is_none() {
            return Err(CryptoError::NoDirectRoom);
        }
        // Asked again with the list read now, for the identity's user.
        let own = self.own_users();
        let step = RequestStep::Request;
        let permit = self.request_permit(identity.user_id(), &own, step)?;
        permitted_user(permit, self.own_acct(), step)?;
        // The SDK sends nothing encrypted to somebody whose verification no
        // longer counts, a new verification among it (D873).
        self.identities
            .before_verifying(identity.user_id(), shown)
            .await?;
        let request = identity.request_verification().await.map_err(|e| match e {
            RequestVerificationError::Sdk(e) => CryptoError::at("verification request")(e),
            // Its message names the user.
            RequestVerificationError::RoomCreation(_) => CryptoError::DirectRoom,
        })?;
        Ok(self.hold(request).await)
    }

    /// Asks the account's own other devices to verify this one. The core's
    /// `request_permit` is asked as for another user (KV-14): it permits the
    /// account's own user whatever the profile holds.
    async fn request_own_verification(&mut self) -> FlowOutcome {
        self.may_act(RecoveryAct::VerifyDevice)?;
        let user = self
            .client
            .user_id()
            .ok_or(CryptoError::NoSession)?
            .to_owned();
        self.none_going_with(&user)?;
        let own = self.own_users();
        let step = RequestStep::KeyQuery;
        let to = permitted_user(
            self.request_permit(&user, &own, step)?,
            self.own_acct(),
            step,
        )?;
        let encryption = self.client.encryption();
        let identity = encryption
            .request_user_identity(to)
            .await
            .map_err(CryptoError::at("identity query"))?
            .ok_or(CryptoError::NoIdentity)?;
        let devices = encryption
            .get_user_devices(to)
            .await
            .map_err(CryptoError::at("device lookup"))?;
        // The devices the SDK sends to (`filter_devices_to_request`,
        // matrix-sdk-crypto 0.20 `identities/user.rs`). With none it would
        // make a flow that nobody can answer.
        let this = self.client.device_id();
        if !devices
            .devices()
            .any(|d| Some(d.device_id()) != this && d.is_cross_signed_by_owner())
        {
            return Err(CryptoError::NoOtherDevice);
        }
        // Asked again with the list read now, for the request itself.
        let own = self.own_users();
        let step = RequestStep::Request;
        let permit = self.request_permit(identity.user_id(), &own, step)?;
        permitted_user(permit, self.own_acct(), step)?;
        let request = identity.request_verification().await.map_err(|e| match e {
            RequestVerificationError::Sdk(e) => CryptoError::at("verification request")(e),
            // Not reached: the account's own devices are asked directly.
            RequestVerificationError::RoomCreation(_) => CryptoError::DirectRoom,
        })?;
        Ok(self.hold(request).await)
    }

    /// Runs `join`, a join of `room` by the SDK, and tells the account's
    /// history that this device joined, if it did. The user waits for it.
    fn joining<T, J: Future<Output = T>>(
        &self,
        room: RoomKey,
        join: J,
    ) -> impl Future<Output = T> + use<T, J> {
        let wait = self.waits.begin(WaitsFor::Join, Some(room));
        let (joins, id) = (self.sharing.own_joins(), self.keys.room_id(room));
        let join = Box::pin(history_share::joining(joins, id, join));
        async move {
            let _wait = wait;
            join.await
        }
    }

    /// Runs `work`, which the user asked for, beside the account's other
    /// commands, which then don't wait for the homeserver's answer (B1860).
    fn asked_beside(&mut self, work: impl Future<Output = ()> + Send + 'static) {
        let busy = self.busy.raise();
        self.beside(async move {
            work.await;
            drop(busy);
        });
    }

    async fn join(&self, room: RoomKey) -> CryptoOutcome {
        let room_id = self.keys.room_id(room).ok_or(CryptoError::UnknownRoom)?;
        self.joining(room, room_membership::join(&self.client, &room_id))
            .await
            .map(|_room| ())
            .map_err(CryptoError::at("join"))
    }

    /// [`Command::ChangeMembership`], on a task of its own that the actor
    /// keeps, so a `Stop` ends it: joining a large room can take a
    /// homeserver half a minute, and the account's other commands do not
    /// wait for it.
    fn change_membership(&mut self, mut command: ChangeMembership) {
        command.stop = command.stop.map(|stop| stop.at(&self.turns));
        let client = self.client.clone();
        let keys = self.keys.clone();
        let own = self.join_requests.own();
        let accepts = command.ask == room_membership::MembershipAsk::Accept;
        let joins = self.sharing.own_joins().filter(|_| accepts);
        let wait = accepts.then(|| self.waits.begin(WaitsFor::Join, Some(command.room)));
        let room = self.keys.room_id(command.room);
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                let _wait = wait;
                let change =
                    room_membership::run(&client, &keys, command, |room| own.withdrew(room));
                Box::pin(history_share::joining(joins, room, change)).await;
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// [`Command::CreateRoom`], on a task of its own: an encrypted name
    /// follows the room (D1093).
    fn create_room(&mut self, command: CreateRoom) {
        let client = self.client.clone();
        let keys = self.keys.clone();
        let gate = self.read_only.clone();
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                new_room::create(&client, &keys, &gate, command).await;
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// [`Command::Knock`], on a task of its own as
    /// [`Self::change_membership`] is: another server may have to answer.
    async fn knock(&mut self, command: KnockCommand) {
        let place = match &command {
            KnockCommand::Look { place, .. } | KnockCommand::Ask { place, .. } => place,
        };
        let target = knocking::target(&self.client, &self.keys, place, |place| match place {
            Place::Child { browser, room } => {
                let (id, via) = self.hierarchies.child(&self.keys, *browser, *room).ok()?;
                Some(knocking::Target { id: id.into(), via })
            }
            Place::Preview(preview) => {
                let room_preview::Target { id, via } = self.room_previews.target(*preview).ok()?;
                Some(knocking::Target { id, via })
            }
            Place::Room(_) | Place::Link(_) => None,
        })
        .await;
        let client = self.client.clone();
        let keys = self.keys.clone();
        let own = self.join_requests.own();
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                knocking::run(&client, &keys, target, command, |room| own.asked(room)).await;
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// [`LinkCommand::Join`], on a task of its own, as a change of
    /// membership is.
    fn join_listed(
        &mut self,
        href: String,
        reason: Option<Reason>,
        stop: Stop,
        done: oneshot::Sender<Result<(), Failure>>,
    ) {
        let client = self.client.clone();
        let keys = self.keys.clone();
        let read_only = self.read_only.clone();
        let stop = stop.at(&self.turns);
        let joins = self.sharing.own_joins();
        // A link's room has no key yet.
        let wait = self.waits.begin(WaitsFor::Join, None);
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                let _wait = wait;
                let why = reason.as_ref();
                let of = (&client, &keys, &read_only);
                let joined = links::join_told(of, &href, why, &stop, joins.as_ref());
                let _gone = done.send(joined.await);
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// [`LinkCommand::Permalink`], on a task of its own, since the homeserver
    /// may have to be asked who is in the room (D1320).
    async fn permalink(
        &mut self,
        room: RoomKey,
        row: RowKey,
        done: oneshot::Sender<links::PermalinkOutcome>,
    ) {
        let client = self.client.clone();
        let keys = self.keys.clone();
        let shown = self.timeline_with(room, row).await;
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                links::permalink_told(&client, &keys, shown, (room, row), done).await;
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// [`Command::ShareHistory`], a share on a task of its own: it asks the
    /// homeserver several times and uploads a file.
    fn share_history(&mut self, command: ShareCommand) {
        if let Some(share) = self.sharing.command(command) {
            self.start(share);
        }
    }

    /// [`Command::Rejoin`], on a task of its own as the asks above are.
    fn rejoin(&mut self, room: RoomKey, done: oneshot::Sender<room_membership::MembershipOutcome>) {
        let client = self.client.clone();
        let keys = self.keys.clone();
        let joins = self.sharing.own_joins();
        let wait = self.waits.begin(WaitsFor::Join, Some(room));
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                let _wait = wait;
                let id = keys.room_id(room);
                let join = room_membership::rejoin(&client, &keys, room, done);
                Box::pin(history_share::joining(joins, id, join)).await;
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// [`PreviewCommand::Join`], on a task of its own as the asks above are.
    fn join_previewed(
        &mut self,
        preview: u64,
        done: oneshot::Sender<room_preview::PreviewOutcome<RoomKey>>,
    ) {
        let join = match self.room_previews.join(preview) {
            Ok(join) => join,
            Err(why) => {
                let _answered = done.send(Err(why));
                return;
            }
        };
        let wait = self.waits.begin(WaitsFor::Join, None);
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                let _wait = wait;
                let _answered = done.send(join.await);
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// [`Command::ReadInvitation`], on a task of its own: it asks the store
    /// for the sender's membership of every joined room.
    fn read_invitation(&mut self, room: RoomKey, done: oneshot::Sender<Option<Invitation>>) {
        let client = self.client.clone();
        let keys = self.keys.clone();
        let identities = self.identities.clone();
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                let read = room_membership::invitation(&client, &keys, Some(&identities), room);
                let _answered = done.send(read.await);
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// [`Command::Exposure`], on a task of its own: it may wait for the
    /// homeserver half a minute.
    fn exposure(&mut self, command: ExposureCommand) {
        let client = self.client.clone();
        let acct = self.own_acct();
        let linked = self.linked.clone();
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                exposure::run(client, acct, linked, device::local_names(), command).await;
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// [`Command::MarkRead`], on a task of its own: its requests go one
    /// after another.
    fn mark_read(&mut self, mut command: MarkRead) {
        command.stop = command.stop.map(|stop| stop.at(&self.turns));
        let sender = self.marks.clone();
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                sender.run(command).await;
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// [`Command::FetchMembers`], on a task of its own.
    fn fetch_members(&mut self, mut command: FetchMembers) {
        command.stop = command.stop.at(&self.turns);
        let (client, keys) = (self.client.clone(), self.keys.clone());
        let lists = self.member_lists.clone();
        let busy = self.busy.raise();
        let halts = self.halts.clone();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                // The actor's tasks end late in its stop, and by then the
                // user may have asked for another way to the homeserver.
                tokio::select! {
                    biased;
                    () = halts.wait() => {}
                    () = network_members::fetch(&client, &keys, &lists, command) => {}
                }
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// Takes a comparison that has ended well as evidence (D1414).
    async fn compared(&mut self, flow: FlowKey, covered: Vec<NamedKey>) {
        let Some(trust) = self.trust.clone() else {
            return;
        };
        let Some(held) = self.flows.get_mut(&flow) else {
            return;
        };
        let (Some(agreed), Some(me)) = (held.agreed.take(), self.client.user_id()) else {
            return;
        };
        let compared = Compared {
            with: held.request.other_user_id().to_owned(),
            shown: agreed.shown,
            confirmed: agreed.confirmed,
            covered,
        };
        trust.compared(me, compared).await;
    }

    /// Confirms the comparison of `sas` if it is the one whose emoji the user
    /// saw (KV-26). Another one in its place is nothing that happens by
    /// itself, so the flow is cancelled then.
    async fn confirm_sas(
        &mut self,
        flow: FlowKey,
        sas: &SasVerification,
        shown: Vec<u8>,
    ) -> CryptoOutcome {
        // Read from the very comparison that is confirmed.
        let SasState::KeysExchanged { emojis, .. } = sas.state() else {
            // The other side has just ended it.
            return Err(CryptoError::NotAllowed);
        };
        let there = emojis.map_or_else(Vec::new, |there| Vec::from(there.indices));
        if !key_verification::same_emoji(&shown, &there) {
            tracing::warn!(name: log_events::ACCOUNT_EMOJI_CHANGED, step = "confirm");
            sas.cancel()
                .await
                .map_err(CryptoError::at("cancellation"))?;
            return Err(CryptoError::OtherEmoji);
        }
        if let Some(held) = self.flows.get_mut(&flow) {
            held.agreed = Some(Agreed {
                shown,
                confirmed: there,
            });
        }
        sas.confirm()
            .await
            .map_err(CryptoError::at("emoji confirmation"))
    }

    /// The flow `key` names, if the core permits `action` at the step it
    /// has reached (KV-6): its request and its SAS, if it has one. Reads
    /// the SDK's states and calls nothing.
    fn permitted(
        &self,
        key: FlowKey,
        action: FlowAction,
    ) -> Result<(VerificationRequest, Option<SasVerification>), CryptoError> {
        let flow = self.flows.get(&key).ok_or(CryptoError::UnknownFlow)?;
        let (step, sas) = crypto::flow_step(flow);
        let who = self.party(flow.request.other_user_id())?;
        if key_verification::permits_with(step, action, who) {
            Ok((flow.request.clone(), sas))
        } else {
            Err(CryptoError::NotAllowed)
        }
    }

    /// Refuses a new request to `user` while a flow with them is going, one
    /// the core still lets the user cancel (KV-1): the SDK keeps one
    /// request a user and cancels both when a second is made
    /// (matrix-sdk-crypto 0.20 `VerificationMachine::insert_request`), and
    /// no flow ends without the user's command.
    fn none_going_with(&self, user: &UserId) -> Result<(), CryptoError> {
        let going = self.flows.values().any(|flow| {
            flow.request.other_user_id() == user
                && key_verification::permits(crypto::flow_step(flow).0, FlowAction::Cancel)
        });
        if going {
            Err(CryptoError::AlreadyVerifying)
        } else {
            Ok(())
        }
    }

    /// The user IDs of the accounts of every profile as they are now (D821);
    /// empty for an actor started without the list.
    fn own_users(&self) -> Vec<OwnedUserId> {
        self.own_users
            .as_ref()
            .map_or_default(ProfileUsers::read_every)
    }

    /// Who `other` is to this account (KV-13), with the user's accounts
    /// read now and given as read: `super::own_users` says which accounts
    /// the list holds while Q258 is open.
    fn party(&self, other: &UserId) -> Result<Party, CryptoError> {
        let account = self.client.user_id().ok_or(CryptoError::NoSession)?;
        let own = self.own_users();
        let list: Vec<&[u8]> = own.iter().map(|u| u.as_bytes()).collect();
        Ok(key_verification::party(
            account.as_bytes(),
            other.as_bytes(),
            Some(&list),
        ))
    }

    /// The core's permit for this account to take a step of a request to
    /// `user` (KV-14), with `own`, the user's accounts read just before.
    /// It is spent for that step alone (KV-17).
    fn request_permit<'u>(
        &self,
        user: &'u UserId,
        own: &[OwnedUserId],
        step: RequestStep,
    ) -> Result<RequestPermit<'u>, CryptoError> {
        let account = self.client.user_id().ok_or(CryptoError::NoSession)?;
        let list: Vec<&[u8]> = own.iter().map(|u| u.as_bytes()).collect();
        key_verification::request_permit(
            kyubi_core::key_pool::AcctId::new(self.own_acct().as_u128()),
            account.as_bytes(),
            user.as_bytes(),
            Some(&list),
            step,
        )
        .ok_or(CryptoError::OwnAccount)
    }

    /// The account this actor runs.
    const fn own_acct(&self) -> AcctId {
        self.send_checks.acct()
    }

    /// Whether this account may invite `user` to a room now, or what the user
    /// has to agree to first (D821).
    fn may_invite(&self, user: &UserId, own: Option<OwnAsked>) -> Result<(), OwnAsked> {
        self.reaches
            .permit(&self.client, user, ReachStep::Invite, own)
    }

    /// Feeds one input to the core's pending invites and keeps the state it
    /// returns.
    fn invite_step(&mut self, input: InviteInput) -> Option<InviteAction> {
        let (next, action) = invite::step(&self.invites, input);
        self.invites = next;
        action
    }

    /// Carries out one of the user's three invite commands as the core
    /// answers it: a `Send` is sent and its outcome fed back under its key,
    /// whatever happened, so no invite stays in flight; a failed outcome is
    /// reported and kept until the user's choice (Q70). `reason` and `own`
    /// are a new invite's; a choice sends the ones its invite came with. An
    /// invite the user has to agree to first counts as not sent and is kept.
    async fn invite(
        &mut self,
        input: InviteInput,
        (reason, own): (Option<Reason>, Option<OwnAsked>),
    ) -> CryptoOutcome {
        let (key, room, user, share) = match self.invite_step(input) {
            Some(InviteAction::Send {
                key,
                room,
                user,
                share,
            }) => (key, room, user, share),
            Some(InviteAction::OutOfKeys) => return Err(CryptoError::OutOfInviteKeys),
            // A choice for a key that names no failed invite (IV-3). A
            // user's command never gets `ReportFailed` (IV-2).
            None | Some(InviteAction::ReportFailed { .. }) => {
                return Err(CryptoError::UnknownInvite);
            }
        };
        if let Some(reason) = reason {
            self.invite_reasons.insert(key, reason);
        }
        if let Some(own) = own {
            self.invite_agreed.insert(key, own);
        }
        let reason = self.invite_reasons.get(&key).cloned();
        let agreed = self.invite_agreed.get(&key).copied();
        let asked = self
            .keys
            .user_id(UserKey(user))
            .and_then(|user| self.may_invite(&user, agreed).err());
        let sent = if asked.is_some() {
            InviteSent::No
        } else {
            self.send_invite(RoomKey(room), UserKey(user), share, reason.as_ref())
                .await
        };
        let ok = sent != InviteSent::No;
        if ok {
            self.moderation.has_invited(Invited {
                room: RoomKey(room),
                user: UserKey(user),
            });
        }
        match self.invite_step(InviteInput::Outcome { key, ok }) {
            // The invite was sent and is forgotten (IV-5).
            None => {
                self.invite_reasons.remove(&key);
                self.invite_agreed.remove(&key);
                if sent == InviteSent::WithoutReason {
                    Err(CryptoError::ReasonNotSent)
                } else {
                    Ok(())
                }
            }
            Some(InviteAction::ReportFailed { key, room, .. }) => {
                let invite = InviteKey(key);
                let _sent = self.events.send(AccountEvent::InviteFailed {
                    invite,
                    room: RoomKey(room),
                });
                Err(asked.map_or(CryptoError::InviteFailed(invite), CryptoError::AsksOwn))
            }
            // An outcome never gets a `Send` or `OutOfKeys` (IV-2); nothing
            // is sent for one, and the invite is not kept as failed.
            Some(InviteAction::Send { .. } | InviteAction::OutOfKeys) => {
                Err(CryptoError::UnknownInvite)
            }
        }
    }

    /// The room a send permit names, once it is checked to name this
    /// actor's own account: the core binds both (SA-4), and the send
    /// functions read them from the permit alone.
    fn permitted_room(&self, permit: &SendPermit) -> Result<RoomKey, SendError> {
        if self.send_checks.own(permit) {
            Ok(RoomKey(permit.room()))
        } else {
            Err(SendError::Refused(SendRefusal::NotOwnAccount))
        }
    }

    /// The send-as check for a module's command that sends (a thread
    /// reply, a poll's start, response or end): `check` is what the command
    /// carries, `None` for a command that sends nothing. The permit, for
    /// this actor's own account, goes with the command to the module path,
    /// whose send takes it by value (SA-7).
    async fn module_send_permit(
        &mut self,
        check: Option<(SendAs, RoomKey, Option<Target>)>,
        target: LookupFor,
    ) -> Result<Option<SendPermit>, SendError> {
        let Some((send_as, room, relation)) = check else {
            return Ok(None);
        };
        let permit = self
            .send_checks
            .check(&self.client, &self.keys, send_as, room, target, relation)
            .await?;
        let _room = self.permitted_room(&permit)?;
        Ok(Some(permit))
    }

    /// The room `room` names, if the keys name one and the client knows it.
    fn known_room(&self, room: RoomKey) -> Option<Room> {
        self.keys
            .room_id(room)
            .and_then(|id| self.client.get_room(&id))
    }

    /// Sends one invite, with the SDK's history share first (`share`) or
    /// the invite request alone, and says whether it went out. A room that
    /// left the client after the core's `Send`, or a user the keys no
    /// longer name, is an invite not sent. The SDK's invite takes no reason,
    /// so after it the invite request goes out once more, with the reason
    /// (D463).
    async fn send_invite(
        &self,
        room: RoomKey,
        user: UserKey,
        share: bool,
        reason: Option<&Reason>,
    ) -> InviteSent {
        let key = room;
        let target = (self.known_room(room), self.keys.user_id(user));
        let alone = async |room: &Room, user: &UserId, config| {
            let sent =
                crate::room::invite_without_history(&self.client, room, user, reason, config).await;
            sent.map_err(|error| fault::failed("invite", &error))
                .is_ok()
        };
        let sent = match target {
            // The SDK's call, whatever the room, where there is no reason; with
            // one, only where it has history to share.
            (Some(room), Some(user))
                if share
                    && (reason.is_none() || super::moderation::shares_history(&room).await) =>
            {
                if let Err(error) = room.invite_user_by_id(&user).await {
                    fault::failed("invite", &error);
                    InviteSent::No
                } else if reason.is_none()
                    // Tried once: the person is invited already, may answer
                    // at any time, and is not to be invited again then.
                    || alone(&room, &user, Some(super::moderation::once())).await
                {
                    InviteSent::Yes
                } else {
                    InviteSent::WithoutReason
                }
            }
            (Some(room), Some(user)) if alone(&room, &user, None).await => InviteSent::Yes,
            _ => InviteSent::No,
        };
        if share && sent != InviteSent::No {
            let person = user;
            self.sharing
                .ahead()
                .tell(AheadNote::RoomInvited { room: key, person });
        }
        log_events::ended!(
            sent != InviteSent::No, info | warn,
            name: log_events::ACCOUNT_INVITE_SENT,
            history = share,
            ok = sent != InviteSent::No
        );
        sent
    }

    /// [`Command::KeyFile`], beside the other commands: a file takes some
    /// seconds.
    fn key_file(&mut self, command: KeyFileCommand) {
        let store = self.backup.as_ref().map(BackupParts::store);
        let client = self.client.clone();
        match command {
            KeyFileCommand::Save {
                room,
                passphrase,
                path,
                done,
            } => {
                let room =
                    room.map(|room| self.keys.room_id(room).ok_or(KeyFileError::UnknownRoom));
                self.start(async move {
                    let saved = match (store, room.transpose()) {
                        (_, Err(why)) => Err(why),
                        (None, _) => Err(KeyFileError::Store),
                        (Some(store), Ok(room)) => {
                            key_export::save(&*store, room, passphrase, path).await
                        }
                    };
                    let _gone = done.send(saved);
                });
            }
            KeyFileCommand::Load {
                passphrase,
                path,
                done,
            } => self.start(async move {
                let _gone = done.send(key_export::load(&client, passphrase, path).await);
            }),
        }
    }

    /// Reads what the key-loss check of "Remove account" needs, each fact
    /// `None` when it could not be read. Recovery counts as set up only in
    /// the SDK's `Enabled` state: `Incomplete` cannot restore every secret,
    /// and `Unknown` is not known yet. While a reset runs it does not count
    /// either: the SDK says `Enabled` before the new recovery key is out.
    async fn read_key_loss(&self) -> KeyLossFacts {
        let recovery = self.client.encryption().recovery();
        let last_device = recovery.is_last_device().await.ok();
        let backups = self.client.encryption().backups();
        let backed_up = backups.are_enabled().await;
        // What is on its way to the backup gets there first, if it can.
        if backed_up {
            let _sent =
                tokio::time::timeout(KEYS_SENT_WITHIN, backups.wait_for_steady_state()).await;
        }
        let some_here = match &self.backup {
            Some(backup) => backup.some_here().await,
            None => None,
        };
        // A reset under way has not given its new recovery key out yet.
        let recovery_set_up = if self.reset.under_way() {
            Some(false)
        } else {
            super::removal::recovery_keeps_messages(recovery.state(), backed_up)
        };
        KeyLossFacts {
            last_device,
            recovery_set_up,
            only_here: stays_here(backup_rooms::backing_up(&self.client).await, some_here),
        }
    }

    /// Runs `work` beside the commands, busy until it ends.
    fn start(&mut self, work: impl Future<Output = ()> + Send + 'static) {
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                work.await;
                drop(busy);
            }
            .in_current_span(),
        ));
    }

    /// Whether an act that a reset of the account's identity must not cross
    /// may begin now (IR-17).
    fn may_act(&self, act: RecoveryAct) -> Result<(), CryptoError> {
        let recovery = self.client.encryption().recovery().state();
        self.reset.permits(crypto::recovery_status(recovery), act)
    }

    /// Begins `ask` beside the commands (D1368), unless it is refused
    /// already. No reset of the identity begins meanwhile, so where that
    /// stands holds until the end.
    fn work_on_recovery(&mut self, ask: recovering::Ask) {
        let act = match &ask {
            recovering::Ask::SetUp(_) => RecoveryAct::SetUp,
            recovering::Ask::NewKey(_) => RecoveryAct::NewKey,
            recovering::Ask::UseKey(..) => RecoveryAct::UseKey,
        };
        let now = self.may_act(act);
        let permits = self.reset.permits_later();
        let mut settled = self.settled.clone();
        let client = self.client.clone();
        let trust = self.trust.clone();
        let events = self.events.clone();
        let mut over = recovering::Over {
            incoming: self.incoming.clone(),
            ended: None,
            busy: Some(self.busy.raise()),
        };
        self.recovering.begin(ask, |ask| {
            let work = async move {
                // The SDK's own work at the start changes the recovery
                // state, so it is waited for and the question asked again.
                let may_begin = async {
                    now?;
                    settled.wait().await;
                    let recovery = client.encryption().recovery().state();
                    permits(crypto::recovery_status(recovery), act)
                };
                over.ended = Some(
                    recovering::carry_out(&client, trust.as_deref(), ask, may_begin, &events).await,
                );
                drop(over);
            };
            tokio::spawn(work.in_current_span())
        });
    }

    /// Work on the account's recovery is over: answers it, and takes up what
    /// waited for that.
    async fn recovery_over(&mut self, ended: Option<recovering::Ended>) {
        for command in self.recovering.over() {
            let _taken = self.put_off.again.send(command);
        }
        if let Some(ended) = ended {
            if matches!(ended, recovering::Ended::UseKey(..)) {
                self.own_keys(OwnKeysInput::Read).await;
            }
            ended.answer();
        }
    }

    /// Ends the work on the account's recovery at a stop, before anything
    /// else ends, and gives out how it ended where it was done: nobody has
    /// seen a recovery key that was made, and the one before it is of no use.
    async fn stop_recovery(&mut self) {
        self.recovering.stop().await;
        while let Ok(incoming) = self.incoming_rx.try_recv() {
            if let Incoming::RecoveryOver(Some(ended), _busy) = incoming {
                ended.answer();
            }
        }
    }

    /// Takes the user's move in a reset of the account's identity.
    async fn reset_move(&mut self, by_user: ResetMove) -> CryptoOutcome {
        let user = self.client.user_id().ok_or(CryptoError::NoSession)?;
        let verifying = self.none_going_with(user).is_err();
        let recovering = self.recovering.goes_on();
        let turn = self.reset.take(by_user, verifying, recovering)?;
        self.reset_turn(turn).await;
        Ok(())
    }

    /// The request of `flow`, if it may be accepted now: one between the
    /// account's own devices not while its identity is being reset, since it
    /// would verify the identity that is going.
    fn may_accept(
        &self,
        flow: FlowKey,
    ) -> Result<(VerificationRequest, Option<SasVerification>), CryptoError> {
        let permitted = self.permitted(flow, FlowAction::Accept)?;
        if permitted.0.is_self_verification() {
            self.may_act(RecoveryAct::VerifyDevice)?;
        }
        Ok(permitted)
    }

    /// Accepts the request of `flow`. Where the account's verification of
    /// the other user no longer counts, it is noted as owed first: the SDK
    /// sends them no answer before (D873).
    async fn accept_verification(&self, flow: FlowKey) -> CryptoOutcome {
        let (request, _sas) = self.may_accept(flow)?;
        if !request.is_self_verification() {
            self.identities
                .before_verifying(request.other_user_id(), None)
                .await?;
        }
        request
            .accept()
            .await
            .map_err(CryptoError::at("verification acceptance"))
    }

    /// Tells the UI where the reset stands and starts the call the core
    /// asked for, which answers through [`Incoming::Reset`]. A request for
    /// the account's own keys ends first (IR-23): its answer, from before the
    /// server took the new keys, would undo them (B333).
    async fn reset_turn(&mut self, turn: identity_reset::Turn) {
        self.identities.resetting(self.reset.under_way());
        self.own_keys(OwnKeysInput::Read).await;
        if let Some(key) = turn.key {
            let _sent = self.events.send(AccountEvent::NewRecoveryKey(key));
        }
        if let Some(report) = turn.report {
            let _sent = self.events.send(AccountEvent::IdentityReset(report));
        }
        if let Some(call) = turn.call {
            if call.offers_keys() {
                let runs = matches!(self.sync.state().get(), SyncState::Running);
                self.sync_rests = Some(runs);
            }
            let work = identity_reset::carry_out(
                self.client.clone(),
                Arc::clone(&self.sync),
                self.settled.clone(),
                call,
                self.incoming.clone(),
            );
            self.start(work);
        }
    }

    /// As [`Self::look_at_sends`], for a room whose timeline was opened: its
    /// members are asked for by the next [`Self::fetch_timelines`] only.
    fn look_at_timeline(&self, room: RoomKey) {
        let room_id = self.keys.room_id(room);
        if let Some(room) = room_id.and_then(|id| self.client.get_room(&id)) {
            self.held.look(&room);
            self.identities.shown(&room);
        }
    }

    /// Has the account say what holds back the sends of `room`, a thread of
    /// which was just opened (D251), and what became of its members'
    /// identities (D870).
    fn look_at_sends(&self, room: RoomKey) {
        let room_id = self.keys.room_id(room);
        if let Some(room) = room_id.and_then(|id| self.client.get_room(&id)) {
            self.held.look(&room);
            self.identities.opened(&room);
        }
    }

    /// Builds the room timelines again that were opened before the account
    /// learned whether the threads module is active for it: a window opens
    /// its rooms at start, before the server's versions are known, and those
    /// rooms would go on showing the replies of threads among the messages
    /// (B612). Their first screens are filled by the next
    /// [`Self::fetch_timelines`], which the window asks for as it does
    /// after opening one: a setting can bring this to every account at once.
    async fn follow_threads(&mut self) {
        let hides = self.threads.hide_threaded();
        let behind: Vec<(RoomKey, TimelineClaims)> = self
            .timelines
            .iter()
            .filter(|(_, open)| open.hides != hides)
            .map(|(room, open)| (*room, open.claims.clone()))
            .collect();
        for (room, claims) in behind {
            self.open_timeline(room, claims).await;
            self.look_at_timeline(room);
        }
    }

    /// Puts off `command` where it opens a room or a thread whose send queue
    /// does not answer; `None` then. Closing it meanwhile drops the opening.
    async fn put_off_opening(&mut self, command: Command) -> Option<Command> {
        let (at, opens) = match &command {
            Command::OpenTimeline { room, .. } => ((*room, None), true),
            Command::CloseTimeline { room } => ((*room, None), false),
            Command::Threads(ThreadCommand::Open { room, thread }) => {
                ((*room, Some(*thread)), true)
            }
            Command::Threads(ThreadCommand::Close { room, thread }) => {
                ((*room, Some(*thread)), false)
            }
            _ => return Some(command),
        };
        if let Some(before) = self.put_off.waiting.remove(&at) {
            before.abort();
        }
        let id = self.keys.room_id(at.0).filter(|_| opens);
        let Some(room) = id
            .and_then(|id| self.client.get_room(&id))
            .filter(|room| room.state() == RoomState::Joined)
        else {
            return Some(command);
        };
        if held::is_free(&room).await {
            return Some(command);
        }
        // The bar over the composer says that something is on its way.
        self.held.look(&room);
        let again = self.put_off.again.clone();
        let task = tokio::spawn(
            async move {
                held::freed(&room).await;
                let _stopped = again.send(command);
            }
            .in_current_span(),
        );
        self.put_off.waiting.insert(at, task.abort_handle());
        self.tasks.push(task);
        None
    }

    /// Opens a room's live timeline once and streams its rows from one
    /// forwarding task; a second open with the same claim set asks that
    /// task to send its rows again as a reset, so every diff for the room
    /// comes from one writer. An open with another claim set, or after the
    /// threads module came or went, stops the task, drops the timeline and builds it again with the new filter;
    /// the new task's first diff is a reset of what the room's event cache
    /// holds: its last chunk once the cache has shrunk, which the SDK does
    /// on a background task and only with no subscriber left, else every
    /// event it held.
    ///
    /// It asks the homeserver nothing: the SDK's builder reads the store,
    /// but for a room not known to be encrypted or not, whose state it
    /// would ask for. Such a timeline is built by [`Self::fetch_timelines`],
    /// which also asks for the first screen.
    async fn open_timeline(&mut self, room: RoomKey, claims: TimelineClaims) {
        self.unbuilt.retain(|(waiting, _)| *waiting != room);
        let encryption = self
            .keys
            .room_id(room)
            .and_then(|id| self.client.get_room(&id))
            .map(|room| room.encryption_state());
        // One open with the same claims only sends its rows again.
        let built = self.timelines.get(&room).is_some_and(|open| {
            open.claims.same(&claims) && open.hides == self.threads.hide_threaded()
        });
        if !built && encryption.is_some_and(|state| state.is_unknown()) {
            self.unbuilt.push((room, claims));
        } else {
            self.build_timeline(room, claims).await;
        }
    }

    /// Opens `room`'s timeline as [`Self::open_timeline`] says, whatever
    /// the SDK's builder asks for.
    async fn build_timeline(&mut self, room: RoomKey, claims: TimelineClaims) {
        let hides = self.threads.hide_threaded();
        // A timeline closed before continues its generations.
        let mut generation = self.closed.get(&room).copied().unwrap_or(0);
        let mut known = false;
        if let Some(open) = self.timelines.get(&room) {
            if open.claims.same(&claims) && open.hides == hides {
                let _asked = open.resend.send(());
                self.again.push(room);
                return;
            }
            generation = open.generation + 1;
            known = open.known;
            open.forward.abort();
            // Who types is not known again until the next change.
            open.typists.end();
            self.timelines.remove(&room);
            // Kept until the new timeline is in, so a build that fails
            // leaves the next opening this generation.
            self.closed.insert(room, generation);
            tracing::debug!(
                name: log_events::ACCOUNT_TIMELINE_REBUILT,
                room = room.0,
                generation
            );
        }
        let waits = |reason: &'static str| {
            tracing::debug!(name: log_events::ACCOUNT_TIMELINE_WAITS, room = room.0, reason);
        };
        let Some(room_id) = self.keys.room_id(room) else {
            waits("unknown_room");
            return;
        };
        let Some(sdk_room) = self.client.get_room(&room_id) else {
            waits("unknown_room");
            return;
        };
        // An invitation has no timeline to open (D280). A window whose list
        // is not here yet may ask for one, and asks again once the account
        // has joined.
        if room_membership::yet_to_join(&sdk_room) {
            waits("not_joined");
            return;
        }
        // Nor has a room the account was never in: opening its panel would
        // ask the homeserver for messages and members that it refuses
        // (D439).
        if sdk_room.state() != RoomState::Joined
            && let Some(put_out) = &self.put_out
            && put_out.never_in(&room_id).await
        {
            waits("never_joined");
            return;
        }
        let began = Instant::now();
        // Every option explicit (skill gotcha 10): live focus, hiding thread
        // replies where the threads module is active for the account (its
        // hook says so); other people's receipts at the message-like events
        // (D185), which sends nothing: the timeline sends a receipt only
        // when `receipts` asks it to.
        let built = TimelineBuilder::new(&sdk_room)
            .with_focus(TimelineFocus::Live {
                hide_threaded_events: hides,
            })
            .track_read_marker_and_receipts(TimelineReadReceiptTracking::MessageLikeEvents)
            .event_filter(filter::compose(claims.clone()))
            .build()
            .await;
        let timeline = match built {
            Ok(timeline) => timeline,
            Err(error) => {
                fault::failed_in("timeline_open", room.0, Fault::of(&error));
                return;
            }
        };
        let timeline = Arc::new(timeline);
        let (items, stream) = timeline.subscribe().await;
        tracing::debug!(
            name: log_events::ACCOUNT_TIMELINE_OPENED,
            room = room.0,
            rows = items.len(),
            ms = millis(began)
        );
        let (resend, resends) = mpsc::unbounded_channel();
        let typists = Arc::new(Typists::new(room, self.events.clone()));
        let roots = self.threads.roots();
        let fetched = Arc::new(AtomicBool::new(false));
        let seeking = Seeking::default();
        let forward = Forward {
            room,
            room_id,
            generation,
            keys: self.keys.clone(),
            events: self.events.clone(),
            seat: self.seat.clone(),
            polls: self.polls.watch(),
            read_by: ReadBy::new(self.keys.clone(), Some(roots.clone())),
            mention_marks: MentionMarks::default(),
            sealed_changes: SealedChanges::new(self.keys.clone()),
            roots,
            typists: Arc::clone(&typists),
            pinned: std::sync::Mutex::new(sdk_room.pinned_event_ids().unwrap_or_default()),
            sdk_room: sdk_room.clone(),
            loads: self.loads.clone(),
            timeline: Arc::downgrade(&timeline),
            fills: std::sync::Mutex::default(),
            carried: std::sync::Mutex::default(),
            fetched: Arc::clone(&fetched),
            seeking: Arc::clone(&seeking),
        };
        // Also where it is built again, which may show other polls.
        self.polls.watch().wait(&forward.room_id);
        let task = tokio::spawn(forward.run(items, stream, resends).in_current_span());
        let forward = task.abort_handle();
        self.tasks.push(task);
        self.closed.remove(&room);
        self.timelines.insert(
            room,
            OpenTimeline {
                timeline,
                resend,
                claims,
                hides,
                generation,
                forward,
                typists,
                known,
                fetched,
                seeking,
            },
        );
        self.sharing.opened(room);
        if !self.unfilled.contains(&room) {
            self.unfilled.push(room);
        }
    }

    /// [`Command::FetchTimelines`]: builds the timelines whose building
    /// waited, asks for the polls that opened timelines showed, has the room
    /// subscriptions follow, asks for the members of the rooms that are new
    /// among those opened since the last call, and fills the first screen of
    /// each, from the event cache or the homeserver. The fill of a timeline
    /// built again reads the event-cache store and asks the homeserver
    /// nothing where the store holds the rows (Q47, measured in
    /// `tests/actor_timelines.rs`).
    ///
    /// An opening that is put off until its send queue answers is fetched
    /// for once it is carried out, since the account's turn has come.
    async fn fetch_timelines(&mut self) {
        let put_off = self.put_off.waiting.keys();
        let put_off = put_off.filter(|(_, thread)| thread.is_none());
        self.put_off.fetched.extend(put_off.map(|(room, _)| *room));
        for (room, claims) in std::mem::take(&mut self.unbuilt) {
            self.build_timeline(room, claims).await;
        }
        self.polls.watch().release(|_any| true);
        let rooms = std::mem::take(&mut self.unfilled);
        self.fetch_rooms(rooms).await;
        for room in std::mem::take(&mut self.again) {
            self.look_at_members(room);
        }
    }

    /// Asks for the members of `room` where they are missing and somebody is
    /// warned of (D870).
    fn look_at_members(&self, room: RoomKey) {
        let id = self.keys.room_id(room);
        if let Some(room) = id.and_then(|id| self.client.get_room(&id)) {
            self.identities.opened(&room);
        }
    }

    /// As [`Self::fetch_timelines`], for `room` alone: its opening was put
    /// off, and is carried out after the account's turn came.
    async fn fetch_late(&mut self, room: RoomKey) {
        if let Some(at) = self.unbuilt.iter().position(|(of, _)| *of == room) {
            let (_, claims) = self.unbuilt.remove(at);
            self.build_timeline(room, claims).await;
        }
        let id = self.keys.room_id(room);
        self.polls.watch().release(|of| Some(of) == id.as_deref());
        if let Some(at) = self.unfilled.iter().position(|of| *of == room) {
            self.unfilled.remove(at);
            self.fetch_rooms(vec![room]).await;
        }
    }

    /// Asks the homeserver for what the open timelines of `rooms` lack, as
    /// [`Self::fetch_timelines`] says.
    async fn fetch_rooms(&mut self, rooms: Vec<RoomKey>) {
        let mut new = Vec::new();
        for room in &rooms {
            let Some(open) = self.timelines.get_mut(room) else {
                continue;
            };
            if !std::mem::replace(&mut open.known, true) {
                new.push(Arc::downgrade(&open.timeline));
            }
        }
        // The SDK takes the members of a room that is newly subscribed to
        // for missing, so they are asked for after it.
        self.subscribe_rooms().await;
        // Sliding sync leaves out the members it has no reason to send, and
        // a sender among them would show as a user ID. The SDK asks the
        // homeserver for a room's members once, and the rows come again with
        // the names, on a task of its own so nothing is held up. A rebuilt
        // timeline finds them in the store.
        for named in new {
            let identities = self.identities.clone();
            self.tasks.push(tokio::spawn(
                async move {
                    if let Some(timeline) = named.upgrade() {
                        timeline.fetch_members().await;
                        identities.members_loaded(timeline.room());
                    }
                }
                .in_current_span(),
            ));
        }
        for room in &rooms {
            self.sharing.may_ask(*room);
            self.look_at_members(*room);
        }
        // The first screens, one after the other, which hold the next
        // command back no longer together than one would (B1261).
        let until = tokio::time::Instant::now() + GOES_FIRST;
        for room in rooms {
            let Some(open) = self.timelines.get(&room) else {
                continue;
            };
            let opened = Arc::clone(&open.timeline);
            // Before the request, so that a cut which comes meanwhile is
            // filled again (EF-12).
            open.fetched.store(true, Ordering::Release);
            let seeking = Arc::clone(&open.seeking);
            let filled = self.fill_first(room, opened, seeking);
            let _in_time = tokio::time::timeout_at(until, filled).await;
        }
    }

    /// Fills the first screen of `room` from the event cache or the server,
    /// beside the commands; the answer ends with it. Where that brought
    /// nothing to show, more is loaded after it, and no command waits for
    /// that.
    fn fill_first(
        &mut self,
        room: RoomKey,
        opened: Arc<Timeline>,
        seeking: Seeking,
    ) -> oneshot::Receiver<()> {
        let (filled, fills) = oneshot::channel();
        let busy = self.busy.raise();
        let load = self.loads.begin(WaitsFor::Messages, room);
        self.beside(async move {
            let _load = load;
            let older = fill(room, &opened).await;
            drop(busy);
            let _heard = filled.send(());
            let empty = Arc::downgrade(&opened);
            drop(opened);
            if older {
                fill_while_empty(room, empty, &seeking).await;
            }
        });
        fills
    }

    /// Closes `room`'s live timeline: its forwarding task ends, and its next
    /// opening builds its rows under the next generation's keys. An answer
    /// to a page request in flight still reaches the UI, which no longer
    /// waits for it. The room leaves the room subscriptions when they are
    /// next set, since setting them starts the sync request anew.
    fn close_timeline(&mut self, room: RoomKey) {
        self.unbuilt.retain(|(waiting, _)| *waiting != room);
        self.unfilled.retain(|waiting| *waiting != room);
        self.again.retain(|waiting| *waiting != room);
        let Some(open) = self.timelines.remove(&room) else {
            return;
        };
        open.forward.abort();
        open.typists.end();
        self.sharing.closed(room);
        let generation = open.generation + 1;
        self.closed.insert(room, generation);
        tracing::debug!(
            name: log_events::ACCOUNT_TIMELINE_CLOSED,
            room = room.0,
            generation
        );
    }

    /// Loads one page of older rows of `room`'s open timeline on a task of
    /// its own, which a `Stop` ends, and answers how it went: a room whose
    /// timeline is not open, and a failed request, answer
    /// [`PageAnswer::Failed`], logged with why.
    fn paginate(&mut self, room: RoomKey, done: oneshot::Sender<PageAnswer>) {
        let Some(open) = self.timelines.get(&room) else {
            fault::failed_in("paginate", room.0, Fault::plain("not_open"));
            let _answered = done.send(PageAnswer::Failed);
            return;
        };
        let timeline = Arc::clone(&open.timeline);
        let busy = self.busy.raise();
        let load = self.loads.begin(WaitsFor::Messages, room);
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                let _load = load;
                let began = Instant::now();
                let answer = match timeline.paginate_backwards(PAGE).await {
                    Ok(reached_start) => {
                        tracing::debug!(
                            name: log_events::ACCOUNT_PAGE_LOADED,
                            room = room.0,
                            ms = millis(began),
                            reached_start
                        );
                        PageAnswer::Loaded { reached_start }
                    }
                    Err(error) => {
                        fault::failed_in("paginate", room.0, Fault::of(&error));
                        PageAnswer::Failed
                    }
                };
                drop(busy);
                let _answered = done.send(answer);
            }
            .in_current_span(),
        ));
    }

    /// [`Command::Receipts`]. What asks the server goes on a task of its own,
    /// so one that does not answer holds no other command back (B1260). The
    /// outcome is logged by its kind and reason; the UI asks again on its
    /// next focus change.
    async fn receipt(&mut self, command: ReceiptCommand) {
        let timelines = &self.timelines;
        let threads = &self.threads;
        let main = |room| {
            timelines.get(&room).map(|open| Receiving {
                timeline: Arc::clone(&open.timeline),
                thread: if open.hides {
                    ReceiptThread::Main
                } else {
                    ReceiptThread::Unthreaded
                },
            })
        };
        let thread = |room, thread| threads.receiving(room, thread);
        let work = self.receipts.command(command, &main, &thread).await;
        self.beside(async move {
            let _done = work.await;
        });
    }

    /// Runs `work`, which the account does by itself, beside the commands.
    /// It ends at once when the account is told to end, as a command being
    /// carried out does (NP-4), and not only when its task is aborted.
    fn beside(&mut self, work: impl Future<Output = ()> + Send + 'static) {
        let halts = self.halts.clone();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                tokio::select! {
                    biased;
                    () = halts.wait() => {}
                    () = work => {}
                }
            }
            .in_current_span(),
        ));
    }

    /// [`Command::Reach`], on a task of its own that the actor keeps, so a
    /// `Stop` ends it.
    fn reach(&mut self, command: links::Reach) {
        use links::LinkedEvent as Answer;

        let links::Reach {
            room,
            thread,
            event,
            done,
        } = command;
        let named = self
            .marks
            .ids
            .as_ref()
            .and_then(|ids| ids.event_id(event))
            .filter(|(id, _)| self.keys.room_id(room).as_ref() == Some(id));
        let Some((_, event)) = named else {
            let _answered = done.send(None);
            return;
        };
        let number = self.links.number(room, event.clone());
        let open = match thread {
            Some(thread) => self.threads.open_timeline(room, thread),
            None => self
                .timelines
                .get(&room)
                .map(|open| (Arc::clone(&open.timeline), open.generation)),
        };
        let Some((timeline, generation)) = open else {
            let _answered = done.send(Some(Answer::NotLoaded(number)));
            return;
        };
        let keys = self.keys.clone();
        let busy = self.busy.raise();
        let load = self.loads.begin(WaitsFor::Messages, room);
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                let _load = load;
                let since = Instant::now();
                let item = links::reach(&timeline, &event, PAGE, &done).await;
                log_events::ended!(
                    item.is_some(), debug | warn,
                    name: log_events::ACCOUNT_EVENT_REACHED,
                    room = room.0,
                    found = item.is_some(),
                    ms = millis(since)
                );
                let answer = item.map_or(Answer::NotLoaded(number), |item| {
                    Answer::Row(keys.row(room, generation, &item))
                });
                drop(busy);
                let _answered = done.send(Some(answer));
            }
            .in_current_span(),
        ));
    }

    /// [`Command::FetchSentEvent`]: finds the row's event in the open
    /// timeline that shows it and asks the homeserver for it, on a task of its own that
    /// the actor keeps, so a `Stop` ends it before it is answered. The
    /// request is retried as briefly as the client's own discovery is
    /// (`RequestConfig::short_retry`): the client's default retries a
    /// failing server for up to 15 minutes, all of it with the account
    /// busy, for a panel that may be closed by then.
    async fn fetch_sent_event(
        &mut self,
        room: RoomKey,
        row: RowKey,
        done: oneshot::Sender<SentEvent>,
    ) {
        let Some((timeline, generation)) = self.timeline_with(room, row).await else {
            fault::failed_in("fetch_sent_event", room.0, Fault::plain("not_open"));
            let _answered = done.send(SentEvent::NotOpen);
            return;
        };
        let keys = self.keys.clone();
        let client = self.client.clone();
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                let event_id = timeline
                    .items()
                    .await
                    .iter()
                    .find(|i| keys.row(room, generation, i) == row)
                    .and_then(|i| {
                        i.as_event()
                            .and_then(|e| e.event_id().map(ToOwned::to_owned))
                    });
                let answer = match event_id {
                    None => SentEvent::NoSuchRow,
                    Some(event_id) => {
                        let request = get_room_event::v3::Request::new(
                            timeline.room().room_id().to_owned(),
                            event_id,
                        );
                        let sent = client
                            .send(request)
                            .with_request_config(RequestConfig::short_retry());
                        match sent.await {
                            Ok(response) => {
                                SentEvent::Fetched(Arc::from(response.event.json().get()))
                            }
                            Err(error) => {
                                fault::failed_in("fetch_sent_event", room.0, Fault::of(&error));
                                SentEvent::Failed
                            }
                        }
                    }
                };
                drop(busy);
                let _answered = done.send(answer);
            }
            .in_current_span(),
        ));
    }

    /// [`Command::LookForKey`]: finds the row in the open timeline that
    /// shows it and has the asker of the account's seat ask the backup, on a
    /// task of its own that a `Stop` ends.
    fn look_for_key(
        &mut self,
        room: RoomKey,
        shown_in: ShownIn,
        row: RowKey,
        done: oneshot::Sender<KeyLookup>,
    ) {
        let open = match shown_in {
            ShownIn::Room => {
                let open = self.timelines.get(&room);
                open.map(|open| (Arc::clone(&open.timeline), open.generation))
            }
            ShownIn::Thread(thread) => self.threads.open_timeline(room, thread),
            ShownIn::Event(focus) => self.focused.open_timeline(focus),
        };
        let (Some((timeline, generation)), Some(seat)) = (open, self.seat.clone()) else {
            let _answered = done.send(KeyLookup::NoSuchRow);
            return;
        };
        let keys = self.keys.clone();
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(tokio::spawn(
            async move {
                let items = timeline.items().await;
                let found = items
                    .iter()
                    .find(|item| keys.row(room, generation, item) == row)
                    .and_then(|item| item.as_event());
                let answer = match found {
                    Some(event) => seat.look_for_key(timeline.room().room_id(), event).await,
                    None => KeyLookup::NoSuchRow,
                };
                drop(busy);
                let _answered = done.send(answer);
            }
            .in_current_span(),
        ));
    }

    /// Answers a question about what is unread. One for the receipt waits
    /// until what the account's first sync answers say of the room is in its
    /// timeline, or they have had time to come (D520).
    async fn unread(&mut self, command: UnreadCommand) {
        if let UnreadCommand::Receipt { room, .. } = &command
            && let Some(open) = self.timelines.get(room)
            && self.heard.waits(open.timeline.room().room_id())
        {
            let timeline = Arc::clone(&open.timeline);
            self.tasks.push(self.heard.hold(command, timeline));
            return;
        }
        let timelines = &self.timelines;
        let receipts = &self.receipts;
        unread::command(
            &self.keys,
            &mut self.links,
            |room| {
                timelines
                    .get(&room)
                    .map(|open| (Arc::clone(&open.timeline), open.generation))
            },
            |room| receipts.sent().of(room),
            command,
        )
        .await;
    }

    /// A command about mutes, or a question of what notifies. A question
    /// waits for the settings the UI thread serves, so it is answered on a
    /// task of its own.
    async fn quiet(&mut self, command: QuietCommand) {
        let quiet = self.quiet.clone();
        let busy = self.busy.raise();
        let task = match command {
            QuietCommand::Mute { room, mute, done } => {
                let _answered = done.send(quiet.mute(room, mute).await);
                return;
            }
            QuietCommand::Message {
                room,
                shown,
                row,
                done,
            } => {
                let open = match shown {
                    Shown::Room => self
                        .timelines
                        .get(&room)
                        .map(|open| (Arc::clone(&open.timeline), open.generation)),
                    Shown::Thread(thread) => self.threads.open_timeline(room, thread),
                    Shown::Event(focus) => self.focused.open_timeline(focus),
                };
                let Some((timeline, generation)) = open else {
                    let _answered = done.send(None);
                    return;
                };
                tokio::spawn(
                    async move {
                        let facts = quiet.message(room, row, &timeline, generation).await;
                        drop(busy);
                        let _answered = done.send(facts);
                    }
                    .in_current_span(),
                )
            }
            QuietCommand::Room { room, done } => tokio::spawn(
                async move {
                    let facts = quiet.room(room).await;
                    drop(busy);
                    let _answered = done.send(facts);
                }
                .in_current_span(),
            ),
            QuietCommand::Level { room, done } => tokio::spawn(
                async move {
                    let facts = quiet.level(room).await;
                    drop(busy);
                    let _answered = done.send(facts);
                }
                .in_current_span(),
            ),
        };
        self.tasks.retain(|task| !task.is_finished());
        self.tasks.push(task);
    }

    /// The message `draft` goes to `room`, or to a thread of it, as
    /// ([`SendChecks::outgoing`]).
    async fn outgoing(
        &self,
        room: RoomKey,
        target: LookupFor,
        draft: &DraftText,
    ) -> Result<RoomMessageEventContentWithoutRelation, SendError> {
        let message = self
            .send_checks
            .outgoing(&self.client, &self.keys, room, target, draft)
            .await?;
        Ok(message.into())
    }

    /// Sends a message under `permit`, which names the room: one of the
    /// send functions that are the only callers of the timeline's sends,
    /// and take the send-as check's permit by value (SA-7).
    async fn send_text(&self, permit: SendPermit, composed: Composed) -> Result<(), SendError> {
        let room = self.permitted_room(&permit)?;
        let open = self.timelines.get(&room).ok_or(SendError::NotOpen)?;
        match composed {
            Composed::Message(message) => open
                .timeline
                .send(message.with_relation(None).into())
                .await
                .map(|_handle| ())
                .map_err(|e| SendError::Queue(Box::new(e))),
            Composed::File(file) => {
                let to = open.timeline.room();
                self.send_text_file(permit, to, file, None).await
            }
        }
    }

    /// What `draft` goes to `room`, or to a thread of it, as (D670).
    async fn compose(
        &self,
        room: RoomKey,
        target: LookupFor,
        draft: &DraftText,
    ) -> Result<Composed, SendError> {
        self.send_checks
            .compose(&self.client, &self.keys, room, target, draft)
            .await
    }

    /// Checks and sends a message of the room's composer. The question about
    /// its length comes before the send-as check, so that nobody confirms a
    /// send that then asks what to send (D670); what else is wrong with the
    /// message is said only of one the account may send.
    async fn check_and_send(
        &mut self,
        send_as: SendAs,
        room: RoomKey,
        body: &DraftText,
    ) -> Result<(), SendError> {
        let target = LookupFor::Room;
        let composed = asked_first(self.compose(room, target, body).await)?;
        let permit = self
            .send_checks
            .check(&self.client, &self.keys, send_as, room, target, None)
            .await?;
        self.send_text(permit, composed?).await
    }

    /// Sends a text as a file to the room `permit` names, as an answer to
    /// `answers` where there is one: through the one upload path, under the
    /// core's permit for it.
    async fn send_text_file(
        &self,
        permit: SendPermit,
        sdk_room: &Room,
        file: TextFile,
        answers: Option<Answering>,
    ) -> Result<(), SendError> {
        let room = self.permitted_room(&permit)?;
        let answer = match answers {
            Some(reply) => {
                let made = FileRelation::to(sdk_room, reply).await;
                Some(made.map_err(|e| SendError::Queue(Box::new(e.into())))?)
            }
            None => None,
        };
        let (file, item, mentions) = file.permit(self.send_checks.acct(), room)?;
        Box::pin(attachments::upload(
            sdk_room,
            answer,
            permit,
            file,
            item.item(),
            mentions,
        ))
        .await
        .map(|_handle| ())
    }

    /// Carries out one command of a broadcast. Reading every room and
    /// waiting for an outcome run on tasks of their own, which a `Stop`
    /// ends, so the commands after them are not held up.
    async fn broadcast(&mut self, command: BroadcastCommand) {
        let busy = self.busy.raise();
        self.tasks.retain(|task| !task.is_finished());
        match command {
            BroadcastCommand::Rooms { done } => {
                let client = self.client.clone();
                let keys = self.keys.clone();
                let read_only = self.read_only.clone();
                self.tasks.push(tokio::spawn(
                    async move {
                        let mut rooms = broadcasts::rooms(&client, &keys).await;
                        read_only.note(&mut rooms).await;
                        let _answered = done.send(rooms);
                        drop(busy);
                    }
                    .in_current_span(),
                ));
            }
            BroadcastCommand::Quiet { places, done } => {
                let mut quiet = Vec::new();
                for (room, target) in places {
                    let send_as = SendAs::new(self.send_checks.acct());
                    let checked = self
                        .send_checks
                        .check(&self.client, &self.keys, send_as, room, target, None)
                        .await;
                    if checked.is_ok() {
                        quiet.push((room, target));
                    }
                }
                let _answered = done.send(quiet);
            }
            BroadcastCommand::Carry { draft, done } => {
                let client = self.client.clone();
                let keys = self.keys.clone();
                self.tasks.push(tokio::spawn(
                    async move {
                        let _answered = done.send(mentions::carried(&client, &keys, draft).await);
                        drop(busy);
                    }
                    .in_current_span(),
                ));
            }
            BroadcastCommand::Send(send) => {
                let BroadcastSend {
                    send_as,
                    room,
                    thread,
                    body,
                    file,
                    again,
                    done,
                } = send;
                let wait = file.as_ref().map_or(SEND_WAIT, |file| match &file.item {
                    Item::Made(item) => file_wait(item.item().len()),
                    // Its message alone.
                    Item::Same(_) => SEND_WAIT,
                });
                match self
                    .queue_broadcast(send_as, room, thread, &body, file, again)
                    .await
                {
                    Ok(queued) => {
                        let stop = self.halts.clone();
                        self.broadcast_waits.retain(|task| !task.is_finished());
                        self.broadcast_waits.push(tokio::spawn(
                            async move {
                                let _answered = done.send(queued.outcome(wait, &stop).await);
                                drop(busy);
                            }
                            .in_current_span(),
                        ));
                    }
                    Err(e) => {
                        let _answered = done.send(Err(e));
                    }
                }
            }
        }
    }

    /// Switches the account's send queues off, once it was told to stop, and
    /// ends the tasks that may switch one on. The waits of broadcasts have
    /// heard the signal, so none takes the switch for a failure, and none
    /// starts a queue: they answer that their messages may still go. One
    /// that is taking its message out gets [`STOP_WAITS`] for it, since the
    /// SDK may hold its queue for as long as a request lasts; past that its
    /// caller hears nothing, which it takes as the same answer. An upload
    /// that is being taken back has as long.
    async fn switch_queues_off(&mut self) {
        self.held_watch.abort();
        let _ended = (&mut self.held_watch).await;
        self.client.send_queue().set_enabled(false).await;
        let end = tokio::time::Instant::now() + STOP_WAITS;
        for mut wait in self.broadcast_waits.drain(..) {
            if tokio::time::timeout_at(end, &mut wait).await.is_err() {
                wait.abort();
                let _ended = wait.await;
            }
        }
        let _late = tokio::time::timeout_at(end, self.uploads.settle()).await;
        // For a wait that had found the account running just before the
        // signal, and started its queue just after the switch.
        self.client.send_queue().set_enabled(false).await;
    }

    /// Queues one message of a broadcast under the send-as check, as the
    /// room's own composer, or the thread's, would send it. A reply to a
    /// thread whose root was read with another account's keys asks first in
    /// the thread's composer (D46); here it is refused.
    async fn queue_broadcast(
        &mut self,
        send_as: SendAs,
        room: RoomKey,
        thread: Option<ThreadKey>,
        body: &DraftText,
        file: Option<attachments::ReviewedFile>,
        again: bool,
    ) -> Result<Queued, BroadcastError> {
        self.read_only.lets_broadcast_in(room).await?;
        let relation = thread.map(|_| Target {
            acct: send_as.acct,
            room,
        });
        let target = LookupFor::of(thread.as_ref());
        let permit = self
            .send_checks
            .check(&self.client, &self.keys, send_as, room, target, relation)
            .await?;
        let room = self.permitted_room(&permit)?;
        if let Some(file) = file {
            let queued = self.queue_broadcast_file(permit, room, thread, &body.text, file, again);
            return Box::pin(queued).await;
        }
        let sdk_room = self
            .known_room(room)
            .ok_or(SendError::Refused(SendRefusal::NotJoined))?;
        let message = self.outgoing(room, target, body).await?;
        if !long_messages::fits(&sdk_room, &message) {
            return Err(SendError::TooLarge(TooLarge::Several).into());
        }
        let Some(thread) = thread else {
            return broadcasts::queue(permit, &sdk_room, message, again).await;
        };
        let ready = Ready::of(&sdk_room, again).await?;
        let main = self
            .timelines
            .get(&room)
            .map(|open| (Arc::clone(&open.timeline), open.generation));
        let handle = self
            .threads
            .queue_reply(permit, thread, message, false, main)
            .await?;
        Ok(ready.queued(handle))
    }

    /// The same for a file the user reviewed, with `caption`, once `send` is
    /// there: the target's own settings say whether it may go as it is.
    async fn queue_broadcast_file(
        &self,
        send: SendPermit,
        room: RoomKey,
        thread: Option<ThreadKey>,
        caption: &str,
        file: attachments::ReviewedFile,
        again: bool,
    ) -> Result<Queued, BroadcastError> {
        let sdk_room = self
            .known_room(room)
            .ok_or(SendError::Refused(SendRefusal::NotJoined))?;
        let item = match file.item {
            Item::Made(item) => item,
            // A forward goes to rooms, never into a thread.
            Item::Same(_) if thread.is_some() => return Err(SendError::NotTheSameFile.into()),
            Item::Same(same) => {
                let permit = self.same_file_allowed(&same, room).await?;
                let ready = Ready::of(&sdk_room, again).await?;
                let caption = Some(caption).filter(|text| !text.is_empty());
                let named = (file.name, Drawn::draw());
                let handle = same_file::send(&sdk_room, send, permit, &same, caption, named);
                return Ok(ready.queued(handle.await?));
            }
        };
        let target = LookupFor::of(thread.as_ref());
        let unstrippable = self.unstrippable(room, target).await?;
        let permit = item.permit(
            (self.send_checks.acct(), room),
            Some(caption).filter(|text| !text.is_empty()),
            // Bytes of this room's own (D583).
            (file.name, Drawn::draw()),
            &file.confirmed,
            unstrippable,
        )?;
        let Some(thread) = thread else {
            return broadcasts::queue_file(send, &sdk_room, permit, item.item(), again).await;
        };
        let ready = Ready::of(&sdk_room, again).await?;
        let main = self
            .timelines
            .get(&room)
            .map(|open| (Arc::clone(&open.timeline), open.generation));
        let message = ThreadMessage::File(permit, item, Mentions::new());
        let handle = self
            .threads
            .queue_reply(send, thread, message, false, main)
            .await?;
        Ok(ready.queued(handle))
    }

    /// Reads the room's attachment settings for `room`, then runs the
    /// processing step on `attachment` on a task of its own, so the
    /// commands after it are not held up, and keeps the item for a send.
    /// The account's network policy is the one the UI gave with
    /// [`Command::RefreshServerFacts`]; before it there is none, and
    /// nothing is prepared.
    async fn prepare_attachment(
        &self,
        (room, target): (RoomKey, LookupFor),
        attachment: Attachment,
        original_quality: Option<bool>,
        done: oneshot::Sender<PrepareOutcome>,
    ) {
        let resolved = self.room_attachments(room, target).await;
        // An SVG is drawn within the room's limits for one (D1202, D1375).
        let limits = self.downloads.limits(room).await;
        let ready = match (resolved.zip(limits), self.gate.policy()) {
            (Some((resolved, limits)), Some(policy)) => Ok((
                attachments::settings(resolved, original_quality, policy),
                resolved,
                limits,
            )),
            (None, _) => Err(PrepareError::SettingUnread),
            (_, None) => Err(PrepareError::NoPolicy),
        };
        let (settings, resolved, limits) = match ready {
            Ok(ready) => ready,
            Err(e) => {
                prepared_logged(Err(&e));
                let _answered = done.send(Err(e));
                return;
            }
        };
        let items = self.items.clone();
        let pictures = self.pictures.clone();
        let busy = self.busy.raise();
        tokio::spawn(
            async move {
                let answer = attachments::prepare(
                    items, room, attachment, settings, resolved, &pictures, limits,
                )
                .await;
                prepared_logged(answer.as_ref());
                drop(busy);
                let _answered = done.send(answer);
            }
            .in_current_span(),
        );
    }

    /// Asks the core whether the file `ask` names may go to its rooms as it
    /// is ([`same_file_for_all`], SF-3), and if so keeps it for a send in the
    /// first and answers with what its review shows.
    async fn same_file(&self, ask: SameFileAsk) {
        let SameFileAsk {
            file,
            from,
            to,
            done,
        } = ask;
        let file = self.keys.sent_file(file);
        let acct = self.send_checks.acct();
        let review = match file.and_then(|file| SameFile::new(acct, from, file)) {
            Some(file) => self.same_file_review(file, &to).await,
            None => None,
        };
        if let Err(Some(unheard)) = done.send(review) {
            self.items.discard(unheard.file.item());
        }
    }

    /// The review of `file` for the rooms `to`, which is kept for a send in
    /// the first of them; nothing where a new copy is to be made.
    async fn same_file_review(
        &self,
        file: SameFile,
        to: &[(AcctId, RoomKey)],
    ) -> Option<SameReview> {
        let mut facts = Vec::with_capacity(to.len());
        for (acct, room) in to {
            facts.push(self.same_file_facts(&file, *acct, *room).await);
        }
        if !same_file_for_all(&facts) {
            return None;
        }
        let room = to.first()?.1;
        let settings = self.room_attachments(room, LookupFor::Room).await?;
        let drawn = Drawn::draw();
        self.items.keep(room, drawn, file.clone().into());
        Some(SameReview {
            file,
            filename_mode: settings.filename_mode,
            drawn,
        })
    }

    /// What the core decides about `file` by, as it holds now, for a send by
    /// the account `to` into `room`. Only this actor's own rooms can be read:
    /// of another account's nothing is said, and the core refuses it for the
    /// account alone. Whatever could not be read speaks against it.
    async fn same_file_facts(&self, file: &SameFile, to: AcctId, room: RoomKey) -> SameFileFacts {
        let own = to == self.send_checks.acct();
        let sdk_room = self.known_room(room).filter(|_| own);
        let settings = match sdk_room {
            Some(_) => self.room_attachments(room, LookupFor::Room).await,
            None => None,
        };
        SameFileFacts {
            from: received::core_acct(file.acct()),
            to: received::core_acct(to),
            room: room.0,
            item: file.item(),
            encrypted: file.encrypted(),
            uploaded: file.uploaded(),
            altered: file.altered(&self.keys),
            allowed_from: self.shares_files(file.from()).await,
            allowed_to: own && self.shares_files(room).await,
            room_encrypted: sdk_room
                .is_some_and(|room| long_messages::encryption(&room) == Encryption::Encrypted),
            must_be_clean: settings
                .is_none_or(|settings| settings.unstrippable == Unstrippable::Refuse),
        }
    }

    /// Whether `privacy.attachments.forward_without_copying` is on in `room`.
    async fn shares_files(&self, room: RoomKey) -> bool {
        let lookups = self.send_checks.lookups();
        let acct = self.send_checks.acct();
        same_file::allowed(&self.client, &self.keys, lookups, acct, room).await
    }

    /// The core's permit to name `file` again in `room`, over what holds now.
    async fn same_file_allowed(
        &self,
        file: &SameFile,
        room: RoomKey,
    ) -> Result<SameFilePermit, SendError> {
        let acct = self.send_checks.acct();
        let facts = self.same_file_facts(file, acct, room).await;
        same_file_permit(facts).ok_or(SendError::NotTheSameFile)
    }

    /// Checks and sends a prepared item that answers nothing.
    async fn attachment(
        &mut self,
        send_as: SendAs,
        room: RoomKey,
        relation: Target,
        send: &AttachmentSend,
    ) -> Result<(), SendError> {
        let permit = self
            .send_checks
            .check(
                &self.client,
                &self.keys,
                send_as,
                room,
                LookupFor::Room,
                Some(relation),
            )
            .await?;
        let room = self.permitted_room(&permit)?;
        let open = self.timelines.get(&room).ok_or(SendError::NotOpen)?;
        let to = (open.timeline.room(), LookupFor::Room);
        self.send_attachment(permit, to, None, send).await
    }

    /// Uploads the prepared item `send` names to the room `permit` names, as
    /// `answer`, if it answers anything, once the core's `attachment_permit` issues
    /// its permit over the item's inventory, the user's confirmations and
    /// `privacy.attachments.unstrippable` as read for the room. Whatever
    /// fails keeps the item.
    async fn send_attachment(
        &self,
        permit: SendPermit,
        (sdk_room, target): (&Room, LookupFor),
        answer: Option<FileRelation>,
        send: &AttachmentSend,
    ) -> Result<(), SendError> {
        let room = self.permitted_room(&permit)?;
        // A forwarded file answers nothing.
        if answer.is_none()
            && let Some((file, drawn)) = self.items.same(room, send.item)
        {
            let (caption, named) = (send.caption.as_deref(), (send.name, drawn));
            let allowed = self.same_file_allowed(&file, room).await?;
            same_file::send(sdk_room, permit, allowed, &file, caption, named).await?;
            self.items.discard(send.item);
            return Ok(());
        }
        let policy = self.unstrippable(room, target).await?;
        let acct = self.send_checks.acct();
        let (attachment_permit, item) = self.items.permit(acct, room, send, policy)?;
        attachments::upload(
            sdk_room,
            answer,
            permit,
            attachment_permit,
            item.item(),
            Mentions::new(),
        )
        .await?;
        self.items.discard(send.item);
        Ok(())
    }

    /// `privacy.attachments.unstrippable` as it holds now for `room`, or for
    /// a thread of it.
    async fn unstrippable(
        &self,
        room: RoomKey,
        target: LookupFor,
    ) -> Result<Unstrippable, SendError> {
        self.room_attachments(room, target)
            .await
            .map(|settings| settings.unstrippable)
            .ok_or(SendError::UnstrippableUnread)
    }

    /// The attachment settings as they hold now for `room`, or for a thread
    /// of it.
    async fn room_attachments(&self, room: RoomKey, target: LookupFor) -> Option<RoomAttachments> {
        attachments::room_attachments(
            &self.client,
            &self.keys,
            self.send_checks.lookups(),
            self.send_checks.acct(),
            room,
            target,
        )
        .await
    }

    /// Whether `action` on `item` asks the user first: the core's
    /// `needs_confirmation` over the item's provenance as it stands now.
    fn pool_asks(&self, item: &EventTimelineItem, action: &RowAction) -> bool {
        let provenance = key_pool::provenance_of(
            self.seat.as_ref(),
            item.event_id(),
            item.content().is_unable_to_decrypt(),
        );
        let action = match action {
            RowAction::Reply { .. } | RowAction::Sticker { .. } | RowAction::File { .. } => {
                kyubi_core::key_pool::RowAction::Reply
            }
            RowAction::React(_) => kyubi_core::key_pool::RowAction::React,
        };
        kyubi_core::key_pool::needs_confirmation(action, provenance)
    }

    /// Refuses `action` on `item`, the message at `place`, where it asks the
    /// user for what `confirmed` does not hold. What is written in a thread
    /// answers its root too, as [`Self::send_in_thread`] asks.
    async fn asked_at(
        &self,
        item: &EventTimelineItem,
        place: edits::Place,
        action: &RowAction,
        confirmed: Confirmed,
    ) -> Result<(), SendError> {
        if !confirmed.row && self.pool_asks(item, action) {
            return Err(SendError::NeedsConfirmation);
        }
        let Some(thread) = place.thread.filter(|_| action.writes()) else {
            return Ok(());
        };
        // The root itself was asked about above.
        let root = self.threads.root_of(thread);
        let is_root = root.is_some_and(|(_, root)| item.event_id() == Some(&*root));
        if is_root || confirmed.root {
            return Ok(());
        }
        self.root_asked(place.room, thread).await
    }

    /// Refuses to answer `thread` of `room` where its root asks the user
    /// first.
    async fn root_asked(&self, room: RoomKey, thread: ThreadKey) -> Result<(), SendError> {
        let main = self.live_timeline(room).map(|(timeline, _)| timeline);
        if self.threads.asks_at(room, thread, main).await {
            return Err(SendError::RootNeedsConfirmation);
        }
        Ok(())
    }

    /// Checks and carries out an action on a row. The key pool's question
    /// comes before the send-as check, so that nobody is asked to confirm
    /// the account of a send that is then refused, and no session counts
    /// as confirmed by one (accounts-and-crypto.md, Acting on a pooled
    /// message). [`Self::act_on_row`] asks it again under the permit, since
    /// the row may have become pooled in between. A row that is gone is
    /// left to the check and to `act_on_row` to refuse.
    async fn check_and_act(
        &mut self,
        send_as: SendAs,
        place: edits::Place,
        relation: Target,
        action: RowAction,
        confirmed: Confirmed,
    ) -> Result<(), SendError> {
        if let Ok((_, item)) = self.message_at(place.room, place).await {
            self.asked_at(&item, place, &action, confirmed).await?;
        }
        let target = LookupFor::of(place.thread.as_ref());
        // Next the message's length, as in `Self::check_and_send`.
        let composed = match &action {
            RowAction::Reply { body, .. } => {
                let composed = self.compose(place.room, target, body).await;
                Some(asked_first(composed)?)
            }
            RowAction::Sticker { .. } | RowAction::File { .. } | RowAction::React(_) => None,
        };
        let permit = self
            .send_checks
            .check(
                &self.client,
                &self.keys,
                send_as,
                place.room,
                target,
                Some(relation),
            )
            .await?;
        let acted = self.act_on_row(permit, place, action, composed.transpose()?, confirmed);
        Box::pin(acted).await
    }

    /// Finds the messages of `command` and asks the checks of one such act
    /// for each, then has the act go on beside the actor
    /// (`super::message_acts`). Nothing is sent where one of the checks says
    /// no.
    async fn act_on_messages(&mut self, command: MessagesCommand) {
        let MessagesCommand {
            room,
            rows,
            act,
            confirmed,
            stop,
            answers,
            done,
        } = command;
        let _busy = self.busy.raise();
        let (timeline, steps) = match self.messages_to_act_on(room, &rows, &act, confirmed).await {
            Ok(found) => found,
            Err(why) => {
                let _answered = done.send(sent_logged(Err(why)));
                return;
            }
        };
        if done.send(Ok(())).is_err() {
            // Whoever asked is gone, and so is what could stop it.
            return;
        }
        let target = rows
            .first()
            .map_or(LookupFor::Room, |row| self.keys.lookup_of(room, *row));
        // One choice of the user's counts once, to however many it goes (D516).
        let counts = match &act {
            MessagesAct::React {
                key, adds: true, ..
            } => Some(reactions::plain(key).to_owned()),
            _ => None,
        };
        let (client, keys) = (self.client.clone(), self.keys.clone());
        let read_only = self.read_only.clone();
        self.moderation.begin(stop, |stop| {
            let run = message_acts::Run {
                client,
                keys,
                read_only,
                timeline,
                room,
                act,
                stop,
            };
            run.all(steps, answers)
        });
        if let Some(key) = counts {
            self.count_reaction(room, target, &key).await;
        }
    }

    /// The messages `rows` of an open timeline of `room`, each with the permit
    /// `act` takes, and `None` for one that is not there.
    async fn messages_to_act_on(
        &mut self,
        room: RoomKey,
        rows: &[RowKey],
        act: &MessagesAct,
        confirmed: bool,
    ) -> Result<(Arc<Timeline>, Vec<Option<message_acts::Step>>), SendError> {
        // All stand in one panel's timeline.
        let (timeline, generation) = match rows.first() {
            Some(row) => self.timeline_with(room, *row).await,
            None => self.live_timeline(room),
        }
        .ok_or(SendError::NotOpen)?;
        let items: HashMap<RowKey, EventTimelineItem> = timeline
            .items()
            .await
            .iter()
            .filter_map(|item| {
                let key = self.keys.row(room, generation, item);
                Some((key, item.as_event()?.clone()))
            })
            .collect();
        let asks = |item: &EventTimelineItem| {
            let provenance = key_pool::provenance_of(
                self.seat.as_ref(),
                item.event_id(),
                item.content().is_unable_to_decrypt(),
            );
            let act = match act {
                MessagesAct::React { .. } => kyubi_core::key_pool::RowAction::React,
                MessagesAct::Report { .. } => kyubi_core::key_pool::RowAction::Report,
            };
            kyubi_core::key_pool::needs_confirmation(act, provenance)
        };
        let found = rows.iter().filter_map(|row| items.get(row));
        if !confirmed && found.into_iter().any(asks) {
            return Err(SendError::NeedsConfirmation);
        }
        let mut steps = Vec::with_capacity(rows.len());
        for row in rows {
            let event = items.get(row).and_then(|item| item.event_id());
            let Some(event) = event.map(ToOwned::to_owned) else {
                steps.push(None);
                continue;
            };
            let permit = match act {
                MessagesAct::React {
                    send_as, target, ..
                } => {
                    let permit = self
                        .send_checks
                        .check(
                            &self.client,
                            &self.keys,
                            *send_as,
                            room,
                            self.keys.lookup_of(room, *row),
                            Some(*target),
                        )
                        .await?;
                    let _own = self.permitted_room(&permit)?;
                    Some(permit)
                }
                MessagesAct::Report { .. } => None,
            };
            let target = self.keys.lookup_of(room, *row);
            steps.push(Some(message_acts::Step {
                event,
                permit,
                target,
            }));
        }
        Ok((timeline, steps))
    }

    /// Replies to or reacts to the row at `place`, in the room `permit`
    /// names, under the send-as check's permit, taken by value (SA-7).
    /// Whether that needs
    /// the user's confirmation is the core's `needs_confirmation` (KS-24),
    /// with the row's provenance from the core's `row_provenance` (KS-33);
    /// an unconfirmed action that needs it is refused. `composed` is what a
    /// reply is sent as.
    async fn act_on_row(
        &self,
        permit: SendPermit,
        place: edits::Place,
        action: RowAction,
        composed: Option<Composed>,
        confirmed: Confirmed,
    ) -> Result<(), SendError> {
        let room = self.permitted_room(&permit)?;
        let (timeline, item) = self.message_at(room, place).await?;
        self.asked_at(&item, place, &action, confirmed).await?;
        let target = LookupFor::of(place.thread.as_ref());
        let answer_to = |notify| {
            let event = item.event_id().ok_or(SendError::NoSuchRow)?.to_owned();
            let mentions = answer_mentions(Some(item.is_own()), notify);
            let root = place.thread.and_then(|thread| self.threads.root_of(thread));
            Ok::<_, SendError>(Answering {
                reply: quoted::answer_to(event, target, mentions),
                root: root.map(|(_, root)| root),
            })
        };
        let queue = |e: ReplyError| SendError::Queue(Box::new(e.into()));
        let wrote = place.thread.filter(|_| action.writes());
        let result = match action {
            RowAction::Reply { notify, .. } => {
                let reply = answer_to(notify)?;
                match composed.ok_or(SendError::NoSuchRow)? {
                    // What `Timeline::send_reply` does, which mentions the
                    // sender always.
                    Composed::Message(message) => {
                        let made =
                            Box::pin(attachments::make_reply(timeline.room(), *message, reply));
                        timeline
                            .send(made.await.map_err(queue)?.into())
                            .await
                            .map(|_handle| ())
                            .map_err(|e| SendError::Queue(Box::new(e)))
                    }
                    Composed::File(file) => {
                        let to = timeline.room();
                        self.send_text_file(permit, to, file, Some(reply)).await
                    }
                }
            }
            RowAction::Sticker { sticker, notify } => {
                let reply = answer_to(notify)?;
                let empty = RoomMessageEventContentWithoutRelation::text_plain("");
                let made = Box::pin(attachments::make_reply(timeline.room(), empty, reply));
                quoted::send_sticker(&timeline, *sticker, made.await.map_err(queue)?).await
            }
            RowAction::File { send, notify } => {
                let to = timeline.room();
                let answer = FileRelation::to(to, answer_to(notify)?).await;
                let answer = Some(answer.map_err(queue)?);
                Box::pin(self.send_attachment(permit, (to, target), answer, &send)).await
            }
            RowAction::React(press) => self.press_reaction(&timeline, &item, press).await,
        };
        if result.is_ok()
            && let Some(thread) = wrote
        {
            self.threads.took_part(thread).await;
        }
        result
    }

    /// Carries out the press of a reaction to `item`, a message of
    /// `timeline`: sends the plain key, or takes back each of the account's reactions that mean
    /// the same (D513).
    async fn press_reaction(
        &self,
        timeline: &Timeline,
        item: &EventTimelineItem,
        Press { key, sent }: Press,
    ) -> Result<(), SendError> {
        // The SDK can only toggle a reaction, and would send one that is gone,
        // so what the account sent is read with nothing awaited but the
        // timeline until each toggle has looked too.
        let target = item.identifier();
        let toggle = async |key: &str| {
            let toggled = timeline.toggle_reaction(&target, key).await;
            toggled.map_err(|e| SendError::Queue(Box::new(e)))
        };
        let taken = Reacted::to(item, self.client.user_id()).taken_back(&key);
        if taken.is_empty() {
            let key = reactions::plain(&key);
            // The SDK may have found one after all, and taken it back.
            if toggle(key).await? {
                let _counted = sent.send(key.to_owned());
            }
            return Ok(());
        }
        // Together: each leaves the row before its request goes, so the
        // reaction is seen to go at once, as one of a single form is, and a
        // second press does not find half of it there. The others go on where
        // one fails, and that one stands on the row again.
        let gone = futures_util::future::join_all(taken.into_iter().map(toggle)).await;
        gone.into_iter().try_for_each(|one| one.map(|_added| ()))
    }

    /// Counts the reaction `key` the account just sent in `room`, or in a
    /// thread of it, where its settings say so (D516). A setting that cannot
    /// be read counts nothing and deletes nothing.
    async fn count_reaction(&mut self, room: RoomKey, target: LookupFor, key: &str) {
        let Some(account) = self.most_used_setting(None).await else {
            return;
        };
        let Some(in_room) = self.most_used_setting(Some((room, target))).await else {
            return;
        };
        let changed = match counting(account, in_room) {
            Counting::Count => self.reaction_uses.count(key).await,
            Counting::Skip => false,
            Counting::Forget => self.reaction_uses.forget().await,
        };
        if changed {
            self.say_reaction_uses().await;
        }
    }

    /// Says which reactions the account sent most, or deletes the counts where
    /// it is set to keep none (D516). Nothing is asked where there are none.
    async fn look_at_reaction_uses(&mut self) {
        if !self.reaction_uses.any().await {
            return;
        }
        let setting = self.most_used_setting(None).await;
        if setting.is_some_and(|most| matches!(counting(most, most), Counting::Forget)) {
            self.reaction_uses.forget().await;
        }
        self.say_reaction_uses().await;
    }

    async fn say_reaction_uses(&mut self) {
        let uses = self.reaction_uses.most_used().await;
        let _sent = self.events.send(AccountEvent::ReactionUses(uses));
    }

    /// `messages.reactions.most_used` for a room or a thread of it, or for the
    /// account as a whole; the registered default for an actor started without
    /// settings, and `None` where it cannot be read.
    async fn most_used_setting(&self, place: Option<(RoomKey, LookupFor)>) -> Option<usize> {
        let Some(lookups) = self.send_checks.lookups() else {
            return Some(reaction_uses::DEFAULT);
        };
        let (acct, asked) = (
            self.own_acct().to_string(),
            [reaction_uses::MOST_USED.to_owned()],
        );
        let values = match place {
            Some((room, target)) => {
                let room = self.keys.room_id(room);
                let room = room.and_then(|id| self.client.get_room(&id))?;
                let inputs = read_inputs_for(&self.client, &room, target).await;
                lookups.ask(&acct, &inputs, &asked).await?
            }
            None => lookups.ask_account(&acct, &asked).await?,
        };
        let value = values.into_iter().next().flatten()?.as_u64()?;
        usize::try_from(value).ok()
    }
}

/// `composed`, but for the question about a message's length, which is the
/// answer to its command.
fn asked_first(
    composed: Result<Composed, SendError>,
) -> Result<Result<Composed, SendError>, SendError> {
    match composed {
        Err(asks @ SendError::Long(_)) => Err(asks),
        composed => Ok(composed),
    }
}

/// Why something was not queued in a thread, as the composer is told.
fn unqueued(error: ThreadError) -> SendError {
    match error {
        ThreadError::SendAs(error) => error,
        ThreadError::Queue(error) => SendError::Queue(error),
        ThreadError::NeedsConfirmation => SendError::RootNeedsConfirmation,
        ThreadError::Gone => SendError::Gone,
        ThreadError::Unknown
        | ThreadError::NotOpen
        | ThreadError::Unavailable
        | ThreadError::Request(_)
        | ThreadError::NoPermit => SendError::NotOpen,
    }
}

impl Actor {
    /// Checks and sends a sticker that answers nothing.
    async fn sticker(
        &mut self,
        send_as: SendAs,
        room: RoomKey,
        relation: Target,
        sticker: Box<StickerEventContent>,
    ) -> Result<(), SendError> {
        let target = LookupFor::Room;
        let permit = self
            .send_checks
            .check(
                &self.client,
                &self.keys,
                send_as,
                room,
                target,
                Some(relation),
            )
            .await?;
        let room = self.permitted_room(&permit)?;
        let open = self.timelines.get(&room).ok_or(SendError::NotOpen)?;
        open.timeline
            .send((*sticker).into())
            .await
            .map(|_handle| ())
            .map_err(|e| SendError::Queue(Box::new(e)))
    }

    /// Checks and sends a sticker or a file in a thread. The key pool's
    /// question comes before the send-as check, as in [`Self::check_and_act`].
    async fn send_in_thread(
        &mut self,
        send_as: SendAs,
        room: RoomKey,
        ToThread { thread, confirmed }: ToThread,
        relation: Target,
        what: InThread,
    ) -> Result<(), SendError> {
        if !confirmed {
            self.root_asked(room, thread).await?;
        }
        let main = self.live_timeline(room);
        let target = LookupFor::Thread;
        let permit = self
            .send_checks
            .check(
                &self.client,
                &self.keys,
                send_as,
                room,
                target,
                Some(relation),
            )
            .await?;
        self.permitted_room(&permit)?;
        let mut file = None;
        let message = match what {
            InThread::Sticker(sticker) => ThreadMessage::Sticker(sticker),
            InThread::File(send) => {
                let policy = self.unstrippable(room, target).await?;
                let acct = self.send_checks.acct();
                let (permit, item) = self.items.permit(acct, room, &send, policy)?;
                file = Some(send.item);
                ThreadMessage::File(permit, item, Mentions::new())
            }
        };
        self.threads
            .queue_reply(permit, thread, message, confirmed, main)
            .await
            .map(|_handle| {
                if let Some(item) = file {
                    self.items.discard(item);
                }
            })
            .map_err(unqueued)
    }

    /// Checks and sends a bot's command (D920), in a thread as
    /// [`Self::sticker_in_thread`] sends a sticker.
    async fn bot_command(&mut self, send: &BotCommandSend) -> Result<(), SendError> {
        let (permit, main) = self.may_send_to_bot(send).await?;
        if !self.bots.offers(send).await {
            return Err(SendError::BotChanged);
        }
        let invocation = Invocation::of(&self.client, &self.keys, send, send.hidden)
            .await
            .ok_or(SendError::NotNamed)?;
        let Some(thread) = send.thread else {
            return self.invoke(permit, invocation).await;
        };
        self.permitted_room(&permit)?;
        let message = ThreadMessage::Command(invocation);
        self.threads
            .queue_reply(permit, thread, message, send.confirmed, main)
            .await
            .map(|_handle| ())
            .map_err(unqueued)
    }

    /// Asks what a command to a bot asks before it is sent: the pool's
    /// question about the root of the thread it goes to, and the send-as
    /// check. Gives its permit, and the room's live timeline if the command
    /// goes to a thread.
    async fn may_send_to_bot(
        &mut self,
        send: &BotCommandSend,
    ) -> Result<(SendPermit, Option<(Arc<Timeline>, u64)>), SendError> {
        let room = send.room;
        let mut main = None;
        if let Some(thread) = send.thread {
            if !send.confirmed {
                self.root_asked(room, thread).await?;
            }
            main = self.live_timeline(room);
        }
        let permit = self
            .send_checks
            .check(
                &self.client,
                &self.keys,
                send.send_as,
                room,
                LookupFor::of(send.thread.as_ref()),
                Some(send.target),
            )
            .await?;
        Ok((permit, main))
    }

    /// Sends the command of a button that was pressed (D921), as the core
    /// allows it for what the message and its room are now. It goes to
    /// `send.thread`, which every question before it is asked of too.
    async fn press_button(
        &mut self,
        send: &BotCommandSend,
        button: ButtonPress,
    ) -> Result<(), SendError> {
        let place = edits::Place {
            room: send.room,
            thread: button.shown_in,
            row: button.pressed.row,
        };
        let (permit, _) = self.may_send_to_bot(send).await?;
        self.permitted_room(&permit)?;
        // Read after the questions, which take a while: the message may have
        // been edited meanwhile (B1424).
        let (timeline, item) = self.message_at(send.room, place).await?;
        let ButtonPress { pressed, over, .. } = button;
        let changed = || SendError::ButtonOff(Why::Changed);
        let event = item.event_id().ok_or_else(changed)?.to_owned();
        let goes = match send.thread {
            None => None,
            Some(thread) => Some(self.threads.root_of(thread).ok_or(SendError::NotOpen)?.1),
        };
        let sdk_room = timeline.room();
        let own = sdk_room.own_user_id();
        let original = item.original_json().map(|raw| raw.json().get());
        let edit = item.latest_edit_json().map(|raw| raw.json().get());
        let now = Buttons::read(original, edit, own.as_str());
        let bots = self.keys.user(item.sender()) == send.bot;
        let stands = item.content().thread_root();
        if !bots || !pressed.is_for(&send.name, (&event, stands.as_deref()), goes.as_deref()) {
            return Err(changed());
        }
        let mark = pressed.mark(sdk_room.room_id().to_owned(), event.clone());
        // `ReadOnly::admit` refused the command where the setting is on or
        // cannot be read.
        let read_only = PrivacyRead::Value(false);
        let allowed = Allowed::in_room(sdk_room, send.hidden, read_only).await;
        let under_way = self.pressed.holds(&mark);
        let hidden = pressed
            .now(now.as_ref(), &send.arguments, allowed, under_way)
            .map_err(SendError::ButtonOff)?;
        let invocation = Invocation::of(&self.client, &self.keys, send, hidden)
            .await
            .ok_or(SendError::NotNamed)?;
        let invocation = invocation.of_button(pressed.said(&event), &event, goes.as_deref());
        let (content, kind) = invocation
            .into_raw()
            .map_err(|e| SendError::Queue(Box::new(e)))?;
        let queue = sdk_room.send_queue();
        let failed = |e| SendError::Queue(Box::new(matrix_sdk_ui::timeline::Error::from(e)));
        let (_, updates) = queue.subscribe().await.map_err(failed)?;
        let handle = queue.send_raw(content, kind).await.map_err(failed)?;
        self.pressed
            .follow(mark, sdk_room.clone(), handle, updates, over);
        if let Some(thread) = send.thread {
            self.threads.took_part(thread).await;
        }
        Ok(())
    }

    /// Queues a bot's command in the room `permit` names, under the send-as
    /// check's permit, taken by value (SA-7).
    async fn invoke(&self, permit: SendPermit, invocation: Invocation) -> Result<(), SendError> {
        let room = self.permitted_room(&permit)?;
        let open = self.timelines.get(&room).ok_or(SendError::NotOpen)?;
        let raw = invocation.into_raw();
        let (content, kind) = raw.map_err(|e| SendError::Queue(Box::new(e)))?;
        let queue = open.timeline.room().send_queue();
        let queued = queue.send_raw(content, kind).await;
        queued
            .map(|_handle| ())
            .map_err(|e| SendError::Queue(Box::new(e.into())))
    }

    /// Carries out a draft command, one at a time, so that the store holds
    /// what was given last.
    async fn draft_command(&mut self, command: DraftCommand) {
        match command {
            DraftCommand::Load { done } => {
                let _gone = done.send(self.drafts.load().await);
            }
            DraftCommand::Store { place, draft, done } => {
                // A row the homeserver does not have yet is not one a later
                // process could find.
                let mut whole = true;
                let draft = draft.map(|draft| {
                    let event = draft.answers.and_then(|answers| match answers {
                        Answers::Stored(reply) => Some(reply.event().to_owned()),
                        Answers::Row(row) => {
                            let event = match place.thread {
                                None => self.keys.event_of(place.room, row),
                                Some(_) => self.keys.threaded_event(place.room, row),
                            };
                            whole = event.is_some();
                            event
                        }
                    });
                    GivenDraft {
                        text: draft.text,
                        answers: event,
                        notify: draft.notify,
                    }
                });
                self.drafts.give(place, draft, whole, done);
                self.drafts.write_given().await;
            }
            // Commands are carried out one after another.
            DraftCommand::Settle { done } => {
                let _gone = done.send(true);
            }
            DraftCommand::FindReply { place, reply, done } => {
                let room = place.room;
                let open = match place.thread {
                    None => self.live_timeline(room),
                    Some(thread) => self.threads.open_timeline(room, thread),
                };
                let loaded = match open {
                    Some((timeline, generation)) => timeline
                        .items()
                        .await
                        .iter()
                        .find(|item| {
                            item.as_event().and_then(|e| e.event_id()) == Some(reply.event())
                        })
                        .map(|item| self.keys.row(room, generation, item)),
                    None => None,
                };
                let quotes = self.keys.quotes();
                let found = loaded.map(FoundReply::Row).or_else(|| {
                    quotes
                        .drafted(&self.keys, room, reply.event())
                        .map(FoundReply::Quote)
                });
                let _gone = done.send(found);
            }
        }
    }

    /// Checks and carries out a change of a message. The key pool's
    /// question comes before the send-as check, as in
    /// [`Self::check_and_act`] and for the same reason;
    /// [`Self::change_message`] asks it again under the permit. A row that
    /// is gone is left to the check and to `change_message` to refuse.
    async fn check_and_change(
        &mut self,
        send_as: SendAs,
        asked: Asked,
        target: Target,
        place: edits::Place,
        change: Change,
    ) -> Result<(), SendError> {
        if matches!(
            change,
            Change::Delete {
                confirmed: false,
                ..
            }
        ) && let Ok((_, item)) = self.message_at(place.room, place).await
            && self.pool_asks_deletion(&item)
        {
            return Err(SendError::NeedsConfirmation);
        }
        let permit = self
            .send_checks
            .check_for(
                asked,
                &self.client,
                &self.keys,
                send_as,
                place.room,
                Some(target),
            )
            .await?;
        self.change_message(permit, place, change).await
    }

    /// Whether deleting `item` asks the user first, because the key pool
    /// decrypted it (KS-24).
    fn pool_asks_deletion(&self, item: &EventTimelineItem) -> bool {
        let provenance = key_pool::provenance_of(
            self.seat.as_ref(),
            item.event_id(),
            item.content().is_unable_to_decrypt(),
        );
        let delete = kyubi_core::key_pool::RowAction::Delete;
        kyubi_core::key_pool::needs_confirmation(delete, provenance)
    }

    /// The places of the rows of `batch` that another account's keys
    /// decrypted without the user having been told so (KS-24): the row may
    /// have come from the pool while the question was open.
    async fn unasked_of(&self, batch: &deleting::Batch) -> Vec<usize> {
        let mut unasked = Vec::new();
        for (at, which) in batch.list.iter().enumerate() {
            if !which.is_untold() {
                continue;
            }
            let Some(event) = which.event(&self.keys) else {
                continue;
            };
            let item = match self.timelines.get(&which.room()) {
                Some(open) => open.timeline.item_by_event_id(&event).await,
                None => None,
            };
            // One that is not loaded is taken for one the account cannot
            // read: the pool then says whether it showed it.
            let undecryptable = item.is_none_or(|item| item.content().is_unable_to_decrypt());
            let provenance =
                key_pool::provenance_of(self.seat.as_ref(), Some(&event), undecryptable);
            let delete = kyubi_core::key_pool::RowAction::Delete;
            if kyubi_core::key_pool::needs_confirmation(delete, provenance) {
                unasked.push(at);
            }
        }
        unasked
    }

    /// The room's open timeline and the generation of its row keys.
    fn live_timeline(&self, room: RoomKey) -> Option<(Arc<Timeline>, u64)> {
        let open = self.timelines.get(&room)?;
        Some((Arc::clone(&open.timeline), open.generation))
    }

    /// The open timeline of `room` that `row` stands in, its own or that of
    /// a thread of it, and the generation of its row keys: for an act that
    /// is the same wherever the message is shown. No two timelines share a
    /// key. The room's own where no thread has the row.
    async fn timeline_with(&self, room: RoomKey, row: RowKey) -> Option<(Arc<Timeline>, u64)> {
        let thread = self.threads.timeline_with(room, row).await;
        thread.or_else(|| self.live_timeline(room))
    }

    /// The message at `place`, in the room or in its thread's timeline, and
    /// that timeline.
    async fn message_at(
        &self,
        room: RoomKey,
        place: edits::Place,
    ) -> Result<(Arc<Timeline>, EventTimelineItem), SendError> {
        let (timeline, generation) = match place.thread {
            None => self.live_timeline(room),
            Some(thread) => self.threads.open_timeline(room, thread),
        }
        .ok_or(SendError::NotOpen)?;
        let item = timeline
            .items()
            .await
            .iter()
            .find(|i| self.keys.row(room, generation, i) == place.row)
            .and_then(|i| i.as_event().cloned())
            .ok_or(SendError::NoSuchRow)?;
        Ok((timeline, item))
    }

    /// Edits or deletes the message at `place`, a row of a timeline of the
    /// room `permit` names, under the send-as check's permit, taken by value
    /// (SA-7). Deleting a row the key pool decrypted is refused without the
    /// user's confirmation (KS-24).
    async fn change_message(
        &self,
        permit: SendPermit,
        place: edits::Place,
        change: Change,
    ) -> Result<(), SendError> {
        let room = self.permitted_room(&permit)?;
        let sdk_room = || {
            let id = self.keys.room_id(room);
            id.and_then(|id| self.client.get_room(&id))
                .ok_or(SendError::NotOpen)
        };
        match change {
            Change::SendAgain { held } => {
                return self.held.send_again(room, &sdk_room()?, held).await;
            }
            Change::GiveUp { held } => {
                return self.held.give_up(room, &sdk_room()?, held).await;
            }
            Change::Edit { .. } | Change::Delete { .. } => {}
        }
        let (timeline, item) = self.message_at(room, place).await?;
        match change {
            Change::Edit { text, markdown } => {
                let target = LookupFor::of(place.thread.as_ref());
                let read = self
                    .send_checks
                    .markdown(&self.client, &self.keys, room, target)
                    .await?;
                if read != markdown {
                    return Err(SendError::MarkdownChanged);
                }
                let text = read_as(read, &self.client, &self.keys, &text).await?;
                edits::edit(&timeline, &item, text).await
            }
            Change::Delete {
                confirmed,
                unsent,
                reason,
            } => {
                if self.pool_asks_deletion(&item) && !confirmed {
                    return Err(SendError::NeedsConfirmation);
                }
                edits::delete(&timeline, &item, unsent, reason.as_deref()).await
            }
            // Answered above, since they are of no row.
            Change::SendAgain { .. } | Change::GiveUp { .. } => Err(SendError::NoSuchRow),
        }
    }
}

/// The one writer of an open timeline's rows: it converts the SDK's diffs,
/// keeps a mirror of the items and of the rows it sent, reports the rows the
/// account could not decrypt to the key pool's asker, and sends a row again
/// as a `Set` when the pool changes how it stands.
struct Forward {
    room: RoomKey,
    room_id: OwnedRoomId,
    /// The timeline's generation, which its rows' keys are made with.
    generation: u64,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    seat: Option<Seat>,
    /// The poll relations a poll row carries.
    polls: PollWatch,
    /// Each row's place in a thread, and the thread roots' facts.
    roots: Roots,
    /// The rows' readers (D185).
    read_by: ReadBy,
    /// Which rows are to everyone in the room (D506).
    mention_marks: MentionMarks,
    /// What the encrypted changes of the room say (D1098).
    sealed_changes: SealedChanges,
    /// Says who types in the room (D186).
    typists: Arc<Typists>,
    /// The room's pinned events, which mark their rows; kept up to date
    /// from the room's info.
    pinned: std::sync::Mutex<Vec<OwnedEventId>>,
    /// The room, to read its thread roots' facts.
    sdk_room: Room,
    /// Noted in when the first screen is filled again.
    loads: Loads,
    /// The timeline, to fill its first screen again after the SDK resets
    /// it. Weak, so a closed timeline is not kept alive by its own task.
    timeline: std::sync::Weak<Timeline>,
    /// The fills under way, which end with the timeline's task.
    fills: std::sync::Mutex<JoinSet<()>>,
    /// The rows converted since the last send that stand for an event an
    /// earlier row stood for, sent with the next batch.
    carried: std::sync::Mutex<Vec<(RowKey, RowKey)>>,
    /// Whether the account's turn to ask for the first screen has come
    /// (D333), as its [`OpenTimeline`] says.
    fetched: Arc<AtomicBool>,
    /// As in its [`OpenTimeline`].
    seeking: Seeking,
}

/// Lets one at a time load pages of a timeline until a message shows.
type Seeking = Arc<tokio::sync::Mutex<()>>;

/// How many events opening a timeline paginates back, to fill the first
/// screen; the same fill runs again after the SDK resets the list.
pub const FIRST_SCREEN: u16 = 30;

/// How long the command that opens a timeline waits for its first messages
/// (D1110).
const GOES_FIRST: Duration = Duration::from_secs(1);

/// Waits for `filled`, the first messages of a timeline just opened, for
/// [`GOES_FIRST`] at most. What a healthy server answers in that time is
/// there before the next command, and one that does not answer holds back
/// neither that nor a message the user sends (B1261).
pub(super) async fn goes_first(filled: oneshot::Receiver<()>) {
    let _in_time = tokio::time::timeout(GOES_FIRST, filled).await;
}

/// How long a loaded page may take to reach the timeline, which the SDK
/// brings it to on a task of its own.
const PAGE_SHOWS: Duration = Duration::from_millis(250);

/// Whether a message is among `items`, which hold day dividers too.
fn show_a_message<'i>(items: impl IntoIterator<Item = &'i Arc<TimelineItem>>) -> bool {
    items.into_iter().any(|item| item.as_event().is_some())
}

/// Loads further pages of `timeline` while it has no message to show and is
/// not at its start. A page may hold nothing but events the timeline leaves
/// out, such as the replies of a busy thread, and a panel without a row asks
/// for no older ones (TL-11), so it would wait until somebody wrote
/// something (B709). Ends when a page fails, or once the room is closed.
///
/// The SDK often clears the list of a room that is being opened, and then
/// the opening and the refill both come here. Each would take the other's
/// pages for none and ask for more than it takes (B1446), so the second
/// waits for the first and then finds a message, or goes on.
async fn fill_while_empty(
    room: RoomKey,
    timeline: std::sync::Weak<Timeline>,
    seeking: &tokio::sync::Mutex<()>,
) {
    let _alone = seeking.lock().await;
    while let Some(open) = timeline.upgrade() {
        let (items, mut changes) = open.subscribe().await;
        if show_a_message(&items) {
            return;
        }
        let _changed = tokio::time::timeout(PAGE_SHOWS, changes.next()).await;
        if show_a_message(&open.items().await) {
            return;
        }
        if !fill(room, &open).await {
            return;
        }
    }
}

/// Whether a batch of the SDK's diffs replaces the whole list. matrix-sdk
/// 0.20.0's event cache does this after a limited sync with a gap: it keeps
/// only the last chunk of the room (`shrink_to_last_reloaded_chunk` in
/// `event_cache/caches/room/state.rs`), and the live timeline then shows
/// only that chunk's events, possibly two rows, until something paginates
/// back (found 2026-12-04, when the polls T1a test lost its poll row).
///
/// A reader that fell behind is given the whole list again the same way, so
/// whether the account then asks for a page is another question, which the
/// core answers by the rows that are left (`asks_for_first_screen`, EF-12).
/// This is its `refills_first_screen` (EF-10), asked with each diff's kind.
pub fn resets_list<T: Clone>(diffs: &[VectorDiff<T>]) -> bool {
    let kinds: Vec<DiffKind> = diffs.iter().map(diff_kind).collect();
    refills_first_screen(&kinds)
}

/// The kind of a diff, as the core names it: the variant's own name.
pub fn diff_kind<T: Clone>(diff: &VectorDiff<T>) -> DiffKind {
    match diff {
        VectorDiff::Append { .. } => DiffKind::Append,
        VectorDiff::Clear => DiffKind::Clear,
        VectorDiff::PushFront { .. } => DiffKind::PushFront,
        VectorDiff::PushBack { .. } => DiffKind::PushBack,
        VectorDiff::PopFront => DiffKind::PopFront,
        VectorDiff::PopBack => DiffKind::PopBack,
        VectorDiff::Insert { .. } => DiffKind::Insert,
        VectorDiff::Set { .. } => DiffKind::Set,
        VectorDiff::Remove { .. } => DiffKind::Remove,
        VectorDiff::Truncate { .. } => DiffKind::Truncate,
        VectorDiff::Reset { .. } => DiffKind::Reset,
    }
}

/// Fills the first screen of `room`'s timeline from the event cache or the
/// homeserver. A failure is logged: the room then shows few messages or
/// none until the user scrolls. Whether the timeline has older ones left to
/// load.
async fn fill(room: RoomKey, timeline: &Timeline) -> bool {
    match timeline.paginate_backwards(FIRST_SCREEN).await {
        Ok(reached_start) => !reached_start,
        Err(error) => {
            fault::failed_in("timeline_fill", room.0, Fault::of(&error));
            false
        }
    }
}

/// The milliseconds since `began`, for the log.
fn millis(began: Instant) -> u64 {
    u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX)
}

impl Forward {
    /// Fills the first screen again, as opening the timeline did, on a task
    /// of its own so the rows keep flowing while it runs. Its rows arrive
    /// as ordinary diffs on the stream.
    fn refill(&self, rows: usize) {
        let Some(timeline) = self.timeline.upgrade() else {
            return;
        };
        let room = self.room;
        tracing::debug!(name: log_events::ACCOUNT_TIMELINE_REFILLED, room = room.0, rows);
        let mut fills = self
            .fills
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while fills.try_join_next().is_some() {}
        let load = self.loads.begin(WaitsFor::Messages, room);
        let seeking = Arc::clone(&self.seeking);
        fills.spawn(
            async move {
                let _load = load;
                if fill(room, &timeline).await {
                    let empty = Arc::downgrade(&timeline);
                    drop(timeline);
                    fill_while_empty(room, empty, &seeking).await;
                }
            }
            .in_current_span(),
        );
    }

    /// Asks for the first screen again where the core says so of a batch that
    /// left `rows` rows (EF-12). On a busy machine this task takes the
    /// batches in late, and a list given again may be the one of before the
    /// first page, so the answer has to stand for the rows that the
    /// timeline has by now as well.
    async fn refill_if_short(&self, batch: &[DiffKind], rows: usize) {
        let fetched = self.fetched.load(Ordering::Acquire);
        let screen = usize::from(FIRST_SCREEN);
        if !asks_for_first_screen(batch, rows, screen, fetched) {
            return;
        }
        let Some(timeline) = self.timeline.upgrade() else {
            return;
        };
        let now = timeline.items().await.len();
        if asks_for_first_screen(batch, now, screen, fetched) {
            self.refill(now);
        }
    }

    /// Converts an item with what the pool holds for it; whether the item
    /// is undecryptable is read from it now (KS-33).
    fn convert(&self, item: &Arc<TimelineItem>) -> TimelineRow {
        let pool = self
            .seat
            .as_ref()
            .and_then(|seat| seat.entry(item.as_event()?.event_id()?));
        let mut row = rows::row(&self.keys, self.room, self.generation, item, pool);
        self.sealed_changes.attach(item, &mut row);
        self.polls.attach(&self.room_id, item, &mut row);
        self.roots.attach(&self.room_id, item, &mut row);
        self.read_by.attach(item, &mut row);
        self.mention_marks.attach(item, &mut row);
        if let Some(id) = item.as_event().and_then(|e| e.event_id()) {
            if let Some(earlier) = self.keys.carry(self.room, id, row.key) {
                self.carried
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push((earlier, row.key));
            }
            row.pinned = self
                .pinned
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .any(|p| **p == *id);
        }
        row
    }

    /// Reads the thread roots' facts (every root's when `all`, else the
    /// new roots') and sends the rows whose facts changed.
    async fn refresh_roots(
        &self,
        mirror: &eyeball_im::Vector<Arc<TimelineItem>>,
        shown: &mut eyeball_im::Vector<TimelineRow>,
        all: bool,
    ) -> bool {
        if !self.roots.refresh(&self.sdk_room, mirror, all).await {
            return true;
        }
        self.send(self.reconvert(mirror, shown))
    }

    /// Reads the profiles of the rows' readers that are not known yet, and
    /// sends the rows they stand at.
    async fn name_readers(
        &self,
        mirror: &eyeball_im::Vector<Arc<TimelineItem>>,
        shown: &mut eyeball_im::Vector<TimelineRow>,
    ) -> bool {
        if !self.read_by.learn(&self.sdk_room, mirror).await {
            return true;
        }
        self.send(self.reconvert(mirror, shown))
    }

    /// Sends who types in the room, each as the account's store has them:
    /// nobody in a room the account left, which says no more who stops.
    async fn send_typing(&self, mut users: Vec<OwnedUserId>) -> bool {
        if self.sdk_room.state() != RoomState::Joined {
            users.clear();
        }
        let mut people = Vec::with_capacity(users.len());
        for user in &users {
            people.push(person_in(&self.sdk_room, &self.keys, user).await);
        }
        self.typists.say(people)
    }

    /// Tells the pool's asker how an event stands in the account's own
    /// client ([`Seat::report`]). The asker asks the core which
    /// undecryptable events the pool takes.
    fn report(&self, item: &Arc<TimelineItem>) {
        if let Some(seat) = &self.seat {
            seat.report(&self.room_id, item);
        }
    }

    /// Converts every item again and returns a `Set` for each row that
    /// changed: after the key pool or a poll's relations changed.
    fn reconvert(
        &self,
        mirror: &eyeball_im::Vector<Arc<TimelineItem>>,
        shown: &mut eyeball_im::Vector<TimelineRow>,
    ) -> Vec<VectorDiff<TimelineRow>> {
        let mut out = Vec::new();
        for (index, item) in mirror.iter().enumerate() {
            let row = self.convert(item);
            if shown.get(index) != Some(&row) {
                shown.set(index, row.clone());
                out.push(VectorDiff::Set { index, value: row });
            }
        }
        out
    }

    fn send(&self, diffs: Vec<VectorDiff<TimelineRow>>) -> bool {
        diffs.is_empty()
            || self
                .events
                .send(AccountEvent::Timeline {
                    room: self.room,
                    diffs,
                    carried: std::mem::take(
                        &mut *self
                            .carried
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner),
                    ),
                })
                .is_ok()
    }

    async fn run(
        self,
        items: eyeball_im::Vector<Arc<TimelineItem>>,
        stream: impl futures_util::Stream<Item = Vec<VectorDiff<Arc<TimelineItem>>>>,
        mut resends: mpsc::UnboundedReceiver<()>,
    ) {
        // Subscribed before the first item is reported: a request to
        // report again sent after that report and before a later
        // subscription would be lost, and a change to what the pool holds
        // sent after a row is converted would leave it stale.
        let mut changes = self.seat.as_ref().map(Seat::changes);
        let mut reports = self.seat.as_ref().map(Seat::reports);
        // And a change to a message that a row answers (D690).
        let mut quotes = Some(self.keys.quotes().changes());
        // So is a change to the members, before any reader's profile is
        // read.
        let mut members = Some(MemberChanges::of(&self.sdk_room));
        // And the keys, before any encrypted change is opened.
        let mut new_keys = NewKeys::of(&self.keys);
        let mut turns_on = TurnsOn::of(&self.keys, &self.room_id);
        // Who types, which the server says anew at each change; the handler
        // goes with the guard when this task ends.
        let (_typing_guard, typing) = self.sdk_room.subscribe_to_typing_notifications();
        let mut typing = Some(typing);
        // And what the account may redact, which the power levels say.
        let mut rights = RightsWatch::new(self.sdk_room.clone(), self.room, self.events.clone());
        let mut mirror = items;
        self.mention_marks
            .learn(&self.sdk_room, mirror.iter())
            .await;
        self.sealed_changes
            .learn(&self.sdk_room, mirror.iter())
            .await;
        let mut shown: eyeball_im::Vector<TimelineRow> =
            mirror.iter().map(|i| self.convert(i)).collect();
        for item in &mirror {
            self.report(item);
        }
        if !self.send(vec![VectorDiff::Reset {
            values: shown.clone(),
        }]) {
            return;
        }
        if !self.refresh_roots(&mirror, &mut shown, false).await
            || !self.name_readers(&mirror, &mut shown).await
            || !rights.say().await
        {
            return;
        }
        let mut poll_changes = self.polls.changes();
        let mut pinned = Some(Box::pin(self.sdk_room.pinned_event_ids_stream()));
        // A thread root's facts move with the room's event cache (a new
        // reply, a threaded receipt) and its read receipts, as the thread
        // list's do; they are read only where the timeline hides replies.
        let client = self.sdk_room.client();
        let mut generic = self
            .roots
            .reads_facts()
            .then(|| client.event_cache())
            .flatten()
            .map(matrix_sdk::event_cache::EventCache::subscribe_to_room_generic_updates);
        let mut info = self
            .roots
            .reads_facts()
            .then(|| self.sdk_room.subscribe_info());
        // Whether the account is still in the room.
        let mut membership = Some(self.sdk_room.subscribe_info().map(|info| info.state()));
        let mut stream = std::pin::pin!(stream);
        loop {
            tokio::select! {
                diffs = stream.next() => {
                    let Some(diffs) = diffs else { break };
                    let kinds: Vec<DiffKind> = diffs.iter().map(diff_kind).collect();
                    let items = || diffs.iter().flat_map(|diff| diff_values(diff));
                    self.mention_marks.learn(&self.sdk_room, items()).await;
                    self.sealed_changes.learn(&self.sdk_room, items()).await;
                    let mut out = Vec::with_capacity(diffs.len());
                    for diff in diffs {
                        for item in diff_values(&diff) {
                            self.report(item);
                        }
                        let rows = diff.clone().map(|item| self.convert(&item));
                        diff.apply(&mut mirror);
                        rows.clone().apply(&mut shown);
                        out.push(rows);
                    }
                    if !self.send(out) {
                        break;
                    }
                    self.refill_if_short(&kinds, mirror.len()).await;
                    if !self.refresh_roots(&mirror, &mut shown, false).await
                        || !self.name_readers(&mirror, &mut shown).await
                    {
                        break;
                    }
                }
                changed = next_members(&mut members) => {
                    let Some(changed) = changed else {
                        members = None;
                        continue;
                    };
                    if self.read_by.relearn(&self.sdk_room, &mirror, &changed).await
                        && !self.send(self.reconvert(&mirror, &mut shown))
                    {
                        break;
                    }
                }
                () = turns_on.came(&self.room_id) => {
                    if !self.send(self.reconvert(&mirror, &mut shown)) {
                        break;
                    }
                }
                () = new_keys.came(&self.room_id) => {
                    if self.sealed_changes.learn_again(&self.sdk_room, mirror.iter()).await
                        && !self.send(self.reconvert(&mirror, &mut shown))
                    {
                        break;
                    }
                }
                () = rights.changed() => {
                    if !rights.say().await {
                        break;
                    }
                }
                users = next_typing(&mut typing) => {
                    match users {
                        Ok(users) => {
                            if !self.send_typing(users).await {
                                break;
                            }
                        }
                        // The lists lost are older than the next one kept.
                        Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(broadcast::error::RecvError::Closed) => typing = None,
                    }
                }
                update = next_generic(&mut generic) => {
                    match update {
                        Some(room) if room == self.room_id => {
                            if !self.refresh_roots(&mirror, &mut shown, true).await {
                                break;
                            }
                        }
                        Some(_) => {}
                        None => generic = None,
                    }
                }
                changed = next_info(&mut info) => {
                    if changed.is_none() {
                        info = None;
                    } else if !self.refresh_roots(&mirror, &mut shown, true).await {
                        break;
                    }
                }
                state = next_info(&mut membership) => {
                    match state {
                        Some(RoomState::Joined) => {}
                        Some(_) => {
                            if !self.send_typing(Vec::new()).await {
                                break;
                            }
                        }
                        None => membership = None,
                    }
                }
                change = next_change(&mut changes) => {
                    match change {
                        Ok(room) if room != self.room_id => continue,
                        // A lagged signal lost changes: every row is checked.
                        Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(broadcast::error::RecvError::Closed) => {
                            changes = None;
                            continue;
                        }
                    }
                    if !self.send(self.reconvert(&mirror, &mut shown)) {
                        break;
                    }
                }
                again = key_pool::report_again(&mut reports) => {
                    // The account's own client may be read again (KS-45):
                    // every item is reported afresh.
                    if again {
                        for item in &mirror {
                            self.report(item);
                        }
                    }
                }
                changed = quoted_in(&mut quotes, &self.room_id) => {
                    if changed && !self.send(self.reconvert(&mirror, &mut shown)) {
                        break;
                    }
                }
                change = poll_changes.recv() => {
                    match change {
                        Ok(room) if room != self.room_id => continue,
                        // A lagged signal lost changes: every row is checked.
                        Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                        // The sender lives as long as this task.
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                    if !self.send(self.reconvert(&mirror, &mut shown)) {
                        break;
                    }
                }
                resend = resends.recv() => {
                    if resend.is_none()
                        || !self.send(vec![VectorDiff::Reset { values: shown.clone() }])
                    {
                        break;
                    }
                }
                ids = next_info(&mut pinned) => {
                    let Some(ids) = ids else {
                        pinned = None;
                        continue;
                    };
                    let changed = {
                        let mut held = self
                            .pinned
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let changed = *held != ids;
                        *held = ids;
                        changed
                    };
                    if changed && !self.send(self.reconvert(&mirror, &mut shown)) {
                        break;
                    }
                }
            }
        }
    }
}

/// The items a diff brings in.
pub(super) fn diff_values(diff: &VectorDiff<Arc<TimelineItem>>) -> Vec<&Arc<TimelineItem>> {
    match diff {
        VectorDiff::Append { values } | VectorDiff::Reset { values } => values.iter().collect(),
        VectorDiff::PushFront { value }
        | VectorDiff::PushBack { value }
        | VectorDiff::Insert { value, .. }
        | VectorDiff::Set { value, .. } => vec![value],
        VectorDiff::Clear
        | VectorDiff::PopFront
        | VectorDiff::PopBack
        | VectorDiff::Remove { .. }
        | VectorDiff::Truncate { .. } => Vec::new(),
    }
}

/// The next room-info update, while the forwarder watches one; `None` once
/// the stream ended, and never without one.
async fn next_info<S: futures_util::Stream + Unpin>(info: &mut Option<S>) -> Option<S::Item> {
    match info {
        Some(stream) => stream.next().await,
        None => std::future::pending().await,
    }
}

/// The next list of the people typing; without a receiver, never.
async fn next_typing(
    typing: &mut Option<broadcast::Receiver<Vec<OwnedUserId>>>,
) -> Result<Vec<OwnedUserId>, broadcast::error::RecvError> {
    match typing {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

/// The next change signal from the key pool or the poll store; without a
/// receiver, never.
pub(super) async fn next_change(
    changes: &mut Option<broadcast::Receiver<OwnedRoomId>>,
) -> Result<OwnedRoomId, broadcast::error::RecvError> {
    match changes {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

/// Whether the next change of a message that some row answers was in
/// `room`, or changes were missed; without a receiver, never.
pub(super) async fn quoted_in(
    changes: &mut Option<broadcast::Receiver<OwnedRoomId>>,
    room: &RoomId,
) -> bool {
    match next_change(changes).await {
        Ok(changed) => changed == room,
        Err(broadcast::error::RecvError::Lagged(_)) => true,
        Err(broadcast::error::RecvError::Closed) => {
            *changes = None;
            false
        }
    }
}

/// What a [`Command::SendText`] is answered with.
pub type SendOutcome = Result<(), SendError>;

/// The channel a [`Command::SendText`] is answered on, so a caller needs no
/// tokio of its own to make one.
pub fn send_reply() -> (oneshot::Sender<SendOutcome>, oneshot::Receiver<SendOutcome>) {
    oneshot::channel()
}
