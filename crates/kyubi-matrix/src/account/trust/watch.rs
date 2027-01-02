// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Compares Kyubi's answers about trust with matrix-sdk's and puts each
//! disagreement in the log (D1414, step 1 of the plan: nothing is held back
//! by it).
//!
//! It looks a moment after something changed, and where the two differ once
//! more later: matrix-sdk stores what a verification brought in several
//! steps, and Kyubi's own evidence comes after them. Only what differs both
//! times is said, once for each thing in a run, with its reason and without
//! naming anybody (D22).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use kyubi_core::own_master::{Key, OwnMaster, OwnRefusal, Verdict, to_keep, verdict};
use kyubi_core::person::{DeviceReads, device_reads};
use kyubi_core::trust_chain::{GiveRefusal, Sender};
use matrix_sdk::Client;
use matrix_sdk::encryption::backups::BackupState;
use matrix_sdk::ruma::api::client::backup::get_latest_backup_info;
use matrix_sdk::ruma::{OwnedUserId, UserId};
use matrix_sdk_base::crypto::UserIdentityData;
use matrix_sdk_base::crypto::store::CryptoStore as _;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};
use zeroize::Zeroizing;

use super::judge::{self, Judge};
use super::record::Record;
use super::signed::{key, opens_as};
use super::store::{Look, SessionSender, TrustStore, failed};
use crate::account::SendTo;
use crate::account::person::{device_facts, own_identity, owner_identity, rule};
use crate::log_events;

/// How long after a change it is looked at.
const SOON: Duration = Duration::from_secs(5);
/// The look at the backup, which may ask the homeserver, comes up to this
/// much later, so that the time of it tells nothing (D23).
const SPREAD: Duration = Duration::from_secs(60);
/// How long after a disagreement it is looked at once more.
const AGAIN: Duration = Duration::from_secs(30);

/// Where the two answers differ: what it is about, and Kyubi's reason.
type Difference = (&'static str, &'static str);

/// When something is looked at, and whether it has differed already.
#[derive(Clone, Copy)]
struct Turn {
    due: Instant,
    differed: bool,
}

/// The task that compares.
pub(crate) struct Watch {
    client: Client,
    store: Arc<TrustStore>,
    send_to: SendTo,
    looks: mpsc::UnboundedReceiver<Look>,
}

/// What both answers about everybody rest on.
struct Own {
    me: OwnedUserId,
    identity: Option<UserIdentityData>,
    record: Record,
}

/// What the last look at the own identity found.
#[derive(Default)]
struct Last {
    looked: bool,
    master: Option<Key>,
}

impl Watch {
    /// For the account of `client`, whose keys are in `store`; `None` when
    /// another looks already.
    pub(crate) fn new(client: Client, store: Arc<TrustStore>, send_to: SendTo) -> Option<Self> {
        let looks = store.looks()?;
        Some(Self {
            client,
            store,
            send_to,
            looks,
        })
    }

    /// Looks until the account stops.
    pub(crate) async fn run(mut self) {
        let mut turns = HashMap::from([(Look::Own, turn(SOON, false))]);
        let mut said = HashSet::new();
        let mut last = Last::default();
        let mut backups = std::pin::pin!(self.client.encryption().backups().state_stream());
        loop {
            let next = turns.values().map(|turn: &Turn| turn.due).min();
            let due = async {
                match next {
                    Some(due) => sleep_until(due).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                look = self.looks.recv() => {
                    let Some(look) = look else { return };
                    turns.entry(look).or_insert_with(|| turn(SOON, false));
                }
                Some(state) = backups.next() => {
                    if matches!(state, Ok(BackupState::Enabled)) {
                        let after = SOON + some_of(SPREAD);
                        turns.entry(Look::Backup).or_insert_with(|| turn(after, false));
                    }
                }
                () = due => {
                    let now = Instant::now();
                    let ready: Vec<(Look, bool)> = turns
                        .extract_if(|_, turn| turn.due <= now)
                        .map(|(look, turn)| (look, turn.differed))
                        .collect();
                    for look in self.turn(ready, &mut turns, &mut said, &mut last).await {
                        turns.entry(look).or_insert_with(|| turn(SOON, false));
                    }
                }
            }
        }
    }

    /// Looks at all of `ready`, puts what differed for the first time back
    /// among `turns`, and returns what else is to be looked at.
    async fn turn(
        &self,
        ready: Vec<(Look, bool)>,
        turns: &mut HashMap<Look, Turn>,
        said: &mut HashSet<(Look, Difference)>,
        last: &mut Last,
    ) -> Vec<Look> {
        let Some(mut own) = self.own().await else {
            return Vec::new();
        };
        let mine = self.own_master(&mut own).await;
        let reason = mine.as_ref().err().copied();
        let mut more = Vec::new();
        let now = mine
            .as_ref()
            .ok()
            .and_then(|own_| own_.key_for(own.me.as_str()));
        if !last.looked || last.master != now {
            *last = Last {
                looked: true,
                master: now,
            };
            more = self.everybody(&own).await;
        }
        let judge = Judge::new(&own.me, own.identity.as_ref(), mine.ok(), &own.record);
        let mut differ: BTreeMap<Difference, usize> = BTreeMap::new();
        let mut agree: BTreeMap<&'static str, usize> = BTreeMap::new();
        for (look, differed) in ready {
            let (what, differences) = self.look(&look, &own, reason, &judge).await;
            if differences.is_empty() {
                *agree.entry(what).or_default() += 1;
            } else if differed {
                for difference in differences {
                    if said.insert((look.clone(), difference)) {
                        *differ.entry(difference).or_default() += 1;
                    }
                }
            } else {
                turns.entry(look).or_insert_with(|| turn(AGAIN, true));
            }
        }
        for (what, number) in agree {
            tracing::debug!(name: log_events::ACCOUNT_TRUST_AGREES, what, number);
        }
        for ((what, reason), number) in differ {
            tracing::info!(name: log_events::ACCOUNT_TRUST_DIFFERS, what, reason, number);
        }
        more
    }

    /// The account's identity and record; `None` where either can't be read,
    /// which the log has.
    async fn own(&self) -> Option<Own> {
        let me = self.client.user_id()?.to_owned();
        let record = self.store.record().await?;
        let identity = self
            .store
            .inner()
            .get_user_identity(&me)
            .await
            .inspect_err(|error| failed("identity", error))
            .ok()?;
        Some(Own {
            me,
            identity,
            record,
        })
    }

    /// The account's own master key, which goes on the record where it isn't
    /// there.
    async fn own_master(&self, own: &mut Own) -> Result<OwnMaster, OwnRefusal> {
        let identity = own.identity.as_ref().ok_or(OwnRefusal::NoEvidence)?;
        let master = judge::own(&own.me, identity, &own.record, None)?;
        let kept = own.record.own.map(Into::into);
        if let Some(write) = to_keep(&master, own.me.as_str(), kept) {
            self.store
                .change(|record| record.own = Some(write.into()))
                .await;
            own.record.own = Some(write.into());
        }
        Ok(master)
    }

    /// Everybody whose answer may hang from the own identity: the people on
    /// the record, and those whose identity somebody of this account signed.
    async fn everybody(&self, own: &Own) -> Vec<Look> {
        let mut people: HashSet<OwnedUserId> = own.record.people.keys().cloned().collect();
        let followed = match self.store.inner().load_tracked_users().await {
            Ok(followed) => followed,
            Err(error) => {
                failed("identity", &error);
                Vec::new()
            }
        };
        for user in followed {
            let identity = self.store.inner().get_user_identity(&user.user_id).await;
            if let Ok(Some(identity)) = identity
                && identity
                    .master_key()
                    .signatures()
                    .get(&own.me)
                    .is_some_and(|by_me| !by_me.is_empty())
            {
                people.insert(user.user_id);
            }
        }
        people.insert(own.me.clone());
        people.into_iter().map(Look::Person).collect()
    }

    /// Where the two answers differ about one thing, and what it is.
    async fn look(
        &self,
        look: &Look,
        own: &Own,
        reason: Option<OwnRefusal>,
        judge: &Judge<'_>,
    ) -> (&'static str, Vec<Difference>) {
        match look {
            Look::Own => {
                let sdk = own
                    .identity
                    .as_ref()
                    .and_then(UserIdentityData::own)
                    .is_some_and(matrix_sdk_base::crypto::OwnUserIdentityData::is_verified);
                let why = reason.map_or("none", own_reason);
                ("own", differs(sdk, reason.is_none(), ("own", why)))
            }
            Look::Person(user) => {
                let mut all = self.person(user, own, judge).await;
                all.extend(self.devices(user, own, judge).await);
                ("person", all)
            }
            Look::Devices(user) => ("devices", self.devices(user, own, judge).await),
            Look::Backup => ("backup", self.backup(own, judge).await),
            Look::Sender(sent) => ("sender", self.sender(sent, judge).await),
        }
    }

    /// Whether a person is verified. A yes goes on the record.
    async fn person(&self, user: &UserId, own: &Own, judge: &Judge<'_>) -> Vec<Difference> {
        if *user == *own.me {
            return Vec::new();
        }
        let Some(identity) = self.identity(user).await else {
            return Vec::new();
        };
        let ours = judge.verified(user, &identity);
        if let Some(master) = ours {
            self.store
                .change(|record| {
                    record.people.insert(user.to_owned(), master.into());
                })
                .await;
        }
        let sdk = match self.client.encryption().get_user_identity(user).await {
            Ok(identity) => identity.is_some_and(|identity| identity.is_verified()),
            Err(error) => {
                failed("identity", &error);
                return Vec::new();
            }
        };
        differs(sdk, ours.is_some(), ("person", "not_verified"))
    }

    /// Which of a person's devices the key of a room's messages goes to.
    async fn devices(&self, user: &UserId, own: &Own, judge: &Judge<'_>) -> Vec<Difference> {
        let encryption = self.client.encryption();
        let (mine, theirs, devices) = tokio::join!(
            encryption.get_user_identity(&own.me),
            encryption.get_user_identity(user),
            encryption.get_user_devices(user),
        );
        let (mine, theirs, devices) = match (mine, theirs, devices) {
            (Ok(mine), Ok(theirs), Ok(devices)) => (mine, theirs, devices),
            (Err(error), _, _) | (_, Err(error), _) => {
                failed("identity", &error);
                return Vec::new();
            }
            (_, _, Err(error)) => {
                failed("devices", &error);
                return Vec::new();
            }
        };
        let identity = self.identity(user).await;
        let this = self.client.device_id();
        let own_user = *user == *own.me;
        let send_to = rule(self.send_to);
        let mut all = Vec::new();
        for device in devices.devices() {
            // The device the account runs on is given nothing by a message.
            if own_user && Some(device.device_id()) == this {
                continue;
            }
            let reads = device_reads(
                send_to,
                own_identity(mine.as_ref()),
                owner_identity(theirs.as_ref()),
                device_facts(&device, false, own_user),
            );
            let ours = judge.room_key(&device, identity.as_ref(), send_to);
            let why = ours.err().map_or("none", give_reason);
            all.extend(differs(
                reads == DeviceReads::Reads,
                ours.is_ok(),
                ("device", why),
            ));
        }
        all.sort_unstable();
        all.dedup();
        all
    }

    /// Whether the key backup in use is the account's. The homeserver is asked
    /// what it says of it only where the recovery key did not open its key.
    async fn backup(&self, own: &Own, judge: &Judge<'_>) -> Vec<Difference> {
        if !self.client.encryption().backups().are_enabled().await {
            return Vec::new();
        }
        let keys = match self.store.inner().load_backup_keys().await {
            Ok(keys) => keys,
            Err(error) => {
                failed("backup", &error);
                return Vec::new();
            }
        };
        let Some(private) = keys.decryption_key else {
            return Vec::new();
        };
        let Some(gives) = opens_as(&Zeroizing::new(private.to_base64())) else {
            return vec![("backup", "no_key")];
        };
        // What was said of this key before still holds if it did: the
        // signature is checked again, and nobody is asked.
        let said = own.record.backup_says.as_ref();
        if judge.backup(gives, None::<&()>) || judge.backup(gives, said) {
            return Vec::new();
        }
        let answer = self
            .client
            .send(get_latest_backup_info::v3::Request::new())
            .await;
        let algorithm = match answer {
            Ok(answer) => answer.algorithm,
            Err(error) => {
                failed("backup", &error);
                return Vec::new();
            }
        };
        // Read as it came: a backup may say more than ruma knows of, and the
        // signatures are over all of it.
        let says = match algorithm.get_field::<Value>("auth_data") {
            Ok(says) => says.unwrap_or_default(),
            Err(error) => {
                failed("backup", &error);
                return Vec::new();
            }
        };
        let ours = judge.backup(gives, Some(&says));
        if ours {
            self.store
                .change(|record| record.backup_says = Some(says))
                .await;
        }
        differs(true, ours, ("backup", "not_vouched"))
    }

    /// Who sent a room key.
    async fn sender(&self, sent: &SessionSender, judge: &Judge<'_>) -> Vec<Difference> {
        let identity = self.identity(&sent.user).await;
        let devices = match self.store.inner().get_user_devices(&sent.user).await {
            Ok(devices) => devices,
            Err(error) => {
                failed("devices", &error);
                return Vec::new();
            }
        };
        let heard = (key(sent.signing), key(sent.agreement), sent.first_hand);
        let ours = judge.sender(&sent.user, heard, identity.as_ref(), devices.values());
        // matrix-sdk names a person, and may hold them for verified too.
        let agrees = if sent.verified {
            ours == Sender::Verified
        } else {
            ours != Sender::Unknown
        };
        differs(true, agrees, ("sender", sender_name(ours)))
    }

    /// A person's identity as it is stored.
    async fn identity(&self, user: &UserId) -> Option<UserIdentityData> {
        self.store
            .inner()
            .get_user_identity(user)
            .await
            .inspect_err(|error| failed("identity", error))
            .ok()?
    }
}

/// A random part of `most`; all of it where the system gives no randomness.
fn some_of(most: Duration) -> Duration {
    let mut random = [0_u8; 1];
    let random = getrandom::fill(&mut random).map_or(u8::MAX, |()| random[0]);
    most * u32::from(random) / u32::from(u8::MAX)
}

fn turn(after: Duration, differed: bool) -> Turn {
    Turn {
        due: Instant::now() + after,
        differed,
    }
}

/// `difference` where matrix-sdk alone says yes (OI-8).
fn differs(sdk: bool, ours: bool, difference: Difference) -> Vec<Difference> {
    match verdict(sdk, ours) {
        Verdict::Disagree => vec![difference],
        Verdict::Trusted | Verdict::NotTrusted => Vec::new(),
    }
}

/// The reason as the log has it.
pub(super) fn own_reason(refusal: OwnRefusal) -> &'static str {
    match refusal {
        OwnRefusal::OtherUser => "other_user",
        OwnRefusal::NotOneKey => "not_one_key",
        OwnRefusal::OtherPerson => "other_person",
        OwnRefusal::OtherComparison => "other_comparison",
        OwnRefusal::OtherKey => "other_key",
        OwnRefusal::OnlySent => "only_sent",
        OwnRefusal::NoEvidence => "no_evidence",
    }
}

fn give_reason(refusal: GiveRefusal) -> &'static str {
    match refusal {
        GiveRefusal::NoRule => "no_rule",
        GiveRefusal::Blocked => "blocked",
        GiveRefusal::NoOwnMaster => "no_own_master",
        GiveRefusal::NotOwn => "not_own",
        GiveRefusal::OwnerChanged => "owner_changed",
        GiveRefusal::NotSigned => "not_signed",
        GiveRefusal::NotVerified => "not_verified",
    }
}

fn sender_name(sender: Sender) -> &'static str {
    match sender {
        Sender::Verified => "verified",
        Sender::Changed => "changed",
        Sender::Signed => "signed",
        Sender::Unknown => "unknown",
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
