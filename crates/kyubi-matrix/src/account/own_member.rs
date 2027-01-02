// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account's own name and picture in one room
//! ([D469](../../../../docs/architecture.md#decision-records)): `/myroomnick`
//! and `/myroomavatar`.
//!
//! Everyone in a room has a member event there, which holds the name and the
//! picture they are shown with. This module rewrites the account's own and
//! nobody else's. What may be written is `kyubi_core::own_member`'s to say
//! (component 182): only where the homeserver says that the account is in the
//! room, since the same event with `join` would let an invited or removed
//! account in, and every field but the one asked for as it was. Three
//! fields that belong to the join they came with are left out.
//!
//! Matrix has no write that fails when the room has changed since it was
//! read. So the read and the write follow each other in one turn of the
//! account, with nothing between them; a picture is cleaned and uploaded
//! before.

use kyubi_core::attachment::UploadDest;
use kyubi_core::own_member::{Refusal, Step, Wanted, Which, carries, step};
use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::profile::get_profile;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::room::member::MembershipState;
use serde_json::{Map, Value};

use super::attachments::{self, NotUploaded, PictureError};
use super::moderation::{
    Failure, ROOM_CHANGE, Sent, Tries, membership, once, patiently, room_of, state, write_state_at,
};
use super::pictures::Pictures;
use super::read_only::ReadOnly;
use super::rows::{Keys, RoomKey};
use super::steer::Stop;
use crate::log_events;
use crate::storage::AcctId;

/// What the account is to be shown with in one room.
#[derive(Clone, PartialEq, Eq)]
pub enum OwnChange {
    /// This name.
    Name(String),
    /// The name the account has everywhere.
    AccountName,
    /// This picture, a file as the user chose it.
    Picture(Vec<u8>),
    /// The picture the account has everywhere.
    AccountPicture,
}

impl std::fmt::Debug for OwnChange {
    /// Which change it is, never the name or the picture.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Name(_) => "Name",
            Self::AccountName => "AccountName",
            Self::Picture(_) => "Picture",
            Self::AccountPicture => "AccountPicture",
        })
    }
}

impl OwnChange {
    const fn which(&self) -> Which {
        match self {
            Self::Name(_) | Self::AccountName => Which::Name,
            Self::Picture(_) | Self::AccountPicture => Which::Picture,
        }
    }

    const fn is_the_accounts(&self) -> bool {
        matches!(self, Self::AccountName | Self::AccountPicture)
    }
}

/// What came of a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnChanged {
    /// The room shows it.
    Done,
    /// The room showed it already, so nothing was sent.
    Same,
}

/// Why nothing was changed.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum OwnError {
    /// The homeserver does not have the account in the room.
    #[error("this account is not in this room")]
    NotJoined,
    /// The name is empty.
    #[error("the name is empty; --clear goes back to your account's own")]
    Blank,
    /// The account's name or picture could not be read.
    #[error("your account's own could not be read")]
    AccountUnread,
    /// The picture was not uploaded.
    #[error(transparent)]
    Picture(#[from] PictureError),
    /// The room was not read or not written.
    #[error(transparent)]
    Failed(#[from] Failure),
}

impl OwnError {
    /// The reason as a written-out word, for the log outline.
    const fn reason(&self) -> &'static str {
        match self {
            Self::NotJoined => "not_joined",
            Self::Blank => "blank",
            Self::AccountUnread => "account_unread",
            Self::Picture(_) => "picture",
            Self::Failed(_) => "failed",
        }
    }
}

/// The field of the member event that holds it, which is the field of the
/// account's profile too.
const fn field(which: Which) -> &'static str {
    match which {
        Which::Name => "displayname",
        Which::Picture => "avatar_url",
    }
}

/// The account's own member event of one room, read and written.
struct Own<'a> {
    client: &'a Client,
    keys: &'a Keys,
    read_only: &'a ReadOnly,
    room: RoomKey,
    which: Which,
}

impl Own<'_> {
    /// Reads the event and asks the core; writes what it answers unless this
    /// is only a `look`.
    async fn once(
        &self,
        wanted: Wanted<'_>,
        look: bool,
        tries: &mut Tries,
    ) -> Result<Sent<OwnChanged>, OwnError> {
        // What is read and what is written go in one turn.
        let _kept = tries.stop.keep().await?;
        self.read_only
            .check_room(ROOM_CHANGE, self.room)
            .await
            .map_err(Failure::from)?;
        let room = room_of(self.client, self.keys, self.room)?;
        let me = room.own_user_id().to_owned();
        let kind = StateEventType::RoomMember;
        let held = state(
            self.client,
            &room,
            kind.clone(),
            me.as_str(),
            &mut tries.stop,
        )
        .await?
        .unwrap_or_default();
        let text = |field: &str| held.get(field).and_then(Value::as_str);
        let member = text("membership").and_then(|word| membership(&MembershipState::from(word)));
        let field = field(self.which);
        let value = match step(member, text(field), wanted) {
            Step::Refused(Refusal::NotJoined) => return Err(OwnError::NotJoined),
            Step::Refused(Refusal::Blank) => return Err(OwnError::Blank),
            Step::Same => return Ok(Sent::Got(OwnChanged::Same)),
            Step::Write(value) => value,
        };
        if look {
            return Ok(Sent::Got(OwnChanged::Done));
        }
        let mut content: Map<String, Value> = held
            .iter()
            .filter(|(key, _)| carries(self.which, key))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        content.insert("membership".to_owned(), "join".into());
        if let Some(value) = value {
            content.insert(field.to_owned(), value.into());
        }
        // A membership is never encrypted: a homeserver acts on it.
        let place = (&kind, me.as_str());
        let sent = write_state_at(&room, place, &content, None, tries).await?;
        Ok(match sent {
            Sent::Got(()) => Sent::Got(OwnChanged::Done),
            Sent::Paused => Sent::Paused,
        })
    }

    /// As [`Self::once`], again after each pause the homeserver asks for,
    /// from a new read.
    async fn change(
        &self,
        wanted: Wanted<'_>,
        look: bool,
        stop: &Stop,
    ) -> Result<OwnChanged, OwnError> {
        let mut tries = Tries::new(stop, Vec::new());
        loop {
            if let Sent::Got(changed) = self.once(wanted, look, &mut tries).await? {
                return Ok(changed);
            }
        }
    }

    /// The account's own value as its homeserver has it now; `None` where it
    /// has none. That it could not be read is an error, since the room would
    /// lose its value for nothing.
    async fn accounts(&self, stop: &mut Stop) -> Result<Option<String>, OwnError> {
        let me = self.client.user_id().ok_or(OwnError::AccountUnread)?;
        let request = get_profile::v3::Request::new(me.to_owned());
        let field = field(self.which);
        patiently(stop, || {
            let request = self
                .client
                .send(request.clone())
                .with_request_config(once());
            async move {
                match request.await {
                    Ok(profile) => Ok(profile.get(field).cloned()),
                    // An account without a name and a picture may have no
                    // profile at all.
                    Err(error)
                        if matches!(error.client_api_error_kind(), Some(ErrorKind::NotFound)) =>
                    {
                        Ok(None)
                    }
                    Err(error) => Err(error.into()),
                }
            }
        })
        .await
        .map_err(|_unread| OwnError::AccountUnread)?
        .map(|value| match value {
            Value::String(text) => Ok(text),
            Value::Null => Ok(String::new()),
            _ => Err(OwnError::AccountUnread),
        })
        .transpose()
    }
}

/// Changes what the account is shown with in `room`, and answers once the
/// homeserver has it.
///
/// # Errors
///
/// [`OwnError`]: nothing was changed, but for [`Failure::Unclear`], which
/// does not say.
#[expect(clippy::too_many_arguments, reason = "the parts of one change")]
pub async fn change_own(
    client: &Client,
    keys: &Keys,
    read_only: &ReadOnly,
    pictures: &Pictures,
    acct: AcctId,
    room: RoomKey,
    change: OwnChange,
    mut stop: Stop,
) -> Result<OwnChanged, OwnError> {
    let which = change.which();
    let accounts = change.is_the_accounts();
    let own = Own {
        client,
        keys,
        read_only,
        room,
        which,
    };
    let outcome = async {
        match change {
            OwnChange::Name(name) => own.change(Wanted::This(&name), false, &stop).await,
            OwnChange::AccountName | OwnChange::AccountPicture => {
                let value = own.accounts(&mut stop).await?;
                let wanted = Wanted::AccountOwn(value.as_deref());
                own.change(wanted, false, &stop).await
            }
            OwnChange::Picture(bytes) => {
                // An uploaded picture is public and stays, so first whether
                // the room would take one.
                own.change(Wanted::This("mxc://"), true, &stop).await?;
                let picture = attachments::own_picture(bytes, pictures).await?;
                let mut tries = Tries::new(&stop, Vec::new());
                let dest = UploadDest::ProfileAvatar;
                let address = loop {
                    let sent =
                        attachments::upload_own(client, acct, dest, &picture, &mut tries).await;
                    match sent {
                        Ok(Sent::Got(address)) => break address,
                        // Whether the room still takes one is looked at after
                        // the pause, as before the upload.
                        Ok(Sent::Paused) => {
                            own.change(Wanted::This("mxc://"), true, &stop).await?;
                        }
                        Err(NotUploaded::Picture(why)) => return Err(why.into()),
                        Err(NotUploaded::Failed(why)) => return Err(why.into()),
                    }
                };
                own.change(Wanted::This(address.as_str()), false, &stop)
                    .await
            }
        }
    }
    .await;
    let what = match which {
        Which::Name => "name",
        Which::Picture => "picture",
    };
    let ended = match &outcome {
        Ok(OwnChanged::Done) => "done",
        Ok(OwnChanged::Same) => "same",
        Err(why) => why.reason(),
    };
    log_events::ended!(
        outcome.is_ok(), info | warn,
        name: log_events::ACCOUNT_OWN_MEMBER_CHANGED,
        what = what,
        accounts = accounts,
        outcome = ended
    );
    outcome
}
