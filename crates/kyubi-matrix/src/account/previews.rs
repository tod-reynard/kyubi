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

use image::RgbaImage;
use kyubi_core::animation::{FileFacts, FileStep, Motion, MoveFacts, file_step, worth_trying};
use kyubi_core::decoding::drawing::is_drawing;
use kyubi_core::egress::{
    MediaKind, PreviewFetch, PreviewFile, PreviewImage, PreviewOver, SenderThumbnail,
    preview_fetch, preview_limit, preview_over,
};
use kyubi_core::media_limits::MediaLimits;
use kyubi_core::timing::delay_in;
use kyubi_decoder::film::{Opening, Player};
use kyubi_decoder::{Kind, NotDecoded, Palette};
use matrix_sdk::Client;
use matrix_sdk::media::{
    MediaFetcher as _, MediaFormat, MediaRequestParameters, MediaThumbnailSettings,
};
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::{MxcUri, uint};
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::task::JoinSet;
use tracing::Instrument as _;

use super::actor::AccountEvent;
use super::attachments::Reviewed;
use super::avatars::{AuthenticatedMedia, over_limit};
use super::drawings::{CodeWant, DrawnAs, DrawnFor};
use super::lending::Loan;
use super::media_rules::{MediaGate, Rules};
use super::pictures::{Pictures, Svg};
use super::received::{Body, keep, kept, waiting};
use super::room_settings::RoomSettingsLookups;
use super::rows::{Keys, RoomKey};
use crate::key_pool::Seat;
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
/// Files on their way or waiting to be decoded, per account, all in memory.
/// More than are fetched at a time, since how long decoding waits may be
/// another account's doing, and the next request should not show it.
const IN_MEMORY: usize = 8;
/// How long one preview's request may take, the SDK's retries included: as
/// long as the fetcher gives an encrypted file.
const TIMEOUT: Duration = Duration::from_secs(60);

/// How long one that the user asked for may take: 64 MB in a minute need a
/// connection that Tor rarely has.
const CLICKED_TIMEOUT: Duration = Duration::from_mins(5);
/// How long a code block waits before it asks again for a decoding process
/// while none starts. Then its code is shown, which can be read.
const WAITS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];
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
    /// What an SVG in it is drawn for, where the message declares one
    /// (`declares_drawing`, D931).
    pub drawing: Option<DrawnFor>,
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
    /// asked: a custom emoji, a reaction, a pack's or a button's picture. One address is
    /// one preview wherever it is drawn.
    pub(crate) fn small(image: MediaSource) -> Self {
        Self {
            image,
            bytes: None,
            thumbnail: None,
            thumbnail_bytes: None,
            pending: false,
            drawing: None,
            small: true,
        }
    }

    /// Whether the image is encrypted.
    pub(crate) const fn is_encrypted(&self) -> bool {
        matches!(self.image, MediaSource::Encrypted(_))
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
            self.drawing.map(|drawing| match drawing {
                DrawnFor::Message { declared } => ("message", declared),
                DrawnFor::Sticker => ("sticker", None),
                DrawnFor::Viewer => ("viewer", None),
            }),
            self.small
        ])
        .to_string()
    }

    /// The core's form of the files. The size `learnt` of a file that was
    /// fetched before counts over the declared one.
    fn facts(&self, learnt: Learnt, clicked: bool) -> PreviewImage {
        PreviewImage {
            pending: self.pending,
            encrypted: self.is_encrypted(),
            thumbnail: match &self.thumbnail {
                None => SenderThumbnail::Absent,
                Some(MediaSource::Plain(_)) => SenderThumbnail::Plain,
                Some(MediaSource::Encrypted(_)) => SenderThumbnail::Encrypted {
                    size: learnt.thumbnail.or(self.thumbnail_bytes),
                },
            },
            size: learnt.image.or(self.bytes),
            drawing: self.drawing.is_some(),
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
            PreviewFile::Image | PreviewFile::Drawing => (self.image.clone(), MediaFormat::File),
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
    /// Whether it is a drawing that is shown already, wanted in other colours.
    /// The file the account has kept is not held back for it (section 161).
    pub shown: bool,
    /// The colours of the reader's theme, for what turns out to be a drawing
    /// (D933).
    pub palette: Palette,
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
    /// Whether the image moves, as its decoding process says, where they
    /// were made from the whole file and not from a thumbnail of it.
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
    /// An SVG that was drawn, and how it is shown (D932).
    Drawn(PreviewPixels, DrawnAs),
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
    /// Whether it is an image or a drawing.
    pub(super) const fn has_pixels(&self) -> bool {
        matches!(self, Self::Loaded(_) | Self::Drawn(..))
    }

    pub(super) const fn name(&self) -> &'static str {
        match self {
            Self::Loaded(_) => "loaded",
            Self::Drawn(..) => "drawn",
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
    fn of(opened: Result<Opening, NotDecoded>) -> Self {
        match opened {
            Ok(Opening::Plays(player)) => Self::Playing(player),
            // What is no picture kyubi shows does not move either.
            Ok(Opening::Still) | Err(NotDecoded::Refused) => Self::Still,
            Ok(Opening::TooLarge) => Self::TooLarge,
            Err(NotDecoded::Unavailable) => Self::Failed,
        }
    }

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
        pictures: Pictures,
    ) -> Self {
        Self {
            loader: Loader {
                gate: MediaGate::new(client.clone(), acct, keys.clone(), settings),
                client,
                keys,
                events,
                slots: Arc::new(Semaphore::new(AT_A_TIME)),
                clicks: Arc::new(Semaphore::new(AT_A_TIME)),
                reads: Arc::new(Semaphore::new(READS_AT_A_TIME)),
                in_memory: Arc::new(Semaphore::new(IN_MEMORY)),
                opening: Arc::default(),
                learnt: Arc::default(),
                loading: Arc::default(),
                pictures,
            },
            tasks: JoinSet::new(),
        }
    }

    /// The same for an account that has `seat` beside the others of its
    /// profile, which may share their downloads (D1205).
    #[must_use]
    pub(crate) fn with_seat(mut self, seat: Option<Seat>) -> Self {
        let gate = self.loader.gate.clone();
        self.loader.gate = gate.with_seat(seat);
        self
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
        let pictures = self.loader.pictures.clone();
        self.tasks.spawn(
            async move {
                let answer = match item {
                    Some(item) => {
                        let bytes = Arc::new(item.item().bytes().to_vec());
                        PlayAnswer::of(pictures.film(bytes).await)
                    }
                    None => PlayAnswer::Failed,
                };
                tracing::debug!(name: log_events::ACCOUNT_ANIMATION, outcome = answer.name());
                let _given_up = done.send(answer);
            }
            .instrument(tracing::Span::current()),
        );
    }

    /// Starts drawing the code blocks `wants` (D932). Each is answered as a
    /// preview is.
    pub fn draw(&mut self, wants: Vec<CodeWant>) {
        while self.tasks.try_join_next().is_some() {}
        for want in wants {
            let loader = self.loader.clone();
            self.tasks
                .spawn(async move { loader.draw(want).await }.instrument(tracing::Span::current()));
        }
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
    /// The same for what the user clicked, which may take five minutes each:
    /// what loads by itself does not wait for those.
    clicks: Arc<Semaphore>,
    reads: Arc<Semaphore>,
    in_memory: Arc<Semaphore>,
    /// What fetching a preview taught that its event does not say, so that
    /// none is fetched again only to be refused again.
    learnt: Arc<Mutex<HashMap<PreviewKey, Learnt>>>,
    /// Held while an animated image is opened, so that one drawn in several
    /// places is fetched once.
    opening: Arc<Mutex<HashMap<PreviewKey, Arc<tokio::sync::Mutex<()>>>>>,
    /// The previews on their way, each for the room it is shown in.
    loading: Arc<Mutex<HashSet<(PreviewKey, RoomKey)>>>,
    pictures: Pictures,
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
            self.answered(want, async {
                match rules {
                    Some(rules) => self.load_one(want, rules).await,
                    None => PreviewAnswer::Failed,
                }
            })
            .await;
        }))
        .await;
    }

    /// Answers `want` with what `load` gives, unless it is on its way already.
    async fn answered(&self, want: PreviewWant, load: impl Future<Output = PreviewAnswer>) {
        // The UI asks again for what is not answered when the account syncs
        // again: the first ask's answer serves both.
        let of = (want.preview, want.room);
        if !locked(&self.loading).insert(of) {
            return;
        }
        let on_its_way = OnItsWay { loader: self, of };
        let answer = load.await;
        // Before the answer goes out: who asks again on reading it, as a
        // click does, must not be taken for the ask it answers.
        drop(on_its_way);
        tracing::debug!(name: log_events::ACCOUNT_PREVIEW, outcome = answer.name());
        let _gone = self.events.send(AccountEvent::Preview {
            preview: want.preview,
            room: want.room,
            answer,
        });
    }

    /// Draws a code block, and answers it.
    async fn draw(&self, code: CodeWant) {
        let want = code.want;
        self.answered(want, async {
            let learnt = locked(&self.learnt).get(&want.preview).copied();
            if learnt.is_some_and(|learnt| learnt.no_image) && !want.clicked {
                return PreviewAnswer::Refused;
            }
            let wanted = DrawnFor::Message { declared: None };
            let mut waits = WAITS.into_iter();
            loop {
                let limits = match self.lets_draw(want).await {
                    Ok(limits) => limits,
                    Err(held) => return held,
                };
                if code.is_gone() {
                    return PreviewAnswer::Failed;
                }
                let text = Svg::Code(Arc::clone(&code.text.0));
                let drawn = self.pictures.drawing(wanted, want.palette, text, limits);
                match drawn.await {
                    Ok((image, shown)) => {
                        // It may have waited long for its turn, and the rules
                        // may be others by now.
                        return match self.lets_draw(want).await {
                            Ok(_limits) => PreviewAnswer::Drawn(image.into(), shown),
                            Err(held) => held,
                        };
                    }
                    Err(NotDecoded::Refused) => {
                        self.learn(want.preview, |learnt| learnt.no_image = true);
                        return PreviewAnswer::Refused;
                    }
                    // Kyubi's own lack says nothing of the text (section 153),
                    // so this is no refusal: it is asked for again as an image
                    // is that could not be fetched.
                    Err(NotDecoded::Unavailable) => match waits.next() {
                        Some(wait) => tokio::time::sleep(wait).await,
                        None => return PreviewAnswer::Failed,
                    },
                }
            }
        })
        .await;
    }

    /// The room's limits as they are now, where its rules let the code block
    /// `want` be drawn, and else the answer that says why not.
    async fn lets_draw(&self, want: PreviewWant) -> Result<MediaLimits, PreviewAnswer> {
        let Some(rules) = self.gate.rules(Some(want.room)).await else {
            return Err(PreviewAnswer::Failed);
        };
        if MediaGate::allows_drawing(&rules, want.clicked || want.shown) {
            Ok(rules.limits)
        } else {
            Err(PreviewAnswer::Held)
        }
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
        let made = Made {
            side: if files.small { SMALL_SIDE } else { SIDE },
            // A file that no message calls a drawing is one by its bytes.
            drawing: files
                .drawing
                .unwrap_or(DrawnFor::Message { declared: None }),
            palette: want.palette,
            limits: rules.limits,
        };
        let fetch = preview_fetch(&files.facts(learnt, want.clicked), &made.limits);
        let file = match fetch {
            PreviewFetch::Fetch(file) => file,
            PreviewFetch::Stored => {
                let request = MediaRequestParameters {
                    source: files.image.clone(),
                    format: MediaFormat::File,
                };
                let _turn = self.reads.acquire().await;
                return match waiting(&self.client, &request).await {
                    Some(bytes) => self.made(want, fetch, &Arc::new(bytes), made).await,
                    None => PreviewAnswer::Failed,
                };
            }
            PreviewFetch::NeedsClick => return PreviewAnswer::Held,
            PreviewFetch::TooLarge => return PreviewAnswer::TooLarge,
        };
        let Some(request) = files.request(file) else {
            return PreviewAnswer::Failed;
        };
        if want.shown
            && let Some(answer) = self.stored(want, fetch, &request, made).await
        {
            return answer;
        }
        if !self.allows(&request, rules, want.clicked) {
            return PreviewAnswer::Held;
        }
        if let Some(answer) = self.stored(want, fetch, &request, made).await {
            return answer;
        }
        if !want.clicked {
            let wait = random_seed().map_or(SPREAD_MS, |seed| delay_in(seed, 0, SPREAD_MS));
            tokio::time::sleep(Duration::from_millis(wait.into())).await;
        }
        let Ok(_held) = self.in_memory.acquire().await else {
            return PreviewAnswer::Failed;
        };
        let places = if want.clicked {
            &self.clicks
        } else {
            &self.slots
        };
        let Ok(slot) = places.acquire().await else {
            return PreviewAnswer::Failed;
        };
        // The same image shown in another room may have come meanwhile.
        if let Some(answer) = self.stored(want, fetch, &request, made).await {
            return answer;
        }
        let Some(rules) = self.gate.rules(Some(want.room)).await else {
            return PreviewAnswer::Failed;
        };
        if !self.allows(&request, &rules, want.clicked) {
            return PreviewAnswer::Held;
        }
        // So may the limits be others. Where they lead to another file, this
        // one has not loaded, and the change has the view ask again.
        let made = Made {
            limits: rules.limits,
            ..made
        };
        match preview_fetch(&files.facts(learnt, want.clicked), &made.limits) {
            now if now == fetch => {}
            PreviewFetch::NeedsClick => return PreviewAnswer::Held,
            PreviewFetch::TooLarge => return PreviewAnswer::TooLarge,
            PreviewFetch::Fetch(_) | PreviewFetch::Stored => return PreviewAnswer::Failed,
        }
        // Not kept by the SDK, which would keep it before its size is known.
        let fetched = self.fetched(&request, want.room, want.clicked);
        let bytes = match fetched.await {
            Ok(bytes) => bytes,
            // The fetcher holds the homeserver's thumbnails to the limit
            // itself, and does not say by how much one is over it.
            Err(NotHere::OverLimit) => {
                return over(fetch, want.clicked, u64::MAX, &made.limits);
            }
            Err(NotHere::Held) => return PreviewAnswer::Held,
            Err(NotHere::Failed) => return PreviewAnswer::Failed,
        };
        // Decoding may wait for another account's pictures, and the next
        // request of this one may not (D134).
        drop(slot);
        let bytes = Arc::new(bytes);
        let answer = self.made(want, fetch, &bytes, made).await;
        if answer.has_pixels() {
            let body = Body::fetched(self.gate.acct(), &request, bytes);
            keep(&self.client, &body).await;
        }
        answer
    }

    /// The answer made of the file the account's media store holds for
    /// `request`, or `None` where it holds none.
    async fn stored(
        &self,
        want: PreviewWant,
        fetch: PreviewFetch,
        request: &MediaRequestParameters,
        made: Made,
    ) -> Option<PreviewAnswer> {
        let _turn = self.reads.acquire().await.ok()?;
        let bytes = Arc::new(kept(&self.client, request).await?);
        Some(self.made(want, fetch, &bytes, made).await)
    }

    /// The answer made of the bytes of `fetch`, or what the core says of one
    /// over its limit.
    async fn made(
        &self,
        want: PreviewWant,
        fetch: PreviewFetch,
        bytes: &Arc<Vec<u8>>,
        made: Made,
    ) -> PreviewAnswer {
        if len(bytes) <= preview_limit(fetch, want.clicked, &made.limits) {
            let mut answer = decoded(&self.pictures, fetch, Arc::clone(bytes), made).await;
            match &mut answer {
                PreviewAnswer::Refused => {
                    self.learn(want.preview, |learnt| learnt.no_image = true);
                }
                PreviewAnswer::Loaded(pixels) => match fetch {
                    PreviewFetch::Stored | PreviewFetch::Fetch(PreviewFile::Image) => {
                        self.learn(want.preview, |learnt| learnt.moves = pixels.moves);
                    }
                    // A thumbnail that stands still says nothing of its image.
                    _ => pixels.moves = None,
                },
                _ => {}
            }
            return answer;
        }
        match fetch {
            PreviewFetch::Fetch(PreviewFile::Image | PreviewFile::Drawing) => {
                self.learn(want.preview, |learnt| learnt.image = Some(len(bytes)));
            }
            PreviewFetch::Fetch(PreviewFile::SenderThumbnail) => {
                self.learn(want.preview, |learnt| learnt.thumbnail = Some(len(bytes)));
            }
            _ => {}
        }
        over(fetch, want.clicked, len(bytes), &made.limits)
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
            // The media viewer reads a file past this account's previews, and
            // what an actor learnt goes with it: the asker may know more.
            learned: learnt.moves.or(want.facts.learned),
            ..want.facts
        };
        let Some(request) = files.request(PreviewFile::Image) else {
            return PlayAnswer::Failed;
        };
        // The core's step for the file, once it is known to have `found`
        // bytes, where anything is.
        let step = async |found: Option<u64>| {
            let rules = self.gate.rules(Some(want.room)).await?;
            let facts = FileFacts {
                motion: Motion::Plays,
                tried: worth_trying(facts, want.pressed),
                pressed: want.pressed,
                rested: true,
                size: files.bytes.max(found),
                loads: self.allows(&request, &rules, want.pressed),
                local: files.pending,
            };
            Some(file_step(facts, &rules.limits))
        };
        let refused = |step| refused(step, facts.learned);
        if let Some(answer) = refused(step(learnt.image).await) {
            return answer;
        }
        let Ok(_held) = self.in_memory.acquire().await else {
            return PlayAnswer::Failed;
        };
        let (bytes, fetched) = if let Some(bytes) = self.read(&request, files.pending).await {
            (bytes, false)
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
            match self.fetched(&request, want.room, want.pressed).await {
                Ok(bytes) => (bytes, true),
                // By the same rules, which have changed.
                Err(NotHere::Held) => {
                    let now = refused(step(learnt.image).await);
                    return now.unwrap_or(PlayAnswer::Failed);
                }
                Err(NotHere::OverLimit | NotHere::Failed) => return PlayAnswer::Failed,
            }
        };
        let found = len(&bytes);
        if let Some(answer) = refused(step(Some(found)).await) {
            self.learn(want.preview, |learnt| learnt.image = Some(found));
            return answer;
        }
        let bytes = Arc::new(bytes);
        let opened = self.pictures.film(Arc::clone(&bytes)).await;
        // Kept once it proved to be an image, as a preview's file is.
        if fetched && opened.is_ok() {
            let body = Body::fetched(self.gate.acct(), &request, bytes);
            keep(&self.client, &body).await;
        }
        let answer = PlayAnswer::of(opened);
        let moves = match &answer {
            PlayAnswer::Playing(_) => Some(true),
            PlayAnswer::Still => Some(false),
            _ => None,
        };
        if moves.is_some() {
            self.learn(want.preview, |learnt| learnt.moves = moves);
        }
        answer
    }

    /// The file `request` names, from the homeserver, or from another account
    /// of the profile that has it, where they share them (D1205). One the user
    /// `clicked` has longer to come (D1202).
    async fn fetched(
        &self,
        request: &MediaRequestParameters,
        room: RoomKey,
        clicked: bool,
    ) -> Result<Vec<u8>, NotHere> {
        match self.gate.lent(request, room, clicked).await {
            Loan::File(bytes) => return Ok(bytes),
            Loan::Held => return Err(NotHere::Held),
            Loan::Nobody => {}
        }
        let limit = if clicked { CLICKED_TIMEOUT } else { TIMEOUT };
        let fetcher = AuthenticatedMedia::with_file_timeout(limit);
        let fetched = fetcher.fetch_media_content(&self.client, request, None);
        match tokio::time::timeout(limit, fetched).await {
            Ok(Ok(bytes)) => Ok(bytes),
            Ok(Err(error)) if over_limit(&error) => Err(NotHere::OverLimit),
            Ok(Err(_)) | Err(_) => Err(NotHere::Failed),
        }
    }

    /// The file the account's media store holds for `request`, once it is
    /// this read's turn: its own upload where that is `pending`.
    async fn read(&self, request: &MediaRequestParameters, pending: bool) -> Option<Vec<u8>> {
        let _turn = self.reads.acquire().await.ok()?;
        if pending {
            waiting(&self.client, request).await
        } else {
            kept(&self.client, request).await
        }
    }

    /// Whether the file `request` names loads under `rules`: the core's
    /// answer for the server that has that very file, which need not be the
    /// image's.
    fn allows(&self, request: &MediaRequestParameters, rules: &Rules, clicked: bool) -> bool {
        self.gate
            .allows(MediaKind::Media, uri(&request.source), rules, clicked)
    }
}

/// Why the file of an ask did not come.
enum NotHere {
    /// The rules of its room changed, and hold it now.
    Held,
    /// The homeserver's small copy is larger than the limit.
    OverLimit,
    /// It could not be fetched.
    Failed,
}

/// The answer to an ask whose file the core does not let through, `None`
/// where it does. Rules that cannot be read let nothing through. That a
/// picture stands still is said only where its file `proved` it.
const fn refused(step: Option<FileStep>, proved: Option<bool>) -> Option<PlayAnswer> {
    match step {
        Some(FileStep::Fetch) => None,
        Some(FileStep::Nothing) if matches!(proved, Some(false)) => Some(PlayAnswer::Still),
        Some(FileStep::Nothing | FileStep::WaitsForPress) => Some(PlayAnswer::Held),
        Some(FileStep::TooLarge) => Some(PlayAnswer::TooLarge),
        None => Some(PlayAnswer::Failed),
    }
}

/// The core's answer for a body of `body` bytes, over the limit of `fetch`.
fn over(fetch: PreviewFetch, clicked: bool, body: u64, limits: &MediaLimits) -> PreviewAnswer {
    match preview_over(fetch, clicked, body, limits) {
        PreviewOver::NeedsClick => PreviewAnswer::Held,
        PreviewOver::TooLarge => PreviewAnswer::TooLarge,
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

/// What is made of a file.
#[derive(Clone, Copy)]
pub(super) struct Made {
    /// The most pixels a picture has on either side.
    pub side: u32,
    /// What a drawing is drawn for.
    pub drawing: DrawnFor,
    /// The colours it is drawn in where it asks for the reader's (D933).
    pub palette: Palette,
    /// How large its file may be, and how long a drawing may take.
    pub limits: MediaLimits,
}

impl From<RgbaImage> for PreviewPixels {
    fn from(image: RgbaImage) -> Self {
        Self {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
            moves: None,
        }
    }
}

/// The pixels of the image in `bytes`, which came of `fetch`, as `made` says.
pub(super) async fn decoded(
    pictures: &Pictures,
    fetch: PreviewFetch,
    bytes: Arc<Vec<u8>>,
    made: Made,
) -> PreviewAnswer {
    let shown = if is_drawing(fetch, &bytes) {
        let drawn = pictures.drawing(made.drawing, made.palette, Svg::File(bytes), made.limits);
        let drawn = drawn.await;
        drawn.map(|(image, shown)| PreviewAnswer::Drawn(image.into(), shown))
    } else {
        let picture = pictures.picture(Kind::Preview, made.side, bytes).await;
        picture.map(|decoded| {
            PreviewAnswer::Loaded(PreviewPixels {
                moves: Some(decoded.moves),
                ..decoded.image.into()
            })
        })
    };
    match shown {
        Ok(answer) => answer,
        Err(NotDecoded::Refused) => PreviewAnswer::Refused,
        Err(NotDecoded::Unavailable) => PreviewAnswer::Failed,
    }
}

/// The URI of a file.
pub(super) fn uri(source: &MediaSource) -> &MxcUri {
    match source {
        MediaSource::Plain(uri) => uri,
        MediaSource::Encrypted(file) => &file.url,
    }
}
