// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The network-leak harness's tripwire resolver
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#11-the-network-leak-harness)),
//! compiled only with the `leak-harness` feature, which only the harness's
//! probe binary in `kyubi-e2e` enables. Release builds never contain it:
//! fail-closed rule 1 adds nothing else to a Tor client, and §10 gives
//! kyubi no test hooks in release builds.
//!
//! With the feature on, every Tor client gets this resolver. A Tor client
//! sends names to the proxy (`socks5h`) and reaches the proxy by an IP
//! literal, so reqwest never calls it; a call is a local name resolution, a
//! leak. The resolver records the trip, where the probe reads it with
//! [`tripped`], and then panics, so the request also fails loudly.

use std::sync::atomic::{AtomicUsize, Ordering};

use reqwest::dns::{Name, Resolve, Resolving};

static TRIPS: AtomicUsize = AtomicUsize::new(0);

/// How many times a Tor client asked to resolve a name locally in this
/// process. The harness asserts zero.
#[must_use]
pub fn tripped() -> usize {
    TRIPS.load(Ordering::SeqCst)
}

/// The resolver installed on Tor clients under the `leak-harness` feature.
#[derive(Debug)]
pub(crate) struct Tripwire;

impl Resolve for Tripwire {
    #[expect(
        clippy::panic,
        reason = "the harness's tripwire: a local resolution on a Tor client must fail loudly"
    )]
    fn resolve(&self, _name: Name) -> Resolving {
        TRIPS.fetch_add(1, Ordering::SeqCst);
        panic!("leak harness: a Tor client resolved a name locally");
    }
}
