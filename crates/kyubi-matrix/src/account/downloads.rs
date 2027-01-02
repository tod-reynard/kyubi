// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files of messages, fetched whole because the user asked: to save one
//! to their disk (D300), or to look at an image in the media viewer (D301; a
//! text comes from [`super::texts`];
//! [privacy-and-security.md, Saved files](../../../../docs/privacy-and-security.md#saved-files);
//! egress inventory row 3).
//!
//! The UI names a file by its [`FileKey`] and the room it is shown in, and
//! nothing is fetched otherwise. `media_loads` is asked as for a preview the
//! user clicked, and the file comes through the account's own `Client`, from
//! the authenticated endpoints alone, decrypted and checked against its hash
//! where it is encrypted. The account's own file that is still being sent is
//! read from the store the SDK put it in.
//!
//! What is saved gets its name from `kyubi_core::attachment::saved_name`,
//! over what its bytes are and the name its sender gave, and stays out of the
//! account's media cache. For the viewer `kyubi_core::received` bounds what
//! is fetched and kept, and the UI gets pixels.
//!
//! An asker that goes away, by dropping its receiver, ends the fetch. No
//! `mxc://` URI, file key or path goes into a log, and no error names one.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::attachment::saved_name;
use kyubi_core::egress::{MediaKind, PreviewFetch, PreviewFile};
use kyubi_core::media_limits::MediaLimits;
use kyubi_core::received::{
    FileRefusal, FileUse, ReceivedImage, WholeFetch, image_fetch, image_kept,
};
use kyubi_decoder::{NotDecoded, Palette};
use kyubi_platform::write_received;
use matrix_sdk::Client;
use matrix_sdk::media::{MediaFetcher as _, MediaFormat, MediaRequestParameters};
use matrix_sdk::ruma::events::room::MediaSource;
use tokio::sync::{Semaphore, oneshot};
use tokio::task::JoinSet;
use tracing::Instrument as _;

pub use kyubi_platform::{InternetMark, Writes};

use super::actor::{Busy, BusyGuard};
use super::avatars::{AuthenticatedMedia, altered};
use super::drawings::{CodeText, DrawnFor};
use super::file_facts::Known;
use super::lending::Loan;
use super::media_rules::MediaGate;
use super::pictures::{Pictures, Svg};
use super::previews::{Made, PreviewAnswer, decoded, len, locked, uri};
use super::received::{Body, keep, kept, waiting};
use super::room_settings::RoomSettingsLookups;
use super::rows::{FileKind, Keys, RoomKey};
use super::same_file::Said;
use super::streams::{self, Streamed};
use crate::fault;
use crate::key_pool::Seat;
use crate::log_events;
use crate::storage::AcctId;

/// How many files one account fetches to be saved at a time: each is held
/// in memory whole.
const AT_A_TIME: usize = 4;
/// How long one file may take, the SDK's retries included. The user waits
/// for it and can give it up at any time, so this only ends a fetch that is
/// going nowhere.
pub(super) const TIMEOUT: Duration = Duration::from_mins(30);
/// The longer side of the pixels the viewer gets, at most: a texture this
/// large is drawn by every GPU GPUI runs on.
const VIEW_SIDE: u32 = 4096;

/// A message's file, as the UI names it: an interned key, never the
/// `mxc://` URI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FileKey(pub u64);

/// The file a message names. It holds the `mxc://` URI and the file key, and
/// stays in the account's interner.
#[derive(Clone)]
pub struct SentFile {
    /// The file.
    pub source: MediaSource,
    /// Its name, as its sender gives it.
    pub name: String,
    /// Its declared size in bytes.
    pub bytes: Option<u64>,
    /// Whether this is the account's own file that is still being uploaded:
    /// a local echo that names the SDK's copy of it. What another user's
    /// event says never makes it so.
    pub pending: bool,
    /// Whether the account itself sent the message, by the event's sender.
    pub own: bool,
    /// Whether the event declares a picture of a type kyubi reads metadata
    /// from, or an image message that declares no type (`declares_picture`).
    pub picture: bool,
    /// What else the event says of the file, for a message that names it
    /// again (D1372); none for a sticker. A key stands for this too: another
    /// message about the same address must not change what is said of it.
    pub said: Option<Said>,
}

/// Whether a message of `kind` that declares the type `mime` declares a
/// picture whose metadata kyubi reads (D580, D581). An original is often sent
/// as a file.
pub(crate) fn declares_picture(kind: FileKind, mime: Option<&str>) -> bool {
    match (kind, mime) {
        (FileKind::Image, None) => true,
        (FileKind::Image | FileKind::File, Some(mime)) => {
            let mime = mime.split(';').next().unwrap_or_default().trim();
            [
                "image/jpeg",
                "image/png",
                "image/webp",
                "image/heic",
                "image/heif",
                "image/avif",
            ]
            .iter()
            .any(|read| mime.eq_ignore_ascii_case(read))
        }
        _ => false,
    }
}

impl std::fmt::Debug for SentFile {
    /// Without the URI, the file key and the name.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SentFile").finish_non_exhaustive()
    }
}

impl SentFile {
    /// Everything the event says of the file, as one string: what the
    /// interner tells two files apart by.
    pub(crate) fn named(&self) -> String {
        serde_json::json!([
            self.source,
            self.name,
            self.bytes,
            self.pending,
            self.own,
            self.picture,
            self.said.as_ref().map(Said::named)
        ])
        .to_string()
    }
}

/// A file fetched to be saved: its bytes, and the name to offer for it.
#[derive(Clone, PartialEq, Eq)]
pub struct ReceivedFile {
    name: String,
    body: Body,
}

impl std::fmt::Debug for ReceivedFile {
    /// Without the name and the bytes.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReceivedFile").finish_non_exhaustive()
    }
}

impl ReceivedFile {
    /// The file of `bytes`, which came unencrypted and which its sender calls
    /// `sent_as`.
    #[must_use]
    pub fn new(bytes: Vec<u8>, sent_as: &str) -> Self {
        Self::of(Body::unencrypted(bytes), sent_as)
    }

    /// The file of `body`, which its sender calls `sent_as`.
    fn of(body: Body, sent_as: &str) -> Self {
        Self {
            name: saved_name(kyubi_media::sniff(body.bytes()), sent_as),
            body,
        }
    }

    /// The name the save dialog offers.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The file's bytes and its name, to send it again from another room's
    /// attachment review (D252), as the user asked.
    ///
    /// # Errors
    ///
    /// Why the core permits none of it.
    pub fn into_parts(self) -> Result<(Vec<u8>, String), NotPermitted> {
        let bytes = self.body.allowed(FileUse::SendOn { asked: true })?;
        Ok((bytes.to_vec(), self.name))
    }

    /// Writes the file to `target`, which the user chose, whole or not at all,
    /// marked as from the internet, as one of `writes`. A file already there
    /// is replaced only with `replace`. This waits for the disk.
    ///
    /// # Errors
    ///
    /// Why nothing was written.
    pub fn save(
        &self,
        target: &Path,
        replace: bool,
        writes: &Writes,
    ) -> Result<InternetMark, NotSaved> {
        // The one place that writes a received file in the clear.
        let (saved, code) = match self.body.allowed(FileUse::Save { chosen: true }) {
            Ok(bytes) => {
                let written = write_received(target, bytes, replace, writes);
                let code = match &written {
                    Ok(InternetMark::Refused(code)) => *code,
                    Ok(_) => None,
                    Err(error) => error.raw_os_error(),
                };
                (written.map_err(|error| NotSaved::from(error.kind())), code)
            }
            Err(why) => (Err(NotSaved::NotPermitted(why.into())), None),
        };
        let code = code.unwrap_or(-1);
        let outcome = match &saved {
            Ok(InternetMark::Refused(_)) => "unmarked",
            Ok(InternetMark::NoRoom) => "no_room_for_mark",
            Ok(InternetMark::Set | InternetMark::Unknown) => "saved",
            Err(why) => why.name(),
        };
        log_events::ended!(
            saved.is_ok(), info | warn,
            name: log_events::ACCOUNT_FILE_SAVED,
            outcome, code
        );
        saved
    }
}

/// Why nothing may be done with a file's bytes: the core's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotPermitted {
    /// It does not have the hash its event gives.
    #[error("the file is not the one that was sent")]
    Altered,
    /// Anything else: it is not whole or not compared yet, or nobody asked.
    #[error("the file was not checked yet")]
    NotYet,
}

impl From<FileRefusal> for NotPermitted {
    fn from(why: FileRefusal) -> Self {
        match why {
            FileRefusal::Altered => Self::Altered,
            FileRefusal::StoreNotEncrypted
            | FileRefusal::NotAsked
            | FileRefusal::Incomplete
            | FileRefusal::NotChecked => Self::NotYet,
        }
    }
}

/// Why a file was not written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotSaved {
    /// There is a file of that name.
    #[error("a file of that name exists")]
    Exists,
    /// The folder is gone.
    #[error("the folder does not exist")]
    NoFolder,
    /// The user may not write there.
    #[error("writing there is not allowed")]
    NotAllowed,
    /// The disk is full.
    #[error("the disk is full")]
    Full,
    /// Anything else the file system reports.
    #[error("the file could not be written")]
    Failed,
    /// The core did not permit it.
    #[error(transparent)]
    NotPermitted(#[from] NotPermitted),
}

impl NotSaved {
    const fn name(self) -> &'static str {
        match self {
            Self::Exists => "exists",
            Self::NoFolder => "no_folder",
            Self::NotAllowed => "not_allowed",
            Self::Full => "full",
            Self::Failed => "failed",
            Self::NotPermitted(_) => "not_permitted",
        }
    }
}

impl From<std::io::ErrorKind> for NotSaved {
    fn from(kind: std::io::ErrorKind) -> Self {
        use std::io::ErrorKind;
        match kind {
            ErrorKind::AlreadyExists => Self::Exists,
            ErrorKind::NotFound | ErrorKind::NotADirectory => Self::NoFolder,
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Self::NotAllowed,
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::Full,
            _ => Self::Failed,
        }
    }
}

/// Why a file was not fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotFetched {
    /// The media rules of the room hold it back.
    #[error("the settings hold the file back")]
    Held,
    /// It could not be fetched.
    #[error("the file could not be fetched")]
    Failed,
    /// It did not have the hash its event gives: whoever served it changed it.
    #[error("it is not the file that was sent. It was changed on a server or on the way")]
    Altered,
}

/// The account's fetches of whole files. They end when this is stopped or
/// dropped: none outlives the actor.
pub struct Downloads {
    loader: Loader,
    tasks: JoinSet<()>,
}

impl Downloads {
    /// The fetches of the account `acct`, whose client is `client`, with its
    /// room-scope settings route.
    #[must_use]
    pub fn new(
        client: Client,
        acct: AcctId,
        keys: Keys,
        busy: Busy,
        settings: Option<RoomSettingsLookups>,
        pictures: Pictures,
    ) -> Self {
        Self {
            loader: Loader {
                gate: MediaGate::new(client.clone(), acct, keys.clone(), settings),
                client,
                keys,
                busy,
                slots: Arc::new(Semaphore::new(AT_A_TIME)),
                measured: Arc::default(),
                known: Known::default(),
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

    /// What the account's files were found to say, for its looks at them.
    pub(super) fn known(&self) -> Known {
        self.loader.known.clone()
    }

    /// Fetches `file`, shown in `room`, to be saved, and answers `done`.
    pub fn fetch(
        &mut self,
        file: FileKey,
        room: RoomKey,
        done: oneshot::Sender<Result<ReceivedFile, NotFetched>>,
    ) {
        let loader = self.loader.clone();
        self.run(done, async move {
            let answer = loader.for_saving(file, room).await;
            let outcome = match &answer {
                Ok(_) => "fetched",
                Err(NotFetched::Held) => "held",
                Err(NotFetched::Failed) => "failed",
                Err(NotFetched::Altered) => "altered",
            };
            log_events::ended!(
                !matches!(answer, Err(NotFetched::Failed | NotFetched::Altered)), debug | warn,
                name: log_events::ACCOUNT_FILE,
                outcome
            );
            answer
        });
    }

    /// Fetches the image `file`, shown in `room`, for the media viewer, and
    /// answers `done`.
    pub fn view(
        &mut self,
        file: FileKey,
        room: RoomKey,
        palette: Palette,
        done: oneshot::Sender<PreviewAnswer>,
    ) {
        let loader = self.loader.clone();
        self.run(done, async move {
            let answer = loader.for_viewing(file, room, palette).await;
            log_events::ended!(
                !matches!(answer, PreviewAnswer::Failed), debug | warn,
                name: log_events::ACCOUNT_FILE_VIEWED,
                outcome = answer.name()
            );
            answer
        });
    }

    /// Fetches the video or sound `file`, shown in `room`, to be played, and
    /// answers `done` as soon as it begins to arrive. The rest comes while it
    /// plays, until the [`Streamed`] is dropped.
    pub fn play(
        &mut self,
        file: FileKey,
        room: RoomKey,
        mut done: oneshot::Sender<Result<Streamed, NotFetched>>,
    ) {
        while self.tasks.try_join_next().is_some() {}
        let busy = self.loader.busy.raise();
        let loader = self.loader.clone();
        let work = async move {
            let _busy = busy;
            let answer = tokio::select! {
                answer = streams::opened(loader, file, room) => answer,
                () = done.closed() => return,
            };
            let outcome = match answer {
                Ok((streamed, rest)) => {
                    // Whoever asked may be gone: then it is dropped, and
                    // the rest ends at once.
                    let _given_up = done.send(Ok(streamed));
                    match rest {
                        Some(rest) => rest.fetch().await,
                        None => "here",
                    }
                }
                Err(why) => {
                    let _given_up = done.send(Err(why));
                    match why {
                        NotFetched::Held => "held",
                        NotFetched::Failed | NotFetched::Altered => "failed",
                    }
                }
            };
            log_events::ended!(
                !matches!(outcome, "failed" | "altered" | "lost"), debug | warn,
                name: log_events::ACCOUNT_FILE_PLAYED,
                outcome
            );
        };
        self.tasks.spawn(work.instrument(tracing::Span::current()));
    }

    /// Draws the code `text` large for the media viewer, and answers `done`
    /// (D932), within the limits of `room`. The user asked for it, and no
    /// server is.
    pub fn view_drawing(
        &mut self,
        CodeText(text): CodeText,
        room: RoomKey,
        palette: Palette,
        done: oneshot::Sender<PreviewAnswer>,
    ) {
        let loader = self.loader.clone();
        self.run(done, async move {
            let Some(limits) = loader.gate.limits(room).await else {
                return PreviewAnswer::Failed;
            };
            let drawn = loader
                .pictures
                .drawing(DrawnFor::Viewer, palette, Svg::Code(text), limits)
                .await;
            match drawn {
                Ok((image, shown)) => PreviewAnswer::Drawn(image.into(), shown),
                Err(NotDecoded::Refused) => PreviewAnswer::Refused,
                Err(NotDecoded::Unavailable) => PreviewAnswer::Failed,
            }
        });
    }

    /// How large a file shown in `room` may be (D1202), and an SVG drawn for
    /// it; `None` for a room that isn't known.
    pub async fn limits(&self, room: RoomKey) -> Option<MediaLimits> {
        self.loader.gate.limits(room).await
    }

    /// Runs `work` until it answers or `done` has nobody waiting.
    fn run<T: Send + 'static>(
        &mut self,
        done: oneshot::Sender<T>,
        work: impl Future<Output = T> + Send + 'static,
    ) {
        let busy = self.loader.busy.raise();
        run_until_unheard(&mut self.tasks, busy, done, work);
    }

    /// Ends every fetch, and returns once none holds the client any more.
    pub async fn stop(&mut self) {
        self.tasks.shutdown().await;
    }
}

/// What one fetch needs.
#[derive(Clone)]
pub(super) struct Loader {
    pub(super) client: Client,
    pub(super) keys: Keys,
    busy: Busy,
    pub(super) gate: MediaGate,
    slots: Arc<Semaphore>,
    /// The true sizes of the images refused for them, so that none is
    /// fetched again only to be refused again.
    measured: Arc<Mutex<HashMap<FileKey, u64>>>,
    /// What files were found to say: one saved while its details are open is
    /// read here, since the account does not keep it (D580).
    known: Known,
    pictures: Pictures,
}

impl Loader {
    /// The file and the name to offer for it.
    async fn for_saving(&self, key: FileKey, room: RoomKey) -> Result<ReceivedFile, NotFetched> {
        let file = self.keys.sent_file(key).ok_or(NotFetched::Failed)?;
        let _slot = self
            .slots
            .acquire()
            .await
            .map_err(|_closed| NotFetched::Failed)?;
        let request = whole(&file);
        let acct = self.gate.acct();
        let body = if file.pending {
            Body::pending(&self.client, acct, &request).await
        } else {
            Body::stored(&self.client, acct, &request).await
        };
        let body = match body {
            Some(body) => body,
            None if file.pending => return Err(NotFetched::Failed),
            None => {
                let bytes = self.fetched(&request, room).await?;
                Body::fetched(acct, &request, Arc::new(bytes))
            }
        };
        // Reading what the bytes are: quick for any size, since the sniffer
        // looks at the start, except for a text, which it reads whole.
        let received = tokio::task::spawn_blocking(move || ReceivedFile::of(body, &file.name))
            .await
            .map_err(|_ended| NotFetched::Failed)?;
        // Whatever comes of that, the file is there to be saved.
        self.known.passing_by(key, received.body.bytes()).await;
        Ok(received)
    }

    /// The image's pixels, or why there are none.
    async fn for_viewing(&self, key: FileKey, room: RoomKey, palette: Palette) -> PreviewAnswer {
        let Some(file) = self.keys.sent_file(key) else {
            return PreviewAnswer::Failed;
        };
        let Some(limits) = self.gate.limits(room).await else {
            return PreviewAnswer::Failed;
        };
        let measured = locked(&self.measured).get(&key).copied();
        let request = whole(&file);
        let image = ReceivedImage {
            pending: file.pending,
            size: measured.or(file.bytes),
        };
        let (bytes, fetched) = match image_fetch(&image, &limits) {
            WholeFetch::TooLarge => return PreviewAnswer::TooLarge,
            WholeFetch::Stored => match waiting(&self.client, &request).await {
                Some(bytes) => (bytes, false),
                None => return PreviewAnswer::Failed,
            },
            WholeFetch::Fetch => match kept(&self.client, &request).await {
                Some(bytes) => (bytes, false),
                None => match self.fetched(&request, room).await {
                    Ok(bytes) => (bytes, true),
                    Err(NotFetched::Held) => return PreviewAnswer::Held,
                    Err(NotFetched::Failed | NotFetched::Altered) => {
                        return PreviewAnswer::Failed;
                    }
                },
            },
        };
        // The file may have been long on its way.
        let Some(limits) = self.gate.limits(room).await else {
            return PreviewAnswer::Failed;
        };
        if !image_kept(len(&bytes), &limits) {
            locked(&self.measured).insert(key, len(&bytes));
            return PreviewAnswer::TooLarge;
        }
        let bytes = Arc::new(bytes);
        let itself = PreviewFetch::Fetch(PreviewFile::Image);
        let made = Made {
            side: VIEW_SIDE,
            drawing: DrawnFor::Viewer,
            palette,
            limits,
        };
        let answer = decoded(&self.pictures, itself, Arc::clone(&bytes), made).await;
        if fetched && answer.has_pixels() {
            let body = Body::fetched(self.gate.acct(), &request, bytes);
            keep(&self.client, &body).await;
        }
        answer
    }

    /// The file `request` names, from the homeserver, as the user's own wish.
    async fn fetched(
        &self,
        request: &MediaRequestParameters,
        room: RoomKey,
    ) -> Result<Vec<u8>, NotFetched> {
        fetched(&self.client, &self.gate, request, room, true, TIMEOUT).await
    }
}

/// Runs `work` among `tasks` until it answers or `done` has nobody waiting,
/// as `busy` all the while.
pub(super) fn run_until_unheard<T: Send + 'static>(
    tasks: &mut JoinSet<()>,
    busy: BusyGuard,
    mut done: oneshot::Sender<T>,
    work: impl Future<Output = T> + Send + 'static,
) {
    while tasks.try_join_next().is_some() {}
    tasks.spawn(
        async move {
            let _busy = busy;
            let answer = tokio::select! {
                answer = work => answer,
                () = done.closed() => return,
            };
            let _given_up = done.send(answer);
        }
        .instrument(tracing::Span::current()),
    );
}

/// Whether the media settings of `room`, read now, let the file of `source`
/// load, which the user `clicked` or not.
pub(super) async fn allowed(
    gate: &MediaGate,
    source: &MediaSource,
    room: RoomKey,
    clicked: bool,
) -> Result<(), NotFetched> {
    let rules = gate.rules(Some(room)).await.ok_or(NotFetched::Failed)?;
    if gate.allows(MediaKind::Media, uri(source), &rules, clicked) {
        Ok(())
    } else {
        Err(NotFetched::Held)
    }
}

/// The file `request` names, from the homeserver, within `timeout`, if the
/// settings of `room` let it load, which the user `clicked` or not.
pub(super) async fn fetched(
    client: &Client,
    gate: &MediaGate,
    request: &MediaRequestParameters,
    room: RoomKey,
    clicked: bool,
    timeout: Duration,
) -> Result<Vec<u8>, NotFetched> {
    allowed(gate, &request.source, room, clicked).await?;
    match gate.lent(request, room, clicked).await {
        Loan::File(bytes) => return Ok(bytes),
        Loan::Held => return Err(NotFetched::Held),
        Loan::Nobody => {}
    }
    // Not through `Client::media`, whose fetcher gives an encrypted file the
    // time a preview gets.
    let fetcher = AuthenticatedMedia::with_file_timeout(timeout);
    let fetched = fetcher.fetch_media_content(client, request, None);
    match tokio::time::timeout(timeout, fetched).await {
        Ok(Ok(bytes)) => {
            gate.keys().note_altered(uri(&request.source), false);
            Ok(bytes)
        }
        Ok(Err(error)) if altered(&error) => {
            gate.keys().note_altered(uri(&request.source), true);
            if clicked {
                fault::failed_by("fetch_file", "altered");
            }
            Err(NotFetched::Altered)
        }
        // Said only for what the user asked for: servers lose many files, and
        // what loads by itself shows in its row that it did not (D770).
        Ok(Err(error)) => {
            if clicked {
                fault::failed("fetch_file", &error);
            }
            Err(NotFetched::Failed)
        }
        Err(_) => {
            if clicked {
                fault::failed_by("fetch_file", "timeout");
            }
            Err(NotFetched::Failed)
        }
    }
}

/// The request for the whole of `file`.
pub(super) fn whole(file: &SentFile) -> MediaRequestParameters {
    MediaRequestParameters {
        source: file.source.clone(),
        format: MediaFormat::File,
    }
}
