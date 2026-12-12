// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The substitution: a placeholder in place of each span, and the cut that
//! bounds the result (LR-2 to LR-6).
#![expect(
    clippy::manual_range_contains,
    reason = "the comparisons are the grammar's ranges, written as its spec functions write them"
)]
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]

use super::pattern::Kind;
#[cfg(verus_only)]
use super::pattern::{
    ascii_lower, auth_ok, is_host_byte, name_at, opaque_span_ok, secret_ok, starts_free, token_ok,
};
#[cfg(verus_only)]
use super::residue::{lemma_lr4_marker_no_residue, lemma_lr4_no_residue};
use super::scan::Found;
#[cfg(verus_only)]
use super::scan::{SpanModel, covered, spans_in_order, spec_find};
use crate::ids::{digit, dns_char};
#[cfg(verus_only)]
use crate::ids::{
    event_id_ok, is_digit, mxc_split, mxc_uri_ok, room_alias_ok, room_id_has_domain, room_id_ok,
    user_id_acceptable,
};
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::encode_utf8;

verus! {

/// LR-5. A byte of a tag: `0-9 a-f`.
pub open spec fn is_tag_byte(b: u8) -> bool {
    is_digit(b) || (b'a' <= b <= b'f')
}

/// LR-5. A tag: 4 to 16 bytes of `0-9 a-f`.
pub open spec fn tag_ok(t: Seq<u8>) -> bool {
    &&& 4 <= t.len() <= 16
    &&& forall|k: int| 0 <= k < t.len() ==> is_tag_byte(#[trigger] t[k])
}

/// The word a placeholder shows for a kind.
pub open spec fn kind_word(kind: Kind) -> Seq<u8> {
    match kind {
        Kind::User => seq![b'u', b's', b'e', b'r'],
        Kind::Room => seq![b'r', b'o', b'o', b'm'],
        Kind::Alias => seq![b'a', b'l', b'i', b'a', b's'],
        Kind::Event => seq![b'e', b'v', b'e', b'n', b't'],
        Kind::Mxc => seq![b'm', b'x', b'c'],
        Kind::Secret => seq![b's', b'e', b'c', b'r', b'e', b't'],
        Kind::Server => seq![b's', b'e', b'r', b'v', b'e', b'r'],
    }
}

/// LR-2. The placeholder for a span: `<`, the kind's word, `::`, the tag and
/// `>`. The second `:` keeps the placeholder from ending a user ID or a room
/// alias that starts before it (LR-4).
pub open spec fn placeholder(kind: Kind, tag: Seq<u8>) -> Seq<u8> {
    seq![b'<'] + kind_word(kind) + seq![b':', b':'] + tag + seq![b'>']
}

/// LR-2. What `apply` returns when it is given the wrong number of tags:
/// `<mismatch>`.
pub open spec fn mismatch_marker() -> Seq<u8> {
    seq![b'<', b'm', b'i', b's', b'm', b'a', b't', b'c', b'h', b'>']
}

/// LR-6. What ends a value that was cut: `<truncated>`.
pub open spec fn truncation_marker() -> Seq<u8> {
    seq![b'<', b't', b'r', b'u', b'n', b'c', b'a', b't', b'e', b'd', b'>']
}

/// Where the span before the `k`-th ends: the start of the gap before the
/// `k`-th span.
pub open spec fn prev_end(spans: Seq<SpanModel>, k: int) -> int {
    if k <= 0 {
        0
    } else {
        spans[k - 1].end
    }
}

/// LR-2, LR-3. The substituted text up to and with the placeholder of the
/// `k`-th span: for each span in turn, the bytes between the span before it
/// and it, unchanged, and then its placeholder.
pub open spec fn render(s: Seq<u8>, spans: Seq<SpanModel>, tags: Seq<Seq<u8>>, k: int) -> Seq<u8>
    decreases k,
{
    if k <= 0 {
        Seq::empty()
    } else {
        render(s, spans, tags, k - 1) + s.subrange(prev_end(spans, k - 1), spans[k - 1].start)
            + placeholder(spans[k - 1].kind, tags[k - 1])
    }
}

/// LR-2, LR-3. The substituted text: every span replaced by its placeholder,
/// and the bytes after the last span unchanged.
pub open spec fn spec_apply(s: Seq<u8>, spans: Seq<SpanModel>, tags: Seq<Seq<u8>>) -> Seq<u8> {
    render(s, spans, tags, spans.len() as int) + s.subrange(
        prev_end(spans, spans.len() as int),
        s.len() as int,
    )
}

/// LR-2, LR-3. `g` gives each byte of `o` its origin, the position of the
/// byte of `s` it copies or a negative number for a byte of a placeholder,
/// such that every copy is faithful and copies a byte outside every span, the
/// copies keep the order of the input, and every byte outside the spans is
/// copied.
pub open spec fn copies_outside_spans(
    s: Seq<u8>,
    spans: Seq<SpanModel>,
    o: Seq<u8>,
    g: Seq<int>,
) -> bool {
    &&& o.len() == g.len()
    &&& forall|x: int|
        0 <= x < o.len() && #[trigger] g[x] >= 0 ==> g[x] < s.len() && o[x] == s[g[x]] && !covered(
            spans,
            g[x],
        )
    &&& forall|x: int, y: int|
        #![trigger g[x], g[y]]
        0 <= x < y < o.len() && g[x] >= 0 && g[y] >= 0 ==> g[x] < g[y]
    &&& forall|q: int|
        0 <= q < s.len() && !#[trigger] covered(spans, q) ==> exists|x: int|
            0 <= x < o.len() && #[trigger] g[x] == q
}

/// LR-6. A byte a cut value may not end with: a hostname byte or `]`, which
/// could end a known server name, and `$` and `!`, which the marker would
/// turn into an event ID or a room ID.
pub open spec fn is_unsafe_tail(b: u8) -> bool {
    is_host_byte(b) || b == b']' || b == b'$' || b == b'!'
}

/// LR-6. Where a value is cut: at `k`, moved back past every byte a cut value
/// may not end with.
pub open spec fn cut_point(o: Seq<u8>, k: int) -> int
    decreases k,
{
    if 0 < k <= o.len() && is_unsafe_tail(o[k - 1]) {
        cut_point(o, k - 1)
    } else {
        k
    }
}

/// LR-6. The bounded value: `o` itself if it is at most `MAX_VALUE_BYTES`
/// long, otherwise `o` cut to leave room for the marker, and the marker.
pub open spec fn spec_truncate(o: Seq<u8>) -> Seq<u8> {
    if o.len() <= MAX_VALUE_BYTES {
        o
    } else {
        o.subrange(0, cut_point(o, MAX_VALUE_BYTES - 11)) + truncation_marker()
    }
}

/// The bytes of each of `tags`.
pub open spec fn tag_seqs(tags: Seq<Tag>) -> Seq<Seq<u8>> {
    Seq::new(tags.len(), |k: int| tags[k]@)
}

/// LR-4. `o[a..b]` equals a kept server name, ASCII case ignored, between
/// two hostname boundaries.
pub open spec fn known_name_at(o: Seq<u8>, known: Seq<Seq<u8>>, a: int, b: int) -> bool {
    &&& name_at(o, known, a, b)
    &&& a == 0 || !is_host_byte(o[a - 1])
    &&& b == o.len() || !is_host_byte(o[b])
}

/// LR-4, LR-9. `o[a..b]` is a residue: text one of the identifier parsers
/// accepts as a user ID, compliant or historical, a room ID with a domain, a
/// room alias or an `mxc` URI; the span of an opaque ID, which is `!` or `$`
/// and bytes none of which is a space or a control byte (LR-9); text a
/// secret pattern matches; or a kept server name between hostname
/// boundaries.
pub open spec fn is_residue(o: Seq<u8>, known: Seq<Seq<u8>>, a: int, b: int) -> bool {
    ||| user_id_acceptable(o.subrange(a, b))
    ||| room_id_has_domain(o.subrange(a, b))
    ||| opaque_span_ok(o.subrange(a, b), b'!')
    ||| room_alias_ok(o.subrange(a, b))
    ||| opaque_span_ok(o.subrange(a, b), b'$')
    ||| mxc_uri_ok(o.subrange(a, b))
    ||| secret_ok(o.subrange(a, b))
    ||| known_name_at(o, known, a, b)
}

/// LR-4. No residue: no substring of `o` is a residue.
pub open spec fn residue_free(o: Seq<u8>, known: Seq<Seq<u8>>) -> bool {
    forall|a: int, b: int| 0 <= a < b <= o.len() ==> !#[trigger] is_residue(o, known, a, b)
}

/// LR-6. The most bytes `apply` returns for one value: 16 KiB.
pub const MAX_VALUE_BYTES: usize = 16_384;

/// Why a text is not a tag.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TagError {
    /// The text is shorter than 4 bytes or longer than 16.
    Length,
    /// The text has a byte outside `0-9 a-f`.
    Byte,
}

/// What a placeholder shows in place of a span's text: 4 to 16 bytes of
/// `0-9 a-f`, which the logging layer computes as a keyed hash of the text.
pub struct Tag {
    hex: Vec<u8>,
}

impl View for Tag {
    type V = Seq<u8>;

    open spec fn view(&self) -> Seq<u8> {
        self.bytes()
    }
}

impl Tag {
    /// The tag's bytes.
    pub closed spec fn bytes(self) -> Seq<u8> {
        self.hex@
    }

    /// LR-5. The bytes are a tag.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        tag_ok(self.hex@)
    }

    /// Makes a tag of `text`.
    ///
    /// LR-5: the answer is `Ok` exactly when the text is 4 to 16 bytes of
    /// `0-9 a-f`, so no tag holds a sigil, a `.`, a `/` or a capital. LR-7:
    /// no precondition and no panic.
    ///
    /// # Errors
    ///
    /// [`TagError::Length`] for a text of the wrong length, otherwise
    /// [`TagError::Byte`] for a byte outside `0-9 a-f`.
    pub fn new(text: &str) -> (r: Result<Tag, TagError>)
        ensures
            r is Ok <==> tag_ok(encode_utf8(text@)),
            r matches Ok(tag) ==> tag@ == encode_utf8(text@),
    {
        let b = text.as_bytes();
        let len = b.len();
        if len < 4 || len > 16 {
            return Err(TagError::Length);
        }
        let mut hex: Vec<u8> = Vec::new();
        let mut k: usize = 0;
        while k < len
            invariant
                k <= len == b@.len(),
                4 <= len <= 16,
                b@ == encode_utf8(text@),
                hex@ == b@.take(k as int),
                forall|t: int| 0 <= t < k ==> is_tag_byte(#[trigger] b@[t]),
            decreases len - k,
        {
            let byte = b[k];
            if !(digit(byte) || (b'a' <= byte && byte <= b'f')) {
                return Err(TagError::Byte);
            }
            hex.push(byte);
            proof {
                assert(hex@ =~= b@.take(k + 1));
            }
            k += 1;
        }
        proof {
            assert(b@.take(k as int) =~= b@);
        }
        Ok(Tag { hex })
    }

    /// The tag's bytes.
    pub fn as_bytes(&self) -> (r: &[u8])
        ensures
            r@ == self@,
            tag_ok(r@),
    {
        proof {
            use_type_invariant(self);
        }
        self.hex.as_slice()
    }
}

/// Appends `b[from..to]` to `out`.
fn push_range(out: &mut Vec<u8>, b: &[u8], from: usize, to: usize)
    requires
        from <= to <= b@.len(),
    ensures
        final(out)@ == old(out)@ + b@.subrange(from as int, to as int),
{
    let ghost before = out@;
    let mut k = from;
    while k < to
        invariant
            from <= k <= to <= b@.len(),
            out@ == before + b@.subrange(from as int, k as int),
        decreases to - k,
    {
        out.push(b[k]);
        proof {
            assert(out@ =~= before + b@.subrange(from as int, k + 1));
        }
        k += 1;
    }
}

/// Appends the word of `kind` to `out`.
fn push_word(out: &mut Vec<u8>, kind: Kind)
    ensures
        final(out)@ == old(out)@ + kind_word(kind),
{
    let ghost before = out@;
    match kind {
        Kind::User => {
            out.push(b'u');
            out.push(b's');
            out.push(b'e');
            out.push(b'r');
        },
        Kind::Room => {
            out.push(b'r');
            out.push(b'o');
            out.push(b'o');
            out.push(b'm');
        },
        Kind::Alias => {
            out.push(b'a');
            out.push(b'l');
            out.push(b'i');
            out.push(b'a');
            out.push(b's');
        },
        Kind::Event => {
            out.push(b'e');
            out.push(b'v');
            out.push(b'e');
            out.push(b'n');
            out.push(b't');
        },
        Kind::Mxc => {
            out.push(b'm');
            out.push(b'x');
            out.push(b'c');
        },
        Kind::Secret => {
            out.push(b's');
            out.push(b'e');
            out.push(b'c');
            out.push(b'r');
            out.push(b'e');
            out.push(b't');
        },
        Kind::Server => {
            out.push(b's');
            out.push(b'e');
            out.push(b'r');
            out.push(b'v');
            out.push(b'e');
            out.push(b'r');
        },
    }
    proof {
        assert(out@ =~= before + kind_word(kind));
    }
}

/// Appends the placeholder for a span of `kind` with `tag` to `out`.
fn push_placeholder(out: &mut Vec<u8>, kind: Kind, tag: &[u8])
    ensures
        final(out)@ == old(out)@ + placeholder(kind, tag@),
{
    let ghost before = out@;
    out.push(b'<');
    push_word(out, kind);
    out.push(b':');
    out.push(b':');
    push_range(out, tag, 0, tag.len());
    out.push(b'>');
    proof {
        assert(tag@.subrange(0, tag@.len() as int) =~= tag@);
        assert(out@ =~= before + placeholder(kind, tag@));
    }
}

/// The marker for the wrong number of tags.
#[expect(clippy::vec_init_then_push, reason = "Verus's API-safety check rejects `vec!`")]
fn mismatch() -> (out: Vec<u8>)
    ensures
        out@ == mismatch_marker(),
{
    let mut out: Vec<u8> = Vec::new();
    out.push(b'<');
    out.push(b'm');
    out.push(b'i');
    out.push(b's');
    out.push(b'm');
    out.push(b'a');
    out.push(b't');
    out.push(b'c');
    out.push(b'h');
    out.push(b'>');
    proof {
        assert(out@ =~= mismatch_marker());
    }
    out
}

/// Whether a cut value may not end with `b`.
fn unsafe_tail(b: u8) -> (r: bool)
    ensures
        r == is_unsafe_tail(b),
{
    dns_char(b) || b == b']' || b == b'$' || b == b'!'
}

/// Bounds `out` to `MAX_VALUE_BYTES`.
fn truncate(out: Vec<u8>) -> (r: Vec<u8>)
    ensures
        r@ == spec_truncate(out@),
{
    if out.len() <= MAX_VALUE_BYTES {
        return out;
    }
    let mut out = out;
    let ghost whole = out@;
    let mut k: usize = MAX_VALUE_BYTES - 11;
    while k > 0 && unsafe_tail(out.as_slice()[k - 1])
        invariant
            k <= MAX_VALUE_BYTES - 11 < whole.len(),
            out@ == whole,
            cut_point(whole, k as int) == cut_point(whole, MAX_VALUE_BYTES - 11),
        decreases k,
    {
        k -= 1;
    }
    out.truncate(k);
    let ghost kept = out@;
    out.push(b'<');
    out.push(b't');
    out.push(b'r');
    out.push(b'u');
    out.push(b'n');
    out.push(b'c');
    out.push(b'a');
    out.push(b't');
    out.push(b'e');
    out.push(b'd');
    out.push(b'>');
    proof {
        assert(kept =~= whole.subrange(0, k as int));
        assert(out@ =~= kept + truncation_marker());
    }
    out
}

/// Replaces each span of `found` with `<kind::tag>`, taking the tags in the
/// order of the spans, and bounds the result. The kinds' words are `user`,
/// `room`, `alias`, `event`, `mxc`, `secret` and `server`.
///
/// LR-2: with one tag for each span the result is the substituted text,
/// which holds a placeholder in place of each span and no byte of a span;
/// with any other number of tags it is `<mismatch>` and none of the value.
/// LR-3: the bytes outside the spans are copied unchanged and in order.
/// LR-4: no substring of the result is accepted by the identifier parsers,
/// matched by a secret pattern, or a kept server name between hostname
/// boundaries. LR-6: the result is at most `MAX_VALUE_BYTES` long; a longer
/// substituted text is cut after substitution and ends with `<truncated>`.
/// LR-7: no precondition and no panic.
#[expect(
    clippy::needless_pass_by_value,
    reason = "taking the `Found` by value is the design: one `Found`, one `apply` (docs/verification.md, component 6)"
)]
pub fn apply(found: Found, tags: &[Tag]) -> (out: Vec<u8>)
    ensures
        tags@.len() == found.spans().len() ==> out@ == spec_truncate(
            spec_apply(found.input(), found.spans(), tag_seqs(tags@)),
        ),
        tags@.len() != found.spans().len() ==> out@ == mismatch_marker(),
        out@.len() <= MAX_VALUE_BYTES,
        residue_free(out@, found.known()),
{
    let count = found.checked_count();
    let ghost s = found.input();
    let ghost spans = found.spans();
    let ghost known = found.known();
    let ghost all = tag_seqs(tags@);
    if tags.len() != count {
        proof {
            lemma_lr4_marker_no_residue(known);
        }
        return mismatch();
    }
    let input = found.value();
    let len = input.len();
    let mut out: Vec<u8> = Vec::new();
    let mut pos: usize = 0;
    let mut k: usize = 0;
    while k < count
        invariant
            k <= count == spans.len() == tags@.len(),
            len == s.len(),
            input@ == s,
            spans == found.spans(),
            all == tag_seqs(tags@),
            spans_in_order(s, spans),
            pos == prev_end(spans, k as int),
            pos <= len,
            out@ == render(s, spans, all, k as int),
            forall|j: int| 0 <= j < k ==> tag_ok(#[trigger] all[j]),
        decreases count - k,
    {
        let span = found.span(k);
        proof {
            assert(spans[k as int] == span.model());
            if k > 0 {
                assert(spans[k - 1].end <= spans[k as int].start);
            }
        }
        push_range(&mut out, input, pos, span.start);
        push_placeholder(&mut out, span.kind, tags[k].as_bytes());
        pos = span.end;
        k += 1;
    }
    push_range(&mut out, input, pos, len);
    proof {
        assert(forall|j: int| 0 <= j < all.len() ==> tag_ok(#[trigger] all[j]));
        lemma_lr4_no_residue(s, known, all);
        lemma_lr6_bounded(out@);
    }
    truncate(out)
}

/// The cut is at or before `k`, and the byte before it is one a cut value
/// may end with.
pub proof fn lemma_cut_point(o: Seq<u8>, k: int)
    requires
        0 <= k <= o.len(),
    ensures
        0 <= cut_point(o, k) <= k,
        cut_point(o, k) == 0 || !is_unsafe_tail(o[cut_point(o, k) - 1]),
    decreases k,
{
    if 0 < k && is_unsafe_tail(o[k - 1]) {
        lemma_cut_point(o, k - 1);
    }
}

/// LR-2. Coverage: the substituted text up to the `k`-th span's placeholder
/// is the text up to the placeholder before it, the bytes of the value
/// between the two spans, and the `k`-th placeholder. No byte of a span is
/// among them.
pub proof fn lemma_lr2_placeholder_in_place_of_each_span(
    s: Seq<u8>,
    spans: Seq<SpanModel>,
    tags: Seq<Seq<u8>>,
    k: int,
)
    requires
        0 <= k < spans.len(),
    ensures
        render(s, spans, tags, k + 1) == render(s, spans, tags, k) + s.subrange(
            prev_end(spans, k),
            spans[k].start,
        ) + placeholder(spans[k].kind, tags[k]),
{
}

/// LR-3. Preservation: with no span, the substituted text is the value, and
/// in general it ends with the bytes of the value after the last span.
pub proof fn lemma_lr3_bytes_outside_spans_are_copied(
    s: Seq<u8>,
    spans: Seq<SpanModel>,
    tags: Seq<Seq<u8>>,
)
    ensures
        spans.len() == 0 ==> spec_apply(s, spans, tags) == s,
        spec_apply(s, spans, tags) == render(s, spans, tags, spans.len() as int) + s.subrange(
            prev_end(spans, spans.len() as int),
            s.len() as int,
        ),
{
    if spans.len() == 0 {
        assert(spec_apply(s, spans, tags) =~= s);
    }
}

/// LR-5. Tags: no part of a tag is an identifier the parsers accept or a
/// text a secret pattern matches, because its bytes are `0-9 a-f`.
pub proof fn lemma_lr5_no_part_of_a_tag_is_an_identifier(tag: Seq<u8>, a: int, b: int)
    requires
        tag_ok(tag),
        0 <= a < b <= tag.len(),
    ensures
        !user_id_acceptable(tag.subrange(a, b)),
        !room_id_ok(tag.subrange(a, b)),
        !room_alias_ok(tag.subrange(a, b)),
        !event_id_ok(tag.subrange(a, b)),
        !mxc_uri_ok(tag.subrange(a, b)),
        !secret_ok(tag.subrange(a, b)),
{
    let w = tag.subrange(a, b);
    assert forall|k: int| 0 <= k < w.len() implies is_tag_byte(#[trigger] w[k]) by {
        assert(w[k] == tag[a + k]);
    }
    assert(is_tag_byte(w[0]));
    if mxc_uri_ok(w) {
        let q = choose|q: int| mxc_split(w, q);
        assert(w[0] == b'm');
    }
    if token_ok(w) {
        assert(is_tag_byte(w[4]));
    }
    if auth_ok(w) {
        assert(is_tag_byte(w[1]));
        assert(ascii_lower(w[1]) == b'u');
    }
}

/// LR-6. Bounded output: the bounded value is at most `MAX_VALUE_BYTES`
/// long, and a value that was cut ends with the marker.
pub proof fn lemma_lr6_bounded(o: Seq<u8>)
    ensures
        spec_truncate(o).len() <= MAX_VALUE_BYTES,
        o.len() > MAX_VALUE_BYTES ==> spec_truncate(o).subrange(
            spec_truncate(o).len() - 11,
            spec_truncate(o).len() as int,
        ) == truncation_marker(),
        o.len() <= MAX_VALUE_BYTES ==> spec_truncate(o) == o,
{
    if o.len() > MAX_VALUE_BYTES {
        lemma_cut_point(o, MAX_VALUE_BYTES - 11);
        let t = spec_truncate(o);
        assert(t.subrange(t.len() - 11, t.len() as int) =~= truncation_marker());
    }
}

/// LR-9 with LR-4. What no residue says of the two sigils of opaque IDs: in
/// a value with no residue, a `!` or a `$` is the last byte or stands before
/// a space or a control byte, and no room ID with a domain starts at it. So
/// each `!x` and each `$x` of the input went into a span.
pub proof fn lemma_lr9_no_sigil_before_a_visible_byte(o: Seq<u8>, known: Seq<Seq<u8>>, a: int)
    requires
        residue_free(o, known),
        0 <= a < o.len(),
        o[a] == b'!' || o[a] == b'$',
    ensures
        a + 1 == o.len() || o[a + 1] <= 0x20 || o[a + 1] == 0x7f,
        forall|b: int| a < b <= o.len() ==> !room_id_has_domain(#[trigger] o.subrange(a, b)),
{
    if a + 1 < o.len() && o[a + 1] > 0x20 && o[a + 1] != 0x7f {
        let w = o.subrange(a, a + 2);
        assert(w[0] == o[a]);
        assert(w[1] == o[a + 1]);
        assert(is_residue(o, known, a, a + 2));
    }
    assert forall|b: int| a < b <= o.len() implies !room_id_has_domain(
        #[trigger] o.subrange(a, b),
    ) by {
        if room_id_has_domain(o.subrange(a, b)) {
            assert(is_residue(o, known, a, b));
        }
    }
}

/// LR-9 against LR-4 as it stood. Every residue of LR-9 is text the room ID
/// or the event ID parser accepts, so LR-9 asks for no more than LR-4 did.
/// It asks for less by the opaque IDs that hold a space or a control byte
/// after their sigil, and by nothing else: `!`, a space and `r` are a room
/// ID to the parser and no residue.
pub proof fn lemma_lr9_what_lr4_gives_up(w: Seq<u8>)
    ensures
        opaque_span_ok(w, b'!') || room_id_has_domain(w) ==> room_id_ok(w),
        opaque_span_ok(w, b'$') ==> event_id_ok(w),
        room_id_ok(w) && !room_id_has_domain(w) && !opaque_span_ok(w, b'!') ==> exists|k: int|
            1 <= k < w.len() && ((#[trigger] w[k]) <= 0x20 || w[k] == 0x7f),
        event_id_ok(w) && !opaque_span_ok(w, b'$') ==> exists|k: int|
            1 <= k < w.len() && ((#[trigger] w[k]) <= 0x20 || w[k] == 0x7f),
        ({
            let left = seq![b'!', b' ', b'r'];
            room_id_ok(left) && !room_id_has_domain(left) && !opaque_span_ok(left, b'!')
        }),
{
}

/// LR-9. The text of Q114 keeps its text. No match of a kind other than
/// `server` starts at any byte of `failed! retrying in 5s`; with no known
/// server name the redactor finds no span in it; and what `apply` then
/// writes for it is the text itself.
pub proof fn lemma_lr9_the_text_of_q114_is_kept()
    ensures
        ({
            let s = seq![
                b'f',
                b'a',
                b'i',
                b'l',
                b'e',
                b'd',
                b'!',
                b' ',
                b'r',
                b'e',
                b't',
                b'r',
                b'y',
                b'i',
                b'n',
                b'g',
                b' ',
                b'i',
                b'n',
                b' ',
                b'5',
                b's',
            ];
            let none = Seq::<Seq<u8>>::empty();
            &&& forall|j: int| 0 <= j < s.len() ==> !#[trigger] starts_free(s, j)
            &&& spec_find(s, none) == Seq::<SpanModel>::empty()
            &&& spec_truncate(spec_apply(s, spec_find(s, none), none)) == s
        }),
{
    let s = seq![
        b'f',
        b'a',
        b'i',
        b'l',
        b'e',
        b'd',
        b'!',
        b' ',
        b'r',
        b'e',
        b't',
        b'r',
        b'y',
        b'i',
        b'n',
        b'g',
        b' ',
        b'i',
        b'n',
        b' ',
        b'5',
        b's',
    ];
    let none = Seq::<Seq<u8>>::empty();
    assert forall|k: int| 0 <= k < s.len() implies #[trigger] s[k] != b':' by {}
    assert forall|j: int| 0 <= j < s.len() implies !#[trigger] starts_free(s, j) by {
        assert forall|e: int, kind: Kind| !#[trigger] super::pattern::free_at(s, j, e, kind) by {
            if super::pattern::free_at(s, j, e, kind) {
                let x = s.subrange(j, e);
                assert(x[0] == s[j]);
                if j == 6 {
                    assert(x.len() < 2 || x[1] == s[7]);
                    assert forall|k: int| 0 <= k < x.len() implies #[trigger] x[k] != b':' by {
                        assert(x[k] == s[j + k]);
                    }
                    super::pattern::lemma_no_colon_not_delimited(x, b'!');
                } else if j == 1 {
                    assert(x.len() < 2 || x[1] == s[2]);
                }
            }
        }
    }
    lemma_scan_finds_nothing(s, 0, false);
    assert(spec_apply(s, spec_find(s, none), none) =~= s);
}

/// With no kept server name, the scan finds nothing from `i` on where no
/// match of another kind starts.
proof fn lemma_scan_finds_nothing(s: Seq<u8>, i: int, fresh: bool)
    requires
        0 <= i,
        forall|j: int| i <= j < s.len() ==> !#[trigger] starts_free(s, j),
    ensures
        super::scan::scan(s, Seq::<Seq<u8>>::empty(), i, fresh) == Seq::<SpanModel>::empty(),
    decreases s.len() - i,
{
    if i < s.len() {
        let none = Seq::<Seq<u8>>::empty();
        reveal(super::scan::next_match);
        assert(!starts_free(s, i));
        assert forall|e: int| !#[trigger] super::scan::is_longest(s, none, i, e, fresh) by {
            assert forall|kind: Kind|
                !#[trigger] super::pattern::match_at(s, none, i, e, kind, fresh) by {
                super::pattern::lemma_lr8_no_names_no_server_match(s, i, e, fresh);
                if !(kind is Server) {
                    assert(!super::pattern::free_at(s, i, e, kind));
                }
            }
        }
        assert(super::scan::next_match(s, none, i, fresh) is None);
        lemma_scan_finds_nothing(s, i + 1, false);
    }
}

} // verus!
