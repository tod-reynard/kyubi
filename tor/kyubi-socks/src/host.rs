// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The destination host of a `CONNECT` request: the `DST.ADDR` bytes as the
//! client sent them, with their address type (SX-7).
//!
//! Component 7 of [verification.md](../../../docs/verification.md#7-kyubi-socks).
//! A domain name is kept as bytes and never resolved here, so DNS stays at
//! the proxy (D6). The shell turns a [`Host`] into the address it hands to the
//! slot's client. That conversion refuses only a name that is no text, which
//! its library takes none of (EX-3).
use vstd::prelude::*;

verus! {

/// `ATYP` of an IPv4 address (RFC 1928, section 5).
pub const ATYP_V4: u8 = 1;

/// `ATYP` of a domain name (RFC 1928, section 5).
pub const ATYP_DOMAIN: u8 = 3;

/// `ATYP` of an IPv6 address (RFC 1928, section 5).
pub const ATYP_V6: u8 = 4;

/// A host as the specification sees it: the address type octet and the
/// address bytes, without the length octet a domain name has on the wire.
pub ghost struct HostModel {
    /// The `ATYP` octet.
    pub atyp: u8,
    /// The address: four bytes, sixteen bytes or the bytes of a domain name.
    pub addr: Seq<u8>,
}

/// SX-7. A host of the accepted subset: an IPv4 address of 4 bytes, a domain
/// name of 1 to 255 bytes, or an IPv6 address of 16 bytes.
pub open spec fn spec_valid_host(h: HostModel) -> bool {
    ||| h.atyp == ATYP_V4 && h.addr.len() == 4
    ||| h.atyp == ATYP_DOMAIN && 1 <= h.addr.len() <= 255
    ||| h.atyp == ATYP_V6 && h.addr.len() == 16
}

/// SX-7. The `DST.ADDR` field of a request for `h`: the address bytes, after
/// their length octet for a domain name.
pub open spec fn spec_wire_addr(h: HostModel) -> Seq<u8> {
    if h.atyp == ATYP_DOMAIN {
        seq![h.addr.len() as u8] + h.addr
    } else {
        h.addr
    }
}

/// The destination host of a `CONNECT` request, as the client named it.
pub enum Host {
    /// An IPv4 address, in network order.
    V4([u8; 4]),
    /// A domain name, as the bytes the client sent. It is not resolved, not
    /// case-folded and not checked to be a host name.
    Domain(Vec<u8>),
    /// An IPv6 address, in network order.
    V6([u8; 16]),
}

impl View for Host {
    type V = HostModel;

    open spec fn view(&self) -> HostModel {
        match *self {
            Host::V4(a) => HostModel { atyp: ATYP_V4, addr: a@ },
            Host::Domain(d) => HostModel { atyp: ATYP_DOMAIN, addr: d@ },
            Host::V6(a) => HostModel { atyp: ATYP_V6, addr: a@ },
        }
    }
}

/// A copy of `bytes`.
pub(crate) fn copy_bytes(bytes: &[u8]) -> (r: Vec<u8>)
    ensures
        r@ == bytes@,
{
    let mut r: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    while i < bytes.len()
        invariant
            i <= bytes@.len(),
            r@ == bytes@.take(i as int),
        decreases bytes@.len() - i,
    {
        r.push(bytes[i]);
        proof {}
        i += 1;
    }
    proof {}
    r
}

/// Whether two byte strings are the same. It stops at the first difference,
/// so it is for values that are not secret.
pub(crate) fn same_bytes(a: &[u8], b: &[u8]) -> (r: bool)
    ensures
        r == (a@ == b@),
{
    if a.len() != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < a.len()
        invariant
            a@.len() == b@.len(),
            i <= a@.len(),
            forall|k: int| 0 <= k < i ==> a@[k] == b@[k],
        decreases a@.len() - i,
    {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    proof {
        assert(a@ =~= b@);
    }
    true
}

/// A copy of `host`.
pub(crate) fn copy_host(host: &Host) -> (r: Host)
    ensures
        r@ == host@,
{
    match host {
        Host::V4(a) => Host::V4(*a),
        Host::Domain(d) => Host::Domain(copy_bytes(d.as_slice())),
        Host::V6(a) => Host::V6(*a),
    }
}

/// SX-9. Whether two hosts are the same host: the same address type and the
/// same bytes. Two spellings of one domain name are different hosts.
pub(crate) fn same_host(a: &Host, b: &Host) -> (r: bool)
    ensures
        r == (a@ == b@),
{
    match a {
        Host::V4(x) => match b {
            Host::V4(y) => same_bytes(x.as_slice(), y.as_slice()),
            Host::Domain(_) | Host::V6(_) => false,
        },
        Host::Domain(x) => match b {
            Host::Domain(y) => same_bytes(x.as_slice(), y.as_slice()),
            Host::V4(_) | Host::V6(_) => false,
        },
        Host::V6(x) => match b {
            Host::V6(y) => same_bytes(x.as_slice(), y.as_slice()),
            Host::V4(_) | Host::Domain(_) => false,
        },
    }
}

} // verus!
