// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The image packs a room's custom emoji and stickers come from
//! ([D511](../../../../docs/architecture.md#decision-records);
//! [verification.md §118](../../../../docs/verification.md#118-image-packs)).
//!
//! The UI asks for a room's packs with `Command::LoadImagePacks` and is
//! answered with `AccountEvent::ImagePacks`: at once with what the account's
//! store holds, and once more when a request brought the packs that go by
//! the proposal's older names. Which packs there are, in what order, what an
//! image is for and when to ask again are the core's (`pack_list`,
//! `image_use`, `packs_due`); this file reads the events, asks and converts.
//!
//! The one request is a sliding sync of its own (egress inventory row 1). It
//! names the room, the spaces it is in and the rooms with a pack enabled
//! for every room, asks for one state event type and no messages, and
//! carries no extension, so the account's sync loop loses nothing to it. It
//! says "offline", as every request of kyubi's does.
//!
//! What a pack says is a stranger's text. Nothing of it, and no `mxc://`
//! address, goes into a log.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::image_packs::{PackSeen, PackUse, image_use, pack_list, packs_due};
use kyubi_core::timing::delay_in;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::sync::sync_events::msc4186;
use matrix_sdk::ruma::events::room::ImageInfo;
use matrix_sdk::ruma::events::sticker::StickerEventContent;
use matrix_sdk::ruma::events::{GlobalAccountDataEventType, StateEventType};
use matrix_sdk::ruma::presence::PresenceState;
use matrix_sdk::ruma::{OwnedMxcUri, OwnedRoomId, UInt};
use matrix_sdk::{Client, Room, RoomDisplayName, RoomState};
use matrix_sdk_ui::spaces::SpaceService;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::Instant;
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy};
use super::encrypted_state::room_name;
use super::previews::{PreviewKey, locked};
use super::rows::{self, Keys, RoomKey};
use crate::fault::{self, Cause};
use crate::log_events;
use crate::storage::keys::random_seed;

/// A pack's state event in the specification.
const ROOM_PACK: &str = "m.room.image_pack";
/// The packs enabled for every room, in the specification.
const ENABLED: &str = "m.image_pack.rooms";
/// The proposal's older names (MSC2545), which Cinny and Sable wrote on
/// 2026-12-23. kyubi only reads them.
const OLDER_ROOM_PACK: &str = "im.ponies.room_emotes";
const OLDER_ENABLED: &str = "im.ponies.emote_rooms";
const OWN_PACK: &str = "im.ponies.user_emotes";

/// The request's connection, apart from the sync loop's: at most 16
/// characters, and a word that names no client.
const CONNECTION: &str = "image-packs";
/// How long the request may take.
const TIMEOUT: Duration = Duration::from_secs(30);
/// The longest wait before a request nobody clicked for, in milliseconds, as
/// for a preview: a reaction that two accounts draw in one frame would
/// otherwise have both ask in one moment.
const SPREAD_MS: u32 = 1000;
/// The longest name a picture or a pack has, in characters: the
/// specification's limit for a shortcode is 100 bytes.
const NAME: usize = 100;
/// The longest description of a picture, in characters.
const DESCRIPTION: usize = 500;

/// A pack of pictures a room's messages may use.
#[derive(Clone, PartialEq, Eq)]
pub struct ImagePack {
    /// Its name: a stranger's text. `None` where neither the pack nor its
    /// room has one.
    pub name: Option<Arc<str>>,
    /// Whether it is the account's own.
    pub own: bool,
    /// Its pictures, by shortcode.
    pub images: Arc<[PackImage]>,
}

impl std::fmt::Debug for ImagePack {
    /// Without the name.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagePack")
            .field("own", &self.own)
            .field("images", &self.images.len())
            .finish_non_exhaustive()
    }
}

/// One picture of a pack.
#[derive(Clone, PartialEq, Eq)]
pub struct PackImage {
    /// Its `mxc://` address, which a message or a reaction that uses it
    /// names. It is never drawn, spoken, logged or put in a snapshot.
    pub uri: Arc<str>,
    /// Which picture, for asking for it and drawing it.
    pub picture: PreviewKey,
    /// Its name, without colons or spaces.
    pub shortcode: Arc<str>,
    /// What it shows, or its name where the pack does not say.
    pub description: Arc<str>,
    /// Whether it may stand in a message's text and be a reaction.
    pub emoji: bool,
    /// Whether it may be sent as a sticker.
    pub sticker: bool,
    /// What the pack states of the file.
    pub stated: Stated,
}

impl std::fmt::Debug for PackImage {
    /// Without the address and the texts.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PackImage")
            .field("picture", &self.picture)
            .field("emoji", &self.emoji)
            .field("sticker", &self.sticker)
            .finish_non_exhaustive()
    }
}

/// What a pack states of a picture's file, as far as a sticker passes it on:
/// numbers alone, and a type that is one of a few.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stated {
    /// The width in pixels.
    pub width: Option<u32>,
    /// The height in pixels.
    pub height: Option<u32>,
    /// The size in bytes.
    pub bytes: Option<u32>,
    /// The media type, when it is one a sticker has.
    pub mimetype: Option<&'static str>,
}

impl PackImage {
    /// The message that sends the picture as a sticker (D512): its address,
    /// its description and what the pack states of its size.
    pub(crate) fn as_sticker(&self) -> StickerEventContent {
        let mut info = ImageInfo::new();
        info.width = self.stated.width.map(UInt::from);
        info.height = self.stated.height.map(UInt::from);
        info.size = self.stated.bytes.map(UInt::from);
        info.mimetype = self.stated.mimetype.map(ToOwned::to_owned);
        let uri = OwnedMxcUri::from(&*self.uri);
        StickerEventContent::new(self.description.as_ref().to_owned(), info, uri)
    }
}

/// The content of a pack's event, under either name, read leniently: one
/// picture that cannot be read leaves the others.
#[derive(Clone, Default, PartialEq, Deserialize)]
struct Content {
    #[serde(default)]
    images: BTreeMap<String, Value>,
    #[serde(default)]
    pack: Value,
}

impl Content {
    /// The content in `value`, if it is a pack with pictures.
    fn of(value: &Value) -> Option<Self> {
        let content = Self::deserialize(value).ok()?;
        (!content.images.is_empty()).then_some(content)
    }

    /// The pack's own name.
    fn name(&self) -> Option<Arc<str>> {
        label(self.pack.get("display_name")?.as_str()?, NAME)
    }

    /// The pictures kyubi can use.
    fn images(&self, keys: &Keys) -> Vec<PackImage> {
        let pack = usage(&self.pack);
        let read = |(shortcode, image): (&String, &Value)| {
            let uri = image.get("url")?.as_str()?;
            let shortcode = code(shortcode)?;
            let usage = image_use(usage(image), pack);
            let body = image.get("body").and_then(Value::as_str);
            Some(PackImage {
                picture: rows::picture(keys, uri)?,
                uri: Arc::from(uri),
                description: body
                    .and_then(|body| label(body, DESCRIPTION))
                    .unwrap_or_else(|| Arc::clone(&shortcode)),
                shortcode,
                emoji: usage.emoji,
                sticker: usage.stickers,
                stated: stated(image.get("info")),
            })
        };
        self.images.iter().filter_map(read).collect()
    }
}

/// What an image or a pack says it is for.
fn usage(of: &Value) -> PackUse {
    let named = |name: &str| {
        of.get("usage")
            .and_then(Value::as_array)
            .is_some_and(|usage| usage.iter().any(|u| u.as_str() == Some(name)))
    };
    PackUse {
        emoji: named("emoticon"),
        stickers: named("sticker"),
    }
}

/// A shortcode as kyubi names the picture: without colons, spaces and
/// control characters, which would end the `:name:` it stands in.
fn code(text: &str) -> Option<Arc<str>> {
    let kept = |c: &char| *c != ':' && !c.is_whitespace() && !c.is_control();
    let code: String = text.chars().filter(kept).take(NAME).collect();
    (!code.is_empty()).then(|| Arc::from(code))
}

/// A stranger's text as one line of at most `most` characters.
pub(super) fn label(text: &str, most: usize) -> Option<Arc<str>> {
    let words = text.split(|c: char| c.is_whitespace() || c.is_control());
    let line = words
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let line: String = line.chars().take(most).collect();
    (!line.is_empty()).then(|| Arc::from(line))
}

/// What a picture's `info` states, as far as a sticker passes it on.
fn stated(info: Option<&Value>) -> Stated {
    let number = |name: &str| {
        let number = info?.get(name)?.as_u64()?;
        u32::try_from(number).ok().filter(|n| *n > 0)
    };
    let mimetype = info.and_then(|info| info.get("mimetype")?.as_str());
    Stated {
        width: number("w"),
        height: number("h"),
        bytes: number("size"),
        mimetype: mimetype.and_then(|given| MIMETYPES.into_iter().find(|known| *known == given)),
    }
}

/// The media types a sticker passes on.
const MIMETYPES: [&str; 6] = [
    "image/png",
    "image/apng",
    "image/gif",
    "image/jpeg",
    "image/webp",
    "image/avif",
];

/// The older-named packs of one room, as last asked for.
#[derive(Default)]
struct Older {
    /// When they were last asked for, in milliseconds since the account
    /// started.
    asked: Option<u64>,
    /// How often an answer changed them.
    changed: u64,
    /// The packs, by state key.
    packs: BTreeMap<String, Content>,
}

/// The account's image packs. What it started ends when this is stopped or
/// dropped.
pub struct Packs {
    reader: Reader,
    tasks: JoinSet<()>,
}

/// What reads and asks.
#[derive(Clone)]
struct Reader {
    client: Client,
    keys: Keys,
    spaces: Arc<SpaceService>,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    started: Instant,
    older: Arc<Mutex<HashMap<OwnedRoomId, Older>>>,
    /// Held while the homeserver is asked, so that a room whose space another
    /// room asked about just now waits for that answer.
    asking: Arc<tokio::sync::Mutex<()>>,
    /// Held from reading the packs until they are sent, so that the last
    /// answer is the newest.
    answering: Arc<tokio::sync::Mutex<()>>,
}

impl Packs {
    /// The packs of the account whose client is `client`.
    #[must_use]
    pub fn new(
        client: Client,
        keys: Keys,
        spaces: Arc<SpaceService>,
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
    ) -> Self {
        Self {
            reader: Reader {
                client,
                keys,
                spaces,
                events,
                busy,
                started: Instant::now(),
                older: Arc::default(),
                asking: Arc::default(),
                answering: Arc::default(),
            },
            tasks: JoinSet::new(),
        }
    }

    /// Answers with the packs of `room`, and asks for the older-named ones
    /// if the core says it is time and the account is `online`: a request
    /// that fails counts as asked for ten minutes. One that only a reaction
    /// `drawn` wants goes out after a random moment.
    pub fn load(&mut self, room: RoomKey, drawn: bool, online: bool) {
        while self.tasks.try_join_next().is_some() {}
        let reader = self.reader.clone();
        self.tasks.spawn(
            async move {
                let _busy = reader.busy.raise();
                reader.load(room, drawn, online).await;
            }
            .instrument(tracing::Span::current()),
        );
    }

    /// Ends every load, and returns once none holds the client any more.
    pub async fn stop(&mut self) {
        self.tasks.shutdown().await;
    }
}

/// The rooms a room's packs come from.
struct Places {
    /// The rooms with a pack enabled for every room, and its state keys.
    enabled: BTreeMap<OwnedRoomId, Vec<String>>,
    /// The room itself, then the joined spaces it is in, the nearest first.
    near: Vec<OwnedRoomId>,
}

impl Places {
    /// Every room with packs of interest, each once.
    fn rooms(&self) -> BTreeSet<&OwnedRoomId> {
        self.near.iter().chain(self.enabled.keys()).collect()
    }
}

impl Reader {
    async fn load(&self, key: RoomKey, drawn: bool, online: bool) {
        let Some(room) = self.keys.room_id(key) else {
            return;
        };
        let places = self.places(room).await;
        let heard = self.heard(&places);
        self.answer(key, &places).await;
        if !online {
            return;
        }
        if drawn && !self.due(&places).is_empty() {
            let wait = random_seed().map_or(SPREAD_MS, |seed| delay_in(seed, 0, SPREAD_MS));
            tokio::time::sleep(Duration::from_millis(wait.into())).await;
        }
        {
            let _turn = self.asking.lock().await;
            self.ask(&places).await;
        }
        // Also what another room's request brought meanwhile.
        if self.heard(&places) != heard {
            self.answer(key, &places).await;
        }
    }

    /// Where to look for the packs of `room`.
    async fn places(&self, room: OwnedRoomId) -> Places {
        let mut enabled: BTreeMap<OwnedRoomId, Vec<String>> = BTreeMap::new();
        for name in [ENABLED, OLDER_ENABLED] {
            let content = self.account_data(name).await;
            let rooms = content.as_ref().and_then(|content| content.get("rooms"));
            for (room, keys) in rooms.and_then(Value::as_object).into_iter().flatten() {
                let (Ok(room), Some(keys)) = (OwnedRoomId::try_from(&**room), keys.as_object())
                else {
                    continue;
                };
                enabled
                    .entry(room)
                    .or_default()
                    .extend(keys.keys().cloned());
            }
        }
        let spaces = self.spaces.joined_ancestors_of(&room).await;
        let near = std::iter::once(room).chain(spaces).collect();
        Places { enabled, near }
    }

    /// The content of the account data event `name`, from the store.
    async fn account_data(&self, name: &str) -> Option<Value> {
        let kind = GlobalAccountDataEventType::from(name);
        let raw = self.client.account().account_data_raw(kind).await.ok()??;
        serde_json::from_str(raw.json().get()).ok()
    }

    /// The room `id` names, while the account is in it.
    fn joined(&self, id: &OwnedRoomId) -> Option<Room> {
        let room = self.client.get_room(id)?;
        (room.state() == RoomState::Joined).then_some(room)
    }

    /// Sends the UI the packs found at `places`, for the room `key`.
    async fn answer(&self, key: RoomKey, places: &Places) {
        let _turn = self.answering.lock().await;
        let packs = self.read(places).await;
        tracing::debug!(name: log_events::ACCOUNT_IMAGE_PACKS, packs = packs.len());
        let _gone = self
            .events
            .send(AccountEvent::ImagePacks { room: key, packs });
    }

    /// The packs at `places`, in the core's order.
    async fn read(&self, places: &Places) -> Vec<ImagePack> {
        let mut found = Found::default();
        if let Some(own) = self.account_data(OWN_PACK).await
            && let Some(content) = Content::of(&own)
        {
            found.add(OWN, String::new(), 0, true, None, content);
        }
        for (id, state_keys) in &places.enabled {
            if let Some(room) = self.joined(id) {
                self.read_room(&room, 1, Some(state_keys), &mut found).await;
            }
        }
        for (place, id) in (2..).zip(&places.near) {
            if let Some(room) = self.joined(id) {
                self.read_room(&room, place, None, &mut found).await;
            }
        }
        found.packs(&self.keys)
    }

    /// Adds the packs of one room, or those of them with `state_keys`.
    async fn read_room(
        &self,
        room: &Room,
        place: u32,
        state_keys: Option<&Vec<String>>,
        found: &mut Found,
    ) {
        let number = self.keys.room(room.room_id()).0;
        // A room without a name or other people has none to give.
        let name = match room.cached_display_name() {
            None | Some(RoomDisplayName::Empty | RoomDisplayName::EmptyWas(_)) => None,
            Some(_) => room_name(&self.keys, room).and_then(|name| label(&name, NAME)),
        };
        let events = room.get_state_events(StateEventType::from(ROOM_PACK)).await;
        let mut packs: Vec<(bool, String, Content)> = Vec::new();
        for event in events.unwrap_or_default() {
            let event = match &event {
                matrix_sdk::deserialized_responses::RawAnySyncOrStrippedState::Sync(raw) => {
                    pack_event(raw.json().get(), ROOM_PACK)
                }
                matrix_sdk::deserialized_responses::RawAnySyncOrStrippedState::Stripped(raw) => {
                    pack_event(raw.json().get(), ROOM_PACK)
                }
            };
            packs.extend(event.map(|(key, content)| (false, key, content)));
        }
        if let Some(older) = locked(&self.older).get(room.room_id()) {
            let older = older.packs.iter();
            packs.extend(older.map(|(key, content)| (true, key.clone(), content.clone())));
        }
        // The store keeps no order, and the core's answer keeps ours.
        packs.sort_by(|a, b| (&a.1, a.0).cmp(&(&b.1, b.0)));
        for (older, key, content) in packs {
            if state_keys.is_none_or(|wanted| wanted.contains(&key)) {
                found.add(number, key, place, older, name.clone(), content);
            }
        }
    }

    /// The time, in milliseconds since the account started.
    fn now(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// The joined rooms at `places` whose older-named packs the core says it
    /// is time to ask for.
    fn due(&self, places: &Places) -> Vec<OwnedRoomId> {
        let now = self.now();
        let older = locked(&self.older);
        let asked = |id: &OwnedRoomId| older.get(id).and_then(|of| of.asked);
        let rooms = places.rooms().into_iter();
        rooms
            .filter(|id| packs_due(asked(id), now) && self.joined(id).is_some())
            .cloned()
            .collect()
    }

    /// How often the older-named packs of each room at `places` changed.
    fn heard(&self, places: &Places) -> Vec<u64> {
        let older = locked(&self.older);
        let rooms = places.rooms().into_iter();
        rooms
            .map(|id| older.get(id).map_or(0, |of| of.changed))
            .collect()
    }

    /// Asks the homeserver for the older-named packs of the rooms at
    /// `places` that are due.
    async fn ask(&self, places: &Places) {
        let due = self.due(places);
        if due.is_empty() {
            return;
        }
        let now = self.now();
        for id in &due {
            locked(&self.older).entry(id.clone()).or_default().asked = Some(now);
        }
        let config = RequestConfig::short_retry().timeout(TIMEOUT);
        let answer = self
            .client
            .send(request(&due))
            .with_request_config(config)
            .await;
        let failure = answer.as_ref().err().map(|error| fault::cause(error));
        let Cause { why, status, code } = failure.unwrap_or_default();
        log_events::ended!(
            answer.is_ok(), debug | warn,
            name: log_events::ACCOUNT_IMAGE_PACKS_ASKED,
            rooms = due.len(),
            ok = answer.is_ok(),
            why,
            status,
            code
        );
        let Ok(answer) = answer else {
            // What was learnt before is kept.
            return;
        };
        let mut older = locked(&self.older);
        for id in due {
            let events = answer.rooms.get(&id).into_iter();
            let events = events.flat_map(|room| &room.required_state);
            let packs: BTreeMap<String, Content> = events
                .filter_map(|raw| pack_event(raw.json().get(), OLDER_ROOM_PACK))
                .collect();
            let of = older.entry(id).or_default();
            if of.packs != packs {
                of.changed = of.changed.saturating_add(1);
                of.packs = packs;
            }
        }
    }
}

/// The one request (D511).
fn request(rooms: &[OwnedRoomId]) -> msc4186::Request {
    let mut subscription = msc4186::request::RoomSubscription::default();
    subscription.required_state = vec![(StateEventType::from(OLDER_ROOM_PACK), "*".to_owned())];
    let mut request = msc4186::Request::new();
    request.conn_id = Some(CONNECTION.to_owned());
    request.timeout = Some(Duration::ZERO);
    // ruma's default would show the account as online.
    request.set_presence = PresenceState::Offline;
    request.room_subscriptions = rooms
        .iter()
        .map(|room| (room.clone(), subscription.clone()))
        .collect();
    request
}

/// The state key and the content of a pack's event of type `kind`.
fn pack_event(json: &str, kind: &str) -> Option<(String, Content)> {
    let event: Value = serde_json::from_str(json).ok()?;
    if event.get("type")?.as_str()? != kind {
        return None;
    }
    let key = event.get("state_key")?.as_str()?.to_owned();
    Some((key, Content::of(event.get("content")?)?))
}

/// The number of the account's own pack's "room": `Keys` counts from 1.
const OWN: u64 = 0;

/// The packs found so far, as the core and the UI take them.
#[derive(Default)]
struct Found {
    seen: Vec<PackSeen>,
    packs: Vec<(Option<Arc<str>>, Content)>,
    /// The number of each state key.
    state_keys: HashMap<String, u64>,
}

impl Found {
    /// Adds a pack; `name` is its room's.
    fn add(
        &mut self,
        room: u64,
        state_key: String,
        place: u32,
        older: bool,
        name: Option<Arc<str>>,
        content: Content,
    ) {
        let next = u64::try_from(self.state_keys.len()).unwrap_or(u64::MAX);
        let key = *self.state_keys.entry(state_key).or_insert(next);
        self.seen.push(PackSeen {
            room,
            key,
            place,
            older,
        });
        self.packs.push((content.name().or(name), content));
    }

    /// The packs to show, in the core's order (IP-1 to IP-3).
    fn packs(self, keys: &Keys) -> Vec<ImagePack> {
        let of = |at: usize| {
            let (seen, (name, content)) = (self.seen.get(at)?, self.packs.get(at)?);
            let images = content.images(keys);
            (!images.is_empty()).then(|| ImagePack {
                name: name.clone(),
                own: seen.room == OWN,
                images: images.into(),
            })
        };
        pack_list(&self.seen).into_iter().filter_map(of).collect()
    }
}

#[cfg(test)]
#[path = "image_packs_tests.rs"]
mod tests;
