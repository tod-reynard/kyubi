// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What cannot be taken back on the homeserver: signing the account's other
//! devices out, and deactivating the account
//! ([D543, D544](../../../docs/architecture.md#decision-records);
//! [verification.md §121](../../../docs/verification.md#121-editing-an-account)).
//!
//! Each runs in a task of its own with the core's [`Course`], which says
//! when a request goes out and what its answer means. The window sends the
//! user's moves and hears each stage; the task ends with the window's end of
//! either channel, except while a request is out, whose answer it still
//! waits for.
//!
//! A request goes out once, with matrix-sdk's own retries off: were it sent
//! again after an answer was lost, the second answer would hide what the
//! first did (AE-11). The password lives only until it is sent.

use kyubi_core::account_edit::{
    self as edit, Course, Deed, DeedAction, DeedEnd, DeedInput, DeedOutcome, DeedStage, ErrorCode,
    NoDevices, SignOut,
};
use kyubi_core::identity_reset::{AuthStage, authentication};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::OwnedDeviceId;
use matrix_sdk::ruma::api::client::account::deactivate;
use matrix_sdk::ruma::api::client::device::delete_devices;
use matrix_sdk::ruma::api::client::uiaa::{
    AuthData, AuthType, MatrixUserIdentifier, Password, UiaaInfo, UserIdentifier,
};
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::{Client, HttpError};
use secrecy::{ExposeSecret, SecretString};
use tokio::sync::{mpsc, oneshot};

use super::actor::Busy;
use super::devices::{self, DeviceKey};
use super::rows::Keys;
use crate::fault;
use crate::log_events;

/// What the user asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeedAsk {
    /// Sign one of `listed`, or all of them but this one, out.
    SignOut {
        /// The devices the user saw.
        listed: Vec<DeviceKey>,
        /// Which of them; none is all others.
        one: Option<DeviceKey>,
    },
    /// Deactivate the account, for good.
    Deactivate,
}

impl DeedAsk {
    const fn deed(&self) -> Deed {
        match self {
            Self::SignOut { .. } => Deed::SignOutDevices,
            Self::Deactivate => Deed::Deactivate,
        }
    }
}

/// A move of the user's.
pub enum DeedMove {
    /// The question was answered with yes, and with the word typed into it.
    Confirm {
        /// The text of the question's field.
        typed: String,
        /// Whether the server is asked to hide the account's messages from
        /// people who join their rooms later; read only of a deactivation.
        erase: bool,
    },
    /// The account's password.
    Password(SecretString),
    /// The user went back.
    Cancel,
}

impl DeedMove {
    /// The password `text`.
    #[must_use]
    pub fn password(text: String) -> Self {
        Self::Password(text.into())
    }
}

impl std::fmt::Debug for DeedMove {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Confirm { .. } => "Confirm",
            Self::Password(_) => "Password",
            Self::Cancel => "Cancel",
        })
    }
}

/// Why a deed did not begin. Nothing was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoDeed {
    /// The server does not say which of the devices is this one.
    #[error("the list does not say which device is this one")]
    OwnMissing,
    /// This device is signed out by removing the account.
    #[error("this device is signed out by removing the account from Kyubi")]
    OwnChosen,
    /// There is no such device, or no other.
    #[error("there is no other device")]
    NoneListed,
    /// The server's account page does it.
    #[error("the account is managed on its server's own page")]
    ByPage,
    /// Another one runs.
    #[error("another change to the account is not finished")]
    Busy,
}

impl From<NoDevices> for NoDeed {
    fn from(why: NoDevices) -> Self {
        match why {
            NoDevices::OwnMissing => Self::OwnMissing,
            NoDevices::OwnChosen => Self::OwnChosen,
            NoDevices::NoneListed => Self::NoneListed,
        }
    }
}

/// Asks for a deed. Nothing is sent before a [`DeedMove::Confirm`].
#[derive(Debug)]
pub struct DeedCommand {
    /// What is asked for.
    pub ask: DeedAsk,
    /// The user's moves.
    pub moves: mpsc::UnboundedReceiver<DeedMove>,
    /// Where each stage after the first goes.
    pub stages: mpsc::UnboundedSender<DeedStage>,
    /// Answered at once: whether it began, at [`DeedStage::Asked`].
    pub begun: oneshot::Sender<Result<(), NoDeed>>,
}

/// The window's end of a deed.
pub struct DeedLine {
    /// Takes the user's moves.
    pub moves: mpsc::UnboundedSender<DeedMove>,
    /// Gives each stage.
    pub stages: mpsc::UnboundedReceiver<DeedStage>,
    /// Whether it began.
    pub begun: oneshot::Receiver<Result<(), NoDeed>>,
}

/// A command for `ask`, and the window's end of it.
#[must_use]
pub fn deed_line(ask: DeedAsk) -> (DeedCommand, DeedLine) {
    let (moves, moves_rx) = mpsc::unbounded_channel();
    let (stages, stages_rx) = mpsc::unbounded_channel();
    let (begun, begun_rx) = oneshot::channel();
    (
        DeedCommand {
            ask,
            moves: moves_rx,
            stages,
            begun,
        },
        DeedLine {
            moves,
            stages: stages_rx,
            begun: begun_rx,
        },
    )
}

/// The stage's name in logs and snapshots.
#[must_use]
pub const fn stage_name(stage: DeedStage) -> &'static str {
    match stage {
        DeedStage::Asked => "asked",
        DeedStage::Sent => "sent",
        DeedStage::Password { wrong: false } => "password",
        DeedStage::Password { wrong: true } => "wrong_password",
        DeedStage::SentWithPassword => "sent_with_password",
        DeedStage::Ended(DeedOutcome::Done) => "done",
        DeedStage::Ended(DeedOutcome::Refused) => "refused",
        DeedStage::Ended(DeedOutcome::NoWay) => "no_way",
        DeedStage::Ended(DeedOutcome::Unknown) => "unknown",
        DeedStage::Ended(DeedOutcome::Cancelled) => "cancelled",
    }
}

const fn deed_name(deed: Deed) -> &'static str {
    match deed {
        Deed::SignOutDevices => "sign_out_devices",
        Deed::Deactivate => "deactivate",
    }
}

/// What a deed's request says, its authentication aside.
enum What {
    SignOut(Vec<OwnedDeviceId>),
    Deactivate { erase: bool },
}

/// A deed that began.
pub(super) struct Running {
    client: Client,
    what: What,
    course: Course,
    busy: Busy,
    moves: mpsc::UnboundedReceiver<DeedMove>,
    stages: mpsc::UnboundedSender<DeedStage>,
}

/// Begins what `command` asks for, unless `busy` says that another runs.
/// Answers the caller either way. `counter` is raised while a request is
/// out.
pub(super) fn begin(
    client: &Client,
    keys: &Keys,
    busy: bool,
    counter: Busy,
    command: DeedCommand,
) -> Option<Running> {
    let DeedCommand {
        ask,
        moves,
        stages,
        begun,
    } = command;
    match beginning(client, keys, busy, &ask) {
        Ok((course, what)) => {
            // A window that is gone has no more moves, which ends the task.
            let _told = begun.send(Ok(()));
            Some(Running {
                client: client.clone(),
                what,
                course,
                busy: counter,
                moves,
                stages,
            })
        }
        Err(why) => {
            let _told = begun.send(Err(why));
            None
        }
    }
}

fn beginning(
    client: &Client,
    keys: &Keys,
    busy: bool,
    ask: &DeedAsk,
) -> Result<(Course, What), NoDeed> {
    if busy {
        return Err(NoDeed::Busy);
    }
    // Whether the page is known is asked for by itself.
    let way = edit::way(devices::by_page(client), true);
    let course = edit::begin(ask.deed(), way).ok_or(NoDeed::ByPage)?;
    let what = match ask {
        DeedAsk::Deactivate => What::Deactivate { erase: false },
        DeedAsk::SignOut { listed, one } => {
            let rows: Vec<edit::ListedDevice> = listed
                .iter()
                .map(|key| edit::ListedDevice {
                    number: key.0,
                    own: keys.device_id(*key).as_deref() == client.device_id(),
                })
                .collect();
            let which = one.map_or(SignOut::Others, |key| SignOut::One(key.0));
            let chosen = edit::devices_to_sign_out(&rows, which)?;
            let ids: Option<Vec<OwnedDeviceId>> = chosen
                .into_iter()
                .map(|number| keys.device_id(DeviceKey(number)))
                .collect();
            What::SignOut(ids.ok_or(NoDeed::NoneListed)?)
        }
    };
    Ok((course, what))
}

impl Running {
    /// Carries the deed out, a move at a time, until it ends or the window
    /// has no more moves.
    pub(super) async fn run(mut self) {
        let mut session = None;
        while let Some(by_user) = self.moves.recv().await {
            let mut password = None;
            let input = match &by_user {
                DeedMove::Confirm { typed, .. } => DeedInput::Confirm { typed },
                DeedMove::Password(_) => DeedInput::PasswordGiven,
                DeedMove::Cancel => DeedInput::Cancel,
            };
            let (course, action) = edit::step(self.course, input);
            self.course = course;
            match by_user {
                DeedMove::Password(text) => password = Some(text),
                // As it stood when the core took the yes.
                DeedMove::Confirm { erase: asked, .. } if action.is_some() => {
                    if let What::Deactivate { erase } = &mut self.what {
                        *erase = asked;
                    }
                }
                DeedMove::Confirm { .. } | DeedMove::Cancel => {}
            }
            let _busy = action.is_some().then(|| self.busy.raise());
            self.tell();
            if let Some(action) = action {
                let auth = match action {
                    DeedAction::Send(_) => None,
                    DeedAction::SendWithPassword(_) => {
                        password.and_then(|text| self.auth(&text, session.take()))
                    }
                };
                let end = send(&self.client, &self.what, auth, &mut session).await;
                (self.course, _) = edit::step(self.course, DeedInput::Answer(end));
                // What the user did while the request was out counts for
                // nothing (AE-9).
                while self.moves.try_recv().is_ok() {}
                self.tell();
            }
            if matches!(self.course.stage(), DeedStage::Ended(_)) {
                return;
            }
        }
    }

    fn tell(&self) {
        let stage = self.course.stage();
        let failed = matches!(
            stage,
            DeedStage::Ended(DeedOutcome::Refused | DeedOutcome::NoWay | DeedOutcome::Unknown)
        );
        log_events::ended!(
            !failed, info | warn,
            name: log_events::ACCOUNT_DEED,
            deed = deed_name(self.course.deed()),
            stage = stage_name(stage)
        );
        let _told = self.stages.send(stage);
    }

    /// The password as the server's challenge wants it.
    fn auth(&self, password: &SecretString, session: Option<String>) -> Option<AuthData> {
        let user = self.client.user_id()?;
        let user = UserIdentifier::Matrix(MatrixUserIdentifier::new(user.to_string()));
        let mut auth = Password::new(user, password.expose_secret().to_owned());
        auth.session = session;
        Some(AuthData::Password(auth))
    }
}

/// Sends the request once and says how it ended. The session of a challenge
/// goes to `session`, for the next request.
async fn send(
    client: &Client,
    what: &What,
    auth: Option<AuthData>,
    session: &mut Option<String>,
) -> DeedEnd {
    let once = RequestConfig::new().disable_retry();
    let answer = match what {
        What::SignOut(devices) => {
            let mut request = delete_devices::v3::Request::new(devices.clone());
            request.auth = auth;
            let sent = client.send(request).with_request_config(once).await;
            sent.map(|_done| ())
        }
        What::Deactivate { erase } => {
            let mut request = deactivate::v3::Request::new();
            request.auth = auth;
            request.erase = *erase;
            let sent = client.send(request).with_request_config(once).await;
            sent.map(|_done| ())
        }
    };
    match answer {
        Ok(()) => DeedEnd::Done,
        Err(error) => {
            if let Some(info) = error.as_uiaa_response() {
                session.clone_from(&info.session);
            } else {
                fault::failed("deed", &error);
            }
            end_of(&error)
        }
    }
}

/// How a request that did not succeed ended, as the core reads it (AE-11).
/// Only an answer with an `errcode` is the homeserver's own word.
fn end_of(error: &HttpError) -> DeedEnd {
    if let Some(info) = error.as_uiaa_response() {
        return DeedEnd::Wants(authentication(false, &flows(info)));
    }
    let Some(answer) = error.as_client_api_error() else {
        return DeedEnd::NoAnswer;
    };
    let Some(kind) = answer.error_kind() else {
        return DeedEnd::NoAnswer;
    };
    DeedEnd::Error {
        status: answer.status_code.as_u16(),
        code: match kind {
            ErrorKind::UnknownToken(_) => ErrorCode::UnknownToken,
            ErrorKind::UserDeactivated => ErrorCode::UserDeactivated,
            _ => ErrorCode::Other,
        },
    }
}

/// The ways a challenge offers, for `kyubi_core::identity_reset`.
pub(super) fn flows(info: &UiaaInfo) -> Vec<Vec<AuthStage>> {
    info.flows
        .iter()
        .map(|flow| {
            let stages = flow.stages.iter();
            stages
                .map(|stage| AuthStage {
                    password: *stage == AuthType::Password,
                    completed: info.completed.contains(stage),
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests;
