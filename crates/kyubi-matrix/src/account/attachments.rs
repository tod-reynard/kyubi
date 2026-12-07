// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Attachments: the processing step before the review panel, and the one
//! upload path, which takes the core's `AttachmentPermit` by value
//! ([verification.md §17](../../../docs/verification.md#17-attachment-decisions),
//! AT-6 and AT-7;
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#metadata-in-content)).
//!
//! An attachment goes out in two commands. `PrepareAttachment` runs
//! `kyubi-media`'s processing step on the bytes the user gave, on a
//! blocking thread, keeps the [`Prepared`] item under its handle together
//! with the room and the original name, and answers with a [`Review`]: what
//! the review panel shows. `SendAttachment` names the handle, the caption,
//! whether the user kept the original name, and the findings the user
//! confirmed. The actor asks the send-as check for the room, reads
//! `privacy.attachments.unstrippable`, and asks the core's
//! `attachment_permit` over the kept item's inventory; only its permit,
//! with the send-as permit and the item itself, reaches [`upload`], which
//! is the only code in kyubi that calls one of the SDK's upload or
//! attachment methods (clippy's `disallowed-methods` and `kyubi-e2e`'s
//! inventory test hold that).
//!
//! [`upload`] takes the event's name, `body` and `filename` from the permit
//! alone, which the core computed itself (AT-4, AT-7): matrix-sdk 0.20.0's
//! `make_media_type` writes the caption as `body` and the file name as
//! `filename` when a caption is given, and the file name as `body` and no
//! `filename` otherwise, so the name goes in as the file name and the
//! permit's `body` as a caption exactly when the permit has a `filename`.
//! The source is always `AttachmentSource::Data`, never a path. The MIME
//! type is the sniffed type's (`kyubi_media::mime_type`).
//!
//! A failed re-parse gets no permit, whatever was confirmed: the core's
//! reading of AT-6, which [Q141](../../../docs/open-questions.md#for-the-user)
//! asks the owner about. Until it is answered the review panel offers no
//! confirmation for such an item, and nothing is sent.
//!
//! The bytes, the original name and the caption are never logged, and the
//! `Debug` output of the commands that carry them shows their sizes only.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use kyubi_core::attachment::{
    AttachmentPermit, Finding, NotClean, Sniffed, Unstrippable, Upload, UploadDest,
    attachment_permit,
};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::send::SendPermit;
pub use kyubi_media::{Done, MediaError};
use kyubi_media::{Prepared, Settings};
use matrix_sdk::Client;
use matrix_sdk::ruma::events::room::message::TextMessageEventContent;
use matrix_sdk_ui::timeline::{AttachmentConfig, AttachmentSource, Timeline};

use super::actor::SendError;
use super::room_settings::{self, RoomSettingsLookups};
use super::rows::{Keys, RoomKey};
use crate::storage::AcctId;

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
pub struct AttachmentSend {
    /// The prepared item's handle, from its [`Review`].
    pub item: u64,
    /// The caption, if the user wrote one.
    pub caption: Option<String>,
    /// Whether the user kept the original name.
    pub keep_name: bool,
    /// The findings the user confirmed, by ID.
    pub confirmed: Vec<u64>,
}

impl std::fmt::Debug for AttachmentSend {
    /// Everything but the caption's text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttachmentSend")
            .field("item", &self.item)
            .field("caption", &self.caption.is_some())
            .field("keep_name", &self.keep_name)
            .field("confirmed", &self.confirmed.len())
            .finish()
    }
}

/// What the review panel shows of a prepared item.
#[derive(Clone)]
pub struct Review {
    /// The handle a send names.
    pub item: u64,
    /// The type sniffed from the bytes; the panel asks the core's
    /// `outbound_name` and `body_and_filename` with it.
    pub sniffed: Sniffed,
    /// What the processing step did.
    pub done: Done,
    /// What the parse of the bytes to upload found.
    pub findings: Vec<Finding>,
    /// Whether that parse succeeded.
    pub parse_ok: bool,
    /// The size of the bytes to upload.
    pub len: usize,
    /// The MIME type the upload declares.
    pub mime_type: &'static str,
}

impl std::fmt::Debug for Review {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Review")
            .field("item", &self.item)
            .field("done", &self.done)
            .field("findings", &self.findings.len())
            .field("parse_ok", &self.parse_ok)
            .field("len", &self.len)
            .field("mime_type", &self.mime_type)
            .finish_non_exhaustive()
    }
}

/// Why an attachment could not be prepared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PrepareError {
    /// The processing step could not do what the core's action answered.
    #[error("the attachment could not be processed: {0}")]
    Media(#[from] MediaError),
    /// `privacy.attachments.unstrippable` could not be read for the room.
    #[error("privacy.attachments.unstrippable could not be read")]
    SettingUnread,
    /// The account's network policy is not known to the actor yet.
    #[error("the account's network policy is not known yet")]
    NoPolicy,
    /// The processing thread stopped.
    #[error("the processing step stopped")]
    Stopped,
    /// The actor has stopped.
    #[error("the account actor has stopped")]
    Gone,
}

/// Why the core issued no permit (`NotClean`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotSent {
    /// The re-parse failed: no confirmation gets a permit (Q141).
    #[error("the file could not be read, so nothing is sent")]
    ParseFailed,
    /// Something was found and `privacy.attachments.unstrippable` refuses.
    #[error("metadata was found and privacy.attachments.unstrippable is refuse")]
    Refused,
    /// A finding was not confirmed.
    #[error("not every finding was confirmed")]
    Unconfirmed,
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

/// One prepared item, kept until it is sent or discarded.
struct Held {
    room: RoomKey,
    name: String,
    prepared: Prepared,
}

/// The actor's prepared items, by handle. Shared with the processing
/// tasks, which add to it; the lock is held only to insert, look up or
/// take an item.
#[derive(Clone, Default)]
pub(super) struct Items(Arc<Mutex<HashMap<u64, Held>>>);

impl Items {
    /// Keeps `prepared` for `room` under its handle.
    fn keep(&self, room: RoomKey, name: String, prepared: Prepared) {
        let mut items = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        items.insert(
            prepared.item(),
            Held {
                room,
                name,
                prepared,
            },
        );
    }

    /// Forgets an item.
    pub(super) fn discard(&self, item: u64) {
        let mut items = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        items.remove(&item);
    }

    /// The core's permit for the item `send` names in `room`, under
    /// `policy`, with the item taken out when it is issued. A refusal keeps
    /// the item, so the user can confirm and send again.
    pub(super) fn permit(
        &self,
        acct: AcctId,
        room: RoomKey,
        send: &AttachmentSend,
        policy: Unstrippable,
    ) -> Result<(AttachmentPermit, Prepared), SendError> {
        let mut items = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let held = items
            .get(&send.item)
            .filter(|held| held.room == room)
            .ok_or(SendError::NoSuchAttachment)?;
        let upload = Upload {
            acct: core_acct(acct),
            dest: UploadDest::Room(room.0),
            item: held.prepared.item(),
            sniffed: held.prepared.sniffed(),
            caption: send.caption.as_deref(),
            keep_name: send.keep_name,
            original: &held.name,
        };
        let permit = attachment_permit(&upload, held.prepared.inventory(), &send.confirmed, policy)
            .map_err(|reason| SendError::NotSent(reason.into()))?;
        let held = items
            .remove(&send.item)
            .ok_or(SendError::NoSuchAttachment)?;
        Ok((permit, held.prepared))
    }
}

/// The core's number for an `acct-id`, as the send-as check converts it.
fn core_acct(acct: AcctId) -> kyubi_core::key_pool::AcctId {
    kyubi_core::key_pool::AcctId::new(acct.as_u128())
}

/// The setting that says what happens to an item that is not clean.
pub const UNSTRIPPABLE: &str = "privacy.attachments.unstrippable";

/// Reads `privacy.attachments.unstrippable` for `room` through the
/// room-scope lookups of D54. An actor started without a lookup route takes
/// the setting's registered default, `ask`, as the send-as check takes
/// `composer.confirm_send`'s; `None` when the room is unknown or the read
/// failed, and then nothing is prepared or sent.
pub(super) async fn unstrippable(
    client: &Client,
    keys: &Keys,
    lookups: Option<&RoomSettingsLookups>,
    acct: AcctId,
    room: RoomKey,
) -> Option<Unstrippable> {
    let sdk_room = keys.room_id(room).and_then(|id| client.get_room(&id))?;
    let Some(lookups) = lookups else {
        return Some(Unstrippable::Ask);
    };
    let inputs = room_settings::read_inputs(client, &sdk_room).await;
    let value = lookups
        .ask(&acct.to_string(), &inputs, &[UNSTRIPPABLE.to_owned()])
        .await
        .and_then(|values| values.into_iter().next().flatten());
    match value.as_ref().and_then(serde_json::Value::as_str) {
        Some("ask") => Some(Unstrippable::Ask),
        Some("refuse") => Some(Unstrippable::Refuse),
        _ => None,
    }
}

/// The settings the processing step takes beside an item: the strip on and
/// no ffmpeg, which kyubi does not run yet, with original quality as the
/// review panel's toggle says and `unstrippable` as read for the room.
/// `privacy.attachments.strip` and `privacy.attachments.original_quality`
/// are not settings yet, so their documented defaults stand (TODO.md).
#[must_use]
pub const fn settings(
    original_quality: bool,
    unstrippable: Unstrippable,
    policy: NetworkPolicy,
) -> Settings {
    Settings {
        strip: true,
        original_quality,
        unstrippable,
        ffmpeg: false,
        policy,
    }
}

/// Runs the processing step on `attachment` on a blocking thread, keeps the
/// item for `room` and answers with what the review panel shows.
pub(super) async fn prepare(
    items: Items,
    room: RoomKey,
    attachment: Attachment,
    settings: Settings,
) -> Result<Review, PrepareError> {
    let Attachment { bytes, name } = attachment;
    let prepared = tokio::task::spawn_blocking(move || Prepared::new(bytes, settings))
        .await
        .map_err(|_stopped| PrepareError::Stopped)??;
    let review = Review {
        item: prepared.item(),
        sniffed: prepared.sniffed(),
        done: prepared.done(),
        findings: prepared.inventory().findings.clone(),
        parse_ok: prepared.inventory().parse_ok,
        len: prepared.len(),
        mime_type: prepared.mime_type(),
    };
    items.keep(room, name, prepared);
    Ok(review)
}

/// Uploads one prepared item to `room` and queues its media event, under
/// the send-as check's permit and the core's attachment permit, both taken
/// by value (SA-7, AT-7). The only call of an SDK upload or attachment
/// method in kyubi.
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
    timeline: &Timeline,
    send: SendPermit,
    permit: AttachmentPermit,
    item: Prepared,
) -> Result<(), SendError> {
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
    let caption = permit
        .filename()
        .map(|_| TextMessageEventContent::plain(permit.body()));
    let config = AttachmentConfig {
        caption,
        ..AttachmentConfig::default()
    };
    let source = AttachmentSource::Data {
        bytes: item.into_bytes(),
        filename: permit.name().to_owned(),
    };
    timeline
        .send_attachment(source, mime, config)
        .use_send_queue()
        .await
        .map_err(|e| SendError::Queue(Box::new(e)))
}
