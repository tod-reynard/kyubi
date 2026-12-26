// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Random layer stacks through `kyubi_core::settings::resolve`, against a
//! resolver written here from the prose of
//! [configuration.md](../../../docs/configuration.md#the-resolution-fold)
//! (*Max scope*, *Layer order*, *Condition blocks*, *The four merge kinds*,
//! *Safety orders*, *Layer trust* and *The resolution fold*) and the
//! command line's rule of D34, and not from the specification functions
//! ([D77](../../../docs/architecture.md#decision-records)), by neither Verus
//! role.
//!
//! Where the prose is silent the stacks do not go: a file, a profile and a
//! table have one source of values each, as synced values are written into
//! the account's file and a profile under a built-in one's name sits over
//! it like one that extends it. Policy's three sources are ordered.

use std::collections::{BTreeMap, BTreeSet};

use kyubi_core::settings::{
    CondSet, Facts, JoinRule, Layer, LayerKey, LayerStack, Membership, MergeKind, ParentEvent,
    RoomFacts, SafeOrder, Scope, ScopeSet, SettingMeta, Source, SpaceChain, SpaceGraph, StartKind,
    System, Value, inspect, resolve, space_chain,
};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;

const KEY: &str = "group.key";
const OTHER_KEY: &str = "group.other";

/// The scopes from the broadest to the narrowest, then session and policy.
const SCOPES: [Scope; 8] = [
    Scope::Default,
    Scope::Application,
    Scope::Profile,
    Scope::Account,
    Scope::Space,
    Scope::Room,
    Scope::Session,
    Scope::Policy,
];

fn rank(scope: Scope) -> usize {
    match scope {
        Scope::Default => 0,
        Scope::Application => 1,
        Scope::Profile => 2,
        Scope::Account => 3,
        Scope::Space => 4,
        Scope::Room => 5,
        Scope::Session => 6,
        Scope::Policy => 7,
    }
}

/// The conditions by name, in the order of the alphabet.
const NAMES: [&str; 10] = [
    "dm",
    "encrypted",
    "favourite",
    "invite",
    "low_priority",
    "os=linux",
    "os=macos",
    "os=windows",
    "public",
    "thread",
];

/// The systems and the conditions that ask for them.
const SYSTEMS: [(System, &str); 3] = [
    (System::Linux, "os=linux"),
    (System::MacOs, "os=macos"),
    (System::Windows, "os=windows"),
];

type Names = BTreeSet<&'static str>;

fn cond_set(names: &Names) -> CondSet {
    CondSet {
        dm: names.contains("dm"),
        encrypted: names.contains("encrypted"),
        favourite: names.contains("favourite"),
        invite: names.contains("invite"),
        low_priority: names.contains("low_priority"),
        linux: names.contains("os=linux"),
        macos: names.contains("os=macos"),
        windows: names.contains("os=windows"),
        public: names.contains("public"),
        thread: names.contains("thread"),
    }
}

/// "Holds when", the table of the initial set.
#[expect(clippy::panic, reason = "a name of no condition fails the test")]
fn holds(name: &str, facts: Facts) -> bool {
    match name {
        "dm" => facts.direct,
        "encrypted" => facts.encrypted,
        "favourite" => facts.favourite,
        "invite" => facts.membership == Membership::Invite,
        "low_priority" => facts.low_priority,
        "os=linux" => facts.os == System::Linux,
        "os=macos" => facts.os == System::MacOs,
        "os=windows" => facts.os == System::Windows,
        "public" => match facts.join_rule {
            JoinRule::Public | JoinRule::Other => true,
            JoinRule::Invite
            | JoinRule::Knock
            | JoinRule::Restricted
            | JoinRule::KnockRestricted => false,
        },
        "thread" => facts.thread,
        _ => panic!("no such condition"),
    }
}

/// "Can another member make it hold?"
fn others_can_make_it_hold(name: &str) -> bool {
    ["dm", "encrypted", "public", "invite"].contains(&name)
}

/// One layer of a random stack: where it stands and what it says.
#[derive(Clone, Debug)]
struct Drawn {
    scope: usize,
    /// The place in the profile chain from its root, or in the space chain
    /// from the room.
    depth: usize,
    /// Empty for plain values.
    names: Names,
    source: Source3,
    value: Option<Plain>,
}

/// Which of a scope's sources a layer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Source3 {
    First,
    Second,
    Third,
}

/// A value apart from the core's type.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Plain {
    Bool(bool),
    Int(i64),
    Enum(u16),
    Str(String),
    Set(BTreeSet<String>),
    List(Vec<String>),
    Map(BTreeMap<String, Plain>),
}

fn source(layer: &Drawn) -> Source {
    match (SCOPES[layer.scope], layer.source) {
        (Scope::Default, _) | (Scope::Profile, Source3::Third) => Source::BuiltIn,
        (Scope::Session, Source3::First) => Source::Session,
        (Scope::Session, _) => Source::CommandLine,
        (Scope::Policy, Source3::Second) => Source::MachinePolicy,
        (Scope::Policy, Source3::Third) => Source::Derived,
        (_, Source3::Second) => Source::Sync,
        _ => Source::File,
    }
}

/// A set's members in an order of the layer's own, since a file may list
/// them in any.
fn value(plain: &Plain, turned: bool) -> Value {
    match plain {
        Plain::Bool(b) => Value::Bool(*b),
        Plain::Int(i) => Value::Int(*i),
        Plain::Enum(e) => Value::Enum(*e),
        Plain::Str(s) => Value::Str(s.clone()),
        Plain::Set(set) => {
            let mut items: Vec<Value> = set.iter().cloned().map(Value::Str).collect();
            if turned {
                items.reverse();
            }
            Value::List(items)
        }
        Plain::List(items) => Value::List(items.iter().cloned().map(Value::Str).collect()),
        Plain::Map(map) => {
            let mut entries: Vec<(String, Value)> = map
                .iter()
                .map(|(name, inner)| (name.clone(), value(inner, turned)))
                .collect();
            if turned {
                entries.reverse();
            }
            Value::Map(entries)
        }
    }
}

/// The core's value in the terms of `like`, the kind of the setting.
#[expect(clippy::panic, reason = "a member of another kind fails the test")]
fn plain(value: &Value, set: bool) -> Plain {
    let text = |value: &Value| match value {
        Value::Str(s) => s.clone(),
        _ => panic!("a member that is no text"),
    };
    match value {
        Value::Bool(b) => Plain::Bool(*b),
        Value::Int(i) => Plain::Int(*i),
        Value::Enum(e) => Plain::Enum(*e),
        Value::Str(s) => Plain::Str(s.clone()),
        Value::List(items) if set => {
            let members: BTreeSet<String> = items.iter().map(text).collect();
            assert_eq!(members.len(), items.len(), "a set holds a member twice");
            Plain::Set(members)
        }
        Value::List(items) => Plain::List(items.iter().map(text).collect()),
        Value::Map(entries) => {
            let map: BTreeMap<String, Plain> = entries
                .iter()
                .map(|(name, inner)| (name.clone(), plain(inner, set)))
                .collect();
            assert_eq!(map.len(), entries.len(), "a map holds a name twice");
            Plain::Map(map)
        }
    }
}

/// A setting: what its metadata say.
#[derive(Clone, Debug)]
struct Kind {
    max_scope: usize,
    merge: Merge,
    shape: Shape,
    session: bool,
    restricted: bool,
    /// The scopes at which a non-empty value counts, if not all.
    nonempty: Option<BTreeSet<usize>>,
    default: Plain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Merge {
    Replace,
    Deep,
    Union,
    Tighten,
}

/// The kinds of value, with the safety orders of the table in *Safety
/// orders*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Bool,
    BoolSafe(bool),
    Text,
    Enum,
    Lower,
    Higher,
    List,
    Set,
    Subset,
    Superset,
    Map,
}

fn order(shape: Shape) -> Option<SafeOrder> {
    match shape {
        Shape::BoolSafe(safe) => Some(SafeOrder::Bool(safe)),
        Shape::Enum => Some(SafeOrder::Enum),
        Shape::Lower => Some(SafeOrder::Lower),
        Shape::Higher => Some(SafeOrder::Higher),
        Shape::Subset => Some(SafeOrder::Subset),
        Shape::Superset => Some(SafeOrder::Superset),
        Shape::Bool | Shape::Text | Shape::List | Shape::Set | Shape::Map => None,
    }
}

/// "The safer of two values, or their greatest lower bound."
#[expect(clippy::panic, reason = "a value of another kind fails the test")]
fn meet(shape: Shape, a: Plain, b: Plain) -> Plain {
    match (shape, a, b) {
        (Shape::BoolSafe(safe), Plain::Bool(a), Plain::Bool(b)) => {
            Plain::Bool(if a == safe || b == safe { safe } else { !safe })
        }
        (Shape::Enum, Plain::Enum(a), Plain::Enum(b)) => Plain::Enum(a.min(b)),
        (Shape::Lower, Plain::Int(a), Plain::Int(b)) => Plain::Int(a.min(b)),
        (Shape::Higher, Plain::Int(a), Plain::Int(b)) => Plain::Int(a.max(b)),
        (Shape::Subset, Plain::Set(a), Plain::Set(b)) => Plain::Set(&a & &b),
        (Shape::Superset, Plain::Set(a), Plain::Set(b)) => Plain::Set(&a | &b),
        _ => panic!("no safety order for this value"),
    }
}

/// "Maps merge entry by entry, recursively. Leaves replace."
fn deep_merge(below: Plain, above: Plain) -> Plain {
    match (below, above) {
        (Plain::Map(mut below), Plain::Map(above)) => {
            for (name, over) in above {
                let merged = match below.remove(&name) {
                    Some(under) => deep_merge(under, over),
                    None => over,
                };
                below.insert(name, merged);
            }
            Plain::Map(below)
        }
        (_, above) => above,
    }
}

/// Whether the layer may set the setting to `value`.
fn may_set(kind: &Kind, layer: &Drawn, value: &Plain) -> bool {
    let scope = SCOPES[layer.scope];
    // "A value found at a scope narrower than the setting's max scope is
    // ignored." Session and policy lie outside that order.
    if layer.scope <= rank(Scope::Room) && layer.scope > kind.max_scope {
        return false;
    }
    // "A block with a condition of a room or a panel may contain only settings
    // whose max scope is `room`. Every condition but `[os=…]` describes one."
    if !layer.names.iter().all(|name| name.starts_with("os="))
        && kind.max_scope != rank(Scope::Room)
    {
        return false;
    }
    // "Only settings whose metadata sets `session = true` may be written at
    // this scope"; the command line may set any that is not restricted.
    if source(layer) == Source::Session && !kind.session {
        return false;
    }
    // "Accepted only from local files and policy, never from settings sync
    // or session."
    if kind.restricted && (scope == Scope::Session || source(layer) == Source::Sync) {
        return false;
    }
    match (&kind.nonempty, value) {
        (Some(scopes), Plain::Set(set)) => set.is_empty() || scopes.contains(&layer.scope),
        _ => true,
    }
}

/// Whether the values of `layer` are trusted, with the number of hops of the
/// space chain from the room that a pin brought in.
fn trusted(layer: &Drawn, pinned: usize) -> bool {
    let bound = SCOPES[layer.scope] != Scope::Space || layer.depth < pinned;
    bound && !layer.names.iter().any(|name| others_can_make_it_hold(name))
}

/// The place of a layer in *Layer order*.
fn place(layer: &Drawn) -> (usize, isize, usize, Vec<&'static str>, Source3) {
    let depth = isize::try_from(layer.depth).expect("a short chain");
    (
        layer.scope,
        // "Outermost space first."
        if SCOPES[layer.scope] == Scope::Space {
            -depth
        } else {
            depth
        },
        layer.names.len(),
        layer.names.iter().copied().collect(),
        layer.source,
    )
}

/// The value and whether a policy set it.
#[expect(clippy::panic, reason = "a value of another kind fails the test")]
fn reference(kind: &Kind, layers: &[Drawn], facts: Facts, pinned: usize) -> (Plain, bool) {
    let mut layers: Vec<&Drawn> = layers.iter().collect();
    layers.sort_by_key(|layer| place(layer));
    let secure = order(kind.shape).is_some();
    let (mut so_far, mut anchored, mut locked) = (kind.default.clone(), false, false);
    for layer in layers {
        let Some(value) = layer.value.clone() else {
            continue;
        };
        if !layer.names.iter().all(|name| holds(name, facts)) || !may_set(kind, layer, &value) {
            continue;
        }
        if secure && !trusted(layer, pinned) {
            so_far = meet(kind.shape, so_far, value);
            anchored = true;
        } else if SCOPES[layer.scope] == Scope::Policy {
            so_far = value;
            anchored = true;
            locked = true;
        } else {
            so_far = match kind.merge {
                Merge::Tighten if anchored => meet(kind.shape, so_far, value),
                Merge::Tighten | Merge::Replace => value,
                Merge::Deep => deep_merge(so_far, value),
                Merge::Union => match (so_far, value) {
                    (Plain::Set(a), Plain::Set(b)) => Plain::Set(&a | &b),
                    _ => panic!("a union of what is no set"),
                },
            };
            anchored |= kind.merge == Merge::Tighten;
        }
    }
    (so_far, locked)
}

fn members() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(
        select(vec!["a", "b", "c", "d"]).prop_map(str::to_owned),
        0..4,
    )
}

fn map() -> impl Strategy<Value = Plain> {
    let leaf = prop_oneof![
        any::<bool>().prop_map(Plain::Bool),
        (0_i64..3).prop_map(Plain::Int),
    ];
    let names = || select(vec!["x", "y", "z"]).prop_map(str::to_owned);
    let inner = leaf.prop_recursive(2, 12, 3, move |inner| {
        proptest::collection::btree_map(names(), inner, 0..3).prop_map(Plain::Map)
    });
    proptest::collection::btree_map(names(), inner, 0..4).prop_map(Plain::Map)
}

fn values(shape: Shape) -> BoxedStrategy<Plain> {
    match shape {
        Shape::Bool | Shape::BoolSafe(_) => any::<bool>().prop_map(Plain::Bool).boxed(),
        Shape::Text => "[a-c]".prop_map(Plain::Str).boxed(),
        Shape::Enum => (0_u16..4).prop_map(Plain::Enum).boxed(),
        Shape::Lower | Shape::Higher => (-3_i64..4).prop_map(Plain::Int).boxed(),
        Shape::List => vec("[a-c]", 0..4).prop_map(Plain::List).boxed(),
        Shape::Set | Shape::Subset | Shape::Superset => members().prop_map(Plain::Set).boxed(),
        Shape::Map => map().boxed(),
    }
}

/// Settings whose metadata keep the rules of *Setting metadata*.
fn kinds() -> impl Strategy<Value = Kind> {
    let shapes = vec![
        (Merge::Replace, Shape::Bool),
        (Merge::Replace, Shape::Text),
        (Merge::Replace, Shape::List),
        (Merge::Replace, Shape::BoolSafe(false)),
        (Merge::Replace, Shape::BoolSafe(true)),
        (Merge::Replace, Shape::Enum),
        (Merge::Replace, Shape::Lower),
        (Merge::Replace, Shape::Higher),
        (Merge::Replace, Shape::Subset),
        (Merge::Replace, Shape::Superset),
        (Merge::Tighten, Shape::BoolSafe(false)),
        (Merge::Tighten, Shape::BoolSafe(true)),
        (Merge::Tighten, Shape::Enum),
        (Merge::Tighten, Shape::Lower),
        (Merge::Tighten, Shape::Higher),
        (Merge::Tighten, Shape::Subset),
        (Merge::Tighten, Shape::Superset),
        (Merge::Union, Shape::Set),
        (Merge::Deep, Shape::Map),
    ];
    (
        select(shapes),
        // Half of the settings may be set anywhere, as most of the
        // registry's.
        prop_oneof![Just(5_usize), 1_usize..=5],
        any::<bool>(),
        proptest::bool::weighted(0.25),
        proptest::option::weighted(0.3, proptest::collection::btree_set(0_usize..8, 1..4)),
    )
        .prop_flat_map(
            |((merge, shape), max_scope, session, restricted, nonempty)| {
                values(shape).prop_map(move |default| {
                    let nonempty = nonempty.clone().filter(|_| shape == Shape::Subset);
                    Kind {
                        max_scope,
                        merge,
                        shape,
                        // "`session = false`" and "a default of the empty set".
                        session: session && nonempty.is_none(),
                        restricted,
                        default: if nonempty.is_some() {
                            Plain::Set(BTreeSet::new())
                        } else {
                            default
                        },
                        nonempty,
                    }
                })
            },
        )
}

fn layers(shape: Shape) -> impl Strategy<Value = Vec<Drawn>> {
    let conditions = prop_oneof![
        3 => Just(Names::new()),
        2 => proptest::collection::btree_set(select(NAMES.to_vec()), 1..4),
        1 => select(SYSTEMS.to_vec()).prop_map(|(_, name)| Names::from([name])),
    ];
    let layer = (
        0_usize..8,
        0_usize..3,
        conditions,
        select(vec![Source3::First, Source3::Second, Source3::Third]),
        proptest::option::weighted(0.9, values(shape)),
    )
        .prop_map(|(scope, depth, names, source, value)| {
            let chained = [Scope::Profile, Scope::Space].contains(&SCOPES[scope]);
            Drawn {
                scope,
                depth: if chained { depth } else { 0 },
                names: if SCOPES[scope] == Scope::Policy {
                    Names::new()
                } else {
                    names
                },
                source,
                value,
            }
        });
    vec(layer, 0..14).prop_map(|drawn| {
        let mut taken = BTreeSet::new();
        let mut sources = BTreeMap::new();
        drawn
            .into_iter()
            .map(|mut layer| {
                if SCOPES[layer.scope] != Scope::Policy {
                    let of = sources.entry((layer.scope, layer.depth));
                    layer.source = *of.or_insert(layer.source);
                }
                layer
            })
            .filter(|layer| taken.insert(place(layer)))
            .collect()
    })
}

fn facts() -> impl Strategy<Value = Facts> {
    (
        select(SYSTEMS.to_vec()),
        any::<[bool; 5]>(),
        select(vec![
            JoinRule::Public,
            JoinRule::Invite,
            JoinRule::Knock,
            JoinRule::Restricted,
            JoinRule::KnockRestricted,
            JoinRule::Other,
        ]),
        select(vec![
            Membership::Join,
            Membership::Invite,
            Membership::Other,
        ]),
    )
        .prop_map(|((os, _), flags, join_rule, membership)| Facts {
            os,
            direct: flags[0],
            encrypted: flags[1],
            join_rule,
            membership,
            low_priority: flags[2],
            favourite: flags[3],
            thread: flags[4],
        })
}

/// The room and the three spaces above it.
const ROOMS: [&[u8]; 4] = [b"!r:hs.test", b"!s:hs.test", b"!t:hs.test", b"!u:hs.test"];

/// Three spaces above the room, each brought in by a pin or by a canonical
/// parent event.
fn chain(pins: [bool; 3]) -> SpaceChain {
    let rooms = (0..ROOMS.len())
        .map(|at| RoomFacts {
            id: ROOMS[at].to_vec(),
            joined_space: at > 0,
            children: (at > 0)
                .then(|| ROOMS[at - 1].to_vec())
                .into_iter()
                .collect(),
            child_level: 50,
            parents: ROOMS
                .get(at + 1)
                .map(|parent| ParentEvent {
                    parent: parent.to_vec(),
                    canonical: true,
                    sender_level: 50,
                })
                .into_iter()
                .collect(),
            settings_parent: pinned_parent(at, pins),
        })
        .collect();
    space_chain(&SpaceGraph { rooms }, ROOMS[0], StartKind::Room)
}

fn pinned_parent(at: usize, pins: [bool; 3]) -> Option<Vec<u8>> {
    (pins.get(at) == Some(&true)).then(|| ROOMS[at + 1].to_vec())
}

/// The core's layers for the drawn ones. A pin stands in the plain values of
/// its room's or space's table in the account's file, so a table that pins
/// has that layer, empty if none was drawn.
fn core_layers(drawn: &[Drawn], pins: [bool; 3], turned: bool) -> Vec<Layer> {
    let mut out: Vec<Layer> = Vec::new();
    for layer in drawn {
        let table = match SCOPES[layer.scope] {
            Scope::Room => Some(0),
            Scope::Space => Some(layer.depth + 1),
            _ => None,
        };
        let source = source(layer);
        let holds_pin = source == Source::File && layer.names.is_empty();
        let mut entries = vec![(OTHER_KEY.to_owned(), Value::Bool(true))];
        if let Some(plain) = &layer.value {
            entries.push((KEY.to_owned(), value(plain, turned)));
        }
        out.push(Layer {
            key: LayerKey {
                scope: SCOPES[layer.scope],
                depth: u8::try_from(layer.depth).expect("a short chain"),
                condition: (!layer.names.is_empty()).then(|| cond_set(&layer.names)),
                source,
            },
            table: table.map(|at| ROOMS[at].to_vec()),
            settings_parent: table
                .filter(|_| holds_pin)
                .and_then(|at| pinned_parent(at, pins)),
            entries,
        });
    }
    for at in 0..pins.len() {
        let table = Some(ROOMS[at].to_vec());
        let held = out
            .iter()
            .any(|layer| layer.table == table && layer.settings_parent.is_some());
        if pins[at] && !held {
            out.push(Layer {
                key: LayerKey {
                    scope: if at == 0 { Scope::Room } else { Scope::Space },
                    depth: u8::try_from(at.saturating_sub(1)).expect("a short chain"),
                    condition: None,
                    source: Source::File,
                },
                table,
                settings_parent: pinned_parent(at, pins),
                entries: Vec::new(),
            });
        }
    }
    out
}

fn meta(kind: &Kind) -> SettingMeta {
    let counts = |scope| {
        kind.nonempty
            .as_ref()
            .is_none_or(|scopes| scopes.contains(&rank(scope)))
    };
    SettingMeta {
        max_scope: SCOPES[kind.max_scope],
        merge: match kind.merge {
            Merge::Replace => MergeKind::Replace,
            Merge::Deep => MergeKind::DeepMerge,
            Merge::Union => MergeKind::Union,
            Merge::Tighten => MergeKind::TightenOnly,
        },
        order: order(kind.shape),
        session: kind.session,
        restricted: kind.restricted,
        on_homeserver: false,
        nonempty_scopes: ScopeSet {
            default: counts(Scope::Default),
            application: counts(Scope::Application),
            profile: counts(Scope::Profile),
            account: counts(Scope::Account),
            space: counts(Scope::Space),
            room: counts(Scope::Room),
            session: counts(Scope::Session),
            policy: counts(Scope::Policy),
        },
        default: value(&kind.default, false),
    }
}

/// Every two blocks of one section, on each system in a context where every
/// other condition holds: "sorted by the number of identifiers, fewest first", and "among
/// blocks with the same number of identifiers, by their normalised
/// (alphabetically sorted) identifier lists". Random stacks seldom hold two
/// blocks of a section that both hold.
#[test]
fn every_two_blocks_apply_in_the_order_of_their_conditions() {
    let on = |os| Facts {
        os,
        direct: true,
        encrypted: true,
        join_rule: JoinRule::Public,
        membership: Membership::Invite,
        low_priority: true,
        favourite: true,
        thread: true,
    };
    let kind = Kind {
        max_scope: rank(Scope::Room),
        merge: Merge::Replace,
        shape: Shape::Text,
        session: false,
        restricted: false,
        nonempty: None,
        default: Plain::Str("none".to_owned()),
    };
    let meta = meta(&kind);
    // The sets whose conditions can all hold on the system.
    let sets = |system: &str| -> Vec<Names> {
        (1_usize..1 << NAMES.len())
            .map(|chosen| {
                NAMES
                    .iter()
                    .enumerate()
                    .filter(|(bit, _)| chosen & (1 << bit) != 0)
                    .map(|(_, name)| *name)
                    .collect::<Names>()
            })
            .filter(|names| {
                names
                    .iter()
                    .all(|name| !name.starts_with("os=") || *name == system)
            })
            .collect()
    };
    let block = |names: &Names, value: &str| Drawn {
        scope: rank(Scope::Account),
        depth: 0,
        names: names.clone(),
        source: Source3::First,
        value: Some(Plain::Str(value.to_owned())),
    };
    for (os, name) in SYSTEMS {
        let facts = on(os);
        let sets = sets(name);
        assert_eq!(sets.len(), 255);
        for (at, first) in sets.iter().enumerate() {
            for second in sets.iter().skip(at + 1) {
                let drawn = [block(first, "first"), block(second, "second")];
                let listed = core_layers(&drawn, [false; 3], false);
                let Ok(stack) = LayerStack::new(listed, &SpaceChain::none()) else {
                    panic!("the stack is refused");
                };
                let (expected, _) = reference(&kind, &drawn, facts, 0);
                let resolved = resolve(&stack, KEY, &meta, facts);
                assert_eq!(
                    plain(&resolved.value, false),
                    expected,
                    "{first:?}, {second:?}"
                );
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 20_000, max_shrink_iters: 2_000, .. ProptestConfig::default() })]

    /// The value, whether a policy set it, and the value `inspect` shows, in
    /// whatever order the layers are listed.
    #[test]
    fn a_random_stack_resolves_as_the_prose_says(
        (kind, drawn) in kinds().prop_flat_map(|kind| {
            let shape = kind.shape;
            (Just(kind), layers(shape))
        }),
        facts in facts(),
        pins in any::<[bool; 3]>(),
        turned in any::<bool>(),
        backwards in any::<bool>(),
    ) {
        let chain = chain(pins);
        prop_assert_eq!(chain.len(), 3);
        let mut listed = core_layers(&drawn, pins, turned);
        if backwards {
            listed.reverse();
        }
        let stack = LayerStack::new(listed, &chain);
        let Ok(stack) = stack else {
            return Err(TestCaseError::fail("the stack is refused"));
        };
        let pinned = pins.iter().take_while(|pin| **pin).count();
        let (expected, locked) = reference(&kind, &drawn, facts, pinned);
        let set = matches!(kind.shape, Shape::Set | Shape::Subset | Shape::Superset);
        let meta = meta(&kind);
        let resolved = resolve(&stack, KEY, &meta, facts);
        prop_assert_eq!(plain(&resolved.value, set), expected.clone());
        prop_assert_eq!(resolved.locked, locked);
        let inspected = inspect(&stack, KEY, &meta, facts);
        prop_assert_eq!(plain(&inspected.value, set), expected);
        prop_assert_eq!(inspected.locked, locked);
        let defining = drawn.iter().filter(|layer| layer.value.is_some()).count();
        prop_assert_eq!(inspected.layers.len(), defining);
    }
}
