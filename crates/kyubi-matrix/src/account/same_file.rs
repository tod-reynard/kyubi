// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Forwarding an encrypted file without a new copy of it (D1372): a message
//! that names the address and the key a received message names.
//!
//! The user turns it on (`privacy.attachments.forward_without_copying`).
//! Whether it may be done for a room is the core's to say
//! ([`kyubi_core::same_file`], SF-1 to SF-4); this file gathers the facts,
//! holds what the review shows of such a file, and has [`send`], the one
//! function that sends one. Nothing is fetched or uploaded, and nobody looks
//! at the bytes, so the review says that too.
//!
//! What the new message says of the file is written anew from the fields a
//! receiver needs: the address, the key and the hash, its type, size, sides
//! and length, and the sender's thumbnail where that is encrypted. Every other
//! field of the received message stays behind, also one beside the key, and so
//! do its sender, its room and its caption.

use std::sync::Arc;

use kyubi_core::attachment::{
    NameMode, NameSources, Naming, Sniffed, body_and_filename, naming, outbound_name,
};
use kyubi_core::same_file::SameFilePermit;
use kyubi_core::send::SendPermit;
use kyubi_media::{handle, mime_type, sniff};
use matrix_sdk::ruma::UInt;
use matrix_sdk::ruma::events::Mentions;
use matrix_sdk::ruma::events::room::message::{
    AudioInfo, AudioMessageEventContent, FileInfo, FileMessageEventContent,
    ImageMessageEventContent, MessageType, RoomMessageEventContentWithoutRelation, VideoInfo,
    VideoMessageEventContent,
};
use matrix_sdk::ruma::events::room::{
    EncryptedFile, EncryptedFileHashAlgorithm, EncryptedFileInfo, ImageInfo, MediaSource,
    ThumbnailInfo, V2EncryptedFileInfo,
};
use matrix_sdk::send_queue::SendHandle;
use matrix_sdk::{Client, Room};
use tokio::sync::oneshot;

use super::actor::SendError;
use super::attachments::Drawn;
use super::downloads::{FileKey, SentFile};
use super::long_messages::{self, TooLarge};
use super::previews::{unsent, uri};
use super::received::is_own_place;
use super::room_settings::{self, LookupFor, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use crate::fault;
use crate::storage::AcctId;

/// `privacy.attachments.forward_without_copying`: whether an encrypted file
/// is forwarded as it is, for the room it is in and the room it goes to.
pub const FORWARD_WITHOUT_COPYING: &str = "privacy.attachments.forward_without_copying";

/// What a media message says of its file, by the message's own type, and only
/// what a message that names the file again repeats.
#[derive(Clone)]
pub enum Said {
    /// `m.image`.
    Image(ImageInfo),
    /// `m.video`.
    Video(VideoInfo),
    /// `m.audio`.
    Audio(AudioInfo),
    /// `m.file`.
    File(FileInfo),
}

/// The thumbnail the sender gave, where it is encrypted as the file is, and
/// what is said of it.
fn thumbnail(
    source: Option<&MediaSource>,
    info: Option<&ThumbnailInfo>,
) -> (Option<MediaSource>, Option<Box<ThumbnailInfo>>) {
    let Some(source) = source
        .filter(|source| on_a_server(source))
        .and_then(written_anew)
    else {
        return (None, None);
    };
    let info = info.cloned().map(|mut info| {
        info.mimetype = a_type(info.mimetype.as_ref());
        Box::new(info)
    });
    (Some(source), info)
}

/// The type `said` declares, as the upload of a new copy would: one of the
/// types Kyubi tells apart, or else that of any file. The sender's own words
/// for it stay behind.
fn a_type(said: Option<&String>) -> Option<String> {
    said.map(|said| mime_type(sniff::declared(said).mime).to_owned())
}

impl Said {
    /// What `message` says of its file; `None` for a message without one.
    pub(super) fn of(message: &MessageType) -> Option<Self> {
        Some(match message {
            MessageType::Image(content) => {
                let mut said = ImageInfo::new();
                if let Some(info) = content.info.as_deref() {
                    said.mimetype = a_type(info.mimetype.as_ref());
                    (said.size, said.width, said.height) = (info.size, info.width, info.height);
                    said.is_animated = info.is_animated;
                    (said.thumbnail_source, said.thumbnail_info) = thumbnail(
                        info.thumbnail_source.as_ref(),
                        info.thumbnail_info.as_deref(),
                    );
                }
                Self::Image(said)
            }
            MessageType::Video(content) => {
                let mut said = VideoInfo::new();
                if let Some(info) = content.info.as_deref() {
                    said.mimetype = a_type(info.mimetype.as_ref());
                    (said.size, said.width, said.height) = (info.size, info.width, info.height);
                    said.duration = info.duration;
                    (said.thumbnail_source, said.thumbnail_info) = thumbnail(
                        info.thumbnail_source.as_ref(),
                        info.thumbnail_info.as_deref(),
                    );
                }
                Self::Video(said)
            }
            MessageType::Audio(content) => {
                let mut said = AudioInfo::new();
                if let Some(info) = content.info.as_deref() {
                    said.mimetype = a_type(info.mimetype.as_ref());
                    (said.size, said.duration) = (info.size, info.duration);
                }
                Self::Audio(said)
            }
            MessageType::File(content) => {
                let mut said = FileInfo::new();
                if let Some(info) = content.info.as_deref() {
                    said.mimetype = a_type(info.mimetype.as_ref());
                    said.size = info.size;
                    (said.thumbnail_source, said.thumbnail_info) = thumbnail(
                        info.thumbnail_source.as_ref(),
                        info.thumbnail_info.as_deref(),
                    );
                }
                Self::File(said)
            }
            _ => return None,
        })
    }

    /// It as one value, for telling two files apart.
    pub(super) fn named(&self) -> serde_json::Value {
        match self {
            Self::Image(info) => serde_json::json!(["image", info]),
            Self::Video(info) => serde_json::json!(["video", info]),
            Self::Audio(info) => serde_json::json!(["audio", info]),
            Self::File(info) => serde_json::json!(["file", info]),
        }
    }

    /// The type it declares.
    fn mime_type(&self) -> Option<&str> {
        match self {
            Self::Image(info) => info.mimetype.as_deref(),
            Self::Video(info) => info.mimetype.as_deref(),
            Self::Audio(info) => info.mimetype.as_deref(),
            Self::File(info) => info.mimetype.as_deref(),
        }
    }

    /// The width and height it declares.
    fn sides(&self) -> Option<(u64, u64)> {
        let (width, height) = match self {
            Self::Image(info) => (info.width, info.height),
            Self::Video(info) => (info.width, info.height),
            Self::Audio(_) | Self::File(_) => (None, None),
        };
        let number = |side: Option<UInt>| side.map(u64::from).filter(|side| *side != 0);
        number(width).zip(number(height))
    }
}

/// Whether `source` is an address a homeserver gave: a valid one, and neither
/// the send queue's own for an upload on its way nor one of kyubi's places in
/// the store.
fn on_a_server(source: &MediaSource) -> bool {
    uri(source).is_valid() && !unsent(source) && !is_own_place(source)
}

/// The encrypted file `source` names, from its address, its key and its hash
/// alone. The received one can hold more, which its sender chose: another
/// version of the encryption keeps every field, and the hashes keep every name.
/// `None` for a file that is not encrypted the one way Kyubi reads, or has no
/// hash to check it by.
fn written_anew(source: &MediaSource) -> Option<MediaSource> {
    let MediaSource::Encrypted(file) = source else {
        return None;
    };
    let EncryptedFileInfo::V2(info) = &file.info else {
        return None;
    };
    let hash = file.hashes.get(&EncryptedFileHashAlgorithm::Sha256)?;
    Some(MediaSource::Encrypted(Box::new(EncryptedFile::new(
        file.url.clone(),
        V2EncryptedFileInfo::new(info.k.clone(), info.iv.clone()).into(),
        std::iter::once(hash.clone()).collect(),
    ))))
}

/// A received file that is to be forwarded as it is. It shows neither its
/// address nor its key nor its name, and is no permit: each room's message
/// needs one.
#[derive(Clone)]
pub struct SameFile(Arc<Kept>);

struct Kept {
    /// The handle a send and a permit name it by.
    item: u64,
    /// The account that received it.
    acct: AcctId,
    /// The room it was received in.
    from: RoomKey,
    file: Arc<SentFile>,
    /// Its address, key and hash, if it is encrypted.
    sealed: Option<MediaSource>,
    said: Said,
}

impl std::fmt::Debug for SameFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SameFile")
            .field("item", &self.0.item)
            .finish_non_exhaustive()
    }
}

impl SameFile {
    /// `file`, which `acct` received in `from`; `None` for one whose message
    /// is no media message, such as a sticker.
    #[must_use]
    pub fn new(acct: AcctId, from: RoomKey, file: Arc<SentFile>) -> Option<Self> {
        let said = file.said.clone()?;
        Some(Self(Arc::new(Kept {
            item: handle(),
            acct,
            from,
            sealed: written_anew(&file.source),
            file,
            said,
        })))
    }

    /// The handle it is known by.
    #[must_use]
    pub fn item(&self) -> u64 {
        self.0.item
    }

    /// The account that received it.
    pub(super) fn acct(&self) -> AcctId {
        self.0.acct
    }

    /// The room it was received in.
    pub(super) fn from(&self) -> RoomKey {
        self.0.from
    }

    /// Whether its message gives it as encrypted, with its key and its hash.
    pub(super) fn encrypted(&self) -> bool {
        self.0.sealed.is_some()
    }

    /// Whether it was altered when the account that holds `keys` last
    /// fetched it.
    pub(super) fn altered(&self, keys: &Keys) -> bool {
        keys.was_altered(uri(&self.0.file.source))
    }

    /// Whether a homeserver has it.
    pub(super) fn uploaded(&self) -> bool {
        !self.0.file.pending && on_a_server(&self.0.file.source)
    }

    /// Its size, as its sender declares it.
    #[must_use]
    pub fn len(&self) -> Option<u64> {
        self.0.file.bytes
    }

    /// Whether it is declared empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == Some(0)
    }

    /// Its type, as its sender declares it: one of those Kyubi tells apart.
    #[must_use]
    pub fn mime_type(&self) -> Option<&str> {
        self.0.said.mime_type()
    }

    /// A picture's or a video's width and height, as its sender declares them.
    #[must_use]
    pub fn sides(&self) -> Option<(u64, u64)> {
        self.0.said.sides()
    }

    /// What it is taken to be for a name by its type: what its sender says,
    /// since nobody looked at it.
    fn taken_as(&self) -> Sniffed {
        sniff::declared(self.mime_type().unwrap_or_default())
    }

    /// The core's answer to what it is named by, `mode`'s way. There is no
    /// name by its hash, for which it would have to be fetched.
    fn naming(&self, mode: NameMode, drawn: Option<Drawn>) -> Option<Naming<'_>> {
        naming(
            mode,
            NameSources {
                drawn: drawn.map(Drawn::bytes),
                hash: None,
                original: &self.0.file.name,
            },
        )
    }

    /// Whether its sender gave it a name.
    #[must_use]
    pub fn has_name(&self) -> bool {
        !self.0.file.name.is_empty()
    }

    /// The name it is sent under, named `mode`'s way.
    #[must_use]
    pub fn sent_name(&self, mode: NameMode, drawn: Option<Drawn>) -> Option<String> {
        let naming = self.naming(mode, drawn)?;
        Some(outbound_name(naming, self.taken_as()))
    }

    /// The message that names it again, named `mode`'s way.
    fn message(
        &self,
        caption: Option<&str>,
        (mode, drawn): (NameMode, Option<Drawn>),
    ) -> Option<RoomMessageEventContentWithoutRelation> {
        let naming = self.naming(mode, drawn)?;
        let (body, filename) = body_and_filename(caption, naming, self.taken_as());
        let source = self.0.sealed.clone()?;
        let message = match self.0.said.clone() {
            Said::Image(info) => {
                let mut content = ImageMessageEventContent::new(body, source);
                content.filename = filename;
                content.info = Some(Box::new(info));
                MessageType::Image(content)
            }
            Said::Video(info) => {
                let mut content = VideoMessageEventContent::new(body, source);
                content.filename = filename;
                content.info = Some(Box::new(info));
                MessageType::Video(content)
            }
            Said::Audio(info) => {
                let mut content = AudioMessageEventContent::new(body, source);
                content.filename = filename;
                content.info = Some(Box::new(info));
                MessageType::Audio(content)
            }
            Said::File(info) => {
                let mut content = FileMessageEventContent::new(body, source);
                content.filename = filename;
                content.info = Some(Box::new(info));
                MessageType::File(content)
            }
        };
        // Said even of nobody, as of an uploaded file (D410).
        Some(RoomMessageEventContentWithoutRelation::new(message).add_mentions(Mentions::new()))
    }
}

/// Whether the setting is on in `room`. What cannot be read is off: without
/// lookups, for a room the account does not know, or once nobody answers.
pub(super) async fn allowed(
    client: &Client,
    keys: &Keys,
    lookups: Option<&RoomSettingsLookups>,
    acct: AcctId,
    room: RoomKey,
) -> bool {
    let sdk_room = keys.room_id(room).and_then(|id| client.get_room(&id));
    let (Some(lookups), Some(sdk_room)) = (lookups, sdk_room) else {
        return false;
    };
    let inputs = room_settings::read_inputs_for(client, &sdk_room, LookupFor::Room).await;
    let asked = [FORWARD_WITHOUT_COPYING.to_owned()];
    let values = lookups.ask(&acct.to_string(), &inputs, &asked).await;
    let value = values.and_then(|values| values.into_iter().next().flatten());
    value.is_some_and(|value| value == serde_json::Value::Bool(true))
}

/// What the review shows of a file that is forwarded as it is.
#[derive(Clone, Debug)]
pub struct SameReview {
    /// The file. Its handle is what a send names.
    pub file: SameFile,
    /// The way the room names files.
    pub filename_mode: NameMode,
    /// The random bytes drawn for a name of this message.
    pub drawn: Option<Drawn>,
}

impl SameReview {
    /// The name the file is sent under, named `mode`'s way.
    #[must_use]
    pub fn sent_name(&self, mode: NameMode) -> Option<String> {
        self.file.sent_name(mode, self.drawn)
    }
}

/// Asks whether a received file may be forwarded as it is, and if so has the
/// account keep it for a send (`Command::SendAttachment`). Nothing is fetched.
#[derive(Debug)]
pub struct SameFileAsk {
    /// The file.
    pub file: FileKey,
    /// The room it is shown in.
    pub from: RoomKey,
    /// The rooms it is to go to, each with the account that would send it.
    /// The review opens in the first.
    pub to: Vec<(AcctId, RoomKey)>,
    /// Answered with what the review shows, or with nothing where a new copy
    /// is to be made.
    pub done: oneshot::Sender<Option<SameReview>>,
}

/// Queues the message that names `file` again in `room`, under the send-as
/// check's permit and the core's for the file (SF-2), both taken by value.
///
/// # Errors
///
/// [`SendError::PermitMismatch`] when a permit is for another account, room or
/// file, [`SendError::TooLarge`] when the message does not fit into an event,
/// and [`SendError::Queue`] when the send queue refuses it.
pub(super) async fn send(
    room: &Room,
    send: SendPermit,
    permit: SameFilePermit,
    file: &SameFile,
    caption: Option<&str>,
    named: (NameMode, Option<Drawn>),
) -> Result<SendHandle, SendError> {
    if !permit.permits(send.account(), send.room(), file.item()) {
        return Err(SendError::PermitMismatch);
    }
    let message = file
        .message(caption, named)
        .ok_or(SendError::NotSent(super::attachments::NotSent::NoName))?;
    // One that the server refuses for its length holds up those after it.
    if !long_messages::fits(room, &message) {
        return Err(SendError::TooLarge(TooLarge::File));
    }
    room.send_queue()
        .send(message.with_relation(None).into())
        .await
        .map_err(|error| {
            fault::failed("same_file", &error);
            SendError::Queue(Box::new(
                matrix_sdk_ui::timeline::Error::FailedSendingAttachment,
            ))
        })
}
