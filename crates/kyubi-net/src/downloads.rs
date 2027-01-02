// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading a file from the account's homeserver in pieces, so that a file
//! with no end, or one larger than what it stands for may be, is given up on
//! while it comes (D1101).
//!
//! The caller says after each piece whether to go on, by the count of bytes
//! read; nothing here knows a limit. The errors name no address: reqwest's
//! own carry the URL, so they are not kept.

use std::fmt;

/// A handle on an account's HTTP client that reads files in pieces. Made by
/// [`super::HttpClient::downloads`] alone.
#[derive(Clone)]
pub struct Downloads {
    pub(crate) inner: reqwest::Client,
}

impl fmt::Debug for Downloads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Downloads").finish_non_exhaustive()
    }
}

/// The User-Agent of a request to a server that is no homeserver: what every
/// browser's begins with, and nothing after it.
const NAMES_NOTHING: &str = "Mozilla/5.0";

/// Why a file was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DownloadError {
    /// The caller did not go on: the file is too long.
    #[error("the file is longer than allowed")]
    TooLong,
    /// The server answered with this status instead of the file.
    #[error("the server answered with status {0}")]
    Status(u16),
    /// Nothing answered where the client connects to: for a client with a
    /// proxy, the proxy itself or what it was asked to reach.
    #[error("no connection was made")]
    NotReached,
    /// The request failed, or the connection ended within the file.
    #[error("the file could not be read")]
    Failed,
}

impl Downloads {
    /// Reads the file at `url` with the access token `token`, for as long as
    /// `goes_on` agrees: it is asked with the length the server names, if it
    /// names one, and with the count of bytes read after each piece. No
    /// timeout is set here.
    ///
    /// # Errors
    ///
    /// [`DownloadError`], which names no address.
    pub async fn read(
        &self,
        url: &str,
        token: &str,
        goes_on: impl Fn(u64) -> bool,
    ) -> Result<Vec<u8>, DownloadError> {
        Self::receive(self.inner.get(url).bearer_auth(token), goes_on)
            .await
            .map_err(|error| match error {
                DownloadError::NotReached => DownloadError::Failed,
                error => error,
            })
    }

    /// Reads the file at `url`, which asks for no token and is not of a
    /// homeserver, as [`Self::read`] does. The request says nothing of what
    /// asks: the User-Agent a homeserver sees would name a Matrix client.
    ///
    /// # Errors
    ///
    /// [`DownloadError`], which names no address.
    pub async fn read_public(
        &self,
        url: &str,
        goes_on: impl Fn(u64) -> bool,
    ) -> Result<Vec<u8>, DownloadError> {
        let request = self.inner.get(url);
        let request = request.header(reqwest::header::USER_AGENT, NAMES_NOTHING);
        Self::receive(request, goes_on).await
    }

    async fn receive(
        request: reqwest::RequestBuilder,
        goes_on: impl Fn(u64) -> bool,
    ) -> Result<Vec<u8>, DownloadError> {
        let mut answer = request.send().await.map_err(|names_the_url| {
            if names_the_url.is_connect() {
                DownloadError::NotReached
            } else {
                DownloadError::Failed
            }
        })?;
        if !answer.status().is_success() {
            return Err(DownloadError::Status(answer.status().as_u16()));
        }
        if answer.content_length().is_some_and(|named| !goes_on(named)) {
            return Err(DownloadError::TooLong);
        }
        let mut file = Vec::new();
        while let Some(piece) = answer
            .chunk()
            .await
            .map_err(|_names_the_url| DownloadError::Failed)?
        {
            let read = file.len().saturating_add(piece.len());
            if !goes_on(u64::try_from(read).unwrap_or(u64::MAX)) {
                return Err(DownloadError::TooLong);
            }
            file.extend_from_slice(&piece);
        }
        Ok(file)
    }
}
