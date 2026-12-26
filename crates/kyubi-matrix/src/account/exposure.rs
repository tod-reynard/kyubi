// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an account gives away about its user, for the privacy dashboard
//! ([D590, D591](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The privacy dashboard](../../../../docs/ui-and-keyboard.md#the-privacy-dashboard);
//! egress inventory rows 59 and 60).
//!
//! [`ExposureCommand::Read`] reads the account's own store and sends
//! nothing: the names and signatures of its devices, as the last key query
//! of the SDK gave them, and the rooms it is in, which it records for the
//! comparison with the user's other accounts (`super::linked`).
//! [`ExposureCommand::Check`] asks the homeserver, and is sent only for the
//! user's own act: the account's devices, its profile and the addresses
//! bound to it. [`ExposureCommand::ClearTimeZone`] takes the published time
//! zone off the profile.
//!
//! Names of devices, addresses and the time zone are what others can learn
//! of the user: they go to the window to be drawn, and into no `Debug`
//! output and no log.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kyubi_core::privacy_audit::devices::{self, DeviceSeen, Renewed};
use kyubi_core::privacy_audit::{DeviceName, name_kind};
use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::device::Device;
use matrix_sdk::ruma::profile::ProfileFieldName;
use matrix_sdk::ruma::thirdparty::Medium;
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::linked::{Linked, Of, number};
use crate::log_events;
use crate::storage::AcctId;

/// How long the homeserver may take over one question, the SDK's own
/// repeats included.
const LIMIT: Duration = Duration::from_secs(30);

/// The names a profile's time zone goes by: the specification's, and the
/// one it had before.
const TIME_ZONE: [&str; 2] = ["m.tz", "us.cloke.msc4175.tz"];

/// A command of the dashboard's.
#[derive(Debug)]
pub enum ExposureCommand {
    /// Read what the account's store has. Sends nothing.
    Read {
        /// Answered with its devices, and dropped where the store could not
        /// be read.
        done: oneshot::Sender<Vec<OwnDevice>>,
    },
    /// Ask the homeserver what it has.
    Check {
        /// Answered with what came.
        done: oneshot::Sender<Checked>,
    },
    /// Take the time zone off the profile.
    ClearTimeZone {
        /// Answered with whether the homeserver did.
        done: oneshot::Sender<bool>,
    },
}

/// One of the account's own devices.
#[derive(Clone, PartialEq, Eq)]
pub struct OwnDevice {
    /// The number of its ID, the same in every run.
    pub key: u64,
    /// The number of its ID with its name: another name is another number.
    pub named: u64,
    /// Its public name, if it has one.
    pub name: Option<String>,
    /// What the name gives away.
    pub kind: DeviceName,
    /// When the homeserver last saw it, in milliseconds since the Unix
    /// epoch; none where the store alone was read.
    pub seen: Option<u64>,
    /// The address the homeserver says it came from.
    pub address: Option<String>,
    /// Whether it is the device kyubi runs as.
    pub this: bool,
    /// Whether the account's identity signed it; none where kyubi does not
    /// know the identity.
    pub signed: Option<bool>,
}

impl std::fmt::Debug for OwnDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnDevice")
            .field("kind", &self.kind)
            .field("this", &self.this)
            .field("signed", &self.signed)
            .finish_non_exhaustive()
    }
}

/// An address bound to the account.
#[derive(Clone, PartialEq, Eq)]
pub struct Bound {
    /// Whether it is a phone number; else an email address.
    pub phone: bool,
    /// The address.
    pub address: String,
}

impl std::fmt::Debug for Bound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bound")
            .field("phone", &self.phone)
            .finish_non_exhaustive()
    }
}

/// What the homeserver answered. Each part is none where it did not.
#[derive(Clone, PartialEq, Eq)]
pub struct Checked {
    /// When, in milliseconds since the Unix epoch.
    pub at: u64,
    /// The account's devices.
    pub devices: Option<Vec<OwnDevice>>,
    /// The devices its own store had at that time, against which [`renewed`]
    /// tells what the store heard later.
    pub stored: Vec<OwnDevice>,
    /// Whether the profile publishes a time zone. Which one is not told: the
    /// dashboard only says that it is there.
    pub time_zone: Option<bool>,
    /// The addresses bound to the account.
    pub bound: Option<Vec<Bound>>,
}

impl std::fmt::Debug for Checked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Checked")
            .field("devices", &self.devices.as_ref().map(Vec::len))
            .field("profile", &self.time_zone.is_some())
            .field("bound", &self.bound.as_ref().map(Vec::len))
            .finish_non_exhaustive()
    }
}

/// Carries out `command` for the account `acct`, whose client is `client`.
/// `local` is `super::device::local_names`'s answer.
pub async fn run(
    client: Client,
    acct: AcctId,
    linked: Option<Linked>,
    local: [String; 2],
    command: ExposureCommand,
) {
    match command {
        ExposureCommand::Read { done } => {
            if let Some(linked) = linked {
                let rooms = client.joined_rooms();
                linked.record_rooms(acct, rooms.iter().map(|room| room.room_id().as_str()));
            }
            if let Some(devices) = stored(&client, &local).await {
                let _gone = done.send(devices);
            }
        }
        ExposureCommand::Check { done } => {
            let (checked, name) = check(&client, &local).await;
            // The name read when the account started may be missing or old.
            if let (Some(linked), Some(DisplayName(name))) = (linked, name) {
                linked.record_name(acct, name.as_deref());
            }
            let answered =
                checked.devices.is_some() && checked.time_zone.is_some() && checked.bound.is_some();
            log_events::ended!(
                answered, debug | warn,
                name: log_events::ACCOUNT_EXPOSURE_CHECKED,
                devices = checked.devices.is_some(),
                profile = checked.time_zone.is_some(),
                bound = checked.bound.is_some()
            );
            let _gone = done.send(checked);
        }
        ExposureCommand::ClearTimeZone { done } => {
            let cleared = timeout(LIMIT, clear_time_zone(&client))
                .await
                .unwrap_or(false);
            log_events::ended!(
                cleared, info | warn,
                name: log_events::ACCOUNT_TIME_ZONE_CLEARED,
                ok = cleared
            );
            let _gone = done.send(cleared);
        }
    }
}

/// The shortest of the user's own words that is looked for in the names of
/// devices: a shorter one stands in every other name.
const SHORTEST: usize = 3;

/// The strings a device's name should not hold: the account's localpart and
/// server name, and the names of this computer and of its user.
fn own_words(client: &Client, local: &[String; 2]) -> Vec<String> {
    let user = client.user_id();
    user.into_iter()
        .flat_map(|user| [user.localpart().to_owned(), user.server_name().to_string()])
        .chain(local.iter().cloned())
        .filter(|word| word.chars().count() >= SHORTEST)
        .collect()
}

/// A device as the window gets it.
fn device(id: &str, name: Option<&str>, own: &[String]) -> OwnDevice {
    let name = name.map(str::trim).filter(|name| !name.is_empty());
    OwnDevice {
        key: number(Of::Device, id),
        named: number(
            Of::NamedDevice,
            &format!("{id}\0{}", name.unwrap_or_default()),
        ),
        name: name.map(ToOwned::to_owned),
        kind: name_kind(name, own),
        seen: None,
        address: None,
        this: false,
        signed: None,
    }
}

/// The homeserver's list of devices, brought up to date with what the
/// account's own store heard since: `then` is what the store had when the
/// homeserver was asked, and `now` what it has. Which devices those are, and
/// where the signature and the name of each come from, the core decides
/// (PD-15, PD-16).
#[must_use]
pub fn renewed(listed: &[OwnDevice], then: &[OwnDevice], now: &[OwnDevice]) -> Vec<OwnDevice> {
    let seen = |all: &[OwnDevice]| -> Vec<DeviceSeen> {
        let seen = all.iter().map(|device| DeviceSeen {
            key: device.key,
            named: device.named,
        });
        seen.collect()
    };
    let devices = devices::renewed(&seen(listed), &seen(then), &seen(now));
    let devices = devices.into_iter().filter_map(|device| match device {
        Renewed::New { at } => now.get(at).cloned(),
        Renewed::Listed { at, signed, named } => {
            let mut device = listed.get(at)?.clone();
            if let Some(after) = signed.and_then(|at| now.get(at)) {
                device.signed = after.signed;
            }
            if let Some(after) = named.and_then(|at| now.get(at)) {
                device.name.clone_from(&after.name);
                device.named = after.named;
                device.kind = after.kind;
            }
            Some(device)
        }
    });
    devices.collect()
}

/// The devices the store knows, this one first, then by name; none where it
/// cannot be read.
async fn stored(client: &Client, local: &[String; 2]) -> Option<Vec<OwnDevice>> {
    let user = client.user_id()?;
    let own = own_words(client, local);
    let encryption = client.encryption();
    let identity = matches!(encryption.get_user_identity(user).await, Ok(Some(_)));
    let known = encryption.get_user_devices(user).await.ok()?;
    let mut devices: Vec<OwnDevice> = known
        .devices()
        .map(|known| OwnDevice {
            this: client.device_id() == Some(known.device_id()),
            signed: identity.then(|| known.is_cross_signed_by_owner()),
            ..device(known.device_id().as_str(), known.display_name(), &own)
        })
        .collect();
    devices.sort_by(|a, b| (!a.this, &a.name, a.key).cmp(&(!b.this, &b.name, b.key)));
    Some(devices)
}

/// The display name in a profile, or that it has none.
struct DisplayName(Option<String>);

/// What the homeserver has, each part asked once, and the display name where
/// the profile came.
async fn check(client: &Client, local: &[String; 2]) -> (Checked, Option<DisplayName>) {
    let account = client.account();
    let (devices, profile, bound) = tokio::join!(
        timeout(LIMIT, client.devices()),
        timeout(LIMIT, account.fetch_user_profile()),
        timeout(LIMIT, account.get_3pids()),
    );
    let devices = match devices {
        Ok(Ok(answer)) => Some(listed(client, local, answer.devices).await),
        _ => None,
    };
    let profile = profile.ok().and_then(Result::ok);
    let time_zone = profile.as_ref().map(|profile| {
        TIME_ZONE.iter().any(|name| {
            let zone = profile.get(name).and_then(|zone| zone.as_str());
            zone.is_some_and(|zone| !zone.trim().is_empty())
        })
    });
    let name = profile.map(|profile| {
        let name = profile.get("displayname").and_then(|name| name.as_str());
        DisplayName(name.map(ToOwned::to_owned))
    });
    let bound = match bound {
        Ok(Ok(answer)) => Some(
            answer
                .threepids
                .into_iter()
                .map(|bound| Bound {
                    phone: bound.medium == Medium::Msisdn,
                    address: bound.address,
                })
                .collect(),
        ),
        _ => None,
    };
    let checked = Checked {
        at: now(),
        devices,
        stored: stored(client, local).await.unwrap_or_default(),
        time_zone,
        bound,
    };
    (checked, name)
}

/// The homeserver's list, with what the store knows of each device: this one
/// first, then the one seen last first. A device the store has no keys of
/// cannot be signed (D590).
async fn listed(client: &Client, local: &[String; 2], answer: Vec<Device>) -> Vec<OwnDevice> {
    let own = own_words(client, local);
    let encryption = client.encryption();
    let (identity, known) = match client.user_id() {
        Some(user) => (
            matches!(encryption.get_user_identity(user).await, Ok(Some(_))),
            encryption.get_user_devices(user).await.ok(),
        ),
        None => (false, None),
    };
    let mut devices: Vec<OwnDevice> = answer
        .into_iter()
        .map(|listed| OwnDevice {
            this: client.device_id() == Some(&*listed.device_id),
            signed: known.as_ref().filter(|_| identity).map(|known| {
                known
                    .get(&listed.device_id)
                    .is_some_and(|device| device.is_cross_signed_by_owner())
            }),
            seen: listed.last_seen_ts.map(|at| at.get().into()),
            address: listed.last_seen_ip.filter(|at| !at.trim().is_empty()),
            ..device(
                listed.device_id.as_str(),
                listed.display_name.as_deref(),
                &own,
            )
        })
        .collect();
    devices.sort_by_key(|device| (!device.this, std::cmp::Reverse(device.seen), device.key));
    devices
}

/// Takes the time zone off the profile under each name it has there, and
/// says whether none is left.
async fn clear_time_zone(client: &Client) -> bool {
    let account = client.account();
    let Ok(profile) = account.fetch_user_profile().await else {
        return false;
    };
    for name in TIME_ZONE {
        if profile.get(name).is_some()
            && account
                .delete_profile_field(ProfileFieldName::from(name))
                .await
                .is_err()
        {
            return false;
        }
    }
    true
}

/// Milliseconds since the Unix epoch.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or(0)
}
