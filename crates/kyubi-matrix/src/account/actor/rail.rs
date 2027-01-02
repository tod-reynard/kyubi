// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The space rail: which spaces have a tab, in which order, and what a move
//! writes ([D940](../../../../../docs/architecture.md#decision-records)).
//!
//! Every choice here is `kyubi_core::rail_order`'s ([verification.md
//! §162](../../../../../docs/verification.md#162-how-the-rails-are-arranged)).
//! This module reads what it decides on, from the client's local state and
//! the account's sealed settings, and carries out what it answers. Showing
//! the rail sends nothing. One request is made here: the order of a
//! top-level space in the room account data of
//! `org.matrix.msc3230.space_order`, under the core's `ShareOrderPermit`,
//! which exists only for a move the user made while
//! `interface.navigator.share_space_order` is on.

use std::collections::HashMap;
use std::sync::Arc;

use eyeball_im::{Vector, VectorDiff};
use futures_util::StreamExt as _;
use kyubi_core::gate::SettingsMemo;
use kyubi_core::rail_order::{
    self, ArrangedSpace, KeptOrder, RailSpace, ShareOrderPermit, SpaceTab as Choice,
};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::config::set_room_account_data;
use matrix_sdk::ruma::events::RoomAccountDataEventType;
use matrix_sdk::ruma::events::space_order::SpaceOrderEventContent;
use matrix_sdk::ruma::{OwnedRoomId, RoomId, SpaceChildOrder};
use matrix_sdk::sync::RoomUpdates;
use matrix_sdk::{Client, Room, RoomState};
use matrix_sdk_ui::spaces::{SpaceRoom, SpaceService};
use serde_json::Value;
use tokio::sync::{Mutex, broadcast, mpsc, watch};
use tokio::task::{Id, JoinError, JoinHandle, JoinSet};
use tracing::Instrument as _;

use super::space_lists::SpaceLists;
use super::{AccountEvent, Actor};
use crate::account::room_settings::{
    RoomChange, RoomSettingsError, RoomSettingsLookups, SealedRooms, SpaceInputs, read_space_inputs,
};
use crate::account::rows::{self, Keys, RoomKey, SpaceTab};
use crate::log_events;

/// The setting that lets a move write the shared order.
const SHARE_ORDER: &str = "interface.navigator.share_space_order";
/// The setting that says whether a space has a tab.
const TAB: &str = "interface.navigator.space_tab";
/// The setting that holds a moved space's order.
const PLACE: &str = "interface.navigator.space_place";

/// The account's rail: what follows it, and the orders on their way to the
/// homeserver.
pub(super) struct Rail {
    reader: Arc<Reader>,
    task: JoinHandle<()>,
    /// The requests in flight, one for a space at most.
    requests: JoinSet<bool>,
    /// The space of each request, and what is sent of it.
    sending: HashMap<Id, Sending>,
    /// The newest order that waits for a space's request to end.
    waiting: HashMap<u64, ShareOrderPermit>,
}

/// One order on its way.
struct Sending {
    space: u64,
    order: Vec<u8>,
    /// How many shared orders of the space that were no echo had come from a
    /// sync before.
    heard: u64,
}

/// What reads the rail, for the task that follows it and for the actor.
struct Reader {
    client: Client,
    keys: Keys,
    spaces: Arc<SpaceService>,
    events: mpsc::UnboundedSender<AccountEvent>,
    /// The account's `acct-id` and its settings route; none, and no space is
    /// arranged.
    route: Option<(String, RoomSettingsLookups)>,
    /// The settings generation, bumped when the settings changed.
    refresh: watch::Receiver<u64>,
    /// Held while the rail is read, so that an older report never follows a
    /// newer one.
    state: Mutex<State>,
}

/// What was read of the rail.
struct State {
    /// The top-level joined spaces, as the SDK lists them.
    top: SpaceLists<SpaceRoom>,
    /// What the settings say of each space, and what that was asked with.
    own: HashMap<OwnedRoomId, Own>,
    inputs: Option<SpaceInputs>,
    memo: SettingsMemo,
    /// The orders the homeserver accepted and no sync has brought back yet,
    /// oldest first. The last is the space's shared one.
    accepted: HashMap<OwnedRoomId, Vec<Vec<u8>>>,
    /// How many shared orders of each space came from a sync that were none
    /// of those.
    heard: HashMap<OwnedRoomId, u64>,
    /// How many times syncs were missed, each of which may have brought one.
    missed: u64,
    /// What was last reported.
    last: Option<Shown>,
}

impl State {
    fn heard(&self, space: &RoomId) -> u64 {
        self.heard.get(space).copied().unwrap_or(0) + self.missed
    }

    /// Takes a shared order that a sync brought (RA-16): one of the accepted
    /// ones has come back with those before it, and any other is newer than
    /// all of them.
    fn hear(&mut self, space: &RoomId, order: Option<&[u8]>) {
        let accepted = self.accepted.get_mut(space);
        let echo = order.and_then(|order| {
            let accepted = accepted.as_deref()?;
            rail_order::echo_of(accepted, order)
        });
        if let (Some(accepted), Some(at)) = (accepted, echo) {
            accepted.drain(..=at);
        } else {
            self.accepted.remove(space);
            *self.heard.entry(space.to_owned()).or_default() += 1;
        }
    }

    /// Takes that syncs were missed: what the client's store holds counts.
    fn miss(&mut self) {
        self.accepted.clear();
        self.missed += 1;
    }
}

/// A space's own settings.
#[derive(Clone, Default)]
struct Own {
    choice: Option<Choice>,
    kept: Option<Vec<u8>>,
}

/// What the interface was told.
#[derive(Clone, PartialEq, Eq)]
struct Shown {
    rail: Vec<SpaceTab>,
    outside: Vec<RoomKey>,
}

/// A joined space with all that arranges it.
struct Placed {
    id: OwnedRoomId,
    space: u64,
    top_level: bool,
    choice: Choice,
    kept: Option<Vec<u8>>,
    shared: Option<Vec<u8>>,
}

impl Placed {
    fn on_rail(&self) -> RailSpace {
        RailSpace {
            space: self.space,
            top_level: self.top_level,
            choice: self.choice,
            order: rail_order::effective_order(self.kept.as_deref(), self.shared.as_deref()),
        }
    }
}

/// The setting's value as the core names it.
fn choice(value: &Value) -> Option<Choice> {
    match value.as_str()? {
        "automatic" => Some(Choice::Automatic),
        "shown" => Some(Choice::Shown),
        "hidden" => Some(Choice::Hidden),
        _ => None,
    }
}

/// The setting's value for a choice; nothing is kept for the default.
fn choice_value(choice: Choice) -> Option<Value> {
    match choice {
        Choice::Automatic => None,
        Choice::Shown => Some("shown".into()),
        Choice::Hidden => Some("hidden".into()),
    }
}

/// The order the space's account data in the client's store holds. One that
/// is not valid does not deserialize, and is none.
async fn shared_order(room: &Room) -> Option<Vec<u8>> {
    let event = room
        .account_data_static::<SpaceOrderEventContent>()
        .await
        .ok()??;
    let content = event.deserialize().ok()?.content;
    Some(content.order.as_str().as_bytes().to_vec())
}

impl Reader {
    /// Asks what the settings say of every space, when the core's memo says
    /// that is due (GT-10). Without an answer what was read before stays.
    async fn read_own(&self, state: &mut State) {
        let Some((account, lookups)) = &self.route else {
            return;
        };
        let generation = *self.refresh.borrow();
        let inputs = read_space_inputs(&self.client).await;
        let same_inputs = state.inputs.as_ref() == Some(&inputs);
        if !state.memo.lookup_due(same_inputs, generation) {
            return;
        }
        let tabs = lookups.ask_spaces(account, &inputs, TAB).await;
        let places = lookups.ask_spaces(account, &inputs, PLACE).await;
        let answer = tabs.zip(places);
        state.memo.after_lookup(answer.is_some(), generation);
        let Some((tabs, places)) = answer else {
            return;
        };
        state.own = inputs
            .spaces()
            .map(ToOwned::to_owned)
            .zip(tabs.into_iter().zip(places))
            .map(|(id, (tab, place))| {
                let own = Own {
                    choice: tab.own.as_ref().and_then(choice),
                    kept: place
                        .own
                        .as_ref()
                        .and_then(Value::as_str)
                        .map(|order| order.as_bytes().to_vec()),
                };
                (id, own)
            })
            .collect();
        state.inputs = Some(inputs);
    }

    /// Every joined space: the top-level ones first in the SDK's order, then
    /// the others, by room ID.
    async fn placed(&self, state: &mut State) -> Vec<Placed> {
        self.read_own(state).await;
        let joined = |id: &RoomId| {
            self.client
                .get_room(id)
                .filter(|room| room.state() == RoomState::Joined)
        };
        let top: Vec<Room> = state
            .top
            .whole()
            .iter()
            .filter_map(|space| joined(&space.room_id))
            .collect();
        let mut below = self.client.joined_space_rooms();
        below.retain(|room| top.iter().all(|t| t.room_id() != room.room_id()));
        below.sort_by(|a, b| a.room_id().cmp(b.room_id()));
        let levels = [(top, true), (below, false)];
        let mut placed = Vec::new();
        for (rooms, top_level) in levels {
            for room in rooms {
                let id = room.room_id().to_owned();
                let own = state.own.get(&id).cloned().unwrap_or_default();
                let accepted = state.accepted.get(&id).and_then(|orders| orders.last());
                let shared = match accepted {
                    Some(order) => Some(order.clone()),
                    None => shared_order(&room).await,
                };
                placed.push(Placed {
                    space: self.keys.room(&id).0,
                    top_level,
                    choice: own.choice.unwrap_or(Choice::Automatic),
                    kept: own.kept,
                    shared,
                    id,
                });
            }
        }
        placed
    }

    /// A joined space that is not a top-level one, as the SDK lists it. Its
    /// graph of the spaces is built by a task of its own, which may not have
    /// taken the sync yet that this one has: then it is built now.
    async fn space_below(&self, id: &RoomId) -> Option<SpaceRoom> {
        if let Some(room) = self.spaces.get_space_room(id).await {
            return Some(room);
        }
        let _top = self.spaces.top_level_joined_spaces().await;
        self.spaces.get_space_room(id).await
    }

    /// Reports the rail, if it is not as it was last reported. Whether
    /// anyone still hears it.
    async fn report(&self) -> bool {
        let mut state = self.state.lock().await;
        let placed = self.placed(&mut state).await;
        let spaces: Vec<RailSpace> = placed.iter().map(Placed::on_rail).collect();
        let mut rail = Vec::new();
        for space in rail_order::rail(&spaces) {
            let Some(one) = placed.iter().find(|p| p.space == space) else {
                continue;
            };
            let listed = state.top.whole().iter().find(|s| s.room_id == one.id);
            let room = match listed {
                Some(room) => Some(room.clone()),
                None => self.space_below(&one.id).await,
            };
            rail.extend(room.map(|room| rows::space(&self.keys, &room)));
        }
        let shown = Shown {
            rail,
            outside: rail_order::outside(&spaces)
                .into_iter()
                .map(RoomKey)
                .collect(),
        };
        if state.last.as_ref() == Some(&shown) {
            return !self.events.is_closed();
        }
        let values: Vector<SpaceTab> = shown.rail.iter().cloned().collect();
        let outside = AccountEvent::OutsideSpaces(shown.outside.clone());
        state.last = Some(shown);
        self.events.send(outside).is_ok()
            && self
                .events
                .send(AccountEvent::Spaces(vec![VectorDiff::Reset { values }]))
                .is_ok()
    }

    /// Notes the shared orders a sync brought. Whether the sync may have
    /// changed the rail.
    async fn hear(&self, updates: &RoomUpdates) -> bool {
        let mut concerns = !updates.left.is_empty();
        let event_type = RoomAccountDataEventType::SpaceOrder.to_string();
        for (id, update) in &updates.joined {
            concerns |= self.client.get_room(id).is_some_and(|room| room.is_space());
            let ordered = update.account_data.iter().rfind(|event| {
                event.get_field::<String>("type").ok().flatten().as_ref() == Some(&event_type)
            });
            if let Some(event) = ordered {
                let content = event.get_field::<SpaceOrderEventContent>("content");
                let order = content.ok().flatten().map(|content| content.order);
                let order = order.as_ref().map(|order| order.as_str().as_bytes());
                self.state.lock().await.hear(id, order);
            }
        }
        concerns
    }

    /// Whether moves write the shared order. A setting that cannot be read
    /// is off.
    async fn shares(&self) -> bool {
        let Some((account, lookups)) = &self.route else {
            return false;
        };
        lookups
            .ask_account(account, &[SHARE_ORDER.to_owned()])
            .await
            .and_then(|values| values.into_iter().next().flatten())
            .and_then(|value| value.as_bool())
            == Some(true)
    }

    fn room(&self, space: u64) -> Option<Room> {
        let id = self.keys.room_id(RoomKey(space))?;
        self.client.get_room(&id)
    }
}

impl Rail {
    /// Reports the rail now, when the settings change and when a sync
    /// changes what decides it.
    pub(super) async fn start(
        client: Client,
        keys: Keys,
        spaces: Arc<SpaceService>,
        events: mpsc::UnboundedSender<AccountEvent>,
        route: Option<(String, RoomSettingsLookups)>,
        mut refresh: watch::Receiver<u64>,
    ) -> Self {
        let mut updates = client.subscribe_to_all_room_updates();
        let (initial, mut stream) = spaces.subscribe_to_top_level_joined_spaces().await;
        let reader = Arc::new(Reader {
            client,
            keys,
            spaces,
            events,
            route,
            refresh: refresh.clone(),
            state: Mutex::new(State {
                top: SpaceLists::new(initial),
                own: HashMap::new(),
                inputs: None,
                memo: SettingsMemo::unasked(),
                accepted: HashMap::new(),
                heard: HashMap::new(),
                missed: 0,
                last: None,
            }),
        });
        let watching = Arc::clone(&reader);
        let task = tokio::spawn(
            async move {
                refresh.mark_unchanged();
                let mut heard = watching.report().await;
                while heard {
                    let due = tokio::select! {
                        diffs = stream.next() => {
                            let Some(diffs) = diffs else { break };
                            watching.state.lock().await.top.take(diffs)
                        }
                        changed = refresh.changed() => {
                            if changed.is_err() { break }
                            true
                        }
                        update = updates.recv() => match update {
                            Ok(update) => watching.hear(&update).await,
                            Err(broadcast::error::RecvError::Lagged(_)) => {
                                watching.state.lock().await.miss();
                                true
                            }
                            Err(broadcast::error::RecvError::Closed) => break,
                        },
                    };
                    heard = !due || watching.report().await;
                }
            }
            .in_current_span(),
        );
        Self {
            reader,
            task,
            requests: JoinSet::new(),
            sending: HashMap::new(),
            waiting: HashMap::new(),
        }
    }

    /// Reports the rail, unless it is as last reported: the interface has it
    /// before the change that moved it is answered.
    pub(super) async fn report(&self) {
        let _heard = self.reader.report().await;
    }

    /// Ends the task and the requests, and waits until they have let go of
    /// the client.
    pub(super) async fn stop(&mut self) {
        self.task.abort();
        let _aborted = (&mut self.task).await;
        self.requests.shutdown().await;
    }

    /// Moves `space` to the place `to` of the rail, as the core arranges it:
    /// what is kept is on disk before anything is sent.
    async fn arrange(
        &mut self,
        sealed: &SealedRooms,
        space: RoomKey,
        to: usize,
    ) -> Result<(), RoomSettingsError> {
        let sharing = self.reader.shares().await;
        let placed = {
            let mut state = self.reader.state.lock().await;
            self.reader.placed(&mut state).await
        };
        let spaces: Vec<ArrangedSpace> = placed
            .iter()
            .map(|one| ArrangedSpace {
                space: one.space,
                top_level: one.top_level,
                choice: one.choice,
                kept: one.kept.clone(),
                shared: one.shared.clone(),
                sent: self.sent(one.space),
            })
            .collect();
        let Some(writes) = rail_order::arrange(&spaces, space.0, to, sharing) else {
            return Ok(());
        };
        let mut changes = Vec::new();
        let mut permits = Vec::new();
        for (space, write) in writes {
            let kept = match write.kept {
                KeptOrder::Unchanged => None,
                KeptOrder::Keep(order) => Some(Some(order)),
                KeptOrder::Drop => Some(None),
            };
            if let Some(order) = kept
                && let Some(one) = placed.iter().find(|p| p.space == space)
            {
                changes.push((one.id.clone(), vec![place_change(order.as_deref())]));
            }
            permits.extend(write.share);
        }
        if !changes.is_empty() {
            sealed.edit_spaces(changes).await?;
        }
        for permit in permits {
            if self.sending.values().any(|s| s.space == permit.space()) {
                self.waiting.insert(permit.space(), permit);
            } else {
                self.send(&permit).await;
            }
        }
        Ok(())
    }

    /// The order of `space` that is on its way: the newest that waits, or
    /// else the one sent.
    fn sent(&self, space: u64) -> Option<Vec<u8>> {
        let waits = self.waiting.get(&space).map(|p| p.order().to_vec());
        waits.or_else(|| {
            let sent = self.sending.values().find(|s| s.space == space)?;
            Some(sent.order.clone())
        })
    }

    /// Sends one order to the account's homeserver, on a task of its own. It
    /// gives up after a few tries, which the user hears: the SDK would go on
    /// for a quarter of an hour, also after sharing was turned off.
    async fn send(&mut self, permit: &ShareOrderPermit) {
        let order = permit.order().to_vec();
        let Some(room) = self.reader.room(permit.space()) else {
            return;
        };
        let state = self.reader.state.lock().await;
        let heard = state.heard(room.room_id());
        drop(state);
        let content = std::str::from_utf8(&order)
            .ok()
            .and_then(|order| SpaceChildOrder::parse(order).ok())
            .map(SpaceOrderEventContent::new);
        let request = content.and_then(|content| {
            let user = room.own_user_id().to_owned();
            let space = room.room_id().to_owned();
            set_room_account_data::v3::Request::new(user, space, &content).ok()
        });
        let request = async move {
            match request {
                Some(request) => room
                    .client()
                    .send(request)
                    .with_request_config(RequestConfig::short_retry())
                    .await
                    .is_ok(),
                None => false,
            }
        };
        let id = self.requests.spawn(request.in_current_span()).id();
        let sending = Sending {
            space: permit.space(),
            order,
            heard,
        };
        self.sending.insert(id, sending);
    }

    /// The next answer to a request; never one while none is in flight.
    pub(super) async fn answered(&mut self) -> Result<(Id, bool), JoinError> {
        match self.requests.join_next_with_id().await {
            Some(answer) => answer,
            None => std::future::pending().await,
        }
    }

    /// Takes the answer to a request, one that ended without any as a
    /// refusal: an accepted order is the shared one from here on and is no
    /// longer kept, and the newest order that waited goes next. Whether the
    /// homeserver refused the last order of the space.
    async fn take(&mut self, sealed: &SealedRooms, answer: Result<(Id, bool), JoinError>) -> bool {
        let (id, accepted) = match answer {
            Ok((id, accepted)) => (id, accepted),
            Err(ended) => (ended.id(), false),
        };
        let Some(sending) = self.sending.remove(&id) else {
            return false;
        };
        log_events::ended!(
            accepted, debug | warn,
            name: log_events::ACCOUNT_SPACE_ORDER_SENT,
            ok = accepted
        );
        let space = sending.space;
        let more = self.waiting.contains_key(&space);
        let Some(room) = self.reader.room(space) else {
            self.waiting.remove(&space);
            return false;
        };
        let room = room.room_id().to_owned();
        let kept = {
            let mut state = self.reader.state.lock().await;
            self.reader.read_own(&mut state).await;
            if accepted && state.heard(&room) == sending.heard {
                let orders = state.accepted.entry(room.clone()).or_default();
                orders.push(sending.order.clone());
            }
            state.own.get(&room).and_then(|own| own.kept.clone())
        };
        if rail_order::drops_kept(kept.as_deref(), &sending.order, accepted, more) {
            let drop = vec![(room, vec![place_change(None)])];
            // Kept on, it goes on before the shared order, which is the same.
            let _kept = sealed.edit_spaces(drop).await;
        }
        if let Some(next) = self.waiting.remove(&space)
            && self.reader.shares().await
        {
            self.send(&next).await;
            return false;
        }
        !accepted
    }
}

impl Drop for Rail {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// A space's place set to `order`, or taken away.
fn place_change(order: Option<&[u8]>) -> RoomChange {
    RoomChange {
        key: PLACE.to_owned(),
        value: order.map(|order| String::from_utf8_lossy(order).into_owned().into()),
    }
}

impl Actor {
    /// [`super::Command::ArrangeSpace`].
    pub(super) async fn arrange_space(
        &mut self,
        space: RoomKey,
        to: usize,
    ) -> Result<(), RoomSettingsError> {
        let _room = self.settings_room(space)?;
        let arranged = self.rail.arrange(&self.rooms, space, to).await;
        self.gate.refresh_room_settings();
        // The interface showed the move already: it hears how the rail is
        // also where that is as before.
        self.rail.reader.state.lock().await.last = None;
        self.rail.report().await;
        arranged
    }

    /// [`super::Command::PinSpace`].
    pub(super) async fn pin_space(
        &mut self,
        space: RoomKey,
        pinned: bool,
    ) -> Result<(), RoomSettingsError> {
        let room = self.settings_room(space)?;
        let top_level = {
            let state = self.rail.reader.state.lock().await;
            let mut top = state.top.whole().iter();
            top.any(|space| space.room_id == room.room_id())
        };
        let change = RoomChange {
            key: TAB.to_owned(),
            value: choice_value(rail_order::choice_for(top_level, pinned)),
        };
        let changes = vec![(room.room_id().to_owned(), vec![change])];
        self.rooms.edit_spaces(changes).await?;
        self.gate.refresh_room_settings();
        self.rail.report().await;
        Ok(())
    }

    /// Takes the answer to a request for a space's order, and tells the
    /// interface of a refusal.
    pub(super) async fn order_answered(&mut self, answer: Result<(Id, bool), JoinError>) {
        let refused = self.rail.take(&self.rooms, answer).await;
        self.gate.refresh_room_settings();
        self.rail.report().await;
        if refused {
            let _sent = self.events.send(AccountEvent::SpaceOrderNotShared);
        }
    }
}
