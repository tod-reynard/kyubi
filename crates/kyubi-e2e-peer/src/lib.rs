// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dev-only scripted Matrix peers and the harness fixture for end-to-end
//! tests ([testing-and-automation.md](../../docs/testing-and-automation.md#scripted-peers)).
//!
//! A [`Peer`] is another Matrix user driven by matrix-sdk itself, as
//! matrix-rust-sdk's own integration tests drive theirs. Peers talk only to
//! the throwaway harness homeserver on loopback; [`Fixture`] is the file the
//! seeder writes for the tests and `kyubi-ctl` to read.
//!
//! Peers are not kyubi: they build their `matrix_sdk::Client` with the SDK's
//! own constructor ([`Peer::build_client`]), which is the one sanctioned
//! `matrix_sdk::Client::builder` call outside
//! `kyubi_matrix::account::build_client`. That also makes a peer's requests
//! the reference for what a plain matrix-rust-sdk client sends (D23).

#![forbid(unsafe_code)]

use std::path::Path;
use std::time::Duration;

use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::config::SyncSettings;
use matrix_sdk::encryption::CrossSigningResetAuthType;
use matrix_sdk::encryption::verification::VerificationRequest;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters};
use matrix_sdk::room::MessagesOptions;
use matrix_sdk::ruma::api::client::account::register::v3::Request as RegisterRequest;
use matrix_sdk::ruma::api::client::room::create_room::v3::{
    CreationContent, Request as CreateRoomRequest, RoomPreset,
};
use matrix_sdk::ruma::api::client::uiaa::{
    AuthData, AuthType, MatrixUserIdentifier, Password, RegistrationToken, UserIdentifier,
};
use matrix_sdk::ruma::events::InitialStateEvent;
use matrix_sdk::ruma::events::key::verification::request::ToDeviceKeyVerificationRequestEvent;
use matrix_sdk::ruma::events::reaction::ReactionEventContent;
use matrix_sdk::ruma::events::relation::{Annotation, Thread};
use matrix_sdk::ruma::events::room::encryption::RoomEncryptionEventContent;
use matrix_sdk::ruma::events::room::history_visibility::{
    HistoryVisibility, RoomHistoryVisibilityEventContent,
};
use matrix_sdk::ruma::events::room::join_rules::RoomJoinRulesEventContent;
use matrix_sdk::ruma::events::room::message::{
    MessageType, OriginalSyncRoomMessageEvent, Relation, RoomMessageEventContent,
};
use matrix_sdk::ruma::events::space::child::SpaceChildEventContent;
use matrix_sdk::ruma::events::{
    AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
};
use matrix_sdk::ruma::room::{AllowRule, JoinRule, Restricted, RoomType};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    EventId, Int, OwnedEventId, OwnedRoomId, OwnedServerName, OwnedUserId, RoomId, UInt, UserId,
};
use matrix_sdk::sliding_sync::{SlidingSyncList, SlidingSyncMode, VersionBuilder};
use matrix_sdk::store::RoomLoadSettings;
use matrix_sdk::{Client, Room};
use tokio::sync::mpsc;

mod fixture;
pub mod leak;
pub mod relay;
pub mod scenario;
pub mod verify;

pub use fixture::{
    Fixture, FixtureError, FixtureRoom, FixtureUser, live_port, workspace_root, worktree_hash,
};

/// What a peer operation failed at. Messages name the step, never an
/// identifier or a server name.
#[derive(Debug, thiserror::Error)]
pub enum PeerError {
    /// The SDK refused to build the client, for example because the server
    /// does not advertise simplified sliding sync.
    #[error("matrix-sdk could not build the peer's client")]
    Build(#[source] matrix_sdk::ClientBuildError),
    /// Registration did not offer the registration-token stage.
    #[error("the homeserver's registration flows do not include m.login.registration_token")]
    NoTokenFlow,
    /// A request failed.
    #[error("the {step} request failed")]
    Request {
        /// The step that failed, a static name.
        step: &'static str,
        /// The SDK's error.
        #[source]
        source: Box<matrix_sdk::Error>,
    },
    /// A wait ran out of time.
    #[error("timed out waiting for {0}")]
    Timeout(&'static str),
    /// The room is not known to this peer's client.
    #[error("the room is not known to this peer")]
    UnknownRoom,
    /// The peer has no session.
    #[error("the peer is not logged in")]
    NoSession,
    /// A request body could not be encoded.
    #[error("the {0} could not be encoded")]
    Encode(&'static str),
    /// The peer's saved session could not be used: the step that failed
    /// (`parse`, `encode`, `write`, `clear` or `missing`).
    #[error("the peer's saved session failed at {0}")]
    Session(&'static str),
    /// Setting up recovery (secret storage and a key backup) failed.
    #[error("setting up recovery failed")]
    Recovery(#[source] Box<matrix_sdk::encryption::recovery::RecoveryError>),
    /// A verification step failed or the flow was cancelled: what went
    /// wrong, a static description.
    #[error("the verification failed: {0}")]
    Verification(&'static str),
}

impl PeerError {
    fn at(step: &'static str) -> impl FnOnce(matrix_sdk::Error) -> Self {
        move |source| Self::Request {
            step,
            source: Box::new(source),
        }
    }

    fn http(step: &'static str) -> impl FnOnce(matrix_sdk::HttpError) -> Self {
        move |source| Self::Request {
            step,
            source: Box::new(source.into()),
        }
    }
}

/// One scripted Matrix user with its own `Client`.
#[derive(Debug, Clone)]
pub struct Peer {
    client: Client,
}

impl Peer {
    /// The one place a peer's `matrix_sdk::Client` is built: the SDK's own
    /// builder, so its own reqwest client and its own default User-Agent,
    /// with simplified sliding sync discovered from `/versions` as kyubi does
    /// (D13). With `store`, the peer keeps its session and crypto state in a
    /// SQLite store there; without, in memory.
    ///
    /// # Errors
    ///
    /// [`PeerError::Build`] when the SDK refuses, including when the server
    /// does not advertise simplified sliding sync.
    #[expect(
        clippy::disallowed_methods,
        reason = "the sanctioned scripted-peer constructor (testing-and-automation.md, Test crates): \
                  peers use the SDK's own client, against the loopback harness only"
    )]
    pub async fn build_client(homeserver: &str, store: Option<&Path>) -> Result<Client, PeerError> {
        let mut builder = Client::builder()
            .homeserver_url(homeserver)
            .sliding_sync_version_builder(VersionBuilder::Discover);
        if let Some(dir) = store {
            builder = builder.sqlite_store(dir, None);
        }
        builder.build().await.map_err(PeerError::Build)
    }

    /// Registers `username` through the registration-token stage of
    /// user-interactive authentication, as the harness's tuwunel requires,
    /// and returns the peer logged in. It sends no device display name.
    ///
    /// The flow is the spec's: a first request without `auth` returns the
    /// server's flows and a session, and the second carries
    /// `m.login.registration_token` with that session (Q91).
    ///
    /// # Errors
    ///
    /// [`PeerError::NoTokenFlow`] when the server offers no token stage; a
    /// request error otherwise.
    pub async fn register(
        homeserver: &str,
        username: &str,
        password: &str,
        token: &str,
        store: Option<&Path>,
    ) -> Result<Self, PeerError> {
        let client = Self::build_client(homeserver, store).await?;
        let request = || {
            let mut request = RegisterRequest::new();
            request.username = Some(username.to_owned());
            request.password = Some(password.to_owned());
            request
        };
        let session = match client.matrix_auth().register(request()).await {
            // A server that registers without authentication; the harness
            // never runs one, but the peer is then logged in all the same.
            Ok(_) => return Ok(Self { client }),
            Err(err) => {
                let Some(info) = err.as_uiaa_response() else {
                    return Err(PeerError::at("register")(err));
                };
                let offers_token = info
                    .flows
                    .iter()
                    .any(|flow| flow.stages == [AuthType::RegistrationToken]);
                if !offers_token {
                    return Err(PeerError::NoTokenFlow);
                }
                info.session.clone()
            }
        };
        let mut stage = RegistrationToken::new(token.to_owned());
        stage.session = session;
        let mut request = request();
        request.auth = Some(AuthData::RegistrationToken(stage));
        client
            .matrix_auth()
            .register(request)
            .await
            .map_err(PeerError::at("register"))?;
        Ok(Self { client })
    }

    /// Logs in with a password, sending no device display name.
    ///
    /// # Errors
    ///
    /// When the client cannot be built or the login fails.
    pub async fn login(
        homeserver: &str,
        username: &str,
        password: &str,
        store: Option<&Path>,
    ) -> Result<Self, PeerError> {
        let client = Self::build_client(homeserver, store).await?;
        client
            .matrix_auth()
            .login_username(username, password)
            .send()
            .await
            .map_err(PeerError::at("login"))?;
        Ok(Self { client })
    }

    /// Opens the peer kept in `dir` across processes: its session in
    /// `dir/session.json` and its SQLite store, crypto state included, in
    /// `dir/store/`. The first call logs in with a password and saves the
    /// session; later calls restore it, so the peer keeps one device and its
    /// keys (testing-and-automation.md, Peer state between calls). The
    /// caller keeps `dir` owner-only and holds a lock on it while the peer
    /// is open.
    ///
    /// # Errors
    ///
    /// When the client cannot be built, the login fails, or the session
    /// file cannot be read or written.
    pub async fn open(
        homeserver: &str,
        username: &str,
        password: &str,
        dir: &Path,
    ) -> Result<Self, PeerError> {
        let store = dir.join("store");
        let saved = dir.join("session.json");
        // A session saved for another user (an earlier seed's, whose
        // localpart carried another run ID) is not this peer's.
        let session = std::fs::read_to_string(&saved)
            .ok()
            .map(|text| serde_json::from_str::<MatrixSession>(&text))
            .transpose()
            .map_err(|_parse| PeerError::Session("parse"))?
            .filter(|s| s.meta.user_id.localpart() == username);
        if let Some(session) = session {
            let client = Self::build_client(homeserver, Some(&store)).await?;
            client
                .matrix_auth()
                .restore_session(session, RoomLoadSettings::default())
                .await
                .map_err(PeerError::at("restore"))?;
            return Ok(Self { client });
        }
        // No usable session: a store left behind (by a half-finished
        // clean-up, or for another user) names another device, so it goes
        // before a fresh login.
        match std::fs::remove_dir_all(&store) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(PeerError::Session("clear"));
            }
            _ => {}
        }
        let client = Self::build_client(homeserver, Some(&store)).await?;
        client
            .matrix_auth()
            .login_username(username, password)
            .send()
            .await
            .map_err(PeerError::at("login"))?;
        let session = client
            .matrix_auth()
            .session()
            .ok_or(PeerError::Session("missing"))?;
        let text =
            serde_json::to_string(&session).map_err(|_encode| PeerError::Session("encode"))?;
        std::fs::write(&saved, text).map_err(|_write| PeerError::Session("write"))?;
        Ok(Self { client })
    }

    /// Reacts to `event` in `room` with `key`, such as an emoji.
    ///
    /// # Errors
    ///
    /// When the room is unknown or the request fails.
    pub async fn react(&self, room: &RoomId, event: &EventId, key: &str) -> Result<(), PeerError> {
        self.room(room)?
            .send(ReactionEventContent::new(Annotation::new(
                event.to_owned(),
                key.to_owned(),
            )))
            .await
            .map_err(PeerError::at("react"))?;
        Ok(())
    }

    /// Logs out, which deletes this peer's device on the server. The seeder
    /// uses it so an account kyubi later logs in to holds no stray device.
    ///
    /// # Errors
    ///
    /// When the request fails.
    pub async fn logout(&self) -> Result<(), PeerError> {
        self.client
            .matrix_auth()
            .logout()
            .await
            .map_err(PeerError::http("logout"))?;
        Ok(())
    }

    /// The SDK client, for steps this crate does not wrap.
    #[must_use]
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// This peer's user ID; `None` only if its session was removed.
    #[must_use]
    pub fn user_id(&self) -> Option<OwnedUserId> {
        self.client.user_id().map(ToOwned::to_owned)
    }

    /// Creates an unencrypted public room, which anyone may join.
    ///
    /// # Errors
    ///
    /// When the request fails.
    pub async fn create_public_room(&self, name: &str) -> Result<OwnedRoomId, PeerError> {
        let mut request = CreateRoomRequest::new();
        request.name = Some(name.to_owned());
        request.preset = Some(RoomPreset::PublicChat);
        let room = self
            .client
            .create_room(request)
            .await
            .map_err(PeerError::at("create-room"))?;
        Ok(room.room_id().to_owned())
    }

    /// Creates an unencrypted private room, inviting `invite`.
    ///
    /// # Errors
    ///
    /// When the request fails.
    pub async fn create_room(
        &self,
        name: &str,
        invite: &[OwnedUserId],
    ) -> Result<OwnedRoomId, PeerError> {
        let mut request = CreateRoomRequest::new();
        request.name = Some(name.to_owned());
        request.preset = Some(RoomPreset::PrivateChat);
        request.invite = invite.to_vec();
        let room = self
            .client
            .create_room(request)
            .await
            .map_err(PeerError::at("create-room"))?;
        Ok(room.room_id().to_owned())
    }

    /// Creates a private, encrypted room whose history every member may read
    /// (`shared` visibility, so MSC4268 shares it on invite), inviting
    /// `invite`.
    ///
    /// # Errors
    ///
    /// When the request fails.
    pub async fn create_encrypted_room(
        &self,
        name: &str,
        invite: &[OwnedUserId],
    ) -> Result<OwnedRoomId, PeerError> {
        let mut request = CreateRoomRequest::new();
        request.name = Some(name.to_owned());
        request.preset = Some(RoomPreset::PrivateChat);
        request.invite = invite.to_vec();
        request.initial_state = vec![
            InitialStateEvent::with_empty_state_key(
                RoomEncryptionEventContent::with_recommended_defaults(),
            )
            .to_raw_any(),
            InitialStateEvent::with_empty_state_key(RoomHistoryVisibilityEventContent::new(
                HistoryVisibility::Shared,
            ))
            .to_raw_any(),
        ];
        let room = self
            .client
            .create_room(request)
            .await
            .map_err(PeerError::at("create-room"))?;
        Ok(room.room_id().to_owned())
    }

    /// Creates an encrypted direct room named `name` with `user`, as
    /// `Client::create_dm` does (trusted private chat, `is_direct`, marked
    /// in this peer's `m.direct`), but named, so a test finds it in a room
    /// list.
    ///
    /// # Errors
    ///
    /// When the request fails.
    pub async fn create_direct_room(
        &self,
        name: &str,
        user: &UserId,
    ) -> Result<OwnedRoomId, PeerError> {
        let mut request = CreateRoomRequest::new();
        request.name = Some(name.to_owned());
        request.preset = Some(RoomPreset::TrustedPrivateChat);
        request.is_direct = true;
        request.invite = vec![user.to_owned()];
        request.initial_state = vec![
            InitialStateEvent::with_empty_state_key(
                RoomEncryptionEventContent::with_recommended_defaults(),
            )
            .to_raw_any(),
        ];
        let room = self
            .client
            .create_room(request)
            .await
            .map_err(PeerError::at("create-room"))?;
        Ok(room.room_id().to_owned())
    }

    /// Gives this peer a cross-signing identity, answering the server's
    /// password challenge: what a plain matrix-sdk client does when its user
    /// sets up encryption. Peers stay without one unless a test asks, so a
    /// peer's login remains the plain client's reference (D23). It syncs
    /// once first, which uploads the device's keys.
    ///
    /// # Errors
    ///
    /// When the sync or either bootstrap request fails.
    pub async fn bootstrap_cross_signing(&self, password: &str) -> Result<(), PeerError> {
        self.sync_once().await?;
        let encryption = self.client.encryption();
        let Err(err) = encryption.bootstrap_cross_signing(None).await else {
            return Ok(());
        };
        let Some(challenge) = err.as_uiaa_response() else {
            return Err(PeerError::at("cross-signing")(err));
        };
        let auth = self.password_for(password, challenge.session.clone())?;
        encryption
            .bootstrap_cross_signing(Some(auth))
            .await
            .map_err(PeerError::at("cross-signing"))
    }

    /// The answer to a homeserver that asks for the peer's `password`.
    fn password_for(&self, password: &str, session: Option<String>) -> Result<AuthData, PeerError> {
        let user = self.client.user_id().ok_or(PeerError::NoSession)?;
        let mut auth = Password::new(
            UserIdentifier::Matrix(MatrixUserIdentifier::new(user.to_string())),
            password.to_owned(),
        );
        auth.session = session;
        Ok(AuthData::Password(auth))
    }

    /// Replaces the peer's cross-signing identity with a new one, which
    /// signs this device, as somebody does who lost their devices.
    ///
    /// # Errors
    ///
    /// When the homeserver does not take the new keys.
    pub async fn reset_cross_signing(&self, password: &str) -> Result<(), PeerError> {
        let reset = self.client.encryption().reset_cross_signing().await;
        let Some(asked) = reset.map_err(PeerError::at("reset"))? else {
            return Ok(());
        };
        // The peer signs in by password, so it has no approval page to open.
        let CrossSigningResetAuthType::Uiaa(challenge) = asked.auth_type() else {
            return Err(PeerError::NoSession);
        };
        let auth = self.password_for(password, Some(challenge.session().to_owned()))?;
        // One call, which nothing cancels: it either uploads the keys or
        // fails.
        let _uploaded = asked.auth(auth).await.map_err(PeerError::at("reset"))?;
        Ok(())
    }

    /// Sets up recovery for the peer's user, as a plain matrix-sdk client's
    /// `Recovery::enable` does: secret storage on the homeserver holding the
    /// private cross-signing keys and the key backup's key, and a key
    /// backup. Bootstrap cross-signing first, so the keys are there to
    /// store. Returns the recovery key, which any later device of the user
    /// recovers with (`Recovery::recover`), so it is signed by the identity.
    ///
    /// # Errors
    ///
    /// [`PeerError::Recovery`] when the SDK refuses.
    pub async fn enable_recovery(&self) -> Result<String, PeerError> {
        self.client
            .encryption()
            .recovery()
            .enable()
            .await
            .map_err(|e| PeerError::Recovery(Box::new(e)))
    }

    /// Hands over every verification request this peer receives from now
    /// on: to-device requests from another device, and in-room requests
    /// (an `m.room.message` of msgtype `m.key.verification.request`) from
    /// another user. The peer must sync for them to arrive.
    #[must_use]
    pub fn verification_requests(&self) -> mpsc::UnboundedReceiver<VerificationRequest> {
        let (sender, receiver) = mpsc::unbounded_channel();
        let to_device = sender.clone();
        self.client.add_event_handler(
            move |event: ToDeviceKeyVerificationRequestEvent, client: Client| {
                let to_device = to_device.clone();
                async move {
                    if let Some(request) = client
                        .encryption()
                        .get_verification_request(&event.sender, &event.content.transaction_id)
                        .await
                    {
                        let _sent = to_device.send(request);
                    }
                }
            },
        );
        self.client.add_event_handler(
            move |event: OriginalSyncRoomMessageEvent, client: Client| {
                let in_room = sender.clone();
                async move {
                    if let MessageType::VerificationRequest(_) = &event.content.msgtype
                        && let Some(request) = client
                            .encryption()
                            .get_verification_request(&event.sender, &event.event_id)
                            .await
                    {
                        let _sent = in_room.send(request);
                    }
                }
            },
        );
        receiver
    }

    /// Creates a private space named `name` whose children are `children`,
    /// inviting `invite`. Each child gets an `m.space.child` state event
    /// with this peer's server as its `via`.
    ///
    /// # Errors
    ///
    /// When the peer has no session or the request fails.
    pub async fn create_space(
        &self,
        name: &str,
        invite: &[OwnedUserId],
        children: &[OwnedRoomId],
    ) -> Result<OwnedRoomId, PeerError> {
        let via = self
            .client
            .user_id()
            .map(|u| u.server_name().to_owned())
            .ok_or(PeerError::NoSession)?;
        let mut creation = CreationContent::new();
        creation.room_type = Some(RoomType::Space);
        let mut request = CreateRoomRequest::new();
        request.name = Some(name.to_owned());
        request.preset = Some(RoomPreset::PrivateChat);
        request.invite = invite.to_vec();
        request.creation_content =
            Some(Raw::new(&creation).map_err(|_json| PeerError::Encode("creation content"))?);
        request.initial_state = children
            .iter()
            .map(|child| {
                InitialStateEvent::new(
                    child.clone(),
                    SpaceChildEventContent::new(vec![via.clone()]),
                )
                .to_raw_any()
            })
            .collect();
        let room = self
            .client
            .create_room(request)
            .await
            .map_err(PeerError::at("create-space"))?;
        Ok(room.room_id().to_owned())
    }

    /// Lists `child` in `space`, with this peer's server as its `via`.
    ///
    /// # Errors
    ///
    /// When the peer has no session, the space is unknown or the request
    /// fails.
    pub async fn add_child(&self, space: &RoomId, child: &RoomId) -> Result<(), PeerError> {
        let via = self
            .client
            .user_id()
            .map(|u| u.server_name().to_owned())
            .ok_or(PeerError::NoSession)?;
        self.add_to_space(space, child, via).await
    }

    /// Creates a public space named `name`, which anyone may join and whose
    /// children anyone may page, whose children are `children`. Each child
    /// gets an `m.space.child` state event with this peer's server as its
    /// `via`.
    ///
    /// # Errors
    ///
    /// When the peer has no session or the request fails.
    pub async fn create_public_space(
        &self,
        name: &str,
        children: &[OwnedRoomId],
    ) -> Result<OwnedRoomId, PeerError> {
        let via = self
            .client
            .user_id()
            .map(|u| u.server_name().to_owned())
            .ok_or(PeerError::NoSession)?;
        let mut creation = CreationContent::new();
        creation.room_type = Some(RoomType::Space);
        let mut request = CreateRoomRequest::new();
        request.name = Some(name.to_owned());
        request.preset = Some(RoomPreset::PublicChat);
        request.creation_content =
            Some(Raw::new(&creation).map_err(|_json| PeerError::Encode("creation content"))?);
        request.initial_state = children
            .iter()
            .map(|child| {
                InitialStateEvent::new(
                    child.clone(),
                    SpaceChildEventContent::new(vec![via.clone()]),
                )
                .to_raw_any()
            })
            .collect();
        let room = self
            .client
            .create_room(request)
            .await
            .map_err(PeerError::at("create-space"))?;
        Ok(room.room_id().to_owned())
    }

    /// Sets `user`'s power level in a room this peer may change it in. It
    /// syncs once first, so the room's power levels are known.
    ///
    /// # Errors
    ///
    /// When the sync fails, the room is unknown or the request fails.
    pub async fn set_power(
        &self,
        room: &RoomId,
        user: &UserId,
        level: i32,
    ) -> Result<(), PeerError> {
        self.sync_once().await?;
        self.room(room)?
            .update_power_levels(vec![(user, Int::from(level))])
            .await
            .map_err(PeerError::at("power-levels"))?;
        Ok(())
    }

    /// Invites `user` to a room this peer is in.
    ///
    /// # Errors
    ///
    /// When the room is unknown or the request fails.
    pub async fn invite(&self, room: &RoomId, user: &UserId) -> Result<(), PeerError> {
        self.room(room)?
            .invite_user_by_id(user)
            .await
            .map_err(PeerError::at("invite"))
    }

    /// Joins a room this peer was invited to.
    ///
    /// # Errors
    ///
    /// When the request fails.
    pub async fn join(&self, room: &RoomId) -> Result<(), PeerError> {
        self.client
            .join_room_by_id(room)
            .await
            .map_err(PeerError::at("join"))?;
        Ok(())
    }

    /// Creates a room named `name` whose join rule lets people ask to join.
    ///
    /// # Errors
    ///
    /// When the request fails.
    pub async fn create_knock_room(&self, name: &str) -> Result<OwnedRoomId, PeerError> {
        let mut request = CreateRoomRequest::new();
        request.name = Some(name.to_owned());
        request.preset = Some(RoomPreset::PrivateChat);
        request.initial_state = vec![
            InitialStateEvent::with_empty_state_key(RoomJoinRulesEventContent::new(
                JoinRule::Knock,
            ))
            .to_raw_any(),
        ];
        let room = self
            .client
            .create_room(request)
            .await
            .map_err(PeerError::at("create-room"))?;
        Ok(room.room_id().to_owned())
    }

    /// Creates an encrypted room named `name` that the members of `space`
    /// may join by themselves (a `restricted` join rule), whose history is
    /// `shared`: what a room of a space usually is.
    ///
    /// # Errors
    ///
    /// When the request fails.
    pub async fn create_space_members_room(
        &self,
        name: &str,
        space: &RoomId,
    ) -> Result<OwnedRoomId, PeerError> {
        let rule = JoinRule::Restricted(Restricted::new(vec![AllowRule::room_membership(
            space.to_owned(),
        )]));
        let mut request = CreateRoomRequest::new();
        request.name = Some(name.to_owned());
        request.preset = Some(RoomPreset::PrivateChat);
        request.initial_state = vec![
            InitialStateEvent::with_empty_state_key(
                RoomEncryptionEventContent::with_recommended_defaults(),
            )
            .to_raw_any(),
            InitialStateEvent::with_empty_state_key(RoomHistoryVisibilityEventContent::new(
                HistoryVisibility::Shared,
            ))
            .to_raw_any(),
            InitialStateEvent::with_empty_state_key(RoomJoinRulesEventContent::new(rule))
                .to_raw_any(),
        ];
        let room = self
            .client
            .create_room(request)
            .await
            .map_err(PeerError::at("create-room"))?;
        Ok(room.room_id().to_owned())
    }

    /// Asks to join a room, with a reason.
    ///
    /// # Errors
    ///
    /// When the request fails.
    #[expect(
        clippy::disallowed_methods,
        reason = "a scripted peer asks as another client would"
    )]
    pub async fn knock(&self, room: &RoomId, reason: &str) -> Result<(), PeerError> {
        self.client
            .knock(room.to_owned().into(), Some(reason.to_owned()), Vec::new())
            .await
            .map_err(PeerError::at("knock"))?;
        Ok(())
    }

    /// Marks a room this peer has joined as direct in its own `m.direct`,
    /// with every other member as the room's target, as a client does when
    /// its user accepts a direct invite.
    ///
    /// # Errors
    ///
    /// When the room is unknown or a request fails.
    pub async fn mark_direct(&self, room: &RoomId) -> Result<(), PeerError> {
        self.room(room)?
            .set_is_direct(true)
            .await
            .map_err(PeerError::at("mark-direct"))
    }

    /// Pins an event in a room this peer may pin in
    /// (`m.room.pinned_events`). It syncs once first, so the room's pins and
    /// power levels are known.
    ///
    /// # Errors
    ///
    /// When the sync fails, the room is unknown or the request fails.
    #[expect(
        clippy::disallowed_methods,
        reason = "a scripted peer pins as another client would"
    )]
    pub async fn pin(&self, room: &RoomId, event: &EventId) -> Result<(), PeerError> {
        self.sync_once().await?;
        self.room(room)?
            .pin_event(event)
            .await
            .map_err(PeerError::at("pin"))?;
        Ok(())
    }

    /// How many text messages in a room this peer can read have a body that
    /// starts with `prefix`, paging back through the whole room.
    ///
    /// # Errors
    ///
    /// When the room is unknown or a request fails.
    pub async fn count_texts(&self, room: &RoomId, prefix: &str) -> Result<usize, PeerError> {
        let room = self.room(room)?;
        let mut count = 0;
        let mut from = None;
        loop {
            let mut options = MessagesOptions::backward().from(from.as_deref());
            options.limit = UInt::from(100u32);
            let page = room
                .messages(options)
                .await
                .map_err(PeerError::at("messages"))?;
            for event in &page.chunk {
                if let Ok(AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
                    SyncMessageLikeEvent::Original(message),
                ))) = event.raw().deserialize()
                    && let MessageType::Text(text) = &message.content.msgtype
                    && text.body.starts_with(prefix)
                {
                    count += 1;
                }
            }
            match page.end {
                Some(end) if !page.chunk.is_empty() => from = Some(end),
                _ => return Ok(count),
            }
        }
    }

    /// Leaves a room this peer has joined, as another client of the same
    /// user would.
    ///
    /// # Errors
    ///
    /// When the room is unknown or the request fails.
    #[expect(
        clippy::disallowed_methods,
        reason = "a scripted peer leaves rooms of the test homeserver alone, and none names a predecessor (D281 is about the app)"
    )]
    pub async fn leave(&self, room: &RoomId) -> Result<(), PeerError> {
        self.room(room)?
            .leave()
            .await
            .map_err(PeerError::at("leave"))
    }

    /// Sets this peer's display name in one room it has joined, by its own
    /// membership event there, as a client's per-room nickname does.
    ///
    /// # Errors
    ///
    /// When the room is unknown, the peer is not logged in, or the request
    /// fails.
    #[expect(
        clippy::disallowed_methods,
        reason = "a scripted peer's own membership, which every client sends in the clear"
    )]
    pub async fn set_room_display_name(&self, room: &RoomId, name: &str) -> Result<(), PeerError> {
        use matrix_sdk::ruma::events::room::member::{MembershipState, RoomMemberEventContent};
        let me = self
            .client
            .user_id()
            .ok_or(PeerError::NoSession)?
            .to_owned();
        let mut content = RoomMemberEventContent::new(MembershipState::Join);
        content.displayname = Some(name.to_owned());
        self.room(room)?
            .send_state_event_for_key(&me, content)
            .await
            .map(drop)
            .map_err(PeerError::at("room display name"))
    }

    /// Lists `child` in the space `space`, found through `via`.
    ///
    /// # Errors
    ///
    /// When the space is unknown or the request fails.
    #[expect(
        clippy::disallowed_methods,
        reason = "a scripted peer's child of a space, which every client sends in the clear"
    )]
    pub async fn add_to_space(
        &self,
        space: &RoomId,
        child: &RoomId,
        via: OwnedServerName,
    ) -> Result<(), PeerError> {
        self.room(space)?
            .send_state_event_for_key(child, SpaceChildEventContent::new(vec![via]))
            .await
            .map(drop)
            .map_err(PeerError::at("space child"))
    }

    /// Sends a plain-text message and returns its event ID.
    ///
    /// # Errors
    ///
    /// When the room is unknown or the request fails.
    pub async fn send_text(&self, room: &RoomId, body: &str) -> Result<OwnedEventId, PeerError> {
        let response = self
            .room(room)?
            .send(RoomMessageEventContent::text_plain(body))
            .await
            .map_err(PeerError::at("send"))?;
        Ok(response.response.event_id)
    }

    /// Sends a message with a plain `body` and an HTML `formatted_body`,
    /// and returns its event ID.
    ///
    /// # Errors
    ///
    /// When the room is unknown or the request fails.
    pub async fn send_html(
        &self,
        room: &RoomId,
        body: &str,
        html: &str,
    ) -> Result<OwnedEventId, PeerError> {
        let response = self
            .room(room)?
            .send(RoomMessageEventContent::text_html(body, html))
            .await
            .map_err(PeerError::at("send"))?;
        Ok(response.response.event_id)
    }

    /// Sends a plain-text reply in the thread rooted at `root` (an
    /// `m.thread` relation, MSC3440, with the reply fallback to the root)
    /// and returns its event ID.
    ///
    /// # Errors
    ///
    /// When the room is unknown or the request fails.
    pub async fn send_thread_reply(
        &self,
        room: &RoomId,
        root: &EventId,
        body: &str,
    ) -> Result<OwnedEventId, PeerError> {
        let mut content = RoomMessageEventContent::text_plain(body);
        content.relates_to = Some(Relation::Thread(Thread::plain(
            root.to_owned(),
            root.to_owned(),
        )));
        let response = self
            .room(room)?
            .send(content)
            .await
            .map_err(PeerError::at("send"))?;
        Ok(response.response.event_id)
    }

    /// Waits until a text message with exactly `body` is in the room's
    /// recent history, syncing as it goes, and returns its event ID and
    /// sender.
    ///
    /// # Errors
    ///
    /// [`PeerError::Timeout`] when it does not arrive within `within`.
    pub async fn wait_for_text(
        &self,
        room: &RoomId,
        body: &str,
        within: Duration,
    ) -> Result<(OwnedEventId, OwnedUserId), PeerError> {
        tokio::time::timeout(within, async {
            loop {
                self.sync_once().await?;
                if let Some(room) = self.client.get_room(room)
                    && let Some(found) = find_text(&room, body).await?
                {
                    return Ok(found);
                }
            }
        })
        .await
        .map_err(|_elapsed| PeerError::Timeout("a text message"))?
    }

    /// Waits until a picture or a file whose body, the caption where it has
    /// one, is exactly `body` is in the room's recent history, syncing as it
    /// goes, and downloads it, decrypting it where the room is encrypted.
    ///
    /// # Errors
    ///
    /// [`PeerError::Timeout`] when it does not arrive within `within`, and
    /// when the download fails.
    pub async fn wait_for_file(
        &self,
        room: &RoomId,
        body: &str,
        within: Duration,
    ) -> Result<ReceivedFile, PeerError> {
        tokio::time::timeout(within, async {
            loop {
                self.sync_once().await?;
                let Some(room) = self.client.get_room(room) else {
                    continue;
                };
                let found = find_message(&room, |sent| {
                    let (caption, name, source) = match sent {
                        MessageType::Image(m) => (&m.body, m.filename(), &m.source),
                        MessageType::File(m) => (&m.body, m.filename(), &m.source),
                        _ => return None,
                    };
                    (caption == body).then(|| (name.to_owned(), source.clone()))
                })
                .await?;
                let Some((_event, sender, (name, source))) = found else {
                    continue;
                };
                let request = MediaRequestParameters {
                    source,
                    format: MediaFormat::File,
                };
                let bytes = self
                    .client
                    .media()
                    .get_media_content(&request, false)
                    .await
                    .map_err(PeerError::at("download"))?;
                return Ok(ReceivedFile {
                    sender,
                    name,
                    bytes,
                });
            }
        })
        .await
        .map_err(|_elapsed| PeerError::Timeout("a file"))?
    }

    /// One `/v3/sync` round with a short server-side timeout.
    ///
    /// # Errors
    ///
    /// When the request fails.
    pub async fn sync_once(&self) -> Result<(), PeerError> {
        self.client
            .sync_once(SyncSettings::default().timeout(Duration::from_millis(500)))
            .await
            .map_err(PeerError::at("sync"))?;
        Ok(())
    }

    /// One request of simplified sliding sync (MSC4186) with a list of the
    /// first rooms, returning the room IDs its response updated (Q7).
    ///
    /// # Errors
    ///
    /// When the sliding-sync request fails.
    pub async fn sliding_sync_rooms(&self) -> Result<Vec<OwnedRoomId>, PeerError> {
        let sliding = self
            .client
            .sliding_sync("probe")
            .map_err(PeerError::at("sliding-sync"))?
            .add_list(
                SlidingSyncList::builder("all")
                    .sync_mode(SlidingSyncMode::new_selective().range(0..=20)),
            )
            .build()
            .await
            .map_err(PeerError::at("sliding-sync"))?;
        let summary = sliding
            .sync_once()
            .await
            .map_err(PeerError::at("sliding-sync"))?;
        Ok(summary.rooms)
    }

    fn room(&self, room: &RoomId) -> Result<Room, PeerError> {
        self.client.get_room(room).ok_or(PeerError::UnknownRoom)
    }
}

/// A file [`Peer::wait_for_file`] found and downloaded.
pub struct ReceivedFile {
    /// Who sent it.
    pub sender: OwnedUserId,
    /// The name it was sent under.
    pub name: String,
    /// What the room's members read.
    pub bytes: Vec<u8>,
}

/// The newest text message in the last 50 events whose body is `body`.
async fn find_text(
    room: &Room,
    body: &str,
) -> Result<Option<(OwnedEventId, OwnedUserId)>, PeerError> {
    let found = find_message(room, |sent| match sent {
        MessageType::Text(text) if text.body == body => Some(()),
        _ => None,
    })
    .await?;
    Ok(found.map(|(event, sender, ())| (event, sender)))
}

/// The newest message in the last 50 events that `wanted` takes, with what it
/// took from it.
async fn find_message<T>(
    room: &Room,
    wanted: impl Fn(&MessageType) -> Option<T>,
) -> Result<Option<(OwnedEventId, OwnedUserId, T)>, PeerError> {
    let mut options = MessagesOptions::backward();
    options.limit = UInt::from(50u32);
    let messages = room
        .messages(options)
        .await
        .map_err(PeerError::at("messages"))?;
    for event in messages.chunk {
        let Ok(event) = event.raw().deserialize() else {
            continue;
        };
        if let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
            SyncMessageLikeEvent::Original(message),
        )) = event
            && let Some(taken) = wanted(&message.content.msgtype)
        {
            return Ok(Some((message.event_id, message.sender, taken)));
        }
    }
    Ok(None)
}
