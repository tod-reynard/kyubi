// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The shape of a formatted copy of messages (D1330): whether HTML goes on
//! the clipboard beside the text, whether it holds blocks or only the
//! formatting inside a line, which links keep their address, and in which
//! order the quotes, lists and tables around the copied parts are opened and
//! closed.
//!
//! Component 224 of [verification.md](../../../docs/verification.md),
//! properties FC-1 to FC-12.
//!
//! A selection takes in *parts* of blocks, in order. Each block stands in
//! containers, outermost first, each known by a number that the shell gives
//! it.
use core::ops::Range;
use vstd::prelude::*;

verus! {

/// FC-1. Whether a part has formatting to copy: inside its text, or in the
/// block it is of, which says nothing where only a part of one block is
/// copied.
pub closed spec fn spec_formatted(part: PartFacts, block_counts: bool) -> bool {
    part.marked || (block_counts && !part.bare)
}

/// FC-1 to FC-4 and FC-12. The shape of a copy.
pub closed spec fn spec_shape(parts: Seq<PartFacts>, whole: bool, plain: bool) -> CopyShape {
    let block_counts = parts.len() > 1 || whole;
    if plain || forall|i: int|
        0 <= i < parts.len() ==> !spec_formatted(#[trigger] parts[i], block_counts) {
        CopyShape::Plain
    } else if parts.len() == 1 && (!whole || parts[0].bare) {
        CopyShape::Inline
    } else {
        CopyShape::Blocks
    }
}

/// FC-11. Whether some mask hides the offset `at`, as in component 86: it
/// starts at or before it and ends after it.
pub closed spec fn spec_hides(masks: Seq<Range<usize>>, at: int) -> bool {
    exists|i: int| 0 <= i < masks.len() && (#[trigger] masks[i]).start <= at < masks[i].end
}

/// FC-11. Whether no offset of a link is hidden.
pub closed spec fn spec_link_shown(link: Range<usize>, masks: Seq<Range<usize>>) -> bool {
    forall|at: int| link.start <= at < link.end ==> !#[trigger] spec_hides(masks, at)
}

/// The numbers of each part's containers.
pub closed spec fn spec_paths(paths: Seq<Vec<u64>>) -> Seq<Seq<u64>> {
    Seq::new(paths.len(), |k: int| paths[k]@)
}

/// FC-8. How many containers two paths share, from the outermost on.
pub closed spec fn spec_shared(a: Seq<u64>, b: Seq<u64>) -> nat
    decreases a.len(),
{
    if a.len() > 0 && b.len() > 0 && a[0] == b[0] {
        1 + spec_shared(a.drop_first(), b.drop_first())
    } else {
        0
    }
}

/// `count` containers closed.
pub closed spec fn spec_closes(count: int) -> Seq<Step> {
    Seq::new(count as nat, |i: int| Step::Close)
}

/// The containers of a part opened, from the level `from` on.
pub closed spec fn spec_opens(part: int, from: int, levels: int) -> Seq<Step> {
    Seq::new(
        (levels - from) as nat,
        |i: int| Step::Open { part: part as usize, level: (from + i) as usize },
    )
}

/// What stays open after the first `count` parts are written.
pub closed spec fn spec_left(paths: Seq<Seq<u64>>, count: int) -> Seq<u64> {
    if 0 < count <= paths.len() {
        paths[count - 1]
    } else {
        Seq::empty()
    }
}

/// FC-5 to FC-9. The steps that write the first `count` parts. Before each
/// part, what it does not share with the one before is closed, and the rest
/// of its own containers is opened.
pub closed spec fn spec_written(paths: Seq<Seq<u64>>, count: nat) -> Seq<Step>
    decreases count,
{
    if count == 0 {
        Seq::empty()
    } else {
        let part = count - 1;
        let left = spec_left(paths, part);
        let shared = spec_shared(left, paths[part]) as int;
        spec_written(paths, part as nat) + spec_closes(left.len() - shared) + spec_opens(
            part,
            shared,
            paths[part].len() as int,
        ) + seq![Step::Part { part: part as usize }]
    }
}

/// FC-5 to FC-9. The steps that write all parts and close what is left.
pub closed spec fn spec_nest(paths: Seq<Seq<u64>>) -> Seq<Step> {
    spec_written(paths, paths.len()) + spec_closes(
        spec_left(paths, paths.len() as int).len() as int,
    )
}

/// FC-6 and FC-7. What a reader of the steps has open once it has read them
/// all: the numbers of the containers, outermost first.
pub closed spec fn spec_open(paths: Seq<Seq<u64>>, steps: Seq<Step>) -> Seq<u64>
    decreases steps.len(),
{
    if steps.len() == 0 {
        Seq::empty()
    } else {
        let open = spec_open(paths, steps.drop_last());
        match steps.last() {
            Step::Open { part, level } => open.push(paths[part as int][level as int]),
            Step::Part { .. } => open,
            Step::Close => open.drop_last(),
        }
    }
}

/// FC-5. The steps that write a part, without the others.
pub closed spec fn spec_parts(steps: Seq<Step>) -> Seq<Step> {
    steps.filter(|step: Step| step is Part)
}

/// FC-8. Whether the container at `level` of a part is still open from the
/// part before: that one stands in it too, and in everything around it.
pub closed spec fn spec_goes_on(paths: Seq<Seq<u64>>, part: int, level: int) -> bool {
    &&& 0 < part < paths.len()
    &&& 0 <= level < paths[part].len()
    &&& level < paths[part - 1].len()
    &&& forall|outer: int|
        0 <= outer <= level ==> #[trigger] paths[part - 1][outer] == paths[part][outer]
}

/// What a copy says of one part of a block that it takes in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PartFacts {
    /// The block is a plain paragraph in no container.
    pub bare: bool,
    /// Something is formatted in the text that is copied of it: in a text piece
    /// of component 86 that holds something. A pill and a custom emoji are
    /// copied as names and are no mark, nothing inside a masked piece is one,
    /// and a link is one only where [`link_shown`] says so.
    pub marked: bool,
}

/// What goes on the clipboard beside the text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CopyShape {
    /// Nothing: the text alone.
    Plain,
    /// The one part with the formatting inside it, and no block around it.
    Inline,
    /// The parts as the blocks they are of, in their containers.
    Blocks,
}

/// One step of writing nested markup.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Open the container `paths[part][level]`.
    Open {
        /// The part it is opened for, which comes right after.
        part: usize,
        /// Its place in that part's path; 0 is the outermost.
        level: usize,
    },
    /// Write a part.
    Part {
        /// Which one.
        part: usize,
    },
    /// Close the container that was opened last and is still open.
    Close,
}

/// The shape of a copy. `parts` are the parts of blocks that the selection
/// takes in, and `whole` whether it takes in all of its one block, which is of
/// no account with several parts. `plain` is whether the user asked for a plain
/// copy.
///
/// - FC-12: a plain copy is the text alone, whatever is formatted. The rest is
///   about the others.
/// - FC-1: nothing formatted gives the text alone; so does no part at all.
/// - FC-2: of a part of one block, only the formatting inside it.
/// - FC-3: a whole block is copied as the block it is, but a plain paragraph
///   in no container is no formatting, and only what is inside it counts.
/// - FC-4: several parts are copied as blocks if anything in one of them is
///   formatted or one of them is no plain paragraph.
/// - FC-10: no precondition, never panics, one answer.
#[must_use]
pub fn copy_shape(parts: &[PartFacts], whole: bool, plain: bool) -> (shape: CopyShape)
    ensures
        shape == spec_shape(parts@, whole, plain),
        // FC-12.
        plain ==> shape is Plain,
        // FC-1.
        parts@.len() == 0 ==> shape is Plain,
        // FC-2.
        !plain && parts@.len() == 1 && !whole && parts@[0].marked ==> shape is Inline,
        !plain && parts@.len() == 1 && !whole && !parts@[0].marked ==> shape is Plain,
        // FC-1 and FC-3.
        !plain && parts@.len() == 1 && whole && parts@[0] == (PartFacts {
            bare: true,
            marked: false,
        }) ==> shape is Plain,
        !plain && parts@.len() == 1 && whole && parts@[0] == (PartFacts {
            bare: true,
            marked: true,
        }) ==> shape is Inline,
        !plain && parts@.len() == 1 && whole && !parts@[0].bare ==> shape is Blocks,
        // FC-1 and FC-4.
        parts@.len() > 1 ==> !(shape is Inline),
        !plain && parts@.len() > 1 ==> (shape is Blocks <==> exists|i: int|
            0 <= i < parts@.len() && #[trigger] parts@[i] != (PartFacts {
                bare: true,
                marked: false,
            })),
{
    if plain {
        return CopyShape::Plain;
    }
    let block_counts = parts.len() > 1 || whole;
    let mut at = 0;
    while at < parts.len()
        invariant
            at <= parts@.len(),
            !plain,
            block_counts == (parts@.len() > 1 || whole),
            forall|i: int| 0 <= i < at ==> !spec_formatted(#[trigger] parts@[i], block_counts),
        decreases parts@.len() - at,
    {
        let part = parts[at];
        if part.marked || (block_counts && !part.bare) {
            return if parts.len() == 1 && (!whole || part.bare) {
                CopyShape::Inline
            } else {
                CopyShape::Blocks
            };
        }
        at += 1;
    }
    CopyShape::Plain
}

/// Whether a link is copied with its address. `link` are the byte offsets of
/// the whole link in its block's text, also where only a part of it is copied,
/// and `masks` the block's masked stretches, in any order, as
/// [`copied_pieces`](crate::copied::copied_pieces) takes them. An address is at
/// no offset, so PC-1 does not speak of it.
///
/// - FC-11: exactly when no offset of the link is hidden by any mask. A mask
///   that ends where it starts, or before it, hides nothing. A link without an
///   offset has none that is hidden, so it is shown.
/// - FC-10: no precondition, never panics, one answer.
#[must_use]
pub fn link_shown(link: Range<usize>, masks: &[Range<usize>]) -> (shown: bool)
    ensures
        shown == spec_link_shown(link, masks@),
        // FC-11. Every mask that hides something ends before the link or
        // starts after it.
        shown <==> link.start >= link.end || forall|i: int|
            0 <= i < masks@.len() && (#[trigger] masks@[i]).start < masks@[i].end ==> masks@[i].end
                <= link.start || link.end <= masks@[i].start,
{
    if link.start >= link.end {
        return true;
    }
    let mut next = 0;
    while next < masks.len()
        invariant
            next <= masks@.len(),
            link.start < link.end,
            forall|i: int|
                0 <= i < next && (#[trigger] masks@[i]).start < masks@[i].end ==> masks@[i].end
                    <= link.start || link.end <= masks@[i].start,
        decreases masks@.len() - next,
    {
        let mask = &masks[next];
        if mask.start < mask.end && link.start < mask.end && mask.start < link.end {
            proof {
                // The first offset of the link that this mask hides.
                let at = if link.start < mask.start {
                    mask.start as int
                } else {
                    link.start as int
                };
                assert(spec_hides(masks@, at));
            }
            return false;
        }
        next += 1;
    }
    true
}

/// The steps that write the parts of a copy as well-formed nested markup.
/// `paths` holds the numbers of each part's containers, outermost first. A
/// number that comes back after a part without it, or twice in one path, is
/// another container.
///
/// - FC-5: every part is written once, in order.
/// - FC-6: at each part, exactly the containers of its path are open, in the
///   path's order.
/// - FC-7: only what is open is closed, and everything is at the end.
/// - FC-8: what a part shares with the one before it, from the outermost
///   container on, is not closed and opened again; everything else is.
/// - FC-9: a container is opened right before the part it is named by, with
///   only further containers of that part between them.
/// - FC-10: no precondition, never panics, one answer.
#[must_use]
pub fn nest(paths: &[Vec<u64>]) -> (steps: Vec<Step>)
    ensures
        steps@ == spec_nest(spec_paths(paths@)),
        // FC-5.
        spec_parts(steps@) == Seq::new(paths@.len(), |k: int| Step::Part { part: k as usize }),
        // FC-6. What a reader has open when it comes to a part.
        forall|i: int|
            0 <= i < steps@.len() ==> (#[trigger] steps@[i] matches Step::Part { part } ==> part
                < paths@.len() && spec_open(spec_paths(paths@), steps@.take(i))
                == paths@[part as int]@),
        // FC-7.
        forall|i: int|
            0 <= i < steps@.len() && #[trigger] steps@[i] is Close ==> spec_open(
                spec_paths(paths@),
                steps@.take(i),
            ).len() > 0,
        spec_open(spec_paths(paths@), steps@).len() == 0,
        // FC-8. Opened is exactly what the part before does not stand in.
        forall|part: usize, level: usize| #[trigger]
            steps@.contains(Step::Open { part, level }) <==> part < paths@.len() && level
                < paths@[part as int]@.len() && !spec_goes_on(
                spec_paths(paths@),
                part as int,
                level as int,
            ),
        // FC-9. As many steps before its part as levels are left.
        forall|i: int|
            0 <= i < steps@.len() ==> (#[trigger] steps@[i] matches Step::Open { part, level } ==> {
                let at = i + paths@[part as int]@.len() - level;
                i < at < steps@.len() && steps@[at] == (Step::Part { part })
            }),
{
    let steps = write_nested(paths);
    proof {
        let all = spec_paths(paths@);
        assert(paths.len() == all.len());
        assert forall|k: int| 0 <= k < all.len() implies (#[trigger] all[k]).len()
            <= usize::MAX by {
            assert(paths@[k].len() == all[k].len());
        }
        lemma_nest(all);
    }
    steps
}

/// The steps of [`nest`], which draws what follows from them.
fn write_nested(paths: &[Vec<u64>]) -> (steps: Vec<Step>)
    ensures
        steps@ == spec_nest(spec_paths(paths@)),
{
    let mut steps: Vec<Step> = Vec::new();
    let mut open = 0;
    let mut at = 0;
    while at < paths.len()
        invariant
            at <= paths@.len(),
            open == spec_left(spec_paths(paths@), at as int).len(),
            steps@ == spec_written(spec_paths(paths@), at as nat),
        decreases paths@.len() - at,
    {
        let path = &paths[at];
        let shared = if at == 0 {
            0
        } else {
            shared_levels(&paths[at - 1], path)
        };
        let ghost all = spec_paths(paths@);
        proof {
            lemma_shared(spec_left(all, at as int), all[at as int]);
        }
        close(&mut steps, open - shared);
        let mut level = shared;
        while level < path.len()
            invariant
                shared <= level <= path@.len(),
                steps@ == spec_written(all, at as nat) + spec_closes(open - shared) + spec_opens(
                    at as int,
                    shared as int,
                    level as int,
                ),
            decreases path@.len() - level,
        {
            steps.push(Step::Open { part: at, level });
            level += 1;
        }
        steps.push(Step::Part { part: at });
        open = path.len();
        at += 1;
    }
    close(&mut steps, open);
    steps
}

/// FC-8. How many containers two paths share, from the outermost on.
fn shared_levels(a: &[u64], b: &[u64]) -> (shared: usize)
    ensures
        shared == spec_shared(a@, b@),
{
    let mut level = 0;
    assert(a@.skip(0) == a@ && b@.skip(0) == b@);
    while level < a.len() && level < b.len() && a[level] == b[level]
        invariant
            level <= a@.len(),
            level <= b@.len(),
            spec_shared(a@, b@) == level + spec_shared(
                a@.skip(level as int),
                b@.skip(level as int),
            ),
        decreases a@.len() - level,
    {
        proof {
            let next = level + 1;
            assert(a@.skip(level as int).drop_first() == a@.skip(next));
            assert(b@.skip(level as int).drop_first() == b@.skip(next));
        }
        level += 1;
    }
    level
}

/// Closes the last `count` containers.
fn close(steps: &mut Vec<Step>, count: usize)
    ensures
        final(steps)@ == old(steps)@ + spec_closes(count as int),
{
    let mut done = 0;
    while done < count
        invariant
            done <= count,
            steps@ == old(steps)@ + spec_closes(done as int),
        decreases count - done,
    {
        steps.push(Step::Close);
        done += 1;
    }
}

/// That every number of a part and of a level is a `usize`.
spec fn spec_small(paths: Seq<Seq<u64>>) -> bool {
    &&& paths.len() <= usize::MAX
    &&& forall|k: int| 0 <= k < paths.len() ==> (#[trigger] paths[k]).len() <= usize::MAX
}

/// FC-6 and FC-7 of steps that may leave something open.
spec fn spec_sound(paths: Seq<Seq<u64>>, steps: Seq<Step>) -> bool {
    &&& forall|i: int|
        0 <= i < steps.len() ==> (#[trigger] steps[i] matches Step::Part { part } ==> part
            < paths.len() && spec_open(paths, steps.take(i)) == paths[part as int])
    &&& forall|i: int|
        0 <= i < steps.len() && #[trigger] steps[i] is Close ==> spec_open(
            paths,
            steps.take(i),
        ).len() > 0
}

/// FC-8 of the steps that write the first `count` parts.
spec fn spec_opened(paths: Seq<Seq<u64>>, steps: Seq<Step>, count: int) -> bool {
    forall|part: usize, level: usize| #[trigger]
        steps.contains(Step::Open { part, level }) <==> part < count && level
            < paths[part as int].len() && !spec_goes_on(paths, part as int, level as int)
}

/// FC-9.
spec fn spec_near(paths: Seq<Seq<u64>>, steps: Seq<Step>) -> bool {
    forall|i: int|
        0 <= i < steps.len() ==> (#[trigger] steps[i] matches Step::Open { part, level } ==> {
            let at = i + paths[part as int].len() - level;
            i < at < steps.len() && steps[at] == (Step::Part { part })
        })
}

/// The levels two paths share are the first ones, and no more follow.
proof fn lemma_shared(a: Seq<u64>, b: Seq<u64>)
    ensures
        spec_shared(a, b) <= a.len(),
        spec_shared(a, b) <= b.len(),
        forall|i: int| 0 <= i < spec_shared(a, b) ==> #[trigger] a[i] == b[i],
        spec_shared(a, b) < a.len() && spec_shared(a, b) < b.len() ==> a[spec_shared(a, b) as int]
            != b[spec_shared(a, b) as int],
    decreases a.len(),
{
    if a.len() > 0 && b.len() > 0 && a[0] == b[0] {
        lemma_shared(a.drop_first(), b.drop_first());
        assert forall|i: int| 0 <= i < spec_shared(a, b) implies #[trigger] a[i] == b[i] by {
            if i > 0 {
                assert(a.drop_first()[i - 1] == b.drop_first()[i - 1]);
            }
        }
    }
}

/// One more step: what it does to the parts written and to what is open, and
/// that it may come next.
proof fn lemma_push(paths: Seq<Seq<u64>>, steps: Seq<Step>, step: Step)
    requires
        spec_sound(paths, steps),
        step matches Step::Part { part } ==> part < paths.len() && spec_open(paths, steps)
            == paths[part as int],
        step is Close ==> spec_open(paths, steps).len() > 0,
    ensures
        spec_sound(paths, steps.push(step)),
        spec_open(paths, steps.push(step)) == match step {
            Step::Open { part, level } => spec_open(paths, steps).push(
                paths[part as int][level as int],
            ),
            Step::Part { .. } => spec_open(paths, steps),
            Step::Close => spec_open(paths, steps).drop_last(),
        },
        spec_parts(steps.push(step)) == if step is Part {
            spec_parts(steps).push(step)
        } else {
            spec_parts(steps)
        },
{
    let more = steps.push(step);
    reveal(Seq::filter);
    assert forall|i: int| 0 <= i < more.len() implies #[trigger] more.take(i) == steps.take(i) by {}
    assert(steps.take(steps.len() as int) == steps);
}

/// Closing as many as are open, or fewer.
proof fn lemma_closes(paths: Seq<Seq<u64>>, steps: Seq<Step>, count: int)
    requires
        spec_sound(paths, steps),
        0 <= count <= spec_open(paths, steps).len(),
    ensures
        spec_sound(paths, steps + spec_closes(count)),
        spec_open(paths, steps + spec_closes(count)) == spec_open(paths, steps).take(
            spec_open(paths, steps).len() - count,
        ),
        spec_parts(steps + spec_closes(count)) == spec_parts(steps),
    decreases count,
{
    if count > 0 {
        lemma_closes(paths, steps, count - 1);
        lemma_push(paths, steps + spec_closes(count - 1), Step::Close);
        assert(steps + spec_closes(count) == (steps + spec_closes(count - 1)).push(Step::Close));
    }
}

/// Opening the levels of a part from `from` on, where those before are open.
proof fn lemma_opens(paths: Seq<Seq<u64>>, steps: Seq<Step>, part: int, from: int, to: int)
    requires
        spec_small(paths),
        spec_sound(paths, steps),
        0 <= part < paths.len(),
        0 <= from <= to <= paths[part].len(),
        spec_open(paths, steps) == paths[part].take(from),
    ensures
        spec_sound(paths, steps + spec_opens(part, from, to)),
        spec_open(paths, steps + spec_opens(part, from, to)) == paths[part].take(to),
        spec_parts(steps + spec_opens(part, from, to)) == spec_parts(steps),
    decreases to - from,
{
    hide(spec_sound);
    hide(spec_open);
    hide(spec_parts);
    if from == to {
        assert(steps + spec_opens(part, from, to) == steps);
    } else {
        let step = Step::Open { part: part as usize, level: (to - 1) as usize };
        lemma_opens(paths, steps, part, from, to - 1);
        lemma_push(paths, steps + spec_opens(part, from, to - 1), step);
        assert(steps + spec_opens(part, from, to) == (steps + spec_opens(part, from, to - 1)).push(
            step,
        ));
    }
}

/// One more part: what closes, opens and writes it, after the steps of those
/// before.
proof fn lemma_part(paths: Seq<Seq<u64>>, before: Seq<Step>, part: int)
    requires
        spec_small(paths),
        0 <= part < paths.len(),
        spec_sound(paths, before),
        spec_open(paths, before) == spec_left(paths, part),
    ensures
        ({
            let left = spec_left(paths, part);
            let shared = spec_shared(left, paths[part]) as int;
            let step = Step::Part { part: part as usize };
            let steps = before + spec_closes(left.len() - shared) + spec_opens(
                part,
                shared,
                paths[part].len() as int,
            ) + seq![step];
            &&& spec_sound(paths, steps)
            &&& spec_open(paths, steps) == paths[part]
            &&& spec_parts(steps) == spec_parts(before).push(step)
        }),
{
    hide(spec_sound);
    hide(spec_open);
    hide(spec_parts);
    let left = spec_left(paths, part);
    let path = paths[part];
    let shared = spec_shared(left, path) as int;
    lemma_shared(left, path);
    lemma_closes(paths, before, left.len() - shared);
    let closed = before + spec_closes(left.len() - shared);
    assert(left.take(shared) == path.take(shared));
    lemma_opens(paths, closed, part, shared, path.len() as int);
    let opened = closed + spec_opens(part, shared, path.len() as int);
    let step = Step::Part { part: part as usize };
    assert(path.take(path.len() as int) == path);
    lemma_push(paths, opened, step);
    assert(opened + seq![step] == opened.push(step));
}

/// FC-5 to FC-7 of the first `count` parts.
proof fn lemma_written(paths: Seq<Seq<u64>>, count: nat)
    requires
        spec_small(paths),
        count <= paths.len(),
    ensures
        spec_sound(paths, spec_written(paths, count)),
        spec_open(paths, spec_written(paths, count)) == spec_left(paths, count as int),
        spec_parts(spec_written(paths, count)) == Seq::new(
            count,
            |k: int| Step::Part { part: k as usize },
        ),
    decreases count,
{
    if count == 0 {
        reveal(Seq::filter);
    } else {
        let part = count - 1;
        lemma_written(paths, part as nat);
        lemma_part(paths, spec_written(paths, part as nat), part);
    }
}

/// FC-9 of the first `count` parts.
proof fn lemma_near(paths: Seq<Seq<u64>>, count: nat)
    requires
        spec_small(paths),
        count <= paths.len(),
    ensures
        spec_near(paths, spec_written(paths, count)),
    decreases count,
{
    if count > 0 {
        let now = count - 1;
        lemma_near(paths, now as nat);
        lemma_shared(spec_left(paths, now), paths[now]);
    }
}

/// FC-8 of the first `count` parts.
proof fn lemma_opened(paths: Seq<Seq<u64>>, count: nat)
    requires
        spec_small(paths),
        count <= paths.len(),
    ensures
        spec_opened(paths, spec_written(paths, count), count as int),
    decreases count,
{
    if count > 0 {
        let now = count - 1;
        let before = spec_written(paths, now as nat);
        let left = spec_left(paths, now);
        let shared = spec_shared(left, paths[now]) as int;
        let steps = spec_written(paths, count);
        let first = before.len() + left.len() - shared;
        lemma_opened(paths, now as nat);
        lemma_shared(left, paths[now]);
        assert forall|part: usize, level: usize| #[trigger]
            steps.contains(Step::Open { part, level }) <==> part < count && level
                < paths[part as int].len() && !spec_goes_on(paths, part as int, level as int) by {
            let step = Step::Open { part, level };
            if before.contains(step) {
                let i = before.index_of(step);
                assert(steps[i] == step);
            }
            if part == now && shared <= level < paths[now].len() {
                assert(steps[first + level - shared] == step);
            }
        }
    }
}

/// FC-5 to FC-9 of all steps.
proof fn lemma_nest(paths: Seq<Seq<u64>>)
    requires
        spec_small(paths),
    ensures
        spec_sound(paths, spec_nest(paths)),
        spec_open(paths, spec_nest(paths)).len() == 0,
        spec_parts(spec_nest(paths)) == Seq::new(
            paths.len(),
            |k: int| Step::Part { part: k as usize },
        ),
        spec_opened(paths, spec_nest(paths), paths.len() as int),
        spec_near(paths, spec_nest(paths)),
{
    let written = spec_written(paths, paths.len());
    let left = spec_left(paths, paths.len() as int);
    lemma_written(paths, paths.len());
    lemma_opened(paths, paths.len());
    lemma_near(paths, paths.len());
    lemma_closes(paths, written, left.len() as int);
    assert forall|part: usize, level: usize| #[trigger]
        spec_nest(paths).contains(Step::Open { part, level }) <==> written.contains(
            Step::Open { part, level },
        ) by {
        let step = Step::Open { part, level };
        if written.contains(step) {
            assert(spec_nest(paths)[written.index_of(step)] == step);
        }
    }
}

/// A container opened, for the examples below.
pub closed spec fn spec_o(part: usize, level: usize) -> Step {
    Step::Open { part, level }
}

/// A part written, for the examples below.
pub closed spec fn spec_p(part: usize) -> Step {
    Step::Part { part }
}

/// FC-5 to FC-9 in copies written out.
pub proof fn lemma_fc_copies_in_values()
    ensures
// No part, and a paragraph in nothing.

        spec_nest(seq![]) == Seq::<Step>::empty(),
        spec_nest(seq![seq![]]) == seq![spec_p(0)],
        // A list (1) of two items (2 and 3): the list stays open.
        spec_nest(seq![seq![1u64, 2], seq![1u64, 3]]) == seq![
            spec_o(0, 0),
            spec_o(0, 1),
            spec_p(0),
            Step::Close,
            spec_o(1, 1),
            spec_p(1),
            Step::Close,
            Step::Close,
        ],
        // Two paragraphs of one item: nothing between them.
        spec_nest(seq![seq![1u64, 2], seq![1u64, 2]]) == seq![
            spec_o(0, 0),
            spec_o(0, 1),
            spec_p(0),
            spec_p(1),
            Step::Close,
            Step::Close,
        ],
        // The same number under another container is another one.
        spec_nest(seq![seq![1u64, 2], seq![3u64, 2]]) == seq![
            spec_o(0, 0),
            spec_o(0, 1),
            spec_p(0),
            Step::Close,
            Step::Close,
            spec_o(1, 0),
            spec_o(1, 1),
            spec_p(1),
            Step::Close,
            Step::Close,
        ],
        // So is one that comes back after a part without it.
        spec_nest(seq![seq![7u64], seq![], seq![7u64]]) == seq![
            spec_o(0, 0),
            spec_p(0),
            Step::Close,
            spec_p(1),
            spec_o(2, 0),
            spec_p(2),
            Step::Close,
        ],
        // And one that stands twice in a path.
        spec_nest(seq![seq![5u64, 5], seq![5u64]]) == seq![
            spec_o(0, 0),
            spec_o(0, 1),
            spec_p(0),
            Step::Close,
            spec_p(1),
            Step::Close,
        ],
{
    assert(spec_nest(seq![]) == Seq::<Step>::empty()) by (compute);
    assert(spec_nest(seq![seq![]]) == seq![spec_p(0)]) by (compute);
    assert(spec_nest(seq![seq![1u64, 2], seq![1u64, 3]]) == seq![
        spec_o(0, 0),
        spec_o(0, 1),
        spec_p(0),
        Step::Close,
        spec_o(1, 1),
        spec_p(1),
        Step::Close,
        Step::Close,
    ]) by (compute);
    assert(spec_nest(seq![seq![1u64, 2], seq![1u64, 2]]) == seq![
        spec_o(0, 0),
        spec_o(0, 1),
        spec_p(0),
        spec_p(1),
        Step::Close,
        Step::Close,
    ]) by (compute);
    assert(spec_nest(seq![seq![1u64, 2], seq![3u64, 2]]) == seq![
        spec_o(0, 0),
        spec_o(0, 1),
        spec_p(0),
        Step::Close,
        Step::Close,
        spec_o(1, 0),
        spec_o(1, 1),
        spec_p(1),
        Step::Close,
        Step::Close,
    ]) by (compute);
    assert(spec_nest(seq![seq![7u64], seq![], seq![7u64]]) == seq![
        spec_o(0, 0),
        spec_p(0),
        Step::Close,
        spec_p(1),
        spec_o(2, 0),
        spec_p(2),
        Step::Close,
    ]) by (compute);
    assert(spec_nest(seq![seq![5u64, 5], seq![5u64]]) == seq![
        spec_o(0, 0),
        spec_o(0, 1),
        spec_p(0),
        Step::Close,
        spec_p(1),
        Step::Close,
    ]) by (compute);
}

} // verus!
