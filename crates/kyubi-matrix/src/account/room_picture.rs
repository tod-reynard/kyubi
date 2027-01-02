// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The picture of a room or a space
//! ([D1264](../../../../docs/architecture.md#decision-records)).
//!
//! The file is cleaned as soon as it is chosen, so that what the user is
//! shown before they save is what goes out. It is uploaded only once the
//! change is made ([`super::room_admin`]), and after the room was found to
//! take it: an upload is public to whoever has its address, and stays.

use std::sync::Arc;

use kyubi_core::attachment::UploadDest;
use kyubi_media::Prepared;
use matrix_sdk::Client;
use matrix_sdk::ruma::OwnedMxcUri;
use serde_json::{Map, Value};

use super::attachments::{self, PictureError};
use super::pictures::Pictures;
use super::previews::PreviewPixels;
use super::rows::RoomKey;
use crate::storage::AcctId;

/// A new picture, cleaned.
struct Cleaned {
    /// The account that is to set it.
    acct: AcctId,
    item: Prepared,
    /// Made of `item`, to be shown before it is saved.
    shown: Option<Arc<PreviewPixels>>,
}

/// A picture a room is to have, as it would be uploaded. A copy is the same
/// picture; the same file chosen twice makes two.
#[derive(Clone)]
pub struct NewPicture(Arc<Cleaned>);

impl NewPicture {
    /// A picture of `item`, which account `acct` is to set.
    #[must_use]
    pub fn new(acct: AcctId, item: Prepared) -> Self {
        let shown = attachments::picture(&item);
        Self(Arc::new(Cleaned { acct, item, shown }))
    }

    /// What is drawn of it: `None` where it is too large to draw.
    #[must_use]
    pub fn shown(&self) -> Option<&Arc<PreviewPixels>> {
        self.0.shown.as_ref()
    }

    /// Uploads it for `room`, and gives its address.
    pub(super) async fn upload(
        &self,
        client: &Client,
        room: RoomKey,
    ) -> Result<OwnedMxcUri, PictureError> {
        let dest = UploadDest::RoomAvatar(room.0);
        attachments::upload_own(client, self.0.acct, dest, &self.0.item).await
    }
}

impl PartialEq for NewPicture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for NewPicture {}

impl std::fmt::Debug for NewPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NewPicture")
    }
}

/// Cleans the file `bytes` for account `acct` to give to a room.
///
/// # Errors
///
/// [`PictureError`]: it is no picture, or one that is not sent.
pub async fn clean(
    pictures: &Pictures,
    acct: AcctId,
    bytes: Vec<u8>,
) -> Result<NewPicture, PictureError> {
    let item = attachments::own_picture(bytes, pictures).await?;
    let made = tokio::task::spawn_blocking(move || NewPicture::new(acct, item)).await;
    made.map_err(|_stopped| PictureError::Unreadable)
}

/// Writes the picture at `address`, or none, over the `content` of a room's
/// `m.room.avatar`. What the event said of the picture before goes with it.
pub(super) fn write(content: &mut Map<String, Value>, address: Option<&OwnedMxcUri>) {
    content.remove("info");
    match address {
        Some(address) => content.insert("url".to_owned(), address.as_str().into()),
        None => content.remove("url"),
    };
}
