// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The scan: at each position the leftmost, longest match, grown over every
//! match that starts inside it, then on after it (LR-1, LR-8, LR-10); and
//! whether the value holds a secret, whatever span it lies in (LR-13).
use super::pattern::{Kind, KnownServers, Runs, longest_free, longest_server};
#[cfg(verus_only)]
use super::pattern::{
    access_token_key, all_admissible, ascii_lower, auth_colon_at, auth_name_at, auth_value_at,
    authorization_title, bearer_secret, colon_example_org, free_at, is_auth_byte, is_name_close,
    is_ows, is_span_end, is_token_byte, kind_longest, lemma_a_span_of, lemma_auth_value,
    lemma_lr8_no_names_no_server_match, match_at, server_at, token_key_at, token_ok,
};
#[cfg(verus_only)]
use crate::ids::{
    delimited_ok, dns_name_ok, hostname_ok, is_dns_char, is_media_char, lemma_server_name_bytes,
    localpart_ends, mxc_split, mxc_uri_ok, server_name_ok, server_split,
};
use vstd::prelude::*;

verus! {

/// A span of the model: the bytes from `start` up to `end` start with a match
/// of `kind` and run over every match that starts inside them (LR-10).
pub ghost struct SpanModel {
    /// The offset of the span's first byte.
    pub start: int,
    /// The offset after the span's last byte.
    pub end: int,
    /// What the span holds.
    pub kind: Kind,
}

/// Some kind has a match from `i` up to `e`.
pub open spec fn any_match(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int, fresh: bool) -> bool {
    exists|kind: Kind| match_at(s, known, i, e, kind, fresh)
}

/// LR-1. `e` ends the longest match at `i`: a match ends there, and none ends
/// later.
pub open spec fn is_longest(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int, fresh: bool) -> bool {
    &&& any_match(s, known, i, e, fresh)
    &&& forall|e2: int| e2 > e ==> !#[trigger] any_match(s, known, i, e2, fresh)
}

/// The place of a kind in the order that settles a tie between kinds.
pub open spec fn rank(kind: Kind) -> int {
    match kind {
        Kind::User => 0,
        Kind::Room => 1,
        Kind::Alias => 2,
        Kind::Event => 3,
        Kind::Mxc => 4,
        Kind::Secret => 5,
        Kind::Server => 6,
    }
}

/// LR-1. The kind of the match from `i` up to `e`: the first kind, in the
/// order of [`Kind`]'s variants, that has that match.
pub open spec fn first_kind(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int, fresh: bool) -> Kind {
    if match_at(s, known, i, e, Kind::User, fresh) {
        Kind::User
    } else if match_at(s, known, i, e, Kind::Room, fresh) {
        Kind::Room
    } else if match_at(s, known, i, e, Kind::Alias, fresh) {
        Kind::Alias
    } else if match_at(s, known, i, e, Kind::Event, fresh) {
        Kind::Event
    } else if match_at(s, known, i, e, Kind::Mxc, fresh) {
        Kind::Mxc
    } else if match_at(s, known, i, e, Kind::Secret, fresh) {
        Kind::Secret
    } else {
        Kind::Server
    }
}

/// LR-1. The match the scan takes at `i`: the longest one over every kind,
/// if any kind has a match there.
#[verifier::opaque]
pub open spec fn next_match(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, fresh: bool) -> Option<
    SpanModel,
> {
    if exists|e: int| is_longest(s, known, i, e, fresh) {
        let e = choose|e: int| is_longest(s, known, i, e, fresh);
        Some(SpanModel { start: i, end: e, kind: first_kind(s, known, i, e, fresh) })
    } else {
        None
    }
}

/// LR-10. Where the longest match at `p` ends, for a position inside a span,
/// where no span ends; `p` itself when no match starts there.
pub open spec fn end_inside(s: Seq<u8>, known: Seq<Seq<u8>>, p: int) -> int {
    match next_match(s, known, p, false) {
        Some(m) => m.end,
        None => p,
    }
}

/// LR-10. The furthest end of a match that starts at `p` or after it and
/// before `e`, or `e` when none of them ends after `e`.
pub open spec fn furthest(s: Seq<u8>, known: Seq<Seq<u8>>, p: int, e: int) -> int
    decreases e - p,
{
    if p >= e {
        e
    } else {
        let here = end_inside(s, known, p);
        let rest = furthest(s, known, p + 1, e);
        if here > rest {
            here
        } else {
            rest
        }
    }
}

/// LR-10. Where the span ends that starts with the match from `i` up to `e`:
/// past the end of every match that starts inside it, after its first byte,
/// for as long as such a match reaches further. A match that starts where the
/// span ends is not inside it.
pub open spec fn span_end(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int) -> int
    decreases s.len() - e,
{
    let f = furthest(s, known, i + 1, e);
    if e < f <= s.len() {
        span_end(s, known, i, f)
    } else {
        e
    }
}

/// LR-1, LR-10. The spans the scan finds from `i` on. `fresh` says that a
/// span ends at `i`. Where a match starts, the scan takes the longest one,
/// of the first kind that has it, grows it over every match that starts
/// inside it (`span_end`), and goes on after it; elsewhere it steps over one
/// byte.
pub open spec fn scan(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, fresh: bool) -> Seq<SpanModel>
    decreases s.len() - i,
{
    if i < 0 || i >= s.len() {
        Seq::empty()
    } else {
        match next_match(s, known, i, fresh) {
            Some(m) => {
                let end = span_end(s, known, i, m.end);
                if i < m.end <= end <= s.len() {
                    seq![SpanModel { start: i, end, kind: m.kind }] + scan(s, known, end, true)
                } else {
                    Seq::empty()
                }
            },
            None => scan(s, known, i + 1, false),
        }
    }
}

/// LR-1. The spans of `s`, given the kept server names `known`.
pub open spec fn spec_find(s: Seq<u8>, known: Seq<Seq<u8>>) -> Seq<SpanModel> {
    scan(s, known, 0, false)
}

/// `p` is inside one of `spans`.
#[verifier::opaque]
pub open spec fn covered(spans: Seq<SpanModel>, p: int) -> bool {
    exists|k: int| #![trigger spans[k]] 0 <= k < spans.len() && spans[k].start <= p < spans[k].end
}

/// One of `spans` starts at `p`.
#[verifier::opaque]
pub open spec fn starts_at(spans: Seq<SpanModel>, p: int) -> bool {
    exists|k: int| #![trigger spans[k]] 0 <= k < spans.len() && spans[k].start == p
}

/// One of `spans` ends at `p`.
#[verifier::opaque]
pub open spec fn ends_at(spans: Seq<SpanModel>, p: int) -> bool {
    exists|k: int| #![trigger spans[k]] 0 <= k < spans.len() && spans[k].end == p
}

/// Whether a span ends at `p`, for the spans found from `from` on.
pub open spec fn fresh_at(spans: Seq<SpanModel>, from: int, fresh: bool, p: int) -> bool {
    (p == from && fresh) || ends_at(spans, p)
}

/// LR-1, LR-10. `span` is what the scan makes of the match it takes at the
/// span's start: the kind of that match, and the end `span_end` gives it.
/// `fresh` says that a span ends at the span's start.
pub open spec fn grown(s: Seq<u8>, known: Seq<Seq<u8>>, span: SpanModel, fresh: bool) -> bool {
    match next_match(s, known, span.start, fresh) {
        Some(m) => span.kind == m.kind && span.end == span_end(s, known, span.start, m.end),
        None => false,
    }
}

/// LR-1, LR-10. The match `span` starts with ends at `e`: it is the longest
/// match at the span's start, of the first kind that has it, and `span` ends
/// where `span_end` puts the end of that match.
pub open spec fn first_match_ends(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    span: SpanModel,
    fresh: bool,
    e: int,
) -> bool {
    &&& span.start < e <= span.end
    &&& match_at(s, known, span.start, e, span.kind, fresh)
    &&& is_longest(s, known, span.start, e, fresh)
    &&& span.kind == first_kind(s, known, span.start, e, fresh)
    &&& span.end == span_end(s, known, span.start, e)
}

/// LR-10. Byte `p` of `s` lies inside a match: one of any kind, from a start
/// `i` at or before `p` to an end after `p`, with the boundary before a known
/// name at `i` read as the scan reads it, which is whether one of `spans`
/// ends at `i`.
pub open spec fn in_a_match(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    p: int,
) -> bool {
    exists|i: int, e: int, kind: Kind|
        i <= p < e && #[trigger] match_at(s, known, i, e, kind, ends_at(spans, i))
}

/// LR-13. Some text of `s` is a match of kind `Secret`, wherever it starts
/// and whichever span it lies in.
pub open spec fn secret_in(s: Seq<u8>) -> bool {
    exists|i: int, e: int| #[trigger] free_at(s, i, e, Kind::Secret)
}

/// LR-1, LR-10. What holds of the spans found from `from` on: they lie in the
/// input, in order and apart; each starts with the leftmost, longest match
/// where it starts and is grown over every match that starts inside it; and
/// no match starts at a position outside them.
pub open spec fn spans_from(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    from: int,
    fresh: bool,
) -> bool {
    &&& forall|k: int|
        #![trigger spans[k]]
        0 <= k < spans.len() ==> from <= spans[k].start < spans[k].end <= s.len()
    &&& forall|j: int, k: int|
        #![trigger spans[j], spans[k]]
        0 <= j < k < spans.len() ==> spans[j].end <= spans[k].start
    &&& forall|k: int|
        #![trigger spans[k]]
        0 <= k < spans.len() ==> grown(
            s,
            known,
            spans[k],
            fresh_at(spans, from, fresh, spans[k].start),
        )
    &&& forall|p: int, e: int, kind: Kind|
        from <= p < s.len() && !covered(spans, p) ==> !#[trigger] match_at(
            s,
            known,
            p,
            e,
            kind,
            fresh_at(spans, from, fresh, p),
        )
}

/// LR-1. What holds of the spans of a whole input.
pub open spec fn spans_ok(s: Seq<u8>, known: Seq<Seq<u8>>, spans: Seq<SpanModel>) -> bool {
    spans_from(s, known, spans, 0, false)
}

/// LR-1. The spans lie in the input, in order and apart.
pub open spec fn spans_in_order(s: Seq<u8>, spans: Seq<SpanModel>) -> bool {
    &&& forall|k: int|
        #![trigger spans[k]]
        0 <= k < spans.len() ==> 0 <= spans[k].start < spans[k].end <= s.len()
    &&& forall|j: int, k: int|
        #![trigger spans[j], spans[k]]
        0 <= j < k < spans.len() ==> spans[j].end <= spans[k].start
}

/// The best match among the kinds of rank below `upto`: none of them has a
/// match, or `best` is the longest, and of the first kind that has it.
spec fn best_upto(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    i: int,
    fresh: bool,
    upto: int,
    best: Option<(usize, Kind)>,
) -> bool {
    match best {
        None => forall|e: int, kind: Kind|
            rank(kind) < upto ==> !#[trigger] match_at(s, known, i, e, kind, fresh),
        Some((end, top)) => {
            &&& rank(top) < upto
            &&& match_at(s, known, i, end as int, top, fresh)
            &&& forall|e: int, kind: Kind|
                rank(kind) < upto && e > end ==> !#[trigger] match_at(s, known, i, e, kind, fresh)
            &&& forall|kind: Kind|
                rank(kind) < rank(top) ==> !#[trigger] match_at(
                    s,
                    known,
                    i,
                    end as int,
                    kind,
                    fresh,
                )
        },
    }
}

/// A span as `find` keeps it.
#[derive(Clone, Copy)]
pub(crate) struct Span {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) kind: Kind,
}

impl Span {
    /// The span of the model this span stands for.
    pub(crate) open spec fn model(self) -> SpanModel {
        SpanModel { start: self.start as int, end: self.end as int, kind: self.kind }
    }
}

/// The models of a list of spans.
pub(crate) open spec fn models(spans: Seq<Span>) -> Seq<SpanModel> {
    Seq::new(spans.len(), |k: int| spans[k].model())
}

/// One value of a log record with the spans [`find`] found in it. It keeps
/// the value and the spans in private fields, so [`super::apply`] cannot be
/// handed spans that `find` did not compute for that value.
pub struct Found {
    input: Vec<u8>,
    spans: Vec<Span>,
    /// The kept server names `find` was given. It is ghost state, erased from
    /// the built code; the underscore tells rustc the field is unread there on
    /// purpose.
    _known: Ghost<Seq<Seq<u8>>>,
}

impl Found {
    /// The value `find` was given.
    pub closed spec fn input(self) -> Seq<u8> {
        self.input@
    }

    /// The spans `find` found, in order.
    pub closed spec fn spans(self) -> Seq<SpanModel> {
        models(self.spans@)
    }

    /// The kept server names `find` was given.
    pub closed spec fn known(self) -> Seq<Seq<u8>> {
        self._known@
    }

    /// LR-1. The spans are those of the value, for admissible names.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        &&& models(self.spans@) == spec_find(self.input@, self._known@)
        &&& all_admissible(self._known@)
    }

    /// How many spans the value has, with what `apply` relies on: the spans
    /// are those of the value, in order, for admissible names.
    pub(crate) fn checked_count(&self) -> (n: usize)
        ensures
            n == self.spans().len(),
            self.spans() == spec_find(self.input(), self.known()),
            spans_in_order(self.input(), self.spans()),
            all_admissible(self.known()),
    {
        proof {
            use_type_invariant(self);
            lemma_scan_spans(self.input@, self._known@, 0, false);
        }
        self.spans.len()
    }

    /// How many spans the value has. The logging layer computes one tag for
    /// each.
    pub fn span_count(&self) -> (n: usize)
        ensures
            n == self.spans().len(),
    {
        self.spans.len()
    }

    /// The kind of the `k`-th span, or `None` when there are not that many.
    pub fn kind(&self, k: usize) -> (r: Option<Kind>)
        ensures
            k < self.spans().len() ==> r == Some(self.spans()[k as int].kind),
            k >= self.spans().len() ==> r is None,
    {
        if k < self.spans.len() {
            Some(self.spans.as_slice()[k].kind)
        } else {
            None
        }
    }

    /// The bytes of the `k`-th span, for the logging layer to hash, or `None`
    /// when there are not that many spans.
    pub fn text(&self, k: usize) -> (r: Option<&[u8]>)
        ensures
            k >= self.spans().len() ==> r is None,
            k < self.spans().len() ==> r is Some && r->0@ == self.input().subrange(
                self.spans()[k as int].start,
                self.spans()[k as int].end,
            ),
    {
        if k >= self.spans.len() {
            return None;
        }
        let span = self.spans.as_slice()[k];
        proof {
            use_type_invariant(self);
            assert(models(self.spans@)[k as int] == span.model());
            lemma_span_bounds(self.input@, self._known@, k as int);
        }
        match self.input.as_slice().split_at_checked(span.end) {
            Some((head, _)) => match head.split_at_checked(span.start) {
                Some((_, text)) => {
                    proof {
                        assert(text@ =~= self.input@.subrange(span.start as int, span.end as int));
                    }
                    Some(text)
                },
                None => None,
            },
            None => None,
        }
    }

    /// Whether the value holds a credential the redactor finds: an
    /// `Authorization` header's value or an `access_token=` value. The
    /// logging layer keeps no clear form of a value that does (D155).
    ///
    /// LR-13: it does when some text of it is a match of kind `secret`,
    /// wherever that match starts. The kinds of the spans do not say so by
    /// themselves: a span keeps the kind of the match it starts with (LR-10),
    /// so a secret that starts inside another match lies in a span of that
    /// match's kind.
    pub fn holds_secret(&self) -> (r: bool)
        ensures
            r == secret_in(self.input()),
            // A span of kind `secret` is enough, and a secret needs a span.
            forall|k: int|
                0 <= k < self.spans().len() && (#[trigger] self.spans()[k]).kind is Secret ==> r,
            self.spans().len() == 0 ==> !r,
    {
        // A secret lies in a span, so only the spans are read again, and a
        // value without one is answered at once.
        let b = self.input.as_slice();
        let ghost s = self.input@;
        let ghost spans = self.spans();
        proof {
            use_type_invariant(self);
            lemma_find_in_order(s, self._known@);
            assert forall|k: int|
                0 <= k < spans.len() && (#[trigger] spans[k]).kind is Secret implies secret_in(
                s,
            ) by {
                lemma_a_secret_span_holds_one(s, self._known@, k);
            }
        }
        let mut runs = Runs::new(b);
        let mut k: usize = 0;
        while k < self.spans.len()
            invariant
                k <= self.spans@.len(),
                s == self.input(),
                b@ == s,
                runs.ok(s),
                spans == models(self.spans@),
                spans_in_order(s, spans),
                forall|j: int|
                    0 <= j < spans.len() && (#[trigger] spans[j]).kind is Secret ==> secret_in(s),
                forall|j: int, i: int, e: int|
                    0 <= j < k && (#[trigger] spans[j]).start <= i < spans[j].end
                        ==> !#[trigger] free_at(s, i, e, Kind::Secret),
            decreases self.spans@.len() - k,
        {
            let span = self.spans.as_slice()[k];
            proof {
                assert(spans[k as int] == span.model());
            }
            if matches!(span.kind, Kind::Secret) || secret_starts_in(
                b,
                span.start,
                span.end,
                &mut runs,
            ) {
                return true;
            }
            k += 1;
        }
        proof {
            if secret_in(s) {
                let (i, e) = choose|i: int, e: int| #[trigger] free_at(s, i, e, Kind::Secret);
                lemma_lr13_a_secret_lies_in_one_span(s, self._known@, i, e);
                let j = choose|j: int|
                    0 <= j < spans.len() && (#[trigger] spans[j]).start <= i && e <= spans[j].end;
            }
        }
        false
    }

    /// The value, for `apply`.
    pub(crate) fn value(&self) -> (r: &[u8])
        ensures
            r@ == self.input(),
    {
        self.input.as_slice()
    }

    /// The `k`-th span, for `apply`.
    pub(crate) fn span(&self, k: usize) -> (r: Span)
        requires
            k < self.spans().len(),
        ensures
            r.model() == self.spans()[k as int],
    {
        self.spans.as_slice()[k]
    }
}

/// Whether a secret starts at `from` or after it and before `to`. `runs`
/// keeps the last run read, so that a run is not read again under each secret
/// that starts inside it.
fn secret_starts_in(b: &[u8], from: usize, to: usize, runs: &mut Runs) -> (r: bool)
    requires
        from <= to <= b@.len(),
        old(runs).ok(b@),
    ensures
        final(runs).ok(b@),
        r ==> secret_in(b@),
        !r ==> forall|i: int, e: int|
            from <= i < to ==> !#[trigger] free_at(b@, i, e, Kind::Secret),
{
    let mut at = from;
    while at < to
        invariant
            from <= at <= to <= b@.len(),
            runs.ok(b@),
            forall|i: int, e: int| from <= i < at ==> !#[trigger] free_at(b@, i, e, Kind::Secret),
        decreases to - at,
    {
        if longest_free(b, at, Kind::Secret, runs).is_some() {
            return true;
        }
        at += 1;
    }
    false
}

/// Takes `cand`, the longest match of `kind`, if it is longer than the best
/// match of the kinds before `kind`.
fn pick(
    best: Option<(usize, Kind)>,
    cand: Option<usize>,
    kind: Kind,
    Ghost(s): Ghost<Seq<u8>>,
    Ghost(known): Ghost<Seq<Seq<u8>>>,
    Ghost(i): Ghost<int>,
    Ghost(fresh): Ghost<bool>,
) -> (r: Option<(usize, Kind)>)
    requires
        best_upto(s, known, i, fresh, rank(kind), best),
        kind_longest(s, known, i, kind, fresh, cand),
    ensures
        best_upto(s, known, i, fresh, rank(kind) + 1, r),
{
    proof {
        assert forall|other: Kind| rank(other) == rank(kind) implies other == kind by {}
    }
    match cand {
        Some(end) => match best {
            Some((top_end, _)) => if end > top_end {
                Some((end, kind))
            } else {
                best
            },
            None => Some((end, kind)),
        },
        None => best,
    }
}

/// The match the scan takes at `i`.
#[expect(
    clippy::manual_map,
    reason = "Verus follows a `match` directly; `Option::map` needs the closure's contract"
)]
fn longest_match(b: &[u8], i: usize, fresh: bool, known: &KnownServers, runs: &mut Runs) -> (r:
    Option<Span>)
    requires
        i < b@.len(),
        old(runs).ok(b@),
    ensures
        final(runs).ok(b@),
        r is None ==> next_match(b@, known.kept(), i as int, fresh) is None,
        r matches Some(span) ==> span.start == i && i < span.end <= b@.len() && next_match(
            b@,
            known.kept(),
            i as int,
            fresh,
        ) == Some(span.model()),
{
    let ghost s = b@;
    let ghost names = known.kept();
    let ghost at = i as int;
    let best: Option<(usize, Kind)> = None;
    let best = pick(
        best,
        longest_free(b, i, Kind::User, runs),
        Kind::User,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_free(b, i, Kind::Room, runs),
        Kind::Room,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_free(b, i, Kind::Alias, runs),
        Kind::Alias,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_free(b, i, Kind::Event, runs),
        Kind::Event,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_free(b, i, Kind::Mxc, runs),
        Kind::Mxc,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_free(b, i, Kind::Secret, runs),
        Kind::Secret,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_server(b, i, fresh, known, runs),
        Kind::Server,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    proof {
        lemma_best_is_next(s, names, at, fresh, best);
    }
    match best {
        Some((end, kind)) => Some(Span { start: i, end, kind }),
        None => None,
    }
}

/// Finds the spans of one value of a log record: a single scan from left to
/// right that at each position takes the leftmost, longest match, grows it
/// over every match that starts inside it, and goes on after it.
///
/// LR-1: the spans are `spec_find` of the value and the kept names, so they
/// are in order, do not overlap, and each starts with the leftmost, longest
/// match where it starts. LR-10: a byte of the value lies in a span exactly
/// when it lies in a match of any kind, wherever that match starts, so no
/// match is cut short by another. LR-8: the match a span of kind `Server`
/// starts with is a kept name, ASCII case ignored, between two boundaries.
/// LR-7: no precondition and no panic, on any bytes.
pub fn find(input: Vec<u8>, known: &KnownServers) -> (found: Found)
    ensures
        found.input() == input@,
        found.known() == known.kept(),
        found.spans() == spec_find(input@, known.kept()),
        forall|p: int|
            #![trigger covered(found.spans(), p)]
            0 <= p < input@.len() ==> (covered(found.spans(), p) <==> in_a_match(
                input@,
                known.kept(),
                found.spans(),
                p,
            )),
{
    let mut spans: Vec<Span> = Vec::new();
    let len = input.len();
    let ghost s = input@;
    let ghost names = known.kept();
    let mut runs = Runs::new(input.as_slice());
    let mut i: usize = 0;
    let mut fresh = false;
    while i < len
        invariant
            i <= len == s.len(),
            s == input@,
            names == known.kept(),
            runs.ok(s),
            spec_find(s, names) == models(spans@) + scan(s, names, i as int, fresh),
        decreases len - i,
    {
        if let Some(first) = longest_match(input.as_slice(), i, fresh, known, &mut runs) {
            let end = grow(input.as_slice(), i, first.end, known, &mut runs);
            let span = Span { start: i, end, kind: first.kind };
            proof {
                lemma_span_end(s, names, i as int, first.end as int);
                let rest = scan(s, names, end as int, true);
                assert(scan(s, names, i as int, fresh) == seq![span.model()] + rest);
                assert(models(spans@.push(span)) =~= models(spans@).push(span.model()));
                assert(models(spans@).push(span.model()) + rest =~= models(spans@) + (seq![
                    span.model(),
                ] + rest));
            }
            spans.push(span);
            i = end;
            fresh = true;
        } else {
            i += 1;
            fresh = false;
        }
    }
    let _ = known.count();
    proof {
        assert(models(spans@) + scan(s, names, i as int, fresh) =~= models(spans@));
    }
    let found = Found { input, spans, _known: Ghost(names) };
    proof {
        assert forall|p: int| #![trigger covered(found.spans(), p)] 0 <= p < s.len() implies (
        covered(found.spans(), p) <==> in_a_match(s, names, found.spans(), p)) by {
            lemma_lr10_a_byte_is_in_a_span_exactly_when_it_is_in_a_match(s, names, p);
        }
    }
    found
}

/// LR-10. Where the span ends that starts at `i` with the match up to `e`:
/// the scan goes over every position inside the span, after its first byte,
/// and moves the end past the longest match there when that match reaches
/// further. `runs` keeps the runs read already, so that a run under many
/// positions of the span is read once rather than at each of them.
fn grow(b: &[u8], i: usize, e: usize, known: &KnownServers, runs: &mut Runs) -> (r: usize)
    requires
        i < e <= b@.len(),
        old(runs).ok(b@),
    ensures
        final(runs).ok(b@),
        r == span_end(b@, known.kept(), i as int, e as int),
{
    let ghost s = b@;
    let ghost names = known.kept();
    proof {
        lemma_span_end(s, names, i as int, e as int);
    }
    let mut end = e;
    let mut q = i + 1;
    while q < end
        invariant
            i < q <= end <= b@.len(),
            s == b@,
            names == known.kept(),
            runs.ok(b@),
            e <= end <= span_end(s, names, i as int, e as int),
            span_end(s, names, i as int, e as int) <= s.len(),
            forall|t: int|
                i < t < span_end(s, names, i as int, e as int) ==> #[trigger] end_inside(
                    s,
                    names,
                    t,
                ) <= span_end(s, names, i as int, e as int),
            forall|t: int| i < t < q ==> #[trigger] end_inside(s, names, t) <= end,
        decreases b@.len() - q,
    {
        let ghost before = end;
        let inner = longest_match(b, q, false, known, runs);
        let reach = match inner {
            Some(found) => found.end,
            None => q,
        };
        if reach > end {
            end = reach;
        }
        proof {
            if inner is None {
                assert(end_inside(s, names, q as int) == q);
            }
            assert(end_inside(s, names, q as int) <= end);
            assert forall|t: int| i < t < q + 1 implies #[trigger] end_inside(s, names, t)
                <= end by {
                if t < q {
                    assert(end_inside(s, names, t) <= before);
                }
            }
        }
        q += 1;
    }
    proof {
        lemma_span_end_least(s, names, i as int, e as int, end as int);
    }
    end
}

/// LR-10. Where the longest match at `p` ends, inside a span, lies between `p`
/// and the end of the input, and past the end of every match at `p`; it lies
/// after `p` only when a match starts at `p`.
proof fn lemma_end_inside(s: Seq<u8>, known: Seq<Seq<u8>>, p: int)
    requires
        0 <= p < s.len(),
    ensures
        p <= end_inside(s, known, p) <= s.len(),
        forall|e: int, kind: Kind| #[trigger]
            match_at(s, known, p, e, kind, false) ==> e <= end_inside(s, known, p),
        end_inside(s, known, p) > p ==> next_match(s, known, p, false) is Some,
{
    match next_match(s, known, p, false) {
        Some(m) => {
            lemma_next_match_some(s, known, p, false);
            assert forall|e: int, kind: Kind| #[trigger]
                match_at(s, known, p, e, kind, false) implies e <= end_inside(s, known, p) by {
                assert(any_match(s, known, p, e, false));
            }
        },
        None => {
            lemma_next_match_none(s, known, p, false);
        },
    }
}

/// LR-10. `furthest` is at least `e`, at least where the longest match at
/// each position from `p` up to `e` ends, and it is `e` or one of those ends.
proof fn lemma_furthest(s: Seq<u8>, known: Seq<Seq<u8>>, p: int, e: int)
    ensures
        furthest(s, known, p, e) >= e,
        forall|t: int|
            p <= t < e ==> #[trigger] end_inside(s, known, t) <= furthest(s, known, p, e),
        furthest(s, known, p, e) == e || exists|t: int|
            p <= t < e && #[trigger] end_inside(s, known, t) == furthest(s, known, p, e),
    decreases e - p,
{
    if p < e {
        lemma_furthest(s, known, p + 1, e);
        let f = furthest(s, known, p, e);
        let rest = furthest(s, known, p + 1, e);
        assert forall|t: int| p <= t < e implies #[trigger] end_inside(s, known, t) <= f by {
            if t > p {
                assert(end_inside(s, known, t) <= rest);
            }
        }
        if f != e {
            if f == end_inside(s, known, p) {
                assert(p <= p < e && end_inside(s, known, p) == f);
            } else {
                let t = choose|t: int| p + 1 <= t < e && #[trigger] end_inside(s, known, t) == rest;
                assert(p <= t < e && end_inside(s, known, t) == f);
            }
        }
    }
}

/// LR-10. The span that starts at `i` with the match up to `e` ends at `e` or
/// after it, within the input, and past the end of the longest match at every
/// position inside it after its first byte.
proof fn lemma_span_end(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int)
    requires
        0 <= i < e <= s.len(),
    ensures
        e <= span_end(s, known, i, e) <= s.len(),
        forall|t: int|
            i < t < span_end(s, known, i, e) ==> #[trigger] end_inside(s, known, t) <= span_end(
                s,
                known,
                i,
                e,
            ),
    decreases s.len() - e,
{
    let f = furthest(s, known, i + 1, e);
    lemma_furthest(s, known, i + 1, e);
    if f != e {
        let t = choose|t: int| i + 1 <= t < e && #[trigger] end_inside(s, known, t) == f;
        lemma_end_inside(s, known, t);
        lemma_span_end(s, known, i, f);
    }
}

/// LR-10. A span that starts at `i` with the match up to `e` ends at or before
/// any end `b` past which no match inside it reaches.
proof fn lemma_span_end_least(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int, b: int)
    requires
        0 <= i < e <= b <= s.len(),
        forall|t: int| i < t < b ==> #[trigger] end_inside(s, known, t) <= b,
    ensures
        span_end(s, known, i, e) <= b,
    decreases s.len() - e,
{
    let f = furthest(s, known, i + 1, e);
    lemma_furthest(s, known, i + 1, e);
    if f != e {
        let t = choose|t: int| i + 1 <= t < e && #[trigger] end_inside(s, known, t) == f;
        assert(f <= b);
        if e < f && f <= s.len() {
            lemma_span_end_least(s, known, i, f, b);
        }
    }
}

/// LR-10. Every byte of a span past the end of the match it starts with lies
/// in the longest match at a position inside the span, at or before the byte.
proof fn lemma_span_end_covers(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int, p: int)
    requires
        0 <= i < e <= p < span_end(s, known, i, e),
        e <= s.len(),
    ensures
        exists|q: int| i < q <= p && p < #[trigger] end_inside(s, known, q),
    decreases s.len() - e,
{
    let f = furthest(s, known, i + 1, e);
    lemma_furthest(s, known, i + 1, e);
    if f != e {
        let t = choose|t: int| i + 1 <= t < e && #[trigger] end_inside(s, known, t) == f;
        lemma_end_inside(s, known, t);
        if p < f {
            assert(i < t <= p && p < end_inside(s, known, t));
        } else {
            lemma_span_end_covers(s, known, i, f, p);
        }
    }
}

/// No span ends strictly inside another.
proof fn lemma_no_end_inside(spans: Seq<SpanModel>, s: Seq<u8>, k: int, q: int)
    requires
        spans_in_order(s, spans),
        0 <= k < spans.len(),
        spans[k].start < q < spans[k].end,
    ensures
        !ends_at(spans, q),
{
    reveal(ends_at);
    if ends_at(spans, q) {
        let j = choose|j: int| #![trigger spans[j]] 0 <= j < spans.len() && spans[j].end == q;
        if j < k {
            assert(spans[j].end <= spans[k].start);
        } else if j > k {
            assert(spans[k].end <= spans[j].start);
        }
    }
}

/// A match at `i` means the scan takes a match at `i`, one that ends at its
/// end or after it.
proof fn lemma_next_match_from(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    i: int,
    e: int,
    kind: Kind,
    fresh: bool,
)
    requires
        match_at(s, known, i, e, kind, fresh),
    ensures
        next_match(s, known, i, fresh) is Some,
        e <= next_match(s, known, i, fresh)->0.end,
{
    if next_match(s, known, i, fresh) is None {
        lemma_next_match_none(s, known, i, fresh);
    } else {
        lemma_next_match_some(s, known, i, fresh);
        assert(any_match(s, known, i, e, fresh));
    }
}

/// A match at `i` means a longest match at `i`: matches end within the input.
proof fn lemma_longest_exists(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int, fresh: bool)
    requires
        any_match(s, known, i, e, fresh),
    ensures
        exists|e2: int| is_longest(s, known, i, e2, fresh),
    decreases s.len() - e,
{
    if exists|e2: int| e2 > e && any_match(s, known, i, e2, fresh) {
        let e2 = choose|e2: int| e2 > e && any_match(s, known, i, e2, fresh);
        lemma_longest_exists(s, known, i, e2, fresh);
    } else {
        assert(is_longest(s, known, i, e, fresh));
    }
}

/// When the scan takes a match at `i`, it starts at `i`, ends within the
/// input, is a match of its kind, and is the longest there.
pub proof fn lemma_next_match_some(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, fresh: bool)
    requires
        next_match(s, known, i, fresh) is Some,
    ensures
        ({
            let m = next_match(s, known, i, fresh)->0;
            &&& m.start == i
            &&& i < m.end <= s.len()
            &&& match_at(s, known, i, m.end, m.kind, fresh)
            &&& is_longest(s, known, i, m.end, fresh)
            &&& m.kind == first_kind(s, known, i, m.end, fresh)
        }),
{
    reveal(next_match);
    let e = choose|e: int| is_longest(s, known, i, e, fresh);
    let kind = choose|kind: Kind| match_at(s, known, i, e, kind, fresh);
    assert(match_at(s, known, i, e, first_kind(s, known, i, e, fresh), fresh));
}

/// When the scan takes no match at `i`, no kind has a match there.
pub proof fn lemma_next_match_none(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, fresh: bool)
    requires
        next_match(s, known, i, fresh) is None,
    ensures
        forall|e: int, kind: Kind| !#[trigger] match_at(s, known, i, e, kind, fresh),
{
    reveal(next_match);
    assert forall|e: int, kind: Kind| !#[trigger] match_at(s, known, i, e, kind, fresh) by {
        if match_at(s, known, i, e, kind, fresh) {
            assert(any_match(s, known, i, e, fresh));
            lemma_longest_exists(s, known, i, e, fresh);
        }
    }
}

/// The best match over every kind is the match the scan takes.
proof fn lemma_best_is_next(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    i: int,
    fresh: bool,
    best: Option<(usize, Kind)>,
)
    requires
        best_upto(s, known, i, fresh, 7, best),
    ensures
        best is None ==> next_match(s, known, i, fresh) is None,
        best matches Some((end, top)) ==> i < end <= s.len() && next_match(s, known, i, fresh)
            == Some(SpanModel { start: i, end: end as int, kind: top }),
{
    reveal(next_match);
    assert forall|kind: Kind| rank(kind) < 7 by {}
    match best {
        None => {
            assert forall|e: int| !is_longest(s, known, i, e, fresh) by {
                if any_match(s, known, i, e, fresh) {
                    let kind = choose|kind: Kind| match_at(s, known, i, e, kind, fresh);
                    assert(rank(kind) < 7);
                }
            }
        },
        Some((end, top)) => {
            assert(any_match(s, known, i, end as int, fresh));
            assert forall|e2: int| e2 > end implies !#[trigger] any_match(
                s,
                known,
                i,
                e2,
                fresh,
            ) by {
                if any_match(s, known, i, e2, fresh) {
                    let kind = choose|kind: Kind| match_at(s, known, i, e2, kind, fresh);
                    assert(rank(kind) < 7);
                }
            }
            assert(is_longest(s, known, i, end as int, fresh));
            let e = choose|e: int| is_longest(s, known, i, e, fresh);
            assert(e == end);
            assert(first_kind(s, known, i, end as int, fresh) == top) by {
                assert(rank(Kind::User) == 0);
                assert(rank(Kind::Room) == 1);
                assert(rank(Kind::Alias) == 2);
                assert(rank(Kind::Event) == 3);
                assert(rank(Kind::Mxc) == 4);
                assert(rank(Kind::Secret) == 5);
                assert(rank(Kind::Server) == 6);
            }
        },
    }
}

/// A span ends at `p` in `m` followed by `rest` exactly when `m` ends there
/// or one of `rest` does.
proof fn lemma_ends_at_cons(m: SpanModel, rest: Seq<SpanModel>, p: int)
    ensures
        ends_at(seq![m] + rest, p) <==> m.end == p || ends_at(rest, p),
{
    reveal(ends_at);
    let all = seq![m] + rest;
    if ends_at(all, p) {
        let k = choose|k: int| #![trigger all[k]] 0 <= k < all.len() && all[k].end == p;
        if k > 0 {
            assert(rest[k - 1].end == p);
        }
    }
    if m.end == p {
        assert(all[0].end == p);
    }
    if ends_at(rest, p) {
        let k = choose|k: int| #![trigger rest[k]] 0 <= k < rest.len() && rest[k].end == p;
        assert(all[k + 1].end == p);
    }
}

/// `p` is inside `m` followed by `rest` exactly when it is inside `m` or
/// inside one of `rest`.
proof fn lemma_covered_cons(m: SpanModel, rest: Seq<SpanModel>, p: int)
    ensures
        covered(seq![m] + rest, p) <==> m.start <= p < m.end || covered(rest, p),
{
    reveal(covered);
    let all = seq![m] + rest;
    if covered(all, p) {
        let k = choose|k: int|
            #![trigger all[k]]
            0 <= k < all.len() && all[k].start <= p < all[k].end;
        if k > 0 {
            assert(rest[k - 1].start <= p < rest[k - 1].end);
        }
    }
    if m.start <= p < m.end {
        assert(all[0].start <= p < all[0].end);
    }
    if covered(rest, p) {
        let k = choose|k: int|
            #![trigger rest[k]]
            0 <= k < rest.len() && rest[k].start <= p < rest[k].end;
        assert(all[k + 1].start <= p < all[k + 1].end);
    }
}

/// No span found from `from` on ends at or before `from`.
proof fn lemma_no_end_before(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    spans: Seq<SpanModel>,
    from: int,
    fresh: bool,
    p: int,
)
    requires
        spans_from(s, known, spans, from, fresh),
        p <= from,
    ensures
        !ends_at(spans, p),
{
    reveal(ends_at);
}

/// A span the scan makes at `i`, put before the spans found after it, gives
/// the spans found from `i` on.
proof fn lemma_scan_some(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    i: int,
    fresh: bool,
    m: SpanModel,
    rest: Seq<SpanModel>,
)
    requires
        0 <= i,
        grown(s, known, m, fresh),
        m.start == i,
        i < m.end <= s.len(),
        spans_from(s, known, rest, m.end, true),
    ensures
        spans_from(s, known, seq![m] + rest, i, fresh),
{
    hide(match_at);
    let spans = seq![m] + rest;
    assert(spans[0] == m);
    assert forall|k: int| 1 <= k < spans.len() implies #[trigger] spans[k] == rest[k - 1] by {}
    assert forall|p: int| p >= m.end implies #[trigger] fresh_at(spans, i, fresh, p) == fresh_at(
        rest,
        m.end,
        true,
        p,
    ) by {
        lemma_ends_at_cons(m, rest, p);
    }
    assert(fresh_at(spans, i, fresh, i) == fresh) by {
        lemma_ends_at_cons(m, rest, i);
        lemma_no_end_before(s, known, rest, m.end, true, i);
    }
    assert forall|k: int| #![trigger spans[k]] 0 <= k < spans.len() implies i <= spans[k].start
        < spans[k].end <= s.len() by {
        if k > 0 {
            assert(spans[k] == rest[k - 1]);
        }
    }
    assert forall|j: int, k: int|
        #![trigger spans[j], spans[k]]
        0 <= j < k < spans.len() implies spans[j].end <= spans[k].start by {
        assert(spans[k] == rest[k - 1]);
        if j > 0 {
            assert(spans[j] == rest[j - 1]);
        }
    }
    assert forall|k: int| #![trigger spans[k]] 0 <= k < spans.len() implies grown(
        s,
        known,
        spans[k],
        fresh_at(spans, i, fresh, spans[k].start),
    ) by {
        if k > 0 {
            assert(spans[k] == rest[k - 1]);
            assert(rest[k - 1].start >= m.end);
            assert(fresh_at(spans, i, fresh, rest[k - 1].start) == fresh_at(
                rest,
                m.end,
                true,
                rest[k - 1].start,
            ));
        }
    }
    assert forall|p: int, e: int, kind: Kind|
        i <= p < s.len() && !covered(spans, p) implies !#[trigger] match_at(
        s,
        known,
        p,
        e,
        kind,
        fresh_at(spans, i, fresh, p),
    ) by {
        lemma_covered_cons(m, rest, p);
        assert(p >= m.end);
        assert(!covered(rest, p));
        assert(fresh_at(spans, i, fresh, p) == fresh_at(rest, m.end, true, p));
        assert(!match_at(s, known, p, e, kind, fresh_at(rest, m.end, true, p)));
    }
}

/// Where no match starts at `i`, the spans found after `i` are the spans
/// found from `i` on.
proof fn lemma_scan_none(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    i: int,
    fresh: bool,
    spans: Seq<SpanModel>,
)
    requires
        0 <= i,
        forall|e: int, kind: Kind| !#[trigger] match_at(s, known, i, e, kind, fresh),
        spans_from(s, known, spans, i + 1, false),
    ensures
        spans_from(s, known, spans, i, fresh),
{
    hide(match_at);
    assert(fresh_at(spans, i, fresh, i) == fresh) by {
        lemma_no_end_before(s, known, spans, i + 1, false, i);
    }
    assert forall|k: int| #![trigger spans[k]] 0 <= k < spans.len() implies grown(
        s,
        known,
        spans[k],
        fresh_at(spans, i, fresh, spans[k].start),
    ) by {
        assert(fresh_at(spans, i, fresh, spans[k].start) == fresh_at(
            spans,
            i + 1,
            false,
            spans[k].start,
        ));
    }
    assert forall|p: int, e: int, kind: Kind|
        i <= p < s.len() && !covered(spans, p) implies !#[trigger] match_at(
        s,
        known,
        p,
        e,
        kind,
        fresh_at(spans, i, fresh, p),
    ) by {
        if p > i {
            assert(fresh_at(spans, i, fresh, p) == fresh_at(spans, i + 1, false, p));
            assert(!match_at(s, known, p, e, kind, fresh_at(spans, i + 1, false, p)));
        } else {
            assert(!match_at(s, known, i, e, kind, fresh));
        }
    }
}

/// LR-1, LR-10. The spans the scan finds from `i` on lie in the input, in
/// order and apart; each starts with the leftmost, longest match where it
/// starts and is grown over every match that starts inside it; and no match
/// starts at a position outside them.
pub proof fn lemma_scan_spans(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, fresh: bool)
    requires
        0 <= i,
    ensures
        spans_from(s, known, scan(s, known, i, fresh), i, fresh),
    decreases s.len() - i,
{
    if i >= s.len() {
    } else {
        match next_match(s, known, i, fresh) {
            Some(m) => {
                lemma_next_match_some(s, known, i, fresh);
                lemma_span_end(s, known, i, m.end);
                let end = span_end(s, known, i, m.end);
                lemma_scan_spans(s, known, end, true);
                lemma_scan_some(
                    s,
                    known,
                    i,
                    fresh,
                    SpanModel { start: i, end, kind: m.kind },
                    scan(s, known, end, true),
                );
            },
            None => {
                lemma_next_match_none(s, known, i, fresh);
                lemma_scan_spans(s, known, i + 1, false);
                lemma_scan_none(s, known, i, fresh, scan(s, known, i + 1, false));
            },
        }
    }
}

/// The spans of a value lie within it, in order and apart.
pub proof fn lemma_find_in_order(s: Seq<u8>, known: Seq<Seq<u8>>)
    ensures
        spans_in_order(s, spec_find(s, known)),
{
    lemma_scan_spans(s, known, 0, false);
}

/// The `k`-th span of a value lies within it and is not empty.
pub proof fn lemma_span_bounds(s: Seq<u8>, known: Seq<Seq<u8>>, k: int)
    requires
        0 <= k < spec_find(s, known).len(),
    ensures
        0 <= spec_find(s, known)[k].start < spec_find(s, known)[k].end <= s.len(),
{
    lemma_scan_spans(s, known, 0, false);
}

/// LR-1. Span finding: the spans of a value are in order and do not overlap,
/// each starts with the leftmost, longest match where it starts, of the first
/// kind that has it, and ends where `span_end` puts the end of that match
/// (LR-10), and no match starts at a position outside them.
pub proof fn lemma_lr1_spans_are_leftmost_longest(s: Seq<u8>, known: Seq<Seq<u8>>)
    ensures
        spans_ok(s, known, spec_find(s, known)),
        forall|k: int|
            #![trigger spec_find(s, known)[k]]
            0 <= k < spec_find(s, known).len() ==> exists|e: int| #[trigger]
                first_match_ends(
                    s,
                    known,
                    spec_find(s, known)[k],
                    ends_at(spec_find(s, known), spec_find(s, known)[k].start),
                    e,
                ),
{
    let spans = spec_find(s, known);
    lemma_scan_spans(s, known, 0, false);
    assert forall|k: int| #![trigger spans[k]] 0 <= k < spans.len() implies has_first_match(
        s,
        known,
        spans,
        k,
    ) by {
        let span = spans[k];
        let fresh = ends_at(spans, span.start);
        assert(fresh_at(spans, 0, false, span.start) == fresh);
        assert(grown(s, known, span, fresh));
        lemma_next_match_some(s, known, span.start, fresh);
        let m = next_match(s, known, span.start, fresh)->0;
        lemma_span_end(s, known, span.start, m.end);
        assert(first_match_ends(s, known, span, fresh, m.end));
    }
}

/// The `k`-th of `spans` starts with a match that `first_match_ends`
/// describes.
spec fn has_first_match(s: Seq<u8>, known: Seq<Seq<u8>>, spans: Seq<SpanModel>, k: int) -> bool {
    let fresh = ends_at(spans, spans[k].start);
    exists|e: int| #[trigger] first_match_ends(s, known, spans[k], fresh, e)
}

/// LR-8. Known server names: the match a span of kind `Server` starts with is
/// a kept name, ASCII case ignored, between a boundary before it and a
/// boundary after it (LR-10 may grow the span past it), and with no kept name
/// no span has that kind.
pub proof fn lemma_lr8_server_spans(s: Seq<u8>, known: Seq<Seq<u8>>, k: int)
    requires
        0 <= k < spec_find(s, known).len(),
        spec_find(s, known)[k].kind is Server,
    ensures
        exists|e: int| #[trigger]
            first_match_ends(
                s,
                known,
                spec_find(s, known)[k],
                ends_at(spec_find(s, known), spec_find(s, known)[k].start),
                e,
            ) && server_at(
                s,
                known,
                spec_find(s, known)[k].start,
                e,
                ends_at(spec_find(s, known), spec_find(s, known)[k].start),
            ),
        known.len() > 0,
{
    lemma_lr1_spans_are_leftmost_longest(s, known);
    let spans = spec_find(s, known);
    let span = spans[k];
    let fresh = ends_at(spans, span.start);
    let e = choose|e: int| #[trigger] first_match_ends(s, known, span, fresh, e);
    assert(server_at(s, known, span.start, e, fresh));
    if known.len() == 0 {
        assert(known =~= Seq::<Seq<u8>>::empty());
        lemma_lr8_no_names_no_server_match(s, span.start, e, fresh);
    }
}

/// LR-8. A kind other than `Server` matches the same texts whatever the kept
/// names are.
pub proof fn lemma_lr8_other_kinds_ignore_names(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    i: int,
    e: int,
    kind: Kind,
    fresh: bool,
)
    requires
        !(kind is Server),
    ensures
        match_at(s, known, i, e, kind, fresh) == free_at(s, i, e, kind),
{
}

/// LR-10. A match that starts inside a span of a value ends at the span's end
/// or before it.
proof fn lemma_a_match_ends_in_its_span(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    k: int,
    i: int,
    e: int,
    kind: Kind,
)
    requires
        0 <= k < spec_find(s, known).len(),
        spec_find(s, known)[k].start <= i < spec_find(s, known)[k].end,
        match_at(s, known, i, e, kind, ends_at(spec_find(s, known), i)),
    ensures
        e <= spec_find(s, known)[k].end,
{
    let spans = spec_find(s, known);
    lemma_scan_spans(s, known, 0, false);
    let span = spans[k];
    let fresh = ends_at(spans, span.start);
    lemma_next_match_some(s, known, span.start, fresh);
    let m = next_match(s, known, span.start, fresh)->0;
    lemma_span_end(s, known, span.start, m.end);
    if i == span.start {
        assert(any_match(s, known, i, e, fresh));
    } else {
        lemma_no_end_inside(spans, s, k, i);
        lemma_end_inside(s, known, i);
    }
}

/// LR-10, stated apart from `scan` and `span_end`: a byte of a value lies in
/// one of its spans exactly when it lies in a match of any kind, wherever
/// that match starts. So no byte of an identifier, a secret or a known name
/// that the grammars find in the value is copied (LR-3), however the matches
/// overlap; and no byte outside every match is taken into a span.
pub proof fn lemma_lr10_a_byte_is_in_a_span_exactly_when_it_is_in_a_match(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    p: int,
)
    requires
        0 <= p < s.len(),
    ensures
        covered(spec_find(s, known), p) <==> in_a_match(s, known, spec_find(s, known), p),
{
    let spans = spec_find(s, known);
    lemma_scan_spans(s, known, 0, false);
    reveal(covered);
    if covered(spans, p) {
        let k = choose|k: int|
            #![trigger spans[k]]
            0 <= k < spans.len() && spans[k].start <= p < spans[k].end;
        let span = spans[k];
        let fresh = ends_at(spans, span.start);
        assert(fresh_at(spans, 0, false, span.start) == fresh);
        assert(grown(s, known, span, fresh));
        lemma_next_match_some(s, known, span.start, fresh);
        let m = next_match(s, known, span.start, fresh)->0;
        if p < m.end {
            assert(match_at(s, known, span.start, m.end, m.kind, ends_at(spans, span.start)));
        } else {
            lemma_span_end_covers(s, known, span.start, m.end, p);
            let q = choose|q: int| span.start < q <= p && p < #[trigger] end_inside(s, known, q);
            lemma_end_inside(s, known, q);
            lemma_next_match_some(s, known, q, false);
            let mq = next_match(s, known, q, false)->0;
            lemma_span_end(s, known, span.start, m.end);
            lemma_no_end_inside(spans, s, k, q);
            assert(match_at(s, known, q, mq.end, mq.kind, ends_at(spans, q)));
        }
    }
    if in_a_match(s, known, spans, p) {
        let (i, e, kind) = choose|i: int, e: int, kind: Kind|
            i <= p < e && #[trigger] match_at(s, known, i, e, kind, ends_at(spans, i));
        assert(0 <= i);
        assert(fresh_at(spans, 0, false, i) == ends_at(spans, i));
        if !covered(spans, i) {
            assert(!match_at(s, known, i, e, kind, fresh_at(spans, 0, false, i)));
        } else {
            let k = choose|k: int|
                #![trigger spans[k]]
                0 <= k < spans.len() && spans[k].start <= i < spans[k].end;
            lemma_a_match_ends_in_its_span(s, known, k, i, e, kind);
            assert(spans[k].start <= p < spans[k].end);
        }
    }
}

/// The byte a match of each kind starts with, when no server name is kept.
spec fn first_byte_ok(kind: Kind, b: u8) -> bool {
    match kind {
        Kind::User => b == b'@' || b == b'%',
        Kind::Room => b == b'!' || b == b'%',
        Kind::Alias => b == b'#' || b == b'%',
        Kind::Event => b == b'$' || b == b'%',
        Kind::Mxc => b == b'm',
        Kind::Secret => b == b'a' || b == b'A',
        Kind::Server => false,
    }
}

/// With no kept server name, a match of each kind starts with its byte.
proof fn lemma_first_byte(s: Seq<u8>, i: int, e: int, kind: Kind, fresh: bool)
    requires
        match_at(s, Seq::<Seq<u8>>::empty(), i, e, kind, fresh),
    ensures
        0 <= i < s.len(),
        first_byte_ok(kind, s[i]),
{
    lemma_lr8_no_names_no_server_match(s, i, e, fresh);
    let x = s.subrange(i, e);
    assert(x[0] == s[i]);
    if kind is Mxc {
        let q = choose|q: int| mxc_split(x, q);
    }
    if kind is Secret && !token_ok(x) {
        let v = choose|v: int| auth_value_at(x, v);
    }
}

/// A text of one to 255 `dns-char`s is a server name.
proof fn lemma_dns_server(n: Seq<u8>)
    requires
        1 <= n.len() <= 255,
        forall|k: int| 0 <= k < n.len() ==> is_dns_char(#[trigger] n[k]),
    ensures
        server_name_ok(n),
{
    assert(n.subrange(0, n.len() as int) =~= n);
    assert(dns_name_ok(n));
    assert(hostname_ok(n.subrange(0, n.len() as int)));
    assert(server_split(n, n.len() as int));
}

/// `s[i..e]` is `sigil`, a localpart that ends at `c`, `:` and a server name.
proof fn lemma_delimited_value(s: Seq<u8>, i: int, c: int, e: int, sigil: u8)
    requires
        0 <= i < c,
        c + 1 < e <= s.len(),
        e - i <= 255,
        s[i] == sigil,
        s[c] == b':',
        forall|t: int| i < t < c ==> #[trigger] s[t] != b':' && s[t] != 0,
        server_name_ok(s.subrange(c + 1, e)),
    ensures
        delimited_ok(s.subrange(i, e), sigil),
{
    let x = s.subrange(i, e);
    assert(x[0] == s[i]);
    assert(x[c - i] == s[c]);
    assert forall|t: int| #![trigger x[t]] 1 <= t < c - i implies x[t] != b':' && x[t] != 0 by {
        assert(x[t] == s[i + t]);
    }
    assert(localpart_ends(x, c - i));
    assert(x.subrange(c - i + 1, x.len() as int) =~= s.subrange(c + 1, e));
}

/// `s[i..e]` is `mxc://`, a server name, the `/` at `q` and a media ID.
proof fn lemma_mxc_value(s: Seq<u8>, i: int, q: int, e: int)
    requires
        0 <= i,
        i + 6 < q,
        q + 1 < e <= s.len(),
        s[i] == b'm' && s[i + 1] == b'x' && s[i + 2] == b'c' && s[i + 3] == b':' && s[i + 4] == b'/'
            && s[i + 5] == b'/',
        server_name_ok(s.subrange(i + 6, q)),
        s[q] == b'/',
        forall|t: int| q < t < e ==> is_media_char(#[trigger] s[t]),
    ensures
        mxc_uri_ok(s.subrange(i, e)),
{
    let x = s.subrange(i, e);
    assert(x.subrange(6, q - i) =~= s.subrange(i + 6, q));
    assert forall|t: int| q - i < t < x.len() implies is_media_char(#[trigger] x[t]) by {
        assert(x[t] == s[i + t]);
    }
    assert(x[0] == s[i] && x[1] == s[i + 1] && x[2] == s[i + 2] && x[3] == s[i + 3]);
    assert(x[4] == s[i + 4] && x[5] == s[i + 5] && x[q - i] == s[q]);
    assert(mxc_split(x, q - i));
}

/// `s` from `i` to its end is `access_token=` and its value.
proof fn lemma_token_value(s: Seq<u8>, i: int)
    requires
        0 <= i,
        i + 14 <= s.len(),
        token_key_at(s.subrange(i, s.len() as int)),
        forall|t: int| i + 13 <= t < s.len() ==> is_token_byte(#[trigger] s[t]),
    ensures
        free_at(s, i, s.len() as int, Kind::Secret),
{
    let x = s.subrange(i, s.len() as int);
    assert forall|t: int| 13 <= t < x.len() implies is_token_byte(#[trigger] x[t]) by {
        assert(x[t] == s[i + t]);
    }
    assert(token_ok(x));
}

/// The scan of `s` takes one span, from its first byte to its last, of
/// `kind`: every match at the first byte is of `kind` and one reaches past
/// `q1`; the longest match at `q1` reaches past `q2`, and the longest at `q2`
/// reaches the end of `s`.
proof fn lemma_one_span(
    s: Seq<u8>,
    known: Seq<Seq<u8>>,
    kind: Kind,
    e0: int,
    q1: int,
    k1: Kind,
    x1: int,
    q2: int,
    k2: Kind,
)
    requires
        0 < q1 < e0 <= s.len(),
        0 < q2 < x1,
        match_at(s, known, 0, e0, kind, false),
        match_at(s, known, q1, x1, k1, false),
        match_at(s, known, q2, s.len() as int, k2, false),
        forall|e: int, k: Kind| #[trigger] match_at(s, known, 0, e, k, false) ==> k == kind,
    ensures
        spec_find(s, known) == seq![SpanModel { start: 0, end: s.len() as int, kind: kind }],
{
    lemma_next_match_from(s, known, 0, e0, kind, false);
    lemma_next_match_some(s, known, 0, false);
    let m = next_match(s, known, 0, false)->0;
    assert(m.kind == kind);
    lemma_span_end(s, known, 0, m.end);
    let end = span_end(s, known, 0, m.end);
    lemma_end_inside(s, known, q1);
    assert(end_inside(s, known, q1) <= end);
    lemma_end_inside(s, known, q2);
    assert(end_inside(s, known, q2) <= end);
    assert(end == s.len());
    assert(scan(s, known, end, true) == Seq::<SpanModel>::empty());
    assert(scan(s, known, 0, false) =~= seq![
        SpanModel { start: 0, end: s.len() as int, kind: kind },
    ]);
}

/// LR-10 in values, with no known server name: the three values of the
/// audit of 2026-12-16 (R-2), in which a match starts inside another and
/// ends after it, are each one span from the first byte to the last, of the
/// kind of the match at the first byte. `#3:Authorization: Bearer syt_secret`
/// is a room alias (`#3:Authorization`) with a secret starting at its `A`.
/// `!`, 200 times `a`, `&access_token=` and 100 times `x` is the span of an
/// opaque room ID, which stops at 255 bytes, with a secret starting at its
/// 203rd byte. `@a:mxc://example.org/AbCd` is a user ID (`@a:mxc`) with an
/// `mxc` URI starting at its `m`. Growth goes on for as long as a match
/// reaches further: `$`, 199 times `a`, `$`, 199 times `b`, `$` and 199 times
/// `c` is one span of 600 bytes, though the first `$` reaches 255 bytes and
/// the second 455. A match that starts where a span ends is not inside it:
/// `@a:b.c$x` is a user ID and an event ID, two spans.
pub proof fn lemma_lr10_no_match_is_cut_in_values()
    ensures
        ({
            let s = seq![b'#', b'3', b':'] + authorization_title() + seq![b':', b' ']
                + bearer_secret();
            spec_find(s, Seq::<Seq<u8>>::empty()) == seq![
                SpanModel { start: 0, end: s.len() as int, kind: Kind::Alias },
            ]
        }),
        ({
            let s = seq![b'!'] + Seq::new(200, |_k: int| b'a') + seq![
                b'&',
                b'a',
                b'c',
                b'c',
                b'e',
                b's',
                b's',
                b'_',
                b't',
                b'o',
                b'k',
                b'e',
                b'n',
                b'=',
            ] + Seq::new(100, |_k: int| b'x');
            spec_find(s, Seq::<Seq<u8>>::empty()) == seq![
                SpanModel { start: 0, end: 315, kind: Kind::Room },
            ]
        }),
        ({
            let s = seq![
                b'@',
                b'a',
                b':',
                b'm',
                b'x',
                b'c',
                b':',
                b'/',
                b'/',
                b'e',
                b'x',
                b'a',
                b'm',
                b'p',
                b'l',
                b'e',
                b'.',
                b'o',
                b'r',
                b'g',
                b'/',
                b'A',
                b'b',
                b'C',
                b'd',
            ];
            spec_find(s, Seq::<Seq<u8>>::empty()) == seq![
                SpanModel { start: 0, end: 25, kind: Kind::User },
            ]
        }),
        ({
            let s = seq![b'$'] + Seq::new(199, |_k: int| b'a') + seq![b'$'] + Seq::new(
                199,
                |_k: int| b'b',
            ) + seq![b'$'] + Seq::new(199, |_k: int| b'c');
            spec_find(s, Seq::<Seq<u8>>::empty()) == seq![
                SpanModel { start: 0, end: 600, kind: Kind::Event },
            ]
        }),
        ({
            let s = seq![b'@', b'a', b':', b'b', b'.', b'c', b'$', b'x'];
            spec_find(s, Seq::<Seq<u8>>::empty()) == seq![
                SpanModel { start: 0, end: 6, kind: Kind::User },
                SpanModel { start: 6, end: 8, kind: Kind::Event },
            ]
        }),
{
    let none = Seq::<Seq<u8>>::empty();
    // `#3:Authorization: Bearer syt_secret`: an alias up to 16, and a secret
    // from 3 to the end.
    let s = seq![b'#', b'3', b':'] + authorization_title() + seq![b':', b' '] + bearer_secret();
    assert(s.len() == 35);
    lemma_dns_server(s.subrange(3, 16));
    lemma_delimited_value(s, 0, 2, 16, b'#');
    assert(match_at(s, none, 0, 16, Kind::Alias, false));
    lemma_auth_value(s, 3, 13, 15);
    assert forall|e: int, k: Kind| #[trigger] match_at(s, none, 0, e, k, false) implies k
        == Kind::Alias by {
        lemma_first_byte(s, 0, e, k, false);
    }
    lemma_one_span(s, none, Kind::Alias, 16, 3, Kind::Secret, 35, 3, Kind::Secret);
    // `!`, 200 times `a`, `&access_token=` and 100 times `x`: a room span up
    // to 255, and a secret from 202 to the end.
    let s = seq![b'!'] + Seq::new(200, |_k: int| b'a') + seq![
        b'&',
        b'a',
        b'c',
        b'c',
        b'e',
        b's',
        b's',
        b'_',
        b't',
        b'o',
        b'k',
        b'e',
        b'n',
        b'=',
    ] + Seq::new(100, |_k: int| b'x');
    assert(s.len() == 315);
    assert forall|k: int| 0 <= k < s.len() implies !is_span_end(#[trigger] s[k]) by {
        if k < 1 {
        } else if k < 201 {
        } else if k < 215 {
        } else {
        }
    }
    lemma_a_span_of(s, 0, 255);
    assert(match_at(s, none, 0, 255, Kind::Room, false));
    assert forall|t: int| 202 + 13 <= t < s.len() implies is_token_byte(#[trigger] s[t]) by {}
    lemma_token_value(s, 202);
    assert forall|e: int, k: Kind| #[trigger] match_at(s, none, 0, e, k, false) implies k
        == Kind::Room by {
        lemma_first_byte(s, 0, e, k, false);
    }
    lemma_one_span(s, none, Kind::Room, 255, 202, Kind::Secret, 315, 202, Kind::Secret);
    // `@a:mxc://example.org/AbCd`: a user ID up to 6, and an `mxc` URI from 3
    // to the end.
    let s = seq![
        b'@',
        b'a',
        b':',
        b'm',
        b'x',
        b'c',
        b':',
        b'/',
        b'/',
        b'e',
        b'x',
        b'a',
        b'm',
        b'p',
        b'l',
        b'e',
        b'.',
        b'o',
        b'r',
        b'g',
        b'/',
        b'A',
        b'b',
        b'C',
        b'd',
    ];
    lemma_dns_server(s.subrange(3, 6));
    lemma_delimited_value(s, 0, 2, 6, b'@');
    assert(match_at(s, none, 0, 6, Kind::User, false));
    lemma_dns_server(s.subrange(9, 20));
    lemma_mxc_value(s, 3, 20, 25);
    assert(match_at(s, none, 3, 25, Kind::Mxc, false));
    assert forall|e: int, k: Kind| #[trigger] match_at(s, none, 0, e, k, false) implies k
        == Kind::User by {
        lemma_first_byte(s, 0, e, k, false);
    }
    lemma_one_span(s, none, Kind::User, 6, 3, Kind::Mxc, 25, 3, Kind::Mxc);
    // `$`, 199 `a`, `$`, 199 `b`, `$`, 199 `c`: event spans at 0, 200 and
    // 400, the last to the end.
    let s = seq![b'$'] + Seq::new(199, |_k: int| b'a') + seq![b'$'] + Seq::new(199, |_k: int| b'b')
        + seq![b'$'] + Seq::new(199, |_k: int| b'c');
    assert(s.len() == 600);
    assert forall|k: int| 0 <= k < s.len() implies !is_span_end(#[trigger] s[k]) by {
        if k < 1 {
        } else if k < 200 {
        } else if k < 201 {
        } else if k < 400 {
        } else if k < 401 {
        } else {
        }
    }
    assert(s[200] == b'$' && s[400] == b'$');
    lemma_a_span_of(s, 0, 255);
    lemma_a_span_of(s, 200, 455);
    lemma_a_span_of(s, 400, 600);
    assert(match_at(s, none, 0, 255, Kind::Event, false));
    assert(match_at(s, none, 200, 455, Kind::Event, false));
    assert(match_at(s, none, 400, 600, Kind::Event, false));
    assert forall|e: int, k: Kind| #[trigger] match_at(s, none, 0, e, k, false) implies k
        == Kind::Event by {
        lemma_first_byte(s, 0, e, k, false);
    }
    lemma_one_span(s, none, Kind::Event, 255, 200, Kind::Event, 455, 400, Kind::Event);
    // `@a:b.c$x`: a user ID up to 6, and an event ID from there, which is not
    // inside it.
    let s = seq![b'@', b'a', b':', b'b', b'.', b'c', b'$', b'x'];
    lemma_dns_server(s.subrange(3, 6));
    lemma_delimited_value(s, 0, 2, 6, b'@');
    assert(match_at(s, none, 0, 6, Kind::User, false));
    assert forall|e: int, k: Kind| #[trigger] match_at(s, none, 0, e, k, false) implies k
        == Kind::User && e <= 6 by {
        lemma_first_byte(s, 0, e, k, false);
        if e > 6 {
            let x = s.subrange(0, e);
            let c = choose|c: int| #[trigger]
                localpart_ends(x, c) && server_name_ok(x.subrange(c + 1, x.len() as int));
            assert(x[1] == b'a' && x[2] == b':');
            assert(c == 2);
            let n = x.subrange(3, e);
            lemma_server_name_bytes(n);
            assert(n[3] == b'$');
        }
    }
    lemma_next_match_from(s, none, 0, 6, Kind::User, false);
    lemma_next_match_some(s, none, 0, false);
    let m = next_match(s, none, 0, false)->0;
    assert(m.end == 6 && m.kind == Kind::User);
    assert forall|t: int| 0 < t < 6 implies #[trigger] end_inside(s, none, t) <= 6 by {
        lemma_end_inside(s, none, t);
        if end_inside(s, none, t) > t {
            lemma_next_match_some(s, none, t, false);
            let mt = next_match(s, none, t, false)->0;
            lemma_first_byte(s, t, mt.end, mt.kind, false);
        }
    }
    lemma_span_end(s, none, 0, 6);
    lemma_span_end_least(s, none, 0, 6, 6);
    lemma_a_span_of(s, 6, 8);
    assert(match_at(s, none, 6, 8, Kind::Event, true));
    lemma_next_match_from(s, none, 6, 8, Kind::Event, true);
    lemma_next_match_some(s, none, 6, true);
    let m2 = next_match(s, none, 6, true)->0;
    lemma_first_byte(s, 6, m2.end, m2.kind, true);
    assert(m2.end == 8 && m2.kind == Kind::Event);
    lemma_span_end(s, none, 6, 8);
    assert(scan(s, none, 8, true) == Seq::<SpanModel>::empty());
    assert(scan(s, none, 6, true) =~= seq![SpanModel { start: 6, end: 8, kind: Kind::Event }]);
    assert(scan(s, none, 0, false) =~= seq![
        SpanModel { start: 0, end: 6, kind: Kind::User },
        SpanModel { start: 6, end: 8, kind: Kind::Event },
    ]);
}

/// LR-13. A span of kind `secret` starts with a secret.
proof fn lemma_a_secret_span_holds_one(s: Seq<u8>, known: Seq<Seq<u8>>, k: int)
    requires
        0 <= k < spec_find(s, known).len(),
        spec_find(s, known)[k].kind is Secret,
    ensures
        secret_in(s),
{
    let spans = spec_find(s, known);
    lemma_lr1_spans_are_leftmost_longest(s, known);
    let span = spans[k];
    let fresh = ends_at(spans, span.start);
    let e = choose|e: int| #[trigger] first_match_ends(s, known, span, fresh, e);
}

/// LR-13, as a relation to the spans: a secret lies whole in one span,
/// whatever that span's kind, so where the redacted form shows no tag the
/// value holds none.
pub proof fn lemma_lr13_a_secret_lies_in_one_span(s: Seq<u8>, known: Seq<Seq<u8>>, i: int, e: int)
    requires
        free_at(s, i, e, Kind::Secret),
    ensures
        ({
            let spans = spec_find(s, known);
            exists|k: int|
                0 <= k < spans.len() && (#[trigger] spans[k]).start <= i && e <= spans[k].end
        }),
{
    let spans = spec_find(s, known);
    assert(match_at(s, known, i, e, Kind::Secret, ends_at(spans, i)));
    lemma_lr10_a_byte_is_in_a_span_exactly_when_it_is_in_a_match(s, known, i);
    reveal(covered);
    let k = choose|k: int|
        #![trigger spans[k]]
        0 <= k < spans.len() && spans[k].start <= i < spans[k].end;
    lemma_a_match_ends_in_its_span(s, known, k, i, e, Kind::Secret);
}

/// LR-13, stated apart from `secret_ok`, in the bytes that make a secret: a
/// value holds one exactly when `access_token=` stands in it before a token
/// byte; or the name `authorization`, bytes that close a name, a `:` and
/// optional whitespace stand in it before a header byte that is no
/// whitespace. How far the secret runs on does not matter.
pub proof fn lemma_lr13_the_bytes_that_make_a_secret(s: Seq<u8>)
    ensures
        secret_in(s) <==> {
            ||| exists|i: int|
                0 <= i && i + 13 < s.len() && #[trigger] token_key_at(s.subrange(i, s.len() as int))
                    && is_token_byte(s[i + 13])
            ||| exists|i: int, c: int, v: int|
                0 <= i && i + v < s.len() && auth_name_at(s.subrange(i, s.len() as int))
                    && #[trigger] auth_colon_at(s.subrange(i, s.len() as int), c, v) && !is_ows(
                    s[i + v],
                ) && is_auth_byte(s[i + v])
        },
{
    let n = s.len() as int;
    if secret_in(s) {
        let (i, e) = choose|i: int, e: int| #[trigger] free_at(s, i, e, Kind::Secret);
        let x = s.subrange(i, e);
        let y = s.subrange(i, n);
        assert forall|t: int| 0 <= t < x.len() implies #[trigger] y[t] == x[t] by {}
        if token_ok(x) {
            assert(token_key_at(y));
            assert(x[13] == s[i + 13]);
        } else {
            let v = choose|v: int| auth_value_at(x, v);
            let c = choose|c: int| #[trigger] auth_colon_at(x, c, v);
            assert(auth_colon_at(y, c, v));
        }
    }
    if exists|i: int|
        0 <= i && i + 13 < n && #[trigger] token_key_at(s.subrange(i, n)) && is_token_byte(
            s[i + 13],
        ) {
        let i = choose|i: int|
            0 <= i && i + 13 < n && #[trigger] token_key_at(s.subrange(i, n)) && is_token_byte(
                s[i + 13],
            );
        let x = s.subrange(i, i + 14);
        let y = s.subrange(i, n);
        assert forall|t: int| 0 <= t < x.len() implies #[trigger] x[t] == y[t] by {}
        assert(free_at(s, i, i + 14, Kind::Secret));
    }
    if exists|i: int, c: int, v: int|
        0 <= i && i + v < n && auth_name_at(s.subrange(i, n)) && #[trigger] auth_colon_at(
            s.subrange(i, n),
            c,
            v,
        ) && !is_ows(s[i + v]) && is_auth_byte(s[i + v]) {
        let (i, c, v) = choose|i: int, c: int, v: int|
            0 <= i && i + v < n && auth_name_at(s.subrange(i, n)) && #[trigger] auth_colon_at(
                s.subrange(i, n),
                c,
                v,
            ) && !is_ows(s[i + v]) && is_auth_byte(s[i + v]);
        let x = s.subrange(i, i + v + 1);
        let y = s.subrange(i, n);
        assert forall|t: int| 0 <= t < x.len() implies #[trigger] x[t] == y[t] by {}
        assert(auth_colon_at(x, c, v));
        assert(auth_value_at(x, v));
        assert(free_at(s, i, i + v + 1, Kind::Secret));
    }
}

/// LR-13. A value holds no secret when `ac` stands nowhere in it 13 bytes
/// before a token byte, and `au`, in any ASCII case, stands 14 bytes or more
/// before its end only at its start, where after the 13 bytes of the name
/// comes a byte that closes no name and is no `:`, or a `:`, a space and a
/// byte that is no header byte.
proof fn lemma_no_secret(s: Seq<u8>)
    requires
        forall|i: int, j: int|
            0 <= i && i + 13 < s.len() && j == i + 1 && #[trigger] s[i] == b'a' && #[trigger] s[j]
                == b'c' ==> !is_token_byte(s[i + 13]),
        forall|i: int, j: int|
            0 <= i && i + 14 < s.len() && j == i + 1 && ascii_lower(#[trigger] s[i]) == b'a'
                && ascii_lower(#[trigger] s[j]) == b'u' ==> i == 0 && {
                ||| s[13] != b':' && !is_name_close(s[13])
                ||| s[13] == b':' && s[14] == b' ' && s.len() > 15 && !is_ows(s[15])
                    && !is_auth_byte(s[15])
            },
    ensures
        !secret_in(s),
{
    lemma_lr13_the_bytes_that_make_a_secret(s);
    let n = s.len() as int;
    assert forall|i: int|
        0 <= i && i + 13 < n && #[trigger] token_key_at(s.subrange(i, n)) implies !is_token_byte(
        s[i + 13],
    ) by {}
    assert forall|i: int, c: int, v: int|
        0 <= i && i + v < n && auth_name_at(s.subrange(i, n)) && #[trigger] auth_colon_at(
            s.subrange(i, n),
            c,
            v,
        ) implies is_ows(s[i + v]) || !is_auth_byte(s[i + v]) by {
        let y = s.subrange(i, n);
        assert(y[13] == s[13] && y[14] == s[14]);
        if v > 15 {
            assert(y[15] == s[15]);
        }
    }
}

/// LR-13 in values, with no known server name. These hold a secret:
/// `#3:Authorization: Bearer syt_secret`, whose one span is a room alias;
/// `!`, 200 times `a`, `&access_token=` and 100 times `x`, whose one span is a
/// room ID; `Authorization: Bearer syt_secret`; and `access_token=x`. These
/// hold none: the empty value; `access_token=`, and the same with `&x` after
/// it, which give no token; `authorizations: x`, another name;
/// `Authorization: <secret::ab12>`, the redacted form; and
/// `@alice:example.org`, a span of another kind.
pub proof fn lemma_lr13_secrets_in_values()
    ensures
        ({
            let s = seq![b'#', b'3', b':'] + authorization_title() + seq![b':', b' ']
                + bearer_secret();
            &&& secret_in(s)
            &&& spec_find(s, Seq::<Seq<u8>>::empty()) == seq![
                SpanModel { start: 0, end: s.len() as int, kind: Kind::Alias },
            ]
        }),
        ({
            let s = seq![b'!'] + Seq::new(200, |_k: int| b'a') + seq![b'&'] + access_token_key()
                + Seq::new(100, |_k: int| b'x');
            &&& secret_in(s)
            &&& spec_find(s, Seq::<Seq<u8>>::empty()) == seq![
                SpanModel { start: 0, end: 315, kind: Kind::Room },
            ]
        }),
        secret_in(authorization_title() + seq![b':', b' '] + bearer_secret()),
        secret_in(access_token_key() + seq![b'x']),
        !secret_in(Seq::<u8>::empty()),
        !secret_in(access_token_key()),
        !secret_in(access_token_key() + seq![b'&', b'x']),
        !secret_in(authorization_title() + seq![b's', b':', b' ', b'x']),
        !secret_in(
            authorization_title() + seq![
                b':',
                b' ',
                b'<',
                b's',
                b'e',
                b'c',
                b'r',
                b'e',
                b't',
                b':',
                b':',
                b'a',
                b'b',
                b'1',
                b'2',
                b'>',
            ],
        ),
        !secret_in(seq![b'@', b'a', b'l', b'i', b'c', b'e'] + colon_example_org()),
{
    lemma_lr10_no_match_is_cut_in_values();
    // The two that lie in a span of another kind.
    let s = seq![b'#', b'3', b':'] + authorization_title() + seq![b':', b' '] + bearer_secret();
    lemma_auth_value(s, 3, 13, 15);
    let s = seq![b'!'] + Seq::new(200, |_k: int| b'a') + seq![b'&'] + access_token_key() + Seq::new(
        100,
        |_k: int| b'x',
    );
    let as_lr10 = seq![b'!'] + Seq::new(200, |_k: int| b'a') + seq![
        b'&',
        b'a',
        b'c',
        b'c',
        b'e',
        b's',
        b's',
        b'_',
        b't',
        b'o',
        b'k',
        b'e',
        b'n',
        b'=',
    ] + Seq::new(100, |_k: int| b'x');
    assert(s =~= as_lr10);
    assert forall|t: int| 202 + 13 <= t < s.len() implies is_token_byte(#[trigger] s[t]) by {}
    lemma_token_value(s, 202);
    // The two that stand alone.
    lemma_auth_value(authorization_title() + seq![b':', b' '] + bearer_secret(), 0, 13, 15);
    lemma_token_value(access_token_key() + seq![b'x'], 0);
    // The rest hold none: nowhere do the bytes that make a secret stand.
    lemma_no_secret(Seq::<u8>::empty());
    lemma_no_secret(access_token_key());
    lemma_no_secret(access_token_key() + seq![b'&', b'x']);
    let s = authorization_title() + seq![b's', b':', b' ', b'x'];
    lemma_no_secret(s);
    let s = authorization_title() + seq![
        b':',
        b' ',
        b'<',
        b's',
        b'e',
        b'c',
        b'r',
        b'e',
        b't',
        b':',
        b':',
        b'a',
        b'b',
        b'1',
        b'2',
        b'>',
    ];
    lemma_no_secret(s);
    lemma_no_secret(seq![b'@', b'a', b'l', b'i', b'c', b'e'] + colon_example_org());
}

} // verus!
