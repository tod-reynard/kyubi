// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The ICE servers a calls module keeps: which of the URIs a homeserver or
//! an SFU names reach libwebrtc.
//!
//! Component 13 of [verification.md](../../../../docs/verification.md), "ICE
//! servers", property EG-22. A call's ICE is relay-only, and the relay is
//! reached over TLS or TCP alone
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#calls),
//! requirement 3): kyubi supplies the ICE server list itself, keeping only
//! `turns:` URIs and `turn:` URIs with `transport=tcp` from
//! `/voip/turnServer` or the SFU. The shell splits each URI into its scheme
//! and the value of its `transport` parameter (EX-5), asks [`ice_kept`] and
//! hands libwebrtc the URIs at the places it names, in their order.
//!
//! No calls module exists, so nothing calls this yet. Schemes and transports
//! are compared as UTF-8 bytes, ASCII case-insensitively, as the grammar of
//! RFC 7065 reads them.
use crate::network::eq_folded;
#[cfg(verus_only)]
use crate::network::same_folded;
use vstd::prelude::*;

verus! {

/// The bytes of `turn`.
pub closed spec fn turn() -> Seq<u8> {
    seq![0x74u8, 0x75u8, 0x72u8, 0x6eu8]
}

/// The bytes of `turns`.
pub closed spec fn turns() -> Seq<u8> {
    seq![0x74u8, 0x75u8, 0x72u8, 0x6eu8, 0x73u8]
}

/// The bytes of `tcp`.
pub closed spec fn tcp() -> Seq<u8> {
    seq![0x74u8, 0x63u8, 0x70u8]
}

/// EG-22. Whether an ICE server URI is kept. A `turns` URI is kept when it
/// names no transport, which for `turns` means TLS over TCP, or names `tcp`.
/// A `turn` URI is kept only when it names `tcp`: without a transport it
/// means UDP. Every other URI is dropped: `stun` and `stuns`, which no
/// relay-only call needs, a `transport=udp`, an unknown transport and an
/// unknown scheme.
pub closed spec fn spec_ice_keeps(uri: IceUri<'_>) -> bool {
    if same_folded(uri.scheme@, turns()) {
        match uri.transport {
            Some(transport) => same_folded(transport@, tcp()),
            None => true,
        }
    } else if same_folded(uri.scheme@, turn()) {
        match uri.transport {
            Some(transport) => same_folded(transport@, tcp()),
            None => false,
        }
    } else {
        false
    }
}

/// EG-22. The URIs kept among the first `count` of a list, by their places
/// in the list and in its order.
pub closed spec fn spec_ice_kept(uris: Seq<IceUri<'_>>, count: nat) -> Seq<int>
    decreases count,
{
    if count == 0 || count > uris.len() {
        Seq::empty()
    } else {
        let before = spec_ice_kept(uris, (count - 1) as nat);
        if spec_ice_keeps(uris[count - 1]) {
            before.push(count - 1)
        } else {
            before
        }
    }
}

/// One ICE server URI, split by the shell (EX-5): `turn:host:3478?transport=tcp`
/// has the scheme `turn` and the transport `tcp`. The host and the port are
/// not read.
#[derive(Clone, Copy)]
pub struct IceUri<'a> {
    /// The scheme, without the colon, in UTF-8.
    pub scheme: &'a [u8],
    /// The value of the URI's `transport` parameter, or `None` when it has
    /// none.
    pub transport: Option<&'a [u8]>,
}

/// Decides whether one ICE server URI is kept.
///
/// EG-22: a `turns` URI with no transport or with `transport=tcp` is kept,
/// and a `turn` URI with `transport=tcp`; nothing else is. Scheme and
/// transport are compared ASCII case-insensitively. EG-10: the function has
/// no precondition and never panics.
pub fn ice_keeps(uri: IceUri<'_>) -> (kept: bool)
    ensures
        kept == spec_ice_keeps(uri),
{
    let turn_word: [u8; 4] = [0x74, 0x75, 0x72, 0x6e];
    let turns_word: [u8; 5] = [0x74, 0x75, 0x72, 0x6e, 0x73];
    let tcp_word: [u8; 3] = [0x74, 0x63, 0x70];
    let over_tcp = match uri.transport {
        Some(transport) => eq_folded(transport, tcp_word.as_slice()),
        None => false,
    };
    if eq_folded(uri.scheme, turns_word.as_slice()) {
        over_tcp || uri.transport.is_none()
    } else if eq_folded(uri.scheme, turn_word.as_slice()) {
        over_tcp
    } else {
        false
    }
}

/// Names the ICE server URIs a call hands to libwebrtc, of those the
/// homeserver or the SFU named, by their places in the list.
///
/// EG-22: the answer holds exactly the places of the URIs [`ice_keeps`]
/// keeps, each once and in the list's order. An empty answer leaves a
/// relay-only call without a relay. EG-10: the function has no precondition
/// and never panics.
pub fn ice_kept(uris: &[IceUri<'_>]) -> (kept: Vec<usize>)
    ensures
        kept@.map_values(|i: usize| i as int) == spec_ice_kept(uris@, uris@.len()),
{
    let mut kept: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    while at < uris.len()
        invariant
            at <= uris@.len(),
            kept@.map_values(|i: usize| i as int) == spec_ice_kept(uris@, at as nat),
        decreases uris.len() - at,
    {
        if ice_keeps(uris[at]) {
            kept.push(at);
        }
        at += 1;
    }
    kept
}

/// EG-22. Which URIs are kept, by scheme and transport: `turns` with no
/// transport or with `tcp`; `turn` with `tcp` alone; and nothing else, so no
/// `stun` or `stuns` URI, no URI that names `udp` or a transport kyubi does
/// not know, and no `turn` URI that names none.
pub proof fn lemma_eg22_only_tls_and_tcp_relays_are_kept(uri: IceUri<'_>)
    ensures
        spec_ice_keeps(uri) <==> (same_folded(uri.scheme@, turns()) && (uri.transport is None || (
        uri.transport matches Some(transport) && same_folded(transport@, tcp())))) || (same_folded(
            uri.scheme@,
            turn(),
        ) && (uri.transport matches Some(transport) && same_folded(transport@, tcp()))),
        spec_ice_keeps(uri) ==> same_folded(uri.scheme@, turn()) || same_folded(
            uri.scheme@,
            turns(),
        ),
        spec_ice_keeps(uri) ==> uri.transport is None || (uri.transport matches Some(transport)
            && same_folded(transport@, tcp())),
        same_folded(uri.scheme@, turn()) && uri.transport is None ==> !spec_ice_keeps(uri),
        turn() == seq![b't', b'u', b'r', b'n'],
        turns() == seq![b't', b'u', b'r', b'n', b's'],
        tcp() == seq![b't', b'c', b'p'],
        !same_folded(turn(), turns()),
{
    // The two schemes differ in length, so no scheme is both.
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(turn(), turns());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(uri.scheme@, turn());
    crate::network::lemma_np1_comparison_is_ascii_case_insensitive(uri.scheme@, turns());
}

/// EG-22. The kept URIs are exactly the ones `spec_ice_keeps` keeps, each
/// once and in the list's order.
pub proof fn lemma_eg22_the_kept_uris_are_those_that_pass(uris: Seq<IceUri<'_>>)
    ensures
        forall|i: int| #[trigger]
            spec_ice_kept(uris, uris.len()).contains(i) <==> 0 <= i < uris.len() && spec_ice_keeps(
                uris[i],
            ),
        forall|a: int, b: int|
            #![trigger spec_ice_kept(uris, uris.len())[a], spec_ice_kept(uris, uris.len())[b]]
            0 <= a < b < spec_ice_kept(uris, uris.len()).len() ==> spec_ice_kept(
                uris,
                uris.len(),
            )[a] < spec_ice_kept(uris, uris.len())[b],
{
    lemma_ice_kept_among_the_first(uris, uris.len());
}

/// EG-22's clauses for the first `count` URIs: the places kept are those of
/// the URIs among them that pass, each once and in order.
proof fn lemma_ice_kept_among_the_first(uris: Seq<IceUri<'_>>, count: nat)
    requires
        count <= uris.len(),
    ensures
        forall|i: int| #[trigger]
            spec_ice_kept(uris, count).contains(i) <==> 0 <= i < count && spec_ice_keeps(uris[i]),
        forall|k: int|
            0 <= k < spec_ice_kept(uris, count).len() ==> 0 <= #[trigger] spec_ice_kept(
                uris,
                count,
            )[k] < count,
        forall|a: int, b: int|
            #![trigger spec_ice_kept(uris, count)[a], spec_ice_kept(uris, count)[b]]
            0 <= a < b < spec_ice_kept(uris, count).len() ==> spec_ice_kept(uris, count)[a]
                < spec_ice_kept(uris, count)[b],
    decreases count,
{
    if count > 0 {
        let last = (count - 1) as int;
        lemma_ice_kept_among_the_first(uris, (count - 1) as nat);
        let before = spec_ice_kept(uris, (count - 1) as nat);
        let now = spec_ice_kept(uris, count);
        if spec_ice_keeps(uris[last]) {
            assert forall|i: int| #[trigger]
                now.contains(i) <==> 0 <= i < count && spec_ice_keeps(uris[i]) by {
                if i == last {
                    assert(now[before.len() as int] == last);
                } else if before.contains(i) {
                    let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                    assert(now[k] == i);
                }
            }
        }
    }
}

} // verus!
