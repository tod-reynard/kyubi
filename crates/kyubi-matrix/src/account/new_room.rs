// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Creating a room or a space from the navigator
//! ([D177](../../../../docs/architecture.md#decision-records); inventory
//! row 49).
//!
//! `create` is the one call of the SDK's `create_room` for a room the
//! user names; a direct chat is `super::links::start_dm`. It goes to the
//! account's own homeserver, on the account's own client, only when the
//! user presses the dialog's button. The room is invite-only and unlisted,
//! has no address and invites nobody, and the homeserver chooses its
//! version. Its name is a state event, which the homeserver can read unless
//! the user has the room's state encrypted: the dialog says so. `request` is
//! what is sent.
//!
//! A room whose state is encrypted
//! ([D1093](../../../../docs/architecture.md#decision-records)) is created
//! without its name, which follows encrypted. It is a room without a name
//! where that fails, and the user is told: nothing sends the name in the
//! clear, or later by itself.
//!
//! A creation is never sent twice by itself: the SDK does not retry it,
//! and one that brought no answer is reported as unclear, since the
//! homeserver may have made the room.

use std::time::Duration;

use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::room::Visibility;
use matrix_sdk::ruma::api::client::room::create_room::RoomPowerLevelsContentOverride;
use matrix_sdk::ruma::api::client::room::create_room::v3::{CreationContent, Request, RoomPreset};
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::room::encryption::RoomEncryptionEventContent;
use matrix_sdk::ruma::events::room::name::RoomNameEventContent;
use matrix_sdk::ruma::events::{InitialStateEvent, StateEventType};
use matrix_sdk::ruma::int;
use matrix_sdk::ruma::room::RoomType;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::{Client, Room};
use tokio::sync::oneshot;

use super::read_only::ReadOnly;
use super::rows::{Keys, RoomKey};
use super::state_writes::{Seals, send_state};
use crate::fault;
use crate::log_events;

/// How long the name of a new room may take to go out encrypted, with the
/// SDK's tries after the first.
const NAME_WAITS: Duration = Duration::from_secs(60);

/// What of a new room is encrypted, from its start and for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encrypts {
    /// Nothing.
    Nothing,
    /// Its messages.
    Messages,
    /// Its messages, and its name and what else of its state can be (D1093).
    MessagesAndState,
}

/// What to create.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewRoomKind {
    /// A room for messages.
    Room {
        /// What of it is encrypted.
        encrypts: Encrypts,
    },
    /// A space.
    Space,
}

/// A room or a space the user asked to create.
pub struct CreateRoom {
    /// Its name, as the user typed it, without the blanks around it.
    pub name: String,
    /// What it is.
    pub kind: NewRoomKind,
    /// Answered with the room, or why there is none.
    pub done: oneshot::Sender<CreateOutcome>,
}

/// The name is the user's text, which no log or error shows.
impl std::fmt::Debug for CreateRoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreateRoom")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Why nothing was created, or why that is not known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CreateError {
    /// The request could not be written; nothing was sent.
    #[error("the request could not be written")]
    Request,
    /// The homeserver does not let this account create it.
    #[error("the homeserver does not let this account create it")]
    NotAllowed,
    /// The homeserver wants a pause first.
    #[error("the homeserver wants a pause before another try")]
    TooManyTries,
    /// The homeserver refused for another reason.
    #[error("the homeserver refused to create it")]
    Refused,
    /// No usable answer came back: the homeserver may have created it.
    #[error("no answer came back, and the homeserver may have created it")]
    Unclear,
    /// The room, or the account, is read-only (D350), or whether it is could
    /// not be read; nothing was sent.
    #[error(transparent)]
    HeldBack(#[from] super::read_only::HeldBack),
}

impl CreateError {
    /// The reason as a written-out word, for the log outline and the
    /// snapshot.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::NotAllowed => "not_allowed",
            Self::TooManyTries => "too_many_tries",
            Self::Refused => "refused",
            Self::Unclear => "unclear",
            Self::HeldBack(why) => why.name(),
        }
    }

    /// Converts the server's error code. `broken` says the server answered
    /// with its own fault (a 5xx status), which says nothing of whether it
    /// made the room, as no answer does.
    fn from_code(kind: Option<&ErrorKind>, broken: bool) -> Self {
        match kind {
            _ if broken => Self::Unclear,
            None => Self::Unclear,
            Some(ErrorKind::Forbidden) => Self::NotAllowed,
            Some(ErrorKind::LimitExceeded(_)) => Self::TooManyTries,
            Some(_) => Self::Refused,
        }
    }
}

/// What was created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Created {
    /// The room, joined.
    pub room: RoomKey,
    /// Whether it has its name: one that was to go out encrypted may not
    /// have.
    pub named: bool,
}

/// What a creation answers.
pub type CreateOutcome = Result<Created, CreateError>;

/// A channel for a creation's answer.
pub fn create_reply() -> (
    oneshot::Sender<CreateOutcome>,
    oneshot::Receiver<CreateOutcome>,
) {
    oneshot::channel()
}

/// What is asked of the homeserver.
///
/// A space asks for power level 100 to send messages in it, as the
/// specification recommends for spaces (Client-Server API, *Spaces*), since
/// clients do not show a space's messages.
fn request(name: &str, kind: NewRoomKind) -> Result<Request, serde_json::Error> {
    let mut request = Request::new();
    let encrypts = match kind {
        NewRoomKind::Room { encrypts } => encrypts,
        NewRoomKind::Space => Encrypts::Nothing,
    };
    if encrypts != Encrypts::MessagesAndState {
        request.name = Some(name.to_owned());
    }
    request.preset = Some(RoomPreset::PrivateChat);
    request.visibility = Visibility::Private;
    let encryption = RoomEncryptionEventContent::with_recommended_defaults();
    let encryption = match encrypts {
        Encrypts::Nothing => None,
        Encrypts::Messages => Some(encryption),
        Encrypts::MessagesAndState => Some(encryption.with_encrypted_state()),
    };
    let encryption = encryption.map(InitialStateEvent::with_empty_state_key);
    request.initial_state = encryption
        .iter()
        .map(InitialStateEvent::to_raw_any)
        .collect();
    if kind == NewRoomKind::Space {
        let mut content = CreationContent::new();
        content.room_type = Some(RoomType::Space);
        request.creation_content = Some(Raw::new(&content)?);
        let mut levels = RoomPowerLevelsContentOverride::new();
        levels.events_default = Some(int!(100));
        request.power_level_content_override = Some(Raw::new(&levels)?);
    }
    Ok(request)
}

/// Sends the creation (inventory row 49).
async fn send(client: &Client, name: &str, kind: NewRoomKind) -> Result<Room, CreateError> {
    let request = request(name, kind).map_err(|_unwritable| CreateError::Request)?;
    client.create_room(request).await.map_err(|error| {
        fault::failed("create_room", &error);
        let broken = error
            .as_client_api_error()
            .is_some_and(|e| e.status_code.is_server_error());
        CreateError::from_code(error.client_api_error_kind(), broken)
    })
}

/// Gives a room whose state is encrypted its name (D1092). Whether it has it.
async fn send_name(room: &Room, name: &str, gate: &ReadOnly) -> bool {
    let Ok(content) = Raw::new(&RoomNameEventContent::new(name.to_owned())) else {
        return false;
    };
    let state = (&StateEventType::RoomName, "");
    // The same name twice does no harm, unlike a room.
    let config = RequestConfig::short_retry();
    let sent = send_state(
        room,
        state,
        content.cast_unchecked(),
        Seals { on: true, gate },
        Some(config),
    );
    tokio::time::timeout(NAME_WAITS, sent)
        .await
        .is_ok_and(|sent| sent.is_ok())
}

/// Creates what `command` asks for, and answers it.
pub(super) async fn create(client: &Client, keys: &Keys, gate: &ReadOnly, command: CreateRoom) {
    let CreateRoom { name, kind, done } = command;
    let encrypts = Encrypts::MessagesAndState;
    let created = match send(client, &name, kind).await {
        Ok(room) => {
            let apart = kind == NewRoomKind::Room { encrypts };
            Ok(Created {
                room: keys.room(room.room_id()),
                named: !apart || send_name(&room, &name, gate).await,
            })
        }
        Err(error) => Err(error),
    };
    log_events::ended!(
        created.is_ok_and(|made| made.named), info | warn,
        name: log_events::ACCOUNT_ROOM_CREATED,
        space = kind == NewRoomKind::Space,
        outcome = match created {
            Ok(Created { named: true, .. }) => "created",
            Ok(Created { named: false, .. }) => "created_unnamed",
            Err(error) => error.name(),
        }
    );
    let _gone = done.send(created);
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::api::error::ErrorKind;
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk::test_utils::wiremock::ResponseTemplate;
    use serde_json::{Value, json};

    use super::super::rows::Keys;
    use super::{CreateError, CreateRoom, Encrypts, NewRoomKind, create, create_reply, request};
    use crate::account::read_only::ReadOnly;
    use crate::storage::AcctId;

    /// The parts of a request the homeserver reads, as JSON.
    fn sent(kind: NewRoomKind) -> Value {
        let request = request("Garden", kind).expect("a request");
        json!({
            "name": request.name,
            "preset": request.preset,
            "visibility": request.visibility,
            "initial_state": request.initial_state,
            "creation_content": request.creation_content,
            "power_level_content_override": request.power_level_content_override,
            "invite": request.invite,
            "is_direct": request.is_direct,
            "room_alias_name": request.room_alias_name,
            "room_version": request.room_version.is_some(),
            "topic": request.topic,
        })
    }

    /// The JSON every kind shares, with `change` over it.
    fn plain(change: &Value) -> Value {
        let mut all = json!({
            "name": "Garden",
            "preset": "private_chat",
            "visibility": "private",
            "initial_state": [],
            "creation_content": null,
            "power_level_content_override": null,
            "invite": [],
            "is_direct": false,
            "room_alias_name": null,
            "room_version": false,
            "topic": null,
        });
        if let (Some(all), Some(change)) = (all.as_object_mut(), change.as_object()) {
            all.extend(change.clone());
        }
        all
    }

    fn room(encrypts: Encrypts) -> NewRoomKind {
        NewRoomKind::Room { encrypts }
    }

    /// The name stays out of the request where it is to be encrypted (D1093).
    #[test]
    fn a_room_is_private_and_encrypted_as_the_user_chose() {
        let mut content = json!({
            "algorithm": "m.megolm.v1.aes-sha2",
            "rotation_period_ms": 604_800_000,
            "rotation_period_msgs": 100,
        });
        let encryption = |content: &Value| {
            json!([{
                "type": "m.room.encryption",
                "state_key": "",
                "content": content,
            }])
        };
        assert_eq!(
            sent(room(Encrypts::Messages)),
            plain(&json!({ "initial_state": encryption(&content) }))
        );
        content["io.element.msc4362.encrypt_state_events"] = json!(true);
        assert_eq!(
            sent(room(Encrypts::MessagesAndState)),
            plain(&json!({ "name": null, "initial_state": encryption(&content) }))
        );
        assert_eq!(sent(room(Encrypts::Nothing)), plain(&json!({})));
    }

    #[test]
    fn a_space_is_private_and_takes_no_messages_from_its_members() {
        assert_eq!(
            sent(NewRoomKind::Space),
            plain(&json!({
                "creation_content": { "type": "m.space" },
                "power_level_content_override": { "events_default": 100 },
            }))
        );
    }

    #[test]
    fn only_a_refusal_says_nothing_was_created() {
        assert_eq!(CreateError::from_code(None, false), CreateError::Unclear);
        assert_eq!(
            CreateError::from_code(Some(&ErrorKind::Unknown), true),
            CreateError::Unclear
        );
        assert_eq!(
            CreateError::from_code(Some(&ErrorKind::Forbidden), false),
            CreateError::NotAllowed
        );
        assert_eq!(
            CreateError::from_code(Some(&ErrorKind::InvalidParam), false),
            CreateError::Refused
        );
    }

    /// Row 49: a creation goes out once, whatever is answered, and only a
    /// refusal in the homeserver's own words says that nothing was made.
    #[tokio::test]
    async fn a_failed_creation_is_not_sent_again() {
        for (status, body, expected) in [
            (
                500,
                json!({ "errcode": "M_UNKNOWN", "error": "" }),
                CreateError::Unclear,
            ),
            (
                502,
                json!("no JSON of the specification's"),
                CreateError::Unclear,
            ),
            (
                429,
                json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "", "retry_after_ms": 1 }),
                CreateError::TooManyTries,
            ),
            (
                403,
                json!({ "errcode": "M_FORBIDDEN", "error": "" }),
                CreateError::NotAllowed,
            ),
        ] {
            let server = MatrixMockServer::new().await;
            let client = server.client_builder().build().await;
            server
                .mock_create_room()
                .respond_with(ResponseTemplate::new(status).set_body_json(body))
                .expect(1)
                .mount()
                .await;
            let (done, answer) = create_reply();
            let command = CreateRoom {
                name: "Garden".to_owned(),
                kind: NewRoomKind::Space,
                done,
            };
            let keys = Keys::default();
            let gate = ReadOnly::new(client.clone(), keys.clone(), AcctId::new_random(), None);
            create(&client, &keys, &gate, command).await;
            assert_eq!(answer.await.expect("answered"), Err(expected), "{status}");
        }
    }
}
