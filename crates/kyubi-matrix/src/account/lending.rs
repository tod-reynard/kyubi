// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A file that another account of the profile has downloaded already is not
//! downloaded again, where the profile's `privacy.media.share_downloads` says
//! so (D1205). Off by default: a homeserver whose user never fetches a picture
//! that was sent to them can tell that they have it from elsewhere.
//!
//! The account that asks has been allowed the request by every other rule
//! before, and goes on with the file as if its homeserver had sent it. Which
//! accounts may be asked is the core's answer, that of the key pool (D46):
//! those of the same profile that run. Each looks in its own media store, in
//! its own runtime, and sends nothing. Only encrypted files are lent
//! ([`received::lent`] says why).

use std::time::Duration;

use matrix_sdk::Client;
use matrix_sdk::media::MediaRequestParameters;
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

use super::received;
use crate::key_pool::Seat;

/// Whether the profile's accounts share what they downloaded.
pub(super) const SHARE: &str = "privacy.media.share_downloads";
/// How long the accounts may take to look, all together. Then the homeserver
/// is asked.
const WAIT: Duration = Duration::from_secs(2);

/// One account's question to another for a file.
pub(crate) struct FileAsk {
    request: MediaRequestParameters,
    reply: oneshot::Sender<Option<Vec<u8>>>,
}

/// The way to an account that may be asked.
pub(crate) type FileRoute = mpsc::UnboundedSender<FileAsk>;

/// Answers the other accounts from the media store of `client`, the lender's.
pub(crate) async fn lender(client: Client, mut asks: mpsc::UnboundedReceiver<FileAsk>) {
    while let Some(FileAsk { request, reply }) = asks.recv().await {
        // Nobody waits for it any more.
        if reply.is_closed() {
            continue;
        }
        let _answered = reply.send(received::lent(&client, &request).await);
    }
}

/// What asking the other accounts for a file came to.
pub(super) enum Loan {
    /// One of them has it.
    File(Vec<u8>),
    /// None has it, or nobody was to be asked: the homeserver is next.
    Nobody,
    /// None has it, and while they looked the rules changed: now nothing may
    /// load the file.
    Held,
}

/// The file `request` names, from the first account beside `seat`'s that has
/// it. Only for an account whose profile shares them ([`shares`]). Who is
/// next is asked anew each time, since an account may stop meanwhile.
pub(super) async fn borrowed(seat: &Seat, request: &MediaRequestParameters) -> Option<Vec<u8>> {
    let until = tokio::time::Instant::now() + WAIT;
    let mut asked = Vec::new();
    while let Some((acct, lender)) = seat.lender(&asked) {
        asked.push(acct);
        let (reply, answer) = oneshot::channel();
        let request = request.clone();
        if lender.send(FileAsk { request, reply }).is_err() {
            continue;
        }
        match tokio::time::timeout_at(until, answer).await {
            Ok(Ok(Some(bytes))) => return Some(bytes),
            Ok(Ok(None) | Err(_)) => {}
            Err(_) => return None,
        }
    }
    None
}

/// What a lookup of [`SHARE`] says. What gives no answer shares nothing.
pub(super) fn shares(values: Option<Vec<Option<Value>>>) -> bool {
    let value = values.and_then(|values| values.into_iter().next().flatten());
    value.and_then(|value| value.as_bool()).unwrap_or(false)
}

#[cfg(test)]
#[path = "lending_tests.rs"]
mod lending_tests;
