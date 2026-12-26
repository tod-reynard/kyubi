// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Renaming this account's device (`PUT /devices/{deviceId}`), for the
//! account manager's rename dialog
//! ([D23](../../../docs/architecture.md#decision-records);
//! [verification.md §5](../../../docs/verification.md#5-device-name-generator);
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#user-agent-and-device-display-names)).
//!
//! kyubi sends no device name of its own. A name goes out only when the
//! user generated or typed it, after the dialog showed the spec's warning
//! that device names are public. [`offered_name`] draws two indices from
//! the operating system's random number generator for the core's
//! `generate`. Before a name is sent, [`rename_step`] runs it through the
//! core's `check_typed` against the strings the user would not want to
//! publish, collected here on the machine: the MXID's localpart and server
//! name from the client, the host name and the OS user name from
//! [`local_names`]. A flagged name is refused with the class of what it
//! holds, never the value, until the user confirms it; the dialog asks.
//!
//! The name is text the user chose, which leaves the machine for every
//! user who can query the account's keys: it is never logged, never put in
//! an error, and [`RenameCommand`]'s `Debug` gives only its length (D16;
//! the egress inventory's row 41).

use kyubi_core::device_name::{Verdict, check_typed, generate};
use matrix_sdk::Client;
use matrix_sdk::ruma::OwnedDeviceId;
use tokio::sync::oneshot;

use super::devices::DeviceKey;
use super::rows::Keys;
use crate::fault::{self, Cause};
use crate::log_events;

/// What a string the name was checked against is, by its place in the
/// list `check_typed` is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Avoided {
    /// The localpart of the account's MXID.
    Localpart,
    /// The account's server name.
    ServerName,
    /// The machine's host name.
    HostName,
    /// The operating system's user name.
    UserName,
}

impl Avoided {
    /// Every class, in the order of the list `check_typed` is given.
    pub const ALL: [Avoided; 4] = [
        Avoided::Localpart,
        Avoided::ServerName,
        Avoided::HostName,
        Avoided::UserName,
    ];

    /// The written-out class, for logs and snapshots.
    pub fn name(self) -> &'static str {
        match self {
            Self::Localpart => "localpart",
            Self::ServerName => "server_name",
            Self::HostName => "host_name",
            Self::UserName => "user_name",
        }
    }

    /// What the dialog calls it: "the name holds your ...".
    pub fn text(self) -> &'static str {
        match self {
            Self::Localpart => "user name on this account",
            Self::ServerName => "homeserver's name",
            Self::HostName => "computer's name",
            Self::UserName => "user name on this computer",
        }
    }
}

/// Why a device was not renamed. The messages name no identifier and hold
/// none of the name.
#[derive(Debug, thiserror::Error)]
pub enum RenameError {
    /// The name is empty. An empty name is stored and shown to other users
    /// as one, so it is never sent (privacy-and-security.md, the checklist).
    #[error("the name is empty")]
    Empty,
    /// The name holds one of the strings it was checked against, and the
    /// user has not confirmed it (the core's `check_typed`, DN-6).
    #[error("the name holds your {}", .0.text())]
    Flagged(Avoided),
    /// The client has no session, so no device to rename.
    #[error("the account is not logged in")]
    NoSession,
    /// The homeserver refused, or the request failed.
    #[error("the device could not be renamed")]
    Request(#[source] Box<matrix_sdk::HttpError>),
}

impl RenameError {
    /// The written-out reason, for logs and snapshots.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Flagged(_) => "flagged",
            Self::NoSession => "no_session",
            Self::Request(_) => "request",
        }
    }
}

/// What a rename answers.
pub type RenameOutcome = Result<(), RenameError>;

/// A rename to carry out.
pub struct RenameCommand {
    /// The device, by the number the account's list gave it; none for this
    /// one.
    pub device: Option<DeviceKey>,
    /// The name the user typed or generated.
    pub name: String,
    /// Whether the user confirmed a name that was flagged. A flagged name
    /// is refused without it.
    pub confirmed: bool,
    /// Answered when renamed, or refused.
    pub done: oneshot::Sender<RenameOutcome>,
}

impl std::fmt::Debug for RenameCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenameCommand")
            .field("name_chars", &self.name.chars().count())
            .field("confirmed", &self.confirmed)
            .finish_non_exhaustive()
    }
}

/// A channel for a rename's answer.
pub fn rename_reply() -> (
    oneshot::Sender<RenameOutcome>,
    oneshot::Receiver<RenameOutcome>,
) {
    oneshot::channel()
}

/// A neutral name from the core's generator, from two indices drawn from
/// the operating system's random number generator: the low 32 bits of a
/// version-4 UUID, which `uuid` 1.29 fills with `getrandom` and none of
/// whose version or variant bits lie there. Nothing of the machine or the
/// account reaches the name (DN-1, DN-2).
pub fn offered_name() -> String {
    let [a, b, c, d, ..] = uuid::Uuid::new_v4().as_u128().to_le_bytes();
    generate(u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d]))
}

/// The machine's host name and the operating system's user name, in that
/// order, for the list a name is checked against. Asked of the operating
/// system through `kyubi-platform` (D35): on Windows `GetComputerNameExW`
/// (the DNS host name, not the 15-character `NetBIOS` name) and
/// `GetUserNameW`, elsewhere `gethostname` and the effective user's entry
/// of `getpwuid_r`. No environment variable is read, so a process started
/// with another `USERNAME` or `USER` still checks against the real names.
/// One that cannot be read is empty, which flags nothing (fail-open, as
/// the device-rename item of TODO.md says); white space around a name is
/// taken off.
pub fn local_names() -> [String; 2] {
    let read = |name: std::io::Result<String>| name.map_or_default(|text| text.trim().to_owned());
    [
        read(kyubi_platform::host_name()),
        read(kyubi_platform::user_name()),
    ]
}

/// Whether a name may be sent, before any request: the synchronous step of
/// a rename (D18). `avoid` is the list in [`Avoided::ALL`]'s order. The
/// verdict is the core's `check_typed`; a flagged name goes only when the
/// user confirmed it.
///
/// # Errors
///
/// [`RenameError::Empty`] for an empty name, and
/// [`RenameError::Flagged`] for a flagged one the user has not confirmed.
pub fn rename_step(name: &str, avoid: &[String], confirmed: bool) -> RenameOutcome {
    // TODO(TODO.md, the device-rename item): whether a name is fit to send
    // at all is not yet a core function.
    if name.is_empty() {
        return Err(RenameError::Empty);
    }
    match check_typed(name, avoid) {
        // DN-6: `at` is a position in `avoid`, which the actor builds in
        // `Avoided::ALL`'s order, so the class is found.
        Verdict::Flagged(at) if !confirmed => Err(RenameError::Flagged(
            Avoided::ALL.get(at).copied().unwrap_or(Avoided::UserName),
        )),
        Verdict::Flagged(_) | Verdict::Clear => Ok(()),
    }
}

/// The ID of the device that is renamed.
fn device_id(client: &Client, keys: &Keys, device: Option<DeviceKey>) -> Option<OwnedDeviceId> {
    match device {
        Some(key) => keys.device_id(key),
        None => client.device_id().map(ToOwned::to_owned),
    }
}

/// Renames one of the account's devices through its own client, when
/// [`rename_step`] lets the name go, and answers. `local` is
/// [`local_names`]'s answer. Logs the outcome without the name.
pub async fn rename(client: &Client, keys: &Keys, command: RenameCommand, local: [String; 2]) {
    let RenameCommand {
        device,
        name,
        confirmed,
        done,
    } = command;
    let result = match (client.user_id(), device_id(client, keys, device)) {
        (Some(user), Some(device)) => {
            let [host, os_user] = local;
            let avoid = [
                user.localpart().to_owned(),
                user.server_name().to_string(),
                host,
                os_user,
            ];
            match rename_step(&name, &avoid, confirmed) {
                Ok(()) => client
                    .rename_device(&device, &name)
                    .await
                    .map(|_| ())
                    .map_err(|e| RenameError::Request(Box::new(e))),
                Err(e) => Err(e),
            }
        }
        _ => Err(RenameError::NoSession),
    };
    match &result {
        Ok(()) => tracing::info!(name: log_events::ACCOUNT_DEVICE_RENAMED, confirmed),
        Err(e) => {
            let Cause { why, status, code } = fault::cause(e);
            tracing::warn!(
                name: log_events::ACCOUNT_DEVICE_RENAME_FAILED,
                error = e.name(),
                why,
                status,
                code
            );
        }
    }
    let _answered = done.send(result);
}
