// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account's devices as its homeserver lists them, for the account
//! manager ([D543](../../../docs/architecture.md#decision-records);
//! [accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#editing-an-account)).
//!
//! The list is asked for only when the user opens it or asks again. Who
//! vouches for each device is the account's own store's to say, and is read
//! again, without a request, when an identity changes (D1300). A
//! device goes to the window under a number ([`DeviceKey`]), never its ID.
//! Its name and the address it was last seen from are the server's text
//! and personal: neither is logged, and `Debug` shows neither. Signing
//! devices out and deactivating the account are `super::deed`'s.

use std::collections::HashMap;
use std::time::Duration;

use kyubi_core::account_edit::{SignOutWarnings, sign_out_warnings};
use kyubi_core::add_account::{PageStep, login_page};
use kyubi_core::device_trust::{DeviceTrust, device_trust};
use kyubi_core::egress::NetworkPolicy;
use matrix_sdk::Client;
use matrix_sdk::encryption::identities::{Device, UserDevices};
use matrix_sdk::encryption::recovery::RecoveryState;
use matrix_sdk::ruma::api::client::discovery::get_authorization_server_metadata::v1::{
    AccountManagementActionData, AuthorizationServerMetadata,
};
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::linked::{Of, number};
use super::person::{device_facts, own_identity, owner_identity};
use super::rows::Keys;
use super::url_parts;
use crate::fault;
use crate::log_events;

/// One of the account's devices, as the UI names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceKey(pub u64);

/// A device of the account.
#[derive(Clone, PartialEq, Eq)]
pub struct ListedDevice {
    /// The number of its ID that is the same in every run, by which the
    /// privacy dashboard knows it ([`OwnDevice::key`]).
    ///
    /// [`OwnDevice::key`]: super::exposure::OwnDevice::key
    pub number: u64,
    /// Its number.
    pub key: DeviceKey,
    /// Its name, as somebody gave it; the server's text. A blank one is not
    /// the same as none, since other users can tell them apart (D545).
    pub name: Option<String>,
    /// When it was last seen, in milliseconds since the Unix epoch.
    pub seen: Option<u64>,
    /// The address it was last seen from, as the server wrote it.
    pub address: Option<String>,
    /// Whether it is the device kyubi runs as.
    pub this: bool,
    /// Who vouches for it (D1300); none where the client knows no keys of it,
    /// as of a device that never set up encryption.
    pub trust: Option<DeviceTrust>,
}

impl std::fmt::Debug for ListedDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListedDevice")
            .field("key", &self.key)
            .field("named", &self.name.is_some())
            .field("this", &self.this)
            .field("trust", &self.trust)
            .finish_non_exhaustive()
    }
}

/// The account's devices, this one first, then the one seen last first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceList {
    /// The devices.
    pub devices: Vec<ListedDevice>,
    /// What signing others out may lose (AE-7).
    pub warnings: SignOutWarnings,
    /// Whether they are signed out on the server's account page (AE-12).
    pub by_page: bool,
}

/// What the account's own store says of its devices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceMarks {
    /// Who vouches for each device it knows keys of (D1300).
    pub trust: HashMap<DeviceKey, DeviceTrust>,
    /// What signing others out may lose (AE-7).
    pub warnings: SignOutWarnings,
}

/// The homeserver did not give what was asked. It holds no cause: the
/// request's errors can name the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the homeserver did not answer")]
pub struct NoAnswer;

/// What a page of the server's is opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageFor {
    /// The account's devices.
    Devices,
    /// Deactivating the account.
    Deactivation,
}

/// A command about the account's devices.
#[derive(Debug)]
pub enum DevicesCommand {
    /// Ask the homeserver for them.
    List {
        /// Answered with the list.
        done: oneshot::Sender<Result<DeviceList, NoAnswer>>,
    },
    /// Read again who vouches for them, from the account's own store alone.
    Marks {
        /// Answered with what it says.
        done: oneshot::Sender<DeviceMarks>,
    },
    /// Ask where the server's own account page is.
    Page {
        /// What it is opened for.
        page: PageFor,
        /// Answered with its address, or none where the server names none.
        done: oneshot::Sender<Result<Option<String>, NoAnswer>>,
    },
}

/// What may be done with the server's page at `address` for an account under
/// `policy` (AA-7, AA-8). Whether an earlier page was opened in Tor Browser
/// is not recorded, which counts as one that was.
#[must_use]
pub fn page_step(address: &str, policy: NetworkPolicy, require_tor: bool) -> PageStep {
    url_parts(address, "account page").map_or(PageStep::Refuse, |parts| {
        login_page(policy, require_tor, true, &parts)
    })
}

/// How long the homeserver may take over the list or the page's address.
const LIMIT: Duration = Duration::from_secs(30);

/// Whether the account was logged in by OAuth, whose devices only the
/// server's own page ends.
pub(super) fn by_page(client: &Client) -> bool {
    client.oauth().full_session().is_some()
}

/// Carries out `command`. `resetting` says that a reset of the account's
/// identity is under way, which has not given its recovery key out yet.
pub(super) async fn command(client: Client, keys: Keys, resetting: bool, command: DevicesCommand) {
    match command {
        DevicesCommand::List { done } => {
            let list = timeout(LIMIT, list(&client, &keys, resetting))
                .await
                .unwrap_or_else(|_| {
                    fault::failed_by("devices_list", "timeout");
                    Err(NoAnswer)
                });
            log_events::ended!(
                list.is_ok(), debug | warn,
                name: log_events::ACCOUNT_DEVICES_LISTED,
                ok = list.is_ok(),
                devices = list.as_ref().map_or(0, |list| list.devices.len())
            );
            let _answered = done.send(list);
        }
        DevicesCommand::Marks { done } => {
            let _answered = done.send(marks(&client, &keys, resetting).await);
        }
        DevicesCommand::Page { page, done } => {
            let address = timeout(LIMIT, page_address(&client, page))
                .await
                .unwrap_or_else(|_| {
                    fault::failed_by("devices_page", "timeout");
                    Err(NoAnswer)
                });
            let _answered = done.send(address);
        }
    }
}

pub(super) async fn list(
    client: &Client,
    keys: &Keys,
    resetting: bool,
) -> Result<DeviceList, NoAnswer> {
    let answer = client.devices().await.map_err(|error| {
        fault::failed("devices_list", &error);
        NoAnswer
    })?;
    let DeviceMarks { trust, warnings } = marks(client, keys, resetting).await;
    let mut devices: Vec<ListedDevice> = answer
        .devices
        .into_iter()
        .map(|device| {
            let key = keys.device(&device.device_id);
            ListedDevice {
                key,
                number: number(Of::Device, device.device_id.as_str()),
                this: client.device_id() == Some(&*device.device_id),
                trust: trust.get(&key).copied(),
                name: device.display_name,
                seen: device.last_seen_ts.map(|at| at.get().into()),
                address: device.last_seen_ip.filter(|at| !at.is_empty()),
            }
        })
        .collect();
    devices.sort_by_key(|device| (!device.this, std::cmp::Reverse(device.seen)));
    Ok(DeviceList {
        devices,
        warnings,
        by_page: by_page(client),
    })
}

/// What the account's own store says of its devices now.
pub(super) async fn marks(client: &Client, keys: &Keys, resetting: bool) -> DeviceMarks {
    let encryption = client.encryption();
    // As the removal's key-loss check reads it, without its question to the
    // server whether this is the last device.
    let backed_up = encryption.backups().are_enabled().await;
    let recovery_keeps_messages = if resetting {
        Some(false)
    } else {
        // What only this device has stays with it while another is signed out.
        super::removal::recovery_keeps_messages(
            encryption.recovery().state(),
            backed_up,
            Some(false),
        )
    };
    // The devices before the identity, so that one of an identity that comes
    // in between is not measured by the one before it.
    let this_device = encryption.get_own_device().await;
    let (known, identity) = match client.user_id() {
        Some(user) => (
            encryption.get_user_devices(user).await.ok(),
            encryption.get_user_identity(user).await.ok().flatten(),
        ),
        None => (None, None),
    };
    let own = own_identity(identity.as_ref());
    let owner = owner_identity(identity.as_ref());
    let trust = |device: &Device| {
        let this = client.device_id() == Some(device.device_id());
        device_trust(own, owner, device_facts(device, this, true))
    };
    let verified = match this_device {
        Ok(Some(device)) => Some(trust(&device) == DeviceTrust::Verified),
        Ok(None) => Some(false),
        Err(_) => None,
    };
    let recovery_key = match encryption.recovery().state() {
        RecoveryState::Enabled | RecoveryState::Incomplete => Some(true),
        RecoveryState::Disabled => Some(false),
        RecoveryState::Unknown => None,
    };
    DeviceMarks {
        trust: known
            .iter()
            .flat_map(UserDevices::devices)
            .map(|device| (keys.device(device.device_id()), trust(&device)))
            .collect(),
        warnings: sign_out_warnings(recovery_keeps_messages, verified, recovery_key),
    }
}

/// Where the server's account page for `page` is, from the metadata of its
/// authorization server. Whether it is a page to open is the core's to say
/// (`kyubi_core::add_account::login_page`).
async fn page_address(client: &Client, page: PageFor) -> Result<Option<String>, NoAnswer> {
    let metadata = client.oauth().server_metadata().await.map_err(|error| {
        fault::failed("devices_page", &error);
        NoAnswer
    })?;
    Ok(address_in(&metadata, page))
}

/// [`page_address`], once the server answered.
fn address_in(metadata: &AuthorizationServerMetadata, page: PageFor) -> Option<String> {
    let action = match page {
        PageFor::Devices => AccountManagementActionData::DevicesList,
        PageFor::Deactivation => AccountManagementActionData::AccountDeactivate,
    };
    metadata
        .account_management_url_with_action(action)
        .map(String::from)
}
