// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the redactor looks for: the kinds, the grammar of each, the known
//! server names, and for each kind the longest match at a position.
#![expect(
    clippy::manual_range_contains,
    reason = "the comparisons are the grammar's ranges, written as its spec functions write them"
)]

#[cfg(verus_only)]
use crate::ids::{
    delimited_ok, dns_name_ok, ipv6_literal_ok, is_dns_char, is_ipv6_char, is_server_byte,
    lemma_delimited_is_opaque, lemma_localpart_end_unique, lemma_server_name_bytes, localpart_ends,
    mxc_uri_ok, opaque_ok, room_alias_ok, room_id_has_domain, server_name_ok, user_id_acceptable,
};
use crate::ids::{digit, dns_char, mxc_longest, server_name_split};
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::encode_utf8;

verus! {

/// LR-11. A byte of a percent-encoded identifier after its escaped sigil: a
/// visible ASCII byte other than `/`, `?`, `#`, `<`, `>` and `"`. Every byte
/// a request path carries as itself is one (ruma-common 0.21.0 encodes a path
/// segment with `PATH_PERCENT_ENCODE_SET`, which leaves `&` and `'` as they
/// are), and so is the `%` of an escape.
pub open spec fn is_segment_byte(b: u8) -> bool {
    0x21 <= b <= 0x7e && b != b'/' && b != b'?' && b != b'#' && b != b'<' && b != b'>' && b != b'"'
}

/// The percent-encoded form of an identifier, as request paths carry it: the
/// escape `%` `hi` `lo` of its sigil, and one or more segment bytes.
pub open spec fn encoded_ok(s: Seq<u8>, hi: u8, lo: u8) -> bool {
    &&& s.len() >= 4
    &&& s[0] == b'%'
    &&& s[1] == hi
    &&& s[2] == lo
    &&& forall|k: int| 3 <= k < s.len() ==> is_segment_byte(#[trigger] s[k])
}

/// LR-9. A byte that ends the span of an opaque ID: a space, or a control
/// byte (`0x00` to `0x1F`, and `0x7F`).
pub open spec fn is_span_end(b: u8) -> bool {
    b <= 0x20 || b == 0x7f
}

/// LR-9. The span of an opaque ID, which is an event ID or a room ID without
/// a domain: `sigil` and one or more bytes, none of them a space or a control
/// byte, in at most 255 bytes. It is the opaque form of [`crate::ids`] cut
/// at the first such byte.
pub open spec fn opaque_span_ok(s: Seq<u8>, sigil: u8) -> bool {
    &&& 2 <= s.len() <= 255
    &&& s[0] == sigil
    &&& forall|k: int| 1 <= k < s.len() ==> !is_span_end(#[trigger] s[k])
}

/// A byte of an `access_token=` value: a visible ASCII byte that does not end
/// a query value.
pub open spec fn is_token_byte(b: u8) -> bool {
    0x21 <= b <= 0x7e && b != b'&' && b != b'#' && b != b'<' && b != b'>' && b != b'"' && b != b'\''
}

/// `s` starts with `access_token=`.
pub open spec fn token_key_at(s: Seq<u8>) -> bool {
    &&& s.len() >= 13
    &&& s[0] == b'a'
    &&& s[1] == b'c'
    &&& s[2] == b'c'
    &&& s[3] == b'e'
    &&& s[4] == b's'
    &&& s[5] == b's'
    &&& s[6] == b'_'
    &&& s[7] == b't'
    &&& s[8] == b'o'
    &&& s[9] == b'k'
    &&& s[10] == b'e'
    &&& s[11] == b'n'
    &&& s[12] == b'='
}

/// The secret pattern for an access token in a query: `access_token=` and one
/// or more token bytes.
pub open spec fn token_ok(s: Seq<u8>) -> bool {
    &&& token_key_at(s)
    &&& s.len() >= 14
    &&& forall|k: int| 13 <= k < s.len() ==> is_token_byte(#[trigger] s[k])
}

/// `b` in lower case, if it is an ASCII capital; otherwise `b`.
pub open spec fn ascii_lower(b: u8) -> u8 {
    if b'A' <= b <= b'Z' {
        (b + 32) as u8
    } else {
        b
    }
}

/// LR-12. `s` starts with the name `authorization`, in any ASCII case.
pub open spec fn auth_name_at(s: Seq<u8>) -> bool {
    &&& s.len() >= 13
    &&& ascii_lower(s[0]) == b'a'
    &&& ascii_lower(s[1]) == b'u'
    &&& ascii_lower(s[2]) == b't'
    &&& ascii_lower(s[3]) == b'h'
    &&& ascii_lower(s[4]) == b'o'
    &&& ascii_lower(s[5]) == b'r'
    &&& ascii_lower(s[6]) == b'i'
    &&& ascii_lower(s[7]) == b'z'
    &&& ascii_lower(s[8]) == b'a'
    &&& ascii_lower(s[9]) == b't'
    &&& ascii_lower(s[10]) == b'i'
    &&& ascii_lower(s[11]) == b'o'
    &&& ascii_lower(s[12]) == b'n'
}

/// LR-12. Optional whitespace, as HTTP writes it between a field's `:` and
/// its value: a space or a horizontal tab.
pub open spec fn is_ows(b: u8) -> bool {
    b == b' ' || b == 0x09
}

/// LR-12. A byte that may stand between the name `authorization` and its
/// `:`: a `"` or a `'`, which close a quoted name as JSON and Rust's `Debug`
/// of a header map write it, a `\`, which escapes such a quote when the text
/// is quoted again, and optional whitespace.
pub open spec fn is_name_close(b: u8) -> bool {
    b == b'"' || b == b'\'' || b == b'\\' || is_ows(b)
}

/// LR-12. A byte of an `Authorization` header's value: printable ASCII or a
/// horizontal tab, other than `<` and `>`.
pub open spec fn is_auth_byte(b: u8) -> bool {
    (0x20 <= b <= 0x7e || b == 0x09) && b != b'<' && b != b'>'
}

/// LR-12. In `s`, which starts with the name, the `:` after the name is at
/// `c` and the value starts at `v`: only bytes that close a name stand
/// between the name and `c`, and only optional whitespace between `c` and
/// `v`.
pub open spec fn auth_colon_at(s: Seq<u8>, c: int, v: int) -> bool {
    &&& 13 <= c < v
    &&& forall|k: int| 13 <= k < c ==> is_name_close(#[trigger] s[k])
    &&& s[c] == b':'
    &&& forall|k: int| c < k < v ==> is_ows(#[trigger] s[k])
}

/// LR-12. The value of the header in `s` starts at `v`: after the name come
/// bytes that close it, one `:` and optional whitespace; the byte at `v` is
/// not whitespace; and the value runs over header bytes to the end of `s`.
pub open spec fn auth_value_at(s: Seq<u8>, v: int) -> bool {
    &&& 14 <= v < s.len()
    &&& exists|c: int| #[trigger] auth_colon_at(s, c, v)
    &&& !is_ows(s[v])
    &&& forall|k: int| v <= k < s.len() ==> is_auth_byte(#[trigger] s[k])
}

/// LR-12. The secret pattern for an `Authorization` header, as a request
/// writes it and as JSON and Rust's `Debug` print it: the name in any ASCII
/// case, any bytes that close a quoted name, `:`, optional whitespace (spaces
/// and tabs), and a value of one or more header bytes that does not start
/// with whitespace and runs to the end of the line. The match starts at the
/// name, so a quote before it is no part of it.
pub open spec fn auth_ok(s: Seq<u8>) -> bool {
    &&& auth_name_at(s)
    &&& exists|v: int| auth_value_at(s, v)
}

/// LR-4. What a secret pattern matches: an `access_token=` value with its
/// name, or an `Authorization` header with its name.
pub open spec fn secret_ok(s: Seq<u8>) -> bool {
    token_ok(s) || auth_ok(s)
}

/// The bytes of `:example.org`.
pub open spec fn colon_example_org() -> Seq<u8> {
    seq![b':', b'e', b'x', b'a', b'm', b'p', b'l', b'e', b'.', b'o', b'r', b'g']
}

/// The word `authorization`, in lower case as Rust's `Debug` of a header map
/// prints it.
pub open spec fn authorization_lower() -> Seq<u8> {
    seq![b'a', b'u', b't', b'h', b'o', b'r', b'i', b'z', b'a', b't', b'i', b'o', b'n']
}

/// The word `Authorization`, as a request line writes it.
pub open spec fn authorization_title() -> Seq<u8> {
    seq![b'A', b'u', b't', b'h', b'o', b'r', b'i', b'z', b'a', b't', b'i', b'o', b'n']
}

/// The bytes of `Bearer syt_secret`.
pub open spec fn bearer_secret() -> Seq<u8> {
    seq![
        b'B',
        b'e',
        b'a',
        b'r',
        b'e',
        b'r',
        b' ',
        b's',
        b'y',
        b't',
        b'_',
        b's',
        b'e',
        b'c',
        b'r',
        b'e',
        b't',
    ]
}

/// The bytes of `access_token=`.
pub open spec fn access_token_key() -> Seq<u8> {
    seq![b'a', b'c', b'c', b'e', b's', b's', b'_', b't', b'o', b'k', b'e', b'n', b'=']
}

/// LR-8. A hostname byte: `A-Z a-z 0-9 - .`.
pub open spec fn is_host_byte(b: u8) -> bool {
    is_dns_char(b)
}

/// LR-8. An admissible known server name: a `dns-name` that contains a `.`,
/// or a bracketed IPv6 literal.
pub open spec fn admissible(n: Seq<u8>) -> bool {
    (dns_name_ok(n) && exists|k: int| 0 <= k < n.len() && #[trigger] n[k] == b'.')
        || ipv6_literal_ok(n)
}

/// Every name of `known` is admissible.
pub open spec fn all_admissible(known: Seq<Seq<u8>>) -> bool {
    forall|n: int| 0 <= n < known.len() ==> admissible(#[trigger] known[n])
}

/// `n` with its ASCII capitals in lower case.
pub open spec fn lowered(n: Seq<u8>) -> Seq<u8> {
    Seq::new(n.len(), |k: int| ascii_lower(n[k]))
}

/// LR-8. The names [`KnownServers::new`] keeps of `names`: the admissible
/// ones, in order, in lower case.
pub open spec fn kept_of(names: Seq<Seq<u8>>) -> Seq<Seq<u8>>
    decreases names.len(),
{
    if names.len() == 0 {
        Seq::empty()
    } else if admissible(names.last()) {
        kept_of(names.drop_last()).push(lowered(names.last()))
    } else {
        kept_of(names.drop_last())
    }
}

/// The bytes of each of `names`.
pub open spec fn name_bytes(names: Seq<String>) -> Seq<Seq<u8>> {
    Seq::new(names.len(), |k: int| encode_utf8(names[k]@))
}

/// LR-8. `w` equals the lower-case name `n` when ASCII case is ignored.
pub open spec fn same_folded(w: Seq<u8>, n: Seq<u8>) -> bool {
    &&& w.len() == n.len()
    &&& forall|k: int| 0 <= k < w.len() ==> ascii_lower(#[trigger] w[k]) == n[k]
}

/// LR-8. `s[i..e]` equals one of the names of `known` when ASCII case is
/// ignored.
pub open spec fn name_at(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int) -> bool {
    exists|n: int| 0 <= n < known.len() && same_folded(s.subrange(i, e), #[trigger] known[n])
}

/// What a kind other than `Server` matches: the kind's grammar of
/// [`crate::ids`], or its percent-encoded form, or a secret pattern. LR-9: of
/// an opaque ID, which is an event ID or a room ID without a domain, the
/// match is the span, which ends at the first space or control byte; a room
/// ID with a domain keeps its grammar.
pub open spec fn free_ok(kind: Kind, s: Seq<u8>) -> bool {
    match kind {
        Kind::User => user_id_acceptable(s) || encoded_ok(s, b'4', b'0'),
        Kind::Room => room_id_has_domain(s) || opaque_span_ok(s, b'!') || encoded_ok(s, b'2', b'1'),
        Kind::Alias => room_alias_ok(s) || encoded_ok(s, b'2', b'3'),
        Kind::Event => opaque_span_ok(s, b'$') || encoded_ok(s, b'2', b'4'),
        Kind::Mxc => mxc_uri_ok(s),
        Kind::Secret => secret_ok(s),
        Kind::Server => false,
    }
}

/// `s[i..e]` is a match of `kind`, a kind other than `Server`.
pub open spec fn free_at(s: Seq<u8>, i: int, e: int, kind: Kind) -> bool {
    0 <= i < e <= s.len() && free_ok(kind, s.subrange(i, e))
}

/// A match of a kind other than `Server` starts at `j`.
pub open spec fn starts_free(s: Seq<u8>, j: int) -> bool {
    exists|e: int, kind: Kind| free_at(s, j, e, kind)
}

/// A name of `known` occurs at `j`, at a boundary or not.
pub open spec fn starts_name(s: Seq<u8>, known: Seq<Seq<u8>>, j: int) -> bool {
    exists|e: int| j < e <= s.len() && #[trigger] name_at(s, known, j, e)
}

/// LR-8. The boundary before a known server name at `i`: the start of the
/// input, a byte that is no hostname byte, or the end of the span before it
/// (`fresh`).
pub open spec fn left_ok(s: Seq<u8>, i: int, fresh: bool) -> bool {
    i == 0 || fresh || !is_host_byte(s[i - 1])
}

/// LR-8. The boundary after a known server name that ends at `e`: the end of
/// the input, a byte that is no hostname byte, or the start of another match
/// or known name.
pub open spec fn right_ok(s: Seq<u8>, known: Seq<Seq<u8>>, e: int) -> bool {
    e == s.len() || !is_host_byte(s[e]) || starts_free(s, e) || starts_name(s, known, e)
}

/// LR-8. `s[i..e]` is a match of kind `Server`: a known name, ASCII case
/// ignored, between two boundaries.
pub open spec fn server_at(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int, fresh: bool) -> bool {
    &&& 0 <= i < e <= s.len()
    &&& name_at(s, known, i, e)
    &&& left_ok(s, i, fresh)
    &&& right_ok(s, known, e)
}

/// `s[i..e]` is a match of `kind`. `fresh` says that a span ends at `i`.
pub open spec fn match_at(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    i: int,
    e: int,
    kind: Kind,
    fresh: bool,
) -> bool {
    if kind is Server {
        server_at(s, known, i, e, fresh)
    } else {
        free_at(s, i, e, kind)
    }
}

/// `r` is the end of the longest match of `kind` at `i`, or `None` when
/// `kind` has no match there.
pub open spec fn kind_longest(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    i: int,
    kind: Kind,
    fresh: bool,
    r: Option<usize>,
) -> bool {
    match r {
        Some(m) => match_at(s, known, i, m as int, kind, fresh) && forall|e: int|
            e > m ==> !#[trigger] match_at(s, known, i, e, kind, fresh),
        None => forall|e: int| !#[trigger] match_at(s, known, i, e, kind, fresh),
    }
}

/// The views of a list of byte vectors.
pub open spec fn views(v: Seq<Vec<u8>>) -> Seq<Seq<u8>> {
    Seq::new(v.len(), |k: int| v[k]@)
}

/// What a span holds. The word in a placeholder is the kind's name in lower
/// case: `user`, `room`, `alias`, `event`, `mxc`, `secret`, `server`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A user ID, compliant or historical, or its percent-encoded form.
    User,
    /// A room ID, with or without a domain, or its percent-encoded form.
    Room,
    /// A room alias, or its percent-encoded form.
    Alias,
    /// An event ID, or its percent-encoded form.
    Event,
    /// An `mxc://` URI.
    Mxc,
    /// An `Authorization` header or an `access_token=` value, with its name.
    Secret,
    /// A known server name.
    Server,
}

/// The server names the redactor looks for: each account's homeserver host
/// and the server part of each account's own user ID, as the logging layer
/// passes them. Only admissible names are kept, in lower case (LR-8).
pub struct KnownServers {
    names: Vec<Vec<u8>>,
}

impl KnownServers {
    /// The kept names, in order.
    pub closed spec fn kept(self) -> Seq<Seq<u8>> {
        views(self.names@)
    }

    /// Every kept name is admissible.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        all_admissible(views(self.names@))
    }

    /// Keeps the admissible names of `names`, in lower case.
    ///
    /// LR-8: the kept names are exactly the names of `names` that are a
    /// `dns-name` with a `.` or a bracketed IPv6 literal, in the same order,
    /// with ASCII capitals in lower case. A name with a port, a name without
    /// a `.` and any other text are dropped. LR-7: no precondition and no
    /// panic.
    pub fn new(names: &[String]) -> (r: KnownServers)
        ensures
            r.kept() == kept_of(name_bytes(names@)),
    {
        let mut kept: Vec<Vec<u8>> = Vec::new();
        let ghost all = name_bytes(names@);
        let mut k: usize = 0;
        while k < names.len()
            invariant
                k <= names@.len(),
                all == name_bytes(names@),
                views(kept@) == kept_of(all.take(k as int)),
                all_admissible(views(kept@)),
            decreases names@.len() - k,
        {
            let name = names[k].as_str();
            let bytes = name.as_bytes();
            proof {
                assert(all.take(k + 1).drop_last() =~= all.take(k as int));
                assert(all.take(k + 1).last() == bytes@);
            }
            if is_admissible(bytes) {
                let mut low: Vec<u8> = Vec::new();
                let mut t: usize = 0;
                while t < bytes.len()
                    invariant
                        t <= bytes@.len(),
                        low@ == lowered(bytes@).take(t as int),
                    decreases bytes@.len() - t,
                {
                    low.push(lower(bytes[t]));
                    proof {
                        assert(low@ =~= lowered(bytes@).take(t + 1));
                    }
                    t += 1;
                }
                proof {
                    assert(lowered(bytes@).take(t as int) =~= lowered(bytes@));
                    lemma_lowered_admissible(bytes@);
                    assert(views(kept@.push(low)) =~= views(kept@).push(low@));
                }
                kept.push(low);
            }
            k += 1;
        }
        proof {
            assert(all.take(k as int) =~= all);
        }
        KnownServers { names: kept }
    }

    /// How many names are kept.
    pub(crate) fn count(&self) -> (n: usize)
        ensures
            n == self.kept().len(),
            all_admissible(self.kept()),
    {
        proof {
            use_type_invariant(self);
        }
        self.names.len()
    }

    /// The `n`-th kept name.
    pub(crate) fn name(&self, n: usize) -> (r: &[u8])
        requires
            n < self.kept().len(),
        ensures
            r@ == self.kept()[n as int],
    {
        self.names.as_slice()[n].as_slice()
    }
}

/// `b` in lower case.
pub(crate) fn lower(b: u8) -> (r: u8)
    ensures
        r == ascii_lower(b),
{
    if b'A' <= b && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// Whether `b` is the bytes of an admissible known server name.
fn is_admissible(b: &[u8]) -> (r: bool)
    ensures
        r == admissible(b@),
{
    let len = b.len();
    if len == 0 {
        return false;
    }
    if b[0] == b'[' {
        if len < 4 || len > 47 || b[len - 1] != b']' {
            return false;
        }
        let mut k: usize = 1;
        while k < len - 1
            invariant
                1 <= k <= len - 1,
                4 <= len == b@.len() <= 47,
                b@[0] == b'[',
                b@[len - 1] == b']',
                forall|t: int| 1 <= t < k ==> is_ipv6_char(#[trigger] b@[t]),
            decreases len - k,
        {
            if !ipv6_byte(b[k]) {
                return false;
            }
            k += 1;
        }
        true
    } else {
        if len > 255 {
            return false;
        }
        let mut dot = false;
        let mut k: usize = 0;
        while k < len
            invariant
                k <= len == b@.len(),
                1 <= len <= 255,
                b@[0] != b'[',
                forall|t: int| 0 <= t < k ==> is_dns_char(#[trigger] b@[t]),
                dot <==> exists|t: int| 0 <= t < k && #[trigger] b@[t] == b'.',
            decreases len - k,
        {
            if !dns_char(b[k]) {
                return false;
            }
            let ghost before = dot;
            if b[k] == b'.' {
                dot = true;
            }
            proof {
                if dot {
                    if before {
                        let t = choose|t: int| 0 <= t < k && #[trigger] b@[t] == b'.';
                        assert(0 <= t < k + 1 && b@[t] == b'.');
                    } else {
                        assert(0 <= k < k + 1 && b@[k as int] == b'.');
                    }
                } else {
                    assert forall|t: int| 0 <= t < k + 1 implies #[trigger] b@[t] != b'.' by {
                        if t < k {
                        }
                    }
                }
            }
            k += 1;
        }
        dot
    }
}

/// Whether `b` is an `IPv6char`.
fn ipv6_byte(b: u8) -> (r: bool)
    ensures
        r == is_ipv6_char(b),
{
    digit(b) || (b'A' <= b && b <= b'F') || (b'a' <= b && b <= b'f') || b == b':' || b == b'.'
}

/// Whether `b` can occur in a server name.
fn server_byte(b: u8) -> (r: bool)
    ensures
        r == is_server_byte(b),
{
    dns_char(b) || ipv6_byte(b) || b == b'[' || b == b']'
}

/// Whether `b` is a segment byte.
fn segment_byte(b: u8) -> (r: bool)
    ensures
        r == is_segment_byte(b),
{
    0x21 <= b && b <= 0x7e && b != b'/' && b != b'?' && b != b'#' && b != b'<' && b != b'>' && b
        != b'"'
}

/// Whether `b` is a token byte.
fn token_byte(b: u8) -> (r: bool)
    ensures
        r == is_token_byte(b),
{
    0x21 <= b && b <= 0x7e && b != b'&' && b != b'#' && b != b'<' && b != b'>' && b != b'"' && b
        != b'\''
}

/// Whether `b` is a byte of a header value.
fn auth_byte(b: u8) -> (r: bool)
    ensures
        r == is_auth_byte(b),
{
    ((0x20 <= b && b <= 0x7e) || b == 0x09) && b != b'<' && b != b'>'
}

/// Whether `b` is optional whitespace.
fn ows(b: u8) -> (r: bool)
    ensures
        r == is_ows(b),
{
    b == b' ' || b == 0x09
}

/// Whether `b` may close a quoted name before its `:`.
fn name_close(b: u8) -> (r: bool)
    ensures
        r == is_name_close(b),
{
    b == b'"' || b == b'\'' || b == b'\\' || ows(b)
}

/// A class of bytes that a match of an unbounded kind runs over to its end:
/// the segment bytes of an encoded form, the bytes of an `access_token=`
/// value, and the bytes of an `Authorization` value.
#[derive(Clone, Copy)]
pub(crate) enum Class {
    /// [`is_segment_byte`].
    Segment,
    /// [`is_token_byte`].
    Token,
    /// [`is_auth_byte`].
    Auth,
}

/// `b` is a byte of class `c`.
pub(crate) open spec fn in_class(c: Class, b: u8) -> bool {
    match c {
        Class::Segment => is_segment_byte(b),
        Class::Token => is_token_byte(b),
        Class::Auth => is_auth_byte(b),
    }
}

/// The run of class `c` that starts at `x` in `s` ends at `r`: every byte
/// from `x` up to `r` is of the class, and `r` is the end of `s` or a byte
/// that is not.
pub(crate) open spec fn run_ends(s: Seq<u8>, c: Class, x: int, r: int) -> bool {
    &&& 0 <= x <= r <= s.len()
    &&& forall|t: int| x <= t < r ==> in_class(c, #[trigger] s[t])
    &&& r == s.len() || !in_class(c, s[r])
}

/// A run of one class found earlier, from `from` up to `to`.
#[derive(Clone, Copy)]
struct Run {
    from: usize,
    to: usize,
}

/// The last run of each class found in a value, so that a position inside it
/// is answered without reading the run again. A span grows over every match
/// that starts inside it (LR-10), so the scan asks for the longest match at
/// every position of a span; without these, a value such as `%40` repeated
/// would have its run read again at each `%`, in time quadratic in its
/// length. With them each byte of a run is read a bounded number of times.
pub(crate) struct Runs {
    segment: Run,
    token: Run,
    auth: Run,
}

impl Runs {
    /// Each run recorded is a run of its class in `s`.
    pub(crate) closed spec fn ok(self, s: Seq<u8>) -> bool {
        &&& run_ends(s, Class::Segment, self.segment.from as int, self.segment.to as int)
        &&& run_ends(s, Class::Token, self.token.from as int, self.token.to as int)
        &&& run_ends(s, Class::Auth, self.auth.from as int, self.auth.to as int)
    }

    /// No run recorded yet, for the value `b`.
    pub(crate) fn new(b: &[u8]) -> (r: Runs)
        ensures
            r.ok(b@),
    {
        let len = b.len();
        Runs {
            segment: Run { from: len, to: len },
            token: Run { from: len, to: len },
            auth: Run { from: len, to: len },
        }
    }

    /// Where the run of class `c` that starts at `x` ends, read from the run
    /// recorded for the class when `x` lies in it or reaches it.
    fn end(&mut self, b: &[u8], c: Class, x: usize) -> (r: usize)
        requires
            old(self).ok(b@),
            x <= b@.len(),
        ensures
            final(self).ok(b@),
            run_ends(b@, c, x as int, r as int),
    {
        let run = match c {
            Class::Segment => self.segment,
            Class::Token => self.token,
            Class::Auth => self.auth,
        };
        if run.from <= x && x <= run.to {
            return run.to;
        }
        let len = b.len();
        let mut k = x;
        while k < len && k != run.from && class_byte(c, b[k])
            invariant
                x <= k <= len == b@.len(),
                forall|t: int| x <= t < k ==> in_class(c, #[trigger] b@[t]),
                run_ends(b@, c, run.from as int, run.to as int),
            decreases len - k,
        {
            k += 1;
        }
        if k == run.from {
            k = run.to;
        }
        let found = Run { from: x, to: k };
        match c {
            Class::Segment => self.segment = found,
            Class::Token => self.token = found,
            Class::Auth => self.auth = found,
        }
        k
    }
}

/// Whether `b` is a byte of class `c`.
fn class_byte(c: Class, b: u8) -> (r: bool)
    ensures
        r == in_class(c, b),
{
    match c {
        Class::Segment => segment_byte(b),
        Class::Token => token_byte(b),
        Class::Auth => auth_byte(b),
    }
}

/// The end of the longest text at `i` that is `sigil`, a localpart, `:` and a
/// server name in at most 255 bytes.
fn longest_delimited(b: &[u8], i: usize, Ghost(sigil): Ghost<u8>) -> (r: Option<usize>)
    requires
        i < b@.len(),
        b@[i as int] == sigil,
    ensures
        r is None ==> forall|e: int|
            i < e <= b@.len() ==> !delimited_ok(#[trigger] b@.subrange(i as int, e), sigil),
        r matches Some(m) ==> i < m <= b@.len() && delimited_ok(
            b@.subrange(i as int, m as int),
            sigil,
        ) && forall|e: int|
            m < e <= b@.len() ==> !delimited_ok(#[trigger] b@.subrange(i as int, e), sigil),
{
    let len = b.len();
    let limit = if len - i > 255 {
        i + 255
    } else {
        len
    };
    let mut k = i + 1;
    while k < limit && b[k] != b':' && b[k] != 0
        invariant
            i < k <= limit <= len == b@.len(),
            limit - i <= 255,
            forall|t: int| #![trigger b@[t]] i < t < k ==> b@[t] != b':' && b@[t] != 0,
        decreases limit - k,
    {
        k += 1;
    }
    if k >= limit || b[k] != b':' {
        proof {
            assert forall|e: int| i < e <= b@.len() implies !delimited_ok(
                #[trigger] b@.subrange(i as int, e),
                sigil,
            ) by {
                let x = b@.subrange(i as int, e);
                if delimited_ok(x, sigil) {
                    let c = choose|c: int| #[trigger]
                        localpart_ends(x, c) && server_name_ok(x.subrange(c + 1, x.len() as int));
                    assert(x[c] == b@[i + c]);
                    if k < i + c {
                        assert(x[k - i] == b@[k as int]);
                    }
                }
            }
        }
        return None;
    }
    // The server name stops where its bytes stop.

    let mut top = k + 1;
    while top < limit && server_byte(b[top])
        invariant
            k < top <= limit <= len == b@.len(),
            forall|t: int| k < t < top ==> is_server_byte(#[trigger] b@[t]),
        decreases limit - top,
    {
        top += 1;
    }
    proof {
        assert forall|e: int| top < e <= b@.len() implies !server_name_ok(
            #[trigger] b@.subrange(k + 1, e),
        ) || e > limit by {
            let name = b@.subrange(k + 1, e);
            if server_name_ok(name) && e <= limit {
                lemma_server_name_bytes(name);
                assert(name[top - k - 1] == b@[top as int]);
            }
        }
        assert forall|e: int| k + 1 < e <= b@.len() implies (delimited_ok(
            #[trigger] b@.subrange(i as int, e),
            sigil,
        ) <==> e <= limit && server_name_ok(b@.subrange(k + 1, e))) by {
            lemma_delimited_at(b@, i as int, e, k as int, sigil);
        }
        assert forall|e: int| i < e <= k + 1 implies !delimited_ok(
            #[trigger] b@.subrange(i as int, e),
            sigil,
        ) by {
            let x = b@.subrange(i as int, e);
            if delimited_ok(x, sigil) {
                let c = choose|c: int| #[trigger]
                    localpart_ends(x, c) && server_name_ok(x.subrange(c + 1, x.len() as int));
                assert(x[c] == b@[i + c]);
                lemma_server_name_bytes(x.subrange(c + 1, x.len() as int));
            }
        }
    }
    longest_server_name(b, k + 1, top)
}

/// The end of the longest server name that starts at `start` and ends by
/// `top`.
fn longest_server_name(b: &[u8], start: usize, top: usize) -> (r: Option<usize>)
    requires
        start <= top <= b@.len(),
    ensures
        r is None ==> forall|e: int|
            start < e <= top ==> !server_name_ok(#[trigger] b@.subrange(start as int, e)),
        r matches Some(m) ==> start < m <= top && server_name_ok(
            b@.subrange(start as int, m as int),
        ) && forall|e: int|
            m < e <= top ==> !server_name_ok(#[trigger] b@.subrange(start as int, e)),
{
    let mut e = top;
    while e > start
        invariant
            start <= e <= top <= b@.len(),
            forall|e2: int|
                e < e2 <= top ==> !server_name_ok(#[trigger] b@.subrange(start as int, e2)),
        decreases e,
    {
        if server_name_split(b, start, e).is_some() {
            return Some(e);
        }
        e -= 1;
    }
    None
}

/// LR-9. The end of the longest text at `i` that is `sigil` and one or more
/// bytes, none of them a space or a control byte, in at most 255 bytes.
fn longest_opaque(b: &[u8], i: usize, Ghost(sigil): Ghost<u8>) -> (r: Option<usize>)
    requires
        i < b@.len(),
        b@[i as int] == sigil,
    ensures
        r is None ==> forall|e: int|
            i < e <= b@.len() ==> !opaque_span_ok(#[trigger] b@.subrange(i as int, e), sigil),
        r matches Some(m) ==> i < m <= b@.len() && opaque_span_ok(
            b@.subrange(i as int, m as int),
            sigil,
        ) && forall|e: int|
            m < e <= b@.len() ==> !opaque_span_ok(#[trigger] b@.subrange(i as int, e), sigil),
{
    let len = b.len();
    let limit = if len - i > 255 {
        i + 255
    } else {
        len
    };
    let mut k = i + 1;
    while k < limit && b[k] > 0x20 && b[k] != 0x7f
        invariant
            i < k <= limit <= len == b@.len(),
            limit - i <= 255,
            forall|t: int| i < t < k ==> !is_span_end(#[trigger] b@[t]),
        decreases limit - k,
    {
        k += 1;
    }
    proof {
        assert forall|e: int| k < e <= b@.len() implies !opaque_span_ok(
            #[trigger] b@.subrange(i as int, e),
            sigil,
        ) by {
            let x = b@.subrange(i as int, e);
            if opaque_span_ok(x, sigil) {
                assert(x[k - i] == b@[k as int]);
            }
        }
    }
    if k - i < 2 {
        proof {
            assert forall|e: int| i < e <= b@.len() implies !opaque_span_ok(
                #[trigger] b@.subrange(i as int, e),
                sigil,
            ) by {
                let x = b@.subrange(i as int, e);
                if opaque_span_ok(x, sigil) && e > k {
                    assert(x[k - i] == b@[k as int]);
                }
            }
        }
        return None;
    }
    proof {
        let x = b@.subrange(i as int, k as int);
        assert forall|t: int| 1 <= t < x.len() implies !is_span_end(#[trigger] x[t]) by {
            assert(x[t] == b@[i + t]);
        }
    }
    Some(k)
}

/// The end of the longest text at `i` that is `%` `hi` `lo` and segment
/// bytes.
fn longest_encoded(b: &[u8], i: usize, hi: u8, lo: u8, runs: &mut Runs) -> (r: Option<usize>)
    requires
        i < b@.len(),
        old(runs).ok(b@),
    ensures
        final(runs).ok(b@),
        r is None ==> forall|e: int|
            i < e <= b@.len() ==> !encoded_ok(#[trigger] b@.subrange(i as int, e), hi, lo),
        r matches Some(m) ==> i < m <= b@.len() && encoded_ok(
            b@.subrange(i as int, m as int),
            hi,
            lo,
        ) && forall|e: int|
            m < e <= b@.len() ==> !encoded_ok(#[trigger] b@.subrange(i as int, e), hi, lo),
{
    let len = b.len();
    if len - i < 4 || b[i] != b'%' || b[i + 1] != hi || b[i + 2] != lo {
        proof {
            assert forall|e: int| i < e <= b@.len() implies !encoded_ok(
                #[trigger] b@.subrange(i as int, e),
                hi,
                lo,
            ) by {
                let x = b@.subrange(i as int, e);
                if encoded_ok(x, hi, lo) {
                    assert(x[0] == b@[i + 0]);
                    assert(x[1] == b@[i + 1]);
                    assert(x[2] == b@[i + 2]);
                }
            }
        }
        return None;
    }
    let k = runs.end(b, Class::Segment, i + 3);
    proof {
        assert forall|e: int| k < e <= b@.len() implies !encoded_ok(
            #[trigger] b@.subrange(i as int, e),
            hi,
            lo,
        ) by {
            let x = b@.subrange(i as int, e);
            if encoded_ok(x, hi, lo) {
                assert(x[k - i] == b@[k as int]);
            }
        }
        assert forall|e: int| i < e <= i + 3 implies !encoded_ok(
            #[trigger] b@.subrange(i as int, e),
            hi,
            lo,
        ) by {}
    }
    if k == i + 3 {
        return None;
    }
    proof {
        let x = b@.subrange(i as int, k as int);
        assert forall|t: int| 3 <= t < x.len() implies is_segment_byte(#[trigger] x[t]) by {
            assert(x[t] == b@[i + t]);
        }
    }
    Some(k)
}

/// The end of the longest `access_token=` value with its name at `i`.
fn longest_token(b: &[u8], i: usize, runs: &mut Runs) -> (r: Option<usize>)
    requires
        i < b@.len(),
        old(runs).ok(b@),
    ensures
        final(runs).ok(b@),
        r is None ==> forall|e: int|
            i < e <= b@.len() ==> !token_ok(#[trigger] b@.subrange(i as int, e)),
        r matches Some(m) ==> i < m <= b@.len() && token_ok(b@.subrange(i as int, m as int))
            && forall|e: int| m < e <= b@.len() ==> !token_ok(#[trigger] b@.subrange(i as int, e)),
{
    let len = b.len();
    if len - i < 14 || b[i] != b'a' || b[i + 1] != b'c' || b[i + 2] != b'c' || b[i + 3] != b'e'
        || b[i + 4] != b's' || b[i + 5] != b's' || b[i + 6] != b'_' || b[i + 7] != b't' || b[i + 8]
        != b'o' || b[i + 9] != b'k' || b[i + 10] != b'e' || b[i + 11] != b'n' || b[i + 12] != b'=' {
        proof {
            assert forall|e: int| i < e <= b@.len() implies !token_ok(
                #[trigger] b@.subrange(i as int, e),
            ) by {
                let x = b@.subrange(i as int, e);
                if token_ok(x) {
                    lemma_key_bytes(b@, i as int, e);
                }
            }
        }
        return None;
    }
    let k = runs.end(b, Class::Token, i + 13);
    proof {
        assert forall|e: int| k < e <= b@.len() implies !token_ok(
            #[trigger] b@.subrange(i as int, e),
        ) by {
            let x = b@.subrange(i as int, e);
            if token_ok(x) {
                assert(x[k - i] == b@[k as int]);
            }
        }
    }
    if k == i + 13 {
        proof {
            assert forall|e: int| i < e <= b@.len() implies !token_ok(
                #[trigger] b@.subrange(i as int, e),
            ) by {}
        }
        return None;
    }
    proof {
        let x = b@.subrange(i as int, k as int);
        lemma_key_bytes(b@, i as int, k as int);
        assert forall|t: int| 13 <= t < x.len() implies is_token_byte(#[trigger] x[t]) by {
            assert(x[t] == b@[i + t]);
        }
    }
    Some(k)
}

/// The end of the longest `Authorization` header at `i` (LR-12): the name in
/// any ASCII case, the bytes that close a quoted name, `:`, optional
/// whitespace, and the run of header bytes after it.
fn longest_auth(b: &[u8], i: usize, runs: &mut Runs) -> (r: Option<usize>)
    requires
        i < b@.len(),
        old(runs).ok(b@),
    ensures
        final(runs).ok(b@),
        r is None ==> forall|e: int|
            i < e <= b@.len() ==> !auth_ok(#[trigger] b@.subrange(i as int, e)),
        r matches Some(m) ==> i < m <= b@.len() && auth_ok(b@.subrange(i as int, m as int))
            && forall|e: int| m < e <= b@.len() ==> !auth_ok(#[trigger] b@.subrange(i as int, e)),
{
    let len = b.len();
    if len - i < 15 || lower(b[i]) != b'a' || lower(b[i + 1]) != b'u' || lower(b[i + 2]) != b't'
        || lower(b[i + 3]) != b'h' || lower(b[i + 4]) != b'o' || lower(b[i + 5]) != b'r' || lower(
        b[i + 6],
    ) != b'i' || lower(b[i + 7]) != b'z' || lower(b[i + 8]) != b'a' || lower(b[i + 9]) != b't'
        || lower(b[i + 10]) != b'i' || lower(b[i + 11]) != b'o' || lower(b[i + 12]) != b'n' {
        proof {
            assert forall|e: int| i < e <= b@.len() implies !auth_ok(
                #[trigger] b@.subrange(i as int, e),
            ) by {
                let x = b@.subrange(i as int, e);
                if auth_ok(x) {
                    let value = choose|value: int| auth_value_at(x, value);
                    lemma_key_bytes(b@, i as int, e);
                }
            }
        }
        return None;
    }
    // The bytes that close a quoted name run up to `colon`, the `:`.

    let mut colon = i + 13;
    while colon < len && name_close(b[colon])
        invariant
            i + 13 <= colon <= len == b@.len(),
            forall|t: int| i + 13 <= t < colon ==> is_name_close(#[trigger] b@[t]),
        decreases len - colon,
    {
        colon += 1;
    }
    if colon >= len || b[colon] != b':' {
        proof {
            assert forall|e: int| i < e <= b@.len() implies !auth_ok(
                #[trigger] b@.subrange(i as int, e),
            ) by {
                let x = b@.subrange(i as int, e);
                if auth_ok(x) {
                    let v2 = choose|v2: int| auth_value_at(x, v2);
                    let c2 = choose|c2: int| #[trigger] auth_colon_at(x, c2, v2);
                    lemma_colon_at(b@, i as int, e, colon as int, c2, v2);
                }
            }
        }
        return None;
    }
    let mut value = colon + 1;
    while value < len && ows(b[value])
        invariant
            i + 13 <= colon < value <= len == b@.len(),
            forall|t: int| colon < t < value ==> is_ows(#[trigger] b@[t]),
        decreases len - value,
    {
        value += 1;
    }
    let k = runs.end(b, Class::Auth, value);
    proof {
        // Every header at `i` has its `:` at `colon`, its value at `value`,
        // and ends by `k`.
        assert forall|e: int|
            i < e <= b@.len() && auth_ok(#[trigger] b@.subrange(i as int, e)) implies value < e
            <= k by {
            let x = b@.subrange(i as int, e);
            let v2 = choose|v2: int| auth_value_at(x, v2);
            let c2 = choose|c2: int| #[trigger] auth_colon_at(x, c2, v2);
            lemma_colon_at(b@, i as int, e, colon as int, c2, v2);
            assert(x[v2] == b@[i + v2]);
            if value < i + v2 {
                assert(x[value - i] == b@[value as int]);
            }
            if k < e {
                assert(x[k - i] == b@[k as int]);
            }
        }
    }
    if k == value {
        return None;
    }
    proof {
        let x = b@.subrange(i as int, k as int);
        lemma_key_bytes(b@, i as int, k as int);
        assert forall|t: int| 13 <= t < colon - i implies is_name_close(#[trigger] x[t]) by {
            assert(x[t] == b@[i + t]);
        }
        assert(x[colon - i] == b@[colon as int]);
        assert forall|t: int| colon - i < t < value - i implies is_ows(#[trigger] x[t]) by {
            assert(x[t] == b@[i + t]);
        }
        assert(auth_colon_at(x, colon - i, value - i));
        assert(x[value - i] == b@[value as int]);
        assert forall|t: int| value - i <= t < x.len() implies is_auth_byte(#[trigger] x[t]) by {
            assert(x[t] == b@[i + t]);
        }
        assert(auth_value_at(x, value - i));
    }
    Some(k)
}

/// The `:` of a header at `i` in `s`, which ends at `e`, is where the bytes
/// that close a quoted name stop: at `c`.
proof fn lemma_colon_at(s: Seq<u8>, i: int, e: int, c: int, c2: int, v2: int)
    requires
        0 <= i < e <= s.len(),
        i + 13 <= c <= s.len(),
        forall|t: int| i + 13 <= t < c ==> is_name_close(#[trigger] s[t]),
        c == s.len() || !is_name_close(s[c]),
        auth_colon_at(s.subrange(i, e), c2, v2),
        v2 < e - i,
    ensures
        c2 == c - i,
        c < s.len(),
        s[c] == b':',
        forall|t: int| c < t < i + v2 ==> is_ows(#[trigger] s[t]),
{
    let x = s.subrange(i, e);
    assert(x[c2] == s[i + c2]);
    if i + c2 > c {
        assert(x[c - i] == s[c]);
    }
    assert forall|t: int| c < t < i + v2 implies is_ows(#[trigger] s[t]) by {
        assert(x[t - i] == s[t]);
    }
}

/// The end of the longest match of `kind` at `i`, for a kind other than
/// `Server`.
#[expect(
    clippy::manual_map,
    reason = "Verus follows a `match` directly; `Option::map` needs the closure's contract"
)]
pub(crate) fn longest_free(b: &[u8], i: usize, kind: Kind, runs: &mut Runs) -> (r: Option<usize>)
    requires
        i < b@.len(),
        old(runs).ok(b@),
    ensures
        final(runs).ok(b@),
        r is None ==> forall|e: int| !#[trigger] free_at(b@, i as int, e, kind),
        r matches Some(m) ==> free_at(b@, i as int, m as int, kind) && forall|e: int|
            e > m ==> !#[trigger] free_at(b@, i as int, e, kind),
{
    let first = b[i];
    proof {
        assert forall|e: int| i < e <= b@.len() implies (#[trigger] b@.subrange(i as int, e))[0]
            == first by {}
        assert forall|e: int|
            i < e <= b@.len() && delimited_ok(
                #[trigger] b@.subrange(i as int, e),
                b'!',
            ) implies opaque_ok(b@.subrange(i as int, e), b'!') by {
            lemma_delimited_is_opaque(b@.subrange(i as int, e), b'!');
        }
    }
    match kind {
        Kind::User => {
            if first == b'@' {
                longest_delimited(b, i, Ghost(b'@'))
            } else {
                longest_encoded(b, i, b'4', b'0', runs)
            }
        },
        Kind::Room => {
            if first == b'!' {
                // LR-9. A room ID with a domain keeps its grammar, and the
                // span of an opaque ID ends at a space or a control byte:
                // the longer of the two is the match.
                let with_domain = longest_delimited(b, i, Ghost(b'!'));
                let span = longest_opaque(b, i, Ghost(b'!'));
                match (with_domain, span) {
                    (Some(d), Some(o)) => if d >= o {
                        Some(d)
                    } else {
                        Some(o)
                    },
                    (Some(d), None) => Some(d),
                    (None, span) => span,
                }
            } else {
                longest_encoded(b, i, b'2', b'1', runs)
            }
        },
        Kind::Alias => {
            if first == b'#' {
                longest_delimited(b, i, Ghost(b'#'))
            } else {
                longest_encoded(b, i, b'2', b'3', runs)
            }
        },
        Kind::Event => {
            if first == b'$' {
                longest_opaque(b, i, Ghost(b'$'))
            } else {
                longest_encoded(b, i, b'2', b'4', runs)
            }
        },
        Kind::Mxc => {
            match mxc_longest(b, i) {
                Some((_, end)) => Some(end),
                None => None,
            }
        },
        Kind::Secret => {
            match longest_token(b, i, runs) {
                Some(end) => {
                    proof {
                        assert forall|e: int| i < e <= b@.len() implies !auth_ok(
                            #[trigger] b@.subrange(i as int, e),
                        ) by {
                            let x = b@.subrange(i as int, e);
                            let y = b@.subrange(i as int, end as int);
                            if auth_ok(x) {
                                assert(x[1] == b@[i + 1]);
                                assert(y[1] == b@[i + 1]);
                            }
                        }
                    }
                    Some(end)
                },
                None => longest_auth(b, i, runs),
            }
        },
        Kind::Server => None,
    }
}

/// Whether a match of a kind other than `Server` starts at `j`.
fn free_starts(b: &[u8], j: usize, runs: &mut Runs) -> (r: bool)
    requires
        j < b@.len(),
        old(runs).ok(b@),
    ensures
        final(runs).ok(b@),
        r == starts_free(b@, j as int),
{
    let user = longest_free(b, j, Kind::User, runs);
    let room = longest_free(b, j, Kind::Room, runs);
    let alias = longest_free(b, j, Kind::Alias, runs);
    let event = longest_free(b, j, Kind::Event, runs);
    let mxc = longest_free(b, j, Kind::Mxc, runs);
    let secret = longest_free(b, j, Kind::Secret, runs);
    let found = user.is_some() || room.is_some() || alias.is_some() || event.is_some()
        || mxc.is_some() || secret.is_some();
    proof {
        if !found {
            assert forall|e: int, kind: Kind| !free_at(b@, j as int, e, kind) by {
                if kind is Server {
                } else {
                    assert(!free_at(b@, j as int, e, kind));
                }
            }
        }
    }
    found
}

/// Whether `name` occurs at `i`, ASCII case ignored.
fn name_here(b: &[u8], i: usize, name: &[u8]) -> (r: bool)
    requires
        i <= b@.len(),
    ensures
        r <==> i + name@.len() <= b@.len() && same_folded(
            b@.subrange(i as int, i + name@.len()),
            name@,
        ),
{
    let n = name.len();
    if b.len() - i < n {
        return false;
    }
    let mut t: usize = 0;
    while t < n
        invariant
            t <= n == name@.len(),
            i + n <= b.len() == b@.len(),
            forall|u: int| 0 <= u < t ==> ascii_lower(#[trigger] b@[i + u]) == name@[u],
        decreases n - t,
    {
        if lower(b[i + t]) != name[t] {
            proof {
                let w = b@.subrange(i as int, i + n);
                assert(w[t as int] == b@[i + t]);
            }
            return false;
        }
        t += 1;
    }
    proof {
        let w = b@.subrange(i as int, i + n);
        assert forall|u: int| 0 <= u < w.len() implies ascii_lower(#[trigger] w[u]) == name@[u] by {
            assert(w[u] == b@[i + u]);
        }
    }
    true
}

/// Whether a known name occurs at `j`.
fn name_starts(b: &[u8], j: usize, known: &KnownServers) -> (r: bool)
    requires
        j < b@.len(),
    ensures
        r == starts_name(b@, known.kept(), j as int),
{
    let count = known.count();
    let mut n: usize = 0;
    while n < count
        invariant
            n <= count == known.kept().len(),
            j < b@.len(),
            all_admissible(known.kept()),
            forall|m: int, e: int|
                0 <= m < n && j < e <= b@.len() ==> !#[trigger] same_folded(
                    b@.subrange(j as int, e),
                    known.kept()[m],
                ),
        decreases count - n,
    {
        let name = known.name(n);
        if name_here(b, j, name) {
            proof {
                let e = j + name@.len();
                assert(admissible(known.kept()[n as int]));
                assert(name_at(b@, known.kept(), j as int, e));
            }
            return true;
        }
        proof {
            assert forall|e: int| j < e <= b@.len() implies !#[trigger] same_folded(
                b@.subrange(j as int, e),
                known.kept()[n as int],
            ) by {
                if same_folded(b@.subrange(j as int, e), known.kept()[n as int]) {
                    assert(e == j + name@.len());
                }
            }
        }
        n += 1;
    }
    proof {
        assert forall|e: int| j < e <= b@.len() implies !#[trigger] name_at(
            b@,
            known.kept(),
            j as int,
            e,
        ) by {}
    }
    false
}

/// Whether a known server name may end at `e`.
fn right_boundary(b: &[u8], e: usize, known: &KnownServers, runs: &mut Runs) -> (r: bool)
    requires
        e <= b@.len(),
        old(runs).ok(b@),
    ensures
        final(runs).ok(b@),
        r == right_ok(b@, known.kept(), e as int),
{
    if e == b.len() || !dns_char(b[e]) {
        return true;
    }
    free_starts(b, e, runs) || name_starts(b, e, known)
}

/// The end of the longest known server name at `i`.
pub(crate) fn longest_server(
    b: &[u8],
    i: usize,
    fresh: bool,
    known: &KnownServers,
    runs: &mut Runs,
) -> (r: Option<usize>)
    requires
        i < b@.len(),
        old(runs).ok(b@),
    ensures
        final(runs).ok(b@),
        r is None ==> forall|e: int| !#[trigger] server_at(b@, known.kept(), i as int, e, fresh),
        r matches Some(m) ==> server_at(b@, known.kept(), i as int, m as int, fresh) && forall|
            e: int,
        |
            e > m ==> !#[trigger] server_at(b@, known.kept(), i as int, e, fresh),
{
    if !(i == 0 || fresh || !dns_char(b[i - 1])) {
        return None;
    }
    let count = known.count();
    let mut best: Option<usize> = None;
    let mut n: usize = 0;
    while n < count
        invariant
            n <= count == known.kept().len(),
            i < b.len() == b@.len(),
            left_ok(b@, i as int, fresh),
            all_admissible(known.kept()),
            runs.ok(b@),
            best matches Some(m) ==> server_at(b@, known.kept(), i as int, m as int, fresh),
            forall|m: int, e: int|
                0 <= m < n && i < e <= b@.len() && #[trigger] same_folded(
                    b@.subrange(i as int, e),
                    known.kept()[m],
                ) && right_ok(b@, known.kept(), e) ==> best is Some && e <= best->0,
        decreases count - n,
    {
        let name = known.name(n);
        proof {
            assert(admissible(known.kept()[n as int]));
            assert forall|e: int|
                i < e <= b@.len() && #[trigger] same_folded(
                    b@.subrange(i as int, e),
                    known.kept()[n as int],
                ) implies e == i + name@.len() by {}
        }
        if name_here(b, i, name) {
            let end = i + name.len();
            if right_boundary(b, end, known, runs) {
                proof {
                    assert(name_at(b@, known.kept(), i as int, end as int));
                }
                best =
                match best {
                    Some(m) => if end > m {
                        Some(end)
                    } else {
                        Some(m)
                    },
                    None => Some(end),
                };
            }
        }
        n += 1;
    }
    proof {
        assert forall|e: int| #[trigger]
            server_at(b@, known.kept(), i as int, e, fresh) implies best is Some && e
            <= best->0 by {
            let m = choose|m: int|
                0 <= m < known.kept().len() && same_folded(
                    b@.subrange(i as int, e),
                    #[trigger] known.kept()[m],
                );
            assert(same_folded(b@.subrange(i as int, e), known.kept()[m]));
        }
    }
    best
}

/// The key bytes of a text that starts at `i` are the bytes of `s` from `i`.
proof fn lemma_key_bytes(s: Seq<u8>, i: int, e: int)
    requires
        0 <= i,
        i + 14 <= e <= s.len(),
    ensures
        forall|t: int| 0 <= t < 14 ==> (#[trigger] s.subrange(i, e)[t]) == s[i + t],
{
}

/// With the localpart of `s[i..]` ending at `k`, the text `s[i..e]` is a
/// sigil, a localpart, `:` and a server name exactly when it is at most 255
/// bytes and `s[k + 1..e]` is a server name.
proof fn lemma_delimited_at(s: Seq<u8>, i: int, e: int, k: int, sigil: u8)
    requires
        0 <= i < k,
        k + 1 < e <= s.len(),
        s[i] == sigil,
        s[k] == b':',
        forall|t: int| #![trigger s[t]] i < t < k ==> s[t] != b':' && s[t] != 0,
    ensures
        delimited_ok(s.subrange(i, e), sigil) <==> e - i <= 255 && server_name_ok(
            s.subrange(k + 1, e),
        ),
{
    let x = s.subrange(i, e);
    assert forall|t: int| #![trigger x[t]] 1 <= t < k - i implies x[t] != b':' && x[t] != 0 by {
        assert(x[t] == s[i + t]);
    }
    assert(x[k - i] == s[k]);
    assert(localpart_ends(x, k - i));
    assert(x.subrange(k - i + 1, x.len() as int) =~= s.subrange(k + 1, e));
    if delimited_ok(x, sigil) {
        let c = choose|c: int| #[trigger]
            localpart_ends(x, c) && server_name_ok(x.subrange(c + 1, x.len() as int));
        lemma_localpart_end_unique(x, c, k - i);
    }
}

/// The lower-case form of an admissible name is admissible.
proof fn lemma_lowered_admissible(n: Seq<u8>)
    requires
        admissible(n),
    ensures
        admissible(lowered(n)),
{
    let low = lowered(n);
    if ipv6_literal_ok(n) {
        assert forall|k: int| 1 <= k < low.len() - 1 implies is_ipv6_char(#[trigger] low[k]) by {
            assert(is_ipv6_char(n[k]));
        }
    } else {
        let dot = choose|k: int| 0 <= k < n.len() && #[trigger] n[k] == b'.';
        assert(low[dot] == b'.');
        assert forall|k: int| 0 <= k < low.len() implies is_dns_char(#[trigger] low[k]) by {
            assert(is_dns_char(n[k]));
        }
    }
}

/// LR-8. The kept names are exactly the lower-case forms of the admissible
/// names, and each is admissible itself.
pub proof fn lemma_lr8_kept_names_are_the_admissible_ones(names: Seq<Seq<u8>>)
    ensures
        forall|x: Seq<u8>|
            #![trigger kept_of(names).contains(x)]
            kept_of(names).contains(x) <==> exists|k: int|
                0 <= k < names.len() && admissible(#[trigger] names[k]) && x == lowered(names[k]),
        all_admissible(kept_of(names)),
    decreases names.len(),
{
    if names.len() > 0 {
        let rest = names.drop_last();
        let last = names.last();
        lemma_lr8_kept_names_are_the_admissible_ones(rest);
        if admissible(last) {
            lemma_lowered_admissible(last);
        }
        assert forall|x: Seq<u8>|
            #![trigger kept_of(names).contains(x)]
            kept_of(names).contains(x) <==> exists|k: int|
                0 <= k < names.len() && admissible(#[trigger] names[k]) && x == lowered(
                    names[k],
                ) by {
            if kept_of(names).contains(x) {
                if kept_of(rest).contains(x) {
                    let k = choose|k: int|
                        0 <= k < rest.len() && admissible(#[trigger] rest[k]) && x == lowered(
                            rest[k],
                        );
                    assert(names[k] == rest[k]);
                } else {
                    assert(admissible(names[names.len() - 1]));
                }
            }
            if exists|k: int|
                0 <= k < names.len() && admissible(#[trigger] names[k]) && x == lowered(names[k]) {
                let k = choose|k: int|
                    0 <= k < names.len() && admissible(#[trigger] names[k]) && x == lowered(
                        names[k],
                    );
                if k < rest.len() {
                    assert(rest[k] == names[k]);
                    assert(kept_of(rest).contains(x));
                    if admissible(last) {
                        let at = choose|at: int|
                            0 <= at < kept_of(rest).len() && kept_of(rest)[at] == x;
                        assert(kept_of(names)[at] == x);
                    }
                } else {
                    assert(kept_of(names).last() == x);
                }
            }
        }
        assert forall|n: int| 0 <= n < kept_of(names).len() implies admissible(
            #[trigger] kept_of(names)[n],
        ) by {
            if n < kept_of(rest).len() {
                assert(kept_of(names)[n] == kept_of(rest)[n]);
            }
        }
    }
}

/// LR-8. With no kept name, no text is a match of kind `Server`.
pub proof fn lemma_lr8_no_names_no_server_match(s: Seq<u8>, i: int, e: int, fresh: bool)
    ensures
        !server_at(s, Seq::<Seq<u8>>::empty(), i, e, fresh),
        !match_at(s, Seq::<Seq<u8>>::empty(), i, e, Kind::Server, fresh),
{
}

/// LR-9. What the span of an opaque ID is, in bytes: its sigil, then one to
/// 254 bytes, each above `0x20` and none of them `0x7F`. A span is an ID of
/// the opaque form of [`crate::ids`]; such an ID that holds no space and no
/// control byte is a span whole; and one whose second byte is neither starts
/// with a span. A space, NUL, a tab, a line feed, `0x1F` and `0x7F` end a
/// span; `!`, `~`, `0x80` and `0xFF` do not.
pub proof fn lemma_lr9_what_an_opaque_span_is(s: Seq<u8>, sigil: u8)
    ensures
        opaque_span_ok(s, sigil) <==> 2 <= s.len() <= 255 && s[0] == sigil && forall|k: int|
            1 <= k < s.len() ==> (#[trigger] s[k]) > 0x20 && s[k] != 0x7f,
        opaque_span_ok(s, sigil) ==> opaque_ok(s, sigil),
        opaque_ok(s, sigil) && (forall|k: int|
            1 <= k < s.len() ==> (#[trigger] s[k]) > 0x20 && s[k] != 0x7f) ==> opaque_span_ok(
            s,
            sigil,
        ),
        opaque_ok(s, sigil) && s[1] > 0x20 && s[1] != 0x7f ==> opaque_span_ok(
            s.subrange(0, 2),
            sigil,
        ),
        is_span_end(0x20) && is_span_end(0x00) && is_span_end(0x09) && is_span_end(0x0a)
            && is_span_end(0x1f) && is_span_end(0x7f),
        !is_span_end(0x21) && !is_span_end(0x7e) && !is_span_end(0x80) && !is_span_end(0xff),
{
}

/// LR-9. Where the span of an opaque ID ends. At a `$`, and at a `!` where
/// no room ID with a domain starts, the kind has a match exactly when the
/// next byte is neither a space nor a control byte, so each `$x` and each
/// `!x` starts a span. The longest match runs up to the first space or
/// control byte, the end of the value or 255 bytes, whichever comes first.
pub proof fn lemma_lr9_where_an_opaque_span_ends(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    i: int,
    kind: Kind,
    fresh: bool,
    r: Option<usize>,
)
    requires
        0 <= i < s.len(),
        kind_longest(s, known, i, kind, fresh, r),
        (kind is Event && s[i] == b'$') || (kind is Room && s[i] == b'!' && forall|e: int|
            i < e <= s.len() ==> !room_id_has_domain(#[trigger] s.subrange(i, e))),
    ensures
        r is Some <==> i + 1 < s.len() && s[i + 1] > 0x20 && s[i + 1] != 0x7f,
        r matches Some(m) ==> {
            &&& i + 2 <= m <= s.len()
            &&& m <= i + 255
            &&& forall|k: int| i < k < m ==> (#[trigger] s[k]) > 0x20 && s[k] != 0x7f
            &&& m == s.len() || m == i + 255 || s[m as int] <= 0x20 || s[m as int] == 0x7f
        },
{
    if i + 1 < s.len() && s[i + 1] > 0x20 && s[i + 1] != 0x7f {
        lemma_a_span_of(s, i, i + 2);
        assert(match_at(s, known, i, i + 2, kind, fresh));
    }
    if let Some(m) = r {
        let x = s.subrange(i, m as int);
        assert(match_at(s, known, i, m as int, kind, fresh));
        assert(x[0] == s[i]);
        assert(opaque_span_ok(x, s[i]));
        assert forall|k: int| i < k < m implies (#[trigger] s[k]) > 0x20 && s[k] != 0x7f by {
            assert(x[k - i] == s[k]);
        }
        if m < s.len() && m < i + 255 && s[m as int] > 0x20 && s[m as int] != 0x7f {
            lemma_a_span_of(s, i, m + 1);
            assert(match_at(s, known, i, m + 1, kind, fresh));
        }
    }
}

/// LR-9. What a match of kind `room` and of kind `event` is, in cases. A
/// room ID with a domain keeps its grammar: it is a match whatever bytes its
/// localpart holds, a space among them, as a user ID and a room alias are of
/// theirs. So the longest match of kind `room` at a position is no shorter
/// than the room ID with a domain that starts there, and no shorter than the
/// span of an opaque ID that starts there.
pub proof fn lemma_lr9_a_room_id_with_a_domain_is_a_match(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    i: int,
    e: int,
    fresh: bool,
    m: usize,
)
    requires
        0 <= i < e <= s.len(),
        kind_longest(s, known, i, Kind::Room, fresh, Some(m)),
    ensures
        free_at(s, i, e, Kind::Room) <==> room_id_has_domain(s.subrange(i, e)) || opaque_span_ok(
            s.subrange(i, e),
            b'!',
        ) || encoded_ok(s.subrange(i, e), b'2', b'1'),
        free_at(s, i, e, Kind::Event) <==> opaque_span_ok(s.subrange(i, e), b'$') || encoded_ok(
            s.subrange(i, e),
            b'2',
            b'4',
        ),
        room_id_has_domain(s.subrange(i, e)) ==> e <= m,
        opaque_span_ok(s.subrange(i, e), b'!') ==> e <= m,
{
    if room_id_has_domain(s.subrange(i, e)) || opaque_span_ok(s.subrange(i, e), b'!') {
        assert(match_at(s, known, i, e, Kind::Room, fresh));
    }
}

/// LR-9 in values. In `see !abc now` the room span at the `!` is `!abc`. In
/// `$a b` the event span is `$a`. No room span starts at the `!` of `! x`,
/// and no event span at the `$` of a `$`, a tab and `x`. A byte above `0x7F`
/// belongs to a span: of a `$`, the two bytes of `é` and a space, the span
/// is the first three bytes. And `0x7F` ends a span: of `!a`, `0x7F` and
/// `b`, it is `!a`.
pub proof fn lemma_lr9_spans_in_values()
    ensures
        ({
            let s = seq![b's', b'e', b'e', b' ', b'!', b'a', b'b', b'c', b' ', b'n', b'o', b'w'];
            &&& free_at(s, 4, 8, Kind::Room)
            &&& forall|e: int| e > 8 ==> !#[trigger] free_at(s, 4, e, Kind::Room)
        }),
        ({
            let s = seq![b'$', b'a', b' ', b'b'];
            &&& free_at(s, 0, 2, Kind::Event)
            &&& forall|e: int| e > 2 ==> !#[trigger] free_at(s, 0, e, Kind::Event)
        }),
        ({
            let s = seq![b'!', b' ', b'x'];
            forall|e: int| !#[trigger] free_at(s, 0, e, Kind::Room)
        }),
        ({
            let s = seq![b'$', 0x09u8, b'x'];
            forall|e: int| !#[trigger] free_at(s, 0, e, Kind::Event)
        }),
        ({
            let s = seq![b'$', 0xc3u8, 0xa9u8, b' '];
            &&& free_at(s, 0, 3, Kind::Event)
            &&& forall|e: int| e > 3 ==> !#[trigger] free_at(s, 0, e, Kind::Event)
        }),
        ({
            let s = seq![b'!', b'a', 0x7fu8, b'b'];
            &&& free_at(s, 0, 2, Kind::Room)
            &&& forall|e: int| e > 2 ==> !#[trigger] free_at(s, 0, e, Kind::Room)
        }),
{
    let s = seq![b's', b'e', b'e', b' ', b'!', b'a', b'b', b'c', b' ', b'n', b'o', b'w'];
    assert forall|k: int| 4 < k < 8 implies !is_span_end(#[trigger] s[k]) by {}
    lemma_a_span_of(s, 4, 8);
    assert forall|e: int| e > 8 implies !#[trigger] free_at(s, 4, e, Kind::Room) by {
        lemma_span_ends_at(s, 4, 8, e, Kind::Room);
    }
    let s = seq![b'$', b'a', b' ', b'b'];
    assert forall|k: int| 0 < k < 2 implies !is_span_end(#[trigger] s[k]) by {}
    lemma_a_span_of(s, 0, 2);
    assert forall|e: int| e > 2 implies !#[trigger] free_at(s, 0, e, Kind::Event) by {
        lemma_span_ends_at(s, 0, 2, e, Kind::Event);
    }
    let s = seq![b'!', b' ', b'x'];
    assert forall|e: int| !#[trigger] free_at(s, 0, e, Kind::Room) by {
        lemma_no_span_at(s, 0, e, Kind::Room);
    }
    let s = seq![b'$', 0x09u8, b'x'];
    assert forall|e: int| !#[trigger] free_at(s, 0, e, Kind::Event) by {
        lemma_no_span_at(s, 0, e, Kind::Event);
    }
    let s = seq![b'$', 0xc3u8, 0xa9u8, b' '];
    assert forall|k: int| 0 < k < 3 implies !is_span_end(#[trigger] s[k]) by {}
    lemma_a_span_of(s, 0, 3);
    assert forall|e: int| e > 3 implies !#[trigger] free_at(s, 0, e, Kind::Event) by {
        lemma_span_ends_at(s, 0, 3, e, Kind::Event);
    }
    let s = seq![b'!', b'a', 0x7fu8, b'b'];
    assert forall|k: int| 0 < k < 2 implies !is_span_end(#[trigger] s[k]) by {}
    lemma_a_span_of(s, 0, 2);
    assert forall|e: int| e > 2 implies !#[trigger] free_at(s, 0, e, Kind::Room) by {
        lemma_span_ends_at(s, 0, 2, e, Kind::Room);
    }
}

/// The text from `i` to `m` is the span of an opaque ID with the sigil at
/// `i`, when it has two to 255 bytes and none after the first is a space or a
/// control byte.
pub(crate) proof fn lemma_a_span_of(s: Seq<u8>, i: int, m: int)
    requires
        0 <= i,
        i + 2 <= m <= s.len(),
        m - i <= 255,
        forall|k: int| i < k < m ==> !is_span_end(#[trigger] s[k]),
    ensures
        opaque_span_ok(s.subrange(i, m), s[i]),
{
    let x = s.subrange(i, m);
    assert(x[0] == s[i]);
    assert forall|k: int| 1 <= k < x.len() implies !is_span_end(#[trigger] x[k]) by {
        assert(x[k] == s[i + k]);
    }
}

/// Text without a `:` is no user ID, room alias or room ID with a domain.
pub(crate) proof fn lemma_no_colon_not_delimited(x: Seq<u8>, sigil: u8)
    requires
        forall|k: int| 0 <= k < x.len() ==> #[trigger] x[k] != b':',
    ensures
        !delimited_ok(x, sigil),
{
    if delimited_ok(x, sigil) {
        let c = choose|c: int| #[trigger]
            localpart_ends(x, c) && server_name_ok(x.subrange(c + 1, x.len() as int));
        assert(x[c] == b':');
    }
}

/// No match of kind `room` or `event` starts at `j` of a text without a `:`
/// where the byte after `j` ends a span, when the text from `j` on starts
/// with no `%`.
proof fn lemma_no_span_at(s: Seq<u8>, j: int, e: int, kind: Kind)
    requires
        0 <= j < s.len(),
        s[j] != b'%',
        kind is Room || kind is Event,
        forall|k: int| 0 <= k < s.len() ==> #[trigger] s[k] != b':',
        j + 1 == s.len() || is_span_end(s[j + 1]),
    ensures
        !free_at(s, j, e, kind),
{
    if free_at(s, j, e, kind) {
        let x = s.subrange(j, e);
        assert(x[0] == s[j]);
        assert forall|k: int| 0 <= k < x.len() implies #[trigger] x[k] != b':' by {
            assert(x[k] == s[j + k]);
        }
        lemma_no_colon_not_delimited(x, b'!');
        if x.len() >= 2 {
            assert(x[1] == s[j + 1]);
        }
    }
}

/// No match of kind `room` or `event` starting at `j` runs past `m`, in a
/// text without a `:`, when the byte at `m` ends a span and the text from
/// `j` on starts with no `%`.
proof fn lemma_span_ends_at(s: Seq<u8>, j: int, m: int, e: int, kind: Kind)
    requires
        0 <= j < m < s.len(),
        s[j] != b'%',
        kind is Room || kind is Event,
        forall|k: int| 0 <= k < s.len() ==> #[trigger] s[k] != b':',
        is_span_end(s[m]),
        e > m,
    ensures
        !free_at(s, j, e, kind),
{
    if free_at(s, j, e, kind) {
        let x = s.subrange(j, e);
        assert(x[0] == s[j]);
        assert forall|k: int| 0 <= k < x.len() implies #[trigger] x[k] != b':' by {
            assert(x[k] == s[j + k]);
        }
        lemma_no_colon_not_delimited(x, b'!');
        assert(x[m - j] == s[m]);
    }
}

/// LR-11, stated apart from `is_segment_byte`'s list. Every byte that
/// ruma-common 0.21.0 writes as itself in a path segment is a segment byte:
/// visible ASCII other than the ten bytes `PATH_PERCENT_ENCODE_SET` adds to
/// the control bytes (`"`, `#`, `<`, `>`, `?`, `` ` ``, `{`, `}`, `/`, `\`)
/// and the space. So is the `%` of an escape, and `&` and `'` are. A `/`,
/// which ends a segment, a `?`, which starts the query, a `#` and a space
/// are none. And in values, from the audit of 2026-12-16 (R-1): the whole of
/// `%23rock&roll:example.org`, of `%23it's:example.org`, and of
/// `%23caf%C3%A9:example.org` (an alias whose localpart is not ASCII) is a
/// match of kind `alias`.
pub proof fn lemma_lr11_a_path_segment_is_one_match()
    ensures
        forall|b: u8|
            0x21 <= b <= 0x7e && b != b'"' && b != b'#' && b != b'<' && b != b'>' && b != b'?' && b
                != b'`' && b != b'{' && b != b'}' && b != b'/' && b != b'\\'
                ==> #[trigger] is_segment_byte(b),
        is_segment_byte(b'%') && is_segment_byte(b'&') && is_segment_byte(b'\''),
        !is_segment_byte(b'/') && !is_segment_byte(b'?') && !is_segment_byte(b'#')
            && !is_segment_byte(b' '),
        ({
            let s = seq![b'%', b'2', b'3', b'r', b'o', b'c', b'k', b'&', b'r', b'o', b'l', b'l']
                + colon_example_org();
            free_at(s, 0, s.len() as int, Kind::Alias)
        }),
        ({
            let s = seq![b'%', b'2', b'3', b'i', b't', b'\'', b's'] + colon_example_org();
            free_at(s, 0, s.len() as int, Kind::Alias)
        }),
        ({
            let s = seq![b'%', b'2', b'3', b'c', b'a', b'f', b'%', b'C', b'3', b'%', b'A', b'9']
                + colon_example_org();
            free_at(s, 0, s.len() as int, Kind::Alias)
        }),
{
}

/// LR-12, stated apart from `auth_ok`, in values. A space and a tab are
/// optional whitespace, and a tab may stand in a value. Each of these is a
/// match of kind `secret` from the name to the end of the value: the `Debug`
/// of a header map, `{"authorization": "Bearer syt_secret"}`, from its third
/// byte (audit R-3, input A); `Authorization:`, a tab and
/// `Bearer syt_secret` (input B); `Authorization: Bearer`, a tab and
/// `syt_secret`; the JSON `"Authorization":"Bearer syt_secret"`, from its
/// second byte; and the same quoted again, `\"authorization\": \"Bearer
/// syt_secret\"`, from its third byte. And these are none: `authorizations:
/// x`, whose name runs on, and `Authorization:`, a space and a tab, which
/// has no value.
pub proof fn lemma_lr12_authorization_as_written_and_as_printed()
    ensures
        is_ows(b' ') && is_ows(0x09) && is_auth_byte(0x09) && !is_ows(b'B'),
        ({
            let s = seq![b'{', b'"'] + authorization_lower() + seq![b'"', b':', b' ', b'"']
                + bearer_secret() + seq![b'"', b'}'];
            free_at(s, 2, s.len() as int, Kind::Secret)
        }),
        ({
            let s = authorization_title() + seq![b':', 0x09u8] + bearer_secret();
            free_at(s, 0, s.len() as int, Kind::Secret)
        }),
        ({
            let s = authorization_title() + seq![
                b':',
                b' ',
                b'B',
                b'e',
                b'a',
                b'r',
                b'e',
                b'r',
                0x09u8,
                b's',
                b'y',
                b't',
                b'_',
                b's',
                b'e',
                b'c',
                b'r',
                b'e',
                b't',
            ];
            free_at(s, 0, s.len() as int, Kind::Secret)
        }),
        ({
            let s = seq![b'"'] + authorization_title() + seq![b'"', b':', b'"'] + bearer_secret()
                + seq![b'"'];
            free_at(s, 1, s.len() as int, Kind::Secret)
        }),
        ({
            let s = seq![b'\\', b'"'] + authorization_lower() + seq![
                b'\\',
                b'"',
                b':',
                b' ',
                b'\\',
                b'"',
            ] + bearer_secret() + seq![b'\\', b'"'];
            free_at(s, 2, s.len() as int, Kind::Secret)
        }),
        ({
            let s = authorization_lower() + seq![b's', b':', b' ', b'x'];
            forall|e: int| !#[trigger] free_at(s, 0, e, Kind::Secret)
        }),
        ({
            let s = authorization_title() + seq![b':', b' ', 0x09u8];
            forall|e: int| !#[trigger] free_at(s, 0, e, Kind::Secret)
        }),
{
    let s = seq![b'{', b'"'] + authorization_lower() + seq![b'"', b':', b' ', b'"']
        + bearer_secret() + seq![b'"', b'}'];
    lemma_auth_value(s, 2, 14, 16);
    let s = authorization_title() + seq![b':', 0x09u8] + bearer_secret();
    lemma_auth_value(s, 0, 13, 15);
    let s = authorization_title() + seq![
        b':',
        b' ',
        b'B',
        b'e',
        b'a',
        b'r',
        b'e',
        b'r',
        0x09u8,
        b's',
        b'y',
        b't',
        b'_',
        b's',
        b'e',
        b'c',
        b'r',
        b'e',
        b't',
    ];
    lemma_auth_value(s, 0, 13, 15);
    let s = seq![b'"'] + authorization_title() + seq![b'"', b':', b'"'] + bearer_secret() + seq![
        b'"',
    ];
    lemma_auth_value(s, 1, 14, 15);
    let s = seq![b'\\', b'"'] + authorization_lower() + seq![b'\\', b'"', b':', b' ', b'\\', b'"']
        + bearer_secret() + seq![b'\\', b'"'];
    lemma_auth_value(s, 2, 15, 17);
    let s = authorization_lower() + seq![b's', b':', b' ', b'x'];
    assert forall|e: int| !#[trigger] free_at(s, 0, e, Kind::Secret) by {
        if free_at(s, 0, e, Kind::Secret) {
            let x = s.subrange(0, e);
            assert(x[1] == b'u');
            if auth_ok(x) {
                let v = choose|v: int| auth_value_at(x, v);
                let c = choose|c: int| #[trigger] auth_colon_at(x, c, v);
                assert(x[13] == b's');
            }
        }
    }
    let s = authorization_title() + seq![b':', b' ', 0x09u8];
    assert forall|e: int| !#[trigger] free_at(s, 0, e, Kind::Secret) by {
        if free_at(s, 0, e, Kind::Secret) {
            let x = s.subrange(0, e);
            assert(x[0] == b'A');
            if auth_ok(x) {
                let v = choose|v: int| auth_value_at(x, v);
                let c = choose|c: int| #[trigger] auth_colon_at(x, c, v);
                assert(x[13] == b':');
                assert(x[14] == b' ');
                assert(x[15] == 0x09u8);
                assert(c == 13);
            }
        }
    }
}

/// The text of `s` from `i` to its end is an `Authorization` header with its
/// `:` at `c` and its value at `v`, counted from `i`, when the name, the
/// bytes before the `:`, the whitespace after it and the value are as LR-12
/// writes them.
pub(crate) proof fn lemma_auth_value(s: Seq<u8>, i: int, c: int, v: int)
    requires
        0 <= i,
        i + 13 <= i + c < i + v < s.len(),
        auth_name_at(s.subrange(i, s.len() as int)),
        forall|t: int| i + 13 <= t < i + c ==> is_name_close(#[trigger] s[t]),
        s[i + c] == b':',
        forall|t: int| i + c < t < i + v ==> is_ows(#[trigger] s[t]),
        !is_ows(s[i + v]),
        forall|t: int| i + v <= t < s.len() ==> is_auth_byte(#[trigger] s[t]),
    ensures
        free_at(s, i, s.len() as int, Kind::Secret),
{
    let x = s.subrange(i, s.len() as int);
    assert forall|t: int| 13 <= t < c implies is_name_close(#[trigger] x[t]) by {
        assert(x[t] == s[i + t]);
    }
    assert(x[c] == s[i + c]);
    assert forall|t: int| c < t < v implies is_ows(#[trigger] x[t]) by {
        assert(x[t] == s[i + t]);
    }
    assert(auth_colon_at(x, c, v));
    assert(x[v] == s[i + v]);
    assert forall|t: int| v <= t < x.len() implies is_auth_byte(#[trigger] x[t]) by {
        assert(x[t] == s[i + t]);
    }
    assert(auth_value_at(x, v));
}

} // verus!
