// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which HEIC and AVIF files are drawn: those whose main picture the decoding
//! process shows as the file means it (D856).
//!
//! Component 153 of [verification.md](../../../docs/verification.md),
//! "The decoding process", properties DC-14 to DC-18.
//!
//! Such a file holds many items: pictures, the tiles of a large one, maps of
//! how much can be seen through, depths, small copies. It says of each what it
//! is and what is done to it before it is shown. FFmpeg reads most of that and
//! passes over the rest without a word: the cut of a picture made of tiles, a
//! main picture it doesn't know, a second picture laid over the first. What
//! somebody cut away or covered would then be shown, and be sent.
//!
//! So the shell reads the items itself, and [`still_shape`] says whether
//! everything the file says of its main picture is something the program does.
//! Any other file is refused, and one that the user sends is asked about.
//! Nothing here makes a hostile file safe to read; that is the process's
//! confinement (DC-1).
use vstd::prelude::*;

verus! {

/// What an item of the file is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// A picture that is coded by itself, in HEVC or AV1.
    Coded,
    /// A picture that is put together from tiles of one size.
    Tiles,
    /// Anything else: a picture made from others in another way, one in
    /// another code, a text.
    Other,
}

/// What is done to a picture before it is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    /// Its edges are cut off.
    Cut,
    /// It is turned by quarters.
    Turn,
    /// It is mirrored.
    Mirror,
    /// Something that the file says a program has to know, and this one
    /// doesn't.
    Unknown,
}

/// One such thing, and which of the file's properties says it. Two with the
/// same number are the same in all.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// What is done.
    pub kind: StepKind,
    /// The property's place in the file.
    pub property: u32,
}

/// An item of the file.
pub struct Item {
    /// Its number.
    pub id: u32,
    /// What it is.
    pub kind: ItemKind,
    /// Whether its size is given, and before anything that is done to it.
    pub measured: bool,
    /// What is done to it, in the order the file gives.
    pub steps: Vec<Step>,
    /// Whether it says of another picture how much can be seen through.
    pub see_through: bool,
}

/// What one item has to do with others.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// It is made from them.
    MadeOf,
    /// It stands beside them, as a map of depths or of how much can be seen
    /// through.
    Beside,
    /// Its colours are multiplied already by how much can be seen through.
    Multiplied,
}

/// A reference from one item to others.
pub struct Link {
    /// What it says.
    pub kind: LinkKind,
    /// The number of the item that has it.
    pub from: u32,
    /// The numbers of the others, in order.
    pub to: Vec<u32>,
}

/// How a file's main picture is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// By itself.
    Plain,
    /// With an item that says how much of it can be seen through.
    SeeThrough,
}

/// DC-15. The place of a step in the only order that is drawn.
pub open spec fn spec_rank(kind: StepKind) -> int {
    match kind {
        StepKind::Cut => 0,
        StepKind::Turn => 1,
        StepKind::Mirror => 2,
        StepKind::Unknown => 3,
    }
}

/// DC-15. Whether these steps are done as they are given: each at most once,
/// cut before turned before mirrored, nothing unknown, and a cut only where
/// one can be made.
pub open spec fn spec_steps_done(steps: Seq<Step>, may_cut: bool) -> bool {
    &&& forall|i: int|
        0 <= i < steps.len() ==> steps[i].kind != StepKind::Unknown && (may_cut || (
        #[trigger] steps[i]).kind != StepKind::Cut)
    &&& forall|i: int, j: int|
        0 <= i < j < steps.len() ==> spec_rank((#[trigger] steps[i]).kind) < spec_rank(
            (#[trigger] steps[j]).kind,
        )
}

/// DC-14. Whether no two items have one number.
pub open spec fn spec_told_apart(items: Seq<Item>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < items.len() ==> (#[trigger] items[i]).id != (#[trigger] items[j]).id
}

/// DC-17. Whether `link` says that its item is how much can be seen through
/// `id`, perhaps among others.
pub open spec fn spec_uncovers(items: Seq<Item>, link: Link, id: u32) -> bool {
    &&& link.kind == LinkKind::Beside
    &&& link.to@.contains(id)
    &&& exists|a: int|
        0 <= a < items.len() && (#[trigger] items[a]).id == link.from && items[a].see_through
}

/// DC-16. Whether the item `id` is a tile that is drawn: a coded picture, to
/// which nothing is done and of which nothing can be seen through. Only the
/// tiles of a map of how much can be seen through may be such maps.
pub open spec fn spec_tile(items: Seq<Item>, links: Seq<Link>, id: u32, of_map: bool) -> bool {
    &&& exists|t: int|
        0 <= t < items.len() && (#[trigger] items[t]).id == id && items[t].kind == ItemKind::Coded
            && items[t].steps@.len() == 0 && (of_map || !items[t].see_through)
    &&& forall|k: int| 0 <= k < links.len() ==> !spec_uncovers(items, #[trigger] links[k], id)
}

/// DC-16. Whether the reference at `k` is the one that says what `item` is made
/// of, and names at least one tile and only tiles that are drawn.
pub open spec fn spec_tiled_by(items: Seq<Item>, links: Seq<Link>, item: Item, k: int) -> bool {
    &&& 0 <= k < links.len()
    &&& links[k].kind == LinkKind::MadeOf && links[k].from == item.id
    &&& links[k].to@.len() > 0
    &&& forall|t: int|
        0 <= t < links[k].to@.len() ==> spec_tile(
            items,
            links,
            #[trigger] links[k].to@[t],
            item.see_through,
        )
    &&& forall|other: int|
        0 <= other < links.len() && (#[trigger] links[other]).kind == LinkKind::MadeOf
            && links[other].from == item.id ==> other == k
}

/// DC-15, DC-16. Whether the program draws `item` as the file means it, but for
/// how much can be seen through.
pub open spec fn spec_drawn(items: Seq<Item>, links: Seq<Link>, item: Item) -> bool {
    item.measured && match item.kind {
        ItemKind::Coded => spec_steps_done(item.steps@, true),
        ItemKind::Tiles => spec_steps_done(item.steps@, false) && exists|k: int| #[trigger]
            spec_tiled_by(items, links, item, k),
        ItemKind::Other => false,
    }
}

/// DC-17. Whether `alpha` lies over `main` pixel for pixel: the same is done to
/// both, or nothing to `alpha` and no cut to `main`.
pub open spec fn spec_lies_over(alpha: Seq<Step>, main: Seq<Step>) -> bool {
    alpha =~= main || (alpha.len() == 0 && forall|i: int|
        0 <= i < main.len() ==> (#[trigger] main[i]).kind != StepKind::Cut)
}

/// DC-17. Whether the reference at `k` is the only one that says how much of
/// `main` can be seen through, and the program does what it says.
pub open spec fn spec_uncovered_by(items: Seq<Item>, links: Seq<Link>, main: Item, k: int) -> bool {
    &&& 0 <= k < links.len()
    &&& spec_uncovers(items, links[k], main.id)
    &&& links[k].to@.len() == 1
    &&& forall|other: int|
        0 <= other < links.len() && spec_uncovers(items, #[trigger] links[other], main.id) ==> other
            == k
    &&& exists|a: int|
        0 <= a < items.len() && (#[trigger] items[a]).id == links[k].from && items[a].see_through
            && spec_drawn(items, links, items[a]) && spec_lies_over(items[a].steps@, main.steps@)
}

/// DC-14. Whether the item at `m` is the main one and drawn: not itself a map
/// of how much can be seen through, and not multiplied by one.
pub open spec fn spec_main(items: Seq<Item>, links: Seq<Link>, main: u32, m: int) -> bool {
    &&& spec_told_apart(items)
    &&& 0 <= m < items.len()
    &&& items[m].id == main
    &&& !items[m].see_through
    &&& spec_drawn(items, links, items[m])
    &&& forall|k: int|
        0 <= k < links.len() ==> !((#[trigger] links[k]).kind == LinkKind::Multiplied
            && links[k].from == main)
}

/// DC-17. Whether nothing says how much of `main` can be seen through.
pub open spec fn spec_covered(items: Seq<Item>, links: Seq<Link>, main: u32) -> bool {
    forall|k: int| 0 <= k < links.len() ==> !spec_uncovers(items, #[trigger] links[k], main)
}

/// How the main picture of a file is drawn, or `None` for a file that is not:
/// something it says of that picture is nothing the program does.
///
/// - DC-14: the items have numbers of their own, and the main one is a picture
///   and neither a map of how much can be seen through nor multiplied by one.
/// - DC-15: it is coded by itself, or made of tiles; its size is given first;
///   and it is cut, turned and mirrored, each at most once and in this order.
///   One made of tiles is not cut.
/// - DC-16: its tiles are coded pictures to which nothing is done and of which
///   nothing can be seen through.
/// - DC-17: at most one item says how much of it can be seen through, and only
///   of this picture. That item is drawn too, and lies over it.
/// - DC-18: no precondition, no panic.
pub fn still_shape(items: &[Item], links: &[Link], main: u32) -> (shape: Option<Shape>)
    ensures
        shape == Some(Shape::Plain) <==> spec_covered(items@, links@, main) && exists|m: int|
         #[trigger]
            spec_main(items@, links@, main, m),
        shape == Some(Shape::SeeThrough) <==> exists|m: int, k: int| #[trigger]
            spec_main(items@, links@, main, m) && #[trigger] spec_uncovered_by(
                items@,
                links@,
                items@[m],
                k,
            ),
{
    if !told_apart(items) {
        return None;
    }
    let m = place(items, main)?;
    if items[m].see_through || is_multiplied(links, main) || !is_drawn(items, links, m) {
        assert forall|n: int| !spec_main(items@, links@, main, n) by {
            if 0 <= n < items.len() && items@[n].id == main {
                assert(n == m);
            }
        }
        return None;
    }
    assert(spec_main(items@, links@, main, m as int));
    assert forall|n: int| spec_main(items@, links@, main, n) implies n == m by {}
    let Some(k) = first_uncovering(items, links, main, 0) else {
        return Some(Shape::Plain);
    };
    assert(!spec_covered(items@, links@, main));
    let link = &links[k];
    let alone = first_uncovering(items, links, main, k + 1).is_none();
    if !alone || link.to.len() != 1 {
        return None;
    }
    let a = place(items, link.from)?;
    if items[a].see_through && is_drawn(items, links, a) && lies_over(
        items[a].steps.as_slice(),
        items[m].steps.as_slice(),
    ) {
        assert(spec_uncovered_by(items@, links@, items@[m as int], k as int));
        return Some(Shape::SeeThrough);
    }
    None
}

fn rank(kind: StepKind) -> (r: u8)
    ensures
        r as int == spec_rank(kind),
{
    match kind {
        StepKind::Cut => 0,
        StepKind::Turn => 1,
        StepKind::Mirror => 2,
        StepKind::Unknown => 3,
    }
}

fn steps_done(steps: &[Step], may_cut: bool) -> (r: bool)
    ensures
        r == spec_steps_done(steps@, may_cut),
{
    let mut i = 0;
    while i < steps.len()
        invariant
            i <= steps.len(),
            forall|a: int|
                0 <= a < i ==> steps@[a].kind != StepKind::Unknown && (may_cut || (
                #[trigger] steps@[a]).kind != StepKind::Cut),
            forall|a: int, b: int|
                0 <= a < b < i ==> spec_rank((#[trigger] steps@[a]).kind) < spec_rank(
                    (#[trigger] steps@[b]).kind,
                ),
        decreases steps.len() - i,
    {
        let kind = steps[i].kind;
        if rank(kind) == 3 || (!may_cut && rank(kind) == 0) {
            assert(steps@[i as int].kind == kind);
            return false;
        }
        if i > 0 && rank(steps[i - 1].kind) >= rank(kind) {
            assert(!(spec_rank(steps@[i - 1].kind) < spec_rank(steps@[i as int].kind)));
            return false;
        }
        i += 1;
    }
    true
}

/// The place of the item `id`.
fn place(items: &[Item], id: u32) -> (r: Option<usize>)
    ensures
        match r {
            Some(i) => i < items.len() && items@[i as int].id == id,
            None => forall|i: int| 0 <= i < items.len() ==> (#[trigger] items@[i]).id != id,
        },
{
    let mut i = 0;
    while i < items.len()
        invariant
            i <= items.len(),
            forall|a: int| 0 <= a < i ==> (#[trigger] items@[a]).id != id,
        decreases items.len() - i,
    {
        if items[i].id == id {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn told_apart(items: &[Item]) -> (r: bool)
    ensures
        r == spec_told_apart(items@),
{
    let mut i = 0;
    while i < items.len()
        invariant
            i <= items.len(),
            forall|a: int, b: int|
                0 <= a < b < i ==> (#[trigger] items@[a]).id != (#[trigger] items@[b]).id,
        decreases items.len() - i,
    {
        let mut a = 0;
        while a < i
            invariant
                a <= i < items.len(),
                forall|b: int| 0 <= b < a ==> (#[trigger] items@[b]).id != items@[i as int].id,
            decreases i - a,
        {
            if items[a].id == items[i].id {
                return false;
            }
            a += 1;
        }
        i += 1;
    }
    true
}

fn is_multiplied(links: &[Link], main: u32) -> (r: bool)
    ensures
        r == exists|k: int|
            0 <= k < links.len() && (#[trigger] links@[k]).kind == LinkKind::Multiplied
                && links@[k].from == main,
{
    let mut k = 0;
    while k < links.len()
        invariant
            k <= links.len(),
            forall|a: int|
                0 <= a < k ==> !((#[trigger] links@[a]).kind == LinkKind::Multiplied
                    && links@[a].from == main),
        decreases links.len() - k,
    {
        if matches!(links[k].kind, LinkKind::Multiplied) && links[k].from == main {
            return true;
        }
        k += 1;
    }
    false
}

fn names(to: &[u32], id: u32) -> (r: bool)
    ensures
        r == to@.contains(id),
{
    let mut i = 0;
    while i < to.len()
        invariant
            i <= to.len(),
            forall|a: int| 0 <= a < i ==> to@[a] != id,
        decreases to.len() - i,
    {
        if to[i] == id {
            return true;
        }
        i += 1;
    }
    false
}

fn uncovers(items: &[Item], link: &Link, id: u32) -> (r: bool)
    requires
        spec_told_apart(items@),
    ensures
        r == spec_uncovers(items@, *link, id),
{
    if !matches!(link.kind, LinkKind::Beside) || !names(link.to.as_slice(), id) {
        return false;
    }
    match place(items, link.from) {
        Some(a) => items[a].see_through,
        None => false,
    }
}

/// The first reference from `from` on that says how much of `id` can be seen
/// through.
fn first_uncovering(items: &[Item], links: &[Link], id: u32, from: usize) -> (r: Option<usize>)
    requires
        spec_told_apart(items@),
    ensures
        match r {
            Some(k) => from <= k < links.len() && spec_uncovers(items@, links@[k as int], id)
                && forall|a: int|
                from <= a < k ==> !spec_uncovers(items@, #[trigger] links@[a], id),
            None => forall|a: int|
                from <= a < links.len() ==> !spec_uncovers(items@, #[trigger] links@[a], id),
        },
{
    let mut k = from;
    while k < links.len()
        invariant
            from <= k,
            k <= links.len() || k == from,
            spec_told_apart(items@),
            forall|a: int| from <= a < k ==> !spec_uncovers(items@, #[trigger] links@[a], id),
        decreases links.len() - k,
    {
        if uncovers(items, &links[k], id) {
            return Some(k);
        }
        k += 1;
    }
    None
}

fn is_tile(items: &[Item], links: &[Link], id: u32, of_map: bool) -> (r: bool)
    requires
        spec_told_apart(items@),
    ensures
        r == spec_tile(items@, links@, id, of_map),
{
    let Some(t) = place(items, id) else {
        return false;
    };
    matches!(items[t].kind, ItemKind::Coded) && items[t].steps.is_empty() && (of_map
        || !items[t].see_through) && first_uncovering(items, links, id, 0).is_none()
}

/// The first reference from `from` on that says what `id` is made of.
fn first_made_of(links: &[Link], id: u32, from: usize) -> (r: Option<usize>)
    ensures
        match r {
            Some(k) => from <= k < links.len() && links@[k as int].kind == LinkKind::MadeOf
                && links@[k as int].from == id && forall|a: int|
                from <= a < k ==> !((#[trigger] links@[a]).kind == LinkKind::MadeOf
                    && links@[a].from == id),
            None => forall|a: int|
                from <= a < links.len() ==> !((#[trigger] links@[a]).kind == LinkKind::MadeOf
                    && links@[a].from == id),
        },
{
    let mut k = from;
    while k < links.len()
        invariant
            from <= k,
            k <= links.len() || k == from,
            forall|a: int|
                from <= a < k ==> !((#[trigger] links@[a]).kind == LinkKind::MadeOf
                    && links@[a].from == id),
        decreases links.len() - k,
    {
        if matches!(links[k].kind, LinkKind::MadeOf) && links[k].from == id {
            return Some(k);
        }
        k += 1;
    }
    None
}

fn is_tiled(items: &[Item], links: &[Link], m: usize) -> (r: bool)
    requires
        spec_told_apart(items@),
        m < items.len(),
    ensures
        r == exists|k: int| #[trigger] spec_tiled_by(items@, links@, items@[m as int], k),
{
    let id = items[m].id;
    let Some(k) = first_made_of(links, id, 0) else {
        return false;
    };
    if first_made_of(links, id, k + 1).is_some() || links[k].to.is_empty() {
        assert forall|n: int| !spec_tiled_by(items@, links@, items@[m as int], n) by {
            assert(links@[k as int].from == id);
        }
        return false;
    }
    let of_map = items[m].see_through;
    let mut t = 0;
    while t < links[k].to.len()
        invariant
            k < links.len(),
            m < items.len(),
            of_map == items@[m as int].see_through,
            id == items@[m as int].id,
            links@[k as int].kind == LinkKind::MadeOf,
            links@[k as int].from == id,
            spec_told_apart(items@),
            t <= links@[k as int].to.len(),
            forall|a: int|
                0 <= a < t ==> spec_tile(
                    items@,
                    links@,
                    #[trigger] links@[k as int].to@[a],
                    of_map,
                ),
        decreases links@[k as int].to.len() - t,
    {
        if !is_tile(items, links, links[k].to[t], of_map) {
            assert forall|n: int| !spec_tiled_by(items@, links@, items@[m as int], n) by {
                assert(!spec_tile(items@, links@, links@[k as int].to@[t as int], of_map));
                assert(links@[k as int].from == id);
            }
            return false;
        }
        t += 1;
    }
    assert(spec_tiled_by(items@, links@, items@[m as int], k as int));
    true
}

fn is_drawn(items: &[Item], links: &[Link], m: usize) -> (r: bool)
    requires
        spec_told_apart(items@),
        m < items.len(),
    ensures
        r == spec_drawn(items@, links@, items@[m as int]),
{
    let item = &items[m];
    item.measured && match item.kind {
        ItemKind::Coded => steps_done(item.steps.as_slice(), true),
        ItemKind::Tiles => steps_done(item.steps.as_slice(), false) && is_tiled(items, links, m),
        ItemKind::Other => false,
    }
}

fn is_one_step(a: Step, b: Step) -> (r: bool)
    ensures
        r == (a == b),
{
    rank(a.kind) == rank(b.kind) && a.property == b.property
}

fn lies_over(alpha: &[Step], main: &[Step]) -> (r: bool)
    ensures
        r == spec_lies_over(alpha@, main@),
{
    let bare = alpha.is_empty();
    if !bare && alpha.len() != main.len() {
        return false;
    }
    let mut i = 0;
    while i < main.len()
        invariant
            i <= main.len(),
            bare == (alpha.len() == 0),
            !bare ==> alpha.len() == main.len(),
            bare ==> forall|a: int| 0 <= a < i ==> (#[trigger] main@[a]).kind != StepKind::Cut,
            !bare ==> forall|a: int| 0 <= a < i ==> alpha@[a] == #[trigger] main@[a],
        decreases main.len() - i,
    {
        if bare {
            if rank(main[i].kind) == 0 {
                return false;
            }
        } else if !is_one_step(alpha[i], main[i]) {
            assert(alpha@[i as int] != main@[i as int]);
            return false;
        }
        i += 1;
    }
    true
}

/// DC-15. The steps that are done, in values: no other order, nothing twice,
/// nothing unknown, and no cut of a picture made of tiles.
pub proof fn lemma_dc15_steps_in_values(a: u32, b: u32, c: u32)
    ensures
        ({
            let cut = Step { kind: StepKind::Cut, property: a };
            let turn = Step { kind: StepKind::Turn, property: b };
            let mirror = Step { kind: StepKind::Mirror, property: c };
            let unknown = Step { kind: StepKind::Unknown, property: a };
            &&& spec_steps_done(seq![], false)
            &&& spec_steps_done(seq![cut, turn, mirror], true)
            &&& spec_steps_done(seq![turn, mirror], false)
            &&& spec_steps_done(seq![mirror], false)
            &&& !spec_steps_done(seq![cut], false)
            &&& !spec_steps_done(seq![turn, cut], true)
            &&& !spec_steps_done(seq![mirror, turn], true)
            &&& !spec_steps_done(seq![turn, turn], true)
            &&& !spec_steps_done(seq![unknown], true)
            &&& !spec_steps_done(seq![turn, unknown], true)
        }),
{
    let cut = Step { kind: StepKind::Cut, property: a };
    let turn = Step { kind: StepKind::Turn, property: b };
    let mirror = Step { kind: StepKind::Mirror, property: c };
    let unknown = Step { kind: StepKind::Unknown, property: a };
    assert(seq![cut][0].kind == StepKind::Cut);
    assert(seq![unknown][0].kind == StepKind::Unknown);
    assert(seq![turn, unknown][1].kind == StepKind::Unknown);
    assert(!(spec_rank(seq![turn, cut][0].kind) < spec_rank(seq![turn, cut][1].kind)));
    assert(!(spec_rank(seq![mirror, turn][0].kind) < spec_rank(seq![mirror, turn][1].kind)));
    assert(!(spec_rank(seq![turn, turn][0].kind) < spec_rank(seq![turn, turn][1].kind)));
}

/// DC-14, DC-15. What follows for a file that is drawn, without the
/// functions above: its main picture is one it has, coded or made of tiles, of
/// a known size, that nothing unknown is done to; and a picture made of tiles
/// is not cut.
pub proof fn lemma_dc14_what_a_drawn_file_is(items: Seq<Item>, links: Seq<Link>, main: u32, m: int)
    requires
        spec_main(items, links, main, m),
    ensures
        items[m].id == main && items[m].measured && !items[m].see_through,
        items[m].kind == ItemKind::Coded || items[m].kind == ItemKind::Tiles,
        items[m].steps@.len() <= 3,
        forall|i: int|
            0 <= i < items[m].steps@.len() ==> (#[trigger] items[m].steps@[i]).kind
                != StepKind::Unknown && (items[m].kind == ItemKind::Tiles
                ==> items[m].steps@[i].kind != StepKind::Cut),
        // No other item has its number.
        forall|n: int| 0 <= n < items.len() && (#[trigger] items[n]).id == main ==> n == m,
{
    let steps = items[m].steps@;
    if steps.len() > 3 {
        assert(spec_rank(steps[0].kind) < spec_rank(steps[1].kind));
        assert(spec_rank(steps[1].kind) < spec_rank(steps[2].kind));
        assert(spec_rank(steps[2].kind) < spec_rank(steps[3].kind));
        assert(steps[3].kind != StepKind::Unknown);
    }
}

/// DC-16. What follows for the tiles of a picture that is drawn, `item`,
/// without the functions above: one reference names them, there is one at
/// least, and each is a coded picture to which nothing is done, and no map
/// unless the picture is one itself.
pub proof fn lemma_dc16_what_drawn_tiles_are(items: Seq<Item>, links: Seq<Link>, item: Item)
    requires
        spec_drawn(items, links, item),
        item.kind == ItemKind::Tiles,
    ensures
        exists|k: int|
            0 <= k < links.len() && (#[trigger] links[k]).kind == LinkKind::MadeOf && links[k].from
                == item.id && links[k].to@.len() > 0,
        forall|k: int, l: int|
            0 <= k < links.len() && 0 <= l < links.len() && (#[trigger] links[k]).kind
                == LinkKind::MadeOf && (#[trigger] links[l]).kind == LinkKind::MadeOf
                && links[k].from == item.id && links[l].from == item.id ==> k == l,
        forall|k: int, id: u32|
            0 <= k < links.len() && links[k].kind == LinkKind::MadeOf && links[k].from == item.id
                && #[trigger] links[k].to@.contains(id) ==> exists|i: int|
                0 <= i < items.len() && (#[trigger] items[i]).id == id && items[i].kind
                    == ItemKind::Coded && items[i].steps@.len() == 0 && (items[i].see_through
                    ==> item.see_through),
{
    let one = choose|k: int| #[trigger] spec_tiled_by(items, links, item, k);
    assert forall|k: int, id: u32|
        0 <= k < links.len() && links[k].kind == LinkKind::MadeOf && links[k].from == item.id
            && #[trigger] links[k].to@.contains(id) implies exists|i: int|
        0 <= i < items.len() && (#[trigger] items[i]).id == id && items[i].kind == ItemKind::Coded
            && items[i].steps@.len() == 0 && (items[i].see_through ==> item.see_through) by {
        assert(k == one);
        let t = links[k].to@.index_of(id);
        assert(spec_tile(items, links, links[k].to@[t], item.see_through));
    }
}

/// DC-17. In values: a map lies over its picture where the same properties of
/// the file are done to both, or none to the map and no cut to the picture.
pub proof fn lemma_dc17_what_lies_over_in_values(a: u32, b: u32)
    requires
        a != b,
    ensures
        ({
            let cut = Step { kind: StepKind::Cut, property: a };
            let turn = Step { kind: StepKind::Turn, property: a };
            let other = Step { kind: StepKind::Turn, property: b };
            &&& spec_lies_over(seq![], seq![])
            &&& spec_lies_over(seq![], seq![turn])
            &&& spec_lies_over(seq![turn], seq![turn])
            &&& spec_lies_over(seq![cut], seq![cut])
            &&& !spec_lies_over(seq![], seq![cut])
            &&& !spec_lies_over(seq![], seq![cut, other])
            &&& !spec_lies_over(seq![turn], seq![])
            &&& !spec_lies_over(seq![other], seq![turn])
        }),
{
    let cut = Step { kind: StepKind::Cut, property: a };
    let turn = Step { kind: StepKind::Turn, property: a };
    let other = Step { kind: StepKind::Turn, property: b };
    assert(seq![cut][0].kind == StepKind::Cut);
    assert(seq![cut, other][0].kind == StepKind::Cut);
    assert(seq![other][0] != seq![turn][0]);
}

} // verus!
