// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Space hierarchies for the space browser
//! ([features-and-mscs.md, Spaces](../../../docs/features-and-mscs.md#spaces)):
//! one matrix-sdk-ui `SpaceRoomList` per open browser, which pages
//! `GET /v1/rooms/{roomId}/hierarchy` (MSC2946) through this account's own
//! client, and the joins made from it.
//!
//! [`Hierarchies::page`] is the only place in kyubi that calls
//! `SpaceRoomList::paginate`, and it takes the core's
//! [`HierarchyPermit`] by value (`kyubi_core::space`, SH-1 to SH-4 in
//! [verification.md](../../../docs/verification.md#28-space-hierarchy-paging)).
//! The UI asks the core for the permit and sends it to the actor of the
//! account it names, so a hierarchy is paged only through the browser's own
//! account (D11). The permit is also checked here against the browser it is
//! for: a permit for another account or another space pages nothing.
//!
//! Joins use the `via` servers of the child's `m.space.child` event, never a
//! server name taken from the room ID, which room version 12 does not have
//! (MSC4291). So does a child's preview, which asks the room summary
//! endpoint (MSC3266, spec v1.15) for a room the account has not joined and
//! reads the account's own store for one it has. Leaving a space goes
//! through the SDK's `LeaveSpaceHandle`, which lists the space and the rooms
//! under it that the account has joined; the user chooses which of them to
//! leave with it. The hierarchy of a remote space, a summary and a join over
//! `via` servers are requests to the account's own homeserver, which reaches
//! the other servers itself (egress inventory rows 1 and 29 in
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#the-inventory)).
//!
//! No room ID crosses to the UI. A child is named by its [`RoomKey`] in this
//! account's interner, and by a [`SpaceRef`], an opaque handle the UI may
//! hold, compare and hand to another account's actor (for "browse as"),
//! but never read.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use futures_util::StreamExt as _;
use kyubi_core::space::{BrowserContext, HierarchyPermit, PreviewSource, preview_source};
use matrix_sdk::room_preview::RoomPreview;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::room::{JoinRuleSummary, RoomType};
use matrix_sdk::ruma::{OwnedRoomId, OwnedServerName, RoomId, RoomOrAliasId};
use matrix_sdk::{Client, RoomState};
use matrix_sdk_ui::spaces::leave::LeaveSpaceHandle;
use matrix_sdk_ui::spaces::room_list::{SpaceRoomList, SpaceRoomListPaginationState};
use matrix_sdk_ui::spaces::{SpaceRoom, SpaceService};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::actor::AccountEvent;
use super::avatars::Face;
use super::membership::MembershipError;
use super::room_preview::{PreviewError, PreviewOutcome, Target};
use super::rows::{Keys, RoomKey};
use crate::fault;
use crate::log_events;
use crate::reason::Reason;

/// A space, or a space's child, as the UI may hold it: an opaque handle
/// with equality, so one room seen through two accounts is recognised as
/// one, and so another account's actor can be asked to open it. Its room ID
/// is private, and its `Debug` prints none.
#[derive(Clone, PartialEq, Eq)]
pub struct SpaceRef(OwnedRoomId);

impl Hash for SpaceRef {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.as_str().hash(state);
    }
}

impl std::fmt::Debug for SpaceRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SpaceRef(..)")
    }
}

impl SpaceRef {
    /// The handle of a room this account's interner holds.
    pub fn of(keys: &Keys, room: RoomKey) -> Option<Self> {
        keys.room_id(room).map(Self)
    }

    /// The handle of `room`.
    pub(crate) fn to(room: &RoomId) -> Self {
        Self(room.to_owned())
    }

    /// The room's ID, for the account's own client (`super::space_edits`).
    pub(crate) fn room_id(&self) -> &RoomId {
        &self.0
    }
}

/// One room an account has joined, as the UI may hold it: for the room
/// picker of `spaces::AddChild` (D63) and for the joined set
/// `kyubi_core::space::joined_by` reads. `Debug` prints no name.
#[derive(Clone)]
pub struct JoinedRoom {
    /// The room's handle, equal across the accounts that know the room.
    pub handle: SpaceRef,
    /// The room's key in this account's interner.
    pub room: RoomKey,
    /// Its display name, as the room list shows it.
    pub name: String,
    /// Whether it is a space.
    pub is_space: bool,
}

impl std::fmt::Debug for JoinedRoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JoinedRoom")
            .field("room", &self.room)
            .field("is_space", &self.is_space)
            .finish_non_exhaustive()
    }
}

/// The rooms this account has joined, from its local state alone: nothing
/// is requested (D11).
#[must_use]
pub fn joined_rooms(client: &Client, keys: &Keys) -> Vec<JoinedRoom> {
    client
        .joined_rooms()
        .into_iter()
        .map(|room| JoinedRoom {
            handle: SpaceRef(room.room_id().to_owned()),
            room: keys.room(room.room_id()),
            name: room
                .cached_display_name()
                .map_or_else(String::new, |name| name.to_string()),
            is_space: room.is_space(),
        })
        .collect()
}

/// Which space a browser opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpaceTarget {
    /// A room this account's interner holds, such as a navigator tab's.
    Room(RoomKey),
    /// A space handle, possibly from another account's browser.
    Ref(SpaceRef),
}

/// The account's membership of a child, as the account's own client knows
/// it. `None` when the account does not know the room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Membership {
    /// Joined.
    Joined,
    /// Invited.
    Invited,
    /// Knocked.
    Knocked,
    /// Left.
    Left,
    /// Banned.
    Banned,
    /// Not known to the account.
    None,
}

impl Membership {
    /// The membership's written-out name, for snapshots.
    pub fn name(self) -> &'static str {
        match self {
            Self::Joined => "joined",
            Self::Invited => "invited",
            Self::Knocked => "knocked",
            Self::Left => "left",
            Self::Banned => "banned",
            Self::None => "none",
        }
    }
}

/// A child's join rule, as the hierarchy reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinRule {
    /// Anyone may join.
    Public,
    /// Invite only.
    Invite,
    /// Knock to ask for an invite.
    Knock,
    /// Members of listed rooms may join.
    Restricted,
    /// Restricted, or knock.
    KnockRestricted,
    /// Reserved by the spec.
    Private,
    /// Not reported, or a rule ruma does not know.
    Other,
}

impl JoinRule {
    /// The rule's written-out name, for snapshots.
    pub fn name(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Invite => "invite",
            Self::Knock => "knock",
            Self::Restricted => "restricted",
            Self::KnockRestricted => "knock_restricted",
            Self::Private => "private",
            Self::Other => "other",
        }
    }
}

/// One child of a space, as a browser row shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct SpaceChild {
    /// The child's key in this account's interner.
    pub room: RoomKey,
    /// The child's handle, to open it as a space or through another
    /// account.
    pub handle: SpaceRef,
    /// What stands for it where the account's own lists do not hold it: its
    /// ID's colour seed, and no avatar, which nothing then fetches.
    pub face: Face,
    /// Its display name as the SDK computed it.
    pub name: String,
    /// Its topic, if it has one.
    pub topic: Option<String>,
    /// How many members have joined it.
    pub members: u64,
    /// Its join rule.
    pub join_rule: JoinRule,
    /// Whether it is a space itself.
    pub is_space: bool,
    /// The account's membership of it.
    pub membership: Membership,
    /// Whether the space's administrators suggest it.
    pub suggested: bool,
    /// How many children it has, if it is a space.
    pub children: u64,
}

impl std::fmt::Debug for SpaceChild {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpaceChild")
            .field("room", &self.room)
            .field("is_space", &self.is_space)
            .field("membership", &self.membership)
            .finish_non_exhaustive()
    }
}

/// A child's summary, as `spaces::Preview` shows it: what the room summary
/// endpoint reports for a room the account has not joined, or the
/// account's own store for one it has. No avatar, alias or member is kept.
#[derive(Clone, PartialEq, Eq)]
pub struct ChildPreview {
    /// Its name, if it has one.
    pub name: Option<String>,
    /// Its topic, if it has one.
    pub topic: Option<String>,
    /// How many members have joined it.
    pub members: u64,
    /// Its join rule.
    pub join_rule: JoinRule,
    /// Whether it is a space.
    pub is_space: bool,
    /// Whether anyone may read its history, when the server says.
    pub world_readable: Option<bool>,
    /// The account's membership of it.
    pub membership: Membership,
}

impl std::fmt::Debug for ChildPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChildPreview")
            .field("members", &self.members)
            .field("join_rule", &self.join_rule)
            .field("is_space", &self.is_space)
            .field("membership", &self.membership)
            .finish_non_exhaustive()
    }
}

/// One room the leave question offers: the browser's space, or a room or
/// subspace under it that the account has joined, in the SDK's order
/// (the deepest first, the space last).
#[derive(Clone, PartialEq, Eq)]
pub struct LeaveRoom {
    /// Its key in this account's interner.
    pub room: RoomKey,
    /// Its display name.
    pub name: String,
    /// Whether it is a space.
    pub is_space: bool,
    /// Whether it is the browser's own space, which leaving always leaves.
    pub is_target: bool,
    /// Whether the account is its last owner, as the SDK judges it:
    /// leaving leaves no one who can administer it. Shown, never acted on.
    pub last_owner: bool,
}

impl std::fmt::Debug for LeaveRoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeaveRoom")
            .field("room", &self.room)
            .field("is_space", &self.is_space)
            .field("is_target", &self.is_target)
            .field("last_owner", &self.last_owner)
            .finish_non_exhaustive()
    }
}

/// Where a browser's paging stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paging {
    /// No page is loading; `end` says whether the last page was loaded.
    Idle {
        /// Whether every page was loaded.
        end: bool,
    },
    /// A page is loading.
    Loading,
    /// The last page request failed; paging again retries it.
    Failed,
}

/// What a browser's hierarchy tells the UI.
#[derive(Debug)]
pub enum HierarchyUpdate {
    /// The browser opened: its space's key in this account's interner and
    /// its handle.
    Opened {
        /// The space's key.
        space: RoomKey,
        /// The space's handle.
        handle: SpaceRef,
    },
    /// The space's own summary, from the first page.
    Space {
        /// Its display name.
        name: String,
        /// Its topic, if it has one.
        topic: Option<String>,
        /// How many members have joined it.
        members: u64,
    },
    /// The children changed, in order.
    Rooms(Vec<VectorDiff<SpaceChild>>),
    /// The paging state changed.
    Paging(Paging),
}

/// Why a hierarchy command did nothing.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum HierarchyError {
    /// No browser with that number is open on this account.
    #[error("no space browser with that number is open")]
    NotOpen,
    /// The space is unknown to this account's interner.
    #[error("the space is not known to the account")]
    UnknownSpace,
    /// The permit is for another account or another space than the
    /// browser's.
    #[error("the permit is not for this browser")]
    WrongPermit,
    /// The child is not in the browser's list.
    #[error("the room is not a child the browser lists")]
    UnknownChild,
    /// The account has not joined the space, so it has nothing to leave.
    #[error("the account has not joined the space")]
    NotJoined,
    /// No leave question is open for the browser.
    #[error("no leave was asked for")]
    NoLeave,
    /// The homeserver does not allow the account to join the room. It may be
    /// one that takes requests to join (D740).
    #[error("the room does not let this account join")]
    Forbidden,
    /// The server refused or failed the request. A failed leave may have
    /// left some of the chosen rooms already.
    #[error("the request failed")]
    Failed,
}

impl HierarchyError {
    /// The reason in a written-out word, for the log.
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::NotOpen => "not_open",
            Self::UnknownSpace => "unknown_space",
            Self::WrongPermit => "wrong_permit",
            Self::UnknownChild => "unknown_child",
            Self::NotJoined => "not_joined",
            Self::NoLeave => "no_leave",
            Self::Forbidden => "forbidden",
            Self::Failed => "request",
        }
    }
}

/// The children's `via` servers, by key, as the last page gave them.
type Vias = Arc<Mutex<HashMap<RoomKey, Vec<OwnedServerName>>>>;

/// One open browser.
struct Open {
    list: Arc<SpaceRoomList>,
    /// The browser's space.
    space: OwnedRoomId,
    /// The SDK's leave handle while the leave question is open.
    leave: Option<LeaveSpaceHandle>,
    /// The account and space the browser's context names, as the UI's
    /// layout interns them: what a permit must name.
    context: BrowserContext,
    vias: Vias,
    task: JoinHandle<()>,
}

/// The open browsers of one account, by the number the UI gave each.
#[derive(Default)]
pub struct Hierarchies {
    open: HashMap<u64, Open>,
}

impl std::fmt::Debug for Hierarchies {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hierarchies")
            .field("open", &self.open.len())
            .finish()
    }
}

/// Converts a join rule summary.
pub(super) fn join_rule(rule: Option<&JoinRuleSummary>) -> JoinRule {
    match rule {
        Some(JoinRuleSummary::Public) => JoinRule::Public,
        Some(JoinRuleSummary::Invite) => JoinRule::Invite,
        Some(JoinRuleSummary::Knock) => JoinRule::Knock,
        Some(JoinRuleSummary::Restricted(_)) => JoinRule::Restricted,
        Some(JoinRuleSummary::KnockRestricted(_)) => JoinRule::KnockRestricted,
        Some(JoinRuleSummary::Private) => JoinRule::Private,
        _ => JoinRule::Other,
    }
}

/// Converts the SDK's room state.
fn membership(state: Option<RoomState>) -> Membership {
    match state {
        Some(RoomState::Joined) => Membership::Joined,
        Some(RoomState::Invited) => Membership::Invited,
        Some(RoomState::Knocked) => Membership::Knocked,
        Some(RoomState::Left) => Membership::Left,
        Some(RoomState::Banned) => Membership::Banned,
        None => Membership::None,
    }
}

/// Converts a hierarchy room for the UI.
fn child(keys: &Keys, room: &SpaceRoom) -> SpaceChild {
    SpaceChild {
        room: keys.room(&room.room_id),
        handle: SpaceRef(room.room_id.clone()),
        face: keys.room_face(&room.room_id, None),
        name: room.display_name.clone(),
        topic: room.topic.clone(),
        members: room.num_joined_members,
        join_rule: join_rule(room.join_rule.as_ref()),
        is_space: matches!(room.room_type, Some(RoomType::Space)),
        membership: membership(room.state),
        suggested: room.suggested,
        children: room.children_count,
    }
}

/// Converts a room preview for the UI, without its avatar, alias or
/// heroes.
fn preview(preview: &RoomPreview) -> ChildPreview {
    ChildPreview {
        name: preview.name.clone(),
        topic: preview.topic.clone(),
        members: preview.num_joined_members,
        join_rule: join_rule(preview.join_rule.as_ref()),
        is_space: matches!(preview.room_type, Some(RoomType::Space)),
        world_readable: preview.is_world_readable,
        membership: membership(preview.state),
    }
}

/// Converts the SDK's paging state.
fn paging(state: &SpaceRoomListPaginationState) -> Paging {
    match state {
        SpaceRoomListPaginationState::Idle { end_reached } => Paging::Idle { end: *end_reached },
        SpaceRoomListPaginationState::Loading => Paging::Loading,
    }
}

/// Forwards a browser's children, paging state and space summary to the
/// UI until the browser closes.
async fn forward(
    list: Arc<SpaceRoomList>,
    browser: u64,
    keys: Keys,
    vias: Vias,
    events: mpsc::UnboundedSender<AccountEvent>,
) {
    let send = |update: HierarchyUpdate| {
        events
            .send(AccountEvent::Hierarchy { browser, update })
            .is_ok()
    };
    let note_vias = |rooms: &[&SpaceRoom]| {
        if let Ok(mut map) = vias.lock() {
            for room in rooms {
                map.insert(keys.room(&room.room_id), room.via.clone());
            }
        }
    };
    let (initial, rooms) = list.subscribe_to_room_updates().await;
    note_vias(&initial.iter().collect::<Vec<_>>());
    let values = initial.iter().map(|r| child(&keys, r)).collect();
    if !send(HierarchyUpdate::Rooms(vec![VectorDiff::Reset { values }])) {
        return;
    }
    let mut rooms = std::pin::pin!(rooms);
    let mut states = std::pin::pin!(list.subscribe_to_pagination_state_updates());
    let mut spaces = std::pin::pin!(list.subscribe_to_space_updates());
    loop {
        let update = tokio::select! {
            diffs = rooms.next() => {
                let Some(diffs) = diffs else { break };
                let mut seen: Vec<&SpaceRoom> = Vec::new();
                for diff in &diffs {
                    match diff {
                        VectorDiff::Append { values } | VectorDiff::Reset { values } => {
                            seen.extend(values.iter());
                        }
                        VectorDiff::PushFront { value }
                        | VectorDiff::PushBack { value }
                        | VectorDiff::Insert { value, .. }
                        | VectorDiff::Set { value, .. } => seen.push(value),
                        _ => {}
                    }
                }
                note_vias(&seen);
                HierarchyUpdate::Rooms(
                    diffs
                        .into_iter()
                        .map(|diff| diff.map(|r| child(&keys, &r)))
                        .collect(),
                )
            }
            state = states.next() => {
                let Some(state) = state else { break };
                HierarchyUpdate::Paging(paging(&state))
            }
            space = spaces.next() => {
                let Some(space) = space else { break };
                let Some(space) = space else { continue };
                HierarchyUpdate::Space {
                    name: space.display_name,
                    topic: space.topic,
                    members: space.num_joined_members,
                }
            }
        };
        if !send(update) {
            break;
        }
    }
}

impl Hierarchies {
    /// Opens browser `browser` on `target` for the context (account and
    /// space) the UI's layout gave it, and starts forwarding its
    /// hierarchy as [`AccountEvent::Hierarchy`]. Nothing is requested yet:
    /// the first page waits for a permit. A browser already open under the
    /// number is closed first.
    ///
    /// # Errors
    ///
    /// [`HierarchyError::UnknownSpace`] when `target` is a key this
    /// account's interner does not hold.
    pub async fn open(
        &mut self,
        client: &Client,
        keys: &Keys,
        events: &mpsc::UnboundedSender<AccountEvent>,
        browser: u64,
        target: SpaceTarget,
        context: BrowserContext,
    ) -> Result<(), HierarchyError> {
        let room_id = match target {
            SpaceTarget::Room(key) => keys.room_id(key).ok_or(HierarchyError::UnknownSpace)?,
            SpaceTarget::Ref(handle) => handle.0,
        };
        self.close(browser);
        let key = keys.room(&room_id);
        let _sent = events.send(AccountEvent::Hierarchy {
            browser,
            update: HierarchyUpdate::Opened {
                space: key,
                handle: SpaceRef(room_id.clone()),
            },
        });
        let list = Arc::new(SpaceRoomList::new(client.clone(), room_id.clone()).await);
        let vias: Vias = Arc::default();
        let task = tokio::spawn(forward(
            Arc::clone(&list),
            browser,
            keys.clone(),
            Arc::clone(&vias),
            events.clone(),
        ));
        self.open.insert(
            browser,
            Open {
                list,
                space: room_id,
                leave: None,
                context,
                vias,
                task,
            },
        );
        Ok(())
    }

    /// Loads the next page of browser `browser`'s hierarchy under
    /// `permit`, through this account's client. The permit must name the
    /// browser's own account and space; any other pages nothing. Once the
    /// last page is loaded, paging again requests nothing (the SDK's
    /// `paginate` returns at once).
    ///
    /// # Errors
    ///
    /// [`HierarchyError::NotOpen`], [`HierarchyError::WrongPermit`], or
    /// [`HierarchyError::Failed`] when the request failed; the UI then sees
    /// [`Paging::Failed`].
    pub async fn page(
        &self,
        events: &mpsc::UnboundedSender<AccountEvent>,
        browser: u64,
        permit: HierarchyPermit,
    ) -> Result<(), HierarchyError> {
        let open = self.open.get(&browser).ok_or(HierarchyError::NotOpen)?;
        let report = |paging: Paging| {
            let _sent = events.send(AccountEvent::Hierarchy {
                browser,
                update: HierarchyUpdate::Paging(paging),
            });
        };
        if permit.account() != open.context.account || permit.space() != open.context.space {
            // The UI marked the browser loading when it sent the permit.
            report(Paging::Failed);
            return Err(HierarchyError::WrongPermit);
        }
        let list = Arc::clone(&open.list);
        let result = list.paginate().await;
        let state = list.pagination_state();
        let end = matches!(
            state,
            SpaceRoomListPaginationState::Idle { end_reached: true }
        );
        log_events::ended!(
            result.is_ok(), debug | warn,
            name: log_events::ACCOUNT_HIERARCHY_PAGED,
            ok = result.is_ok(), end
        );
        if let Err(error) = &result {
            fault::failed("page_hierarchy", error);
            report(Paging::Failed);
            return Err(HierarchyError::Failed);
        }
        // The state as paging left it, and the space's summary, also when
        // the forwarding task subscribed after the change, or `paginate`
        // returned at once because the last page was loaded.
        report(paging(&state));
        if let Some(space) = list.space() {
            let _sent = events.send(AccountEvent::Hierarchy {
                browser,
                update: HierarchyUpdate::Space {
                    name: space.display_name,
                    topic: space.topic,
                    members: space.num_joined_members,
                },
            });
        }
        Ok(())
    }

    /// Child `room` of browser `browser` by its ID, with the `via` servers
    /// its `m.space.child` event names.
    ///
    /// # Errors
    ///
    /// [`HierarchyError::NotOpen`], or [`HierarchyError::UnknownChild`] when
    /// the browser does not list the room.
    pub(super) fn child(
        &self,
        keys: &Keys,
        browser: u64,
        room: RoomKey,
    ) -> Result<(OwnedRoomId, Vec<OwnedServerName>), HierarchyError> {
        let open = self.open.get(&browser).ok_or(HierarchyError::NotOpen)?;
        let via = open
            .vias
            .lock()
            .ok()
            .and_then(|map| map.get(&room).cloned())
            .ok_or(HierarchyError::UnknownChild)?;
        let id = keys.room_id(room).ok_or(HierarchyError::UnknownChild)?;
        Ok((id, via))
    }

    /// Joins child `room` of browser `browser` through this account, over
    /// the `via` servers its `m.space.child` event names.
    ///
    /// # Errors
    ///
    /// [`HierarchyError::NotOpen`], [`HierarchyError::UnknownChild`] when the
    /// browser does not list the room, [`HierarchyError::Forbidden`] when the
    /// homeserver does not allow the account to join it, or
    /// [`HierarchyError::Failed`] when the join failed.
    pub async fn join(
        &self,
        client: &Client,
        keys: &Keys,
        browser: u64,
        room: RoomKey,
    ) -> Result<(), HierarchyError> {
        let (room_id, via) = self.child(keys, browser, room)?;
        client
            .join_room_by_id_or_alias(<&RoomOrAliasId>::from(&*room_id), &via)
            .await
            .map(|_room| ())
            .map_err(|error| {
                fault::failed("join_child", &error);
                if matches!(error.client_api_error_kind(), Some(ErrorKind::Forbidden)) {
                    HierarchyError::Forbidden
                } else {
                    HierarchyError::Failed
                }
            })
    }

    /// Child `room` of browser `browser` and the `via` servers of its
    /// `m.space.child` event, for a preview of it (D730).
    pub(super) fn target(
        &self,
        keys: &Keys,
        browser: u64,
        room: RoomKey,
    ) -> PreviewOutcome<Target> {
        let via = self
            .open
            .get(&browser)
            .and_then(|open| open.vias.lock().ok()?.get(&room).cloned())
            .ok_or(PreviewError::NoRoomNamed)?;
        let id = keys.room_id(room).ok_or(PreviewError::NoRoomNamed)?;
        Ok(Target { id: id.into(), via })
    }

    /// A summary of child `room` of browser `browser`, through this
    /// account: from the account's own store for a room it has joined, else
    /// from the room summary endpoint of its homeserver, over the `via`
    /// servers of the child's `m.space.child` event. Nothing else is asked:
    /// no public-room directory search and no room state.
    ///
    /// # Errors
    ///
    /// [`HierarchyError::NotOpen`], [`HierarchyError::UnknownChild`] when the
    /// browser does not list the room, or [`HierarchyError::Failed`] when the
    /// server gave no summary.
    pub async fn preview(
        &self,
        client: &Client,
        keys: &Keys,
        browser: u64,
        room: RoomKey,
    ) -> Result<ChildPreview, HierarchyError> {
        let (room_id, via) = self.child(keys, browser, room)?;
        let id = <&RoomOrAliasId>::from(&*room_id);
        // Where the preview comes from is the core's answer, over the
        // account's membership as the SDK holds it (SH-8).
        let held = client
            .get_room(&room_id)
            .map(|r| super::actor::membership(r.state()));
        let found = match preview_source(held) {
            // matrix-sdk 0.20.0 answers from its store for a joined or a
            // banned room, with no request (`Client::get_room_preview`).
            PreviewSource::Store => client.get_room_preview(id, via).await,
            PreviewSource::Summary => {
                RoomPreview::from_room_summary(client, room_id.clone(), id, via).await
            }
        };
        found.map(|p| preview(&p)).map_err(|error| {
            fault::failed("preview_child", &error);
            HierarchyError::Failed
        })
    }

    /// Opens the leave question for browser `browser`'s space: the SDK's
    /// list of the space and the rooms and subspaces under it that the
    /// account has joined, each with whether the account is its last
    /// owner. Kept until [`Self::leave`] or [`Self::cancel_leave`].
    ///
    /// # Errors
    ///
    /// [`HierarchyError::NotOpen`], or [`HierarchyError::NotJoined`] when the
    /// account has not joined the space.
    pub async fn prepare_leave(
        &mut self,
        spaces: &SpaceService,
        keys: &Keys,
        browser: u64,
    ) -> Result<Vec<LeaveRoom>, HierarchyError> {
        let open = self.open.get_mut(&browser).ok_or(HierarchyError::NotOpen)?;
        let handle = spaces
            .leave_space(&open.space)
            .await
            .map_err(|_e| HierarchyError::NotJoined)?;
        let rooms = handle
            .rooms()
            .iter()
            .map(|r| LeaveRoom {
                room: keys.room(&r.space_room.room_id),
                name: r.space_room.display_name.clone(),
                is_space: matches!(r.space_room.room_type, Some(RoomType::Space)),
                is_target: r.space_room.room_id == open.space,
                last_owner: r.is_last_owner,
            })
            .collect();
        open.leave = Some(handle);
        Ok(rooms)
    }

    /// Leaves browser `browser`'s space and, with it, the rooms of the
    /// leave question that `rooms` names, through this account, in the
    /// SDK's order: the deepest first, the space last. The space is always
    /// left; a room the question did not list is not. Each is left by
    /// `super::membership::leave_listed`, since the SDK's own
    /// `LeaveSpaceHandle::leave` would also leave whatever rooms their
    /// creators named as predecessors (D281, B220). `reason` goes with each
    /// (D463).
    ///
    /// # Errors
    ///
    /// [`HierarchyError::NotOpen`], [`HierarchyError::NoLeave`] when no
    /// question is open, or [`HierarchyError::Failed`] when a leave failed:
    /// leaving stops at the first failure, so the rooms before it are left.
    pub async fn leave(
        &mut self,
        client: &Client,
        keys: &Keys,
        browser: u64,
        rooms: &[RoomKey],
        reason: Option<&Reason>,
    ) -> Result<(), HierarchyError> {
        let open = self.open.get_mut(&browser).ok_or(HierarchyError::NotOpen)?;
        let handle = open.leave.take().ok_or(HierarchyError::NoLeave)?;
        let space = keys.room(&open.space);
        for listed in handle.rooms() {
            let room = keys.room(&listed.space_room.room_id);
            if room == space || rooms.contains(&room) {
                super::membership::leave_listed(client, keys, room, reason)
                    .await
                    .map_err(|e| {
                        // A request that failed was logged where it was made.
                        if e == MembershipError::UnknownRoom {
                            fault::failed_by("leave_space", "unknown_room");
                        }
                        HierarchyError::Failed
                    })?;
            }
        }
        Ok(())
    }

    /// Drops browser `browser`'s leave question, if it has one.
    pub fn cancel_leave(&mut self, browser: u64) {
        if let Some(open) = self.open.get_mut(&browser) {
            open.leave = None;
        }
    }

    /// Closes browser `browser`, if it is open, and stops forwarding.
    pub fn close(&mut self, browser: u64) {
        if let Some(open) = self.open.remove(&browser) {
            open.task.abort();
        }
    }

    /// Closes every browser.
    pub fn close_all(&mut self) {
        for (_, open) in self.open.drain() {
            open.task.abort();
        }
    }
}

impl Drop for Hierarchies {
    fn drop(&mut self) {
        self.close_all();
    }
}

/// What [`super::actor::Command::JoinChild`] answers with.
pub type JoinOutcome = Result<(), HierarchyError>;

/// A reply channel for [`super::actor::Command::JoinChild`], so the UI
/// needs no tokio of its own.
pub fn join_reply() -> (
    tokio::sync::oneshot::Sender<JoinOutcome>,
    tokio::sync::oneshot::Receiver<JoinOutcome>,
) {
    tokio::sync::oneshot::channel()
}

/// A reply channel for the other browser commands that answer
/// ([`super::actor::Command::PreviewChild`], `PrepareLeave`, `LeaveSpace`),
/// so the UI needs no tokio of its own.
pub fn space_reply<T>() -> (
    tokio::sync::oneshot::Sender<T>,
    tokio::sync::oneshot::Receiver<T>,
) {
    tokio::sync::oneshot::channel()
}
