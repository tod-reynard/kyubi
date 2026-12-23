// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Previews of the images in messages (D190;
//! [privacy-and-security.md, Matrix leak controls](../../../../docs/privacy-and-security.md#matrix-leak-controls);
//! egress inventory row 3).
//!
//! The UI asks for the previews of the rows it draws, by [`PreviewKey`],
//! naming the room each is shown in. Two of the core's decisions come first:
//! `kyubi_core::egress::preview_fetch` names the one file a preview may be
//! made from, or says that it waits for a click, and `media_loads` says
//! whether that file may be fetched, as for an avatar. An allowed one is
//! fetched through the account's own `Client`, from the authenticated
//! endpoints alone ([`super::avatars::AuthenticatedMedia`]), decrypted where
//! it is encrypted, decoded and shrunk here on a blocking thread, and kept in
//! the account's own media cache once it proved to be an image. The UI gets pixels, never a server's or
//! a sender's bytes. The account's own image that is still being sent is read
//! from the media store the SDK put it in, and no request goes out for it.
//!
//! An animated image that is to play is asked for apart (D751): the
//! homeserver's thumbnail stands still, so its file is fetched whole, by
//! `media_loads` and `kyubi_core::animation::file_step`, and kept in the same
//! cache. The UI gets a [`Player`], which hands out pixels.
//!
//! Every ask is answered, so that the row can say why it shows no image. No
//! `mxc://` URI, file key or file name crosses to the UI or into a log.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kyubi_core::animation::{FileFacts, FileStep, Motion, MoveFacts, file_step, worth_trying};
use kyubi_core::egress::{
    MediaKind, PreviewFetch, PreviewFile, PreviewImage, PreviewOver, SenderThumbnail,
    preview_fetch, preview_limit, preview_over,
};
use kyubi_core::timing::delay_in;
use kyubi_media::MediaError;
use kyubi_media::animation::{Animation, Player, moves};
use matrix_sdk::Client;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings};
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::{MxcUri, OwnedMxcUri, uint};
use matrix_sdk_base::media::store::IgnoreMediaRetentionPolicy;
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::task::JoinSet;
use tracing::Instrument as _;

use super::actor::AccountEvent;
use super::attachments::Reviewed;
use super::avatars::over_limit;
use super::media_rules::{MediaGate, Rules};
use super::room_settings::RoomSettingsLookups;
use super::rows::{Keys, RoomKey};
use crate::log_events;
use crate::storage::AcctId;
use crate::storage::keys::random_seed;

/// The longer side of the pixels the UI gets, at most: a preview is drawn at
/// most 320 logical pixels a side, on a display scaled to 200 %.
const SIDE: u32 = 640;
/// The same for a small picture (D510): a custom emoji is drawn as high as a
/// line of text, and a sticker in the picker not much higher.
const SMALL_SIDE: u32 = 256;
/// How many previews one account fetches at a time.
const AT_A_TIME: usize = 4;
/// How many kept previews one account reads and decodes at a time, so that
/// few whole files wait in memory for their turn to be decoded.
const READS_AT_A_TIME: usize = 2;
/// Previews are decoded one at a time over all accounts: a photo takes up to
/// 192 MiB decoded, and as much again and a third as RGBA, before it is
/// shrunk.
static DECODES: Semaphore = Semaphore::const_new(1);
/// How long one preview's request may take, the SDK's retries included: as
/// long as the fetcher gives an encrypted file.
const TIMEOUT: Duration = Duration::from_secs(60);
/// The longest a request nobody clicked for waits before it takes a slot, in
/// milliseconds, as an avatar's does (D11).
const SPREAD_MS: u32 = 1000;

/// An image's preview, as the UI names it: an interned key, never the
/// `mxc://` URI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PreviewKey(pub u64);

/// The files an image message names, and the sizes it declares for them.
/// They hold `mxc://` URIs and file keys, and stay in the account's interner.
#[derive(Clone)]
pub struct PreviewFiles {
    /// The image.
    pub image: MediaSource,
    /// The image's declared size in bytes.
    pub bytes: Option<u64>,
    /// The thumbnail the sender attached.
    pub thumbnail: Option<MediaSource>,
    /// The thumbnail's declared size in bytes.
    pub thumbnail_bytes: Option<u64>,
    /// Whether this is the account's own image that is still being uploaded:
    /// a local echo that names the SDK's copy of it. What another user's
    /// event says never makes it so.
    pub pending: bool,
    /// Whether it is drawn small, as a custom emoji and a pack's pictures
    /// are: the homeserver's small thumbnail is enough for it.
    pub small: bool,
}

impl std::fmt::Debug for PreviewFiles {
    /// Without the URIs and the file keys.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewFiles").finish_non_exhaustive()
    }
}

impl PreviewFiles {
    /// The small picture at `image`, of which nothing else is known or
    /// asked: a custom emoji, a reaction or a pack's picture. One address is
    /// one preview wherever it is drawn.
    pub(crate) fn small(image: OwnedMxcUri) -> Self {
        Self {
            image: MediaSource::Plain(image),
            bytes: None,
            thumbnail: None,
            thumbnail_bytes: None,
            pending: false,
            small: true,
        }
    }

    /// Everything the event says of the files, as one string: what the
    /// interner tells two previews apart by.
    pub(crate) fn name(&self) -> String {
        serde_json::json!([
            self.image,
            self.bytes,
            self.thumbnail,
            self.thumbnail_bytes,
            self.pending,
            self.small
        ])
        .to_string()
    }

    /// The core's form of the files. The size `learnt` of a file that was
    /// fetched before counts over the declared one.
    fn facts(&self, learnt: Learnt, clicked: bool) -> PreviewImage {
        PreviewImage {
            pending: self.pending,
            encrypted: matches!(self.image, MediaSource::Encrypted(_)),
            thumbnail: match &self.thumbnail {
                None => SenderThumbnail::Absent,
                Some(MediaSource::Plain(_)) => SenderThumbnail::Plain,
                Some(MediaSource::Encrypted(_)) => SenderThumbnail::Encrypted {
                    size: learnt.thumbnail.or(self.thumbnail_bytes),
                },
            },
            size: learnt.image.or(self.bytes),
            clicked,
        }
    }

    /// The request for `file`. The homeserver's thumbnail is asked for at
    /// one of two fixed sizes of the spec's recommended ones, by what the
    /// picture is, so it says nothing of the window. `None` for a thumbnail the event does not name, which
    /// the core never answers.
    fn request(&self, file: PreviewFile) -> Option<MediaRequestParameters> {
        let (source, format) = match file {
            PreviewFile::ServerThumbnail => (
                self.image.clone(),
                MediaFormat::Thumbnail(if self.small {
                    MediaThumbnailSettings::new(uint!(320), uint!(240))
                } else {
                    MediaThumbnailSettings::new(uint!(800), uint!(600))
                }),
            ),
            PreviewFile::SenderThumbnail => (self.thumbnail.clone()?, MediaFormat::File),
            PreviewFile::Image => (self.image.clone(), MediaFormat::File),
        };
        Some(MediaRequestParameters { source, format })
    }
}

/// Whether `source` names a file the SDK keeps for its send queue until it
/// is uploaded (`Media::is_local_uri`, matrix-sdk 0.20.1 `media.rs`, which is
/// private).
pub(crate) fn unsent(source: &MediaSource) -> bool {
    uri(source)
        .server_name()
        .is_ok_and(|server| server == "send-queue.localhost")
}

/// One preview the UI draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PreviewWant {
    /// The preview.
    pub preview: PreviewKey,
    /// The room it is shown in.
    pub room: RoomKey,
    /// Whether the user asked for this one.
    pub clicked: bool,
}

/// A preview's pixels: straight RGBA, 4 bytes a pixel, row by row.
#[derive(Clone, PartialEq, Eq)]
pub struct PreviewPixels {
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// The pixels.
    pub rgba: Vec<u8>,
    /// Whether the image moves, where they were made from the whole file
    /// and not from a thumbnail of it.
    pub moves: Option<bool>,
}

impl std::fmt::Debug for PreviewPixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewPixels")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// What came of a preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewAnswer {
    /// The image.
    Loaded(PreviewPixels),
    /// It loads only when the user clicks.
    Held,
    /// It is larger than any preview may be.
    TooLarge,
    /// It could not be fetched.
    Failed,
    /// What was fetched is no image kyubi decodes.
    Refused,
}

impl PreviewAnswer {
    pub(super) const fn name(&self) -> &'static str {
        match self {
            Self::Loaded(_) => "loaded",
            Self::Held => "held",
            Self::TooLarge => "too_large",
            Self::Failed => "failed",
            Self::Refused => "refused",
        }
    }
}

/// One animated image that is to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayWant {
    /// The image, as its preview is named.
    pub preview: PreviewKey,
    /// The room it is shown in.
    pub room: RoomKey,
    /// What its event says of its moving. What its file proved to be is
    /// known here, and not asked of the UI.
    pub facts: MoveFacts,
    /// Whether the user pressed play. The pointer on it and the selection of
    /// its message are no press.
    pub pressed: bool,
    /// Whether it plays because the setting says always, and not because of
    /// anything the user did just now.
    pub by_itself: bool,
}

/// What came of asking for an animated image.
#[derive(Debug)]
pub enum PlayAnswer {
    /// It moves, and hands out its frames.
    Playing(Player),
    /// It stands still.
    Still,
    /// Its file waits for a press.
    Held,
    /// It is larger than any that plays, in bytes or in pixels.
    TooLarge,
    /// Its file could not be fetched.
    Failed,
}

impl PlayAnswer {
    const fn name(&self) -> &'static str {
        match self {
            Self::Playing(_) => "playing",
            Self::Still => "still",
            Self::Held => "held",
            Self::TooLarge => "too_large",
            Self::Failed => "failed",
        }
    }
}

/// The account's preview loads. They end when this is stopped or dropped:
/// none outlives the actor.
pub struct Previews {
    loader: Loader,
    tasks: JoinSet<()>,
}

impl Previews {
    /// The preview loads of the account `acct`, whose client is `client`,
    /// with its room-scope settings route.
    #[must_use]
    pub fn new(
        client: Client,
        acct: AcctId,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        settings: Option<RoomSettingsLookups>,
    ) -> Self {
        Self {
            loader: Loader {
                gate: MediaGate::new(client.clone(), acct, keys.clone(), settings),
                client,
                keys,
                events,
                slots: Arc::new(Semaphore::new(AT_A_TIME)),
                reads: Arc::new(Semaphore::new(READS_AT_A_TIME)),
                learnt: Arc::default(),
                loading: Arc::default(),
                opening: Arc::default(),
            },
            tasks: JoinSet::new(),
        }
    }

    /// Starts loading `wants`. The rules are read once for each room, and
    /// again before each request.
    pub fn load(&mut self, wants: Vec<PreviewWant>) {
        while self.tasks.try_join_next().is_some() {}
        let mut rooms: HashMap<RoomKey, Vec<PreviewWant>> = HashMap::new();
        for want in wants {
            rooms.entry(want.room).or_default().push(want);
        }
        for (room, wants) in rooms {
            let loader = self.loader.clone();
            self.tasks.spawn(
                async move { loader.load_for(room, wants).await }
                    .instrument(tracing::Span::current()),
            );
        }
    }

    /// Opens the animated image `want`, and answers `done`. An asker that
    /// drops its receiver gives it up.
    pub fn play(&mut self, want: PlayWant, mut done: oneshot::Sender<PlayAnswer>) {
        while self.tasks.try_join_next().is_some() {}
        let loader = self.loader.clone();
        self.tasks.spawn(
            async move {
                let answer = tokio::select! {
                    answer = loader.play(want) => answer,
                    () = done.closed() => return,
                };
                tracing::debug!(name: log_events::ACCOUNT_ANIMATION, outcome = answer.name());
                let _given_up = done.send(answer);
            }
            .instrument(tracing::Span::current()),
        );
    }

    /// Opens the animated image of a prepared attachment, from memory.
    pub(super) fn play_item(&mut self, item: Option<Reviewed>, done: oneshot::Sender<PlayAnswer>) {
        while self.tasks.try_join_next().is_some() {}
        self.tasks.spawn(
            async move {
                let answer = match item {
                    Some(item) => match opened(item.item().bytes().to_vec()).await.1 {
                        Ok(Some(player)) => PlayAnswer::Playing(player),
                        Ok(None) | Err(MediaError::Decode) => PlayAnswer::Still,
                        Err(MediaError::Size) => PlayAnswer::TooLarge,
                        Err(_) => PlayAnswer::Failed,
                    },
                    None => PlayAnswer::Failed,
                };
                tracing::debug!(name: log_events::ACCOUNT_ANIMATION, outcome = answer.name());
                let _given_up = done.send(answer);
            }
            .instrument(tracing::Span::current()),
        );
    }

    /// Ends every load, and returns once none holds the client any more.
    pub async fn stop(&mut self) {
        self.tasks.shutdown().await;
    }
}

/// What one load needs.
#[derive(Clone)]
struct Loader {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    gate: MediaGate,
    slots: Arc<Semaphore>,
    reads: Arc<Semaphore>,
    /// What fetching a preview taught that its event does not say, so that
    /// none is fetched again only to be refused again.
    learnt: Arc<Mutex<HashMap<PreviewKey, Learnt>>>,
    /// The previews on their way, each for the room it is shown in.
    loading: Arc<Mutex<HashSet<(PreviewKey, RoomKey)>>>,
    /// Held while an animated image is opened, so that one drawn in several
    /// places is fetched once.
    opening: Arc<Mutex<HashMap<PreviewKey, Arc<tokio::sync::Mutex<()>>>>>,
}

/// What the files fetched for a preview proved to be.
#[derive(Clone, Copy, Default)]
struct Learnt {
    /// The size of the encrypted image itself, once refused for it.
    image: Option<u64>,
    /// The size of the sender's thumbnail, once refused for it.
    thumbnail: Option<u64>,
    /// Whether what was fetched is no image kyubi decodes.
    no_image: bool,
    /// Whether the image moves, once its whole file was read.
    moves: Option<bool>,
}

/// A preview on its way, until this is dropped: also when the load is ended
/// before it answers.
struct OnItsWay<'a> {
    loader: &'a Loader,
    of: (PreviewKey, RoomKey),
}

impl Drop for OnItsWay<'_> {
    fn drop(&mut self) {
        locked(&self.loader.loading).remove(&self.of);
    }
}

impl Loader {
    /// Loads the previews shown in one room, and answers each.
    async fn load_for(&self, room: RoomKey, wants: Vec<PreviewWant>) {
        let rules = self.gate.rules(Some(room)).await;
        let rules = rules.as_ref();
        futures_util::future::join_all(wants.into_iter().map(async |want| {
            // The UI asks again for what is not answered when the account
            // syncs again: the first ask's answer serves both.
            let of = (want.preview, want.room);
            if !locked(&self.loading).insert(of) {
                return;
            }
            let on_its_way = OnItsWay { loader: self, of };
            let answer = match rules {
                Some(rules) => self.load_one(want, rules).await,
                None => PreviewAnswer::Failed,
            };
            // Before the answer goes out: who asks again on reading it, as a
            // click does, must not be taken for the ask it answers.
            drop(on_its_way);
            tracing::debug!(name: log_events::ACCOUNT_PREVIEW, outcome = answer.name());
            let _gone = self.events.send(AccountEvent::Preview {
                preview: want.preview,
                room: want.room,
                answer,
            });
        }))
        .await;
    }

    /// Loads one preview, from the account's media cache or else from its
    /// homeserver. A request nobody clicked for waits first, as an avatar's
    /// does, and the rules are read again after the wait for a slot.
    async fn load_one(&self, want: PreviewWant, rules: &Rules) -> PreviewAnswer {
        let Some(files) = self.keys.preview_files(want.preview) else {
            return PreviewAnswer::Failed;
        };
        let learnt = locked(&self.learnt)
            .get(&want.preview)
            .copied()
            .unwrap_or_default();
        if learnt.no_image && !want.clicked {
            return PreviewAnswer::Refused;
        }
        let side = if files.small { SMALL_SIDE } else { SIDE };
        let fetch = preview_fetch(&files.facts(learnt, want.clicked));
        let file = match fetch {
            PreviewFetch::Fetch(file) => file,
            PreviewFetch::Stored => {
                let request = MediaRequestParameters {
                    source: files.image.clone(),
                    format: MediaFormat::File,
                };
                return self
                    .stored(want, fetch, &request, side)
                    .await
                    .unwrap_or(PreviewAnswer::Failed);
            }
            PreviewFetch::NeedsClick => return PreviewAnswer::Held,
            PreviewFetch::TooLarge => return PreviewAnswer::TooLarge,
        };
        let Some(request) = files.request(file) else {
            return PreviewAnswer::Failed;
        };
        if !self.allows(&request, rules, want.clicked) {
            return PreviewAnswer::Held;
        }
        let kept = kept_as(&request);
        if let Some(answer) = self.stored(want, fetch, &kept, side).await {
            return answer;
        }
        if !want.clicked {
            let wait = random_seed().map_or(SPREAD_MS, |seed| delay_in(seed, 0, SPREAD_MS));
            tokio::time::sleep(Duration::from_millis(wait.into())).await;
        }
        // Held until the file is decoded, so that few wait for that.
        let Ok(_slot) = self.slots.acquire().await else {
            return PreviewAnswer::Failed;
        };
        // The same image shown in another room may have come meanwhile.
        if let Some(answer) = self.stored(want, fetch, &kept, side).await {
            return answer;
        }
        let Some(rules) = self.gate.rules(Some(want.room)).await else {
            return PreviewAnswer::Failed;
        };
        if !self.allows(&request, &rules, want.clicked) {
            return PreviewAnswer::Held;
        }
        // Not kept by the SDK, which would keep it before its size is known.
        let media = self.client.media();
        let fetched = tokio::time::timeout(TIMEOUT, media.get_media_content(&request, false));
        let bytes = match fetched.await {
            Ok(Ok(bytes)) => bytes,
            // The fetcher holds the homeserver's thumbnails to the limit
            // itself, and does not say by how much one is over it.
            Ok(Err(error)) if over_limit(&error) => {
                return over(fetch, want.clicked, u64::MAX);
            }
            Ok(Err(_)) | Err(_) => return PreviewAnswer::Failed,
        };
        let bytes = Arc::new(bytes);
        let answer = self.made(want, fetch, &bytes, side).await;
        if matches!(answer, PreviewAnswer::Loaded(_)) {
            keep(&self.client, &kept, &bytes).await;
        }
        answer
    }

    /// The answer made of the file the account's media store holds for
    /// `request`, at most `side` pixels a side, or `None` where it holds
    /// none.
    async fn stored(
        &self,
        want: PreviewWant,
        fetch: PreviewFetch,
        request: &MediaRequestParameters,
        side: u32,
    ) -> Option<PreviewAnswer> {
        let _turn = self.reads.acquire().await.ok()?;
        let bytes = Arc::new(cached(&self.client, request).await?);
        Some(self.made(want, fetch, &bytes, side).await)
    }

    /// The answer made of the bytes of `fetch`, or what the core says of one
    /// over its limit.
    async fn made(
        &self,
        want: PreviewWant,
        fetch: PreviewFetch,
        bytes: &Arc<Vec<u8>>,
        side: u32,
    ) -> PreviewAnswer {
        if len(bytes) <= preview_limit(fetch, want.clicked) {
            let mut answer = decoded(Arc::clone(bytes), side).await;
            match &mut answer {
                PreviewAnswer::Refused => {
                    self.learn(want.preview, |learnt| learnt.no_image = true);
                }
                PreviewAnswer::Loaded(pixels)
                    if matches!(
                        fetch,
                        PreviewFetch::Stored | PreviewFetch::Fetch(PreviewFile::Image)
                    ) =>
                {
                    let known = moves(bytes);
                    pixels.moves = Some(known);
                    self.learn(want.preview, |learnt| learnt.moves = Some(known));
                }
                _ => {}
            }
            return answer;
        }
        match fetch {
            PreviewFetch::Fetch(PreviewFile::Image) => {
                self.learn(want.preview, |learnt| learnt.image = Some(len(bytes)));
            }
            PreviewFetch::Fetch(PreviewFile::SenderThumbnail) => {
                self.learn(want.preview, |learnt| learnt.thumbnail = Some(len(bytes)));
            }
            _ => {}
        }
        over(fetch, want.clicked, len(bytes))
    }

    /// Remembers what a fetched file taught, while the account runs.
    fn learn(&self, preview: PreviewKey, what: impl FnOnce(&mut Learnt)) {
        what(locked(&self.learnt).entry(preview).or_default());
    }

    /// Opens an animated image: from the account's media cache, or else from
    /// its homeserver, where the core lets its file be fetched. The rules are
    /// read again after the wait for a slot, as for a preview.
    async fn play(&self, want: PlayWant) -> PlayAnswer {
        let Some(files) = self.keys.preview_files(want.preview) else {
            return PlayAnswer::Failed;
        };
        let opening = Arc::clone(locked(&self.opening).entry(want.preview).or_default());
        let _alone = opening.lock().await;
        let learnt = locked(&self.learnt)
            .get(&want.preview)
            .copied()
            .unwrap_or_default();
        let facts = MoveFacts {
            learned: learnt.moves,
            ..want.facts
        };
        let Some(request) = files.request(PreviewFile::Image) else {
            return PlayAnswer::Failed;
        };
        // The core's step for the file, once it is known to have `found`
        // bytes, where anything is.
        let step = async |found: Option<u64>| {
            let rules = self.gate.rules(Some(want.room)).await?;
            Some(file_step(FileFacts {
                motion: Motion::Plays,
                tried: worth_trying(facts, want.pressed),
                pressed: want.pressed,
                rested: true,
                size: files.bytes.max(found),
                loads: self.allows(&request, &rules, want.pressed),
                local: files.pending,
            }))
        };
        if let Some(answer) = refused(step(learnt.image).await) {
            return answer;
        }
        let kept = if files.pending {
            request.clone()
        } else {
            kept_as(&request)
        };
        let bytes = if let Some(bytes) = self.read(&kept).await {
            bytes
        } else if files.pending {
            return PlayAnswer::Failed;
        } else {
            if want.by_itself {
                let wait = random_seed().map_or(SPREAD_MS, |seed| delay_in(seed, 0, SPREAD_MS));
                tokio::time::sleep(Duration::from_millis(wait.into())).await;
            }
            let Ok(_slot) = self.slots.acquire().await else {
                return PlayAnswer::Failed;
            };
            if let Some(answer) = refused(step(learnt.image).await) {
                return answer;
            }
            let media = self.client.media();
            let fetched = tokio::time::timeout(TIMEOUT, media.get_media_content(&request, false));
            match fetched.await {
                Ok(Ok(bytes)) => bytes,
                Ok(Err(_)) | Err(_) => return PlayAnswer::Failed,
            }
        };
        let found = len(&bytes);
        if let Some(answer) = refused(step(Some(found)).await) {
            self.learn(want.preview, |learnt| learnt.image = Some(found));
            return answer;
        }
        let (bytes, opened) = opened(bytes).await;
        // Kept once it proved to be an image, as a preview's file is.
        if !files.pending && !matches!(opened, Err(MediaError::Decode)) {
            keep(&self.client, &kept, &bytes).await;
        }
        match opened {
            Ok(Some(player)) => {
                self.learn(want.preview, |learnt| learnt.moves = Some(true));
                PlayAnswer::Playing(player)
            }
            // What is no image kyubi decodes does not move either.
            Ok(None) | Err(MediaError::Decode) => {
                self.learn(want.preview, |learnt| learnt.moves = Some(false));
                PlayAnswer::Still
            }
            Err(MediaError::Size) => PlayAnswer::TooLarge,
            Err(_) => PlayAnswer::Failed,
        }
    }

    /// The file the account's media store holds for `request`, once it is
    /// this read's turn.
    async fn read(&self, request: &MediaRequestParameters) -> Option<Vec<u8>> {
        let _turn = self.reads.acquire().await.ok()?;
        cached(&self.client, request).await
    }

    /// Whether the file `request` names loads under `rules`: the core's
    /// answer for the server that has that very file, which need not be the
    /// image's.
    fn allows(&self, request: &MediaRequestParameters, rules: &Rules, clicked: bool) -> bool {
        self.gate
            .allows(MediaKind::Media, uri(&request.source), rules, clicked)
    }
}

/// The answer to an ask whose file the core does not let through, `None`
/// where it does. Rules that cannot be read let nothing through.
const fn refused(step: Option<FileStep>) -> Option<PlayAnswer> {
    match step {
        Some(FileStep::Fetch) => None,
        Some(FileStep::Nothing) => Some(PlayAnswer::Still),
        Some(FileStep::WaitsForPress) => Some(PlayAnswer::Held),
        Some(FileStep::TooLarge) => Some(PlayAnswer::TooLarge),
        None => Some(PlayAnswer::Failed),
    }
}

/// The file in `bytes` as an animation that plays, `None` where it stands
/// still, opened on a blocking thread, and the bytes again.
async fn opened(bytes: Vec<u8>) -> (Arc<[u8]>, Result<Option<Player>, MediaError>) {
    let bytes: Arc<[u8]> = bytes.into();
    let file = Arc::clone(&bytes);
    let opened = tokio::task::spawn_blocking(move || {
        Animation::open(file)?.map(Animation::play).transpose()
    });
    // A decoder that panicked has no image kyubi decodes.
    let opened = opened.await.unwrap_or(Err(MediaError::Decode));
    (bytes, opened)
}

/// The file in the account's own media cache, if it is there.
pub(super) async fn cached(client: &Client, request: &MediaRequestParameters) -> Option<Vec<u8>> {
    let store = client.media_store().lock().await.ok()?;
    store.get_media_content(request).await.ok().flatten()
}

/// Keeps a fetched file in the account's own media cache, as the SDK keeps
/// what it fetches. One that is not kept is fetched again later.
pub(super) async fn keep(client: &Client, request: &MediaRequestParameters, bytes: &[u8]) {
    if let Ok(store) = client.media_store().lock().await {
        let _not_kept = store
            .add_media_content(request, bytes.to_vec(), IgnoreMediaRetentionPolicy::No)
            .await;
    }
}

/// The core's answer for a body of `body` bytes, over the limit of `fetch`.
fn over(fetch: PreviewFetch, clicked: bool, body: u64) -> PreviewAnswer {
    match preview_over(fetch, clicked, body) {
        PreviewOver::NeedsClick => PreviewAnswer::Held,
        PreviewOver::TooLarge => PreviewAnswer::TooLarge,
    }
}

/// The place in the account's media store of the file `request` names. The
/// store tells files apart by their URI alone, and the server that has an
/// encrypted file chooses its URI: were its bytes kept under that, a server
/// could give one message's image the URI of another, and the second would be
/// drawn from the store unchecked. So a decrypted file is kept under a hash
/// of its keys and its own hash, which it was checked against. The name is no
/// server's (RFC 6761), and nothing is ever fetched by it.
pub(super) fn kept_as(request: &MediaRequestParameters) -> MediaRequestParameters {
    let MediaSource::Encrypted(file) = &request.source else {
        return request.clone();
    };
    let named = blake3::hash(serde_json::json!(file).to_string().as_bytes());
    MediaRequestParameters {
        source: MediaSource::Plain(OwnedMxcUri::from(format!(
            "mxc://preview.invalid/{}",
            named.to_hex()
        ))),
        format: request.format.clone(),
    }
}

/// What `lock` guards, whatever a thread that held it did.
pub(super) fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How many bytes there are.
pub(super) fn len(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

/// The pixels of the image in `bytes`, at most `side` on either side, made
/// on a blocking thread.
pub(super) async fn decoded(bytes: Arc<Vec<u8>>, side: u32) -> PreviewAnswer {
    let Ok(turn) = DECODES.acquire().await else {
        return PreviewAnswer::Failed;
    };
    // The turn is the blocking work's: it goes on when this load is ended.
    let made = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        kyubi_media::sized::preview(&bytes, side)
    });
    match made.await {
        Ok(Ok(image)) => PreviewAnswer::Loaded(PreviewPixels {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
            moves: None,
        }),
        Ok(Err(_)) => PreviewAnswer::Refused,
        Err(_) => PreviewAnswer::Failed,
    }
}

/// The URI of a file.
pub(super) fn uri(source: &MediaSource) -> &MxcUri {
    match source {
        MediaSource::Plain(uri) => uri,
        MediaSource::Encrypted(file) => &file.url,
    }
}
