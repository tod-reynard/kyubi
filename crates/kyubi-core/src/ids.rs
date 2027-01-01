// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Matrix identifier parsers: server names, user IDs, room IDs, room aliases,
//! event IDs and `mxc://` URIs, and the Matrix links that carry them,
//! `matrix:` URIs and `https://matrix.to/#/` links ([`MatrixUri`]).
//!
//! Component 4 of [verification.md](../../../docs/verification.md),
//! properties ID-1 to ID-12. Each grammar is a spec function over the
//! bytes of the text, transcribed from the Matrix specification v1.19
//! (appendices, *Identifier Grammar*, read 2026-11-30), and each type's
//! `parse` returns `Ok` exactly when its grammar holds. The link parsers
//! (ID-9 and ID-11 to ID-15) are in the `uri` module.
//!
//! The shell hands over a `&str` and gets a typed identifier or an
//! [`IdError`]. An identifier keeps the text it was parsed from, and its
//! accessors give byte offsets into that text; the offsets fall on character
//! boundaries because the bytes they point at are ASCII. The log redactor
//! ([`crate::redact`]) matches the same grammars.
#![expect(
    clippy::manual_range_contains,
    reason = "the comparisons are the grammar's ranges, written as its spec functions write them"
)]
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]

use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::encode_utf8;

mod percent;
mod uri;

#[cfg(verus_only)]
pub use percent::{pct_decode, to_encode};
pub use uri::{MatrixUri, QueryModel, UriAction, UriError, UriKind, UriModel};
#[cfg(verus_only)]
pub use uri::{
    action_fits, deprecated_form, event_ok, lemma_id9_how_a_uri_starts,
    lemma_id12_how_a_link_starts, lemma_id12_the_two_forms_are_apart,
    lemma_id13_matrix_to_round_trip, lower, matrix_scheme, matrix_to_prefix, spec_format,
    spec_format_matrix_to, spec_parse_link, spec_parse_matrix, spec_parse_matrix_to, starts_folded,
    target_ok, uri_model_ok,
};

verus! {

/// `DIGIT`.
pub open spec fn is_digit(b: u8) -> bool {
    b'0' <= b <= b'9'
}

/// `ALPHA`.
pub open spec fn is_alpha(b: u8) -> bool {
    (b'A' <= b <= b'Z') || (b'a' <= b <= b'z')
}

/// `dns-char = DIGIT / ALPHA / "-" / "."`.
pub open spec fn is_dns_char(b: u8) -> bool {
    is_digit(b) || is_alpha(b) || b == b'-' || b == b'.'
}

/// `IPv6char = DIGIT / %x41-46 / %x61-66 / ":" / "."`.
pub open spec fn is_ipv6_char(b: u8) -> bool {
    is_digit(b) || (b'A' <= b <= b'F') || (b'a' <= b <= b'f') || b == b':' || b == b'.'
}

/// `user_id_char = DIGIT / %x61-7A / "-" / "." / "=" / "_" / "/" / "+"`.
pub open spec fn is_user_char(b: u8) -> bool {
    is_digit(b) || (b'a' <= b <= b'z') || b == b'-' || b == b'.' || b == b'=' || b == b'_' || b
        == b'/' || b == b'+'
}

/// A byte of a media ID: `A-Z a-z 0-9 _ -`.
pub open spec fn is_media_char(b: u8) -> bool {
    is_digit(b) || is_alpha(b) || b == b'_' || b == b'-'
}

/// A byte that can occur in a server name: a `dns-char`, an `IPv6char` or a
/// square bracket.
pub open spec fn is_server_byte(b: u8) -> bool {
    is_dns_char(b) || is_ipv6_char(b) || b == b'[' || b == b']'
}

/// Every byte of `d` is a digit.
pub open spec fn all_digits(d: Seq<u8>) -> bool {
    forall|k: int| 0 <= k < d.len() ==> is_digit(#[trigger] d[k])
}

/// The number a sequence of digits writes in decimal.
pub open spec fn decimal_value(d: Seq<u8>) -> int
    decreases d.len(),
{
    if d.len() == 0 {
        0
    } else {
        decimal_value(d.drop_last()) * 10 + (d.last() as int - 48)
    }
}

/// `dns-name = 1*255dns-char`.
pub open spec fn dns_name_ok(h: Seq<u8>) -> bool {
    &&& 1 <= h.len() <= 255
    &&& forall|k: int| 0 <= k < h.len() ==> is_dns_char(#[trigger] h[k])
}

/// `"[" IPv6address "]"` with `IPv6address = 2*45IPv6char`.
pub open spec fn ipv6_literal_ok(h: Seq<u8>) -> bool {
    &&& 4 <= h.len() <= 47
    &&& h[0] == b'['
    &&& h[h.len() - 1] == b']'
    &&& forall|k: int| 1 <= k < h.len() - 1 ==> is_ipv6_char(#[trigger] h[k])
}

/// ID-7. One of an IPv4 literal's four numbers: one to three digits that
/// write a number from 0 to 255.
pub open spec fn octet_ok(d: Seq<u8>) -> bool {
    &&& 1 <= d.len() <= 3
    &&& all_digits(d)
    &&& decimal_value(d) <= 255
}

/// ID-7. `h` is four octets with a `.` at each of `a`, `b` and `c`.
pub open spec fn ipv4_split(h: Seq<u8>, a: int, b: int, c: int) -> bool {
    &&& 0 < a < b < c < h.len()
    &&& h[a] == b'.'
    &&& h[b] == b'.'
    &&& h[c] == b'.'
    &&& octet_ok(h.subrange(0, a))
    &&& octet_ok(h.subrange(a + 1, b))
    &&& octet_ok(h.subrange(b + 1, c))
    &&& octet_ok(h.subrange(c + 1, h.len() as int))
}

/// ID-7. `IPv4address`, read with the specification's sentence that an IPv4
/// literal is four decimal numbers from 0 to 255.
pub open spec fn ipv4_literal_ok(h: Seq<u8>) -> bool {
    exists|a: int, b: int, c: int| ipv4_split(h, a, b, c)
}

/// `hostname = IPv4address / "[" IPv6address "]" / dns-name`.
pub open spec fn hostname_ok(h: Seq<u8>) -> bool {
    ipv4_literal_ok(h) || ipv6_literal_ok(h) || dns_name_ok(h)
}

/// ID-7. `port = 1*5DIGIT`, and kyubi's restriction that the number is at most
/// 65535.
pub open spec fn port_ok(p: Seq<u8>) -> bool {
    &&& 1 <= p.len() <= 5
    &&& all_digits(p)
    &&& decimal_value(p) <= 65535
}

/// `s` is a server name whose hostname is its first `h` bytes.
pub open spec fn server_split(s: Seq<u8>, h: int) -> bool {
    &&& 0 < h <= s.len()
    &&& hostname_ok(s.subrange(0, h))
    &&& h == s.len() || (s[h] == b':' && port_ok(s.subrange(h + 1, s.len() as int)))
}

/// ID-1, ID-2. `server_name = hostname [ ":" port ]`.
pub open spec fn server_name_ok(s: Seq<u8>) -> bool {
    exists|h: int| server_split(s, h)
}

/// ID-5. The localpart of `s` ends at `c`: `c` holds the first `:` after the
/// sigil, and no NUL comes before it.
pub open spec fn localpart_ends(s: Seq<u8>, c: int) -> bool {
    &&& 1 <= c < s.len()
    &&& s[c] == b':'
    &&& forall|k: int| #![trigger s[k]] 1 <= k < c ==> s[k] != b':' && s[k] != 0
}

/// A sigil, a localpart without `:` or NUL (it may be empty), a `:` and a
/// server name, in at most 255 bytes: the form of historical user IDs, room
/// aliases and room IDs with a domain.
pub open spec fn delimited_ok(s: Seq<u8>, sigil: u8) -> bool {
    &&& 1 <= s.len() <= 255
    &&& s[0] == sigil
    &&& exists|c: int| #[trigger]
        localpart_ends(s, c) && server_name_ok(s.subrange(c + 1, s.len() as int))
}

/// A sigil and one or more bytes, none of them NUL, in at most 255 bytes: the
/// form of event IDs and of room IDs without a domain. Rejecting NUL is
/// kyubi's restriction.
pub open spec fn opaque_ok(s: Seq<u8>, sigil: u8) -> bool {
    &&& 2 <= s.len() <= 255
    &&& s[0] == sigil
    &&& forall|k: int| 1 <= k < s.len() ==> #[trigger] s[k] != 0
}

/// ID-1, ID-2. A user ID a client must accept: `@`, a historical localpart
/// (any bytes but `:` and NUL, possibly none), `:` and a server name.
pub open spec fn user_id_acceptable(s: Seq<u8>) -> bool {
    delimited_ok(s, b'@')
}

/// ID-6. `user_id = "@" 1*user_id_char ":" server_name`, the strict grammar.
pub open spec fn user_id_compliant(s: Seq<u8>) -> bool {
    &&& user_id_acceptable(s)
    &&& exists|c: int| #[trigger]
        localpart_ends(s, c) && c >= 2 && forall|k: int|
            1 <= k < c ==> is_user_char(#[trigger] s[k])
}

/// ID-1, ID-2. A room alias: `#`, a localpart without `:` or NUL, `:` and a
/// server name.
pub open spec fn room_alias_ok(s: Seq<u8>) -> bool {
    delimited_ok(s, b'#')
}

/// A room ID with a domain: `!`, a localpart without `:` or NUL, `:` and a
/// server name.
pub open spec fn room_id_has_domain(s: Seq<u8>) -> bool {
    delimited_ok(s, b'!')
}

/// ID-1, ID-2. A room ID: one with a domain, or `!` and an opaque part.
pub open spec fn room_id_ok(s: Seq<u8>) -> bool {
    room_id_has_domain(s) || opaque_ok(s, b'!')
}

/// ID-1, ID-2. An event ID: `$` and an opaque part.
pub open spec fn event_id_ok(s: Seq<u8>) -> bool {
    opaque_ok(s, b'$')
}

/// ID-8. `s` is `mxc://`, a server name, the `/` at `q` and a media ID.
pub open spec fn mxc_split(s: Seq<u8>, q: int) -> bool {
    &&& 6 < q < s.len() - 1
    &&& s[0] == b'm'
    &&& s[1] == b'x'
    &&& s[2] == b'c'
    &&& s[3] == b':'
    &&& s[4] == b'/'
    &&& s[5] == b'/'
    &&& server_name_ok(s.subrange(6, q))
    &&& s[q] == b'/'
    &&& forall|k: int| q < k < s.len() ==> is_media_char(#[trigger] s[k])
}

/// ID-1, ID-2, ID-8. `mxc://<server-name>/<media-id>` with a media ID of one
/// or more bytes from `A-Z a-z 0-9 _ -`.
pub open spec fn mxc_uri_ok(s: Seq<u8>) -> bool {
    exists|q: int| mxc_split(s, q)
}

/// What a reason says of a text that is not `sigil`, a localpart, `:` and a
/// server name: the defect the reason names is one the text has.
pub open spec fn delimited_refusal(s: Seq<u8>, sigil: u8, reason: IdError) -> bool {
    match reason {
        IdError::Sigil => s.len() == 0 || s[0] != sigil,
        IdError::TooLong => s.len() > 255,
        IdError::NoServerName => forall|k: int| 1 <= k < s.len() ==> #[trigger] s[k] != b':',
        IdError::Nul => exists|k: int| 1 <= k < s.len() && #[trigger] s[k] == 0,
        IdError::ServerName => exists|c: int| #[trigger]
            localpart_ends(s, c) && !server_name_ok(s.subrange(c + 1, s.len() as int)),
        IdError::Empty => false,
        IdError::MediaId => false,
    }
}

/// What a reason says of a text that is not `sigil` and an opaque part.
pub open spec fn opaque_refusal(s: Seq<u8>, sigil: u8, reason: IdError) -> bool {
    match reason {
        IdError::Sigil => s.len() == 0 || s[0] != sigil,
        IdError::Empty => s.len() == 1,
        IdError::TooLong => s.len() > 255,
        IdError::Nul => exists|k: int| 1 <= k < s.len() && #[trigger] s[k] == 0,
        IdError::NoServerName => false,
        IdError::ServerName => false,
        IdError::MediaId => false,
    }
}

/// `s` starts with `mxc://`.
pub open spec fn mxc_prefix(s: Seq<u8>) -> bool {
    &&& s.len() >= 6
    &&& s[0] == b'm'
    &&& s[1] == b'x'
    &&& s[2] == b'c'
    &&& s[3] == b':'
    &&& s[4] == b'/'
    &&& s[5] == b'/'
}

/// The first `/` of `s` after its `mxc://` is at `q`.
pub open spec fn first_slash(s: Seq<u8>, q: int) -> bool {
    &&& 6 <= q < s.len()
    &&& s[q] == b'/'
    &&& forall|k: int| 6 <= k < q ==> #[trigger] s[k] != b'/'
}

/// What a reason says of a text that is not an `mxc` URI. `MediaId` is left
/// for a text with `mxc://`, a server name and `/`: its media ID is then
/// empty or has a byte it may not have.
pub open spec fn mxc_refusal(s: Seq<u8>, reason: IdError) -> bool {
    match reason {
        IdError::Sigil => !mxc_prefix(s),
        IdError::NoServerName => mxc_prefix(s) && forall|k: int|
            6 <= k < s.len() ==> #[trigger] s[k] != b'/',
        IdError::ServerName => mxc_prefix(s) && exists|q: int| #[trigger]
            first_slash(s, q) && !server_name_ok(s.subrange(6, q)),
        IdError::MediaId => mxc_prefix(s) && exists|q: int| #[trigger]
            first_slash(s, q) && server_name_ok(s.subrange(6, q)),
        IdError::TooLong => false,
        IdError::Empty => false,
        IdError::Nul => false,
    }
}

/// Ten to the `n`.
spec fn pow10(n: nat) -> nat
    decreases n,
{
    if n == 0 {
        1
    } else {
        10 * pow10((n - 1) as nat)
    }
}

/// Why a text is not an identifier of the kind asked for. Each `parse` says in
/// its `ensures` what a reason means for its kind: the defect it names is one
/// the text has.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IdError {
    /// The text does not start with the kind's sigil or scheme.
    Sigil,
    /// The identifier is longer than 255 bytes.
    TooLong,
    /// Nothing follows the sigil.
    Empty,
    /// The identifier holds a NUL.
    Nul,
    /// No `:` ends a localpart, or no `/` ends an `mxc` URI's server name.
    NoServerName,
    /// What stands where a server name must is not one.
    ServerName,
    /// The media ID is empty or has a byte outside `A-Z a-z 0-9 _ -`.
    MediaId,
}

/// A server name: a hostname and an optional port.
pub struct ServerName {
    raw: String,
    host_len: usize,
}

/// A user ID, compliant or historical.
pub struct UserId {
    raw: String,
    colon: usize,
    compliant: bool,
}

/// A room alias.
pub struct RoomAlias {
    raw: String,
    colon: usize,
}

/// A room ID, with or without a domain.
pub struct RoomId {
    raw: String,
    colon: Option<usize>,
}

/// An event ID.
pub struct EventId {
    raw: String,
}

/// An `mxc://` URI.
pub struct MxcUri {
    raw: String,
    slash: usize,
}

impl View for ServerName {
    type V = Seq<u8>;

    open spec fn view(&self) -> Seq<u8> {
        encode_utf8(self.text())
    }
}

impl View for UserId {
    type V = Seq<u8>;

    open spec fn view(&self) -> Seq<u8> {
        encode_utf8(self.text())
    }
}

impl View for RoomAlias {
    type V = Seq<u8>;

    open spec fn view(&self) -> Seq<u8> {
        encode_utf8(self.text())
    }
}

impl View for RoomId {
    type V = Seq<u8>;

    open spec fn view(&self) -> Seq<u8> {
        encode_utf8(self.text())
    }
}

impl View for EventId {
    type V = Seq<u8>;

    open spec fn view(&self) -> Seq<u8> {
        encode_utf8(self.text())
    }
}

impl View for MxcUri {
    type V = Seq<u8>;

    open spec fn view(&self) -> Seq<u8> {
        encode_utf8(self.text())
    }
}

/// Whether `b` is a digit.
pub(crate) fn digit(b: u8) -> (r: bool)
    ensures
        r == is_digit(b),
{
    b'0' <= b && b <= b'9'
}

/// Whether `b` is a letter.
pub(crate) fn alpha(b: u8) -> (r: bool)
    ensures
        r == is_alpha(b),
{
    (b'A' <= b && b <= b'Z') || (b'a' <= b && b <= b'z')
}

/// Whether `b` is a `dns-char`.
pub(crate) fn dns_char(b: u8) -> (r: bool)
    ensures
        r == is_dns_char(b),
{
    digit(b) || alpha(b) || b == b'-' || b == b'.'
}

/// Whether `b` is an `IPv6char`.
pub(crate) fn ipv6_char(b: u8) -> (r: bool)
    ensures
        r == is_ipv6_char(b),
{
    digit(b) || (b'A' <= b && b <= b'F') || (b'a' <= b && b <= b'f') || b == b':' || b == b'.'
}

/// Whether `b` is a `user_id_char`.
fn user_char(b: u8) -> (r: bool)
    ensures
        r == is_user_char(b),
{
    digit(b) || (b'a' <= b && b <= b'z') || b == b'-' || b == b'.' || b == b'=' || b == b'_' || b
        == b'/' || b == b'+'
}

/// Whether `b` is a byte of a media ID.
pub(crate) fn media_char(b: u8) -> (r: bool)
    ensures
        r == is_media_char(b),
{
    digit(b) || alpha(b) || b == b'_' || b == b'-'
}

/// The number `b[start..end]` writes, if that range is one to `max_len` digits
/// that write a number of at most `max`.
pub(crate) fn decimal_at(b: &[u8], start: usize, end: usize, max_len: usize, max: u32) -> (r:
    Option<u32>)
    requires
        start <= end <= b@.len(),
        max_len <= 5,
    ensures
        r is Some <==> {
            let d = b@.subrange(start as int, end as int);
            1 <= d.len() <= max_len && all_digits(d) && decimal_value(d) <= max
        },
        r matches Some(v) ==> v == decimal_value(b@.subrange(start as int, end as int)),
{
    if end - start < 1 || end - start > max_len {
        return None;
    }
    let ghost d = b@.subrange(start as int, end as int);
    let mut k = start;
    let mut value: u32 = 0;
    while k < end
        invariant
            start <= k <= end <= b@.len(),
            end - start <= 5,
            d == b@.subrange(start as int, end as int),
            all_digits(b@.subrange(start as int, k as int)),
            value == decimal_value(b@.subrange(start as int, k as int)),
            value < pow10((k - start) as nat),
        decreases end - k,
    {
        if !digit(b[k]) {
            assert(d[k - start] == b@[k as int]);
            return None;
        }
        proof {
            let before = b@.subrange(start as int, k as int);
            let after = b@.subrange(start as int, k + 1);
            assert(after.drop_last() =~= before);
            assert(after.last() == b@[k as int]);
            lemma_pow10_small((k - start) as nat);
            assert(pow10((k + 1 - start) as nat) == 10 * pow10((k - start) as nat));
        }
        value = value * 10 + u32::from(b[k] - b'0');
        k += 1;
    }
    proof {
        assert(b@.subrange(start as int, k as int) =~= d);
    }
    if value > max {
        return None;
    }
    Some(value)
}

/// Where the hostname of the server name `b[start..end]` ends, if that range
/// is a server name.
pub(crate) fn server_name_split(b: &[u8], start: usize, end: usize) -> (r: Option<usize>)
    requires
        start <= end <= b@.len(),
    ensures
        r is Some <==> server_name_ok(b@.subrange(start as int, end as int)),
        r matches Some(h) ==> start < h <= end && server_split(
            b@.subrange(start as int, end as int),
            h - start,
        ),
{
    let ghost s = b@.subrange(start as int, end as int);
    if start >= end {
        return None;
    }
    let host_end: usize;
    if b[start] == b'[' {
        let mut k = start + 1;
        while k < end && ipv6_char(b[k])
            invariant
                start < k <= end <= b@.len(),
                forall|t: int| start < t < k ==> is_ipv6_char(#[trigger] b@[t]),
            decreases end - k,
        {
            k += 1;
        }
        proof {
            assert forall|h: int| server_split(s, h) implies k < end && b@[k as int] == b']' && h
                == k + 1 - start by {
                assert forall|t: int| 1 <= t < k - start implies is_ipv6_char(#[trigger] s[t]) by {
                    assert(s[t] == b@[start + t]);
                }
                lemma_bracket_split(s, h, k - start);
            }
        }
        if k >= end || b[k] != b']' || k - start < 3 || k - start > 46 {
            proof {
                assert forall|h: int| !server_split(s, h) by {
                    if server_split(s, h) {
                        lemma_host_is_literal_or_dns(s.subrange(0, h));
                        assert(s.subrange(0, h)[0] == b@[start as int]);
                    }
                }
            }
            return None;
        }
        host_end = k + 1;
        proof {
            let host = s.subrange(0, host_end - start);
            assert forall|t: int| 1 <= t < host.len() - 1 implies is_ipv6_char(
                #[trigger] host[t],
            ) by {
                assert(host[t] == b@[start + t]);
            }
            assert(ipv6_literal_ok(host));
        }
    } else {
        let mut k = start;
        while k < end && dns_char(b[k])
            invariant
                start <= k <= end <= b@.len(),
                forall|t: int| start <= t < k ==> is_dns_char(#[trigger] b@[t]),
            decreases end - k,
        {
            k += 1;
        }
        proof {
            assert forall|h: int| server_split(s, h) implies h == k - start by {
                assert forall|t: int| 0 <= t < k - start implies is_dns_char(#[trigger] s[t]) by {
                    assert(s[t] == b@[start + t]);
                }
                lemma_plain_split(s, h, k - start);
            }
        }
        if k == start || k - start > 255 {
            proof {
                assert forall|h: int| !server_split(s, h) by {
                    if server_split(s, h) {
                        lemma_host_is_literal_or_dns(s.subrange(0, h));
                    }
                }
            }
            return None;
        }
        host_end = k;
        proof {
            let host = s.subrange(0, host_end - start);
            assert forall|t: int| 0 <= t < host.len() implies is_dns_char(#[trigger] host[t]) by {
                assert(host[t] == b@[start + t]);
            }
            assert(dns_name_ok(host));
        }
    }
    assert(forall|h: int| server_split(s, h) ==> h == host_end - start);
    assert(hostname_ok(s.subrange(0, host_end - start)));
    if host_end == end {
        assert(server_split(s, host_end - start));
        return Some(host_end);
    }
    if b[host_end] != b':' {
        return None;
    }
    proof {
        assert(s.subrange(host_end + 1 - start, s.len() as int) =~= b@.subrange(
            host_end + 1,
            end as int,
        ));
    }
    match decimal_at(b, host_end + 1, end, 5, 65535) {
        Some(_) => {
            assert(server_split(s, host_end - start));
            Some(host_end)
        },
        None => None,
    }
}

/// Where the localpart of `b[start..end]` ends, if that range is `sigil`, a
/// localpart, `:` and a server name in at most 255 bytes.
pub(crate) fn delimited_split(b: &[u8], start: usize, end: usize, sigil: u8) -> (r: Result<
    usize,
    IdError,
>)
    requires
        start <= end <= b@.len(),
    ensures
        r is Ok <==> delimited_ok(b@.subrange(start as int, end as int), sigil),
        r matches Ok(c) ==> start < c < end && localpart_ends(
            b@.subrange(start as int, end as int),
            c - start,
        ),
        r matches Err(reason) ==> delimited_refusal(
            b@.subrange(start as int, end as int),
            sigil,
            reason,
        ),
{
    let ghost s = b@.subrange(start as int, end as int);
    if end == start || b[start] != sigil {
        return Err(IdError::Sigil);
    }
    if end - start > 255 {
        return Err(IdError::TooLong);
    }
    let mut k = start + 1;
    while k < end && b[k] != b':' && b[k] != 0
        invariant
            start < k <= end <= b@.len(),
            forall|t: int| #![trigger b@[t]] start < t < k ==> b@[t] != b':' && b@[t] != 0,
        decreases end - k,
    {
        k += 1;
    }
    proof {
        assert forall|c: int| localpart_ends(s, c) implies k < end && c == k - start by {
            assert(s[c] == b@[start + c]);
            if k < end {
                assert(s[k - start] == b@[k as int]);
            }
        }
    }
    if k >= end {
        proof {
            assert forall|t: int| 1 <= t < s.len() implies #[trigger] s[t] != b':' by {
                assert(s[t] == b@[start + t]);
            }
        }
        return Err(IdError::NoServerName);
    }
    if b[k] == 0 {
        proof {
            assert(s[k - start] == 0);
            assert forall|c: int| !localpart_ends(s, c) by {
                if localpart_ends(s, c) {
                    assert(s[c] == b@[start + c]);
                }
            }
        }
        return Err(IdError::Nul);
    }
    proof {
        assert forall|t: int| #![trigger s[t]] 1 <= t < k - start implies s[t] != b':' && s[t]
            != 0 by {
            assert(s[t] == b@[start + t]);
        }
        assert(s[k - start] == b@[k as int]);
        assert(localpart_ends(s, k - start));
        assert(s.subrange(k + 1 - start, s.len() as int) =~= b@.subrange(k + 1, end as int));
    }
    match server_name_split(b, k + 1, end) {
        Some(_) => Ok(k),
        None => Err(IdError::ServerName),
    }
}

/// Whether `b[start..end]` is `sigil` and an opaque part in at most 255
/// bytes.
pub(crate) fn opaque_check(b: &[u8], start: usize, end: usize, sigil: u8) -> (r: Result<
    (),
    IdError,
>)
    requires
        start <= end <= b@.len(),
    ensures
        r is Ok <==> opaque_ok(b@.subrange(start as int, end as int), sigil),
        r matches Err(reason) ==> opaque_refusal(
            b@.subrange(start as int, end as int),
            sigil,
            reason,
        ),
{
    let ghost s = b@.subrange(start as int, end as int);
    if end == start || b[start] != sigil {
        return Err(IdError::Sigil);
    }
    if end - start < 2 {
        return Err(IdError::Empty);
    }
    if end - start > 255 {
        return Err(IdError::TooLong);
    }
    let mut k = start + 1;
    while k < end
        invariant
            start < k <= end <= b@.len(),
            s == b@.subrange(start as int, end as int),
            forall|t: int| start < t < k ==> #[trigger] b@[t] != 0,
        decreases end - k,
    {
        if b[k] == 0 {
            assert(s[k - start] == 0);
            return Err(IdError::Nul);
        }
        k += 1;
    }
    proof {
        assert forall|t: int| 1 <= t < s.len() implies #[trigger] s[t] != 0 by {
            assert(s[t] == b@[start + t]);
        }
    }
    Ok(())
}

/// The `/` that ends the server name and the end of the longest `mxc` URI
/// that starts at `start`, if one starts there. The ends of the `mxc` URIs
/// that start at `start` are exactly the places after that `/` up to that end.
pub(crate) fn mxc_longest(b: &[u8], start: usize) -> (r: Option<(usize, usize)>)
    requires
        start <= b@.len(),
    ensures
        r is None ==> forall|j: int|
            start <= j <= b@.len() ==> !mxc_uri_ok(#[trigger] b@.subrange(start as int, j)),
        r matches Some((q, end)) ==> {
            &&& start + 6 < q
            &&& q + 1 < end <= b@.len()
            &&& forall|j: int|
                start <= j <= b@.len() ==> (mxc_uri_ok(#[trigger] b@.subrange(start as int, j))
                    <==> q + 1 < j <= end)
            &&& forall|j: int|
                q + 1 < j <= end ==> mxc_split(#[trigger] b@.subrange(start as int, j), q - start)
        },
{
    let len = b.len();
    if len - start < 8 || b[start] != b'm' || b[start + 1] != b'x' || b[start + 2] != b'c'
        || b[start + 3] != b':' || b[start + 4] != b'/' || b[start + 5] != b'/' {
        proof {
            assert forall|j: int| start <= j <= b@.len() implies !mxc_uri_ok(
                #[trigger] b@.subrange(start as int, j),
            ) by {
                if mxc_uri_ok(b@.subrange(start as int, j)) {
                    lemma_mxc_prefix(b@, start as int, j);
                }
            }
        }
        return None;
    }
    // A server name is at most 261 bytes, so its `/` is within 262 of its start.

    let bound = if len - (start + 6) > 262 {
        start + 6 + 262
    } else {
        len
    };
    let mut q = start + 6;
    while q < bound && b[q] != b'/'
        invariant
            start + 6 <= q <= bound <= b@.len(),
            forall|t: int| start + 6 <= t < q ==> #[trigger] b@[t] != b'/',
        decreases bound - q,
    {
        q += 1;
    }
    if q >= bound {
        proof {
            assert forall|j: int| start <= j <= b@.len() implies !mxc_uri_ok(
                #[trigger] b@.subrange(start as int, j),
            ) by {
                if mxc_uri_ok(b@.subrange(start as int, j)) {
                    let q2 = choose|q2: int| mxc_split(b@.subrange(start as int, j), q2);
                    lemma_mxc_slash(b@, start as int, j, q2, q as int, bound as int);
                }
            }
        }
        return None;
    }
    let named = server_name_split(b, start + 6, q).is_some();
    let mut end = q + 1;
    while end < len && media_char(b[end])
        invariant
            q < end <= len == b@.len(),
            forall|t: int| q < t < end ==> is_media_char(#[trigger] b@[t]),
        decreases len - end,
    {
        end += 1;
    }
    proof {
        assert forall|j: int| start <= j <= b@.len() implies (mxc_uri_ok(
            #[trigger] b@.subrange(start as int, j),
        ) <==> named && q + 1 < j <= end) && (named && q + 1 < j <= end ==> mxc_split(
            b@.subrange(start as int, j),
            q - start,
        )) by {
            lemma_mxc_ends(b@, start as int, j, q as int, bound as int, end as int);
        }
    }
    if !named || end == q + 1 {
        return None;
    }
    Some((q, end))
}

/// Why the text `b` is no `mxc` URI, for a text that is none.
fn mxc_reason(b: &[u8]) -> (reason: IdError)
    ensures
        mxc_refusal(b@, reason),
{
    let len = b.len();
    if len < 6 || b[0] != b'm' || b[1] != b'x' || b[2] != b'c' || b[3] != b':' || b[4] != b'/'
        || b[5] != b'/' {
        return IdError::Sigil;
    }
    let mut q: usize = 6;
    while q < len && b[q] != b'/'
        invariant
            6 <= q <= len == b@.len(),
            mxc_prefix(b@),
            forall|k: int| 6 <= k < q ==> #[trigger] b@[k] != b'/',
        decreases len - q,
    {
        q += 1;
    }
    if q >= len {
        return IdError::NoServerName;
    }
    assert(first_slash(b@, q as int));
    if server_name_split(b, 6, q).is_some() {
        IdError::MediaId
    } else {
        IdError::ServerName
    }
}

impl ServerName {
    /// The text the name was parsed from.
    pub closed spec fn text(self) -> Seq<char> {
        self.raw@
    }

    /// The length of the hostname, as [`ServerName::host_len`] gives it.
    pub closed spec fn spec_host_len(self) -> int {
        self.host_len as int
    }

    /// The name is a server name, split after its hostname.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        server_split(encode_utf8(self.raw@), self.host_len as int)
    }

    /// Parses a server name.
    ///
    /// ID-1, ID-2: the answer is `Ok` exactly when the text's bytes are a
    /// `server_name`. ID-7: a port above 65535 is refused. ID-10: the value
    /// keeps the text unchanged. ID-3: no precondition and no panic.
    ///
    /// # Errors
    ///
    /// [`IdError::ServerName`] when the text is not a server name.
    pub fn parse(s: &str) -> (r: Result<ServerName, IdError>)
        ensures
            r is Ok <==> server_name_ok(encode_utf8(s@)),
            r matches Ok(name) ==> name.text() == s@,
            r matches Err(reason) ==> reason == IdError::ServerName,
    {
        let b = s.as_bytes();
        proof {
            assert(b@.subrange(0, b@.len() as int) =~= b@);
        }
        match server_name_split(b, 0, b.len()) {
            Some(host_len) => Ok(ServerName { raw: s.to_owned(), host_len }),
            None => Err(IdError::ServerName),
        }
    }

    /// The text the name was parsed from, unchanged (ID-10).
    pub fn as_str(&self) -> (r: &str)
        ensures
            r@ == self.text(),
    {
        self.raw.as_str()
    }

    /// The bytes of the name: a server name.
    pub fn as_bytes(&self) -> (b: &[u8])
        ensures
            b@ == self@,
            server_name_ok(b@),
    {
        proof {
            use_type_invariant(self);
        }
        let text = self.raw.as_str();
        text.as_bytes()
    }

    /// The length of the hostname in bytes. A port, if there is one, follows
    /// the `:` at that offset.
    pub fn host_len(&self) -> (h: usize)
        ensures
            h == self.spec_host_len(),
            server_split(self@, h as int),
    {
        proof {
            use_type_invariant(self);
        }
        self.host_len
    }

    /// The port, if the name has one (ID-7: at most 65535).
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the port is at most 65535, which the proof shows"
    )]
    pub fn port(&self) -> (r: Option<u16>)
        ensures
            r is Some <==> !hostname_ok(self@),
            r matches Some(p) ==> exists|h: int|
                #![trigger server_split(self@, h)]
                server_split(self@, h) && h < self@.len() && p == decimal_value(
                    self@.subrange(h + 1, self@.len() as int),
                ),
    {
        proof {
            use_type_invariant(self);
        }
        let text = self.raw.as_str();
        let b = text.as_bytes();
        proof {
            assert(b@.subrange(0, b@.len() as int) =~= b@);
            assert forall|h: int| server_split(b@, h) implies h == self.host_len by {
                lemma_server_split_unique(b@, h, self.host_len as int);
            }
        }
        if self.host_len >= b.len() {
            return None;
        }
        proof {
            // The hostname stops before the `:`, so the whole name is no hostname.
            if hostname_ok(b@) {
                assert(b@.subrange(0, b@.len() as int) =~= b@);
                assert(server_split(b@, b@.len() as int));
            }
        }
        match decimal_at(b, self.host_len + 1, b.len(), 5, 65535) {
            Some(value) => {
                assert(value <= 65535);
                proof {
                    let h = self.host_len as int;
                    assert(b@ == self@);
                    assert(server_split(self@, h) && h < self@.len() && value == decimal_value(
                        self@.subrange(h + 1, self@.len() as int),
                    ));
                }
                Some(value as u16)
            },
            None => None,
        }
    }
}

impl UserId {
    /// The text the user ID was parsed from.
    pub closed spec fn text(self) -> Seq<char> {
        self.raw@
    }

    /// The offset of the `:` that ends the localpart, as [`UserId::colon`]
    /// gives it.
    pub closed spec fn spec_colon(self) -> int {
        self.colon as int
    }

    /// The compliance flag, as [`UserId::compliant`] gives it.
    pub closed spec fn spec_compliant(self) -> bool {
        self.compliant
    }

    /// The text is an acceptable user ID, split at its first `:`, and the
    /// flag says whether it meets the strict grammar.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        &&& user_id_acceptable(encode_utf8(self.raw@))
        &&& localpart_ends(encode_utf8(self.raw@), self.colon as int)
        &&& self.compliant == user_id_compliant(encode_utf8(self.raw@))
    }

    /// Parses a user ID, compliant or historical.
    ///
    /// ID-1, ID-2: the answer is `Ok` exactly when the text's bytes are `@`,
    /// a localpart without `:` or NUL, `:` and a server name, in at most 255
    /// bytes (ID-4). ID-10: the value keeps the text unchanged. ID-3: no
    /// precondition and no panic.
    ///
    /// # Errors
    ///
    /// A reason the text is not a user ID.
    pub fn parse(s: &str) -> (r: Result<UserId, IdError>)
        ensures
            r is Ok <==> user_id_acceptable(encode_utf8(s@)),
            r matches Ok(id) ==> id.text() == s@,
            r matches Err(reason) ==> delimited_refusal(encode_utf8(s@), b'@', reason),
    {
        let b = s.as_bytes();
        proof {
            assert(b@.subrange(0, b@.len() as int) =~= b@);
        }
        match delimited_split(b, 0, b.len(), b'@') {
            Ok(colon) => {
                let mut k: usize = 1;
                while k < colon && user_char(b[k])
                    invariant
                        1 <= k <= colon < b@.len(),
                        forall|t: int| 1 <= t < k ==> is_user_char(#[trigger] b@[t]),
                    decreases colon - k,
                {
                    k += 1;
                }
                let compliant = colon >= 2 && k == colon;
                proof {
                    assert forall|c: int| localpart_ends(b@, c) implies c == colon by {
                        lemma_localpart_end_unique(b@, c, colon as int);
                    }
                    assert(compliant == user_id_compliant(b@));
                }
                Ok(UserId { raw: s.to_owned(), colon, compliant })
            },
            Err(reason) => Err(reason),
        }
    }

    /// The text the user ID was parsed from, unchanged (ID-10).
    pub fn as_str(&self) -> (r: &str)
        ensures
            r@ == self.text(),
    {
        self.raw.as_str()
    }

    /// The bytes of the user ID, sigil included: an acceptable user ID.
    pub fn as_bytes(&self) -> (b: &[u8])
        ensures
            b@ == self@,
            user_id_acceptable(b@),
    {
        proof {
            use_type_invariant(self);
        }
        let text = self.raw.as_str();
        text.as_bytes()
    }

    /// ID-6. Whether the user ID meets the strict grammar.
    pub fn compliant(&self) -> (c: bool)
        ensures
            c == self.spec_compliant(),
            c == user_id_compliant(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.compliant
    }

    /// ID-5. The offset of the `:` that ends the localpart: the localpart is
    /// the bytes from 1 up to it, and the server name is the bytes after it.
    pub fn colon(&self) -> (c: usize)
        ensures
            c == self.spec_colon(),
            localpart_ends(self@, c as int),
            server_name_ok(self@.subrange(c + 1, self@.len() as int)),
    {
        proof {
            use_type_invariant(self);
            lemma_id5_exact_decomposition(encode_utf8(self.raw@), b'@', self.colon as int);
        }
        self.colon
    }
}

impl RoomAlias {
    /// The text the alias was parsed from.
    pub closed spec fn text(self) -> Seq<char> {
        self.raw@
    }

    /// The offset of the `:` that ends the localpart, as [`RoomAlias::colon`]
    /// gives it.
    pub closed spec fn spec_colon(self) -> int {
        self.colon as int
    }

    /// The text is a room alias, split at its first `:`.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        &&& room_alias_ok(encode_utf8(self.raw@))
        &&& localpart_ends(encode_utf8(self.raw@), self.colon as int)
    }

    /// Parses a room alias.
    ///
    /// ID-1, ID-2: the answer is `Ok` exactly when the text's bytes are `#`,
    /// a localpart without `:` or NUL, `:` and a server name, in at most 255
    /// bytes (ID-4). ID-10: the value keeps the text unchanged. ID-3: no
    /// precondition and no panic.
    ///
    /// # Errors
    ///
    /// A reason the text is not a room alias.
    pub fn parse(s: &str) -> (r: Result<RoomAlias, IdError>)
        ensures
            r is Ok <==> room_alias_ok(encode_utf8(s@)),
            r matches Ok(alias) ==> alias.text() == s@,
            r matches Err(reason) ==> delimited_refusal(encode_utf8(s@), b'#', reason),
    {
        let b = s.as_bytes();
        proof {
            assert(b@.subrange(0, b@.len() as int) =~= b@);
        }
        match delimited_split(b, 0, b.len(), b'#') {
            Ok(colon) => Ok(RoomAlias { raw: s.to_owned(), colon }),
            Err(reason) => Err(reason),
        }
    }

    /// The text the alias was parsed from, unchanged (ID-10).
    pub fn as_str(&self) -> (r: &str)
        ensures
            r@ == self.text(),
    {
        self.raw.as_str()
    }

    /// The bytes of the alias, sigil included: a room alias.
    pub fn as_bytes(&self) -> (b: &[u8])
        ensures
            b@ == self@,
            room_alias_ok(b@),
    {
        proof {
            use_type_invariant(self);
        }
        let text = self.raw.as_str();
        text.as_bytes()
    }

    /// ID-5. The offset of the `:` that ends the localpart.
    pub fn colon(&self) -> (c: usize)
        ensures
            c == self.spec_colon(),
            localpart_ends(self@, c as int),
            server_name_ok(self@.subrange(c + 1, self@.len() as int)),
    {
        proof {
            use_type_invariant(self);
            lemma_id5_exact_decomposition(encode_utf8(self.raw@), b'#', self.colon as int);
        }
        self.colon
    }
}

impl RoomId {
    /// The text the room ID was parsed from.
    pub closed spec fn text(self) -> Seq<char> {
        self.raw@
    }

    /// The offset of the `:` that ends the localpart, as [`RoomId::colon`]
    /// gives it.
    pub closed spec fn spec_colon(self) -> Option<usize> {
        self.colon
    }

    /// The text is a room ID, and the split is recorded exactly when the room
    /// ID has a domain.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        &&& room_id_ok(encode_utf8(self.raw@))
        &&& self.colon is Some <==> room_id_has_domain(encode_utf8(self.raw@))
        &&& self.colon matches Some(c) ==> localpart_ends(encode_utf8(self.raw@), c as int)
    }

    /// Parses a room ID.
    ///
    /// ID-1, ID-2: the answer is `Ok` exactly when the text's bytes are a
    /// room ID with a domain, or `!` and one or more bytes that are not NUL,
    /// in at most 255 bytes (ID-4). ID-10: the value keeps the text
    /// unchanged. ID-3: no precondition and no panic.
    ///
    /// # Errors
    ///
    /// A reason the text is not a room ID.
    pub fn parse(s: &str) -> (r: Result<RoomId, IdError>)
        ensures
            r is Ok <==> room_id_ok(encode_utf8(s@)),
            r matches Ok(id) ==> id.text() == s@,
            r matches Err(reason) ==> opaque_refusal(encode_utf8(s@), b'!', reason),
    {
        let b = s.as_bytes();
        proof {
            assert(b@.subrange(0, b@.len() as int) =~= b@);
            if room_id_has_domain(b@) {
                lemma_delimited_is_opaque(b@, b'!');
            }
        }
        match opaque_check(b, 0, b.len(), b'!') {
            Ok(()) => {
                let colon = delimited_split(b, 0, b.len(), b'!').ok();
                Ok(RoomId { raw: s.to_owned(), colon })
            },
            Err(reason) => Err(reason),
        }
    }

    /// The text the room ID was parsed from, unchanged (ID-10).
    pub fn as_str(&self) -> (r: &str)
        ensures
            r@ == self.text(),
    {
        self.raw.as_str()
    }

    /// The bytes of the room ID, sigil included: a room ID.
    pub fn as_bytes(&self) -> (b: &[u8])
        ensures
            b@ == self@,
            room_id_ok(b@),
    {
        proof {
            use_type_invariant(self);
        }
        let text = self.raw.as_str();
        text.as_bytes()
    }

    /// ID-5. The offset of the `:` that ends the localpart, when the room ID
    /// has a domain: when its first `:` is followed by a server name and no
    /// NUL comes before it.
    pub fn colon(&self) -> (r: Option<usize>)
        ensures
            r == self.spec_colon(),
            r is Some <==> room_id_has_domain(self@),
            r matches Some(c) ==> localpart_ends(self@, c as int) && server_name_ok(
                self@.subrange(c + 1, self@.len() as int),
            ),
    {
        proof {
            use_type_invariant(self);
            if let Some(c) = self.colon {
                lemma_id5_exact_decomposition(encode_utf8(self.raw@), b'!', c as int);
            }
        }
        self.colon
    }
}

impl EventId {
    /// The text the event ID was parsed from.
    pub closed spec fn text(self) -> Seq<char> {
        self.raw@
    }

    /// The text is an event ID.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        event_id_ok(encode_utf8(self.raw@))
    }

    /// Parses an event ID.
    ///
    /// ID-1, ID-2: the answer is `Ok` exactly when the text's bytes are `$`
    /// and one or more bytes that are not NUL, in at most 255 bytes (ID-4).
    /// ID-10: the value keeps the text unchanged. ID-3: no precondition and
    /// no panic.
    ///
    /// # Errors
    ///
    /// A reason the text is not an event ID.
    pub fn parse(s: &str) -> (r: Result<EventId, IdError>)
        ensures
            r is Ok <==> event_id_ok(encode_utf8(s@)),
            r matches Ok(id) ==> id.text() == s@,
            r matches Err(reason) ==> opaque_refusal(encode_utf8(s@), b'$', reason),
    {
        let b = s.as_bytes();
        proof {
            assert(b@.subrange(0, b@.len() as int) =~= b@);
        }
        match opaque_check(b, 0, b.len(), b'$') {
            Ok(()) => Ok(EventId { raw: s.to_owned() }),
            Err(reason) => Err(reason),
        }
    }

    /// The text the event ID was parsed from, unchanged (ID-10).
    pub fn as_str(&self) -> (r: &str)
        ensures
            r@ == self.text(),
    {
        self.raw.as_str()
    }

    /// The bytes of the event ID, sigil included: an event ID.
    pub fn as_bytes(&self) -> (b: &[u8])
        ensures
            b@ == self@,
            event_id_ok(b@),
    {
        proof {
            use_type_invariant(self);
        }
        let text = self.raw.as_str();
        text.as_bytes()
    }
}

impl MxcUri {
    /// The text the URI was parsed from.
    pub closed spec fn text(self) -> Seq<char> {
        self.raw@
    }

    /// The offset of the `/` before the media ID, as [`MxcUri::slash`] gives
    /// it.
    pub closed spec fn spec_slash(self) -> int {
        self.slash as int
    }

    /// The text is an `mxc` URI, split at the `/` before its media ID.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        mxc_split(encode_utf8(self.raw@), self.slash as int)
    }

    /// Parses an `mxc://` URI.
    ///
    /// ID-1, ID-2, ID-8: the answer is `Ok` exactly when the text's bytes
    /// are `mxc://`, a server name, `/` and a media ID of one or more bytes
    /// from `A-Z a-z 0-9 _ -`. ID-10: the value keeps the text unchanged.
    /// ID-3: no precondition and no panic.
    ///
    /// # Errors
    ///
    /// [`IdError::Sigil`] when the text does not start with `mxc://`,
    /// [`IdError::NoServerName`] when no `/` follows it,
    /// [`IdError::ServerName`] when what stands before that `/` is no server
    /// name, and otherwise [`IdError::MediaId`].
    #[expect(clippy::collapsible_if, reason = "Verus does not support `if let` chains")]
    pub fn parse(s: &str) -> (r: Result<MxcUri, IdError>)
        ensures
            r is Ok <==> mxc_uri_ok(encode_utf8(s@)),
            r matches Ok(uri) ==> uri.text() == s@,
            r matches Err(reason) ==> mxc_refusal(encode_utf8(s@), reason),
    {
        let b = s.as_bytes();
        let len = b.len();
        proof {
            assert(b@.subrange(0, b@.len() as int) =~= b@);
        }
        if let Some((slash, end)) = mxc_longest(b, 0) {
            if end == len {
                return Ok(MxcUri { raw: s.to_owned(), slash });
            }
        }
        Err(mxc_reason(b))
    }

    /// The text the URI was parsed from, unchanged (ID-10).
    pub fn as_str(&self) -> (r: &str)
        ensures
            r@ == self.text(),
    {
        self.raw.as_str()
    }

    /// ID-8. The offset of the `/` between the server name and the media ID:
    /// the server name is the bytes from 6 up to it, and the media ID is the
    /// bytes after it.
    pub fn slash(&self) -> (q: usize)
        ensures
            q == self.spec_slash(),
            mxc_split(self@, q as int),
    {
        proof {
            use_type_invariant(self);
        }
        self.slash
    }
}

/// The first six powers of ten.
proof fn lemma_pow10_small(n: nat)
    requires
        n <= 5,
    ensures
        n <= 4 ==> pow10(n) <= 10_000,
        pow10(n) <= 100_000,
{
    reveal_with_fuel(pow10, 7);
}

/// An IPv4 literal is also a `dns-name`: digits and dots, at most 15 bytes.
proof fn lemma_ipv4_is_dns_name(h: Seq<u8>)
    requires
        ipv4_literal_ok(h),
    ensures
        dns_name_ok(h),
{
    let (a, b, c) = choose|a: int, b: int, c: int| ipv4_split(h, a, b, c);
    assert forall|k: int| 0 <= k < h.len() implies is_dns_char(#[trigger] h[k]) by {
        if k < a {
            assert(h.subrange(0, a)[k] == h[k]);
        } else if a < k < b {
            assert(h.subrange(a + 1, b)[k - a - 1] == h[k]);
        } else if b < k < c {
            assert(h.subrange(b + 1, c)[k - b - 1] == h[k]);
        } else if c < k {
            assert(h.subrange(c + 1, h.len() as int)[k - c - 1] == h[k]);
        }
    }
}

/// A hostname is a bracketed IPv6 literal or a `dns-name`: the IPv4 form is
/// within the `dns-name` form.
proof fn lemma_host_is_literal_or_dns(h: Seq<u8>)
    requires
        hostname_ok(h),
    ensures
        ipv6_literal_ok(h) || dns_name_ok(h),
{
    if ipv4_literal_ok(h) {
        lemma_ipv4_is_dns_name(h);
    }
}

/// In a server name that starts with `[`, the hostname ends just after the
/// first byte that is no `IPv6char`, and that byte is `]`.
proof fn lemma_bracket_split(s: Seq<u8>, h: int, k: int)
    requires
        server_split(s, h),
        s[0] == b'[',
        1 <= k <= s.len(),
        forall|t: int| 1 <= t < k ==> is_ipv6_char(#[trigger] s[t]),
        k == s.len() || !is_ipv6_char(s[k]),
    ensures
        k < s.len(),
        s[k] == b']',
        h == k + 1,
{
    let host = s.subrange(0, h);
    lemma_host_is_literal_or_dns(host);
    assert(host[0] == s[0]);
    assert(ipv6_literal_ok(host));
    assert(host[h - 1] == s[h - 1]);
    if k < h - 1 {
        assert(host[k] == s[k]);
    }
}

/// In a server name that does not start with `[`, the hostname is the longest
/// run of `dns-char`s at its start.
proof fn lemma_plain_split(s: Seq<u8>, h: int, k: int)
    requires
        server_split(s, h),
        s[0] != b'[',
        0 <= k <= s.len(),
        forall|t: int| 0 <= t < k ==> is_dns_char(#[trigger] s[t]),
        k == s.len() || !is_dns_char(s[k]),
    ensures
        h == k,
{
    let host = s.subrange(0, h);
    lemma_host_is_literal_or_dns(host);
    assert(host[0] == s[0]);
    assert(dns_name_ok(host));
    if k < h {
        assert(host[k] == s[k]);
    }
}

/// An `mxc` URI in `s[start..j]` is at least 8 bytes and starts with
/// `mxc://`.
proof fn lemma_mxc_prefix(s: Seq<u8>, start: int, j: int)
    requires
        0 <= start <= j <= s.len(),
        mxc_uri_ok(s.subrange(start, j)),
    ensures
        j - start >= 8,
        s[start] == b'm',
        s[start + 1] == b'x',
        s[start + 2] == b'c',
        s[start + 3] == b':',
        s[start + 4] == b'/',
        s[start + 5] == b'/',
{
    let x = s.subrange(start, j);
    let q = choose|q: int| mxc_split(x, q);
    assert(x[0] == s[start + 0]);
    assert(x[1] == s[start + 1]);
    assert(x[2] == s[start + 2]);
    assert(x[3] == s[start + 3]);
    assert(x[4] == s[start + 4]);
    assert(x[5] == s[start + 5]);
}

/// The `/` of an `mxc` URI in `s[start..j]` is the first `/` after its
/// `mxc://`, and it comes within 262 bytes, where a search up to `bound`
/// finds it.
proof fn lemma_mxc_slash(s: Seq<u8>, start: int, j: int, q2: int, q: int, bound: int)
    requires
        0 <= start <= j <= s.len(),
        mxc_split(s.subrange(start, j), q2),
        start + 6 <= q <= bound <= s.len(),
        bound == s.len() || bound == start + 6 + 262,
        forall|t: int| start + 6 <= t < q ==> #[trigger] s[t] != b'/',
        q == bound || s[q] == b'/',
    ensures
        q < bound,
        q2 == q - start,
{
    let x = s.subrange(start, j);
    let name = x.subrange(6, q2);
    lemma_server_name_bytes(name);
    assert(x[q2] == s[start + q2]);
    assert forall|t: int| start + 6 <= t < start + q2 implies s[t] != b'/' by {
        assert(name[t - start - 6] == s[t]);
    }
}

/// With the first `/` after `mxc://` at `q` and the media bytes after it
/// running up to `end`, the `mxc` URIs from `start` are those that end after
/// `q + 1` and by `end`, if the bytes before `q` are a server name.
proof fn lemma_mxc_ends(s: Seq<u8>, start: int, j: int, q: int, bound: int, end: int)
    requires
        0 <= start <= j <= s.len(),
        s.len() - start >= 8,
        s[start] == b'm',
        s[start + 1] == b'x',
        s[start + 2] == b'c',
        s[start + 3] == b':',
        s[start + 4] == b'/',
        s[start + 5] == b'/',
        start + 6 <= q < bound <= s.len(),
        bound == s.len() || bound == start + 6 + 262,
        forall|t: int| start + 6 <= t < q ==> #[trigger] s[t] != b'/',
        s[q] == b'/',
        q < end <= s.len(),
        forall|t: int| q < t < end ==> is_media_char(#[trigger] s[t]),
        end == s.len() || !is_media_char(s[end]),
    ensures
        mxc_uri_ok(s.subrange(start, j)) <==> server_name_ok(s.subrange(start + 6, q)) && q + 1 < j
            <= end,
        server_name_ok(s.subrange(start + 6, q)) && q + 1 < j <= end ==> mxc_split(
            s.subrange(start, j),
            q - start,
        ),
{
    let x = s.subrange(start, j);
    if mxc_uri_ok(x) {
        let q2 = choose|q2: int| mxc_split(x, q2);
        lemma_mxc_slash(s, start, j, q2, q, bound);
        assert(x.subrange(6, q2) =~= s.subrange(start + 6, q));
        if j > end {
            assert(x[end - start] == s[end]);
        }
    }
    if server_name_ok(s.subrange(start + 6, q)) && q + 1 < j <= end {
        assert(x.subrange(6, q - start) =~= s.subrange(start + 6, q));
        lemma_server_name_bytes(s.subrange(start + 6, q));
        assert forall|k: int| q - start < k < x.len() implies is_media_char(#[trigger] x[k]) by {
            assert(x[k] == s[start + k]);
        }
        assert(x[0] == s[start + 0]);
        assert(x[1] == s[start + 1]);
        assert(x[2] == s[start + 2]);
        assert(x[3] == s[start + 3]);
        assert(x[4] == s[start + 4]);
        assert(x[5] == s[start + 5]);
        assert(x[q - start] == s[q]);
        assert(mxc_split(x, q - start));
    }
}

/// A server name has one split: its hostname ends in one place only.
pub proof fn lemma_server_split_unique(s: Seq<u8>, h1: int, h2: int)
    requires
        server_split(s, h1),
        server_split(s, h2),
    ensures
        h1 == h2,
{
    let host1 = s.subrange(0, h1);
    let host2 = s.subrange(0, h2);
    lemma_host_is_literal_or_dns(host1);
    lemma_host_is_literal_or_dns(host2);
    assert(host1[0] == s[0]);
    assert(host2[0] == s[0]);
    if h1 < h2 {
        assert(host2[h1] == s[h1]);
        assert(host1[h1 - 1] == s[h1 - 1]);
        assert(host2[h1 - 1] == s[h1 - 1]);
    } else if h2 < h1 {
        assert(host1[h2] == s[h2]);
        assert(host2[h2 - 1] == s[h2 - 1]);
        assert(host1[h2 - 1] == s[h2 - 1]);
    }
}

/// A server name is one to 261 bytes, each a server byte, and it starts with a
/// `dns-char` or `[`.
pub proof fn lemma_server_name_bytes(s: Seq<u8>)
    requires
        server_name_ok(s),
    ensures
        1 <= s.len() <= 261,
        is_dns_char(s[0]) || s[0] == b'[',
        forall|k: int| 0 <= k < s.len() ==> is_server_byte(#[trigger] s[k]),
{
    let h = choose|h: int| server_split(s, h);
    let host = s.subrange(0, h);
    lemma_host_is_literal_or_dns(host);
    assert(host[0] == s[0]);
    assert forall|k: int| 0 <= k < s.len() implies is_server_byte(#[trigger] s[k]) by {
        if k < h {
            assert(host[k] == s[k]);
        } else if k > h {
            assert(s.subrange(h + 1, s.len() as int)[k - h - 1] == s[k]);
        }
    }
}

/// The localpart of an identifier ends in one place only: at its first `:`.
pub proof fn lemma_localpart_end_unique(s: Seq<u8>, c1: int, c2: int)
    requires
        localpart_ends(s, c1),
        localpart_ends(s, c2),
    ensures
        c1 == c2,
{
}

/// An identifier with a localpart and a server name is also a sigil and an
/// opaque part: it has no NUL.
pub proof fn lemma_delimited_is_opaque(s: Seq<u8>, sigil: u8)
    requires
        delimited_ok(s, sigil),
    ensures
        opaque_ok(s, sigil),
{
    let c = choose|c: int| #[trigger]
        localpart_ends(s, c) && server_name_ok(s.subrange(c + 1, s.len() as int));
    let name = s.subrange(c + 1, s.len() as int);
    lemma_server_name_bytes(name);
    assert forall|k: int| 1 <= k < s.len() implies #[trigger] s[k] != 0 by {
        if k > c {
            assert(name[k - c - 1] == s[k]);
        }
    }
}

/// ID-4. Length limits: an accepted user ID, room alias, event ID or room ID
/// is at most 255 bytes.
pub proof fn lemma_id4_length_limits(s: Seq<u8>)
    requires
        user_id_acceptable(s) || room_alias_ok(s) || event_id_ok(s) || room_id_ok(s),
    ensures
        s.len() <= 255,
{
}

/// ID-5. Exact decomposition: an identifier with a localpart and a server
/// name is its sigil, the localpart, `:` and the server name, the split is at
/// its first `:`, and it has no other split.
pub proof fn lemma_id5_exact_decomposition(s: Seq<u8>, sigil: u8, c: int)
    requires
        delimited_ok(s, sigil),
        localpart_ends(s, c),
    ensures
        s == seq![sigil] + s.subrange(1, c) + seq![b':'] + s.subrange(c + 1, s.len() as int),
        server_name_ok(s.subrange(c + 1, s.len() as int)),
        forall|k: int| 1 <= k < c ==> #[trigger] s[k] != b':',
        forall|c2: int| localpart_ends(s, c2) ==> c2 == c,
{
    assert(s =~= seq![sigil] + s.subrange(1, c) + seq![b':'] + s.subrange(c + 1, s.len() as int));
}

/// ID-6. Compliance flag: a compliant user ID is an acceptable one whose
/// localpart is not empty and has only `user_id_char`s, and the strict
/// grammar is within the accepted one.
pub proof fn lemma_id6_compliant_localpart(s: Seq<u8>, c: int)
    requires
        user_id_acceptable(s),
        localpart_ends(s, c),
    ensures
        user_id_compliant(s) <==> c >= 2 && forall|k: int|
            1 <= k < c ==> is_user_char(#[trigger] s[k]),
        user_id_compliant(s) ==> user_id_acceptable(s),
{
}

/// ID-7. Server names: an IPv4 literal is four numbers of at most 255 between
/// dots, it is also a `dns-name`, and a server name's port is at most 65535.
pub proof fn lemma_id7_ipv4_octets_and_port(s: Seq<u8>, h: int)
    requires
        server_split(s, h),
    ensures
        h < s.len() ==> 0 <= decimal_value(s.subrange(h + 1, s.len() as int)) <= 65535,
        ipv4_literal_ok(s.subrange(0, h)) ==> dns_name_ok(s.subrange(0, h)) && exists|
            a: int,
            b: int,
            c: int,
        |
            #![trigger ipv4_split(s.subrange(0, h), a, b, c)]
            {
                let host = s.subrange(0, h);
                &&& ipv4_split(host, a, b, c)
                &&& decimal_value(host.subrange(0, a)) <= 255
                &&& decimal_value(host.subrange(a + 1, b)) <= 255
                &&& decimal_value(host.subrange(b + 1, c)) <= 255
                &&& decimal_value(host.subrange(c + 1, h)) <= 255
            },
{
    if h < s.len() {
        lemma_decimal_bound(s.subrange(h + 1, s.len() as int));
    }
    let host = s.subrange(0, h);
    if ipv4_literal_ok(host) {
        lemma_ipv4_is_dns_name(host);
        let (a, b, c) = choose|a: int, b: int, c: int| ipv4_split(host, a, b, c);
        assert(ipv4_split(host, a, b, c));
    }
}

/// The number a run of digits writes is not negative and below ten to its
/// length.
proof fn lemma_decimal_bound(d: Seq<u8>)
    requires
        all_digits(d),
    ensures
        0 <= decimal_value(d) < pow10(d.len()),
    decreases d.len(),
{
    if d.len() > 0 {
        let rest = d.drop_last();
        assert forall|k: int| 0 <= k < rest.len() implies is_digit(#[trigger] rest[k]) by {
            assert(rest[k] == d[k]);
        }
        lemma_decimal_bound(rest);
        assert(is_digit(d[d.len() - 1]));
    }
}

/// ID-8. `mxc`: an `mxc` URI is `mxc://`, a server name, `/` and a media ID
/// that is not empty, and it is split in one place only.
pub proof fn lemma_id8_mxc_shape(s: Seq<u8>, q: int)
    requires
        mxc_split(s, q),
    ensures
        s == seq![b'm', b'x', b'c', b':', b'/', b'/'] + s.subrange(6, q) + seq![b'/'] + s.subrange(
            q + 1,
            s.len() as int,
        ),
        server_name_ok(s.subrange(6, q)),
        s.subrange(q + 1, s.len() as int).len() >= 1,
        forall|q2: int| mxc_split(s, q2) ==> q2 == q,
{
    assert(s =~= seq![b'm', b'x', b'c', b':', b'/', b'/'] + s.subrange(6, q) + seq![b'/']
        + s.subrange(q + 1, s.len() as int));
    assert forall|q2: int| mxc_split(s, q2) implies q2 == q by {
        let name = s.subrange(6, q);
        let name2 = s.subrange(6, q2);
        lemma_server_name_bytes(name);
        lemma_server_name_bytes(name2);
        if q2 < q {
            assert(name[q2 - 6] == s[q2]);
        } else if q < q2 {
            assert(name2[q - 6] == s[q]);
        }
    }
}

/// ID-10. Identifier round trip, for server names: the text of a
/// `ServerName` is a server name, so `parse` accepts it again, and its split
/// is the only one, so the value `parse` then builds has the same text and the
/// same split.
pub proof fn lemma_id10_server_name_round_trip(tracked name: &ServerName)
    ensures
        server_name_ok(name@),
        forall|h: int| server_split(name@, h) ==> h == name.spec_host_len(),
{
    use_type_invariant(name);
    assert forall|h: int| server_split(name@, h) implies h == name.spec_host_len() by {
        lemma_server_split_unique(name@, h, name.host_len as int);
    }
}

/// ID-10. Identifier round trip, for user IDs: the text of a `UserId` is an
/// acceptable user ID, so `parse` accepts it again, and the split and the
/// compliance flag are functions of the text.
pub proof fn lemma_id10_user_id_round_trip(tracked id: &UserId)
    ensures
        user_id_acceptable(id@),
        forall|c: int| localpart_ends(id@, c) ==> c == id.spec_colon(),
        id.spec_compliant() == user_id_compliant(id@),
{
    use_type_invariant(id);
}

/// ID-10. Identifier round trip, for room aliases.
pub proof fn lemma_id10_room_alias_round_trip(tracked alias: &RoomAlias)
    ensures
        room_alias_ok(alias@),
        forall|c: int| localpart_ends(alias@, c) ==> c == alias.spec_colon(),
{
    use_type_invariant(alias);
}

/// ID-10. Identifier round trip, for room IDs.
pub proof fn lemma_id10_room_id_round_trip(tracked id: &RoomId)
    ensures
        room_id_ok(id@),
        id.spec_colon() is Some <==> room_id_has_domain(id@),
        forall|c: int|
            room_id_has_domain(id@) && localpart_ends(id@, c) ==> id.spec_colon() == Some(
                c as usize,
            ),
{
    use_type_invariant(id);
}

/// ID-10. Identifier round trip, for event IDs.
pub proof fn lemma_id10_event_id_round_trip(tracked id: &EventId)
    ensures
        event_id_ok(id@),
{
    use_type_invariant(id);
}

/// ID-10. Identifier round trip, for `mxc` URIs.
pub proof fn lemma_id10_mxc_uri_round_trip(tracked uri: &MxcUri)
    ensures
        mxc_uri_ok(uri@),
        forall|q: int| mxc_split(uri@, q) ==> q == uri.spec_slash(),
{
    use_type_invariant(uri);
    lemma_id8_mxc_shape(uri@, uri.slash as int);
}

} // verus!
