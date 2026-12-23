// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a pattern describes (CL-17), and when it is everybody (CL-18).
use vstd::prelude::*;

#[cfg(verus_only)]
use super::*;
#[cfg(verus_only)]
use crate::ids::{
    decimal_value, dns_name_ok, hostname_ok, localpart_ends, port_ok, server_name_ok, server_split,
};

verus! {

/// Whether no byte before `count` is a `*`.
pub(super) open spec fn spec_starless(pattern: Seq<u8>, count: int) -> bool {
    forall|i: int| 0 <= i < count ==> (#[trigger] pattern[i]) != b'*'
}

/// Where a `*` starts the pattern, the rest describes some end of the ID.
pub(super) proof fn lemma_star(pattern: Seq<u8>, id: Seq<u8>) -> (at: int)
    requires
        pattern.len() > 0,
        pattern[0] == b'*',
        spec_matches(pattern, id),
    ensures
        0 <= at <= id.len(),
        spec_matches(pattern.drop_first(), id.skip(at)),
    decreases id.len(),
{
    if spec_matches(pattern.drop_first(), id) {
        assert(id.skip(0) =~= id);
        0
    } else {
        let at = lemma_star(pattern, id.drop_first());
        assert(id.drop_first().skip(at) =~= id.skip(at + 1));
        at + 1
    }
}

/// Where a `*` starts the pattern, it describes whatever ends in what it
/// describes.
pub(super) proof fn lemma_star_longer(pattern: Seq<u8>, id: Seq<u8>, at: int)
    requires
        pattern.len() > 0,
        pattern[0] == b'*',
        0 <= at <= id.len(),
        spec_matches(pattern, id.skip(at)),
    ensures
        spec_matches(pattern, id),
    decreases at,
{
    if at > 0 {
        assert(id.drop_first().skip(at - 1) =~= id.skip(at));
        lemma_star_longer(pattern, id.drop_first(), at - 1);
    } else {
        assert(id.skip(0) =~= id);
    }
}

/// Where a `*` starts the pattern and the rest describes an end of the ID, it
/// describes the ID.
pub(super) proof fn lemma_star_from(pattern: Seq<u8>, id: Seq<u8>, at: int)
    requires
        pattern.len() > 0,
        pattern[0] == b'*',
        0 <= at <= id.len(),
        spec_matches(pattern.drop_first(), id.skip(at)),
    ensures
        spec_matches(pattern, id),
{
    lemma_star_longer(pattern, id, at);
}

/// The bytes before the first `*` stand for themselves.
pub(super) proof fn lemma_literal(pattern: Seq<u8>, id: Seq<u8>, count: int)
    requires
        0 <= count <= pattern.len(),
        spec_starless(pattern, count),
    ensures
        spec_matches(pattern, id) <==> {
            &&& count <= id.len()
            &&& forall|i: int| 0 <= i < count ==> #[trigger] pattern[i] == id[i]
            &&& spec_matches(pattern.skip(count), id.skip(count))
        },
    decreases count,
{
    if count > 0 {
        let less = pattern.drop_first();
        if id.len() > 0 {
            let rest = id.drop_first();
            lemma_literal(less, rest, count - 1);
            if count <= id.len() {
                assert(less.skip(count - 1) =~= pattern.skip(count));
                assert(rest.skip(count - 1) =~= id.skip(count));
                assert forall|i: int|
                    0 <= i < count && spec_matches(pattern, id) implies #[trigger] pattern[i]
                    == id[i] by {
                    if i > 0 {
                        assert(less[i - 1] == rest[i - 1]);
                    }
                }
            }
        }
    } else {
        assert(pattern.skip(0) =~= pattern);
        assert(id.skip(0) =~= id);
    }
}

/// What is left to try while a pattern is compared: what stands from `p` on
/// describes the ID from `i` on, or the run of the last `*`, which ends at
/// `run`, goes on.
pub(super) open spec fn spec_trying(
    pattern: Seq<u8>,
    id: Seq<u8>,
    star: Option<usize>,
    p: int,
    run: int,
    i: int,
) -> bool {
    &&& 0 <= p <= pattern.len()
    &&& 0 <= run <= i <= id.len()
    &&& match star {
        None => spec_matches(pattern, id) == spec_matches(pattern.skip(p), id.skip(i)),
        Some(behind) => {
            &&& 1 <= behind <= p
            &&& p - behind == i - run
            &&& pattern[behind - 1] == b'*'
            &&& forall|k: int|
                behind <= k < p ==> (#[trigger] pattern[k]) != b'*' && pattern[k] == id[k - behind
                    + run]
            &&& spec_matches(pattern, id) == (spec_matches(pattern.skip(p), id.skip(i)) || run
                < id.len() && spec_matches(pattern.skip(behind - 1), id.skip(run + 1)))
        },
    }
}

/// What stands from `behind` up to `p` holds no `*`: where the run of the `*`
/// before it goes on, it ends further on.
pub(super) proof fn lemma_run_goes_on(
    pattern: Seq<u8>,
    id: Seq<u8>,
    behind: int,
    p: int,
    run: int,
) -> (at: int)
    requires
        1 <= behind <= p <= pattern.len(),
        pattern[behind - 1] == b'*',
        forall|k: int| behind <= k < p ==> (#[trigger] pattern[k]) != b'*',
        0 <= run < id.len(),
        spec_matches(pattern.skip(behind - 1), id.skip(run + 1)),
    ensures
        run + 1 + p - behind <= at <= id.len(),
        spec_matches(pattern.skip(p), id.skip(at)),
{
    let whole = pattern.skip(behind - 1);
    let rest = id.skip(run + 1);
    let from = lemma_star(whole, rest);
    assert(whole.drop_first() =~= pattern.skip(behind));
    let count = p - behind;
    let tail = pattern.skip(behind);
    lemma_literal(tail, rest.skip(from), count);
    assert(tail.skip(count) =~= pattern.skip(p));
    assert(rest.skip(from).skip(count) =~= id.skip(run + 1 + from + count));
    run + 1 + from + count
}

/// A `*` stands next in the pattern.
pub(super) proof fn lemma_next_star(
    pattern: Seq<u8>,
    id: Seq<u8>,
    star: Option<usize>,
    p: int,
    run: int,
    i: int,
)
    requires
        spec_trying(pattern, id, star, p, run, i),
        i < id.len() <= usize::MAX,
        p < pattern.len() <= usize::MAX,
        pattern[p] == b'*',
    ensures
        spec_trying(pattern, id, Some((p + 1) as usize), p + 1, i, i),
{
    let here = pattern.skip(p);
    let rest = id.skip(i);
    assert(here.drop_first() =~= pattern.skip(p + 1));
    assert(rest.drop_first() =~= id.skip(i + 1));
    if let Some(behind) = star {
        if spec_matches(pattern.skip(behind - 1), id.skip(run + 1)) {
            let at = lemma_run_goes_on(pattern, id, behind as int, p, run);
            assert(rest.skip(at - i) =~= id.skip(at));
            lemma_star_longer(here, rest, at - i);
        }
    }
}

/// The next byte of the pattern is the ID's.
pub(super) proof fn lemma_next_byte(
    pattern: Seq<u8>,
    id: Seq<u8>,
    star: Option<usize>,
    p: int,
    run: int,
    i: int,
)
    requires
        spec_trying(pattern, id, star, p, run, i),
        i < id.len(),
        p < pattern.len(),
        pattern[p] != b'*',
        pattern[p] == id[i],
    ensures
        spec_trying(pattern, id, star, p + 1, run, i + 1),
{
    assert(pattern.skip(p).drop_first() =~= pattern.skip(p + 1));
    assert(id.skip(i).drop_first() =~= id.skip(i + 1));
}

/// The next byte of the pattern is not the ID's: the run of the last `*` goes
/// on, or there is none.
pub(super) proof fn lemma_next_run(
    pattern: Seq<u8>,
    id: Seq<u8>,
    star: Option<usize>,
    p: int,
    run: int,
    i: int,
)
    requires
        spec_trying(pattern, id, star, p, run, i),
        i < id.len(),
        p < pattern.len() ==> pattern[p] != b'*' && pattern[p] != id[i],
    ensures
        match star {
            None => !spec_matches(pattern, id),
            Some(behind) => spec_trying(pattern, id, star, behind as int, run + 1, run + 1),
        },
{
    if let Some(behind) = star {
        let whole = pattern.skip(behind - 1);
        assert(whole.drop_first() =~= pattern.skip(behind as int));
        if run + 1 < id.len() {
            assert(id.skip(run + 1).drop_first() =~= id.skip(run + 2));
        }
    }
}

/// Behind the ID's end only `*`s may be left.
pub(super) proof fn lemma_run_ends(
    pattern: Seq<u8>,
    id: Seq<u8>,
    star: Option<usize>,
    p: int,
    run: int,
)
    requires
        spec_trying(pattern, id, star, p, run, id.len() as int),
    ensures
        spec_matches(pattern, id) == spec_matches(pattern.skip(p), Seq::empty()),
{
    assert(id.skip(id.len() as int) =~= Seq::<u8>::empty());
    if let Some(behind) = star {
        if run < id.len() && spec_matches(pattern.skip(behind - 1), id.skip(run + 1)) {
            let _ = lemma_run_goes_on(pattern, id, behind as int, p, run);
        }
    }
}

/// CL-18. `@x:y`.
pub(super) open spec fn spec_one() -> Seq<u8> {
    seq![b'@', b'x', b':', b'y']
}

/// CL-18. `@z:w`.
pub(super) open spec fn spec_other() -> Seq<u8> {
    seq![b'@', b'z', b':', b'w']
}

/// CL-18. Where in an ID whose first `:` stands at `colon` and that has `len`
/// bytes the same part starts as at `at` in [`spec_one`].
spec fn spec_same_part(at: int, colon: int, len: int) -> int {
    if at <= 1 {
        at
    } else if at == 2 {
        colon
    } else if at == 3 {
        colon + 1
    } else {
        len
    }
}

/// CL-18. What describes an end of both IDs describes the same end of every
/// ID, from the longer of the two on.
proof fn lemma_both(pattern: Seq<u8>, i: int, j: int, id: Seq<u8>, colon: int)
    requires
        0 <= i <= 4,
        0 <= j <= 4,
        1 <= colon < id.len(),
        id[0] == b'@',
        id[colon] == b':',
        spec_matches(pattern, spec_one().skip(i)),
        spec_matches(pattern, spec_other().skip(j)),
    ensures
        spec_matches(
            pattern,
            id.skip(
                spec_same_part(
                    if i <= j {
                        i
                    } else {
                        j
                    },
                    colon,
                    id.len() as int,
                ),
            ),
        ),
    decreases pattern.len() + 8 - i - j,
{
    let one = spec_one().skip(i);
    let other = spec_other().skip(j);
    let least = if i <= j {
        i
    } else {
        j
    };
    let at = spec_same_part(least, colon, id.len() as int);
    if pattern.len() > 0 {
        let less = pattern.drop_first();
        if pattern[0] == b'*' {
            let (a, b) = if spec_matches(less, one) && spec_matches(less, other) {
                lemma_both(less, i, j, id, colon);
                (i, j)
            } else if !spec_matches(less, one) {
                assert(one.drop_first() =~= spec_one().skip(i + 1));
                lemma_both(pattern, i + 1, j, id, colon);
                (i + 1, j)
            } else {
                assert(other.drop_first() =~= spec_other().skip(j + 1));
                lemma_both(pattern, i, j + 1, id, colon);
                (i, j + 1)
            };
            if (a, b) != (i, j) {
                let further = spec_same_part(
                    if a <= b {
                        a
                    } else {
                        b
                    },
                    colon,
                    id.len() as int,
                );
                assert(id.skip(at).skip(further - at) =~= id.skip(further));
                lemma_star_longer(pattern, id.skip(at), further - at);
            }
        } else {
            assert(one.drop_first() =~= spec_one().skip(i + 1));
            assert(other.drop_first() =~= spec_other().skip(j + 1));
            lemma_both(less, i + 1, j + 1, id, colon);
            assert(id.skip(at).drop_first() =~= id.skip(at + 1));
        }
    }
}

/// A server name of one letter.
pub(super) proof fn lemma_short_server(name: Seq<u8>)
    requires
        name.len() == 1,
        b'a' <= name[0] <= b'z',
    ensures
        server_name_ok(name),
{
    assert(server_split(name, 1));
}

/// CL-18. `@a:b` is a user ID of the specification's grammar.
proof fn lemma_short_user(id: Seq<u8>)
    requires
        id.len() == 4,
        id[0] == b'@',
        id[2] == b':',
        b'a' <= id[1] <= b'z',
        b'a' <= id[3] <= b'z',
    ensures
        user_id_compliant(id),
{
    assert(localpart_ends(id, 2));
    lemma_short_server(id.subrange(3, 4));
}

/// CL-18. A pattern names everybody where it describes the two IDs.
pub(super) proof fn lemma_everybody(pattern: Seq<u8>)
    ensures
        spec_names_everybody(pattern) <==> spec_matches(pattern, spec_one()) && spec_matches(
            pattern,
            spec_other(),
        ),
{
    lemma_short_user(spec_one());
    lemma_short_user(spec_other());
    if spec_matches(pattern, spec_one()) && spec_matches(pattern, spec_other()) {
        assert forall|id: Seq<u8>| user_id_compliant(id) implies #[trigger] spec_matches(
            pattern,
            id,
        ) by {
            let colon = choose|c: int| #[trigger] localpart_ends(id, c) && c >= 2;
            assert(spec_one().skip(0) =~= spec_one());
            assert(spec_other().skip(0) =~= spec_other());
            assert(id.skip(0) =~= id);
            lemma_both(pattern, 0, 0, id, colon);
        }
    }
}

} // verus!
