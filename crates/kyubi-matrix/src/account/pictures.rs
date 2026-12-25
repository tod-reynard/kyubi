// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The one way from a received file to a picture: through the decoding
//! process (D841, [D850](../../../../docs/architecture.md#decision-records)).
//! Avatars, previews and the viewer's images all come through here, and
//! nothing else in this crate decodes what somebody sent.

use std::sync::Arc;

use image::RgbaImage;
use kyubi_core::decoding::MOST_IN_HAND;
use kyubi_decoder::{Decoder, Kind, NotDecoded};
use tokio::sync::Semaphore;

/// As many files as the decoder takes at once, over all accounts. Further
/// ones wait here instead of each holding a blocking thread.
static AT_ONCE: Semaphore = Semaphore::const_new(MOST_IN_HAND as usize);

/// The picture in `bytes`, no larger than `kind` allows at `side`.
pub(super) async fn picture(
    decoder: &Decoder,
    kind: Kind,
    side: u32,
    bytes: Arc<Vec<u8>>,
) -> Result<RgbaImage, NotDecoded> {
    let Ok(turn) = AT_ONCE.acquire().await else {
        return Err(NotDecoded::Unavailable);
    };
    let decoder = decoder.clone();
    // The turn is the blocking work's: it goes on when this load is ended.
    tokio::task::spawn_blocking(move || {
        let _turn = turn;
        decoder.picture(kind, side, &bytes)
    })
    .await
    .unwrap_or(Err(NotDecoded::Unavailable))
}
