// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Adding and removing a space's children under the core's
//! `SpaceEditPermit` (RL-7, RL-15;
//! [features-and-mscs.md, Spaces](../../../docs/features-and-mscs.md#spaces)).
//!
//! Each local account's actor reports, for a space, what
//! `kyubi_core::room_list::space_editors` reads of it, from local state
//! alone (D11: nothing is requested): whether it has joined the space, its
//! power level there, the level `m.space.child` requires, whether the
//! room version gives creators unlimited power and whether its user is a
//! creator ([`editor`]). The UI adds the account, asks the core which
//! accounts to offer and for the permit of the one chosen, and sends the
//! permit to that account's actor. [`edit`] takes it by value and is the
//! only caller of matrix-sdk-ui's `SpaceService::add_child_to_space` and
//! `remove_child_from_space`.
//!
//! Both calls go to the account's own homeserver (egress inventory row
//! 1). matrix-sdk-ui 0.20.0 `spaces/mod.rs` also writes or clears the
//! child's `m.space.parent` where the account's power in the child allows
//! it; that is a second state event in the child room, through the same
//! account.
//!
//! The permit names the account as the layout interns it and the space by
//! the UI's key; the actor cannot compare either with its own names, so
//! the UI sends the permit to the actor of the account it names, with the
//! space's and the child's handles.

use kyubi_core::room_list::{EditorFacts, SpaceEditPermit, required_level};
use matrix_sdk::ruma::events::space::child::SpaceChildEventContent;
use matrix_sdk::{Client, RoomState};
use matrix_sdk_ui::spaces::SpaceService;

use super::facts::{SendType, room_facts};
use super::spaces::SpaceRef;
use crate::log_events;

/// What an account's actor reports of a space for an edit of its
/// children: everything of `EditorFacts` but the account, which the UI
/// names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditorLocal {
    /// Whether the account has joined the space.
    pub joined: bool,
    /// The account's power level in the space.
    pub power: i64,
    /// The level the space's power levels require for `m.space.child`.
    pub required: i64,
    /// Whether the space's room version gives creators unlimited power.
    pub creators_unlimited: bool,
    /// Whether the account's user is one of the space's creators.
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

/// Add a child, or remove one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceEdit {
    /// Add the child to the space.
    Add,
    /// Remove the child from the space.
    Remove,
}

/// Why a space edit was not made.
#[derive(Debug, thiserror::Error)]
pub enum SpaceEditError {
    /// The account does not know the space.
    #[error("the account does not know the space")]
    Unknown,
    /// A removal found no `m.space.child` event for the child in the
    /// account's state: the room is not a child the account knows of, or
    /// the account's sync has not yet brought back its addition.
    #[error("the account's state shows no such child of the space")]
    NotAChild,
    /// The SDK's edit failed.
    #[error("the space edit failed")]
    Edit(#[source] Box<matrix_sdk_ui::spaces::Error>),
}

/// What this account knows of `space` for an edit of its children, from
/// its local state. A space the account does not know reports not joined.
pub async fn editor(client: &Client, space: &SpaceRef) -> EditorLocal {
    let Some(room) = client.get_room(space.room_id()) else {
        return EditorLocal::default();
    };
    let child = SendType {
        event_type: "m.space.child".to_owned(),
        state: true,
    };
    let facts = room_facts(&room, std::slice::from_ref(&child)).await;
    EditorLocal {
        joined: room.state() == RoomState::Joined,
        power: facts.power,
        // `room_facts` reads one level for each type asked. What a space
        // without one asks of an editor is the core's (RL-18).
        required: required_level(facts.levels.first().map(|(_, level)| *level)),
        creators_unlimited: facts.creators_unlimited,
        is_creator: facts.is_creator,
    }
}

/// Adds `child` to `space`, or removes it, through this account, under the
/// core's permit, which is spent here.
///
/// # Errors
///
/// [`SpaceEditError::Unknown`] when the account does not know the space,
/// [`SpaceEditError::NotAChild`] when a removal finds no `m.space.child`
/// event for the child in the account's state, and the SDK's error when
/// the edit fails.
pub async fn edit(
    client: &Client,
    spaces: &SpaceService,
    _permit: SpaceEditPermit,
    space: &SpaceRef,
    child: &SpaceRef,
    edit: SpaceEdit,
) -> Result<(), SpaceEditError> {
    let Some(room) = client.get_room(space.room_id()) else {
        return Err(SpaceEditError::Unknown);
    };
    // matrix-sdk-ui 0.20.0's `remove_child_from_space` sends nothing and
    // answers success when the account's own state holds no child event,
    // as it does until the account's sync brings back an addition made a
    // moment ago (`spaces/mod.rs`). That would report a removal that was
    // never made, so it is refused here on the same reading.
    if edit == SpaceEdit::Remove
        && !matches!(
            room.get_state_event_static_for_key::<SpaceChildEventContent, _>(child.room_id())
                .await,
            Ok(Some(_))
        )
    {
        tracing::info!(name: log_events::ACCOUNT_SPACE_EDITED, add = false, ok = false);
        return Err(SpaceEditError::NotAChild);
    }
    let (space, child) = (space.room_id().to_owned(), child.room_id().to_owned());
    let result = match edit {
        SpaceEdit::Add => spaces.add_child_to_space(child, space).await,
        SpaceEdit::Remove => spaces.remove_child_from_space(child, space).await,
    };
    tracing::info!(
        name: log_events::ACCOUNT_SPACE_EDITED,
        add = edit == SpaceEdit::Add,
        ok = result.is_ok()
    );
    result.map_err(|e| SpaceEditError::Edit(Box::new(e)))
}
