// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What of the network map is drawn (D1290, D1291, D1292): the nodes near the
//! chosen ones, the rooms inside a space's outline, one line for each two
//! people, and how large a space is with its rooms.
//!
//! Component 216 of [verification.md](../../../docs/verification.md),
//! properties MV-1 to MV-5. Nodes are numbers from 0, as the shell lists them.
//! [`network_map`](crate::network_map) decides which nodes and edges there are.
//!
//! - [`reached`]: the nodes within some steps of the chosen ones;
//! - [`shown_nodes`]: the same for the map's filter, where choosing none shows
//!   all;
//! - [`merged_ties`]: one tie for each two people;
//! - [`chat_as`] and [`line_as`]: whether a direct chat is a line, a room or
//!   left out;
//! - [`marks_after`]: what is chosen and hidden after the user picked a node;
//! - [`size_with`]: the members of a space and of what is in it;
//! - [`busiest`]: which of several direct chats with a person opens.
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]

use vstd::prelude::*;
use vstd::slice::slice_to_vec;

verus! {

/// What a node lets through.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pass {
    /// What is connected to it is one step further.
    Through,
    /// It is shown, but leads no further unless it was chosen: an own account
    /// is connected to everything.
    End,
    /// It is never shown: the user hid it.
    Never,
}

/// A connection of two nodes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Link {
    /// Where it begins.
    pub from: u32,
    /// Where it ends.
    pub to: u32,
}

/// Something between two people: messages of a direct chat, replies, mentions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tie {
    /// One of the two.
    pub a: u32,
    /// The other.
    pub b: u32,
    /// How much there is between them.
    pub weight: u64,
}

/// How the map shows direct chats.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Directs {
    /// As a line between those who are in them.
    Lines,
    /// As rooms.
    Rooms,
    /// Not at all.
    Hidden,
}

/// Up to how many people a direct chat is a line for each two of them. One with
/// more is drawn as the room it is.
pub const LINE_PEOPLE: usize = 4;

/// Whether `link` leads from `m` to `n`, or `both` ways.
pub open spec fn spec_leads(link: Link, m: int, n: int, both: bool) -> bool {
    ||| link.from == m && link.to == n
    ||| both && link.from == n && link.to == m
}

/// MV-1. Whether what is connected to `m` counts as one step from it.
pub open spec fn spec_opens(nodes: Seq<Pass>, start: Seq<u32>, m: int) -> bool {
    match nodes[m] {
        Pass::Through => true,
        Pass::End => exists|i: int| 0 <= i < start.len() && start[i] == m,
        Pass::Never => false,
    }
}

/// MV-1. Whether `n` is a chosen node, or at most `steps` connections from one
/// over nodes that let through.
pub open spec fn spec_reached(
    nodes: Seq<Pass>,
    links: Seq<Link>,
    start: Seq<u32>,
    both: bool,
    steps: nat,
    n: int,
) -> bool
    decreases steps,
{
    &&& 0 <= n < nodes.len()
    &&& nodes[n] != Pass::Never
    &&& if steps == 0 {
        exists|i: int| 0 <= i < start.len() && start[i] == n
    } else {
        ||| spec_reached(nodes, links, start, both, (steps - 1) as nat, n)
        ||| exists|i: int, m: int|
            0 <= i < links.len() && #[trigger] spec_leads(links[i], m, n, both) && spec_reached(
                nodes,
                links,
                start,
                both,
                (steps - 1) as nat,
                m,
            ) && spec_opens(nodes, start, m)
    }
}

/// Whether one of the first `upto` links leads to `n` from a node reached in
/// `steps`.
spec fn spec_led(
    nodes: Seq<Pass>,
    links: Seq<Link>,
    start: Seq<u32>,
    both: bool,
    steps: nat,
    upto: int,
    n: int,
) -> bool {
    exists|i: int, m: int|
        0 <= i < upto && #[trigger] spec_leads(links[i], m, n, both) && spec_reached(
            nodes,
            links,
            start,
            both,
            steps,
            m,
        ) && spec_opens(nodes, start, m)
}

/// Whether `n` is chosen.
fn is_chosen(start: &[u32], n: usize) -> (r: bool)
    ensures
        r == exists|i: int| 0 <= i < start.len() && start[i] == n,
{
    let mut i: usize = 0;
    while i < start.len()
        invariant
            i <= start.len(),
            forall|j: int| 0 <= j < i ==> start[j] != n,
        decreases start.len() - i,
    {
        if start[i] as usize == n {
            return true;
        }
        i += 1;
    }
    false
}

/// MV-1. Which of `nodes` are at most `steps` connections from a node of
/// `start`. A link leads `both` ways, or from a space to what is in it. A
/// number that is no node changes nothing.
pub fn reached(nodes: &[Pass], links: &[Link], start: &[u32], both: bool, steps: u32) -> (shown:
    Vec<bool>)
    ensures
        shown.len() == nodes.len(),
        forall|n: int|
            0 <= n < nodes.len() ==> shown[n] == spec_reached(
                nodes@,
                links@,
                start@,
                both,
                steps as nat,
                n,
            ),
        forall|n: int| 0 <= n < nodes.len() && nodes[n] == Pass::Never ==> !#[trigger] shown[n],
        forall|i: int|
            0 <= i < start.len() && (#[trigger] start[i]) < nodes.len() && nodes[start[i] as int]
                != Pass::Never ==> shown[start[i] as int],
{
    let count = nodes.len();
    let mut opens: Vec<bool> = Vec::new();
    let mut shown: Vec<bool> = Vec::new();
    let mut n: usize = 0;
    while n < count
        invariant
            count == nodes.len(),
            n <= count,
            opens.len() == n,
            shown.len() == n,
            forall|k: int| 0 <= k < n ==> opens[k] == spec_opens(nodes@, start@, k),
            forall|k: int|
                0 <= k < n ==> shown[k] == spec_reached(nodes@, links@, start@, both, 0, k),
        decreases count - n,
    {
        let chosen = is_chosen(start, n);
        let (open, seen) = match nodes[n] {
            Pass::Through => (true, chosen),
            Pass::End => (chosen, chosen),
            Pass::Never => (false, false),
        };
        opens.push(open);
        shown.push(seen);
        n += 1;
    }
    let mut step: u32 = 0;
    while step < steps
        invariant
            count == nodes.len(),
            step <= steps,
            opens.len() == count,
            shown.len() == count,
            forall|k: int| 0 <= k < count ==> opens[k] == spec_opens(nodes@, start@, k),
            forall|k: int|
                0 <= k < count ==> shown[k] == spec_reached(
                    nodes@,
                    links@,
                    start@,
                    both,
                    step as nat,
                    k,
                ),
        decreases steps - step,
    {
        shown = one_further(nodes, links, Ghost(start@), both, Ghost(step as nat), &opens, &shown);
        step += 1;
    }
    proof {
        assert forall|i: int|
            0 <= i < start.len() && (#[trigger] start[i]) < nodes.len() && nodes[start[i] as int]
                != Pass::Never implies shown[start[i] as int] by {
            lemma_mv1_a_chosen_node_stays(nodes@, links@, start@, both, steps as nat, i);
        }
    }
    shown
}

/// `near`, with what one more connection leads to.
fn one_further(
    nodes: &[Pass],
    links: &[Link],
    Ghost(start): Ghost<Seq<u32>>,
    both: bool,
    Ghost(step): Ghost<nat>,
    opens: &[bool],
    near: &[bool],
) -> (shown: Vec<bool>)
    requires
        opens.len() == nodes.len(),
        near.len() == nodes.len(),
        forall|k: int| 0 <= k < nodes.len() ==> opens[k] == spec_opens(nodes@, start, k),
        forall|k: int|
            0 <= k < nodes.len() ==> near[k] == spec_reached(nodes@, links@, start, both, step, k),
    ensures
        shown.len() == nodes.len(),
        forall|k: int|
            0 <= k < nodes.len() ==> shown[k] == spec_reached(
                nodes@,
                links@,
                start,
                both,
                (step + 1) as nat,
                k,
            ),
{
    let count = nodes.len();
    let mut shown = slice_to_vec(near);
    let mut i: usize = 0;
    while i < links.len()
        invariant
            i <= links.len(),
            count == nodes.len(),
            opens.len() == count,
            near.len() == count,
            shown.len() == count,
            forall|k: int| 0 <= k < count ==> opens[k] == spec_opens(nodes@, start, k),
            forall|k: int|
                0 <= k < count ==> near[k] == spec_reached(nodes@, links@, start, both, step, k),
            forall|k: int|
                0 <= k < count ==> shown[k] == (nodes[k] != Pass::Never && (near[k] || spec_led(
                    nodes@,
                    links@,
                    start,
                    both,
                    step,
                    i as int,
                    k,
                ))),
        decreases links.len() - i,
    {
        let (from, to) = (links[i].from as usize, links[i].to as usize);
        let ghost before = shown@;
        if from < count && to < count {
            let forth = near[from] && opens[from] && !matches!(nodes[to], Pass::Never);
            let back = both && near[to] && opens[to] && !matches!(nodes[from], Pass::Never);
            if forth {
                shown.set(to, true);
            }
            if back {
                shown.set(from, true);
            }
        }
        proof {
            assert forall|k: int| 0 <= k < count implies shown[k] == (nodes[k] != Pass::Never && (
            near[k] || spec_led(nodes@, links@, start, both, step, i + 1, k))) by {
                if spec_led(nodes@, links@, start, both, step, i as int, k) {
                    assert(spec_led(nodes@, links@, start, both, step, i + 1, k));
                }
                if shown[k] && !before[k] {
                    if k == to as int && near[from as int] && opens[from as int] {
                        assert(spec_leads(links[i as int], from as int, k, both));
                    } else {
                        assert(spec_leads(links[i as int], to as int, k, both));
                    }
                    assert(spec_led(nodes@, links@, start, both, step, i + 1, k));
                }
                if spec_led(nodes@, links@, start, both, step, i + 1, k) && !spec_led(
                    nodes@,
                    links@,
                    start,
                    both,
                    step,
                    i as int,
                    k,
                ) {
                    let (j, m) = choose|j: int, m: int|
                        0 <= j < i + 1 && #[trigger] spec_leads(links[j], m, k, both)
                            && spec_reached(nodes@, links@, start, both, step, m) && spec_opens(
                            nodes@,
                            start,
                            m,
                        );
                    assert(j == i);
                }
            }
        }
        i += 1;
    }
    proof {
        assert forall|k: int| 0 <= k < count implies shown[k] == spec_reached(
            nodes@,
            links@,
            start,
            both,
            (step + 1) as nat,
            k,
        ) by {
            assert(((step + 1) as nat - 1) as nat == step);
        }
    }
    shown
}

/// MV-1. A chosen node is shown however few steps are taken, unless it is
/// hidden.
pub proof fn lemma_mv1_a_chosen_node_stays(
    nodes: Seq<Pass>,
    links: Seq<Link>,
    start: Seq<u32>,
    both: bool,
    steps: nat,
    i: int,
)
    requires
        0 <= i < start.len(),
        start[i] < nodes.len(),
        nodes[start[i] as int] != Pass::Never,
    ensures
        spec_reached(nodes, links, start, both, steps, start[i] as int),
    decreases steps,
{
    if steps > 0 {
        lemma_mv1_a_chosen_node_stays(nodes, links, start, both, (steps - 1) as nat, i);
    }
}

/// MV-1. More steps never take a node away.
pub proof fn lemma_mv1_further_shows_more(
    nodes: Seq<Pass>,
    links: Seq<Link>,
    start: Seq<u32>,
    both: bool,
    few: nat,
    many: nat,
    n: int,
)
    requires
        few <= many,
        spec_reached(nodes, links, start, both, few, n),
    ensures
        spec_reached(nodes, links, start, both, many, n),
    decreases many,
{
    if few < many {
        lemma_mv1_further_shows_more(nodes, links, start, both, few, (many - 1) as nat, n);
    }
}

/// MV-1. One connection from a node that lets through is one step.
pub proof fn lemma_mv1_one_step(
    nodes: Seq<Pass>,
    links: Seq<Link>,
    start: Seq<u32>,
    both: bool,
    steps: nat,
    i: int,
    m: int,
    n: int,
)
    requires
        0 <= i < links.len(),
        0 <= n < nodes.len(),
        nodes[n] != Pass::Never,
        spec_leads(links[i], m, n, both),
        spec_opens(nodes, start, m),
        spec_reached(nodes, links, start, both, steps, m),
    ensures
        spec_reached(nodes, links, start, both, steps + 1, n),
{
    assert((steps + 1 - 1) as nat == steps);
}

/// MV-1 in values: account 0 is in rooms 1 and 2, person 3 in room 1, person 4
/// in room 2. Choosing room 1 shows the account and person 3, and no number of
/// steps leads through the account to room 2. Choosing the account does.
pub proof fn lemma_mv1_in_values()
    ensures
        ({
            let nodes = seq![Pass::End, Pass::Through, Pass::Through, Pass::Through, Pass::Through];
            let links = seq![
                Link { from: 0, to: 1 },
                Link { from: 0, to: 2 },
                Link { from: 3, to: 1 },
                Link { from: 4, to: 2 },
            ];
            &&& spec_reached(nodes, links, seq![1u32], true, 1, 0)
            &&& spec_reached(nodes, links, seq![1u32], true, 1, 1)
            &&& spec_reached(nodes, links, seq![1u32], true, 1, 3)
            &&& !spec_reached(nodes, links, seq![1u32], true, 2, 2)
            &&& !spec_reached(nodes, links, seq![1u32], true, 2, 4)
            &&& spec_reached(nodes, links, seq![0u32], true, 1, 2)
            &&& !spec_reached(
                nodes,
                links,
                seq![0u32],
                true,
                1,
                4,
            )
            // Down only: nothing leads from the room back to the account.
            &&& !spec_reached(nodes, links, seq![1u32], false, 1, 0)
        }),
{
    let nodes = seq![Pass::End, Pass::Through, Pass::Through, Pass::Through, Pass::Through];
    let links = seq![
        Link { from: 0, to: 1 },
        Link { from: 0, to: 2 },
        Link { from: 3, to: 1 },
        Link { from: 4, to: 2 },
    ];
    let (room, account) = (seq![1u32], seq![0u32]);
    assert(room[0] == 1 && account[0] == 0);
    assert(spec_reached(nodes, links, room, true, 0, 1));
    assert(spec_reached(nodes, links, account, true, 0, 0));
    lemma_mv1_one_step(nodes, links, room, true, 0, 0, 1, 0);
    lemma_mv1_one_step(nodes, links, room, true, 0, 2, 1, 3);
    lemma_mv1_one_step(nodes, links, account, true, 0, 1, 0, 2);
    assert(!spec_opens(nodes, room, 0));
    reveal_with_fuel(spec_reached, 3);
    assert(forall|m: int| #[trigger] spec_reached(nodes, links, room, true, 0, m) ==> m == 1);
    assert(forall|m: int| #[trigger]
        spec_reached(nodes, links, room, true, 1, m) ==> m == 0 || m == 1 || m == 3);
    assert(forall|m: int| #[trigger] spec_reached(nodes, links, account, true, 0, m) ==> m == 0);
    assert(forall|m: int| #[trigger] spec_reached(nodes, links, room, false, 0, m) ==> m == 1);
}

/// MV-1. Which of `nodes` the map shows: with nothing chosen, all but the hidden
/// ones, and else what is at most `steps` connections from what is chosen.
pub fn shown_nodes(nodes: &[Pass], links: &[Link], chosen: &[u32], steps: u32) -> (shown: Vec<bool>)
    ensures
        shown.len() == nodes.len(),
        forall|n: int| 0 <= n < nodes.len() && nodes[n] == Pass::Never ==> !#[trigger] shown[n],
        chosen.len() == 0 ==> forall|n: int|
            0 <= n < nodes.len() ==> #[trigger] shown[n] == (nodes[n] != Pass::Never),
        chosen.len() > 0 ==> forall|n: int|
            0 <= n < nodes.len() ==> #[trigger] shown[n] == spec_reached(
                nodes@,
                links@,
                chosen@,
                true,
                steps as nat,
                n,
            ),
{
    if !chosen.is_empty() {
        return reached(nodes, links, chosen, true, steps);
    }
    let mut shown: Vec<bool> = Vec::new();
    let mut n: usize = 0;
    while n < nodes.len()
        invariant
            n <= nodes.len(),
            shown.len() == n,
            forall|k: int| 0 <= k < n ==> #[trigger] shown[k] == (nodes[k] != Pass::Never),
        decreases nodes.len() - n,
    {
        shown.push(!matches!(nodes[n], Pass::Never));
        n += 1;
    }
    shown
}

/// What a room is in the map.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DrawnAs {
    /// A node, as any room.
    Room,
    /// A line between each two of its people.
    Lines,
    /// Nothing.
    Nothing,
}

/// What the map knows of a room before its graph is made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Chat {
    /// Whether it is a direct chat.
    pub direct: bool,
    /// How many are in it, as its server says.
    pub members: u64,
    /// How many of them the map knows by themselves, the own accounts among
    /// them.
    pub known: usize,
}

/// MV-2. What a room is where the user wants direct chats as `directs` says.
/// It may be lines only where people are drawn.
pub open spec fn spec_chat_as(directs: Directs, people_drawn: bool, chat: Chat) -> DrawnAs {
    if !chat.direct {
        DrawnAs::Room
    } else {
        match directs {
            Directs::Hidden => DrawnAs::Nothing,
            Directs::Rooms => DrawnAs::Room,
            Directs::Lines => if people_drawn && 2 <= chat.known <= LINE_PEOPLE && chat.members
                <= LINE_PEOPLE {
                DrawnAs::Lines
            } else {
                DrawnAs::Room
            },
        }
    }
}

/// MV-2. What a room is: a direct chat of two to four people lines between
/// them, where the user wants lines and people are drawn. One with more people
/// is the room it is, however few of them the map knows, and so is one in which
/// it knows only one: there is nobody to draw a line to.
pub fn chat_as(directs: Directs, people_drawn: bool, chat: Chat) -> (drawn: DrawnAs)
    ensures
        drawn == spec_chat_as(directs, people_drawn, chat),
        // Only where the user wants none is a room left out, and only a direct
        // chat.
        drawn is Nothing <==> chat.direct && directs is Hidden,
        !chat.direct || !people_drawn || chat.members > 4 || chat.known > 4 || chat.known < 2 ==> !(
        drawn is Lines),
        chat.direct && directs is Lines && people_drawn && chat.members == 2 && chat.known == 2
            ==> drawn is Lines,
{
    if !chat.direct {
        return DrawnAs::Room;
    }
    match directs {
        Directs::Hidden => DrawnAs::Nothing,
        Directs::Rooms => DrawnAs::Room,
        Directs::Lines => if people_drawn && 2 <= chat.known && chat.known <= LINE_PEOPLE
            && chat.members <= LINE_PEOPLE as u64 {
            DrawnAs::Lines
        } else {
            DrawnAs::Room
        },
    }
}

/// MV-6. What a chat that may be lines becomes once the limits have said who is
/// drawn: of the `known` people in it the user hid `hidden`, and `drawn` have a
/// node.
pub open spec fn spec_line_as(known: int, hidden: int, drawn: int) -> DrawnAs {
    if drawn >= 2 {
        DrawnAs::Lines
    } else if known - hidden >= 2 {
        DrawnAs::Room
    } else {
        DrawnAs::Nothing
    }
}

/// MV-6. What a chat that may be lines becomes: lines between those who have a
/// node. Where a limit left fewer than two it is a room after all, so that no
/// limit makes a chat vanish. Where the user hid them it goes with them.
pub fn line_as(known: usize, hidden: usize, drawn: usize) -> (r: DrawnAs)
    ensures
        r == spec_line_as(known as int, hidden as int, drawn as int),
        hidden == 0 && known >= 2 ==> !(r is Nothing),
        r is Lines ==> drawn >= 2,
        known == 2 && hidden == 1 && drawn <= 1 ==> r is Nothing,
{
    if drawn >= 2 {
        DrawnAs::Lines
    } else if known >= hidden && known - hidden >= 2 {
        DrawnAs::Room
    } else {
        DrawnAs::Nothing
    }
}

/// Whether the user chose or hid a node.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Marks {
    /// The map is narrowed to it, and maybe to others.
    pub chosen: bool,
    /// It is never shown.
    pub hidden: bool,
}

/// What the user does with a node.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    /// Chooses it, or takes it back out of what is chosen.
    Choose,
    /// Hides it.
    Hide,
    /// Asks to see it, as "Show in network map" does.
    See,
}

/// MV-7. What a node is marked as after the user picked it. `narrowed` says
/// whether anything at all is chosen.
pub open spec fn spec_marks_after(pick: Pick, now: Marks, narrowed: bool) -> Marks {
    match pick {
        Pick::Choose => Marks { chosen: !now.chosen, hidden: now.hidden && now.chosen },
        Pick::Hide => Marks { chosen: false, hidden: true },
        Pick::See => Marks { chosen: now.chosen || narrowed, hidden: false },
    }
}

/// MV-7. What a node is marked as after the user picked it: it is never both
/// chosen and hidden, and one that the user asks to see joins what is chosen
/// only where something is, as the map shows everything else.
pub fn marks_after(pick: Pick, now: Marks, narrowed: bool) -> (marks: Marks)
    ensures
        marks == spec_marks_after(pick, now, narrowed),
        !(marks.chosen && marks.hidden),
        pick is See && !narrowed && !now.chosen ==> !marks.chosen && !marks.hidden,
        pick is See && narrowed ==> marks.chosen,
        pick is Choose ==> marks.chosen != now.chosen,
{
    match pick {
        Pick::Choose => Marks { chosen: !now.chosen, hidden: now.hidden && now.chosen },
        Pick::Hide => Marks { chosen: false, hidden: true },
        Pick::See => Marks { chosen: now.chosen || narrowed, hidden: false },
    }
}

/// Whether `t` comes before `u`, by its first person and then its second.
pub open spec fn spec_before(t: Tie, u: Tie) -> bool {
    t.a < u.a || (t.a == u.a && t.b < u.b)
}

/// MV-3. Whether `t` is between `a` and `b`, whichever of them it names first.
pub open spec fn spec_between(t: Tie, a: u32, b: u32) -> bool {
    (t.a == a && t.b == b) || (t.a == b && t.b == a)
}

/// MV-3. What all of `ties` between `a` and `b` weigh together.
pub open spec fn spec_weight(ties: Seq<Tie>, a: u32, b: u32) -> int
    decreases ties.len(),
{
    if ties.len() == 0 {
        0
    } else {
        spec_weight(ties.drop_last(), a, b) + if spec_between(ties.last(), a, b) {
            ties.last().weight as int
        } else {
            0
        }
    }
}

/// `n`, or the most that fits.
pub open spec fn spec_fits(n: int) -> int {
    if n > u64::MAX {
        u64::MAX as int
    } else {
        n
    }
}

/// MV-3. Whether `merged` says of `ties` what there is between each two people,
/// once.
pub open spec fn spec_merged(ties: Seq<Tie>, merged: Seq<Tie>) -> bool {
    &&& forall|i: int, j: int|
        0 <= i < j < merged.len() ==> spec_before(#[trigger] merged[i], #[trigger] merged[j])
    &&& forall|i: int|
        0 <= i < merged.len() ==> (#[trigger] merged[i]).a < merged[i].b && merged[i].weight > 0
            && merged[i].weight == spec_fits(spec_weight(ties, merged[i].a, merged[i].b))
    &&& forall|a: u32, b: u32|
        a < b && #[trigger] spec_weight(ties, a, b) > 0 ==> exists|i: int|
            0 <= i < merged.len() && (#[trigger] merged[i]).a == a && merged[i].b == b
}

/// Where `tie` belongs in `merged`: the first place that is not before it.
fn place_in(merged: &[Tie], a: u32, b: u32) -> (at: usize)
    requires
        forall|i: int, j: int|
            0 <= i < j < merged.len() ==> spec_before(#[trigger] merged[i], #[trigger] merged[j]),
    ensures
        at <= merged.len(),
        forall|i: int| 0 <= i < at ==> spec_before(#[trigger] merged[i], Tie { a, b, weight: 0 }),
        forall|i: int|
            at <= i < merged.len() ==> !spec_before(#[trigger] merged[i], Tie { a, b, weight: 0 }),
{
    let (mut low, mut high) = (0usize, merged.len());
    while low < high
        invariant
            low <= high <= merged.len(),
            forall|i: int, j: int|
                0 <= i < j < merged.len() ==> spec_before(
                    #[trigger] merged[i],
                    #[trigger] merged[j],
                ),
            forall|i: int|
                0 <= i < low ==> spec_before(#[trigger] merged[i], Tie { a, b, weight: 0 }),
            forall|i: int|
                high <= i < merged.len() ==> !spec_before(
                    #[trigger] merged[i],
                    Tie { a, b, weight: 0 },
                ),
        decreases high - low,
    {
        let middle = low + (high - low) / 2;
        let tie = merged[middle];
        if tie.a < a || (tie.a == a && tie.b < b) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

/// MV-3. One tie for each two people of `ties`, with what all of theirs weigh
/// together, sorted by person. Nobody has one with themselves, and what weighs
/// nothing is none.
pub fn merged_ties(ties: &[Tie]) -> (merged: Vec<Tie>)
    ensures
        spec_merged(ties@, merged@),
{
    let mut merged: Vec<Tie> = Vec::new();
    let mut n: usize = 0;
    while n < ties.len()
        invariant
            n <= ties.len(),
            spec_merged(ties@.take(n as int), merged@),
        decreases ties.len() - n,
    {
        let tie = ties[n];
        let ghost done = ties@.take(n as int);
        let ghost more = ties@.take(n + 1);
        proof {
            assert(more.drop_last() =~= done);
            assert(more.last() == tie);
            assert(forall|a: u32, b: u32| #[trigger]
                spec_weight(more, a, b) == spec_weight(done, a, b) + if spec_between(tie, a, b) {
                    tie.weight as int
                } else {
                    0
                });
        }
        if tie.a != tie.b && tie.weight > 0 {
            let (a, b) = if tie.a < tie.b {
                (tie.a, tie.b)
            } else {
                (tie.b, tie.a)
            };
            let at = place_in(&merged, a, b);
            let ghost was = merged@;
            proof {
                lemma_weight_is_no_less_than_none(done, a, b);
            }
            if at < merged.len() && merged[at].a == a && merged[at].b == b {
                let weight = merged[at].weight.saturating_add(tie.weight);
                merged.set(at, Tie { a, b, weight });
            } else {
                proof {
                    assert forall|i: int| 0 <= i < was.len() implies !((#[trigger] was[i]).a == a
                        && was[i].b == b) by {
                        if i > at {
                            assert(spec_before(was[at as int], was[i]));
                        }
                    }
                    assert(spec_weight(done, a, b) == 0);
                }
                merged.insert(at, Tie { a, b, weight: tie.weight });
            }
            proof {
                lemma_put_in(done, more, was, merged@, tie, at as int);
            }
        } else {
            proof {
                assert forall|a: u32, b: u32| a < b implies #[trigger] spec_weight(more, a, b)
                    == spec_weight(done, a, b) by {}
                assert forall|i: int| 0 <= i < merged.len() implies (#[trigger] merged[i]).weight
                    == spec_fits(spec_weight(more, merged[i].a, merged[i].b)) by {}
            }
        }
        n += 1;
    }
    proof {
        assert(ties@.take(n as int) =~= ties@);
    }
    merged
}

proof fn lemma_weight_is_no_less_than_none(ties: Seq<Tie>, a: u32, b: u32)
    ensures
        spec_weight(ties, a, b) >= 0,
    decreases ties.len(),
{
    if ties.len() > 0 {
        lemma_weight_is_no_less_than_none(ties.drop_last(), a, b);
    }
}

/// One tie more, put in at its place, keeps the order.
proof fn lemma_stays_sorted(was: Seq<Tie>, now: Seq<Tie>, key: Tie, at: int, found: bool)
    requires
        forall|i: int, j: int|
            0 <= i < j < was.len() ==> spec_before(#[trigger] was[i], #[trigger] was[j]),
        0 <= at <= was.len(),
        0 <= at < now.len(),
        now[at].a == key.a && now[at].b == key.b,
        forall|i: int| 0 <= i < at ==> spec_before(#[trigger] was[i], key),
        forall|i: int| at <= i < was.len() ==> !spec_before(#[trigger] was[i], key),
        found == (at < was.len() && was[at].a == key.a && was[at].b == key.b),
        found ==> now == was.update(at, now[at]),
        !found ==> now == was.insert(at, now[at]),
    ensures
        forall|i: int, j: int|
            0 <= i < j < now.len() ==> spec_before(#[trigger] now[i], #[trigger] now[j]),
{
    assert forall|i: int, j: int| 0 <= i < j < now.len() implies spec_before(
        #[trigger] now[i],
        #[trigger] now[j],
    ) by {
        if !found {
            if j < at {
                assert(spec_before(was[i], was[j]));
            } else if i > at {
                assert(spec_before(was[i - 1], was[j - 1]));
            } else if i == at {
                let later = was[j - 1];
                if at < was.len() && j - 1 > at {
                    assert(spec_before(was[at], later));
                }
                assert(!spec_before(later, key));
            }
        }
    }
}

/// One tie more, put in at its place, keeps what MV-3 says.
proof fn lemma_put_in(
    done: Seq<Tie>,
    more: Seq<Tie>,
    was: Seq<Tie>,
    now: Seq<Tie>,
    tie: Tie,
    at: int,
)
    requires
        spec_merged(done, was),
        tie.a != tie.b,
        tie.weight > 0,
        forall|a: u32, b: u32| #[trigger]
            spec_weight(more, a, b) == spec_weight(done, a, b) + if spec_between(tie, a, b) {
                tie.weight as int
            } else {
                0
            },
        0 <= at <= was.len(),
        ({
            let (a, b) = if tie.a < tie.b {
                (tie.a, tie.b)
            } else {
                (tie.b, tie.a)
            };
            let key = Tie { a, b, weight: 0 };
            &&& forall|i: int| 0 <= i < at ==> spec_before(#[trigger] was[i], key)
            &&& forall|i: int| at <= i < was.len() ==> !spec_before(#[trigger] was[i], key)
            &&& if at < was.len() && was[at].a == a && was[at].b == b {
                now == was.update(
                    at,
                    Tie { a, b, weight: spec_fits(was[at].weight + tie.weight) as u64 },
                )
            } else {
                &&& spec_weight(done, a, b) == 0
                &&& now == was.insert(at, Tie { a, b, weight: tie.weight })
            }
        }),
    ensures
        spec_merged(more, now),
{
    let (a, b) = if tie.a < tie.b {
        (tie.a, tie.b)
    } else {
        (tie.b, tie.a)
    };
    let found = at < was.len() && was[at].a == a && was[at].b == b;
    assert(now[at].a == a && now[at].b == b);
    lemma_stays_sorted(was, now, Tie { a, b, weight: 0 }, at, found);
    assert forall|i: int| 0 <= i < now.len() implies (#[trigger] now[i]).a < now[i].b
        && now[i].weight > 0 && now[i].weight == spec_fits(
        spec_weight(more, now[i].a, now[i].b),
    ) by {
        if i != at {
            let old = if found || i < at {
                i
            } else {
                i - 1
            };
            assert(now[i] == was[old]);
            assert(spec_before(now[i], now[at]) || spec_before(now[at], now[i]));
        }
    }
    assert forall|x: u32, y: u32| x < y && #[trigger] spec_weight(more, x, y) > 0 implies exists|
        i: int,
    |
        0 <= i < now.len() && (#[trigger] now[i]).a == x && now[i].b == y by {
        if x != a || y != b {
            assert(spec_weight(done, x, y) > 0);
            let old = choose|i: int|
                0 <= i < was.len() && (#[trigger] was[i]).a == x && was[i].b == y;
            let new = if found || old < at {
                old
            } else {
                old + 1
            };
            assert(now[new] == was[old]);
        }
    }
}

/// MV-3 in values: two ties between 2 and 7, one each way round, are one; one
/// of 5 with themselves is none.
pub proof fn lemma_mv3_in_values(merged: Seq<Tie>)
    requires
        spec_merged(
            seq![
                Tie { a: 7, b: 2, weight: 3 },
                Tie { a: 5, b: 5, weight: 9 },
                Tie { a: 2, b: 7, weight: 4 },
                Tie { a: 1, b: 9, weight: 1 },
            ],
            merged,
        ),
    ensures
        merged =~= seq![Tie { a: 1, b: 9, weight: 1 }, Tie { a: 2, b: 7, weight: 7 }],
{
    let ties = seq![
        Tie { a: 7, b: 2, weight: 3 },
        Tie { a: 5, b: 5, weight: 9 },
        Tie { a: 2, b: 7, weight: 4 },
        Tie { a: 1, b: 9, weight: 1 },
    ];
    reveal_with_fuel(spec_weight, 5);
    assert(ties.drop_last().drop_last().drop_last().drop_last() =~= Seq::empty());
    assert forall|a: u32, b: u32| a < b implies #[trigger] spec_weight(ties, a, b) == if a == 2 && b
        == 7 {
        7int
    } else if a == 1 && b == 9 {
        1int
    } else {
        0int
    } by {}
    assert(spec_weight(ties, 1, 9) > 0);
    assert(spec_weight(ties, 2, 7) > 0);
    let one = choose|i: int|
        0 <= i < merged.len() && (#[trigger] merged[i]).a == 1 && merged[i].b == 9;
    let two = choose|i: int|
        0 <= i < merged.len() && (#[trigger] merged[i]).a == 2 && merged[i].b == 7;
    assert forall|i: int| 0 <= i < merged.len() && (#[trigger] merged[i]).a >= 0 implies i == one
        || i == two by {
        let t = merged[i];
        assert(spec_weight(ties, t.a, t.b) > 0);
        if i < one {
            assert(spec_before(merged[i], merged[one]));
        } else if i > one {
            assert(spec_before(merged[one], merged[i]));
        }
        if i < two {
            assert(spec_before(merged[i], merged[two]));
        } else if i > two {
            assert(spec_before(merged[two], merged[i]));
        }
    }
    if two < one {
        assert(spec_before(merged[two], merged[one]));
    }
    assert(one < two);
    assert(merged[0].a >= 0);
    assert(two >= 1 ==> merged[two - 1].a >= 0);
    assert(merged[merged.len() - 1].a >= 0);
    assert(one == 0 && two == 1);
}

/// MV-4. What `parts` hold together.
pub open spec fn spec_sum(parts: Seq<u64>) -> int
    decreases parts.len(),
{
    if parts.len() == 0 {
        0
    } else {
        spec_sum(parts.drop_last()) + parts.last()
    }
}

/// MV-4. The members of a space, with those of `parts`, the rooms in it, where
/// they count. Somebody in several of them counts for each.
pub fn size_with(own: u64, parts: &[u64], count_parts: bool) -> (size: u64)
    ensures
        size == spec_fits(
            own + if count_parts {
                spec_sum(parts@)
            } else {
                0
            },
        ),
        size >= own,
        !count_parts || parts.len() == 0 ==> size == own,
{
    let mut size = own;
    if count_parts {
        let mut i: usize = 0;
        while i < parts.len()
            invariant
                i <= parts.len(),
                size >= own,
                size == spec_fits(own + spec_sum(parts@.take(i as int))),
                spec_sum(parts@.take(i as int)) >= 0,
            decreases parts.len() - i,
        {
            proof {
                assert(parts@.take(i + 1).drop_last() =~= parts@.take(i as int));
            }
            size = size.saturating_add(parts[i]);
            i += 1;
        }
        proof {
            assert(parts@.take(i as int) =~= parts@);
        }
    }
    size
}

/// MV-4 in values.
pub proof fn lemma_mv4_in_values()
    ensures
        spec_sum(seq![10u64, 20, 5]) == 35,
        spec_fits(u64::MAX + 1) == u64::MAX,
{
    let parts = seq![10u64, 20, 5];
    reveal_with_fuel(spec_sum, 4);
    assert(parts.drop_last().drop_last().drop_last() =~= Seq::empty());
}

/// A direct chat with a person.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct With {
    /// How many people are in it.
    pub people: usize,
    /// Its messages.
    pub messages: u64,
}

/// MV-5. Whether `a` opens rather than `b`: it has fewer people, or as many and
/// more messages.
pub open spec fn spec_rather(a: With, b: With) -> bool {
    a.people < b.people || (a.people == b.people && a.messages > b.messages)
}

/// MV-5. The one of several direct chats with a person that opens: the one with
/// the fewest others in it, of those the one with the most messages, and the
/// first of those with as many. None where there is none.
pub fn busiest(chats: &[With]) -> (at: Option<usize>)
    ensures
        at is None <==> chats.len() == 0,
        at is Some ==> at->0 < chats.len(),
        at is Some ==> forall|k: int|
            0 <= k < chats.len() ==> !spec_rather(#[trigger] chats[k], chats[at->0 as int]),
        at is Some ==> forall|k: int|
            0 <= k < at->0 ==> spec_rather(chats[at->0 as int], #[trigger] chats[k]),
{
    if chats.is_empty() {
        return None;
    }
    let mut best: usize = 0;
    for i in 1..chats.len()
        invariant
            best < chats.len(),
            best < i,
            forall|k: int| 0 <= k < i ==> !spec_rather(#[trigger] chats[k], chats[best as int]),
            forall|k: int| 0 <= k < best ==> spec_rather(chats[best as int], #[trigger] chats[k]),
    {
        let (new, old) = (chats[i], chats[best]);
        if new.people < old.people || (new.people == old.people && new.messages > old.messages) {
            best = i;
        }
    }
    Some(best)
}

/// MV-5 in values: a chat of two with 5 messages opens before one of three with
/// 500, and of two such with 8 the first.
pub proof fn lemma_mv5_in_values(chats: Seq<With>, at: int)
    requires
        chats =~= seq![
            With { people: 3, messages: 500 },
            With { people: 2, messages: 5 },
            With { people: 2, messages: 8 },
            With { people: 2, messages: 8 },
        ],
        0 <= at < chats.len(),
        forall|k: int| 0 <= k < chats.len() ==> !spec_rather(#[trigger] chats[k], chats[at]),
        forall|k: int| 0 <= k < at ==> spec_rather(chats[at], #[trigger] chats[k]),
    ensures
        at == 2,
{
    assert(chats[0].people == 3 && chats[1].messages == 5 && chats[2].messages == 8
        && chats[3].messages == 8);
}

} // verus!
