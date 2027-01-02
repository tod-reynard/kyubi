// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files of messages that play while they are fetched (D851;
//! [the plan](../../../../docs/plans/video-playback.md#where-the-bytes-come-from);
//! egress inventory row 3).
//!
//! The user asked for the file, so `media_loads` is asked as for a preview they
//! clicked. It comes through the account's own HTTP client from the
//! authenticated endpoint, by the very request the SDK would send. The SDK
//! gives an answer only once all of it is there, which is too late to play it,
//! so its pieces are read here.
//!
//! What arrives stays in memory as it came, encrypted where the room is, since
//! the system may write memory to its page file. Each piece the player asks
//! for is decrypted for it alone. `kyubi_core::playing::arriving` says what
//! counts, what the player gets and when the file is whole, and
//! `kyubi_core::playing::fetching` when it is asked for again. Only a whole
//! file, compared with its hash, is kept, under the core's permit
//! (`received.rs`).
//!
//! No `mxc://` URI, file key or name goes into a log, and no error names one.

use std::borrow::Cow;
use std::convert::Infallible;
use std::io::{Cursor, Read};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kyubi_core::playing::Share;
use kyubi_core::playing::arriving::{Arriving, Loading};
use kyubi_core::playing::fetching::{Then, Tries, Trouble, counter_at, judged};
use kyubi_player::{NotPlayed, Part, Source, Standing};
use matrix_sdk::Client;
use matrix_sdk::media::MediaRequestParameters;
use matrix_sdk::reqwest;
use matrix_sdk::reqwest::header::RETRY_AFTER;
use matrix_sdk::ruma::MxcUri;
use matrix_sdk::ruma::api::auth_scheme::SendAccessToken;
use matrix_sdk::ruma::api::client::authenticated_media::get_content;
use matrix_sdk::ruma::api::{Metadata as _, OutgoingRequestExt as _};
use matrix_sdk::ruma::events::room::{EncryptedFile, EncryptedFileInfo, MediaSource};
use matrix_sdk::ruma::serde::Base64;
use matrix_sdk_base::crypto::AttachmentDecryptor;
use tokio::sync::oneshot;

use super::downloads::{Loader, NotFetched, allowed, whole};
use super::previews::uri;
use super::received::{Body, is_place, keep, kept, number, sent_from_here, waiting};
use super::rows::RoomKey;

/// How long a server may take before it begins to answer: it may have to fetch
/// the file from another one first, all of it. The user sees that it loads and
/// can give it up.
const FIRST_TIMEOUT: Duration = Duration::from_mins(10);
/// How long an answer may be silent before it counts as broken off.
const SILENCE: Duration = Duration::from_secs(60);
/// The largest file that is kept once it was played: the SDK's store keeps
/// none larger.
const MOST_KEPT: usize = 20 * 1024 * 1024;

/// A file that plays while it is fetched. The fetch ends when this is dropped.
pub struct Streamed {
    arrived: Arc<Arrived>,
    /// Closed when this is dropped.
    _held: oneshot::Sender<Infallible>,
}

impl std::fmt::Debug for Streamed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Streamed").finish_non_exhaustive()
    }
}

impl Streamed {
    /// A file of which all bytes are here, for tests of what plays it.
    #[must_use]
    pub fn whole(bytes: Vec<u8>) -> Self {
        Self {
            arrived: Arc::new(Arrived::stored(bytes)),
            _held: oneshot::channel().0,
        }
    }

    /// What says how many of its bytes are here, also once this is given away.
    /// It keeps no fetch alive.
    pub fn counter(&self) -> impl Fn() -> u64 + 'static {
        let arrived = Arc::clone(&self.arrived);
        move || arrived.state().bytes.len() as u64
    }

    /// How many of its bytes are here.
    #[must_use]
    pub fn here(&self) -> u64 {
        self.arrived.state().bytes.len() as u64
    }
}

impl Source for Streamed {
    fn size(&self) -> Option<u64> {
        self.arrived.size
    }

    fn part(&self, at: u64, most: u32) -> Part {
        let state = self.arrived.state();
        let len = match state.arriving.share(at, most) {
            Some(Share::Bytes { len }) => len as usize,
            Some(Share::NoMore) => return Part::NoMore,
            Some(Share::Wait) => return Part::Later,
            None => return Part::Never,
        };
        let piece = usize::try_from(at)
            .ok()
            .and_then(|from| state.bytes.get(from..from.checked_add(len)?))
            .map(<[u8]>::to_vec);
        drop(state);
        let plain = match (&self.arrived.cipher, piece) {
            (Some(file), Some(piece)) => plain(file, at, &piece),
            (None, piece) => piece,
            (Some(_), None) => None,
        };
        plain.map_or(Part::Never, Part::Bytes)
    }

    fn standing(&self) -> Standing {
        match self.arrived.state().arriving.state() {
            Loading::Coming => Standing::Coming,
            Loading::Whole => Standing::Whole,
            Loading::Lost => Standing::Lost,
            Loading::Altered => Standing::Refused(NotPlayed::Altered),
            Loading::TooLarge => Standing::Refused(NotPlayed::TooLarge),
        }
    }

    fn wait(&self, most: Duration) {
        let state = self.arrived.state();
        if state.arriving.state() == Loading::Coming {
            let woken = self.arrived.more.wait_timeout(state, most);
            drop(woken.unwrap_or_else(PoisonError::into_inner));
        }
    }
}

/// The plain bytes of `piece`, which starts at the byte `at` of the encrypted
/// `file`. The SDK decrypts from a file's start, so it is given a file whose
/// first block is the one `at` is in. Its hash isn't that file's, and is not
/// looked at, since this reads no farther than the piece.
fn plain(file: &EncryptedFile, at: u64, piece: &[u8]) -> Option<Vec<u8>> {
    let mut from = file.clone();
    let EncryptedFileInfo::V2(info) = &mut from.info else {
        return None;
    };
    let counter = counter_at(u128::from_be_bytes(*info.iv.as_inner()), at);
    info.iv = Base64::new(counter.block.to_be_bytes());
    let mut encrypted = vec![0; counter.skip];
    encrypted.extend_from_slice(piece);
    let mut plain = vec![0; encrypted.len()];
    let mut encrypted = Cursor::new(encrypted);
    let mut cipher = AttachmentDecryptor::new(&mut encrypted, from.into()).ok()?;
    cipher.read_exact(&mut plain).ok()?;
    plain.drain(..counter.skip);
    Some(plain)
}

/// What is here of a file.
struct Arrived {
    /// Its size, as its server or its event says.
    size: Option<u64>,
    /// With what its bytes are decrypted, where they are here encrypted.
    cipher: Option<EncryptedFile>,
    state: Mutex<State>,
    /// More of it is here, or nothing more comes.
    more: Condvar,
}

struct State {
    arriving: Arriving,
    /// As they came.
    bytes: Vec<u8>,
}

impl Arrived {
    /// A file from the account's own store, compared with its hash there.
    fn stored(bytes: Vec<u8>) -> Self {
        let size = bytes.len();
        let mut arriving = Arriving::new(false, Some(size as u64));
        // One that is too large counts as such, whatever is said of it.
        let _all_of_it = arriving.came(size);
        arriving.ended(true);
        Self {
            size: Some(size as u64),
            cipher: None,
            state: Mutex::new(State { arriving, bytes }),
            more: Condvar::new(),
        }
    }

    /// A file of which nothing is here.
    fn nothing(source: &MediaSource, size: Option<u64>) -> Self {
        let cipher = match source {
            MediaSource::Plain(_) => None,
            MediaSource::Encrypted(file) => Some((**file).clone()),
        };
        Self {
            size,
            state: Mutex::new(State {
                arriving: Arriving::new(cipher.is_some(), size),
                bytes: Vec::new(),
            }),
            cipher,
            more: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells what the core has to know, and who waits for it.
    fn tell(&self, news: impl FnOnce(&mut Arriving)) -> Loading {
        let mut state = self.state();
        news(&mut state.arriving);
        let now = state.arriving.state();
        drop(state);
        self.more.notify_all();
        now
    }

    /// Puts what is new of `piece` behind what is here, and gives it back.
    fn came<'a>(&self, piece: &'a [u8]) -> (&'a [u8], Loading) {
        let mut state = self.state();
        let taken = state.arriving.came(piece.len());
        let new = piece.get(taken.skip..).unwrap_or_default();
        state.bytes.extend_from_slice(new);
        let now = state.arriving.state();
        drop(state);
        self.more.notify_all();
        (new, now)
    }
}

/// The hash of what is here. The SDK compares it at the end of a file it
/// decrypts, so it is given each byte as it comes, and what it decrypts is
/// thrown away.
struct Hash<'a> {
    fed: Fed,
    cipher: AttachmentDecryptor<'a, Fed>,
}

/// Bytes that wait to be read. None are left between two pieces, which reads
/// as the end of the file, so it is only read while some are.
#[derive(Clone, Default)]
struct Fed(Arc<Mutex<Cursor<Vec<u8>>>>);

impl Fed {
    fn waiting(&self) -> MutexGuard<'_, Cursor<Vec<u8>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn waits(&self) -> bool {
        let bytes = self.waiting();
        bytes.position() < bytes.get_ref().len() as u64
    }
}

impl Read for Fed {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        self.waiting().read(into)
    }
}

impl<'a> Hash<'a> {
    fn of(file: &EncryptedFile, reads: &'a mut Fed) -> Option<Self> {
        let fed = reads.clone();
        let cipher = AttachmentDecryptor::new(reads, file.clone().into()).ok()?;
        Some(Self { fed, cipher })
    }

    fn add(&mut self, bytes: &[u8]) {
        *self.fed.waiting() = Cursor::new(bytes.to_vec());
        let mut thrown_away = [0; 16 * 1024];
        while self.fed.waits() {
            // Bytes in memory are always read.
            if self.cipher.read(&mut thrown_away).is_err() {
                return;
            }
        }
    }

    /// Whether all that was added has the hash the event gives.
    fn matches_event(mut self) -> bool {
        !self.fed.waits() && matches!(self.cipher.read(&mut [0; 16]), Ok(0))
    }
}

/// The rest of a file, to be fetched while it plays.
pub(super) struct Rest {
    loader: Loader,
    request: MediaRequestParameters,
    answer: reqwest::Response,
    tries: Tries,
    arrived: Arc<Arrived>,
    /// Closed when nobody plays it any more.
    held: oneshot::Receiver<Infallible>,
}

impl Drop for Rest {
    /// Nothing more comes then, and a player doesn't wait for it. A file that
    /// is whole stays so.
    fn drop(&mut self) {
        self.arrived.tell(Arriving::lost);
    }
}

/// Opens the file `key` names, shown in `room`: gives it as soon as it begins
/// to arrive, with the rest that is still to be fetched, if any is.
pub(super) async fn opened(
    loader: Loader,
    key: super::downloads::FileKey,
    room: RoomKey,
) -> Result<(Streamed, Option<Rest>), NotFetched> {
    let file = loader.keys.sent_file(key).ok_or(NotFetched::Failed)?;
    let request = whole(&file);
    let (streamed, held) = oneshot::channel();
    let here = if file.pending {
        let own = waiting(&loader.client, &request).await;
        Some(own.ok_or(NotFetched::Failed)?)
    } else {
        match kept(&loader.client, &request).await {
            Some(bytes) => Some(bytes),
            None => sent_from_here(&loader.client, &request).await,
        }
    };
    if let Some(bytes) = here {
        let arrived = Arc::new(Arrived::stored(bytes));
        let streamed = Streamed {
            arrived,
            _held: streamed,
        };
        return Ok((streamed, None));
    }
    allowed(&loader.gate, &request.source, room, true).await?;
    if is_place(&request) {
        return Err(NotFetched::Failed);
    }
    if let MediaSource::Encrypted(file) = &request.source {
        // Without a hash or with a cipher of another kind it can't be read.
        Hash::of(file, &mut Fed::default()).ok_or(NotFetched::Failed)?;
    }
    let mut tries = Tries::none();
    let answer = match asked(&loader.client, uri(&request.source)).await {
        Ok(answer) => Some(answer),
        Err(why) => again(&loader.client, uri(&request.source), &mut tries, why, false).await,
    };
    let answer = answer.ok_or(NotFetched::Failed)?;
    let size = answer.content_length().or(file.bytes);
    let arrived = Arc::new(Arrived::nothing(&request.source, size));
    let rest = Rest {
        loader,
        request,
        answer,
        tries,
        arrived: Arc::clone(&arrived),
        held,
    };
    let streamed = Streamed {
        arrived,
        _held: streamed,
    };
    Ok((streamed, Some(rest)))
}

impl Rest {
    /// Fetches it, until it is whole, won't come, or nobody plays it. Says how
    /// that ended.
    pub(super) async fn fetch(mut self) -> &'static str {
        let (_never, unheld) = oneshot::channel();
        let held = std::mem::replace(&mut self.held, unheld);
        let ended = tokio::select! {
            ended = self.fetched() => ended,
            _nobody = held => return "left",
        };
        match ended {
            Loading::Whole => {
                self.kept().await;
                "whole"
            }
            Loading::Altered => {
                let uri = uri(&self.request.source);
                self.loader.keys.note_altered(uri, true);
                "altered"
            }
            Loading::TooLarge => "too_large",
            Loading::Lost | Loading::Coming => "lost",
        }
    }

    async fn fetched(&mut self) -> Loading {
        let mut fed = Fed::default();
        let cipher = self.arrived.cipher.clone();
        let mut hash = cipher.as_ref().and_then(|file| Hash::of(file, &mut fed));
        loop {
            let mut gained = false;
            let trouble = loop {
                // Also of a file its server says is too large, before a byte
                // of it is read.
                let now = self.arrived.state().arriving.state();
                if now != Loading::Coming {
                    return now;
                }
                match tokio::time::timeout(SILENCE, self.answer.chunk()).await {
                    Ok(Ok(Some(piece))) => {
                        let (new, _) = self.arrived.came(&piece);
                        gained |= !new.is_empty();
                        if let Some(hash) = &mut hash {
                            hash.add(new);
                        }
                    }
                    Ok(Ok(None)) => {
                        // A file without a hash has nothing to compare.
                        let same = hash.is_none_or(Hash::matches_event);
                        return self.arrived.tell(|file| file.ended(same));
                    }
                    Ok(Err(_)) | Err(_) => break Trouble::Broke,
                }
            };
            let uri = uri(&self.request.source);
            let next = again(&self.loader.client, uri, &mut self.tries, trouble, gained).await;
            let Some(next) = next else {
                return self.arrived.tell(Arriving::lost);
            };
            self.answer = next;
            self.arrived.tell(Arriving::broke);
        }
    }

    /// Keeps the file in the account's media store, if the core permits it.
    async fn kept(&self) {
        let acct = self.loader.gate.acct();
        let (facts, bytes) = {
            let state = self.arrived.state();
            if state.bytes.len() > MOST_KEPT {
                return;
            }
            let facts = state
                .arriving
                .facts(super::received::core_acct(acct), number(&self.request));
            (facts, state.bytes.clone())
        };
        let bytes = match &self.arrived.cipher {
            Some(file) => plain(file, 0, &bytes),
            None => Some(bytes),
        };
        if let Some(bytes) = bytes {
            let body = Body::streamed(facts, &self.request, Arc::new(bytes));
            keep(&self.loader.client, &body).await;
        }
    }
}

/// Asks for the file of `uri` again after `why`, as often as the core says.
async fn again(
    client: &Client,
    uri: &MxcUri,
    tries: &mut Tries,
    mut why: Trouble,
    mut gained: bool,
) -> Option<reqwest::Response> {
    loop {
        match tries.after(why, gained) {
            Then::Wait { ms } => tokio::time::sleep(Duration::from_millis(ms)).await,
            Then::Refresh => client.refresh_access_token().await.ok()?,
            Then::GiveUp => return None,
        }
        match asked(client, uri).await {
            Ok(answer) => return Some(answer),
            Err(next) => (why, gained) = (next, false),
        }
    }
}

/// Asks the homeserver for the whole file of `uri`, by the request the SDK
/// sends, and gives the answer once it begins.
#[expect(
    clippy::disallowed_methods,
    reason = "the account's own client, which kyubi-net made, for the one request whose answer is read in pieces"
)]
async fn asked(client: &Client, uri: &MxcUri) -> Result<reqwest::Response, Trouble> {
    let versions = client
        .supported_versions()
        .await
        .map_err(|_error| Trouble::Broke)?;
    if !get_content::v1::Request::PATH_BUILDER.is_supported(&versions) {
        return Err(Trouble::Refused);
    }
    let token = client.access_token().ok_or(Trouble::Refused)?;
    let request = get_content::v1::Request::from_uri(uri)
        .map_err(|_error| Trouble::Refused)?
        .try_into_http_request::<Vec<u8>>(
            client.homeserver().as_str(),
            SendAccessToken::IfRequired(&token),
            Cow::Owned(versions),
        )
        .map_err(|_error| Trouble::Refused)?;
    let request = reqwest::Request::try_from(request).map_err(|_error| Trouble::Refused)?;
    let answer = client.http_client().raw().execute(request);
    let answer = tokio::time::timeout(FIRST_TIMEOUT, answer)
        .await
        .map_err(|_elapsed| Trouble::Broke)?
        .map_err(|_error| Trouble::Broke)?;
    let wait_ms = answer
        .headers()
        .get(RETRY_AFTER)
        .and_then(|seconds| seconds.to_str().ok()?.trim().parse::<u64>().ok())
        .map(|seconds| seconds.saturating_mul(1000));
    judged(answer.status().as_u16(), wait_ms).map_or(Ok(answer), Err)
}
