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
    FilePermit, FilePurpose, FileRefusal, FileUse, HashCheck, ReceivedFacts, file_permit,
};
use matrix_sdk::Client;
use matrix_sdk::media::{MediaRequestParameters, UniqueKey as _};
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk_base::media::store::IgnoreMediaRetentionPolicy;

use super::avatars::is_content_of;
use super::previews::{cached, kept_as};
use crate::storage::AcctId;

/// The bytes of a file, all of them, and what is known of them.
#[derive(Clone)]
pub(super) struct Body {
    facts: ReceivedFacts,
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
fn number(request: &MediaRequestParameters) -> u64 {
    let named = blake3::hash(kept_as(request).unique_key().as_bytes());
    let (first, _) = named.as_bytes().split_at(8);
    first
        .iter()
        .fold(0, |number, byte| number << 8 | u64::from(*byte))
}

fn core_acct(acct: AcctId) -> kyubi_core::key_pool::AcctId {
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
            bytes,
        }
    }

    /// The file of `request` from the account's own media store, if it is
    /// there. The store checks nothing, so an encrypted file is compared with
    /// its hash again; what does not have it counts as not there.
    pub(super) async fn stored(
        client: &Client,
        acct: AcctId,
        request: &MediaRequestParameters,
    ) -> Option<Self> {
        let bytes = cached(client, &kept_as(request)).await?;
        let bytes = match &request.source {
            MediaSource::Plain(_) => bytes,
            MediaSource::Encrypted(file) => {
                let file = file.clone();
                let compared = tokio::task::spawn_blocking(move || {
                    is_content_of(&bytes, &file).then_some(bytes)
                });
                compared.await.ok().flatten()?
            }
        };
        Some(Self::fetched(acct, request, Arc::new(bytes)))
    }

    /// The account's own file that is still being sent, from its own store.
    pub(super) async fn pending(
        client: &Client,
        acct: AcctId,
        request: &MediaRequestParameters,
    ) -> Option<Self> {
        let bytes = cached(client, request).await?;
        let mut body = Self::fetched(acct, request, Arc::new(bytes));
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
        let permit = file_permit(self.facts, asked)?;
        if self.spends(permit, asked) {
            Ok(&self.bytes)
        } else {
            Err(FileRefusal::NotAsked)
        }
    }

    /// Whether `permit` is for these bytes and for `asked`.
    fn spends(&self, permit: FilePermit, asked: FileUse) -> bool {
        let purpose = match asked {
            FileUse::Keep { .. } => FilePurpose::Keep,
            FileUse::Save { .. } => FilePurpose::Save,
            FileUse::Open { .. } => FilePurpose::Open,
            FileUse::SendOn { .. } => FilePurpose::SendOn,
        };
        permit.allows(self.facts.acct, self.facts.file, purpose)
    }
}

/// Keeps what a fetch of `request` gave in the account's own media store, as
/// the SDK keeps what it fetches, if the core permits it. A file that is not
/// kept is fetched again later.
pub(super) async fn keep(client: &Client, request: &MediaRequestParameters, body: &Body) {
    // An account opens its databases after kyubi-sqlite began to refuse every
    // one without a key; a test's store is in memory.
    let encrypted = kyubi_sqlite::refuses_unencrypted();
    let Ok(bytes) = body.allowed(FileUse::Keep { encrypted }) else {
        return;
    };
    if let Ok(store) = client.media_store().lock().await {
        let _not_kept = store
            .add_media_content(
                &kept_as(request),
                bytes.to_vec(),
                IgnoreMediaRetentionPolicy::No,
            )
            .await;
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::media::{MediaFormat, MediaThumbnailSettings};
    use matrix_sdk::ruma::{OwnedMxcUri, uint};

    use super::{
        AcctId, Arc, Body, FileRefusal, FileUse, HashCheck, MediaRequestParameters, MediaSource,
        file_permit, number,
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

    /// A permit serves the account, the file and the use it was given for.
    #[test]
    fn a_permit_is_for_one_file_and_one_use() {
        let of = |acct, id| {
            let bytes = Arc::new(b"fox".to_vec());
            Body::fetched(acct, &request(id, MediaFormat::File), bytes)
        };
        let (one, two) = (AcctId::new_random(), AcctId::new_random());
        let body = of(one, "fox");
        let save = FileUse::Save { chosen: true };
        let permit = || {
            let Ok(permit) = file_permit(body.facts, save) else {
                panic!("a whole file may be saved");
            };
            permit
        };
        assert!(body.spends(permit(), save));
        assert!(!body.spends(permit(), FileUse::SendOn { asked: true }));
        assert!(!of(one, "hare").spends(permit(), save));
        assert!(!of(two, "fox").spends(permit(), save));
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
