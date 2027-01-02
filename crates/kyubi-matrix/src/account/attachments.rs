// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Attachments: the processing step before the review panel, and the one
//! upload path, which takes the core's `AttachmentPermit` by value
//! ([verification.md §17](../../../docs/verification.md#17-attachment-decisions),
//! AT-6 and AT-7;
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#metadata-in-content)).
//!
//! An attachment goes out in two commands. `PrepareAttachment` reads the
//! room's attachment settings (`privacy.attachments.strip`,
//! `.original_quality`, `.filename_mode`, `.unstrippable`, `.review`,
//! `.max_dimension` and `.jpeg_quality`, `room_attachments`), runs `kyubi-media`'s processing step under them
//! on the bytes the user gave, on a
//! blocking thread, keeps the [`Prepared`] item under its handle together
//! with the room and the original name, and answers with a [`Review`]: what
//! the review panel shows. `SendAttachment` names the handle, the caption,
//! the way the file is to be named, and the findings the user confirmed,
//! beside the message it answers or the thread it goes to (B1060). The actor
//! asks the send-as check for the room, reads
//! `privacy.attachments.unstrippable`, and asks the core's
//! `attachment_permit` over the kept item's inventory. Only that permit,
//! with the send-as permit and the item itself, reaches [`upload`], which
//! with `upload_own`, for the picture the account is shown with in a room
//! (D469), is the only code in kyubi that calls one of the SDK's upload or
//! attachment methods (clippy's `disallowed-methods` and `kyubi-e2e`'s
//! inventory test hold that).
//!
//! An item can also go to several rooms, of this account and others
//! ([D232](../../../docs/architecture.md#decision-records)): the [`Review`]
//! gives a [`Reviewed`] of it, which each account's actor sends from under a
//! permit of its own (`super::broadcast`). The processing step ran once,
//! under the settings of the room the file was attached in; each target's
//! own `privacy.attachments.unstrippable` still decides over what was found.
//!
//! [`upload`] takes the event's name, `body` and `filename` from the permit
//! alone, which the core computed itself (AT-4, AT-7): matrix-sdk 0.20.0's
//! `make_media_type` writes the caption as `body` and the file name as
//! `filename` when a caption is given, and the file name as `body` and no
//! `filename` otherwise, so the name goes in as the file name and the
//! permit's `body` as a caption exactly when the permit has a `filename`.
//! It takes the bytes, never a path. The MIME
//! type is the sniffed type's (`kyubi_media::mime_type`), and the size and,
//! for a picture, the width and height in `info` are measured from the bytes
//! that are uploaded
//! ([D290](../../../docs/architecture.md#decision-records)). An SVG that is
//! sent as one has a small picture beside it, and its size is the one it gives
//! itself (D1375).
//!
//! A failed re-parse gets no permit, whatever was confirmed (AT-6, as the
//! owner decided it,
//! [Q141](../../../docs/open-questions.md#for-the-user)): the review
//! panel offers no confirmation for such an item, and nothing is sent.
//!
//! The bytes, the original name and the caption are never logged, and the
//! `Debug` output of the commands that carry them shows their sizes only.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::attachment::{
    AttachmentPermit, Finding, NameMode, NameSources, Naming, NotClean, Sniffed, Unstrippable,
    Upload, UploadDest, attachment_permit, naming, outbound_name, svg_picture_side,
};
use kyubi_core::decoding::MOST_LONGER_SIDE;
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::media_limits::MediaLimits;
use kyubi_core::send::SendPermit;
use kyubi_decoder::{Kind, NotDecoded};
pub use kyubi_media::{Done, MediaError};
use kyubi_media::{ImageFormat, Pixels, Prepared, Settings};
use matrix_sdk::attachment::{
    AttachmentConfig, AttachmentInfo, BaseAudioInfo, BaseFileInfo, BaseImageInfo, BaseVideoInfo,
    Thumbnail,
};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::room::reply::{Reply, ReplyError};
use matrix_sdk::ruma::events::Mentions;
use matrix_sdk::ruma::events::room::message::{
    Relation, RoomMessageEventContent, RoomMessageEventContentWithoutRelation,
    TextMessageEventContent,
};
use matrix_sdk::ruma::{OwnedEventId, OwnedMxcUri, UInt};
use matrix_sdk::send_queue::SendHandle;
use matrix_sdk::{Client, Room};
use matrix_sdk_ui::timeline::Error;
use sha2::{Digest as _, Sha256};
use tokio::sync::Semaphore;

use super::actor::SendError;
use super::long_messages::{self, TooLarge};
use super::moderation::{Failure, Sent, Tries};
use super::pictures::Pictures;
use super::previews::PreviewPixels;
use super::room_settings::{self, LookupFor, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use super::same_file::SameFile;
use crate::storage::AcctId;
use crate::storage::keys::random_seed;

/// A file as the user gave it: its bytes and the name it had on disk.
pub struct Attachment {
    /// The bytes.
    pub bytes: Vec<u8>,
    /// The original name, which is sent only when the user keeps it.
    pub name: String,
}

impl std::fmt::Debug for Attachment {
    /// The sizes, never the bytes or the name.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Attachment")
            .field("len", &self.bytes.len())
            .field("name_chars", &self.name.chars().count())
            .finish()
    }
}

/// What the user chose for a prepared item in the review panel.
#[derive(Clone)]
pub struct AttachmentSend {
    /// The prepared item's handle, from its [`Review`].
    pub item: u64,
    /// The caption, if the user wrote one.
    pub caption: Option<String>,
    /// The way the file is named, as the user chose or the room says.
    pub name: NameMode,
    /// The findings the user confirmed, by ID.
    pub confirmed: Vec<u64>,
}

impl std::fmt::Debug for AttachmentSend {
    /// Everything but the caption's text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttachmentSend")
            .field("item", &self.item)
            .field("caption", &self.caption.is_some())
            .field("name", &self.name)
            .field("confirmed", &self.confirmed.len())
            .finish()
    }
}

/// What the review panel shows of a prepared item.
#[derive(Clone)]
pub struct Review {
    /// The handle a send names.
    pub item: u64,
    /// The type of the bytes to upload: sniffed from the file, or the one a
    /// re-encode wrote.
    pub sniffed: Sniffed,
    /// What the processing step did.
    pub done: Done,
    /// What the parse of the bytes to upload found.
    pub findings: Vec<Finding>,
    /// Whether that parse succeeded.
    pub parse_ok: bool,
    /// The size of the bytes to upload.
    pub len: usize,
    /// The width and height the upload declares, of a picture.
    pub dimensions: Option<(u32, u32)>,
    /// Whether the picture to upload has more than one frame.
    pub animated: bool,
    /// A small picture of the bytes to upload, when kyubi decodes them: of
    /// an animation, one still picture.
    pub picture: Option<Arc<PreviewPixels>>,
    /// What an SVG is sent as; none of any other file.
    pub svg: Option<SvgReview>,
    /// The MIME type the upload declares.
    pub mime_type: &'static str,
    /// Whether original quality was asked for: the panel's toggle, or the
    /// room's `privacy.attachments.original_quality` before the user
    /// touched it.
    pub original_quality: bool,
    /// The room's attachment settings, read for this run: the panel starts
    /// its choice of a name from `filename_mode`.
    pub room: RoomAttachments,
    /// The random bytes drawn for this upload, which its permit takes too;
    /// `None` when the system gave none.
    pub drawn: Option<Drawn>,
    /// The item itself, for sending it to several rooms.
    pub reviewed: Reviewed,
}

/// How an SVG the user attached is sent (D1375).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SvgReview {
    /// What goes.
    pub goes: SvgGoes,
    /// Whether some of its text may not be drawn.
    pub missing_text: bool,
}

/// What of an SVG is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvgGoes {
    /// A picture of it.
    Picture,
    /// The SVG, with a small picture beside it.
    Itself,
    /// The SVG as a file: no picture could be made of it.
    File,
}

impl Review {
    /// The name the item is sent under when it is named `mode`'s way: the
    /// core's answer from what the permit takes (AT-7). `None` when that way
    /// has no bytes, and then nothing can be sent under it.
    #[must_use]
    pub fn sent_name(&self, mode: NameMode) -> Option<String> {
        let naming = self.reviewed.naming(mode, self.drawn)?;
        Some(outbound_name(naming, self.sniffed))
    }

    /// Whether what is sent is the file as the user gave it, byte for byte,
    /// so that its hash is that of the user's own file (Q871).
    #[must_use]
    pub fn unchanged(&self) -> bool {
        self.reviewed.0.unchanged
    }
}

impl std::fmt::Debug for Review {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Review")
            .field("item", &self.item)
            .field("done", &self.done)
            .field("findings", &self.findings.len())
            .field("parse_ok", &self.parse_ok)
            .field("len", &self.len)
            .field("dimensions", &self.dimensions)
            .field("mime_type", &self.mime_type)
            .field("original_quality", &self.original_quality)
            .field("room", &self.room)
            .finish_non_exhaustive()
    }
}

/// Why an attachment could not be prepared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PrepareError {
    /// The processing step could not do what the core's action answered.
    #[error("the attachment could not be processed: {0}")]
    Media(#[from] MediaError),
    /// The room's attachment settings (`privacy.attachments.*`) could not be
    /// read.
    #[error("the room's attachment settings could not be read")]
    SettingUnread,
    /// The account's network policy is not known to the actor yet.
    #[error("the account's network policy is not known yet")]
    NoPolicy,
    /// No decoding process could be asked to draw an SVG, which passes.
    #[error("the SVG could not be drawn just now: try again, or start Kyubi again")]
    NotDrawnNow,
    /// The processing thread stopped.
    #[error("the processing step stopped")]
    Stopped,
    /// The actor has stopped.
    #[error("the account is not connected")]
    Gone,
    /// The file to make a new copy of does not have the hash its event gives
    /// (D1372).
    #[error("it is not the file that was sent. It was changed on a server or on the way")]
    Altered,
}

/// Why the core issued no permit (`NotClean`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotSent {
    /// What the file holds is not known: the re-parse failed, or it is a video
    /// for which nothing was listed (AT-30). No confirmation gets a permit
    /// (Q141, Q295).
    #[error("the file could not be checked, so nothing is sent")]
    ParseFailed,
    /// Something was found and `privacy.attachments.unstrippable` refuses.
    #[error("metadata was found and privacy.attachments.unstrippable is refuse")]
    Refused,
    /// A finding was not confirmed.
    #[error("not every finding was confirmed")]
    Unconfirmed,
    /// The file was to get a random name and the system gave no random
    /// bytes.
    #[error("the system gave no random bytes to name the file with")]
    NoName,
}

impl From<NotClean> for NotSent {
    fn from(reason: NotClean) -> Self {
        match reason {
            NotClean::ParseFailed => Self::ParseFailed,
            NotClean::Refused => Self::Refused,
            NotClean::Unconfirmed { .. } => Self::Unconfirmed,
        }
    }
}

/// Random bytes a file is named by: drawn anew for each upload, since two
/// uploads under one name could be told to be of one file (D583).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Drawn([u8; 8]);

impl std::fmt::Debug for Drawn {
    /// Without the bytes, which are the name.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Drawn").finish_non_exhaustive()
    }
}

impl Drawn {
    /// Bytes from the operating system's random number generator, or `None`
    /// when it gives none.
    #[must_use]
    pub fn draw() -> Option<Self> {
        random_seed().ok().map(|bytes| Self(bytes.to_le_bytes()))
    }

    /// The bytes, for the core's answer to what a file is named by.
    pub(super) const fn bytes(self) -> [u8; 8] {
        self.0
    }
}

/// The SHA-256 of `bytes`.
pub(super) fn hash_of(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// A processed item, with the names it can be sent under. It shows neither
/// its bytes nor a name, and is no permit: each upload of it needs one of
/// its own.
#[derive(Clone)]
pub struct Reviewed(Arc<Kept>);

struct Kept {
    /// The original name as the permit takes it: that of a re-encoded
    /// picture says the format that is sent (`Prepared::kept_name`).
    name: String,
    /// The SHA-256 of the bytes that are uploaded, before the SDK encrypts
    /// them.
    hash: [u8; 32],
    /// Whether those are the bytes the user gave.
    unchanged: bool,
    prepared: Prepared,
}

impl std::fmt::Debug for Reviewed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Reviewed").field(&self.0.prepared).finish()
    }
}

impl Reviewed {
    /// `prepared`, which only the processing step makes, with the name of the
    /// file it was made from and the SHA-256 of that file. Reads all of
    /// `prepared`'s bytes.
    #[must_use]
    pub fn new(name: &str, given: [u8; 32], prepared: Prepared) -> Self {
        let hash = hash_of(prepared.bytes());
        Self(Arc::new(Kept {
            name: prepared.kept_name(name),
            hash,
            unchanged: hash == given,
            prepared,
        }))
    }

    /// The item to upload.
    #[must_use]
    pub fn item(&self) -> &Prepared {
        &self.0.prepared
    }

    /// The core's answer to what the item is named by, `mode`'s way.
    fn naming(&self, mode: NameMode, drawn: Option<Drawn>) -> Option<Naming<'_>> {
        naming(
            mode,
            NameSources {
                drawn: drawn.map(Drawn::bytes),
                hash: Some(self.0.hash),
                original: &self.0.name,
            },
        )
    }

    /// The core's permit to send the item from `acct` to `room`, under
    /// `policy`, the room's `privacy.attachments.unstrippable`. `drawn` is
    /// this upload's own.
    pub(super) fn permit(
        &self,
        (acct, room): (AcctId, RoomKey),
        caption: Option<&str>,
        (mode, drawn): (NameMode, Option<Drawn>),
        confirmed: &[u64],
        policy: Unstrippable,
    ) -> Result<AttachmentPermit, SendError> {
        let naming = self
            .naming(mode, drawn)
            .ok_or(SendError::NotSent(NotSent::NoName))?;
        let item = self.item();
        let upload = Upload {
            acct: core_acct(acct),
            dest: UploadDest::Room(room.0),
            item: item.item(),
            sniffed: item.sniffed(),
            caption,
            naming,
        };
        attachment_permit(&upload, item.inventory(), confirmed, policy)
            .map_err(|reason| SendError::NotSent(reason.into()))
    }
}

/// What the review of a file was of: a new copy to upload, or the file of a
/// received message as it is (D1372). Neither is a permit.
#[derive(Clone, Debug)]
pub enum Item {
    /// What the processing step made.
    Made(Reviewed),
    /// A received file, which is not fetched or uploaded.
    Same(SameFile),
}

impl Item {
    /// The handle a send names it by.
    fn handle(&self) -> u64 {
        match self {
            Self::Made(item) => item.item().item(),
            Self::Same(file) => file.item(),
        }
    }
}

impl From<Reviewed> for Item {
    fn from(item: Reviewed) -> Self {
        Self::Made(item)
    }
}

impl From<SameFile> for Item {
    fn from(file: SameFile) -> Self {
        Self::Same(file)
    }
}

/// A reviewed file as the user sends it to several rooms.
#[derive(Clone, Debug)]
pub struct ReviewedFile {
    /// The item.
    pub item: Item,
    /// The way the file is named. Each room's upload draws its own random
    /// bytes.
    pub name: NameMode,
    /// The findings the user confirmed, by ID.
    pub confirmed: Vec<u64>,
}

/// One prepared item, kept until it is sent or discarded.
struct Held {
    room: RoomKey,
    /// What the review panel showed a random name of.
    drawn: Option<Drawn>,
    item: Item,
}

/// The actor's prepared items, by handle. Shared with the processing
/// tasks, which add to it; the lock is held only to insert, look up or
/// take an item.
#[derive(Clone, Default)]
pub(super) struct Items(Arc<Mutex<HashMap<u64, Held>>>);

impl Items {
    /// Keeps `item` for `room` under its handle.
    pub(super) fn keep(&self, room: RoomKey, drawn: Option<Drawn>, item: Item) {
        let mut items = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        items.insert(item.handle(), Held { room, drawn, item });
    }

    /// The processed item with this handle, while it is kept.
    pub(super) fn reviewed(&self, item: u64) -> Option<Reviewed> {
        let items = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match &items.get(&item)?.item {
            Item::Made(item) => Some(item.clone()),
            Item::Same(_) => None,
        }
    }

    /// The received file `item` names, if it is one that is kept for a send
    /// to `room` as it is, and what its review showed a random name of.
    pub(super) fn same(&self, room: RoomKey, item: u64) -> Option<(SameFile, Option<Drawn>)> {
        let items = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let held = items.get(&item).filter(|held| held.room == room)?;
        match &held.item {
            Item::Same(file) => Some((file.clone(), held.drawn)),
            Item::Made(_) => None,
        }
    }

    /// Forgets an item.
    pub(super) fn discard(&self, item: u64) {
        let mut items = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        items.remove(&item);
    }

    /// The core's permit for the processed item `send` names in `room`, under
    /// `policy`, and the item. The item is kept, so that the user can confirm,
    /// shorten the caption or try again: once it is queued, the caller
    /// discards it.
    pub(super) fn permit(
        &self,
        acct: AcctId,
        room: RoomKey,
        send: &AttachmentSend,
        policy: Unstrippable,
    ) -> Result<(AttachmentPermit, Reviewed), SendError> {
        let items = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let held = items
            .get(&send.item)
            .filter(|held| held.room == room)
            .ok_or(SendError::NoSuchAttachment)?;
        let Item::Made(item) = &held.item else {
            return Err(SendError::NoSuchAttachment);
        };
        let permit = item.permit(
            (acct, room),
            send.caption.as_deref(),
            (send.name, held.drawn),
            &send.confirmed,
            policy,
        )?;
        Ok((permit, item.clone()))
    }
}

/// The core's number for an `acct-id`, as the send-as check converts it.
fn core_acct(acct: AcctId) -> kyubi_core::key_pool::AcctId {
    kyubi_core::key_pool::AcctId::new(acct.as_u128())
}

/// `privacy.attachments.strip`: whether metadata is removed.
pub const STRIP: &str = "privacy.attachments.strip";
/// `privacy.attachments.original_quality`: whether an image keeps its
/// encoding.
pub const ORIGINAL_QUALITY: &str = "privacy.attachments.original_quality";
/// `privacy.attachments.filename_mode`: how a sent file is named (D583).
pub const FILENAME_MODE: &str = "privacy.attachments.filename_mode";
/// The setting that says what happens to an item that is not clean.
pub const UNSTRIPPABLE: &str = "privacy.attachments.unstrippable";
/// `privacy.attachments.review`: when the review panel appears.
pub const REVIEW: &str = "privacy.attachments.review";
/// `writing.images.max_dimension`: the longest edge of a re-encoded
/// picture.
pub const MAX_DIMENSION: &str = "writing.images.max_dimension";
/// `writing.images.jpeg_quality`: the quality a JPEG is written at.
pub const JPEG_QUALITY: &str = "writing.images.jpeg_quality";

/// The keys [`room_attachments`] reads, in the order of its conversion.
const KEYS: [&str; 7] = [
    STRIP,
    ORIGINAL_QUALITY,
    FILENAME_MODE,
    UNSTRIPPABLE,
    REVIEW,
    MAX_DIMENSION,
    JPEG_QUALITY,
];

/// The longest edge a re-encode may be asked for, in pixels: the setting's
/// own bound, and the largest side `kyubi-media` decodes.
const LARGEST_DIMENSION: u32 = 16_384;

/// The side of the picture the review panel shows, in pixels: what it is
/// drawn at on a display scaled to 300 %.
const PICTURE_SIDE: u32 = 640;

/// When the review panel appears, as `privacy.attachments.review` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewWhen {
    /// For every attachment.
    Always,
    /// Only for one in which something was found that could not be removed.
    WhenUnclean,
}

/// The attachment settings as resolved for one room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomAttachments {
    /// `privacy.attachments.strip`.
    pub strip: bool,
    /// `privacy.attachments.original_quality`.
    pub original_quality: bool,
    /// `privacy.attachments.filename_mode`.
    pub filename_mode: NameMode,
    /// `privacy.attachments.unstrippable`.
    pub unstrippable: Unstrippable,
    /// `privacy.attachments.review`.
    pub review: ReviewWhen,
    /// `writing.images.max_dimension`, 1 to 16,384.
    pub max_dimension: u32,
    /// `writing.images.jpeg_quality`, 1 to 100.
    pub jpeg_quality: u8,
}

impl RoomAttachments {
    /// The registered defaults (configuration.md): the strip on, original
    /// quality off, neutral names, `ask`, the review for every file, and
    /// pictures of at most 2048 pixels a side at quality 85.
    pub const DEFAULTS: Self = Self {
        strip: true,
        original_quality: false,
        filename_mode: NameMode::Neutral,
        unstrippable: Unstrippable::Ask,
        review: ReviewWhen::Always,
        max_dimension: 2048,
        jpeg_quality: 85,
    };

    /// Converts the resolved values of `KEYS`, in that order; `None` when
    /// any is missing or not a value its setting takes.
    #[must_use]
    pub fn from_values(values: &[Option<serde_json::Value>]) -> Option<Self> {
        let [
            strip,
            original_quality,
            filename_mode,
            unstrippable,
            review,
            max_dimension,
            jpeg_quality,
        ] = values
        else {
            return None;
        };
        let flag = |value: &Option<serde_json::Value>| value.as_ref()?.as_bool();
        let word = |value: &Option<serde_json::Value>| {
            value
                .as_ref()
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        let number = |value: &Option<serde_json::Value>| {
            value.as_ref()?.as_u64().and_then(|n| u32::try_from(n).ok())
        };
        Some(Self {
            strip: flag(strip)?,
            original_quality: flag(original_quality)?,
            filename_mode: match word(filename_mode)?.as_str() {
                "neutral" => NameMode::Neutral,
                "random" => NameMode::Random,
                "hash" => NameMode::Hash,
                "original" => NameMode::Original,
                _ => return None,
            },
            unstrippable: match word(unstrippable)?.as_str() {
                "ask" => Unstrippable::Ask,
                "refuse" => Unstrippable::Refuse,
                _ => return None,
            },
            review: match word(review)?.as_str() {
                "always" => ReviewWhen::Always,
                "when-unclean" => ReviewWhen::WhenUnclean,
                _ => return None,
            },
            max_dimension: number(max_dimension)
                .filter(|side| (1..=LARGEST_DIMENSION).contains(side))?,
            jpeg_quality: number(jpeg_quality)
                .and_then(|quality| u8::try_from(quality).ok())
                .filter(|quality| (1..=100).contains(quality))?,
        })
    }
}

/// Reads the attachment settings for `room`, or for a thread of it, through
/// the room-scope lookups of D54, in one lookup. An actor started without a lookup route takes the
/// registered defaults, as the send-as check takes `writing.composer.confirm_send`'s;
/// `None` when the room is unknown or any value could not be read, and then
/// nothing is prepared or sent.
pub(super) async fn room_attachments(
    client: &Client,
    keys: &Keys,
    lookups: Option<&RoomSettingsLookups>,
    acct: AcctId,
    room: RoomKey,
    target: LookupFor,
) -> Option<RoomAttachments> {
    let sdk_room = keys.room_id(room).and_then(|id| client.get_room(&id))?;
    let Some(lookups) = lookups else {
        return Some(RoomAttachments::DEFAULTS);
    };
    let inputs = room_settings::read_inputs_for(client, &sdk_room, target).await;
    let asked: Vec<String> = KEYS.iter().map(|key| (*key).to_owned()).collect();
    let values = lookups.ask(&acct.to_string(), &inputs, &asked).await?;
    RoomAttachments::from_values(&values)
}

/// The settings the processing step takes beside an item: the room's, with
/// original quality as the review panel's toggle says or, before the user
/// touched it, as the room's setting says. The account's network policy
/// decides nothing here since D855, whose steps need no program that could
/// reach a network; TODO.md, "Take the policy out of the steps for a file".
#[must_use]
pub fn settings(
    room: RoomAttachments,
    original_quality: Option<bool>,
    _policy: NetworkPolicy,
) -> Settings {
    Settings {
        strip: room.strip,
        original_quality: original_quality.unwrap_or(room.original_quality),
        unstrippable: room.unstrippable,
        max_dimension: room.max_dimension,
        jpeg_quality: room.jpeg_quality,
    }
}

/// One processing step runs at a time in the process: the largest picture
/// takes over a gigabyte while it is decoded and converted, and several at
/// once could take the machine's memory.
static STEP: Semaphore = Semaphore::const_new(1);

/// Runs the processing step on `attachment` on a blocking thread, keeps the
/// item for `room` and answers with what the review panel shows.
pub(super) async fn prepare(
    items: Items,
    room: RoomKey,
    attachment: Attachment,
    settings: Settings,
    resolved: RoomAttachments,
    pictures: &Pictures,
    limits: MediaLimits,
) -> Result<Review, PrepareError> {
    let Attachment { bytes, name } = attachment;
    let original_quality = settings.original_quality;
    let own = pictures.turn_to_send().await.ok_or(PrepareError::Stopped)?;
    let (bytes, pixels, svg) = drawn_apart(pictures, bytes, &settings, limits).await?;
    let is_drawn = pixels.is_some();
    let (bytes, pixels) = if settings.strip && pixels.is_none() {
        decoded_apart(pictures, bytes).await
    } else {
        (bytes, pixels)
    };
    let turn = STEP
        .acquire()
        .await
        .map_err(|_closed| PrepareError::Stopped)?;
    let (reviewed, picture) = tokio::task::spawn_blocking(move || {
        let _turns = (own, turn);
        let given = hash_of(&bytes);
        let prepared = Prepared::with(bytes, &settings, pixels)?;
        let picture = picture(&prepared);
        Ok::<_, MediaError>((Reviewed::new(&name, given, prepared), picture))
    })
    .await
    .map_err(|_stopped| PrepareError::Stopped)??;
    let prepared = reviewed.item();
    let drawn = Drawn::draw();
    let svg = svg.map(|missing_text| SvgReview {
        goes: match prepared.thumbnail() {
            _ if !is_drawn => SvgGoes::File,
            Some(_) => SvgGoes::Itself,
            None => SvgGoes::Picture,
        },
        missing_text,
    });
    let review = Review {
        original_quality,
        room: resolved,
        item: prepared.item(),
        sniffed: prepared.sniffed(),
        done: prepared.done(),
        findings: prepared.inventory().findings.clone(),
        parse_ok: prepared.inventory().parse_ok,
        len: prepared.len(),
        dimensions: prepared.dimensions(),
        animated: prepared.animated(),
        picture,
        svg,
        mime_type: prepared.mime_type(),
        drawn,
        reviewed: reviewed.clone(),
    };
    items.keep(room, drawn, reviewed.into());
    Ok(review)
}

/// `bytes` and, of a HEIC or AVIF picture, all its pixels from the confined
/// process (D856); none where it can't be decoded or is over 8192 pixels.
async fn decoded_apart(pictures: &Pictures, bytes: Vec<u8>) -> (Vec<u8>, Option<Pixels>) {
    if !kyubi_media::is_decoded_apart(kyubi_media::sniff(&bytes).mime) {
        return (bytes, None);
    }
    let bytes = Arc::new(bytes);
    let pixels = pictures
        .picture(Kind::Preview, MOST_LONGER_SIDE, Arc::clone(&bytes))
        .await
        .ok()
        .map(|decoded| Pixels {
            image: decoded.image,
            own_side: None,
        });
    (Arc::unwrap_or_clone(bytes), pixels)
}

/// The longer side of the small picture that goes with an SVG, in pixels: what
/// homeservers make of a large picture for a message.
const SMALL_SIDE: u32 = 800;

/// `bytes` and, of an SVG, a drawing of what is sent of it, at the size it is
/// sent in, from the confined process (D1375): no drawing where there is none
/// to make within `limits`, which are those of a received one (D1202). Last, of
/// an SVG alone, whether some of its text may be missing.
///
/// # Errors
///
/// [`PrepareError::NotDrawnNow`] where no process could be asked. That passes,
/// and the file itself tells more than the picture the user would have sent.
async fn drawn_apart(
    pictures: &Pictures,
    bytes: Vec<u8>,
    settings: &Settings,
    limits: MediaLimits,
) -> Result<(Vec<u8>, Option<Pixels>, Option<bool>), PrepareError> {
    let strip = settings.strip;
    let bytes = Arc::new(bytes);
    let read = Arc::clone(&bytes);
    let file = tokio::task::spawn_blocking(move || {
        kyubi_media::to_draw(&read, strip)
            .map(|(file, missing_text)| (Arc::new(file.into_owned()), missing_text))
    });
    let file = file.await.ok().flatten();
    let bytes = Arc::unwrap_or_clone(bytes);
    let Some((file, missing_text)) = file else {
        return Ok((bytes, None, None));
    };
    // Its own size is known once it was drawn.
    let small = pictures.own_drawing(SMALL_SIDE, Arc::clone(&file), limits);
    let mut drawn = small.await;
    if let (Ok(drawing), true) = (&drawn, strip && !settings.original_quality) {
        let side = svg_picture_side(drawing.says.own_side, settings.max_dimension);
        drawn = pictures.own_drawing(side, file, limits).await;
    }
    let drawing = match drawn {
        Ok(drawing) => drawing,
        Err(NotDecoded::Refused) => return Ok((bytes, None, Some(false))),
        Err(NotDecoded::Unavailable) => return Err(PrepareError::NotDrawnNow),
    };
    let pixels = Pixels {
        image: drawing.image,
        own_side: Some(drawing.says.own_side),
    };
    let missing_text = missing_text || drawing.says.missing_text;
    Ok((bytes, Some(pixels), Some(missing_text)))
}

/// A small picture made of the bytes `prepared` uploads, so the review panel
/// shows what is sent and not the file it was made from. `None` for what
/// kyubi does not decode, and for a picture too large to.
#[expect(clippy::disallowed_methods, reason = "a file the user sends (D850)")]
pub(super) fn picture(prepared: &Prepared) -> Option<Arc<PreviewPixels>> {
    prepared.dimensions()?;
    // An SVG is drawn in the confined process alone, which made this of it.
    let bytes = prepared
        .thumbnail()
        .map_or(prepared.bytes(), |small| &small.bytes);
    let image = kyubi_media::sized::preview(bytes, PICTURE_SIDE).ok()?;
    Some(Arc::new(PreviewPixels {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
        moves: Some(prepared.animated()),
    }))
}

/// What the event's `info` declares of `item` beside its MIME type: its size
/// and, of a picture, the width and height it is drawn at, all measured from
/// the bytes that are uploaded (D290). matrix-sdk takes the shape that goes
/// with the top-level type and drops any other.
fn declared(item: &Prepared) -> AttachmentInfo {
    let size = UInt::try_from(item.len()).ok();
    match item.mime_type().split('/').next() {
        Some("image") => {
            let (width, height) = item.dimensions().unzip();
            AttachmentInfo::Image(BaseImageInfo {
                width: width.map(UInt::from),
                height: height.map(UInt::from),
                size,
                ..BaseImageInfo::default()
            })
        }
        Some("video") => AttachmentInfo::Video(BaseVideoInfo {
            size,
            ..BaseVideoInfo::default()
        }),
        Some("audio") => AttachmentInfo::Audio(BaseAudioInfo {
            size,
            ..BaseAudioInfo::default()
        }),
        _ => AttachmentInfo::File(BaseFileInfo { size }),
    }
}

/// The small picture that goes with an SVG, as the SDK takes it. It encrypts
/// and uploads it beside the file.
fn small_picture(small: &kyubi_media::Thumbnail) -> Option<Thumbnail> {
    let (width, height) = small.dimensions;
    Some(Thumbnail {
        data: small.bytes.clone(),
        content_type: "image/webp".parse().ok()?,
        height: height.into(),
        width: width.into(),
        size: UInt::try_from(small.bytes.len()).ok()?,
    })
}

/// What a file's event says of the message it answers or of its thread: the
/// relation, and whom that mentions.
///
/// It is made before [`upload`]. The SDK would make it from a [`Reply`] only
/// after it has stored the file, which it leaves there when that fails, and
/// it would ask the homeserver for a message that the event cache lacks, for
/// as long as its client's requests are tried again (15 minutes).
pub struct FileRelation {
    relation: serde_json::Value,
    mentions: Mentions,
}

impl FileRelation {
    /// The answer that the text `message` gives. `None` if it answers nothing.
    pub(super) fn of(message: &RoomMessageEventContent) -> Option<Self> {
        let mut content = serde_json::to_value(message).ok()?;
        Some(Self {
            relation: content.get_mut(RELATION)?.take(),
            mentions: message.mentions.clone().unwrap_or_default(),
        })
    }

    /// The answer `reply` describes, to a message the timeline has loaded.
    ///
    /// # Errors
    ///
    /// What `Room::make_reply_event` fails with, and
    /// [`ReplyError::Deserialization`] when it gives an answer to another
    /// message.
    pub(super) async fn to(room: &Room, reply: Answering) -> Result<Self, ReplyError> {
        let empty = RoomMessageEventContentWithoutRelation::text_plain("");
        Self::of(&make_reply(room, empty, reply).await?).ok_or(ReplyError::Deserialization)
    }
}

/// An answer to a message, and the thread it is written in.
pub(super) struct Answering {
    /// What the SDK is asked for.
    pub(super) reply: Reply,
    /// The root of the thread whose timeline shows the message, for an
    /// answer written there.
    pub(super) root: Option<OwnedEventId>,
}

/// Gives `made`, an answer written in the thread under `root`, that root,
/// whatever the message it answers says.
fn keep_in_thread(made: &mut RoomMessageEventContent, root: Option<OwnedEventId>) {
    if let (Some(root), Some(Relation::Thread(thread))) = (root, &mut made.relates_to) {
        thread.event_id = root;
    }
}

/// `content` as the answer `reply` says.
///
/// A message deleted since it was chosen has lost its relation to the
/// thread, and the SDK would begin a thread of its own under it. So
/// [`keep_in_thread`] has the last word (B1842).
///
/// The SDK reads the message answered, from the event cache or else from the
/// homeserver, and doesn't check which one it was given. Another one would
/// name another person as mentioned.
///
/// # Errors
///
/// What `Room::make_reply_event` fails with, and
/// [`ReplyError::Deserialization`] when it gives an answer to another
/// message.
pub(super) async fn make_reply(
    room: &Room,
    content: RoomMessageEventContentWithoutRelation,
    Answering { reply, root }: Answering,
) -> Result<RoomMessageEventContent, ReplyError> {
    let asked = reply.event_id.clone();
    let mut made = Box::pin(room.make_reply_event(content, reply)).await?;
    keep_in_thread(&mut made, root);
    let to = FileRelation::of(&made);
    let to = to.as_ref().and_then(|answer| {
        let to = answer.relation.pointer("/m.in_reply_to/event_id");
        to.and_then(serde_json::Value::as_str)
    });
    if to == Some(asked.as_str()) {
        Ok(made)
    } else {
        Err(ReplyError::Deserialization)
    }
}

/// The field of an event's content that says what it answers.
const RELATION: &str = "m.relates_to";

/// Queues the upload of one prepared item and its media event in `room`,
/// under the send-as check's permit and the core's attachment permit, both
/// taken by value (SA-7, AT-7), and gives the queued message's handle.
/// `answer` says which message it answers, or its thread, if any, and whom
/// that mentions besides `mentions`. The only
/// call of an SDK upload or attachment method in kyubi.
///
/// Each call has the SDK upload the bytes anew, with a key of its own where
/// the room is encrypted, so an item sent to several rooms has no address or
/// key in common between them.
///
/// # Errors
///
/// [`SendError::PermitMismatch`] when the attachment permit names another
/// account, destination or item than the send-as permit and the item;
/// [`SendError::Queue`] when the send queue refuses the event.
#[expect(
    clippy::disallowed_methods,
    reason = "the one attachment upload, under its AttachmentPermit (verification.md §17, AT-7)"
)]
pub async fn upload(
    room: &Room,
    answer: Option<FileRelation>,
    send: SendPermit,
    permit: AttachmentPermit,
    item: &Prepared,
    mut mentions: Mentions,
) -> Result<SendHandle, SendError> {
    let bound = permit.acct().raw() == send.account().raw()
        && permit.dest() == UploadDest::Room(send.room())
        && permit.item() == item.item();
    if !bound {
        return Err(SendError::PermitMismatch);
    }
    let mime = item
        .mime_type()
        .parse()
        .map_err(|_unparsable| SendError::PermitMismatch)?;
    let relation = answer.map(|answer| {
        mentions.user_ids.extend(answer.mentions.user_ids);
        mentions.room |= answer.mentions.room;
        answer.relation
    });
    // The server refuses an event past Matrix's limit, and one that waits in
    // the queue for that holds up those after it (D670).
    if !long_messages::file_fits(room, permit.name(), permit.body(), &mentions) {
        return Err(SendError::TooLarge(TooLarge::File));
    }
    let caption = permit
        .filename()
        .map(|_| TextMessageEventContent::plain(permit.body()));
    let config = AttachmentConfig {
        info: Some(declared(item)),
        caption,
        thumbnail: item.thumbnail().and_then(small_picture),
        // Said even of nobody, as a text message says it (D410).
        mentions: Some(mentions),
        extra_content: relation.map(|it| serde_json::Map::from_iter([(RELATION.to_owned(), it)])),
        ..AttachmentConfig::default()
    };
    room.send_queue()
        .send_attachment(permit.name(), mime, item.bytes().to_vec(), config)
        .await
        .map_err(|_refused| SendError::Queue(Box::new(Error::FailedSendingAttachment)))
}

/// The longest edge of a picture somebody is shown with, in pixels. It is
/// never drawn larger than a face, and a homeserver makes the small ones
/// from it.
const OWN_PICTURE_SIDE: u32 = 1024;

/// How long the upload of such a picture may take.
const OWN_PICTURE_WAITS: Duration = Duration::from_secs(120);

/// Why a picture that the account or a room is to be shown with was not
/// uploaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PictureError {
    /// It is no JPEG, PNG, WebP or GIF.
    #[error("that file is not a JPEG, PNG, WebP or GIF picture")]
    NotAPicture,
    /// It could not be read, or is too large to.
    #[error("the picture could not be read, or is too large")]
    Unreadable,
    /// Something in it could not be removed.
    #[error("the picture holds details that could not be removed")]
    Unclean,
    /// It moves, and is larger than such a picture may be.
    #[error("a picture that moves may be at most 1024 pixels wide and high")]
    MovesTooLarge,
    /// The homeserver did not take it.
    #[error("the homeserver did not take the picture")]
    NotTaken,
}

/// Why [`upload_own`] gave no address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NotUploaded {
    /// For the picture's sake.
    Picture(PictureError),
    /// The user stopped, or the homeserver wanted too many pauses.
    Failed(Failure),
}

/// Cleans a picture the account or a room is to be shown with. Everybody can
/// fetch it from the homeserver, without a key and for as long as the server keeps
/// it, so it is always cleaned as an attachment is by default, whatever the
/// settings let a file in a message keep, and nobody is asked about what
/// stays: it does not go out then.
pub(super) async fn own_picture(
    bytes: Vec<u8>,
    pictures: &Pictures,
) -> Result<Prepared, PictureError> {
    let rules = RoomAttachments {
        unstrippable: Unstrippable::Refuse,
        max_dimension: OWN_PICTURE_SIDE,
        ..RoomAttachments::DEFAULTS
    };
    let settings = settings(rules, None, NetworkPolicy::Direct);
    let own = pictures.turn_to_send().await;
    let own = own.ok_or(PictureError::Unreadable)?;
    let (bytes, pixels) = decoded_apart(pictures, bytes).await;
    let turn = STEP.acquire().await;
    let turn = turn.map_err(|_closed| PictureError::Unreadable)?;
    let item = tokio::task::spawn_blocking(move || {
        let _turns = (own, turn);
        let is_picture = |mime| ImageFormat::of(mime).is_some();
        let given = kyubi_media::sniff(&bytes).mime;
        if !is_picture(given) && !kyubi_media::is_decoded_apart(given) {
            return Err(PictureError::NotAPicture);
        }
        Prepared::with(bytes, &settings, pixels)
            .ok()
            // One that couldn't be decoded is still what it was.
            .filter(|item| is_picture(item.sniffed().mime))
            .ok_or(PictureError::Unreadable)
    })
    .await
    .map_err(|_stopped| PictureError::Unreadable)??;
    // One that moves is never made smaller (AT-9).
    let fits = |(width, height): (u32, u32)| width.max(height) <= OWN_PICTURE_SIDE;
    if item.dimensions().is_some_and(fits) {
        Ok(item)
    } else if item.animated() {
        Err(PictureError::MovesTooLarge)
    } else {
        Err(PictureError::Unreadable)
    }
}

/// Uploads a cleaned picture that the account or a room is to be shown with,
/// as `dest` says, under the core's permit, and gives its address. It has no
/// name there. It goes out in the account's turn, and not after a pause,
/// which may have changed whether it is wanted ([`Tries::upload`]).
#[expect(
    clippy::disallowed_methods,
    reason = "the one upload of such a picture, under its AttachmentPermit (verification.md §17, AT-7)"
)]
pub(super) async fn upload_own(
    client: &Client,
    acct: AcctId,
    dest: UploadDest,
    item: &Prepared,
    tries: &mut Tries,
) -> Result<Sent<OwnedMxcUri>, NotUploaded> {
    let upload = Upload {
        acct: core_acct(acct),
        dest,
        item: item.item(),
        sniffed: item.sniffed(),
        caption: None,
        naming: Naming::Neutral,
    };
    let permit = attachment_permit(&upload, item.inventory(), &[], Unstrippable::Refuse)
        .map_err(|_unclean| NotUploaded::Picture(PictureError::Unclean))?;
    if permit.item() != item.item() || permit.dest() != dest {
        return Err(NotUploaded::Picture(PictureError::NotTaken));
    }
    let mime = item.mime_type().parse();
    let mime = mime.map_err(|_unparsable| NotUploaded::Picture(PictureError::NotAPicture))?;
    let once = RequestConfig::new()
        .disable_retry()
        .timeout(OWN_PICTURE_WAITS);
    let media = client.media();
    let upload = async {
        let taken = media.upload(&mime, item.bytes().to_vec(), Some(once));
        taken.await.map(|taken| taken.content_uri)
    };
    let sent = tries.upload(OWN_PICTURE_WAITS, upload).await;
    sent.map_err(|failure| match failure {
        Failure::Stopped | Failure::TooManyTries => NotUploaded::Failed(failure),
        _ => NotUploaded::Picture(PictureError::NotTaken),
    })
}

#[cfg(test)]
mod tests {
    use kyubi_core::attachment::{NameMode, Unstrippable};
    use kyubi_core::egress::NetworkPolicy;
    use kyubi_media::Prepared;
    use matrix_sdk::ruma::events::relation::Thread;
    use matrix_sdk::ruma::events::room::message::{Relation, RoomMessageEventContent};
    use matrix_sdk::ruma::owned_event_id;

    use super::{Drawn, NotSent, Reviewed, RoomAttachments, SendError, keep_in_thread, settings};
    use crate::account::rows::RoomKey;
    use crate::storage::AcctId;

    /// An answer stays in the thread it is written in where the SDK would
    /// begin one under the message answered, which still is the one named;
    /// an answer in the room begins none (B1842).
    #[test]
    fn an_answer_stays_in_its_thread() {
        let deleted = owned_event_id!("$deleted:hs.test");
        let root = owned_event_id!("$root:hs.test");
        let mut made = RoomMessageEventContent::text_plain("yes");
        keep_in_thread(&mut made, Some(root.clone()));
        assert!(made.relates_to.is_none());
        let begun = Thread::reply(deleted.clone(), deleted.clone());
        made.relates_to = Some(Relation::Thread(begun));
        for (given, stands) in [(None, &deleted), (Some(root.clone()), &root)] {
            keep_in_thread(&mut made, given);
            let Some(Relation::Thread(thread)) = &made.relates_to else {
                panic!("it is in a thread");
            };
            assert_eq!(&thread.event_id, stands);
            let to = thread.in_reply_to.as_ref().map(|to| &to.event_id);
            assert_eq!(to, Some(&deleted));
            assert!(!thread.is_falling_back);
        }
    }

    /// Without random bytes a file that is to have a random name gets no
    /// permit, and no other name stands in for it (AT-46).
    #[test]
    fn no_other_name_stands_in_for_a_random_one() {
        let step = settings(RoomAttachments::DEFAULTS, None, NetworkPolicy::Direct);
        let item = Prepared::new(b"A note.\n".to_vec(), &step).expect("it needs no step");
        let reviewed = Reviewed::new("note.txt", [0; 32], item);
        let place = (AcctId::new_random(), RoomKey(1));
        let permit = |drawn| {
            let way = (NameMode::Random, drawn);
            reviewed.permit(place, None, way, &[], Unstrippable::Ask)
        };
        assert!(matches!(
            permit(None),
            Err(SendError::NotSent(NotSent::NoName))
        ));
        let permit = permit(Some(Drawn([0x0a; 8]))).expect("a permit");
        assert_eq!(permit.name(), "0a0a0a0a0a0a0a0a.txt");
    }
}
