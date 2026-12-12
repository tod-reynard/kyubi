// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A peer's whole side of an emoji (SAS) verification with another user,
//! in one call, as `kyubi-ctl peer <role> verify` plays it
//! ([testing-and-automation.md, Test-account control](../../../docs/testing-and-automation.md#test-account-control)).
//!
//! The peer either asks the other user to verify in a room the two share
//! ([`Side::Request`]), then starts SAS once the request is accepted, or
//! waits for a request in that room ([`Side::Answer`]), accepts it and
//! accepts the SAS the other side starts. Either way it confirms the emoji
//! as soon as it sees them, without comparing: the caller compares what
//! [`Verify::run`] hands to its `shown` callback with what the other side
//! shows, and the flow finishes only once the other side confirms too.
//!
//! Verification between two users runs in a room (spec v1.19, Key
//! verification framework). For the peer's request to go into that room,
//! the peer marks it as a direct room with the other user first, so the
//! SDK's `UserIdentity::request_verification`, which uses a direct room it
//! already shares, takes it; it waits for the SDK to count the room as
//! that direct room before asking, so no other room is created. The peer
//! gives itself a cross-signing identity first when it has none, so both
//! identities can end verified.
//!
//! The other side must be able to decrypt the request when its sync
//! brings it: matrix-sdk 0.20.0 hands an in-room request to its
//! verification machine only then, and never again (Q247). A request that
//! is the peer's first event in the room comes with a new room key, which
//! travels to-device and can arrive after the event. Before calling
//! [`Verify::run`] with [`Side::Request`], give a fresh peer its identity
//! ([`Peer::bootstrap_cross_signing`]), have the other side send into the
//! room (which fetches the peer's keys), let the peer sync that message
//! (its first sync of the room can be `limited`, and the send after one starts
//! a new room key), then send from the peer and wait until the other side
//! shows that message.
//!
//! Both setups last for the rest of the seed: the marking puts the room in
//! the peer's `m.direct` for every member of it, so a room of two is the
//! one to use, and a device the peer logs in later (after `join` logs its
//! device out, or after a reset) is an unsigned device of a user with an
//! identity, which a client sending under identity-based trust excludes.

use std::time::Duration;

use matrix_sdk::encryption::verification::{SasVerification, Verification, VerificationRequest};
use matrix_sdk::ruma::{OwnedUserId, RoomId, UserId};
use tokio::time::Instant;

use crate::{Peer, PeerError};

/// Which side of the flow the peer plays.
#[derive(Clone, Debug)]
pub enum Side {
    /// Ask this user to verify, then start SAS.
    Request(OwnedUserId),
    /// Wait for a request in the room, accept it and the SAS.
    Answer,
}

/// One emoji the peer saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Emoji {
    /// The emoji.
    pub symbol: String,
    /// Its English name from the specification's table.
    pub description: String,
}

/// How the peer's side ended.
#[derive(Clone, Debug)]
pub struct Verified {
    /// The emoji the peer saw and confirmed.
    pub emoji: Vec<Emoji>,
    /// Whether the SAS finished, so the peer trusts the other device.
    pub done: bool,
    /// Whether the peer's store now holds the other user's identity as
    /// verified (it turns once a key query returns the signature).
    pub identity_verified: bool,
}

/// One verification run of a peer.
pub struct Verify<'a> {
    /// The peer.
    pub peer: &'a Peer,
    /// The room the two share.
    pub room: &'a RoomId,
    /// The peer's side.
    pub side: Side,
    /// The peer's password, for its cross-signing bootstrap.
    pub password: &'a str,
    /// How long the whole run may take.
    pub timeout: Duration,
}

impl Verify<'_> {
    /// Plays the peer's side to the end, calling `shown` once with the
    /// emoji before confirming them.
    ///
    /// # Errors
    ///
    /// [`PeerError::Timeout`] when a step does not come in time, naming the
    /// step; [`PeerError::Verification`] when the flow is cancelled or the
    /// SDK refuses a step; the request errors of the peer's calls.
    pub async fn run(self, mut shown: impl FnMut(&[Emoji])) -> Result<Verified, PeerError> {
        let deadline = Instant::now() + self.timeout;
        let encryption = self.peer.client().encryption();
        let has_identity = encryption
            .cross_signing_status()
            .await
            .is_some_and(|s| s.has_master);
        if !has_identity {
            self.peer.bootstrap_cross_signing(self.password).await?;
        }
        let mut requests = self.peer.verification_requests();
        let (request, other) = match &self.side {
            Side::Request(other) => (self.request(other, deadline).await?, other.clone()),
            Side::Answer => {
                let request = loop {
                    self.step(deadline, "a verification request").await?;
                    if let Ok(request) = requests.try_recv()
                        && request.room_id() == Some(self.room)
                    {
                        break request;
                    }
                };
                request
                    .accept()
                    .await
                    .map_err(PeerError::at("verification acceptance"))?;
                let other = request.other_user_id().to_owned();
                (request, other)
            }
        };
        let sas = self.sas(&request, &other, deadline).await?;
        let emoji = loop {
            if let Some(emoji) = sas.emoji() {
                break emoji
                    .iter()
                    .map(|e| Emoji {
                        symbol: e.symbol.to_owned(),
                        description: e.description.to_owned(),
                    })
                    .collect::<Vec<_>>();
            }
            Self::alive(&sas)?;
            self.step(deadline, "the emoji").await?;
        };
        shown(&emoji);
        sas.confirm()
            .await
            .map_err(PeerError::at("emoji confirmation"))?;
        while !sas.is_done() {
            Self::alive(&sas)?;
            self.step(deadline, "the other side's confirmation").await?;
        }
        let identity_verified = encryption
            .get_user_identity(&other)
            .await
            .map_err(|_e| PeerError::Verification("identity lookup"))?
            .is_some_and(|i| i.is_verified());
        Ok(Verified {
            emoji,
            done: true,
            identity_verified,
        })
    }

    /// Marks the room direct with `other`, fetches their identity and asks
    /// them to verify, then waits for them to accept.
    async fn request(
        &self,
        other: &UserId,
        deadline: Instant,
    ) -> Result<VerificationRequest, PeerError> {
        let room = self
            .peer
            .client()
            .get_room(self.room)
            .ok_or(PeerError::UnknownRoom)?;
        room.set_is_direct(true)
            .await
            .map_err(PeerError::at("direct-room marking"))?;
        // `m.direct` comes back with a sync before the SDK counts the room
        // (Q124). Until it is the direct room the SDK picks for `other`,
        // `request_verification` would create another and invite them.
        loop {
            self.step(deadline, "the room as the direct room").await?;
            if self
                .peer
                .client()
                .get_dm_room(other)
                .is_some_and(|r| r.room_id() == self.room)
            {
                break;
            }
        }
        let identity = self
            .peer
            .client()
            .encryption()
            .request_user_identity(other)
            .await
            .map_err(|_e| PeerError::Verification("identity query"))?
            .ok_or(PeerError::Verification("the other user has no identity"))?;
        let request = identity
            .request_verification()
            .await
            .map_err(|_e| PeerError::Verification("verification request"))?;
        if request.room_id() != Some(self.room) {
            let _cancelled = request.cancel().await;
            return Err(PeerError::Verification("the request went to another room"));
        }
        while !request.is_ready() {
            if request.is_cancelled() {
                return Err(PeerError::Verification("the request was cancelled"));
            }
            self.step(deadline, "the other side's acceptance").await?;
        }
        Ok(request)
    }

    /// The flow's SAS: started by the peer when it asked, or the other
    /// side's, accepted, when it answered.
    async fn sas(
        &self,
        request: &VerificationRequest,
        other: &UserId,
        deadline: Instant,
    ) -> Result<SasVerification, PeerError> {
        if matches!(self.side, Side::Request(_)) {
            return request
                .start_sas()
                .await
                .map_err(PeerError::at("emoji verification start"))?
                .ok_or(PeerError::Verification("SAS was not offered"));
        }
        loop {
            if let Some(sas) = self
                .peer
                .client()
                .encryption()
                .get_verification(other, request.flow_id())
                .await
                .and_then(Verification::sas)
            {
                sas.accept()
                    .await
                    .map_err(PeerError::at("emoji verification acceptance"))?;
                return Ok(sas);
            }
            if request.is_cancelled() {
                return Err(PeerError::Verification("the request was cancelled"));
            }
            self.step(deadline, "the other side's SAS start").await?;
        }
    }

    /// Fails once the SAS was cancelled.
    fn alive(sas: &SasVerification) -> Result<(), PeerError> {
        if sas.is_cancelled() {
            Err(PeerError::Verification(
                "the emoji verification was cancelled",
            ))
        } else {
            Ok(())
        }
    }

    /// One sync, unless the run's time has passed.
    async fn step(&self, deadline: Instant, what: &'static str) -> Result<(), PeerError> {
        if Instant::now() >= deadline {
            return Err(PeerError::Timeout(what));
        }
        self.peer.sync_once().await
    }
}
