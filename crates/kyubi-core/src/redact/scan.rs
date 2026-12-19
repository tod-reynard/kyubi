// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The scan: at each position the leftmost, longest match, then on after it
//! (LR-1, LR-8).
use super::pattern::{Kind, KnownServers, longest_free, longest_server};
#[cfg(verus_only)]
use super::pattern::{
    all_admissible, authorization_title, bearer_secret, free_at, kind_longest,
    lemma_lr8_no_names_no_server_match, match_at, server_at,
};
use vstd::prelude::*;

verus! {

/// A span of the model: the bytes from `start` up to `end` are a match of
/// `kind`.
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
fn longest_match(b: &[u8], i: usize, fresh: bool, known: &KnownServers) -> (r: Option<Span>)
    requires
        i < b@.len(),
    ensures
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
        longest_free(b, i, Kind::User),
        Kind::User,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_free(b, i, Kind::Room),
        Kind::Room,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_free(b, i, Kind::Alias),
        Kind::Alias,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_free(b, i, Kind::Event),
        Kind::Event,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_free(b, i, Kind::Mxc),
        Kind::Mxc,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_free(b, i, Kind::Secret),
        Kind::Secret,
        Ghost(s),
        Ghost(names),
        Ghost(at),
        Ghost(fresh),
    );
    let best = pick(
        best,
        longest_server(b, i, fresh, known),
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
    let mut i: usize = 0;
    let mut fresh = false;
    while i < len
        invariant
            i <= len == s.len(),
            s == input@,
            names == known.kept(),
            spec_find(s, names) == models(spans@) + scan(s, names, i as int, fresh),
        decreases len - i,
    {
        if let Some(span) = longest_match(input.as_slice(), i, fresh, known) {
            proof {
                let rest = scan(s, names, span.end as int, true);
                assert(scan(s, names, i as int, fresh) == seq![span.model()] + rest);
                assert(models(spans@.push(span)) =~= models(spans@).push(span.model()));
                assert(models(spans@).push(span.model()) + rest =~= models(spans@) + (seq![
                    span.model(),
                ] + rest));
            }
            spans.push(span);
            i = span.end;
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
    Found { input, spans, _known: Ghost(names) }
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

/// A match taken at `i`, put before the spans found after it, gives the
/// spans found from `i` on.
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
        next_match(s, known, i, fresh) == Some(m),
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
    assert forall|k: int| #![trigger spans[k]] 0 <= k < spans.len() implies next_match(
        s,
        known,
        spans[k].start,
        fresh_at(spans, i, fresh, spans[k].start),
    ) == Some(spans[k]) by {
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
    assert forall|k: int| #![trigger spans[k]] 0 <= k < spans.len() implies next_match(
        s,
        known,
        spans[k].start,
        fresh_at(spans, i, fresh, spans[k].start),
    ) == Some(spans[k]) by {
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

/// LR-1. The spans the scan finds from `i` on lie in the input, in order and
/// apart; each is the leftmost, longest match where it starts; and no match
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
                lemma_scan_spans(s, known, m.end, true);
                lemma_scan_some(s, known, i, fresh, m, scan(s, known, m.end, true));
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
    assert forall|k: int| #![trigger spans[k]] 0 <= k < spans.len() implies {
        let span = spans[k];
        let fresh = ends_at(spans, span.start);
        &&& match_at(s, known, span.start, span.end, span.kind, fresh)
        &&& is_longest(s, known, span.start, span.end, fresh)
        &&& span.kind == first_kind(s, known, span.start, span.end, fresh)
    } by {
        let span = spans[k];
        assert(fresh_at(spans, 0, false, span.start) == ends_at(spans, span.start));
        lemma_next_match_some(s, known, span.start, ends_at(spans, span.start));
    }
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
    let span = spec_find(s, known)[k];
    if known.len() == 0 {
        assert(known =~= Seq::<Seq<u8>>::empty());
        lemma_lr8_no_names_no_server_match(
            s,
            span.start,
            span.end,
            ends_at(spec_find(s, known), span.start),
        );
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
}

} // verus!
