// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tree of the picker for sending to several rooms (D132): what the
//! window shows, then each account's spaces and rooms, as rows a list can
//! draw. Nothing here knows GPUI.
//!
//! What may be checked, what a checkbox does and what a relation names are
//! the core's (`kyubi_core::broadcast`), and which rooms a space holds and
//! in what order are the room tree's (`kyubi_core::room_list`,
//! `room_order`). This module puts their answers under each other, leaves
//! out a space with nothing in it, and says which rows a filter and the
//! folds leave.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash as _, Hasher as _};

use kyubi_core::broadcast::{Listed, Target};
use kyubi_core::layout::AcctRef;
use kyubi_core::room_list::{self, Membership, SpaceList, Tab};
use kyubi_core::room_order::{NamedRoom, RoomOrder, ordered_rows};
use kyubi_core::room_tree::SpaceChildren;

use crate::accounts::Text;
use crate::palette::fold;

/// A target as a map's key: the core's type has no `Hash`.
pub(super) type TargetKey = (u32, u64, Option<u64>);

/// `target` as a map's key.
pub(super) fn key(target: Target) -> TargetKey {
    (target.account.raw(), target.room, target.thread)
}

/// What a row stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The panels of the window.
    Window,
    /// The panels one relation names.
    Relation,
    /// The panels of one tab group.
    Group,
    /// An account.
    Account,
    /// A space, or one of the two lists of rooms no space holds.
    Space,
    /// A room.
    Room,
    /// An open thread.
    Thread,
}

impl Kind {
    /// The kind's name in a snapshot.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Relation => "relation",
            Self::Group => "group",
            Self::Account => "account",
            Self::Space => "space",
            Self::Room => "room",
            Self::Thread => "thread",
        }
    }
}

/// One node of the tree. The nodes stand in the order they are drawn, each
/// before what is under it.
#[derive(Clone)]
pub(super) struct Node {
    /// The same for the same place in a tree built again.
    pub(super) id: u64,
    pub(super) kind: Kind,
    pub(super) depth: usize,
    pub(super) name: Text,
    /// What is said beside the name: a room's account in the window's part,
    /// a thread's first message.
    pub(super) detail: Option<Text>,
    /// What the row itself sends to; none for a row that only holds others.
    pub(super) own: Option<Listed>,
    /// The account an account's row stands for, by its index.
    pub(super) account: Option<usize>,
    /// Where what is under it ends.
    end: usize,
    /// Whether it starts folded.
    starts_folded: bool,
}

impl Node {
    /// Whether anything stands under it.
    pub(super) fn folds(&self, at: usize) -> bool {
        self.end > at + 1
    }
}

/// A target with what a row says of it.
#[derive(Clone)]
pub(super) struct Leaf {
    pub(super) listed: Listed,
    pub(super) kind: Kind,
    pub(super) name: Text,
    pub(super) detail: Option<Text>,
}

/// One tab group's panels, or a relation's.
pub(super) struct Panels {
    pub(super) kind: Kind,
    pub(super) name: String,
    pub(super) leaves: Vec<Leaf>,
}

/// A room of an account that it has joined.
pub(super) struct Entry {
    /// Its key in the account's own interner.
    pub(super) room: u64,
    pub(super) name: String,
    pub(super) space: bool,
    pub(super) direct: bool,
    /// What a row of it sends to, and its open threads; none for a space.
    pub(super) leaf: Option<Listed>,
    pub(super) threads: Vec<Leaf>,
}

/// One account's part of the tree.
pub(super) struct AccountRooms<'a> {
    pub(super) index: usize,
    pub(super) name: Text,
    /// The spaces of its strip, in the strip's order.
    pub(super) strip: Vec<(u64, String)>,
    /// The rooms and spaces it has joined, in the order of its room list.
    pub(super) entries: Vec<Entry>,
    pub(super) children: &'a [SpaceChildren],
    pub(super) order: RoomOrder,
}

/// The whole tree.
#[derive(Default)]
pub(super) struct Tree {
    pub(super) nodes: Vec<Node>,
    /// The folded name of each leaf, for the filter, and its place.
    names: Vec<Vec<u32>>,
    named: Vec<usize>,
}

/// Which rows are shown.
#[derive(Default)]
pub(super) struct Shown {
    /// The nodes drawn, top to bottom.
    pub(super) rows: Vec<usize>,
    /// The leaves the filter found, by node; none without a filter.
    found: Option<HashSet<usize>>,
    /// The leaf that matches best.
    pub(super) best: Option<usize>,
}

impl Shown {
    /// Whether a filter narrows the tree.
    pub(super) fn filtered(&self) -> bool {
        self.found.is_some()
    }
}

/// Puts the nodes one after the other.
#[derive(Default)]
struct Builder {
    nodes: Vec<Node>,
    /// The IDs of the nodes the next one stands under.
    path: Vec<u64>,
}

impl Builder {
    /// Adds a node at `depth`; `mark` tells it from its siblings.
    fn add(&mut self, depth: usize, mark: u64, kind: Kind, name: Text) -> &mut Node {
        self.path.truncate(depth);
        let mut hasher = DefaultHasher::new();
        (self.path.last(), mark, kind.name()).hash(&mut hasher);
        let id = hasher.finish();
        self.path.push(id);
        let at = self.nodes.len();
        self.nodes.push(Node {
            id,
            kind,
            depth,
            name,
            detail: None,
            own: None,
            account: None,
            end: at + 1,
            starts_folded: false,
        });
        &mut self.nodes[at]
    }

    fn leaf(&mut self, depth: usize, leaf: Leaf) {
        let mut hasher = DefaultHasher::new();
        key(leaf.listed.target()).hash(&mut hasher);
        let node = self.add(depth, hasher.finish(), leaf.kind, leaf.name);
        node.own = Some(leaf.listed);
        node.detail = leaf.detail;
    }

    /// Leaves out what holds no target, and notes where each part ends.
    fn finish(self) -> Tree {
        let mut kept = vec![false; self.nodes.len()];
        // From the last to the first: whether a target stands at each depth
        // below the node being read.
        let mut held: Vec<bool> = Vec::new();
        for (at, node) in self.nodes.iter().enumerate().rev() {
            let under = held.get(node.depth + 1).copied().unwrap_or(false);
            let keep = node.own.is_some() || under;
            held.truncate(node.depth + 1);
            held.resize(node.depth + 1, false);
            held[node.depth] |= keep;
            kept[at] = keep;
        }
        let mut nodes: Vec<Node> = self
            .nodes
            .into_iter()
            .zip(kept)
            .filter_map(|(node, keep)| keep.then_some(node))
            .collect();
        let depths: Vec<usize> = nodes.iter().map(|n| n.depth).collect();
        // The nodes whose parts are still open, by place.
        let mut open: Vec<usize> = Vec::new();
        for (at, depth) in depths.iter().enumerate() {
            while open.last().is_some_and(|o| depths[*o] >= *depth) {
                if let Some(done) = open.pop() {
                    nodes[done].end = at;
                }
            }
            open.push(at);
        }
        let end = nodes.len();
        for done in open {
            nodes[done].end = end;
        }
        let named: Vec<usize> = (0..nodes.len())
            .filter(|n| nodes[*n].own.is_some())
            .collect();
        let names = named.iter().map(|n| fold(&nodes[*n].name.label)).collect();
        Tree {
            nodes,
            names,
            named,
        }
    }
}

impl Tree {
    /// The tree of the window's panels, by relation and then by tab group,
    /// and of the accounts' rooms.
    pub(super) fn new(
        relations: Vec<Panels>,
        groups: Vec<Panels>,
        accounts: Vec<AccountRooms<'_>>,
    ) -> Self {
        let mut build = Builder::default();
        build.add(0, 0, Kind::Window, "This window".to_owned().into());
        for (at, panels) in relations.into_iter().enumerate() {
            build
                .add(1, at as u64, panels.kind, panels.name.into())
                .starts_folded = true;
            for leaf in panels.leaves {
                build.leaf(2, leaf);
            }
        }
        build
            .add(
                1,
                u64::MAX,
                Kind::Relation,
                "Everything open".to_owned().into(),
            )
            .starts_folded = true;
        for (at, panels) in groups.into_iter().enumerate() {
            build.add(2, at as u64, panels.kind, panels.name.into());
            for leaf in panels.leaves {
                build.leaf(3, leaf);
            }
        }
        for account in accounts {
            account_part(&mut build, account);
        }
        build.finish()
    }

    /// The nodes that start folded.
    pub(super) fn first_folds(&self) -> HashSet<u64> {
        self.nodes
            .iter()
            .filter(|n| n.starts_folded)
            .map(|n| n.id)
            .collect()
    }

    /// The rows to draw: those no fold hides, or, with a `query`, the
    /// leaves whose names match and what they stand under, folds or not.
    pub(super) fn shown(&self, folded: &HashSet<u64>, query: &[u32]) -> Shown {
        if query.is_empty() {
            let mut rows = Vec::new();
            let mut at = 0;
            while let Some(node) = self.nodes.get(at) {
                rows.push(at);
                at = if folded.contains(&node.id) {
                    node.end
                } else {
                    at + 1
                };
            }
            return Shown {
                rows,
                found: None,
                best: None,
            };
        }
        let ranked = crate::matching::best(query, &self.names);
        let best = ranked.first().and_then(|at| self.named.get(*at)).copied();
        let found: HashSet<usize> = ranked
            .into_iter()
            .filter_map(|at| self.named.get(at).copied())
            .collect();
        let rows = (0..self.nodes.len())
            .filter(|at| (*at..self.nodes[*at].end).any(|under| found.contains(&under)))
            .collect();
        Shown {
            rows,
            found: Some(found),
            best,
        }
    }

    /// The targets a checkbox at `at` stands for: a room's or a thread's
    /// own, or everything under the row that `shown` has not filtered out.
    /// What a fold hides counts, since the row says how much it holds.
    pub(super) fn under(&self, at: usize, shown: &Shown) -> Vec<Listed> {
        let Some(node) = self.nodes.get(at) else {
            return Vec::new();
        };
        if let Some(own) = node.own {
            return vec![own];
        }
        let mut seen = HashSet::new();
        (at..node.end)
            .filter(|under| shown.found.as_ref().is_none_or(|f| f.contains(under)))
            .filter_map(|under| self.nodes[under].own)
            .filter(|listed| seen.insert(key(listed.target())))
            .collect()
    }

    /// The targets the filter found, each once; none without a filter.
    pub(super) fn matches(&self, shown: &Shown) -> Vec<Listed> {
        let Some(found) = &shown.found else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        self.named
            .iter()
            .filter(|at| found.contains(at))
            .filter_map(|at| self.nodes[*at].own)
            .filter(|listed| seen.insert(key(listed.target())))
            .collect()
    }

    /// The row that holds the row at `at`.
    pub(super) fn parent(&self, at: usize) -> Option<usize> {
        let depth = self.nodes.get(at)?.depth;
        self.nodes[..at].iter().rposition(|n| n.depth < depth)
    }
}

/// Adds one account's part: its spaces, the rooms outside them and its
/// direct messages, each as the navigator's tab lists it.
fn account_part(build: &mut Builder, account: AccountRooms<'_>) {
    let AccountRooms {
        index,
        name,
        strip,
        entries,
        children,
        order,
    } = account;
    build.add(0, 1 + index as u64, Kind::Account, name).account = Some(index);
    let facts: Vec<_> = entries
        .iter()
        .map(|e| room_list::room_facts(e.room, Membership::Joined, e.space, e.direct))
        .collect();
    let lists: Vec<SpaceList> = children
        .iter()
        .map(|held| SpaceList {
            space: held.space,
            top_level: strip.iter().any(|(space, _)| *space == held.space),
            rooms: held.children.clone(),
        })
        .collect();
    let named = |entry: &Entry| NamedRoom {
        room: entry.room,
        space: entry.space,
        name: fold(&entry.name),
    };
    let rooms: Vec<NamedRoom> = entries.iter().map(named).collect();
    let by_room: HashMap<u64, &Entry> = entries.iter().map(|e| (e.room, e)).collect();
    let tabs = strip
        .iter()
        .map(|(space, name)| (Tab::Space(*space), Some(*space), name.as_str()))
        .chain([
            (Tab::Outside, None, "Rooms outside spaces"),
            (Tab::Direct, None, "Direct messages"),
        ]);
    for (at, (tab, root, title)) in tabs.enumerate() {
        build.add(1, at as u64, Kind::Space, title.to_owned().into());
        let top: Vec<NamedRoom> = room_list::tab_entries(tab, &facts, &lists)
            .into_iter()
            .filter_map(|at| entries.get(at))
            .map(named)
            .collect();
        for row in ordered_rows(order, root, &top, &rooms, children, &[]) {
            let Some(entry) = by_room.get(&row.room) else {
                continue;
            };
            let depth = row.depth + 2;
            let name = Text::from(entry.name.clone());
            match (row.space, entry.leaf) {
                (true, _) => {
                    build.add(depth, row.room, Kind::Space, name);
                }
                (false, Some(listed)) => {
                    build.leaf(
                        depth,
                        Leaf {
                            listed,
                            kind: Kind::Room,
                            name,
                            detail: None,
                        },
                    );
                    for thread in &entry.threads {
                        build.leaf(depth + 1, thread.clone());
                    }
                }
                (false, None) => {}
            }
        }
    }
}

/// The account a target is sent through, by its index in the window.
pub(super) fn index(account: AcctRef) -> Option<usize> {
    usize::try_from(account.raw()).ok()?.checked_sub(1)
}

/// The core's name of the account at `index`.
pub(super) fn acct_ref(index: usize) -> Option<AcctRef> {
    Some(AcctRef::new(u32::try_from(index.checked_add(1)?).ok()?))
}

#[cfg(test)]
mod tests {
    use kyubi_core::broadcast::TargetFacts;

    use super::*;

    const FINE: TargetFacts = TargetFacts {
        joined: true,
        space: false,
        upgraded: false,
        encrypted: true,
        may_send_message: true,
        may_send_encrypted: true,
        threads_active: true,
        kept_out: None,
        online: true,
    };

    fn target(account: u32, room: u64, thread: Option<u64>) -> Listed {
        Listed::new(
            Target {
                account: AcctRef::new(account),
                room,
                thread,
            },
            FINE,
        )
    }

    fn room(key: u64, name: &str) -> Entry {
        Entry {
            room: key,
            name: name.to_owned(),
            space: false,
            direct: false,
            leaf: Some(target(1, key + 100, None)),
            threads: Vec::new(),
        }
    }

    fn space(key: u64, name: &str) -> Entry {
        Entry {
            space: true,
            leaf: None,
            ..room(key, name)
        }
    }

    fn leaf(listed: Listed, kind: Kind, name: &str) -> Leaf {
        Leaf {
            listed,
            kind,
            name: name.to_owned().into(),
            detail: None,
        }
    }

    /// One account with a space (kitchen, and a subspace with garden), an
    /// empty space, a room outside them and a direct message.
    fn tree() -> Tree {
        let children = [
            SpaceChildren {
                space: 1,
                children: vec![2, 3],
            },
            SpaceChildren {
                space: 2,
                children: vec![4],
            },
            SpaceChildren {
                space: 7,
                children: vec![99],
            },
        ];
        let mut kitchen = room(3, "Kitchen");
        kitchen
            .threads
            .push(leaf(target(1, 103, Some(9)), Kind::Thread, "Thread"));
        let mut friend = room(6, "Friend");
        friend.direct = true;
        let accounts = vec![AccountRooms {
            index: 0,
            name: Text {
                drawn: "@one:example.org".to_owned(),
                label: "Account 1".to_owned(),
            },
            strip: vec![(1, "Home".to_owned()), (7, "Empty".to_owned())],
            entries: vec![
                space(1, "Home"),
                space(7, "Empty"),
                space(2, "Outdoors"),
                kitchen,
                room(4, "Garden"),
                room(5, "Lobby"),
                friend,
            ],
            children: &children,
            order: RoomOrder::Recent,
        }];
        let here = || vec![leaf(target(1, 103, None), Kind::Room, "Kitchen")];
        Tree::new(
            vec![Panels {
                kind: Kind::Relation,
                name: "This tab group".to_owned(),
                leaves: here(),
            }],
            vec![Panels {
                kind: Kind::Group,
                name: "Centre".to_owned(),
                leaves: here(),
            }],
            accounts,
        )
    }

    fn drawn(tree: &Tree, shown: &Shown) -> Vec<String> {
        shown
            .rows
            .iter()
            .map(|at| {
                let node = &tree.nodes[*at];
                format!("{}{}", "  ".repeat(node.depth), node.name.label)
            })
            .collect()
    }

    #[test]
    fn spaces_hold_their_rooms_and_an_empty_one_is_left_out() {
        let tree = tree();
        assert_eq!(
            drawn(&tree, &tree.shown(&tree.first_folds(), &[])),
            [
                "This window",
                "  This tab group",
                "  Everything open",
                "Account 1",
                "  Home",
                "    Kitchen",
                "      Thread",
                "    Outdoors",
                "      Garden",
                "  Rooms outside spaces",
                "    Lobby",
                "  Direct messages",
                "    Friend",
            ]
        );
    }

    #[test]
    fn a_filter_keeps_what_its_rooms_stand_under() {
        let tree = tree();
        let shown = tree.shown(&tree.first_folds(), &fold("gard"));
        assert_eq!(
            drawn(&tree, &shown),
            ["Account 1", "  Home", "    Outdoors", "      Garden"]
        );
        assert_eq!(
            shown.best.map(|at| tree.nodes[at].name.label.clone()),
            Some("Garden".to_owned())
        );
        // A row that holds others stands for what the filter left.
        let account = shown.rows[0];
        let under: Vec<TargetKey> = tree
            .under(account, &shown)
            .iter()
            .map(|l| key(l.target()))
            .collect();
        assert_eq!(under, [(1, 104, None)]);
        assert_eq!(tree.matches(&shown).len(), 1);
    }

    #[test]
    fn a_row_stands_for_its_own_room_or_for_everything_under_it() {
        let tree = tree();
        let shown = tree.shown(&HashSet::new(), &[]);
        let place = |name: &str, kind: Kind| {
            tree.nodes
                .iter()
                .rposition(|n| n.name.label == name && n.kind == kind)
                .expect("the row is there")
        };
        let count = |at: usize| tree.under(at, &shown).len();
        // The room's row is the room's, not its thread's as well.
        assert_eq!(count(place("Kitchen", Kind::Room)), 1);
        assert_eq!(count(place("Home", Kind::Space)), 3);
        assert_eq!(count(place("Account 1", Kind::Account)), 5);
        // One room under two relations is one target.
        assert_eq!(count(place("This window", Kind::Window)), 1);
        assert_eq!(tree.matches(&shown).len(), 0);
        let thread = place("Thread", Kind::Thread);
        assert_eq!(tree.parent(thread), Some(place("Kitchen", Kind::Room)));
        assert_eq!(tree.parent(0), None);
    }

    #[test]
    fn a_tree_built_again_keeps_the_places() {
        let (one, two) = (tree(), tree());
        let ids = |t: &Tree| t.nodes.iter().map(|n| n.id).collect::<Vec<_>>();
        assert_eq!(ids(&one), ids(&two));
        let distinct: HashSet<u64> = ids(&one).into_iter().collect();
        assert_eq!(distinct.len(), one.nodes.len());
    }
}
