// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check on encryption trust
//! ([D1414 to D1417](../../../../docs/architecture.md#decision-records);
//! [the plan](../../../../docs/plans/trust-check.md)): Kyubi's own record of
//! the account's master key and of the people it verified, its own check of
//! the signatures, and the core's answer beside matrix-sdk's.
//!
//! What is built is the plan's first step. Every disagreement goes to the log
//! and nothing is held back by one. [`TrustStore`] stands before the
//! account's key store, `watch` compares, and the account's actor tells the
//! two facts that no store sees: what the user's recovery key opened
//! ([`TrustStore::opens`]) and which emoji they said yes to
//! ([`TrustStore::compared`]).

mod judge;
mod record;
mod signed;
mod store;
mod watch;

use kyubi_core::own_master::{Comparison, Key, NamedKey, to_keep};
use matrix_sdk::Client;
use matrix_sdk::ruma::events::secret::request::SecretName;
use matrix_sdk::ruma::events::secret_storage::key::SecretStorageKeyEventContent;
use matrix_sdk::ruma::events::secret_storage::secret::SecretEventContent;
use matrix_sdk::ruma::events::{EventContentFromType as _, GlobalAccountDataEventType};
use matrix_sdk::ruma::{OwnedUserId, UserId};
use matrix_sdk_base::crypto::UserIdentityData;
use matrix_sdk_base::crypto::secret_storage::SecretStorageKey;
use matrix_sdk_base::crypto::store::CryptoStore as _;
use serde_json::Value;
use zeroize::Zeroizing;

use self::signed::{Signed, opens_as, signs_as};
pub use self::store::TrustStore;
use self::store::{Look, failed};
pub(super) use self::watch::Watch;
use crate::log_events;

/// A comparison of emoji that matrix-sdk says has ended well.
pub(super) struct Compared {
    /// Whose device it was with.
    pub(super) with: OwnedUserId,
    /// What the panel gave back with the user's yes, by number.
    pub(super) shown: Vec<u8>,
    /// What was confirmed.
    pub(super) confirmed: Vec<u8>,
    /// The `keys` of the account's own master key, where matrix-sdk says that
    /// it verified the own identity.
    pub(super) covered: Vec<NamedKey>,
}

/// The `keys` of the master key of `identity`, as Kyubi reads them.
pub(super) fn named_keys(identity: &UserIdentityData) -> Vec<NamedKey> {
    Signed::read(identity.master_key()).map_or_default(|master| master.cross_signing_keys("master"))
}

impl TrustStore {
    /// Takes a comparison as evidence for the account's own master key (OI-4),
    /// where the core says that it is.
    pub(super) async fn compared(&self, me: &UserId, compared: Compared) {
        // That of another person says nothing about the account's own key.
        if compared.with != me {
            self.ask(Look::Person(compared.with));
            return;
        }
        let Some(record) = self.record().await else {
            return;
        };
        let identity = match self.inner().get_user_identity(me).await {
            Ok(Some(identity)) => identity,
            Ok(None) => return,
            Err(error) => return failed("identity", &error),
        };
        let comparison = Comparison {
            with: compared.with.as_str(),
            shown: &compared.shown,
            confirmed: &compared.confirmed,
            covered: &compared.covered,
        };
        match judge::own(me, &identity, &record, Some(comparison)) {
            Ok(master) => {
                let kept = record.own.map(Into::into);
                if let Some(write) = to_keep(&master, me.as_str(), kept) {
                    self.change(|record| record.own = Some(write.into())).await;
                }
            }
            Err(refusal) => {
                let reason = watch::own_reason(refusal);
                tracing::info!(name: log_events::ACCOUNT_TRUST_DIFFERS, what = "comparison", reason, number = 1_u64);
            }
        }
        self.ask(Look::Own);
    }

    /// Whether something speaks for the identity that the account's user has
    /// now: Kyubi's own answer, whatever matrix-sdk says (OI-1).
    pub async fn vouches_for_own(&self, me: &UserId) -> bool {
        let Some(record) = self.record().await else {
            return false;
        };
        let identity = self.inner().get_user_identity(me).await;
        let identity = identity.inspect_err(|error| failed("identity", error));
        matches!(identity, Ok(Some(identity)) if judge::own(me, &identity, &record, None).is_ok())
    }

    /// The user goes on without the verification of `user` (D870).
    pub(super) async fn let_go(&self, user: &UserId) {
        self.change(|record| {
            record.people.remove(user);
        })
        .await;
    }

    /// Notes what the recovery key opens (D1417), and says whether that was
    /// the private master key. It is asked before matrix-sdk imports the key,
    /// and where nothing was opened once more after that: the account data may
    /// have come with a sync meanwhile. [`Self::recovered`] ends it.
    pub(super) async fn opens(&self, client: &Client, recovery_key: &str) -> bool {
        let secrets = Secrets::open(client, recovery_key).await;
        let (master, backup) = match &secrets {
            None => (None, None),
            Some(secrets) => (
                secrets
                    .read(client, SecretName::CrossSigningMasterKey, signs_as)
                    .await,
                secrets
                    .read(client, SecretName::RecoveryKey, opens_as)
                    .await,
            ),
        };
        self.opened(master, backup).await;
        master.is_some()
    }
}

/// The account's secret storage, as the last sync left it: nothing here asks
/// the homeserver. matrix-sdk fetches the same account data again for the
/// recovery itself; where that is newer than the last sync, the key it opens
/// is not the one noted here, and counts as sent until the user enters the
/// recovery key again or compares emoji.
struct Secrets(SecretStorageKey);

impl Secrets {
    async fn open(client: &Client, recovery_key: &str) -> Option<Self> {
        let named =
            account_data(client, GlobalAccountDataEventType::SecretStorageDefaultKey).await?;
        let id = named.get("key")?.as_str()?.to_owned();
        let event_type = GlobalAccountDataEventType::SecretStorageKey(id);
        let content = account_data(client, event_type.clone()).await?;
        let content = serde_json::value::to_raw_value(&content).ok()?;
        let content =
            SecretStorageKeyEventContent::from_parts(&event_type.to_string(), &content).ok()?;
        SecretStorageKey::from_account_data(recovery_key, content)
            .ok()
            .map(Self)
    }

    /// The public key that the secret `name` gives.
    async fn read(
        &self,
        client: &Client,
        name: SecretName,
        public: fn(&str) -> Option<Key>,
    ) -> Option<Key> {
        let content = account_data(client, name.as_str().into()).await?;
        let mut content: SecretEventContent = serde_json::from_value(content).ok()?;
        let sealed = content.encrypted.remove(self.0.key_id())?;
        let secret = self.0.decrypt(&sealed.deserialize_as().ok()?, &name).ok()?;
        let secret = Zeroizing::new(secret);
        public(std::str::from_utf8(&secret).ok()?)
    }
}

/// The content of the account data of this type in the account's store.
async fn account_data(client: &Client, event_type: GlobalAccountDataEventType) -> Option<Value> {
    let content = client.account().account_data_raw(event_type).await;
    let content = content
        .inspect_err(|error| failed("account_data", error))
        .ok()??;
    content.deserialize_as_unchecked().ok()
}

#[cfg(test)]
mod hostile_tests;
#[cfg(test)]
mod model_tests;
