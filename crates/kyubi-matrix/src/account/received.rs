// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bytes of a received file, with what is known of them, and the one way
//! they go anywhere: under the core's permit
//! ([`kyubi_core::received::file_permit`], RF-12 to RF-17; D841 and
//! [privacy-and-security.md, Received media](../../../../docs/privacy-and-security.md#received-media)).
//!
//! A [`Body`] is made where bytes come in, from the homeserver or from the
//! account's own store, and says whether they were compared with the hash the
//! event gives. [`keep`] puts one into the account's media store and
//! [`Body::allowed`] asks for the other uses, so a new way to write or hand on
//! received bytes starts here.

use std::sync::Arc;

use kyubi_core::received::{
    FilePurpose, FileRefusal, FileUse, HashCheck, ReceivedFacts, file_permit,
};
use matrix_sdk::Client;
use matrix_sdk::media::{MediaRequestParameters, UniqueKey as _};
use matrix_sdk::ruma::OwnedMxcUri;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk_base::media::store::IgnoreMediaRetentionPolicy;

use super::avatars::is_content_of;
use super::previews::uri;
use crate::storage::AcctId;

/// The bytes of a file, all of them, and what is known of them.
#[derive(Clone)]
pub(super) struct Body {
    facts: ReceivedFacts,
    /// Where the file is kept in the media store, if it may be.
    place: Option<MediaRequestParameters>,
    bytes: Arc<Vec<u8>>,
}

impl PartialEq for Body {
    fn eq(&self, other: &Self) -> bool {
        self.facts == other.facts && self.bytes == other.bytes
    }
}

impl Eq for Body {}

/// The number the permit knows the file of `request` by: from what the event
/// says of it and the size asked for, so an image, the sender's thumbnail and
/// the homeserver's are three files. It stays in memory.
pub(super) fn number(request: &MediaRequestParameters) -> u64 {
    let named = blake3::hash(kept_as(request).unique_key().as_bytes());
    let (first, _) = named.as_bytes().split_at(8);
    first
        .iter()
        .fold(0, |number, byte| number << 8 | u64::from(*byte))
}

/// The server name in the places [`kept_as`] makes.
const KEPT_SERVER: &str = "preview.invalid";

/// The place in the account's media store of the file `request` names. The
/// store tells files apart by their URI alone, and the server that has an
/// encrypted file chooses its URI: were its bytes kept under that, a server
/// could give one message's image the URI of another, and the second would be
/// drawn from the store unchecked. So a decrypted file is kept under a hash
/// of its keys and its own hash, which it was checked against. The name is no
/// server's (RFC 6761), and nothing is ever fetched by it: the fetcher refuses
/// an event that names it, whose file would otherwise be kept in the place of
/// another (B889).
pub(super) fn kept_as(request: &MediaRequestParameters) -> MediaRequestParameters {
    let MediaSource::Encrypted(file) = &request.source else {
        return request.clone();
    };
    let named = blake3::hash(serde_json::json!(file).to_string().as_bytes());
    MediaRequestParameters {
        source: MediaSource::Plain(OwnedMxcUri::from(format!(
            "mxc://{KEPT_SERVER}/{}",
            named.to_hex()
        ))),
        format: request.format.clone(),
    }
}

/// Kyubi's own server name for the places of decrypted files in the media
/// store, which no event has a reason to give (B889).
pub(super) fn is_place(request: &MediaRequestParameters) -> bool {
    is_own_place(&request.source)
}

/// The same of `source`, whatever the size.
pub(super) fn is_own_place(source: &MediaSource) -> bool {
    uri(source)
        .server_name()
        .is_ok_and(|server| server == KEPT_SERVER)
}

/// What the account's media store holds in the very place that `request`
/// names.
async fn held(client: &Client, request: &MediaRequestParameters) -> Option<Vec<u8>> {
    let store = client.media_store().lock().await.ok()?;
    store.get_media_content(request).await.ok().flatten()
}

/// `bytes`, if they have the hash that `source` gives; a file that came
/// without encryption has none to compare.
async fn compared(bytes: Vec<u8>, source: &MediaSource) -> Option<Vec<u8>> {
    let MediaSource::Encrypted(file) = source else {
        return Some(bytes);
    };
    let file = file.clone();
    tokio::task::spawn_blocking(move || is_content_of(&bytes, &file).then_some(bytes))
        .await
        .ok()
        .flatten()
}

/// The file of `request` from the account's own media store, if it is there.
/// The store checks nothing, so an encrypted file is compared with its hash
/// each time; one without it is taken out, and counts as not there. An event
/// that names a place of kyubi's own gets nothing.
pub(super) async fn kept(client: &Client, request: &MediaRequestParameters) -> Option<Vec<u8>> {
    if is_place(request) {
        return None;
    }
    let place = kept_as(request);
    let bytes = held(client, &place).await?;
    let right = compared(bytes, &request.source).await;
    if right.is_none()
        && let Ok(store) = client.media_store().lock().await
    {
        let _still_there = store.remove_media_content(&place).await;
    }
    right
}

/// The same for another account of the profile, whose event `request` comes
/// from (D1205), and only of an encrypted file: the place is then made from
/// its key and hash too, so nobody gets what their event does not open. A
/// file without encryption is named by its address alone, and under that
/// the SDK keeps in the clear what this account sent encrypted
/// ([`sent_from_here`]).
///
/// Nothing is taken out: what another's event says of a file is no reason to
/// forget it here.
pub(super) async fn lent(client: &Client, request: &MediaRequestParameters) -> Option<Vec<u8>> {
    if !matches!(request.source, MediaSource::Encrypted(_)) {
        return None;
    }
    compared(held(client, &kept_as(request)).await?, &request.source).await
}

/// A file of the account's own that is still being sent, from its own store,
/// where the SDK keeps it by an address of its own. It has no hash yet.
pub(super) async fn waiting(client: &Client, request: &MediaRequestParameters) -> Option<Vec<u8>> {
    if is_place(request) {
        return None;
    }
    held(client, request).await
}

/// The encrypted file of `request`, where this device sent it: the SDK then
/// keeps it by its URI. A server chooses that, so what is kept there counts
/// only when it has the hash the event gives ([`kept_as`]).
pub(super) async fn sent_from_here(
    client: &Client,
    request: &MediaRequestParameters,
) -> Option<Vec<u8>> {
    if !matches!(request.source, MediaSource::Encrypted(_)) {
        return None;
    }
    compared(held(client, request).await?, &request.source).await
}

pub(super) fn core_acct(acct: AcctId) -> kyubi_core::key_pool::AcctId {
    kyubi_core::key_pool::AcctId::new(acct.as_u128())
}

impl Body {
    /// What a fetch of `request` for `acct` gave. The fetcher
    /// ([`super::avatars::AuthenticatedMedia`]) returns a file whole or not at
    /// all, and an encrypted one only once it has its hash.
    pub(super) fn fetched(
        acct: AcctId,
        request: &MediaRequestParameters,
        bytes: Arc<Vec<u8>>,
    ) -> Self {
        let encrypted = matches!(request.source, MediaSource::Encrypted(_));
        Self {
            facts: ReceivedFacts {
                acct: core_acct(acct),
                file: number(request),
                pending: false,
                encrypted,
                whole: true,
                hash: if encrypted {
                    HashCheck::Matched
                } else {
                    HashCheck::NotChecked
                },
            },
            place: Some(kept_as(request)),
            bytes,
        }
    }

    /// What was fetched of `request` while it played, with what the core knows
    /// of it (`kyubi_core::playing::arriving`).
    pub(super) fn streamed(
        facts: ReceivedFacts,
        request: &MediaRequestParameters,
        bytes: Arc<Vec<u8>>,
    ) -> Self {
        Self {
            facts,
            place: Some(kept_as(request)),
            bytes,
        }
    }

    /// The file of `request` from the account's own media store ([`kept`]).
    pub(super) async fn stored(
        client: &Client,
        acct: AcctId,
        request: &MediaRequestParameters,
    ) -> Option<Self> {
        let bytes = kept(client, request).await?;
        Some(Self::fetched(acct, request, Arc::new(bytes)))
    }

    /// The account's own file that is still being sent, from its own store.
    pub(super) async fn pending(
        client: &Client,
        acct: AcctId,
        request: &MediaRequestParameters,
    ) -> Option<Self> {
        let bytes = waiting(client, request).await?;
        let mut body = Self::fetched(acct, request, Arc::new(bytes));
        body.place = None;
        body.facts.pending = true;
        body.facts.hash = HashCheck::NotChecked;
        Some(body)
    }

    /// A file of `bytes` that came without encryption and belongs to nobody.
    pub(super) fn unencrypted(bytes: Vec<u8>) -> Self {
        Self {
            facts: ReceivedFacts {
                acct: kyubi_core::key_pool::AcctId::new(0),
                file: 0,
                pending: false,
                encrypted: false,
                whole: true,
                hash: HashCheck::NotChecked,
            },
            place: None,
            bytes: Arc::new(bytes),
        }
    }

    /// The bytes, to be looked at. What writes them or hands them on asks
    /// [`Body::allowed`].
    pub(super) const fn bytes(&self) -> &Arc<Vec<u8>> {
        &self.bytes
    }

    /// The bytes, for `asked` alone.
    ///
    /// # Errors
    ///
    /// The core's reason against it.
    pub(super) fn allowed(&self, asked: FileUse) -> Result<&Arc<Vec<u8>>, FileRefusal> {
        // Spent at once, on the very bytes it is for.
        let _permit = file_permit(self.facts, asked)?;
        Ok(&self.bytes)
    }
}

/// Matrix-sdk encrypts each file it keeps under the account's store key,
/// which `build_client` gives every store; `kyubi-e2e`'s `inventory` finds a
/// client made without. A test's store is in memory.
const STORE_IS_ENCRYPTED: bool = true;

/// Keeps a fetched file in the account's own media store, in its own place,
/// as the SDK keeps what it fetches, if the core permits it. A file that is
/// not kept is fetched again later.
pub(super) async fn keep(client: &Client, body: &Body) {
    let asked = FileUse::Keep {
        encrypted: STORE_IS_ENCRYPTED,
    };
    let (Some(place), Ok(permit)) = (&body.place, file_permit(body.facts, asked)) else {
        return;
    };
    // The place that is written is what the permit has to be for.
    if !permit.allows(body.facts.acct, number(place), FilePurpose::Keep) {
        return;
    }
    if let Ok(store) = client.media_store().lock().await {
        let _not_kept = store
            .add_media_content(place, body.bytes.to_vec(), IgnoreMediaRetentionPolicy::No)
            .await;
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::media::{MediaFormat, MediaThumbnailSettings};
    use matrix_sdk::ruma::{OwnedMxcUri, uint};

    use super::{
        AcctId, Arc, Body, FilePurpose, FileRefusal, FileUse, HashCheck, MediaRequestParameters,
        MediaSource, file_permit, number,
    };

    fn request(id: &str, format: MediaFormat) -> MediaRequestParameters {
        MediaRequestParameters {
            source: MediaSource::Plain(OwnedMxcUri::from(format!("mxc://example.org/{id}"))),
            format,
        }
    }

    /// An image and its thumbnail are two files, and so are two images.
    #[test]
    fn every_file_has_a_number_of_its_own() {
        let small = MediaThumbnailSettings::new(uint!(96), uint!(96));
        let numbers = [
            number(&request("fox", MediaFormat::File)),
            number(&request("hare", MediaFormat::File)),
            number(&request("fox", MediaFormat::Thumbnail(small))),
        ];
        let [fox, hare, thumbnail] = numbers;
        assert!(fox != hare && fox != thumbnail && hare != thumbnail);
        assert_eq!(fox, number(&request("fox", MediaFormat::File)));
    }

    /// The permit to keep a file is for the place it is written to, and for no
    /// other file's nor for another account.
    #[test]
    fn a_file_is_kept_in_its_own_place() {
        let of = |acct, id| {
            let bytes = Arc::new(b"fox".to_vec());
            Body::fetched(acct, &request(id, MediaFormat::File), bytes)
        };
        let (one, two) = (AcctId::new_random(), AcctId::new_random());
        let (fox, hare) = (of(one, "fox"), of(one, "hare"));
        let opens = |body: &Body, to: &Body| {
            let asked = FileUse::Keep { encrypted: true };
            let place = number(to.place.as_ref().expect("a fetched file has a place"));
            file_permit(body.facts, asked)
                .is_ok_and(|permit| permit.allows(to.facts.acct, place, FilePurpose::Keep))
        };
        assert!(opens(&fox, &fox));
        assert!(!opens(&fox, &hare));
        assert!(!opens(&fox, &of(two, "fox")));
    }

    /// Nothing is done with bytes that do not have their hash, or were not
    /// compared with it, or without the fact each use needs.
    #[test]
    fn what_may_not_be_used_is_not_given() {
        let mut body = Body::unencrypted(b"fox".to_vec());
        let refused = |body: &Body, asked| body.allowed(asked).err();
        let keep = |encrypted| FileUse::Keep { encrypted };
        assert!(refused(&body, keep(true)).is_none());
        assert!(refused(&body, keep(false)) == Some(FileRefusal::StoreNotEncrypted));
        let save = |chosen| FileUse::Save { chosen };
        assert!(refused(&body, save(false)) == Some(FileRefusal::NotAsked));
        body.facts.encrypted = true;
        assert!(refused(&body, save(true)) == Some(FileRefusal::NotChecked));
        body.facts.hash = HashCheck::Mismatched;
        assert!(refused(&body, save(true)) == Some(FileRefusal::Altered));
    }
}
