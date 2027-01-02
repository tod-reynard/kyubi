// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Adding and removing a space's children under the core's permits (RL-7,
//! RL-15, RL-21, RL-22;
//! [features-and-mscs.md, Spaces](../../../docs/features-and-mscs.md#spaces)).
//!
//! Each local account's actor reports, for a space, what
//! `kyubi_core::room_list::space_editors` reads of it, from local state
//! alone (D11: nothing is requested): whether it has joined the space, its
//! power level there, the level `m.space.child` requires, whether the
//! room version gives creators unlimited power and whether its user is a
//! creator ([`editor`]). [`parent_editor`] reports the same of a room that
//! may be added, for `m.space.parent`. The UI adds the account, asks the
//! core which accounts to offer and for the permit of the one chosen, and
//! sends the permit to that account's actor, where [`edit`] takes it by
//! value.
//!
//! [`edit`] sends the state events itself. matrix-sdk-ui's
//! `SpaceService::add_child_to_space` and `remove_child_from_space` also
//! write or clear the child room's `m.space.parent` wherever the account
//! may, which the user would neither choose nor see (D81, bug B320), so
//! nothing here calls them. An add sends `m.space.child`, and
//! `m.space.parent` with `canonical: true` only under a permit that names
//! it; a removal sends an emptied `m.space.child` alone. All of it goes to
//! the account's own homeserver (egress inventory row 1).
//!
//! The permit names the account as the layout interns it and the rooms by
//! the UI's keys; the actor cannot compare any of them with its own names,
//! so the UI sends the permit to the actor of the account it names, with
//! the space's and the child's handles.

use kyubi_core::room_list::{
    AddRefusal, EditorFacts, ParentAsk, SpaceAddPermit, SpaceEditPermit, required_level,
    space_add_permit, space_edit_permit,
};
use matrix_sdk::deserialized_responses::SyncOrStrippedState;
use matrix_sdk::ruma::OwnedServerName;
use matrix_sdk::ruma::events::space::child::SpaceChildEventContent;
use matrix_sdk::ruma::events::space::parent::SpaceParentEventContent;
use matrix_sdk::ruma::events::{StateEventType, StaticEventContent as _, SyncStateEvent};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::{Client, Room, RoomState};
use serde::Serialize;

use super::facts::{SendType, room_facts, room_facts_under};
use super::link_servers::Purpose;
use super::rows::Keys;
use super::spaces::SpaceRef;
use super::state_writes::send_plain_state;
use crate::log_events;

/// What an account's actor reports of a room for one state event it may
/// send there, `m.space.child` in a space or `m.space.parent` in a child:
/// everything of `EditorFacts` but the account, which the UI names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditorLocal {
    /// Whether the account has joined the room.
    pub joined: bool,
    /// The account's power level in the room.
    pub power: i64,
    /// The level the room's power levels require for the event.
    pub required: i64,
    /// Whether the room's version gives creators unlimited power.
    pub creators_unlimited: bool,
    /// Whether the account's user is one of the room's creators.
    pub is_creator: bool,
}

impl EditorLocal {
    /// The core's facts for this report, as `account`'s.
    #[must_use]
    pub fn facts(self, account: kyubi_core::layout::AcctRef) -> EditorFacts {
        EditorFacts {
            account,
            joined: self.joined,
            power: self.power,
            required: self.required,
            creators_unlimited: self.creators_unlimited,
            is_creator: self.is_creator,
        }
    }
}

/// An edit of a space's children, with the core's permit for it.
#[derive(Debug)]
pub enum SpaceEdit {
    /// Add the child to the space, and make the space the child's canonical
    /// parent where the permit names that too (RL-22).
    Add(SpaceAddPermit),
    /// As [`Self::Add`], with the place and the suggestion that this other
    /// room has in the space: the one the child replaces (D1266).
    AddLike(SpaceAddPermit, SpaceRef),
    /// Remove the child from the space (RL-15).
    Remove(SpaceEditPermit),
}

/// Why a space edit was not made.
#[derive(Debug, thiserror::Error)]
pub enum SpaceEditError {
    /// The account does not know the space or the child room.
    #[error("the account does not know the space or the room")]
    Unknown,
    /// A removal found no `m.space.child` event for the child in the
    /// account's state: the room is not a child the account knows of, or
    /// the account's sync has not yet brought back its addition.
    #[error("the account's state shows no such child of the space")]
    NotAChild,
    /// The account may no longer change the space's rooms: nothing was sent.
    #[error("the account may not change the space's rooms")]
    NotAllowed,
    /// The account may no longer set the room's canonical parent, which the
    /// add asked for: nothing was sent.
    #[error("the account may not set the room's parent space")]
    ParentNotAllowed,
    /// The state event in the space failed: nothing was changed.
    #[error("the space edit failed")]
    Edit(#[source] Box<matrix_sdk::Error>),
    /// The child was added, but the space was not made its canonical
    /// parent.
    #[error("the room was added, but its parent space could not be set")]
    Parent(#[source] Box<matrix_sdk::Error>),
    /// The room, or the account, is read-only (D350), or whether it is could
    /// not be read; nothing was sent.
    #[error(transparent)]
    HeldBack(#[from] super::read_only::HeldBack),
}

/// What this account knows of `space` for an edit of its children, from
/// its local state. A space the account does not know reports not joined.
pub async fn editor(client: &Client, space: &SpaceRef) -> EditorLocal {
    let room = client.get_room(space.room_id());
    may_send(room.as_ref(), SpaceChildEventContent::TYPE).await
}

/// What this account knows of `child` for making a space its canonical
/// parent, from its local state: RL-21's report. A room the account does
/// not know reports not joined.
pub async fn parent_editor(client: &Client, child: &SpaceRef) -> EditorLocal {
    let room = client.get_room(child.room_id());
    may_send(room.as_ref(), SpaceParentEventContent::TYPE).await
}

async fn may_send(room: Option<&Room>, event_type: &str) -> EditorLocal {
    let Some(room) = room else {
        return EditorLocal::default();
    };
    let event = SendType {
        event_type: event_type.to_owned(),
        state: true,
    };
    // Where the room's levels cannot be read, an edit offered on Matrix's
    // defaults is one the homeserver may refuse, so here they count as no
    // level (bug B322).
    let (facts, read) = match room.power_levels().await {
        Ok(levels) => {
            let facts = room_facts_under(room, std::slice::from_ref(&event), &levels);
            (facts, true)
        }
        Err(_) => (room_facts(room, std::slice::from_ref(&event)).await, false),
    };
    let level = facts.levels.first().map(|(_, level)| *level);
    let level = level.filter(|_| read);
    EditorLocal {
        joined: room.state() == RoomState::Joined,
        power: facts.power,
        // What a room without a level asks of an editor is the core's
        // (RL-18).
        required: required_level(level),
        creators_unlimited: facts.creators_unlimited,
        is_creator: facts.is_creator,
    }
}

/// Adds `child` to `space`, or removes it, through this account, under the
/// core's permit, which is spent here.
///
/// # Errors
///
/// [`SpaceEditError::Unknown`] when the account does not know the space, or
/// the child of an add, [`SpaceEditError::NotAChild`] when a removal finds
/// no `m.space.child` event for the child in the account's state,
/// [`SpaceEditError::Edit`] when the space's state event fails, and
/// [`SpaceEditError::Parent`] when only the child's then does.
pub async fn edit(
    client: &Client,
    keys: &Keys,
    space: &SpaceRef,
    child: &SpaceRef,
    edit: SpaceEdit,
) -> Result<(), SpaceEditError> {
    let Some(space) = client.get_room(space.room_id()) else {
        return Err(SpaceEditError::Unknown);
    };
    let (add, result) = match edit {
        SpaceEdit::Add(permit) => {
            let adding = add_child(client, keys, &space, (child, child), permit);
            (true, adding.await)
        }
        SpaceEdit::AddLike(permit, like) => {
            let adding = add_child(client, keys, &space, (child, &like), permit);
            (true, adding.await)
        }
        SpaceEdit::Remove(permit) => (false, remove_child(&space, child, permit).await),
    };
    log_events::ended!(
        result.is_ok(), info | warn,
        name: log_events::ACCOUNT_SPACE_EDITED,
        add, ok = result.is_ok()
    );
    result
}

/// Asks the core for the add's permit again, with what this account reports
/// now: the UI's is as old as its dialog, and a level may have dropped
/// since (RL-22). `permit` is spent for the answer, which names the parent
/// only where it did.
async fn add_permit_now(
    space: &Room,
    child: &Room,
    permit: SpaceAddPermit,
) -> Result<SpaceAddPermit, SpaceEditError> {
    let account = permit.account();
    let ask = if permit.parent() {
        ParentAsk::Canonical
    } else {
        ParentAsk::ChildOnly
    };
    let editor = may_send(Some(space), SpaceChildEventContent::TYPE).await;
    let in_child = may_send(Some(child), SpaceParentEventContent::TYPE).await;
    space_add_permit(
        permit.space(),
        &[editor.facts(account)],
        account,
        permit.child(),
        Some(in_child.facts(account)),
        ask,
    )
    .map_err(|refused| match refused {
        AddRefusal::Space => SpaceEditError::NotAllowed,
        AddRefusal::Parent => SpaceEditError::ParentNotAllowed,
    })
}

/// The `m.space.child` that lists a room in `space`, over `via`, with the
/// place and the suggestion that `like` has there. For a room the space lists
/// already that is the room itself.
async fn child_event(
    space: &Room,
    like: &SpaceRef,
    via: Vec<OwnedServerName>,
) -> SpaceChildEventContent {
    let mut content = SpaceChildEventContent::new(via);
    let held = space
        .get_state_event_static_for_key::<SpaceChildEventContent, _>(like.room_id())
        .await;
    let held = held.ok().flatten().and_then(|raw| raw.deserialize().ok());
    if let Some(SyncOrStrippedState::Sync(SyncStateEvent::Original(held))) = held
        && !held.content.via.is_empty()
    {
        content.order = held.content.order;
        content.suggested = held.content.suggested;
    }
    content
}

async fn add_child(
    client: &Client,
    keys: &Keys,
    space: &Room,
    (child, like): (&SpaceRef, &SpaceRef),
    permit: SpaceAddPermit,
) -> Result<(), SpaceEditError> {
    let room = client
        .get_room(child.room_id())
        .ok_or(SpaceEditError::Unknown)?;
    let permit = add_permit_now(space, &room, permit).await?;
    let failed = |e| SpaceEditError::Edit(Box::new(e));
    // Not the SDK's `Room::route`: of a room whose members were loaded as they
    // wrote it names the servers of the user's other accounts (D1320).
    let servers = keys.link_servers();
    let via = servers.of_room(&room, Purpose::Listed).await;
    let via = via.map_err(failed)?.servers;
    let content = child_event(space, like, via).await;
    write(space, SpaceChildEventContent::TYPE, &room, &content)
        .await
        .map_err(failed)?;
    if permit.parent() {
        let failed = |e| SpaceEditError::Parent(Box::new(e));
        let via = servers.of_room(space, Purpose::Listed).await;
        let mut parent = SpaceParentEventContent::new(via.map_err(failed)?.servers);
        parent.canonical = true;
        write(&room, SpaceParentEventContent::TYPE, space, &parent)
            .await
            .map_err(failed)?;
    }
    Ok(())
}

/// Sends the emptied `m.space.child` that takes a child out of a space.
/// State is emptied and not redacted, since a redaction takes no part in
/// state resolution. A child the account's own state does not hold is
/// refused: the account's sync may not have brought back an addition made a
/// moment ago, or the room may be no child at all.
async fn remove_child(
    space: &Room,
    child: &SpaceRef,
    permit: SpaceEditPermit,
) -> Result<(), SpaceEditError> {
    // Asked again with this account's report as it is now, as an add is.
    let account = permit.account();
    let editor = may_send(Some(space), SpaceChildEventContent::TYPE).await;
    if space_edit_permit(permit.space(), &[editor.facts(account)], account).is_none() {
        return Err(SpaceEditError::NotAllowed);
    }
    let held = space
        .get_state_event_static_for_key::<SpaceChildEventContent, _>(child.room_id())
        .await;
    if !matches!(held, Ok(Some(_))) {
        return Err(SpaceEditError::NotAChild);
    }
    let kind = StateEventType::SpaceChild;
    let content = Raw::from_json_string("{}".to_owned())
        .map_err(|e| SpaceEditError::Edit(Box::new(e.into())))?;
    send_plain_state(space, (&kind, child.room_id().as_str()), content, None)
        .await
        .map_err(|e| SpaceEditError::Edit(Box::new(e)))
}

/// Writes one of the two events of `room` that tie a room to a space, for
/// `other`. Both leave in the clear in every room.
async fn write(
    room: &Room,
    kind: &str,
    other: &Room,
    content: &impl Serialize,
) -> matrix_sdk::Result<()> {
    let content = Raw::new(content)?.cast_unchecked();
    let kind = StateEventType::from(kind);
    send_plain_state(room, (&kind, other.room_id().as_str()), content, None).await
}
