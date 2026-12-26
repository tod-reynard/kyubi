// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How often the account sent each reaction from this computer
//! ([D516](../../../../docs/architecture.md#decision-records)).
//!
//! The counts are one value in the account's SDK state store, sealed under
//! the account's store key for this purpose alone, as its drafts are. They
//! hold an emoji or a custom emoji's address and a number, and nothing of
//! where, when or to whom. How a use is counted and what is kept is the
//! core's (`kyubi_core::quick_reactions`, QR-5 to QR-7); this file gives each
//! reaction a number for it, and reads and writes.

use std::sync::Arc;

use kyubi_core::quick_reactions::{Use, counted, well_kept};
use matrix_sdk::Client;
use serde::{Deserialize, Serialize};

use super::reactions::unicode_emoji;
use crate::fault::Fault;
use crate::log_events;
use crate::storage::StoreKey;
use crate::storage::sealed::{Purpose, open, seal};

/// The state-store key of the counts. It names no identifier, and not the
/// client.
const USES_KEY: &[u8] = b"reactions.uses.v1";

/// The setting that says how many of the most used reactions are offered: 0
/// where none is counted.
pub(super) const MOST_USED: &str = "timeline.most_used_reactions";

/// Its registered default.
pub(super) const DEFAULT: usize = 3;

/// A reaction and how often it was sent, as it is stored.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Saved {
    #[serde(rename = "k")]
    key: Arc<str>,
    #[serde(rename = "n")]
    count: u32,
}

/// The account's counts, the most used first.
pub(super) struct ReactionUses {
    client: Client,
    /// The account's store key, which seals them.
    key: Arc<StoreKey>,
    /// What the store holds, once it was read.
    saved: Option<Vec<Saved>>,
    /// Whether it holds a value, also one that is as good as none.
    stored: bool,
}

/// Whether a reaction with `key` is counted: an emoji of Unicode's or a
/// picture. Any other text may say more than an emoji does.
fn counts(key: &str) -> bool {
    key.starts_with("mxc://") || unicode_emoji(key).is_some()
}

/// `saved` in the core's numbers: each entry's is its place.
fn numbered(saved: &[Saved]) -> Vec<Use> {
    let places = (0..).zip(saved);
    let uses = places.map(|(key, saved)| Use {
        key,
        count: saved.count,
    });
    uses.collect()
}

impl ReactionUses {
    pub(super) const fn new(client: Client, key: Arc<StoreKey>) -> Self {
        Self {
            client,
            key,
            saved: None,
            stored: false,
        }
    }

    /// The reactions, the most used first; none where the store cannot be
    /// read.
    pub(super) async fn most_used(&mut self) -> Vec<Arc<str>> {
        self.read().await;
        let saved = self.saved.iter().flatten();
        saved.map(|saved| Arc::clone(&saved.key)).collect()
    }

    /// Whether the store holds anything of them.
    pub(super) async fn any(&mut self) -> bool {
        self.read().await;
        self.stored
    }

    /// Counts that the account sent the reaction `key`, its plain key, and
    /// says whether the counts are others now.
    pub(super) async fn count(&mut self, key: &str) -> bool {
        if !counts(key) {
            return false;
        }
        self.read().await;
        // A store that cannot be read is not written over.
        let Some(saved) = &mut self.saved else {
            return false;
        };
        let place = saved.iter().position(|saved| &*saved.key == key);
        let place = place.unwrap_or(saved.len());
        let mut keys: Vec<Arc<str>> = saved.iter().map(|saved| Arc::clone(&saved.key)).collect();
        if place == keys.len() {
            keys.push(key.into());
        }
        let now = counted(&numbered(saved), place as u64);
        *saved = now
            .into_iter()
            .filter_map(|used| {
                let key = keys.get(usize::try_from(used.key).ok()?)?;
                Some(Saved {
                    key: Arc::clone(key),
                    count: used.count,
                })
            })
            .collect();
        let written = write(&self.client, &self.key, saved).await;
        self.stored |= written.is_ok();
        note(written);
        true
    }

    /// Deletes the counts, and says whether there were any.
    pub(super) async fn forget(&mut self) -> bool {
        if !self.any().await {
            // Counts the store never took go from here all the same.
            return self
                .saved
                .as_mut()
                .is_some_and(|s| !std::mem::take(s).is_empty());
        }
        let store = self.client.state_store();
        let gone = store.remove_custom_value(USES_KEY).await;
        // What could not be deleted is tried again the next time.
        self.stored = gone.is_err();
        self.saved = Some(Vec::new());
        note(gone.map(drop).map_err(|error| Fault::of(&error)));
        true
    }

    /// Reads the store, unless it was read before. Counts that do not open or
    /// are not as the core keeps them are as good as none.
    async fn read(&mut self) {
        if self.saved.is_some() {
            return;
        }
        let held = self.client.state_store().get_custom_value(USES_KEY).await;
        self.stored = matches!(held, Ok(Some(_)));
        self.saved = held.ok().map(|held| {
            held.and_then(|sealed| open(self.key.as_bytes(), Purpose::ReactionUses, &sealed).ok())
                .and_then(|json| serde_json::from_slice::<Vec<Saved>>(&json).ok())
                .filter(|saved| well_kept(&numbered(saved)))
                .unwrap_or_default()
        });
    }
}

/// Logs whether the store took what was asked of it.
fn note(taken: Result<(), Fault>) {
    match taken {
        Ok(()) => {
            tracing::debug!(name: log_events::ACCOUNT_REACTION_USES_WRITTEN, "counts kept");
        }
        Err(Fault { why, .. }) => {
            tracing::warn!(name: log_events::ACCOUNT_REACTION_USES_FAILED, why);
        }
    }
}

/// Seals `saved` and writes it, or says why the store did not take it.
async fn write(client: &Client, key: &StoreKey, saved: &[Saved]) -> Result<(), Fault> {
    let json = serde_json::to_vec(saved).map_err(|_json| Fault::plain("json"))?;
    let sealed =
        seal(key.as_bytes(), Purpose::ReactionUses, &json).map_err(|error| Fault::of(&error))?;
    let store = client.state_store();
    let written = store.set_custom_value(USES_KEY, sealed).await;
    written.map(drop).map_err(|error| Fault::of(&error))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use matrix_sdk::test_utils::mocks::MatrixMockServer;

    use super::{ReactionUses, USES_KEY};
    use crate::storage::{AcctId, FileStore, StoreKey};

    const PARTY: &str = "\u{1f389}";
    const EYES: &str = "\u{1f440}";
    const FOX: &str = "mxc://hs.test/fox";

    /// The most used stand first in a new process too, what the store holds
    /// is sealed, a text that is no emoji is not counted, and what is
    /// forgotten is gone from the store.
    #[tokio::test]
    async fn the_most_used_outlive_the_process() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let dir = std::env::temp_dir().join(format!("kyubi-uses-{}", AcctId::new_random()));
        let secrets = FileStore::new(&dir).expect("a fixture store");
        let key = Arc::new(StoreKey::create(&secrets, AcctId::new_random()).expect("a key"));
        let start = || ReactionUses::new(client.clone(), Arc::clone(&key));
        let texts =
            |used: Vec<Arc<str>>| -> Vec<String> { used.iter().map(ToString::to_string).collect() };

        let mut uses = start();
        assert_eq!(texts(uses.most_used().await), [""; 0]);
        for sent in [PARTY, FOX, EYES, FOX] {
            assert!(uses.count(sent).await);
        }
        for text in ["see you at the station", ":no_such_code:", ""] {
            assert!(!uses.count(text).await, "{text}");
        }
        // Of two sent once each, the one sent last.
        assert_eq!(texts(uses.most_used().await), [FOX, EYES, PARTY]);

        let held = async || {
            let store = client.state_store();
            store.get_custom_value(USES_KEY).await.expect("readable")
        };
        let sealed = held().await.expect("written");
        for text in ["hs.test", PARTY] {
            let text = text.as_bytes();
            assert!(!sealed.windows(text.len()).any(|part| part == text));
        }
        let mut uses = start();
        assert_eq!(texts(uses.most_used().await), [FOX, EYES, PARTY]);

        // Also where nothing was read before.
        let mut uses = start();
        assert!(uses.forget().await);
        assert!(!uses.forget().await);
        assert_eq!(held().await, None);
        assert_eq!(texts(uses.most_used().await), [""; 0]);
        let _removed = std::fs::remove_dir_all(dir);
    }

    /// What does not open, or is not what the core keeps, counts as none.
    #[tokio::test]
    async fn counts_that_cannot_be_right_are_none() {
        use crate::storage::sealed::{Purpose, seal};
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let dir = std::env::temp_dir().join(format!("kyubi-uses-{}", AcctId::new_random()));
        let secrets = FileStore::new(&dir).expect("a fixture store");
        let key = Arc::new(StoreKey::create(&secrets, AcctId::new_random()).expect("a key"));
        let rising = format!(r#"[{{"k":"{PARTY}","n":1}},{{"k":"{EYES}","n":2}}]"#);
        for (purpose, json) in [
            (Purpose::ReactionUses, rising.as_str()),
            (Purpose::ReactionUses, "{}"),
            (Purpose::Drafts, "[]"),
        ] {
            let sealed = seal(key.as_bytes(), purpose, json.as_bytes()).expect("sealed");
            let store = client.state_store();
            store.set_custom_value(USES_KEY, sealed).await.expect("set");
            let mut uses = ReactionUses::new(client.clone(), Arc::clone(&key));
            assert!(uses.most_used().await.is_empty(), "{json}");
            assert!(uses.count(EYES).await);
            assert_eq!(uses.most_used().await.len(), 1, "{json}");
        }
        let _removed = std::fs::remove_dir_all(dir);
    }
}
