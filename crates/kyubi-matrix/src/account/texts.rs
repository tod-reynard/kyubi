// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The text files in messages (D570;
//! [privacy-and-security.md, Matrix leak controls](../../../../docs/privacy-and-security.md#matrix-leak-controls);
//! egress inventory row 3): the first lines of one for its card in the
//! timeline, and the whole of one for the media viewer.
//!
//! The UI names a file by its [`FileKey`] and the room it is shown in. The
//! core decides whether it is looked at and how large it may be
//! (`kyubi_core::text_file::text_fetch`), and `media_loads` whether it may be
//! fetched: for the timeline as for an image's preview nobody clicked, and
//! for the viewer as for one the user did. The file comes through the
//! account's own `Client`, from the authenticated endpoints alone, decrypted
//! and checked against its hash where it is encrypted, and is kept in the
//! account's own media store once it proved to be text. The account's own
//! file that is still being sent is read from the store the SDK put it in.
//!
//! The UI gets a text whose characters the core has checked, never the bytes
//! of a server or a sender. Every ask is answered. No `mxc://` URI, file key
//! or file name crosses to the UI from here or goes into a log.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kyubi_core::text_file::{
    SentText, TextCode, TextFetch, reads_as_text, text_card, text_code, text_fetch, text_kept,
    text_rows,
};
use kyubi_core::timing::delay_in;
use matrix_sdk::Client;
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::task::JoinSet;
use tracing::Instrument as _;

use super::actor::{AccountEvent, Busy};
use super::downloads::{self, FileKey, NotFetched, SentFile, run_until_unheard, whole};
use super::media_rules::MediaGate;
use super::previews::{len, locked};
use super::received::{Body, keep, kept, waiting};
use super::room_settings::RoomSettingsLookups;
use super::rows::{Keys, RoomKey};
use crate::key_pool::Seat;
use crate::log_events;
use crate::storage::AcctId;
use crate::storage::keys::random_seed;

/// How many files one account fetches for the timeline at a time.
const AT_A_TIME: usize = 4;
/// How long the request for one card may take, the SDK's retries included,
/// as long as an image preview's.
const TIMEOUT: Duration = Duration::from_secs(60);
/// The longest a request nobody clicked for waits before it takes a slot, in
/// milliseconds, as an image preview's does (D11).
const SPREAD_MS: u32 = 1000;

/// One file whose card the UI draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextWant {
    /// The file.
    pub file: FileKey,
    /// The room it is shown in.
    pub room: RoomKey,
}

/// The beginning of a text, for its card.
#[derive(Clone, PartialEq, Eq)]
pub struct TextHead {
    /// Its first lines, each no longer than a card needs, with a `\n`
    /// between two.
    pub lines: Arc<str>,
    /// How many lines follow them.
    pub left: usize,
}

impl std::fmt::Debug for TextHead {
    /// Without the text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextHead").finish_non_exhaustive()
    }
}

/// The whole of a text, for the viewer.
#[derive(Clone, PartialEq, Eq)]
pub struct WholeText(pub Arc<str>);

impl std::fmt::Debug for WholeText {
    /// Without the text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WholeText").finish_non_exhaustive()
    }
}

/// Why there is no text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoText {
    /// It does not load by itself: it is too large for that, or its size is
    /// not known.
    #[error("the file loads when it is opened")]
    NotLoaded,
    /// The room's media settings hold it back.
    #[error("the settings hold the file back")]
    Held,
    /// It is larger than any text the viewer shows.
    #[error("the file is too large to show")]
    TooLarge,
    /// It is no text.
    #[error("the file is no text")]
    NotText,
    /// It could not be fetched.
    #[error("the file could not be fetched")]
    Failed,
}

/// The outcome an answer is logged as.
const fn outcome<T>(answer: &Result<T, NoText>) -> &'static str {
    match answer {
        Ok(_) => "loaded",
        Err(NoText::NotLoaded) => "not_loaded",
        Err(NoText::Held) => "held",
        Err(NoText::TooLarge) => "too_large",
        Err(NoText::NotText) => "not_text",
        Err(NoText::Failed) => "failed",
    }
}

impl From<NotFetched> for NoText {
    fn from(why: NotFetched) -> Self {
        match why {
            NotFetched::Held => Self::Held,
            NotFetched::Failed | NotFetched::Altered => Self::Failed,
        }
    }
}

/// The account's loads of text files. They end when this is stopped or
/// dropped: none outlives the actor.
pub struct Texts {
    loader: Loader,
    tasks: JoinSet<()>,
}

impl Texts {
    /// The loads of the account `acct`, whose client is `client`, with its
    /// room-scope settings route.
    #[must_use]
    pub fn new(
        client: Client,
        acct: AcctId,
        keys: Keys,
        events: mpsc::UnboundedSender<AccountEvent>,
        busy: Busy,
        settings: Option<RoomSettingsLookups>,
    ) -> Self {
        Self {
            loader: Loader {
                gate: MediaGate::new(client.clone(), acct, keys.clone(), settings),
                client,
                keys,
                events,
                busy,
                slots: Arc::new(Semaphore::new(AT_A_TIME)),
                learnt: Arc::default(),
                loading: Arc::default(),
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

    /// Starts loading the beginnings of `wants`, each answered with
    /// [`AccountEvent::TextPreview`].
    pub fn load(&mut self, wants: Vec<TextWant>) {
        while self.tasks.try_join_next().is_some() {}
        for want in wants {
            // The UI asks again for what is not answered when the account
            // syncs again: the first ask's answer serves both.
            if !locked(&self.loader.loading).insert(want) {
                continue;
            }
            let loader = self.loader.clone();
            self.tasks.spawn(
                async move {
                    let on_its_way = OnItsWay {
                        loading: Arc::clone(&loader.loading),
                        of: want,
                    };
                    let answer = loader.head(want).await;
                    // Before the answer goes out, so that who asks again on
                    // reading it is not taken for the ask it answers.
                    drop(on_its_way);
                    tracing::debug!(name: log_events::ACCOUNT_TEXT_PREVIEW, outcome = outcome(&answer));
                    let _gone = loader.events.send(AccountEvent::TextPreview {
                        file: want.file,
                        room: want.room,
                        answer,
                    });
                }
                .instrument(tracing::Span::current()),
            );
        }
    }

    /// Fetches the whole of `file`, shown in `room`, for the media viewer,
    /// and answers `done`.
    pub fn view(
        &mut self,
        file: FileKey,
        room: RoomKey,
        done: oneshot::Sender<Result<WholeText, NoText>>,
    ) {
        let loader = self.loader.clone();
        let busy = loader.busy.raise();
        run_until_unheard(&mut self.tasks, busy, done, async move {
            let answer = loader.text(file, room, true).await.map(WholeText);
            tracing::debug!(name: log_events::ACCOUNT_FILE_VIEWED, outcome = outcome(&answer));
            answer
        });
    }

    /// Ends every load, and returns once none holds the client any more.
    pub async fn stop(&mut self) {
        self.tasks.shutdown().await;
    }
}

/// A card's text on its way, until this is dropped: also when the load is
/// ended before it answers.
struct OnItsWay {
    loading: Arc<Mutex<HashSet<TextWant>>>,
    of: TextWant,
}

impl Drop for OnItsWay {
    fn drop(&mut self) {
        locked(&self.loading).remove(&self.of);
    }
}

/// What reading a file taught that its event does not say, so that none is
/// fetched again only to be refused again.
#[derive(Clone, Copy)]
struct Learnt {
    /// Its true size.
    size: u64,
    /// Whether its bytes were read and are no text.
    refused: bool,
}

/// What one load needs.
#[derive(Clone)]
struct Loader {
    client: Client,
    keys: Keys,
    events: mpsc::UnboundedSender<AccountEvent>,
    busy: Busy,
    gate: MediaGate,
    slots: Arc<Semaphore>,
    learnt: Arc<Mutex<HashMap<FileKey, Learnt>>>,
    /// The cards' texts on their way.
    loading: Arc<Mutex<HashSet<TextWant>>>,
}

impl Loader {
    /// The beginning of a file, for its card.
    async fn head(&self, want: TextWant) -> Result<TextHead, NoText> {
        let text = self.text(want.file, want.room, false).await?;
        tokio::task::spawn_blocking(move || head_of(&text))
            .await
            .map_err(|_ended| NoText::Failed)
    }

    /// The text of a file, for the viewer where the user `opened` it, and
    /// else for its card.
    async fn text(&self, key: FileKey, room: RoomKey, opened: bool) -> Result<Arc<str>, NoText> {
        let file = self.keys.sent_file(key).ok_or(NoText::Failed)?;
        let limits = self.gate.limits(room).await.ok_or(NoText::Failed)?;
        let learnt = locked(&self.learnt).get(&key).copied();
        let request = whole(&file);
        let claimed = self.keys.claims_text(key);
        let (bytes, fetched) = match text_fetch(&facts(&file, claimed, learnt, opened), &limits) {
            TextFetch::NotText => return Err(NoText::NotText),
            TextFetch::TooLarge => return Err(NoText::TooLarge),
            TextFetch::NotLoaded => return Err(NoText::NotLoaded),
            TextFetch::Stored => {
                let bytes = waiting(&self.client, &request).await;
                (bytes.ok_or(NoText::Failed)?, false)
            }
            TextFetch::Fetch if opened => match kept(&self.client, &request).await {
                Some(bytes) => (bytes, false),
                None => (self.fetched(&file, room, true).await?, true),
            },
            TextFetch::Fetch => self.unasked(&file, room).await?,
        };
        // The request may have waited long for its turn.
        let limits = self.gate.limits(room).await.ok_or(NoText::Failed)?;
        let size = len(&bytes);
        let learn = |refused| {
            locked(&self.learnt).insert(key, Learnt { size, refused });
        };
        if !text_kept(size, opened, &limits) {
            learn(false);
            return Err(if text_kept(size, true, &limits) {
                NoText::NotLoaded
            } else {
                NoText::TooLarge
            });
        }
        let bytes = Arc::new(bytes);
        let read = Arc::clone(&bytes);
        let text = tokio::task::spawn_blocking(move || read_text(&read))
            .await
            .map_err(|_ended| NoText::Failed)?;
        learn(text.is_none());
        let text = text.ok_or(NoText::NotText)?;
        if fetched {
            let body = Body::fetched(self.gate.acct(), &request, bytes);
            keep(&self.client, &body).await;
        }
        Ok(text)
    }

    /// The bytes of a file nobody clicked, for its card, and whether they
    /// were fetched now. The request waits first, as an image preview's does.
    async fn unasked(&self, file: &SentFile, room: RoomKey) -> Result<(Vec<u8>, bool), NotFetched> {
        let request = whole(file);
        // What the room's settings hold back is not shown from the store
        // either.
        downloads::allowed(&self.gate, &file.source, room, false).await?;
        if let Some(bytes) = kept(&self.client, &request).await {
            return Ok((bytes, false));
        }
        let wait = random_seed().map_or(SPREAD_MS, |seed| delay_in(seed, 0, SPREAD_MS));
        tokio::time::sleep(Duration::from_millis(wait.into())).await;
        let _slot = self
            .slots
            .acquire()
            .await
            .map_err(|_closed| NotFetched::Failed)?;
        // The same file shown in another room may have come meanwhile.
        if let Some(bytes) = kept(&self.client, &request).await {
            return Ok((bytes, false));
        }
        // This reads the settings again, after the wait.
        let bytes = self.fetched(file, room, false).await?;
        Ok((bytes, true))
    }

    /// The bytes of a file from the homeserver.
    async fn fetched(
        &self,
        file: &SentFile,
        room: RoomKey,
        opened: bool,
    ) -> Result<Vec<u8>, NotFetched> {
        let timeout = if opened { downloads::TIMEOUT } else { TIMEOUT };
        downloads::fetched(
            &self.client,
            &self.gate,
            &whole(file),
            room,
            opened,
            timeout,
        )
        .await
    }
}

/// The core's form of what is known of a file.
fn facts(file: &SentFile, claimed: bool, learnt: Option<Learnt>, opened: bool) -> SentText {
    SentText {
        claimed,
        refused: learnt.is_some_and(|learnt| learnt.refused),
        pending: file.pending,
        size: learnt.map(|learnt| learnt.size).or(file.bytes),
        opened,
    }
}

/// The text `bytes` are, or `None` where they are none.
fn read_text(bytes: &[u8]) -> Option<Arc<str>> {
    let (code, mark) = text_code(bytes);
    let rest = bytes.get(mark..)?;
    let text = match code {
        TextCode::Utf8 => std::str::from_utf8(rest).ok()?.to_owned(),
        TextCode::Utf16Le => utf16(rest, u16::from_le_bytes)?,
        TextCode::Utf16Be => utf16(rest, u16::from_be_bytes)?,
    };
    let characters: Vec<char> = text.chars().collect();
    reads_as_text(&characters).then(|| Arc::from(text))
}

/// The text of UTF-16's units, or `None` where they are not whole.
fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    let (units, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    char::decode_utf16(units.iter().map(|pair| unit(*pair)))
        .collect::<Result<String, _>>()
        .ok()
}

/// The beginning of `text` for its card.
fn head_of(text: &str) -> TextHead {
    let characters: Vec<char> = text.chars().collect();
    let card = text_card(&characters);
    let last = text_rows(&characters, usize::MAX)
        .last()
        .map_or(0, |row| row.line);
    let left = last.saturating_sub(card.last().map_or(0, |row| row.line));
    let mut lines = String::new();
    for (place, row) in card.iter().enumerate() {
        if place > 0 {
            lines.push('\n');
        }
        lines.extend(characters.get(row.from..row.to).unwrap_or_default());
    }
    TextHead {
        lines: Arc::from(lines),
        left,
    }
}
