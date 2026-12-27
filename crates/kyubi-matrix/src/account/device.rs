// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Renaming this account's device (`PUT /devices/{deviceId}`), and taking
//! its name away, for the account manager's rename dialog
//! ([D23, D545](../../../docs/architecture.md#decision-records);
//! [verification.md §5](../../../docs/verification.md#5-device-name-generator);
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#user-agent-and-device-display-names)).
//!
//! kyubi sends no device name of its own. A name goes out only when the
//! user generated or typed it, after the dialog showed the spec's warning
//! that device names are public. [`offered_name`] draws two indices from
//! the operating system's random number generator for the core's
//! `generate`. Before a name is sent, [`rename_step`] asks the core's
//! `typed_permit` with the dialog's `NameAsk` and the strings the user
//! would not want to publish, collected here on the machine: the MXID's
//! localpart and server name from the client, the host name and the OS
//! user name from [`local_names`]. A flagged name is refused with the class
//! of what it holds, never the value, until the user confirms it; the
//! dialog asks.
//!
//! [`remove_name`] takes the name away, once the user has answered the
//! dialog's question about it. The core says what to read and what to send
//! (DN-20), and what may be said of the end (DN-21).
//!
//! The name is text the user chose, which leaves the machine for every
//! user who can query the account's keys: it is never logged, never put in
//! an error, and [`RenameCommand`]'s `Debug` gives only its length (D16;
//! the egress inventory's row 41).

use kyubi_core::device_name::{
    NameAsk, NameDialog, NameFlag, NamePermit, NameRefusal, RemovalAsk, RemovalOutcome,
    RemovalPermit, RemovalStep, generate, name_found, removal_permit, request_end, typed_permit,
};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::device::{get_device, update_device};
use matrix_sdk::ruma::{DeviceId, OwnedDeviceId};
use matrix_sdk::{Client, HttpError};
use tokio::sync::oneshot;

use super::devices::DeviceKey;
use super::rows::Keys;
use crate::fault::{self, Cause};
use crate::log_events;
use crate::storage::AcctId;

/// What a string the name was checked against is, by its place in the
/// list `typed_permit` is given.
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
    /// Every class, in the order of the list `typed_permit` is given.
    pub const ALL: [Avoided; 4] = [
        Avoided::Localpart,
        Avoided::ServerName,
        Avoided::HostName,
        Avoided::UserName,
    ];

    /// What a flag found the name to hold.
    pub fn of(flag: &NameFlag) -> Self {
        // DN-12: the entry is a position in the list, which `rename` builds
        // in `ALL`'s order, so the class is found.
        Self::ALL
            .get(flag.entry())
            .copied()
            .unwrap_or(Self::UserName)
    }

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
/// none of the name, and each says what the user can do instead.
#[derive(Debug, thiserror::Error)]
pub enum RenameError {
    /// The name was submitted in another account's dialog.
    #[error("it was typed for another account. Open the dialog again")]
    OtherAccount,
    /// The name is empty. The dialog asks whether to take the name away
    /// instead, so none comes here from it (DN-9, DN-18).
    #[error("no name was typed. To have none, choose \"Remove the name\"")]
    Empty,
    /// The name is white space alone, which looks like none and is one.
    #[error("it is only spaces. To have no name, leave the field empty")]
    Blank,
    /// The name is longer than the core's `TYPED_NAME_MAX`.
    #[error("it is too long. Use a shorter one, of 64 plain letters at most")]
    TooLong,
    /// The name holds one of the strings it was checked against, and the
    /// user has not confirmed it (DN-12). The dialog takes the flag back.
    #[error("it holds your {}", Avoided::of(.0).text())]
    Flagged(NameFlag),
    /// The client has no session, so no device to rename.
    #[error("the account is not logged in")]
    NoSession,
    /// The homeserver refused, or the request failed.
    #[error("the homeserver refused or did not answer. Try again")]
    Request(#[source] Box<HttpError>),
}

impl RenameError {
    /// The written-out reason, for logs and snapshots.
    pub fn name(&self) -> &'static str {
        match self {
            Self::OtherAccount => "other_account",
            Self::Empty => "empty",
            Self::Blank => "blank",
            Self::TooLong => "too_long",
            Self::Flagged(_) => "flagged",
            Self::NoSession => "no_session",
            Self::Request(_) => "request",
        }
    }
}

impl From<NameRefusal> for RenameError {
    fn from(refusal: NameRefusal) -> Self {
        match refusal {
            NameRefusal::OtherAccount => Self::OtherAccount,
            NameRefusal::Empty => Self::Empty,
            NameRefusal::Blank => Self::Blank,
            NameRefusal::TooLong => Self::TooLong,
            NameRefusal::Flagged(flag) => Self::Flagged(flag),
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
    /// The name the user typed or generated, as the dialog submitted it.
    pub ask: NameAsk,
    /// Answered when renamed, or refused.
    pub done: oneshot::Sender<RenameOutcome>,
}

impl std::fmt::Debug for RenameCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenameCommand")
            .field("name_chars", &self.ask.name().chars().count())
            .field("confirmed", &self.ask.confirmed())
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

/// A device's name to take away.
#[derive(Debug)]
pub struct RemoveNameCommand {
    /// The device, by the number the account's list gave it; none for this
    /// one.
    pub device: Option<DeviceKey>,
    /// The user's answer to the dialog's question.
    pub ask: RemovalAsk,
    /// Answered with what became of the name.
    pub done: oneshot::Sender<RemovalOutcome>,
}

/// The turns of an account's renames and removals: each waits for the one
/// asked for before it, so that a removal's last step can't meet a newer
/// name of the user's (D545). A turn is given out where the command is
/// taken, since two tasks may begin in either order.
#[derive(Debug, Default)]
pub struct Turns {
    /// Dropped by the last turn given out when it is over.
    last: Option<oneshot::Receiver<()>>,
}

/// One turn of [`Turns`].
#[derive(Debug)]
pub struct Turn {
    before: Option<oneshot::Receiver<()>>,
    over: oneshot::Sender<()>,
}

impl Turns {
    /// The turn after all those given out so far.
    pub fn give(&mut self) -> Turn {
        let (over, ends) = oneshot::channel();
        Turn {
            before: self.last.replace(ends),
            over,
        }
    }
}

impl Turn {
    /// Waits for the turn before this one to end. This one lasts until the
    /// answer is dropped.
    pub async fn come(self) -> oneshot::Sender<()> {
        if let Some(before) = self.before {
            let _dropped = before.await;
        }
        self.over
    }
}

/// The account as the core's permits know it.
fn core_acct(acct: AcctId) -> kyubi_core::key_pool::AcctId {
    kyubi_core::key_pool::AcctId::new(acct.as_u128())
}

/// The core's rename dialog for a device of `acct`, at its warning.
pub fn name_dialog(acct: AcctId) -> NameDialog {
    NameDialog::open(core_acct(acct))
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
/// a rename (D18), which is the core's `typed_permit`. `avoid` is the list
/// in [`Avoided::ALL`]'s order.
///
/// # Errors
///
/// Why the core refuses the name.
pub fn rename_step(
    ask: NameAsk,
    actor: AcctId,
    avoid: &[String],
) -> Result<NamePermit, RenameError> {
    typed_permit(ask, core_acct(actor), avoid).map_err(RenameError::from)
}

/// The ID of the device that is meant.
fn device_id(client: &Client, keys: &Keys, device: Option<DeviceKey>) -> Option<OwnedDeviceId> {
    match device {
        Some(key) => keys.device_id(key),
        None => client.device_id().map(ToOwned::to_owned),
    }
}

/// Renames one of the devices of the account `acct` through its own client,
/// when [`rename_step`] lets the name go, and answers. `local` is
/// [`local_names`]'s answer. Logs the outcome without the name.
pub async fn rename(
    client: &Client,
    acct: AcctId,
    keys: &Keys,
    command: RenameCommand,
    local: [String; 2],
) {
    let RenameCommand { device, ask, done } = command;
    let confirmed = ask.confirmed();
    let result = match (client.user_id(), device_id(client, keys, device)) {
        (Some(user), Some(device)) => {
            let [host, os_user] = local;
            let avoid = [
                user.localpart().to_owned(),
                user.server_name().to_string(),
                host,
                os_user,
            ];
            match rename_step(ask, acct, &avoid) {
                Ok(permit) => client
                    .rename_device(&device, permit.name())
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

/// Takes the name of one of the devices of the account `acct` away through
/// its own client (D545), with the core's permit, and answers what became
/// of it. Logs the outcome.
pub async fn remove_name(client: &Client, acct: AcctId, keys: &Keys, command: RemoveNameCommand) {
    let RemoveNameCommand { device, ask, done } = command;
    let outcome = match (
        device_id(client, keys, device),
        removal_permit(ask, core_acct(acct)),
    ) {
        (Some(device), Some(permit)) => carry_out(client, &device, permit).await,
        _ => RemovalOutcome::NotSent,
    };
    let name = removal_name(outcome);
    if outcome.name_gone() {
        tracing::info!(name: log_events::ACCOUNT_DEVICE_NAME_REMOVED, outcome = name);
    } else {
        tracing::warn!(name: log_events::ACCOUNT_DEVICE_NAME_NOT_REMOVED, error = name);
    }
    let _answered = done.send(outcome);
}

/// The written-out outcome of taking a name away, for logs.
fn removal_name(outcome: RemovalOutcome) -> &'static str {
    match outcome {
        RemovalOutcome::NoName { already: false } => "no_name",
        RemovalOutcome::NoName { already: true } => "had_no_name",
        RemovalOutcome::EmptyName { already: false } => "blank",
        RemovalOutcome::EmptyName { already: true } => "was_blank",
        RemovalOutcome::StillNamed => "still_named",
        RemovalOutcome::NotSent => "not_sent",
        RemovalOutcome::Unknown => "unknown",
    }
}

/// Does what each of the core's steps says until the last (DN-20). The SDK
/// sends nothing again by itself, but for a request the homeserver refused
/// for its expired token.
async fn carry_out(client: &Client, device: &DeviceId, permit: RemovalPermit) -> RemovalOutcome {
    let once = || RequestConfig::new().disable_retry();
    let mut step = permit.begin();
    loop {
        step = match step {
            RemovalStep::Read(read) => {
                let request = get_device::v3::Request::new(device.to_owned());
                let answer = client.send(request).with_request_config(once()).await;
                if let Err(error) = &answer {
                    fault::failed("device_name_read", error);
                }
                let found = answer.map(|a| name_found(a.device.display_name.as_deref()));
                read.answered(found.ok())
            }
            RemovalStep::Send(rename) => {
                let mut request = update_device::v3::Request::new(device.to_owned());
                request.display_name = rename.display_name().map(ToOwned::to_owned);
                let answer = client.send(request).with_request_config(once()).await;
                if let Err(error) = &answer {
                    fault::failed("device_name_remove", error);
                }
                rename.over(request_end(status(answer.map(|_| ()))))
            }
            RemovalStep::End(outcome) => return outcome,
        };
    }
}

/// The status of the homeserver's own answer, for the core. One without an
/// `errcode` may be a proxy's.
fn status(answer: Result<(), HttpError>) -> Option<u16> {
    match answer {
        Ok(()) => Some(200),
        Err(error) => {
            let refused = error.as_client_api_error()?;
            refused.error_kind()?;
            Some(refused.status_code.as_u16())
        }
    }
}
