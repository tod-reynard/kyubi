// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one way from a received file to a picture: through the decoding
//! process (D841, [D850](../../../../docs/architecture.md#decision-records)).
//! Avatars, previews and the viewer's images all come through here, and
//! nothing else in this crate decodes what somebody sent.

use std::sync::{Arc, LazyLock, Mutex};

use image::RgbaImage;
use kyubi_core::decoding::of_one_account;
use kyubi_core::media_limits::MediaLimits;
use kyubi_decoder::film::Opening;
use kyubi_decoder::{Decoded, Decoder, Drawing, Kind, NotDecoded, Palette};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::drawings::{DrawnAs, DrawnFor};
use super::previews::locked;

/// As many files as the decoder takes at once, over all accounts. Further
/// ones wait here instead of each holding a blocking thread.
static AT_ONCE: LazyLock<Places> = LazyLock::new(Places::default);

/// Places for files. How many there are follows a setting, and may change
/// while some are taken (D1201).
#[derive(Debug)]
struct Places {
    free: Arc<Semaphore>,
    /// How many there are, free and taken.
    there: Mutex<u32>,
}

impl Default for Places {
    fn default() -> Self {
        Self {
            free: Arc::new(Semaphore::new(0)),
            there: Mutex::new(0),
        }
    }
}

impl Places {
    /// One of the places, of which there are `most` at the time.
    async fn take(&self, most: impl Fn() -> u32) -> Option<OwnedSemaphorePermit> {
        loop {
            {
                let mut there = locked(&self.there);
                let more = most().saturating_sub(*there);
                self.free.add_permits(more as usize);
                *there += more;
            }
            let place = Arc::clone(&self.free).acquire_owned().await.ok()?;
            let mut there = locked(&self.there);
            if *there <= most() {
                return Some(place);
            }
            // There are fewer by now, and this is one of those that go.
            *there -= 1;
            place.forget();
        }
    }
}

/// One account's way to the decoder. Clones share its places.
#[derive(Clone, Debug)]
pub struct Pictures {
    decoder: Decoder,
    /// How many of the places it may have ([`of_one_account`]), so that files
    /// that keep their processes for long leave the other accounts one.
    own: Arc<Places>,
    /// See [`Pictures::turn_to_send`].
    sending: Arc<Semaphore>,
}

/// Where an SVG is read from.
pub(super) enum Svg {
    /// A file.
    File(Arc<Vec<u8>>),
    /// The text of a code block.
    Code(Arc<str>),
}

impl Svg {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::File(bytes) => bytes,
            Self::Code(text) => text.as_bytes(),
        }
    }
}

impl Pictures {
    /// The pictures of one account, decoded by `decoder`.
    #[must_use]
    pub fn new(decoder: Decoder) -> Self {
        Self {
            decoder,
            own: Arc::default(),
            sending: Arc::new(Semaphore::new(1)),
        }
    }

    /// The account's turn to make a file ready to send, or none once nobody
    /// waits any more. A decoded picture can take 256 MiB, so an account has
    /// one of them, from before it is decoded until it is written anew, and
    /// waits for no other account's.
    pub(super) async fn turn_to_send(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.sending).acquire_owned().await.ok()
    }

    /// The picture in `bytes`, no larger than `kind` allows at `side`. The
    /// wait may be another account's doing, so a caller holds nothing
    /// meanwhile that its own requests wait for (D134).
    pub(super) async fn picture(
        &self,
        kind: Kind,
        side: u32,
        bytes: Arc<Vec<u8>>,
    ) -> Result<Decoded, NotDecoded> {
        self.in_turn(move |decoder| decoder.picture(kind, side, &bytes))
            .await
    }

    /// The file in `bytes` opened as one that plays. That waits as a picture
    /// does; what plays then takes no place among them (D752).
    pub(super) async fn film(&self, bytes: Arc<Vec<u8>>) -> Result<Opening, NotDecoded> {
        self.in_turn(move |decoder| decoder.film(&bytes)).await
    }

    /// `svg` drawn in the colours of `palette` for what it is
    /// `wanted` for (D931 to D933), within `limits`: the part that is shown
    /// there, and how. It waits as [`Self::picture`] does.
    pub(super) async fn drawing(
        &self,
        wanted: DrawnFor,
        palette: Palette,
        svg: Svg,
        limits: MediaLimits,
    ) -> Result<(RgbaImage, DrawnAs), NotDecoded> {
        self.in_turn(move |decoder| {
            decoder
                .drawing(wanted.side(), palette, &limits, svg.bytes())
                .map(|drawing| wanted.shown(drawing, palette))
        })
        .await
    }

    /// The SVG in `bytes`, which the user sends, drawn whole at `side` pixels
    /// and as on paper (D1375), within `limits`. It waits as
    /// [`Self::picture`] does.
    pub(super) async fn own_drawing(
        &self,
        side: u32,
        bytes: Arc<Vec<u8>>,
        limits: MediaLimits,
    ) -> Result<Drawing, NotDecoded> {
        self.in_turn(move |decoder| decoder.drawing(side, Palette::PAPER, &limits, &bytes))
            .await
    }

    /// What `work` gives, once the account and kyubi have a place for it.
    async fn in_turn<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Decoder) -> Result<T, NotDecoded> + Send + 'static,
    ) -> Result<T, NotDecoded> {
        let at_once = || self.decoder.at_once();
        let own = self.own.take(|| of_one_account(at_once())).await;
        let (Some(own), Some(turn)) = (own, AT_ONCE.take(at_once).await) else {
            return Err(NotDecoded::Unavailable);
        };
        let decoder = self.decoder.clone();
        // The turns are the blocking work's: it goes on when this load is
        // ended.
        tokio::task::spawn_blocking(move || {
            let _turns = (own, turn);
            work(&decoder)
        })
        .await
        .unwrap_or(Err(NotDecoded::Unavailable))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::{Decoder, Kind, NotDecoded, Pictures, Places, of_one_account};

    /// An account that waits for its own pictures keeps no other waiting
    /// (B865).
    #[tokio::test]
    async fn each_account_has_places_of_its_own() {
        let (busy, other) = (
            Pictures::new(Decoder::default()),
            Pictures::new(Decoder::default()),
        );
        let places = || of_one_account(busy.decoder.at_once());
        let mut all = Vec::new();
        for _ in 0..places() {
            all.push(busy.own.take(places).await.expect("it is open"));
        }
        let ask = async |pictures: Pictures| {
            let asked = pictures.picture(Kind::Avatar, 96, Arc::default());
            tokio::time::timeout(Duration::from_millis(200), asked).await
        };
        // Without a program the answer is that there is none.
        assert_eq!(ask(other).await, Ok(Err(NotDecoded::Unavailable)));
        assert!(ask(busy.clone()).await.is_err(), "its own places are taken");
    }

    /// What one account sends, whose picture waits for a process, stops no
    /// other's.
    #[tokio::test]
    async fn each_account_makes_its_own_files_ready() {
        let (busy, other) = (
            Pictures::new(Decoder::default()),
            Pictures::new(Decoder::default()),
        );
        let _turn = busy.turn_to_send().await.expect("it is open");
        let soon = Duration::from_millis(200);
        let turn = tokio::time::timeout(soon, other.turn_to_send()).await;
        assert!(turn.is_ok_and(|turn| turn.is_some()));
        let again = tokio::time::timeout(soon, busy.turn_to_send()).await;
        assert!(again.is_err(), "it has one turn");
    }

    /// More places are there at once, and fewer as soon as those taken are
    /// given back, also to one who waited before (D1201).
    #[tokio::test]
    async fn the_number_of_places_follows_its_setting() {
        let places = Places::default();
        let soon = async |most: u32| {
            let taken = places.take(|| most);
            tokio::time::timeout(Duration::from_millis(50), taken).await
        };
        let first = soon(1).await.expect("there is one");
        assert!(soon(1).await.is_err(), "there is no second");
        let second = soon(3).await.expect("there are three now");
        let third = soon(3).await.expect("there are three now");
        assert!(soon(3).await.is_err(), "there is no fourth");

        drop((first, second));
        assert!(soon(1).await.is_err(), "the one there is, is taken");
        drop(third);
        let only = soon(1).await.expect("there is one again");
        assert!(soon(1).await.is_err(), "and no second");
        drop(only);
    }
}
