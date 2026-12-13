// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which parts of an image are findings: what a strip would leave out, less
//! the parts that say nothing.
//!
//! Component 17 of [verification.md](../../../../docs/verification.md),
//! properties AT-24 and AT-25, for the owner's answer to Q187 (D80). The
//! keep lists of [`super::jpeg_verdict`] and its siblings (AT-11 to AT-15)
//! say which parts of an image a strip writes. `kyubi-media` lists as a
//! finding every part a strip would leave out, which is an allow-list
//! reading of "what was found": a part nobody named is not taken as
//! harmless. One part is named here as benign: a JPEG's JFIF header, which
//! almost every JPEG carries and which holds the JFIF version and the pixel
//! density and nothing else. A strip still drops it (the keep lists are as
//! they were); it is only not a finding, so with stripping off a JPEG is
//! not asked about for its JFIF header alone.
//!
//! [`jpeg_benign`] says whether a JPEG segment is that header.
//! [`found_places`] names the parts that are findings, from the verdict on
//! each part and whether it is benign: every part a strip leaves out, but
//! for the first benign one. A second benign part is a finding, and so is
//! everything after the part that ends the file, benign or not.
//!
//! A file the keep list was run over holds no finding of this kind: its
//! parts are the ones [`super::kept_places`] named, none of them dropped
//! and none after the end. That is what makes kyubi's own re-encoded
//! output pass the permit once `kyubi-media` runs the keep list over what
//! the encoder wrote.
use super::Verdict;
#[cfg(verus_only)]
use super::keep::{
    lemma_at11_jpeg_keeps_only_the_coding_segments, lemma_at15_nothing_after_the_end_is_written,
    spec_jpeg_verdict, spec_kept_places,
};
use vstd::prelude::*;

verus! {

/// The bytes of `JFIF` and the zero byte after it, which a JFIF header's
/// data begins with.
pub closed spec fn jfif() -> Seq<u8> {
    seq![0x4au8, 0x46u8, 0x49u8, 0x46u8, 0x00u8]
}

/// AT-24. Whether a JPEG segment is a JFIF header without a thumbnail: an
/// APP0 segment (`0xE0`) whose data is exactly 14 bytes, begins with `JFIF`
/// and a zero byte, and ends in two zero bytes, the width and the height of
/// a thumbnail it does not hold. The seven bytes between are the version,
/// the density unit and the two densities, whatever they are.
pub closed spec fn spec_jpeg_benign(marker: u8, data: Seq<u8>) -> bool {
    &&& marker == 0xe0
    &&& data.len() == 14
    &&& jfif().is_prefix_of(data)
    &&& data[12] == 0
    &&& data[13] == 0
}

/// Whether part `i` is flagged benign. A list of flags shorter than the
/// list of parts flags none of the parts it does not reach.
pub closed spec fn spec_flagged(benign: Seq<bool>, i: int) -> bool {
    0 <= i < benign.len() && benign[i]
}

/// AT-25. Whether a part that ends the file stands before part `i`.
pub closed spec fn spec_after_end(verdicts: Seq<Verdict>, i: int) -> bool {
    exists|j: int| 0 <= j < i && j < verdicts.len() && #[trigger] verdicts[j] is End
}

/// AT-25. Whether part `i` is passed as benign: it is flagged, and no part
/// before it is. So at most one part of a file is.
pub closed spec fn spec_passed(benign: Seq<bool>, i: int) -> bool {
    spec_flagged(benign, i) && forall|j: int| 0 <= j < i ==> !#[trigger] spec_flagged(benign, j)
}

/// AT-25. Whether part `i` is a finding: it stands after a part that ends
/// the file, or the keep list drops it and it is not passed as benign.
pub closed spec fn spec_is_found(verdicts: Seq<Verdict>, benign: Seq<bool>, i: int) -> bool {
    &&& 0 <= i < verdicts.len()
    &&& (spec_after_end(verdicts, i) || (verdicts[i] is Drop && !spec_passed(benign, i)))
}

/// AT-25. The findings among the first `count` parts, by their places in
/// the list and in its order.
pub closed spec fn spec_found_places(verdicts: Seq<Verdict>, benign: Seq<bool>, count: nat) -> Seq<
    int,
>
    decreases count,
{
    if count == 0 || count > verdicts.len() {
        Seq::empty()
    } else {
        let before = spec_found_places(verdicts, benign, (count - 1) as nat);
        if spec_is_found(verdicts, benign, count - 1) {
            before.push(count - 1)
        } else {
            before
        }
    }
}

/// Says whether a JPEG segment is benign: dropped by a strip, and not a
/// finding where it is found. `marker` is the segment's marker code and
/// `data` its data, without the two length bytes, as [`super::jpeg_verdict`]
/// takes them.
///
/// AT-24: the answer is `true` exactly for a JFIF header without a
/// thumbnail: marker `0xE0`, 14 bytes of data that begin with `JFIF` and a
/// zero byte and end in two zero bytes. A JFIF header that holds a
/// thumbnail, a JFXX extension, an EXIF block and every other segment are
/// not benign. No part of a PNG, a WebP or a GIF file is benign, so there
/// is no such function for them. AT-8: no precondition, no panic.
pub fn jpeg_benign(marker: u8, data: &[u8]) -> (benign: bool)
    ensures
        benign == spec_jpeg_benign(marker, data@),
        // AT-24 a second time, byte by byte.
        benign <==> {
            &&& marker == 0xe0
            &&& data@.len() == 14
            &&& data@[0] == 0x4a
            &&& data@[1] == 0x46
            &&& data@[2] == 0x49
            &&& data@[3] == 0x46
            &&& data@[4] == 0x00
            &&& data@[12] == 0x00
            &&& data@[13] == 0x00
        },
        // A benign segment is one the keep list drops: it is never written
        // by a strip.
        benign ==> spec_jpeg_verdict(marker, data@) is Drop,
{
    let benign = marker == 0xe0 && data.len() == 14 && data[0] == 0x4a && data[1] == 0x46 && data[2]
        == 0x49 && data[3] == 0x46 && data[4] == 0x00 && data[12] == 0x00 && data[13] == 0x00;
    proof {
        lemma_jfif_prefix(data@);
        if benign {
            lemma_at11_jpeg_keeps_only_the_coding_segments(marker, data@);
        }
    }
    benign
}

/// Fourteen bytes begin with `JFIF` and a zero byte exactly when their
/// first five bytes are those.
proof fn lemma_jfif_prefix(data: Seq<u8>)
    ensures
        data.len() == 14 ==> (jfif().is_prefix_of(data) <==> {
            &&& data[0] == 0x4a
            &&& data[1] == 0x46
            &&& data[2] == 0x49
            &&& data[3] == 0x46
            &&& data[4] == 0x00
        }),
{
    if data.len() == 14 {
        if jfif().is_prefix_of(data) {
            assert(data.subrange(0, 5)[0] == data[0]);
            assert(data.subrange(0, 5)[1] == data[1]);
            assert(data.subrange(0, 5)[2] == data[2]);
            assert(data.subrange(0, 5)[3] == data[3]);
            assert(data.subrange(0, 5)[4] == data[4]);
        }
        if data[0] == 0x4a && data[1] == 0x46 && data[2] == 0x49 && data[3] == 0x46 && data[4]
            == 0x00 {
            assert(jfif() =~= data.subrange(0, 5));
        }
    }
}

/// Names the parts of a file that are findings, from the verdict on each
/// part in the file's order and, for each part, whether it is benign
/// ([`jpeg_benign`]; `false` for every part of another format). A list of
/// flags shorter than the list of verdicts flags none of the parts it does
/// not reach, and flags beyond the verdicts are not read.
///
/// AT-25: the answer holds, each once and in order, the places of the
/// parts that stand after a part that ends the file, and of the parts the
/// keep list drops, but for the first part flagged benign when the keep
/// list drops it and it stands before the end. So a second benign part is
/// a finding, a benign part after the end is one, and a part that is
/// written ([`super::kept_places`]) never is. AT-8: no precondition, no
/// panic.
pub fn found_places(verdicts: &[Verdict], benign: &[bool]) -> (found: Vec<usize>)
    ensures
        found@.map_values(|i: usize| i as int) == spec_found_places(
            verdicts@,
            benign@,
            verdicts@.len(),
        ),
        // AT-25 a second time, part by part and without the specification
        // functions: a place is in the answer exactly when a part that ends
        // the file stands before it, or the part is dropped and is not the
        // first one flagged benign.
        forall|i: int|
            #![trigger verdicts@[i]]
            0 <= i < verdicts@.len() ==> ((exists|k: int|
                0 <= k < found@.len() && (#[trigger] found@[k]) as int == i) <==> {
                ||| exists|j: int| 0 <= j < i && #[trigger] verdicts@[j] is End
                ||| (verdicts@[i] is Drop && !(i < benign@.len() && benign@[i] && forall|j: int|
                    0 <= j < i && j < benign@.len() ==> !#[trigger] benign@[j]))
            }),
        forall|k: int| 0 <= k < found@.len() ==> (#[trigger] found@[k]) < verdicts@.len(),
        forall|a: int, b: int|
            #![trigger found@[a], found@[b]]
            0 <= a < b < found@.len() ==> found@[a] < found@[b],
{
    let mut found: Vec<usize> = Vec::new();
    let mut at: usize = 0;
    // Whether a part that ends the file stands before `at`.
    let mut ended = false;
    // Whether a part before `at` is flagged benign.
    let mut flagged = false;
    while at < verdicts.len()
        invariant
            at <= verdicts@.len(),
            ended == spec_after_end(verdicts@, at as int),
            flagged == spec_seen(benign@, at as int),
            found@.map_values(|i: usize| i as int) == spec_found_places(
                verdicts@,
                benign@,
                at as nat,
            ),
        decreases verdicts.len() - at,
    {
        let is_flagged = at < benign.len() && benign[at];
        let passed = is_flagged && !flagged;
        let verdict = verdicts[at];
        let is_found = ended || (matches!(verdict, Verdict::Drop) && !passed);
        proof {
            lemma_after_end_step(verdicts@, at as int);
            lemma_seen_step(benign@, at as int);
            assert(is_found == spec_is_found(verdicts@, benign@, at as int));
        }
        let ghost before = found@;
        if is_found {
            found.push(at);
        }
        proof {
            if is_found {
                assert(found@.map_values(|i: usize| i as int) =~= before.map_values(
                    |i: usize| i as int,
                ).push(at as int));
            }
        }
        if matches!(verdict, Verdict::End) {
            ended = true;
        }
        if is_flagged {
            flagged = true;
        }
        at += 1;
    }
    proof {
        lemma_at25_which_parts_are_findings(verdicts@, benign@);
        lemma_found_among_the_first(verdicts@, benign@, verdicts@.len());
        let places = spec_found_places(verdicts@, benign@, verdicts@.len());
        assert(found@.len() == places.len());
        assert forall|k: int| 0 <= k < found@.len() implies (#[trigger] found@[k]) as int
            == places[k] by {
            assert(found@.map_values(|i: usize| i as int)[k] == found@[k] as int);
        }
        assert forall|i: int| #![trigger verdicts@[i]] 0 <= i < verdicts@.len() implies ((exists|
            k: int,
        |
            0 <= k < found@.len() && (#[trigger] found@[k]) as int == i) <==> {
            ||| exists|j: int| 0 <= j < i && #[trigger] verdicts@[j] is End
            ||| (verdicts@[i] is Drop && !(i < benign@.len() && benign@[i] && forall|j: int|
                0 <= j < i && j < benign@.len() ==> !#[trigger] benign@[j]))
        }) by {
            assert(spec_is_found(verdicts@, benign@, i) <==> places.contains(i));
            if places.contains(i) {
                let k = choose|k: int| 0 <= k < places.len() && places[k] == i;
                assert(found@[k] as int == i);
            }
            if exists|k: int| 0 <= k < found@.len() && (#[trigger] found@[k]) as int == i {
                let k = choose|k: int| 0 <= k < found@.len() && (#[trigger] found@[k]) as int == i;
                assert(places[k] == i);
            }
        }
        assert forall|a: int, b: int|
            #![trigger found@[a], found@[b]]
            0 <= a < b < found@.len() implies found@[a] < found@[b] by {
            assert(places[a] < places[b]);
        }
    }
    found
}

/// Whether a part before `i` is flagged benign.
spec fn spec_seen(benign: Seq<bool>, i: int) -> bool {
    exists|j: int| 0 <= j < i && #[trigger] spec_flagged(benign, j)
}

/// A part that ends the file stands before part `i + 1` exactly when one
/// stands before part `i` or part `i` is one.
proof fn lemma_after_end_step(verdicts: Seq<Verdict>, i: int)
    requires
        0 <= i < verdicts.len(),
    ensures
        !spec_after_end(verdicts, 0),
        spec_after_end(verdicts, i + 1) <==> spec_after_end(verdicts, i) || verdicts[i] is End,
{
    if verdicts[i] is End {
        assert(spec_after_end(verdicts, i + 1));
    }
    if spec_after_end(verdicts, i + 1) && !(verdicts[i] is End) {
        let j = choose|j: int|
            0 <= j < i + 1 && j < verdicts.len() && #[trigger] verdicts[j] is End;
        assert(spec_after_end(verdicts, i));
    }
}

/// A part before part `i + 1` is flagged exactly when one before part `i`
/// is or part `i` is, and part `i` is passed exactly when it is flagged and
/// none before it is.
proof fn lemma_seen_step(benign: Seq<bool>, i: int)
    requires
        0 <= i,
    ensures
        !spec_seen(benign, 0),
        spec_seen(benign, i + 1) <==> spec_seen(benign, i) || spec_flagged(benign, i),
        spec_passed(benign, i) <==> spec_flagged(benign, i) && !spec_seen(benign, i),
{
    if spec_flagged(benign, i) {
        assert(spec_seen(benign, i + 1));
    }
    if spec_seen(benign, i + 1) && !spec_flagged(benign, i) {
        let j = choose|j: int| 0 <= j < i + 1 && #[trigger] spec_flagged(benign, j);
        assert(spec_seen(benign, i));
    }
    if spec_seen(benign, i) {
        let j = choose|j: int| 0 <= j < i && #[trigger] spec_flagged(benign, j);
        assert(!spec_passed(benign, i));
    }
}

/// AT-25's clauses for the first `count` parts: the places found are those
/// of the parts among them that are findings, each once, in order.
proof fn lemma_found_among_the_first(verdicts: Seq<Verdict>, benign: Seq<bool>, count: nat)
    requires
        count <= verdicts.len(),
    ensures
        forall|i: int| #[trigger]
            spec_found_places(verdicts, benign, count).contains(i) <==> 0 <= i < count
                && spec_is_found(verdicts, benign, i),
        forall|k: int|
            0 <= k < spec_found_places(verdicts, benign, count).len() ==> 0
                <= #[trigger] spec_found_places(verdicts, benign, count)[k] < count,
        forall|a: int, b: int|
            #![trigger spec_found_places(verdicts, benign, count)[a], spec_found_places(verdicts, benign, count)[b]]
            0 <= a < b < spec_found_places(verdicts, benign, count).len() ==> spec_found_places(
                verdicts,
                benign,
                count,
            )[a] < spec_found_places(verdicts, benign, count)[b],
    decreases count,
{
    if count > 0 {
        let last = (count - 1) as int;
        lemma_found_among_the_first(verdicts, benign, (count - 1) as nat);
        let before = spec_found_places(verdicts, benign, (count - 1) as nat);
        let now = spec_found_places(verdicts, benign, count);
        if spec_is_found(verdicts, benign, last) {
            assert forall|i: int| #[trigger]
                now.contains(i) <==> 0 <= i < count && spec_is_found(verdicts, benign, i) by {
                if i == last {
                    assert(now[before.len() as int] == last);
                } else if before.contains(i) {
                    let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                    assert(now[k] == i);
                }
                if now.contains(i) {
                    let k = choose|k: int| 0 <= k < now.len() && now[k] == i;
                    if k < before.len() {
                        assert(before.contains(i));
                    }
                }
            }
        }
    }
}

/// AT-24 in values. The header `image`'s JPEG encoder writes (version 1.2,
/// 300 dots an inch) is benign, and so is one of version 1.1 with an aspect
/// ratio. The same header with a one-pixel thumbnail is not, nor one with a
/// thumbnail's width and no bytes for it, a JFXX extension, the header's
/// bytes under the EXIF marker, a header cut short, or `Adobe`.
pub proof fn lemma_at24_the_benign_header_in_values()
    ensures
        spec_jpeg_benign(
            0xe0,
            seq![
                0x4au8,
                0x46u8,
                0x49u8,
                0x46u8,
                0x00u8,
                0x01u8,
                0x02u8,
                0x01u8,
                0x01u8,
                0x2cu8,
                0x01u8,
                0x2cu8,
                0x00u8,
                0x00u8,
            ],
        ),
        spec_jpeg_benign(
            0xe0,
            seq![
                0x4au8,
                0x46u8,
                0x49u8,
                0x46u8,
                0x00u8,
                0x01u8,
                0x01u8,
                0x00u8,
                0x00u8,
                0x01u8,
                0x00u8,
                0x01u8,
                0x00u8,
                0x00u8,
            ],
        ),
        !spec_jpeg_benign(
            0xe0,
            seq![
                0x4au8,
                0x46u8,
                0x49u8,
                0x46u8,
                0x00u8,
                0x01u8,
                0x02u8,
                0x01u8,
                0x01u8,
                0x2cu8,
                0x01u8,
                0x2cu8,
                0x01u8,
                0x01u8,
                0xffu8,
                0xffu8,
                0xffu8,
            ],
        ),
        !spec_jpeg_benign(
            0xe0,
            seq![
                0x4au8,
                0x46u8,
                0x49u8,
                0x46u8,
                0x00u8,
                0x01u8,
                0x02u8,
                0x01u8,
                0x01u8,
                0x2cu8,
                0x01u8,
                0x2cu8,
                0x01u8,
                0x00u8,
            ],
        ),
        !spec_jpeg_benign(
            0xe0,
            seq![
                0x4au8,
                0x46u8,
                0x58u8,
                0x58u8,
                0x00u8,
                0x10u8,
                0x02u8,
                0x01u8,
                0x01u8,
                0x2cu8,
                0x01u8,
                0x2cu8,
                0x00u8,
                0x00u8,
            ],
        ),
        !spec_jpeg_benign(
            0xe1,
            seq![
                0x4au8,
                0x46u8,
                0x49u8,
                0x46u8,
                0x00u8,
                0x01u8,
                0x02u8,
                0x01u8,
                0x01u8,
                0x2cu8,
                0x01u8,
                0x2cu8,
                0x00u8,
                0x00u8,
            ],
        ),
        !spec_jpeg_benign(
            0xe0,
            seq![
                0x4au8,
                0x46u8,
                0x49u8,
                0x46u8,
                0x00u8,
                0x01u8,
                0x02u8,
                0x01u8,
                0x01u8,
                0x2cu8,
                0x01u8,
                0x2cu8,
                0x00u8,
            ],
        ),
        !spec_jpeg_benign(0xee, seq![0x41u8, 0x64u8, 0x6fu8, 0x62u8, 0x65u8]),
        jfif() == seq![b'J', b'F', b'I', b'F', 0u8],
{
}

/// AT-24 and AT-11. Benign is not kept: every benign segment is one the
/// JPEG keep list drops, so a strip never writes it.
pub proof fn lemma_at24_a_benign_segment_is_dropped(marker: u8, data: Seq<u8>)
    requires
        spec_jpeg_benign(marker, data),
    ensures
        spec_jpeg_verdict(marker, data) is Drop,
{
    lemma_at11_jpeg_keeps_only_the_coding_segments(marker, data);
}

/// AT-25. Which parts are findings, part by part. A part is a finding
/// exactly when a part that ends the file stands before it, or the keep
/// list drops it and it is not the first part flagged benign. The answer
/// lists exactly those, each once and in the file's order.
pub proof fn lemma_at25_which_parts_are_findings(verdicts: Seq<Verdict>, benign: Seq<bool>)
    ensures
        forall|i: int| #[trigger]
            spec_is_found(verdicts, benign, i) <==> 0 <= i < verdicts.len() && ((exists|j: int|
                0 <= j < i && #[trigger] verdicts[j] is End) || (verdicts[i] is Drop && !(i
                < benign.len() && benign[i] && forall|j: int|
                0 <= j < i && j < benign.len() ==> !#[trigger] benign[j]))),
        forall|i: int| #[trigger]
            spec_found_places(verdicts, benign, verdicts.len()).contains(i) <==> spec_is_found(
                verdicts,
                benign,
                i,
            ),
        forall|a: int, b: int|
            #![trigger spec_found_places(verdicts, benign, verdicts.len())[a], spec_found_places(verdicts, benign, verdicts.len())[b]]
            0 <= a < b < spec_found_places(verdicts, benign, verdicts.len()).len()
                ==> spec_found_places(verdicts, benign, verdicts.len())[a] < spec_found_places(
                verdicts,
                benign,
                verdicts.len(),
            )[b],
{
    lemma_found_among_the_first(verdicts, benign, verdicts.len());
    assert forall|i: int| #[trigger]
        spec_is_found(verdicts, benign, i) <==> 0 <= i < verdicts.len() && ((exists|j: int|
            0 <= j < i && #[trigger] verdicts[j] is End) || (verdicts[i] is Drop && !(i
            < benign.len() && benign[i] && forall|j: int|
            0 <= j < i && j < benign.len() ==> !#[trigger] benign[j]))) by {
        if 0 <= i < verdicts.len() {
            if exists|j: int| 0 <= j < i && #[trigger] verdicts[j] is End {
                let j = choose|j: int| 0 <= j < i && #[trigger] verdicts[j] is End;
                assert(spec_after_end(verdicts, i));
            }
            if spec_after_end(verdicts, i) {
                let j = choose|j: int|
                    0 <= j < i && j < verdicts.len() && #[trigger] verdicts[j] is End;
                assert(verdicts[j] is End);
            }
            if spec_passed(benign, i) {
                assert forall|j: int|
                    0 <= j < i && j < benign.len() implies !#[trigger] benign[j] by {
                    assert(!spec_flagged(benign, j));
                }
            }
            if i < benign.len() && benign[i] && forall|j: int|
                0 <= j < i && j < benign.len() ==> !#[trigger] benign[j] {
                assert forall|j: int| 0 <= j < i implies !#[trigger] spec_flagged(benign, j) by {
                    if j < benign.len() {
                        assert(!benign[j]);
                    }
                }
                assert(spec_passed(benign, i));
            }
        }
    }
}

/// AT-25 and AT-15. A part is never both written and a finding. With no
/// part flagged benign, the findings are exactly the parts a strip leaves
/// out, which is the rule as it was before any part was benign. And a
/// flag changes the answer for at most one part: the flagged parts that
/// are not findings number at most one.
pub proof fn lemma_at25_findings_and_what_a_strip_writes(verdicts: Seq<Verdict>, benign: Seq<bool>)
    ensures
        forall|i: int|
            #![trigger spec_is_found(verdicts, benign, i)]
            !(spec_kept_places(verdicts, verdicts.len()).contains(i) && spec_is_found(
                verdicts,
                benign,
                i,
            )),
        forall|i: int|
            #![trigger spec_is_found(verdicts, Seq::<bool>::empty(), i)]
            0 <= i < verdicts.len() ==> (spec_is_found(verdicts, Seq::<bool>::empty(), i)
                <==> !spec_kept_places(verdicts, verdicts.len()).contains(i)),
        forall|i: int|
            #![trigger spec_is_found(verdicts, benign, i)]
            0 <= i < verdicts.len() && !spec_is_found(verdicts, benign, i) ==> spec_kept_places(
                verdicts,
                verdicts.len(),
            ).contains(i) || (spec_passed(benign, i) && verdicts[i] is Drop),
        forall|i: int, k: int|
            #![trigger spec_passed(benign, i), spec_passed(benign, k)]
            spec_passed(benign, i) && spec_passed(benign, k) ==> i == k,
{
    lemma_at15_nothing_after_the_end_is_written(verdicts);
    let kept = spec_kept_places(verdicts, verdicts.len());
    assert forall|i: int|
        #![trigger spec_is_found(verdicts, benign, i)]
        !(kept.contains(i) && spec_is_found(verdicts, benign, i)) by {
        if kept.contains(i) && spec_after_end(verdicts, i) {
            let j = choose|j: int|
                0 <= j < i && j < verdicts.len() && #[trigger] verdicts[j] is End;
            assert(verdicts[j] is End);
        }
    }
    assert forall|i: int|
        #![trigger spec_is_found(verdicts, Seq::<bool>::empty(), i)]
        0 <= i < verdicts.len() implies (spec_is_found(verdicts, Seq::<bool>::empty(), i)
        <==> !kept.contains(i)) by {
        assert(!spec_flagged(Seq::<bool>::empty(), i));
        if !kept.contains(i) && !(verdicts[i] is Drop) {
            let j = choose|j: int| 0 <= j < i && #[trigger] verdicts[j] is End;
            assert(spec_after_end(verdicts, i));
        }
        if kept.contains(i) && spec_after_end(verdicts, i) {
            let j = choose|j: int|
                0 <= j < i && j < verdicts.len() && #[trigger] verdicts[j] is End;
            assert(verdicts[j] is End);
        }
    }
    assert forall|i: int|
        #![trigger spec_is_found(verdicts, benign, i)]
        0 <= i < verdicts.len() && !spec_is_found(verdicts, benign, i) implies kept.contains(i) || (
    spec_passed(benign, i) && verdicts[i] is Drop) by {
        if !(verdicts[i] is Drop) && !kept.contains(i) {
            let j = choose|j: int| 0 <= j < i && #[trigger] verdicts[j] is End;
            assert(spec_after_end(verdicts, i));
        }
    }
    assert forall|i: int, k: int|
        #![trigger spec_passed(benign, i), spec_passed(benign, k)]
        spec_passed(benign, i) && spec_passed(benign, k) implies i == k by {
        if i < k {
            assert(!spec_flagged(benign, i));
        } else if k < i {
            assert(!spec_flagged(benign, k));
        }
    }
}

/// AT-25: the keep list over its own output finds nothing. The parts a
/// strip writes, in their order, are a file none of whose parts is a
/// finding, whatever is flagged benign: none is dropped, and none stands
/// after a part that ends the file. So what kyubi writes after running the
/// keep list, a stripped image or a re-encoded one, holds no finding of
/// this kind.
pub proof fn lemma_at25_the_keep_list_over_its_own_output_finds_nothing(
    verdicts: Seq<Verdict>,
    benign: Seq<bool>,
)
    ensures
        ({
            let kept = spec_kept_places(verdicts, verdicts.len());
            let written = Seq::new(kept.len(), |k: int| verdicts[kept[k]]);
            &&& forall|i: int| !#[trigger] spec_is_found(written, benign, i)
            &&& spec_found_places(written, benign, written.len()) == Seq::<int>::empty()
        }),
{
    lemma_at15_nothing_after_the_end_is_written(verdicts);
    let kept = spec_kept_places(verdicts, verdicts.len());
    let written = Seq::new(kept.len(), |k: int| verdicts[kept[k]]);
    assert forall|i: int| !#[trigger] spec_is_found(written, benign, i) by {
        if 0 <= i < written.len() {
            assert(kept.contains(kept[i]));
            assert(!(verdicts[kept[i]] is Drop));
            if spec_after_end(written, i) {
                let j = choose|j: int|
                    0 <= j < i && j < written.len() && #[trigger] written[j] is End;
                assert(kept[j] < kept[i]);
                assert(kept.contains(kept[j]));
                assert(verdicts[kept[j]] is End);
            }
        }
    }
    lemma_found_among_the_first(written, benign, written.len());
    let places = spec_found_places(written, benign, written.len());
    if places.len() > 0 {
        assert(places.contains(places[0]));
    }
    assert(places =~= Seq::<int>::empty());
}

/// AT-25 in values. A JPEG of six parts: the start of image (kept), a JFIF
/// header (dropped, benign), an EXIF block (dropped), a scan (kept), the
/// end of image, and bytes after it (dropped, and flagged benign to show
/// that the flag does not count there). The findings are the EXIF block and
/// the trailing bytes. With the EXIF block flagged benign too, the answer
/// is the same, since only the first flagged part is passed. With no flag,
/// the JFIF header is a finding as well. And with the end of image first,
/// everything after it is a finding.
pub proof fn lemma_at25_findings_in_values()
    ensures
        ({
            let v = seq![
                Verdict::Keep,
                Verdict::Drop,
                Verdict::Drop,
                Verdict::Keep,
                Verdict::End,
                Verdict::Drop,
            ];
            &&& spec_found_places(v, seq![false, true, false, false, false, true], 6) == seq![
                2int,
                5int,
            ]
            &&& spec_found_places(v, seq![false, true, true, false, false, true], 6) == seq![
                2int,
                5int,
            ]
            &&& spec_found_places(v, Seq::<bool>::empty(), 6) == seq![1int, 2int, 5int]
            &&& spec_found_places(v, seq![false, true], 6) == seq![2int, 5int]
            &&& spec_found_places(
                seq![Verdict::End, Verdict::Drop, Verdict::Keep],
                seq![false, true, false],
                3,
            ) == seq![1int, 2int]
            &&& spec_found_places(seq![Verdict::Keep, Verdict::Keep, Verdict::End], seq![true], 3)
                == Seq::<int>::empty()
        }),
{
    reveal_with_fuel(spec_found_places, 7);
}

} // verus!
