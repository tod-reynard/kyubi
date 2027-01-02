// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What of the network map is shown (D1290, D1291): the chosen rooms, spaces
//! and people with what they are connected to, all but the hidden ones, and
//! direct chats as lines between people.
//!
//! The core decides which nodes are near enough, which chat is a line and
//! what each line stands for (`kyubi_core::map_view`, component 216). Here
//! the map's observations become its plain numbers, before the graph is
//! made, so that the people limits count only who may be shown.

use std::collections::{BTreeMap, HashMap, HashSet};

use kyubi_core::map_view::{
    self, Directs, DrawnAs, Link, Marks, Pass, Pick, Tie, chat_as, line_as, marks_after,
    merged_ties, shown_nodes,
};
use kyubi_core::network_map::{
    AccountObs, Filter, NetworkGraph, NodeKind, NodeRef, PersonObs, RoomObs, build_graph,
};

/// What the user chose to see.
#[derive(Clone, Debug)]
pub(super) struct Choice {
    /// Only these and what they are connected to; everything where empty.
    pub chosen: Vec<NodeRef>,
    /// Never these.
    pub hidden: Vec<NodeRef>,
    /// How many connections from a chosen node count.
    pub steps: u32,
    pub directs: Directs,
    /// Whether replies and mentions are lines between people.
    pub talk: bool,
}

/// How many connections count unless the user says otherwise.
pub(super) const USUAL_STEPS: u32 = 1;

impl Default for Choice {
    fn default() -> Self {
        Self {
            chosen: Vec::new(),
            hidden: Vec::new(),
            steps: USUAL_STEPS,
            directs: Directs::Lines,
            talk: true,
        }
    }
}

impl Choice {
    /// Marks `node` as the user picked it. Says whether that changed anything.
    pub(super) fn pick(&mut self, pick: Pick, node: NodeRef) -> bool {
        let now = Marks {
            chosen: self.chosen.contains(&node),
            hidden: self.hidden.contains(&node),
        };
        let next = marks_after(pick, now, !self.chosen.is_empty());
        let marks = [
            (&mut self.chosen, now.chosen, next.chosen),
            (&mut self.hidden, now.hidden, next.hidden),
        ];
        for (nodes, was, is) in marks {
            match (was, is) {
                (false, true) => nodes.push(node),
                (true, false) => nodes.retain(|one| *one != node),
                _ => {}
            }
        }
        now != next
    }

    /// The people the limits never leave out (D1298): who is chosen, and who is
    /// `selected`.
    pub(super) fn kept(&self, selected: Option<NodeRef>) -> Vec<u64> {
        let kept = self.chosen.iter().copied().chain(selected);
        kept.filter(|node| node.kind == NodeKind::Person)
            .map(|node| node.id)
            .collect()
    }
}

/// A direct chat that is drawn as lines.
#[derive(Clone, Debug)]
pub(super) struct Chat {
    /// Who is in it, an own account as the account.
    pub people: Vec<NodeRef>,
    /// Messages within the window, as the map knows them.
    pub messages: u64,
}

/// What is drawn.
pub(super) struct Drawn {
    pub graph: NetworkGraph,
    pub lines: Vec<PeopleLine>,
    /// The chats behind the lines, by room.
    pub chats: BTreeMap<u64, Chat>,
}

/// A line between two people, or an own account and a person.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct PeopleLine {
    pub ends: [NodeRef; 2],
    /// Messages in the direct chats of both, and from either to the other
    /// elsewhere; at least one.
    pub weight: u64,
    /// Whether they have a direct chat.
    pub chat: bool,
}

/// Two people, or an own account and a person, who answered or mentioned each
/// other in a room.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Spoken {
    pub room: u64,
    pub ends: [NodeRef; 2],
    pub messages: u64,
}

/// All that the accounts know, as the map reads it.
pub(super) struct Observed {
    pub accounts: Vec<AccountObs>,
    pub rooms: Vec<RoomObs>,
    pub people: Vec<PersonObs>,
    /// The rooms that are direct chats.
    pub directs: HashSet<u64>,
    /// Who spoke with whom, each two once for a room.
    pub talk: Vec<Spoken>,
}

/// The nodes as the core counts them. A room and a space are one kind here:
/// an ID is only ever one of the two.
#[derive(Default)]
struct Numbers {
    at: HashMap<(Side, u64), u32>,
    nodes: Vec<Pass>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Side {
    Account,
    Place,
    Person,
}

const fn side(kind: NodeKind) -> Side {
    match kind {
        NodeKind::Account => Side::Account,
        NodeKind::Space | NodeKind::Room => Side::Place,
        NodeKind::Person => Side::Person,
    }
}

impl Numbers {
    fn add(&mut self, side: Side, id: u64, pass: Pass) {
        let next = u32::try_from(self.nodes.len()).unwrap_or(u32::MAX);
        if let std::collections::hash_map::Entry::Vacant(free) = self.at.entry((side, id)) {
            free.insert(next);
            self.nodes.push(pass);
        }
    }

    fn get(&self, side: Side, id: u64) -> Option<u32> {
        self.at.get(&(side, id)).copied()
    }

    /// Whether `shown` has it.
    fn is_in(&self, shown: &[bool], side: Side, id: u64) -> bool {
        self.get(side, id)
            .and_then(|at| shown.get(usize::try_from(at).ok()?))
            .copied()
            .unwrap_or(false)
    }
}

/// What `choice` shows of `seen`.
pub(super) fn graph_of(seen: &mut Observed, filter: &Filter, choice: &Choice) -> Drawn {
    if let Some(account) = filter.account {
        keep_rooms_of(seen, account);
    }
    // Who is in each direct chat: the own accounts of it, and the others.
    let own: HashMap<u64, u64> = seen
        .accounts
        .iter()
        .map(|own| (own.user_id, own.account))
        .collect();
    let mut chats: BTreeMap<u64, (u64, Vec<NodeRef>)> = BTreeMap::new();
    for room in seen.rooms.iter().filter(|r| seen.directs.contains(&r.room)) {
        let node = NodeRef {
            kind: NodeKind::Account,
            id: room.account,
        };
        let (members, people) = chats.entry(room.room).or_default();
        *members = room.members.max(*members);
        people.push(node);
    }
    for person in &seen.people {
        if let Some((_, chat)) = chats.get_mut(&person.room)
            && !own.contains_key(&person.person)
        {
            let node = NodeRef {
                kind: NodeKind::Person,
                id: person.person,
            };
            if !chat.contains(&node) {
                chat.push(node);
            }
        }
    }
    let chats: BTreeMap<u64, Vec<NodeRef>> = chats
        .into_iter()
        .filter(|(_, (members, people))| {
            let chat = map_view::Chat {
                direct: true,
                members: *members,
                known: people.len(),
            };
            chat_as(choice.directs, filter.show_people, chat) == DrawnAs::Lines
        })
        .map(|(room, (_, people))| (room, people))
        .collect();

    // What is said in a direct chat is its line's already.
    let hidden = &choice.hidden;
    seen.talk.retain(|said| {
        let room = |kind| {
            hidden.contains(&NodeRef {
                kind,
                id: said.room,
            })
        };
        choice.talk
            && filter.show_people
            && !seen.directs.contains(&said.room)
            && !room(NodeKind::Room)
            && !room(NodeKind::Space)
    });
    let shown = narrow(seen, filter, choice, &own, &chats);
    let mut graph = build_graph(&seen.accounts, &seen.rooms, &seen.people, filter);
    if let Some((numbers, shown)) = shown {
        let gone = |kind: NodeKind, id: u64| {
            kind == NodeKind::Account && !numbers.is_in(&shown, Side::Account, id)
        };
        graph.nodes.retain(|node| !gone(node.kind, node.id));
        graph
            .member_edges
            .retain(|edge| !gone(edge.member_kind, edge.member));
    }
    draw_lines(graph, &chats, &seen.talk, &choice.hidden)
}

/// Takes the rooms out of `seen` that `account` isn't in, with who is there and
/// what is said there: with one account chosen, nothing shows that another
/// alone knows (NM-6).
fn keep_rooms_of(seen: &mut Observed, account: u64) {
    let its: HashSet<u64> = seen
        .rooms
        .iter()
        .filter(|room| room.account == account)
        .map(|room| room.room)
        .collect();
    seen.rooms.retain(|room| its.contains(&room.room));
    seen.people.retain(|person| its.contains(&person.room));
    seen.talk.retain(|said| its.contains(&said.room));
}

/// Takes out of `seen` what `choice` doesn't show, and says which nodes are
/// shown; none where that is everything.
fn narrow(
    seen: &mut Observed,
    filter: &Filter,
    choice: &Choice,
    own: &HashMap<u64, u64>,
    chats: &BTreeMap<u64, Vec<NodeRef>>,
) -> Option<(Numbers, Vec<bool>)> {
    let no_chats = choice.directs == Directs::Hidden && !seen.directs.is_empty();
    if choice.chosen.is_empty() && choice.hidden.is_empty() && !no_chats {
        return None;
    }
    let hidden: HashSet<(Side, u64)> = choice
        .hidden
        .iter()
        .map(|node| (side(node.kind), node.id))
        .collect();
    let pass = |side: Side, id: u64, pass: Pass| {
        if hidden.contains(&(side, id)) {
            Pass::Never
        } else {
            pass
        }
    };
    let mut numbers = Numbers::default();
    for account in &seen.accounts {
        let id = account.account;
        numbers.add(Side::Account, id, pass(Side::Account, id, Pass::End));
    }
    for room in &seen.rooms {
        let alone = map_view::Chat {
            direct: seen.directs.contains(&room.room),
            members: room.members,
            known: 1,
        };
        let usual = match chat_as(choice.directs, filter.show_people, alone) {
            DrawnAs::Nothing => Pass::Never,
            DrawnAs::Room | DrawnAs::Lines => Pass::Through,
        };
        numbers.add(Side::Place, room.room, pass(Side::Place, room.room, usual));
    }
    for person in &seen.people {
        if !own.contains_key(&person.person) {
            let id = person.person;
            numbers.add(Side::Person, id, pass(Side::Person, id, Pass::Through));
        }
    }

    let mut links = Vec::with_capacity(seen.rooms.len() + seen.people.len());
    let mut link = |from: Option<u32>, to: Option<u32>| {
        if let (Some(from), Some(to)) = (from, to) {
            links.push(Link { from, to });
        }
    };
    for room in seen.rooms.iter().filter(|r| !chats.contains_key(&r.room)) {
        link(
            numbers.get(Side::Account, room.account),
            numbers.get(Side::Place, room.room),
        );
    }
    for person in seen
        .people
        .iter()
        // Where no people are drawn nothing is connected through one.
        .filter(|p| filter.show_people && !chats.contains_key(&p.room))
        .filter(|p| !own.contains_key(&p.person))
    {
        link(
            numbers.get(Side::Person, person.person),
            numbers.get(Side::Place, person.room),
        );
    }
    for said in &seen.talk {
        let [a, b] = said.ends;
        link(
            numbers.get(side(a.kind), a.id),
            numbers.get(side(b.kind), b.id),
        );
    }
    // A chat that is a line connects its people to each other, and where it is
    // chosen itself it leads to them.
    for (chat, people) in chats {
        if hidden.contains(&(Side::Place, *chat)) {
            continue;
        }
        for (i, a) in people.iter().enumerate() {
            link(
                numbers.get(Side::Place, *chat),
                numbers.get(side(a.kind), a.id),
            );
            for b in people.iter().skip(i + 1) {
                link(
                    numbers.get(side(a.kind), a.id),
                    numbers.get(side(b.kind), b.id),
                );
            }
        }
    }
    // Which spaces hold which rooms is the graph's to say (NM-2).
    let all = Filter {
        account: None,
        show_hierarchy: true,
        show_people: false,
        kept: Vec::new(),
        ..*filter
    };
    for edge in &build_graph(&seen.accounts, &seen.rooms, &[], &all).space_edges {
        link(
            numbers.get(Side::Place, edge.parent),
            numbers.get(Side::Place, edge.child),
        );
    }

    let chosen: Vec<u32> = choice
        .chosen
        .iter()
        // One that no account knows any more is nowhere in the map.
        .map(|node| numbers.get(side(node.kind), node.id).unwrap_or(u32::MAX))
        .collect();
    let mut shown = shown_nodes(&numbers.nodes, &links, &chosen, choice.steps);
    // A chat that is a line is there where two of its people are.
    for (chat, people) in chats {
        let Some(at) = numbers
            .get(Side::Place, *chat)
            .and_then(|at| usize::try_from(at).ok())
        else {
            continue;
        };
        let there = people
            .iter()
            .filter(|who| numbers.is_in(&shown, side(who.kind), who.id))
            .count();
        if let Some(shown) = shown.get_mut(at) {
            *shown |= there > 1 && !hidden.contains(&(Side::Place, *chat));
        }
    }

    seen.rooms
        .retain(|room| numbers.is_in(&shown, Side::Place, room.room));
    seen.people.retain(|person| {
        numbers.is_in(&shown, Side::Place, person.room)
            && (own.contains_key(&person.person)
                || numbers.is_in(&shown, Side::Person, person.person))
    });
    Some((numbers, shown))
}

/// Takes those of `chats` that are lines out of `graph`, and puts the lines
/// between their people in instead.
fn draw_lines(
    mut graph: NetworkGraph,
    chats: &BTreeMap<u64, Vec<NodeRef>>,
    talk: &[Spoken],
    hidden: &[NodeRef],
) -> Drawn {
    if chats.is_empty() && talk.is_empty() {
        return Drawn {
            graph,
            lines: Vec::new(),
            chats: BTreeMap::new(),
        };
    }
    let at: HashMap<(Side, u64), u32> = graph
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(at, node)| Some(((side(node.kind), node.id), u32::try_from(at).ok()?)))
        .collect();
    let mut ties = Vec::new();
    let mut drawn = BTreeMap::new();
    let mut gone = HashSet::new();
    for room in graph.nodes.iter().filter(|n| n.kind == NodeKind::Room) {
        let Some(people) = chats.get(&room.id) else {
            continue;
        };
        let there: Vec<u32> = people
            .iter()
            .filter_map(|who| at.get(&(side(who.kind), who.id)).copied())
            .collect();
        let unseen = people.iter().filter(|who| hidden.contains(who)).count();
        match line_as(people.len(), unseen, there.len()) {
            DrawnAs::Room => continue,
            DrawnAs::Nothing => {
                gone.insert(room.id);
                continue;
            }
            DrawnAs::Lines => {}
        }
        for (i, &a) in there.iter().enumerate() {
            for &b in there.iter().skip(i + 1) {
                let weight = room.msgs_in_window.max(1);
                ties.push(Tie { a, b, weight });
            }
        }
        let chat = Chat {
            people: people.clone(),
            messages: room.msgs_in_window,
        };
        drawn.insert(room.id, chat);
    }
    let chatting: HashSet<(u32, u32)> = merged_ties(&ties)
        .iter()
        .map(|tie| (tie.a, tie.b))
        .collect();
    ties.extend(talk.iter().filter_map(|said| {
        let [a, b] = said.ends.map(|end| at.get(&(side(end.kind), end.id)));
        Some(Tie {
            a: *a?,
            b: *b?,
            weight: said.messages,
        })
    }));
    let node = |at: u32| {
        let node = graph.nodes.get(usize::try_from(at).ok()?)?;
        Some(NodeRef {
            kind: node.kind,
            id: node.id,
        })
    };
    let lines = merged_ties(&ties)
        .iter()
        .filter_map(|tie| {
            Some(PeopleLine {
                ends: [node(tie.a)?, node(tie.b)?],
                weight: tie.weight,
                chat: chatting.contains(&(tie.a, tie.b)),
            })
        })
        .collect();
    gone.extend(drawn.keys());
    graph
        .nodes
        .retain(|n| n.kind != NodeKind::Room || !gone.contains(&n.id));
    graph.member_edges.retain(|edge| !gone.contains(&edge.room));
    graph.space_edges.retain(|edge| !gone.contains(&edge.child));
    Drawn {
        graph,
        lines,
        chats: drawn,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kyubi_core::network_map::ActivityWindow;

    fn node(kind: NodeKind, id: u64) -> NodeRef {
        NodeRef { kind, id }
    }

    fn room(account: u64, room: u64, is_space: bool, children: &[u64]) -> RoomObs {
        RoomObs {
            account,
            room,
            is_space,
            members: 2,
            msgs_in_window: 7,
            observed_span_days: 7,
            child_level: 50,
            children: children.to_vec(),
            parents: Vec::new(),
        }
    }

    fn person(account: u64, person: u64, room: u64) -> PersonObs {
        PersonObs {
            account,
            person,
            room,
            msgs_in_window: 3,
        }
    }

    /// Account 0 (user 900) is in space 10 with room 11, in room 12, in a
    /// direct chat 13 with person 501 and in one, 14, that has nobody else.
    /// Person 501 writes in room 11 too, person 502 in room 12.
    fn seen() -> Observed {
        Observed {
            accounts: vec![AccountObs {
                account: 0,
                user_id: 900,
            }],
            rooms: vec![
                room(0, 10, true, &[11]),
                room(0, 11, false, &[]),
                room(0, 12, false, &[]),
                room(0, 13, false, &[]),
                room(0, 14, false, &[]),
            ],
            people: vec![
                person(0, 501, 11),
                person(0, 502, 12),
                person(0, 501, 13),
                person(0, 900, 13),
            ],
            directs: HashSet::from([13, 14]),
            talk: Vec::new(),
        }
    }

    fn usual() -> Filter {
        Filter {
            account: None,
            window: ActivityWindow::Days7,
            show_hierarchy: true,
            show_people: true,
            max_people_per_room: 50,
            max_people_total: 50,
            kept: Vec::new(),
        }
    }

    fn shown(choice: &Choice) -> (Vec<(NodeKind, u64)>, Vec<PeopleLine>) {
        shown_of(seen(), &usual(), choice)
    }

    fn shown_of(
        mut seen: Observed,
        filter: &Filter,
        choice: &Choice,
    ) -> (Vec<(NodeKind, u64)>, Vec<PeopleLine>) {
        let Drawn { graph, lines, .. } = graph_of(&mut seen, filter, choice);
        let mut nodes: Vec<_> = graph.nodes.iter().map(|n| (n.kind, n.id)).collect();
        nodes.sort_by_key(|(_, id)| *id);
        for edge in &graph.member_edges {
            assert!(nodes.contains(&(edge.member_kind, edge.member)));
            assert!(nodes.iter().any(|(_, id)| *id == edge.room));
        }
        (nodes, lines)
    }

    fn all(directs: Directs) -> Choice {
        Choice {
            chosen: Vec::new(),
            hidden: Vec::new(),
            steps: 1,
            directs,
            talk: true,
        }
    }

    use NodeKind::{Account, Person, Room, Space};

    #[test]
    fn a_direct_chat_is_a_line_a_room_or_nothing() {
        let (nodes, lines) = shown(&all(Directs::Lines));
        // The chat with nobody else has no line to be, and stays a room.
        let rest = [
            (Account, 0),
            (Space, 10),
            (Room, 11),
            (Room, 12),
            (Room, 14),
            (Person, 501),
            (Person, 502),
        ];
        assert_eq!(nodes, rest);
        let line = PeopleLine {
            ends: [node(Account, 0), node(Person, 501)],
            weight: 7,
            chat: true,
        };
        assert_eq!(lines, [line]);

        let (nodes, lines) = shown(&all(Directs::Rooms));
        assert!(nodes.contains(&(Room, 13)) && lines.is_empty());

        let (nodes, lines) = shown(&all(Directs::Hidden));
        assert!(!nodes.contains(&(Room, 13)) && !nodes.contains(&(Room, 14)));
        assert!(nodes.contains(&(Person, 501)) && lines.is_empty());
    }

    #[test]
    fn who_answers_somebody_is_tied_to_them() {
        let spoke = |room, ends, messages| Spoken {
            room,
            ends,
            messages,
        };
        let (me, near, far) = (node(Account, 0), node(Person, 501), node(Person, 502));
        let lines = |talk: Vec<Spoken>, choice: &Choice| {
            shown_of(Observed { talk, ..seen() }, &usual(), choice).1
        };
        let usual = all(Directs::Lines);
        let chat = PeopleLine {
            ends: [me, near],
            weight: 7,
            chat: true,
        };
        let talk = || {
            vec![
                spoke(11, [me, near], 2),
                spoke(12, [near, far], 3),
                // What is said in a direct chat is counted there.
                spoke(13, [me, near], 40),
            ]
        };
        let nearer = PeopleLine { weight: 9, ..chat };
        let other = PeopleLine {
            ends: [near, far],
            weight: 3,
            chat: false,
        };
        assert_eq!(lines(talk(), &usual), [nearer, other]);
        // Without the lines for it, the chat's is as if nothing was said.
        let quiet = Choice {
            talk: false,
            ..usual.clone()
        };
        assert_eq!(lines(talk(), &quiet), [chat]);
        // Nobody is tied to somebody who isn't shown.
        let without = Choice {
            hidden: vec![far],
            ..usual
        };
        assert_eq!(lines(talk(), &without), [nearer]);
    }

    #[test]
    fn what_is_chosen_is_shown_with_its_connections() {
        let only = |kind, id, steps| Choice {
            chosen: vec![node(kind, id)],
            steps,
            ..all(Directs::Lines)
        };
        let (nodes, lines) = shown(&only(Room, 11, 1));
        let near = [(Account, 0), (Space, 10), (Room, 11), (Person, 501)];
        assert_eq!(nodes, near);
        // Both ends of the chat are there, so the line is too.
        assert_eq!(lines.len(), 1);

        let (nodes, _) = shown(&only(Room, 11, 0));
        assert_eq!(nodes, [(Room, 11)]);

        // Through a person, not through the account.
        let (nodes, _) = shown(&only(Person, 502, 2));
        assert_eq!(nodes, [(Account, 0), (Room, 12), (Person, 502)]);

        let (nodes, lines) = shown(&only(Person, 501, 1));
        assert_eq!(nodes, [(Account, 0), (Room, 11), (Person, 501)]);
        assert_eq!(lines.len(), 1);

        let gone = only(Room, 77, 3);
        assert_eq!(shown(&gone), (Vec::new(), Vec::new()));
    }

    #[test]
    fn what_is_hidden_is_gone_with_its_lines() {
        let without = |kind, id| Choice {
            hidden: vec![node(kind, id)],
            ..all(Directs::Lines)
        };
        let (nodes, lines) = shown(&without(Person, 501));
        assert!(!nodes.contains(&(Person, 501)) && lines.is_empty());
        let (nodes, lines) = shown(&without(Account, 0));
        assert!(!nodes.contains(&(Account, 0)) && nodes.contains(&(Room, 12)));
        assert_eq!(lines, [] as [PeopleLine; 0]);
    }

    /// Only the user's choice leaves a chat out: where its people are not
    /// drawn, or too many are in it, it is a room.
    #[test]
    fn a_direct_chat_without_its_line_is_a_room() {
        let lines = all(Directs::Lines);
        let no_people = Filter {
            show_people: false,
            ..usual()
        };
        let (nodes, drawn) = shown_of(seen(), &no_people, &lines);
        assert!(nodes.contains(&(Room, 13)) && drawn.is_empty());
        let none_fits = Filter {
            max_people_total: 0,
            ..usual()
        };
        let (nodes, drawn) = shown_of(seen(), &none_fits, &lines);
        assert!(nodes.contains(&(Room, 13)) && drawn.is_empty());

        // The map knows two of the twelve in it.
        let mut large = seen();
        for room in large.rooms.iter_mut().filter(|r| r.room == 13) {
            room.members = 12;
        }
        let (nodes, drawn) = shown_of(large, &usual(), &lines);
        assert!(nodes.contains(&(Room, 13)) && drawn.is_empty());
    }

    /// B1654: account 1 alone is in room 20, where 501 and 502, whom account 0
    /// knows too, speak with each other and with 503.
    #[test]
    fn an_account_shows_nothing_that_another_alone_knows() {
        let both = || {
            let mut seen = seen();
            seen.accounts.push(AccountObs {
                account: 1,
                user_id: 901,
            });
            seen.rooms.push(room(1, 20, false, &[]));
            for who in [501, 502, 503] {
                seen.people.push(person(1, who, 20));
            }
            for ends in [[501, 502], [502, 503]] {
                seen.talk.push(Spoken {
                    room: 20,
                    ends: ends.map(|who| node(Person, who)),
                    messages: 4,
                });
            }
            seen
        };
        let of = |account| Filter { account, ..usual() };
        let between = [node(Person, 501), node(Person, 502)];
        let chosen = Choice {
            chosen: vec![node(Person, 501)],
            steps: 2,
            ..all(Directs::Rooms)
        };

        let (nodes, lines) = shown_of(both(), &of(None), &all(Directs::Rooms));
        assert!(nodes.contains(&(Person, 503)));
        assert!(lines.iter().any(|line| line.ends == between));
        let (nodes, _) = shown_of(both(), &of(None), &chosen);
        assert!(nodes.contains(&(Person, 502)));

        let (nodes, lines) = shown_of(both(), &of(Some(0)), &all(Directs::Rooms));
        assert!(nodes.contains(&(Person, 502)) && !nodes.contains(&(Person, 503)));
        assert_eq!(lines, []);
        let (nodes, _) = shown_of(both(), &of(Some(0)), &chosen);
        assert!(nodes.contains(&(Person, 501)) && !nodes.contains(&(Person, 502)));
    }

    /// B1652: whatever is switched on, each room is a node, the chat behind a
    /// line, or left out because the user said so.
    #[test]
    fn no_room_goes_missing() {
        let people = [None, Some(node(Person, 501)), Some(node(Account, 0))];
        for directs in [Directs::Lines, Directs::Rooms, Directs::Hidden] {
            for (show_people, limit) in [(true, 50), (true, 1), (true, 0), (false, 50)] {
                for hidden in people {
                    let filter = Filter {
                        show_people,
                        max_people_total: limit,
                        ..usual()
                    };
                    let choice = Choice {
                        hidden: hidden.into_iter().collect(),
                        ..all(directs)
                    };
                    let drawn = graph_of(&mut seen(), &filter, &choice);
                    for room in 10..=14 {
                        let there = drawn
                            .graph
                            .nodes
                            .iter()
                            .any(|n| matches!(n.kind, Room | Space) && n.id == room);
                        let direct = room >= 13;
                        let left_out = direct && directs == Directs::Hidden
                            || room == 13 && hidden.is_some() && directs == Directs::Lines;
                        assert!(
                            there || drawn.chats.contains_key(&room) || left_out,
                            "room {room}, {directs:?}, {show_people}, {limit}, {hidden:?}"
                        );
                        assert!(!there || !drawn.chats.contains_key(&room));
                    }
                }
            }
        }
    }

    #[test]
    fn a_chosen_direct_chat_shows_its_people() {
        let only = |steps| Choice {
            chosen: vec![node(Room, 13)],
            steps,
            ..all(Directs::Lines)
        };
        let (nodes, lines) = shown(&only(1));
        assert_eq!(nodes, [(Account, 0), (Person, 501)]);
        assert_eq!(lines.len(), 1);
        // Nobody of it is shown, so it is what was chosen: a room.
        let (nodes, lines) = shown(&only(0));
        assert_eq!(nodes, [(Room, 13)]);
        assert_eq!(lines, []);
    }

    /// Persons who are not drawn connect nothing.
    #[test]
    fn nothing_is_connected_through_people_who_are_not_drawn() {
        let mut two = seen();
        two.people.push(person(0, 501, 12));
        let only = Choice {
            chosen: vec![node(Room, 11)],
            steps: 2,
            ..all(Directs::Lines)
        };
        let no_people = Filter {
            show_people: false,
            ..usual()
        };
        let (nodes, _) = shown_of(two, &no_people, &only);
        assert_eq!(nodes, [(Account, 0), (Space, 10), (Room, 11)]);
    }

    #[test]
    fn a_node_is_never_chosen_and_hidden() {
        let mut choice = Choice::default();
        let (a, b) = (node(Room, 11), node(Person, 501));
        assert!(!choice.pick(Pick::See, a), "everything is shown already");
        assert!(choice.pick(Pick::Choose, a));
        assert!(choice.pick(Pick::See, b));
        assert_eq!(choice.chosen, [a, b]);
        assert!(choice.pick(Pick::Hide, a));
        assert_eq!(
            (&choice.chosen[..], &choice.hidden[..]),
            (&[b][..], &[a][..])
        );
        assert!(!choice.pick(Pick::Hide, a));
        assert!(choice.pick(Pick::Choose, a) && choice.hidden.is_empty());
        assert!(choice.pick(Pick::Choose, a) && choice.hidden.is_empty());
        assert_eq!(choice.chosen, [b]);
    }
}
