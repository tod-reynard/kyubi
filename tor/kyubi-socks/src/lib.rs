// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The verified SOCKS5 subset parser and credential-to-slot map of the Tor
//! helper, proved with Verus against the properties in
//! [verification.md, 7](../../docs/verification.md#7-kyubi-socks). It depends on
//! `vstd` alone and does no I/O.
//!
//! The helper's bridge drives it like this, once per accepted connection:
//!
//! 1. make a [`handshake::Handshake`];
//! 2. read exactly [`handshake::Handshake::need`] bytes from the peer;
//! 3. pass them to [`handshake::Handshake::feed`] with the helper's one
//!    [`creds::CredentialMap`], and do what the returned
//!    [`handshake::Step`] says: read on, write a reply and read on, write a
//!    reply and close, or open the stream the [`handshake::Authorized`]
//!    names;
//! 4. after opening the stream, or failing to, write
//!    [`handshake::connect_reply`]'s bytes.
//!
//! The map is built with [`creds::CredentialMap::new`] and kept current with
//! [`creds::CredentialMap::insert`] and [`creds::CredentialMap::remove`] as
//! the supervisor adds and removes clients.
//!
//! The modules: [`host`] is a request's destination, [`creds`] the map and
//! the destination pin, [`handshake`] the parser. The `fmt` module holds the
//! `Debug` and `Display` impls, outside `verus!`; they print no credential
//! and no host.
#![forbid(unsafe_code)]
#![warn(missing_docs, clippy::missing_errors_doc)]

use vstd::prelude::*;

mod fmt;

verus! {

// Trusted models of the environment live here, and nowhere else in the crate
// (docs/verification.md, One trusted module per verified crate).
#[verus::trusted]
mod trusted;

pub mod creds;

pub mod handshake;

pub mod host;

} // verus!
