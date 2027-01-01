// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What cannot be read is never less safe than anything it could have said
//! (SR-23, SR-24), for every registered setting at once: each row of the
//! table of
//! [configuration.md](../../../docs/configuration.md#what-cannot-be-read),
//! with the place broken, against the same files with the place readable and
//! holding each value of each setting in turn, under broader and narrower
//! values of every kind. Written from that section and D147 by neither
//! Verus role, not from the specification functions
//! ([D77](../../../docs/architecture.md#decision-records)). `unread.rs`
//! holds one fixed case for each row.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings::{
    Facts, JoinRule, Membership, ParentEvent, RoomFacts, SpaceGraph, System,
};
use kyubi_settings::accounts::MemoryVault;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Context, Options, Place, Settings};
use kyubi_settings::{MergeKind, Registry, SafeOrderDecl, Scope, SettingMeta, Storage};
use serde_json::{Map, Value, json};

const ACCT: &str = "acct-a";
const ROOM: &str = "!r:example.org";
const SPACE: &str = "!s:example.org";

/// The files of a store, by their path under the configuration directory.
type Files = BTreeMap<String, String>;

/// A setting with its values: from the safest for one with a safety order.
struct Known {
    meta: &'static SettingMeta,
    values: Vec<Value>,
    ordered: bool,
}

/// Every setting a file can hold whose values are few: those with an order
/// that has a least value, and the switches without one.
fn known() -> Vec<Known> {
    let registry = Registry::collect().expect("the registry");
    let mut out = Vec::new();
    for meta in registry.settings() {
        if meta.storage == Storage::Homeserver {
            continue;
        }
        let (values, ordered) = match meta.safe_order {
            Some(SafeOrderDecl::Bool { safe }) => (vec![json!(safe), json!(!safe)], true),
            Some(SafeOrderDecl::Variants(variants)) => (variants().expect("variants"), true),
            // The sets this test binary registers. Each value holds the one
            // before it, so the places are the order's.
            Some(SafeOrderDecl::Subset) => (vec![json!([]), json!(["a"]), json!(["a", "b"])], true),
            // An order without a least value loses nothing, and only this
            // binary's fixtures have one (`registry.rs`).
            Some(SafeOrderDecl::Superset | SafeOrderDecl::Lower | SafeOrderDecl::Higher) => {
                continue;
            }
            None => match (meta.default_value)() {
                Ok(Value::Bool(_)) if meta.merge == MergeKind::Replace => {
                    (vec![json!(false), json!(true)], false)
                }
                _ => continue,
            },
        };
        out.push(Known {
            meta,
            values,
            ordered,
        });
    }
    out
}

/// Whether a section of this scope may set the setting.
#[expect(clippy::panic, reason = "a scope no setting has fails the test")]
fn may_set(meta: &SettingMeta, scope: Section) -> bool {
    let narrow = |scope| match scope {
        Scope::Application => 0,
        Scope::Profile => 1,
        Scope::Account => 2,
        Scope::Space => 3,
        Scope::Room => 4,
        _ => panic!("no max scope"),
    };
    let max = narrow(meta.max_scope);
    match scope {
        Section::Policy | Section::Application => true,
        Section::Profile => max >= 1,
        Section::Account => max >= 2,
        Section::Space => max >= 3,
        Section::Room | Section::Block => max >= 4,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Policy,
    Application,
    Profile,
    Account,
    Space,
    Room,
    /// A condition block, whose settings are those of a room.
    Block,
}

/// The entries of a section that gives every setting it may the `turn`-th of
/// its values, or none.
fn entries(known: &[Known], scope: Section, turn: Option<usize>) -> Map<String, Value> {
    let Some(turn) = turn else {
        return Map::new();
    };
    known
        .iter()
        .filter(|k| may_set(k.meta, scope))
        .map(|k| {
            let value = k.values[turn % k.values.len()].clone();
            (k.meta.key.to_owned(), value)
        })
        .collect()
}

/// `{ inner…, more }` as text, where `more` may break the rules of JSON's
/// objects.
fn object(inner: &Map<String, Value>, more: &[String]) -> String {
    let mut parts: Vec<String> = inner
        .iter()
        .map(|(key, value)| format!("{}: {value}", json!(key)))
        .collect();
    parts.extend(more.iter().cloned());
    format!("{{ {} }}", parts.join(", "))
}

/// The files around a lost place.
type Broken = Box<dyn Fn(&Around) -> Files>;

/// The files with a place that holds these entries.
type Readable = Box<dyn Fn(&Map<String, Value>, &Around) -> Files>;

/// The files around a lost place, by what is wrong with them.
type Named = (&'static str, fn(&Around) -> Files);

/// A row of the table.
struct Row {
    name: &'static str,
    /// Which settings the lost place may set.
    scope: Section,
    /// The files with the place holding these entries. The two numbers pick
    /// the values around it, broader and narrower.
    readable: Readable,
    /// The files with the place broken, in every way of the row.
    broken: Vec<Broken>,
}

/// The values around the lost place.
struct Around {
    application: Map<String, Value>,
    account: Map<String, Value>,
    room: Map<String, Value>,
}

const APPLICATION: &str = "settings.jsonc";
const PROFILE: &str = "profiles/work/settings.jsonc";
const ACCOUNT: &str = "accounts/acct-a/settings.jsonc";
const POLICY: &str = "policy.jsonc";

fn files<const N: usize>(list: [(&str, String); N]) -> Files {
    list.into_iter()
        .map(|(name, text)| (name.to_owned(), text))
        .collect()
}

/// `"rooms": { "!r…": table }`, or the same for the space.
fn tables(kind: &str, id: &str, table: &str) -> String {
    format!("{}: {{ {}: {table} }}", json!(kind), json!(id))
}

fn room_table(around: &Around) -> String {
    tables("rooms", ROOM, &object(&around.room, &[]))
}

/// The account's file around a lost broader file.
fn account_file(around: &Around) -> String {
    object(&around.account, &[room_table(around)])
}

/// One file that is lost whole, under each of the ways to lose it.
fn whole_file(
    name: &'static str,
    path: &'static str,
    scope: Section,
    rest: fn(&Around) -> Files,
) -> Row {
    let with = move |text: &'static str, more: Option<(&'static str, &'static str)>| {
        Box::new(move |around: &Around| {
            let mut files = rest(around);
            files.insert(path.to_owned(), text.to_owned());
            if let Some((ending, text)) = more {
                files.insert(path.replace("jsonc", ending), text.to_owned());
            }
            files
        }) as Box<dyn Fn(&Around) -> Files>
    };
    let yaml = move |around: &Around| {
        let mut files = rest(around);
        files.insert(path.replace("jsonc", "yaml"), "{}\n---\n{}\n".to_owned());
        files
    };
    Row {
        name,
        scope,
        readable: Box::new(move |held, around| {
            let mut files = rest(around);
            files.insert(path.to_owned(), object(held, &[]));
            files
        }),
        broken: vec![
            with("{", None),
            with("[]", None),
            with("\u{0}", None),
            with("{}", Some(("toml", ""))),
            Box::new(yaml),
            // A directory under the file's name.
            with(DIRECTORY, None),
            #[cfg(unix)]
            with(DANGLING, None),
        ],
    }
}

/// A text that stands for a directory in the file's place.
const DIRECTORY: &str = "<directory>";

/// A text that stands for a link to nothing.
#[cfg(unix)]
const DANGLING: &str = "<link>";

/// A place inside the account's file.
fn in_account(
    name: &'static str,
    scope: Section,
    readable: impl Fn(&Map<String, Value>, &Around) -> Vec<String> + 'static,
    broken: Vec<fn(&Around) -> Vec<String>>,
) -> Row {
    fn account(around: &Around, more: &[String]) -> Files {
        files([
            (APPLICATION, object(&around.application, &[])),
            (ACCOUNT, object(&around.account, more)),
        ])
    }
    Row {
        name,
        scope,
        readable: Box::new(move |held, around| account(around, &readable(held, around))),
        broken: broken
            .into_iter()
            .map(|more| {
                Box::new(move |around: &Around| account(around, &more(around)))
                    as Box<dyn Fn(&Around) -> Files>
            })
            .collect(),
    }
}

fn rows() -> Vec<Row> {
    vec![
        whole_file(
            "the application's file",
            APPLICATION,
            Section::Application,
            |around| files([(ACCOUNT, account_file(around))]),
        ),
        whole_file("the profile's file", PROFILE, Section::Profile, |around| {
            files([
                (APPLICATION, object(&around.application, &[])),
                (ACCOUNT, account_file(around)),
            ])
        }),
        whole_file("the account's file", ACCOUNT, Section::Account, |around| {
            files([(APPLICATION, object(&around.application, &[]))])
        }),
        whole_file("the policy file", POLICY, Section::Policy, |around| {
            files([
                (APPLICATION, object(&around.application, &[])),
                (ACCOUNT, account_file(around)),
            ])
        }),
        in_account(
            "a room's table",
            Section::Room,
            |held, _| vec![tables("rooms", ROOM, &object(held, &[]))],
            vec![
                |_| vec![tables("rooms", ROOM, "1")],
                |_| vec![format!(r#""rooms": {{ "{ROOM}": {{}}, "{ROOM}": {{}} }}"#)],
                |_| vec![r#""rooms": []"#.to_owned()],
                |_| vec![r#""rooms": {}"#.to_owned(), r#""rooms": {}"#.to_owned()],
                |_| vec![tables("rooms", ROOM, r#"{ "settings_parent": 1 }"#)],
            ],
        ),
        // The space's table is read, and stands or falls with the pin that
        // makes its values trusted.
        in_account(
            "a room's pin",
            Section::Room,
            |_, around| {
                vec![
                    tables("spaces", SPACE, &object(&around.room, &[])),
                    tables(
                        "rooms",
                        ROOM,
                        &format!(r#"{{ "settings_parent": "{SPACE}" }}"#),
                    ),
                ]
            },
            vec![|around| {
                vec![
                    tables("spaces", SPACE, &object(&around.room, &[])),
                    tables("rooms", ROOM, r#"{ "settings_parent": 1 }"#),
                ]
            }],
        ),
        in_account(
            "a space's table",
            Section::Space,
            |held, around| {
                vec![
                    tables("spaces", SPACE, &object(held, &[])),
                    pinned_room(around),
                ]
            },
            vec![
                |around| vec![tables("spaces", SPACE, "1"), pinned_room(around)],
                |around| {
                    vec![
                        format!(r#""spaces": {{ "{SPACE}": {{}}, "{SPACE}": {{}} }}"#),
                        pinned_room(around),
                    ]
                },
                |around| vec![r#""spaces": 1"#.to_owned(), pinned_room(around)],
                |around| {
                    vec![
                        r#""spaces": {}"#.to_owned(),
                        r#""spaces": {}"#.to_owned(),
                        pinned_room(around),
                    ]
                },
            ],
        ),
        in_account(
            "a condition block",
            Section::Block,
            |held, around| {
                vec![
                    format!(r#""[favourite]": {}"#, object(held, &[])),
                    room_table(around),
                ]
            },
            vec![
                |around| vec![r#""[favourite]": 1"#.to_owned(), room_table(around)],
                |around| {
                    vec![
                        r#""[favourite]": {}"#.to_owned(),
                        r#""[favourite]": {}"#.to_owned(),
                        room_table(around),
                    ]
                },
            ],
        ),
        Row {
            name: "a base profile",
            scope: Section::Profile,
            readable: Box::new(|held, around| {
                let mut files = based(around, r#""extends": "base""#);
                files.insert("profiles/base/settings.jsonc".to_owned(), object(held, &[]));
                files
            }),
            broken: vec![
                Box::new(|around| based(around, r#""extends": "gone""#)),
                Box::new(|around| based(around, r#""extends": 5"#)),
                Box::new(|around| based(around, r#""extends": "base", "extends": "base""#)),
            ],
        },
    ]
}

/// The room's table with a pin to the space.
fn pinned_room(around: &Around) -> String {
    let pin = format!(r#""settings_parent": "{SPACE}""#);
    tables("rooms", ROOM, &object(&around.room, &[pin]))
}

/// The profile `work`, which has no values, over a base.
fn based(around: &Around, extends: &str) -> Files {
    files([
        (APPLICATION, object(&around.application, &[])),
        (PROFILE, format!("{{ {extends} }}")),
        (ACCOUNT, account_file(around)),
    ])
}

fn store(dir: &Path, files: &Files) -> Settings {
    if dir.exists() {
        std::fs::remove_dir_all(dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(dir).expect("a directory");
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
        match text.as_str() {
            DIRECTORY => std::fs::create_dir(path).expect("a directory"),
            #[cfg(unix)]
            DANGLING => std::os::unix::fs::symlink(dir.join("gone"), path).expect("a link"),
            "\u{0}" => std::fs::write(path, [0xff, 0xfe]).expect("bytes"),
            text => std::fs::write(path, text).expect("the file is written"),
        }
    }
    let mut settings = Settings::load(Options {
        config: dir.to_owned(),
        machine_policy: None,
        env: EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the store loads");
    settings
        .open_accounts(Arc::new(MemoryVault::default()))
        .expect("the accounts open");
    settings.set_account(
        ACCT,
        AccountInfo {
            profile: "work".to_owned(),
            network: NetworkPolicy::Direct,
        },
    );
    settings
}

/// The value of every known setting in the room, which is a favourite one
/// inside the space.
fn in_room(settings: &Settings, known: &[Known]) -> Vec<Value> {
    let room = |id: &str, joined_space, children, parents, settings_parent| RoomFacts {
        id: id.as_bytes().to_vec(),
        joined_space,
        children,
        child_level: 50,
        parents,
        settings_parent,
    };
    let graph = SpaceGraph {
        rooms: vec![
            room(
                ROOM,
                false,
                Vec::new(),
                vec![ParentEvent {
                    parent: SPACE.as_bytes().to_vec(),
                    canonical: true,
                    sender_level: 50,
                }],
                None,
            ),
            room(
                SPACE,
                true,
                vec![ROOM.as_bytes().to_vec()],
                Vec::new(),
                None,
            ),
        ],
    };
    let cx = Context::Account {
        account: ACCT,
        place: Place::Room {
            id: ROOM,
            facts: Facts {
                os: System::Linux,
                direct: false,
                encrypted: false,
                join_rule: JoinRule::Invite,
                membership: Membership::Join,
                low_priority: false,
                favourite: true,
                thread: false,
            },
            graph: &graph,
        },
    };
    let stack = settings.stack(&cx).expect("the stack builds");
    known
        .iter()
        .map(|k| stack.inspect(k.meta.key).expect("the key inspects").value)
        .collect()
}

#[expect(
    clippy::panic,
    reason = "a value the setting never holds fails the test"
)]
fn place(known: &Known, value: &Value) -> usize {
    known
        .values
        .iter()
        .position(|v| v == value)
        .unwrap_or_else(|| panic!("{} has no such value", known.meta.key))
}

/// The directory of one test.
fn directory(test: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-unread-any")
        .join(test)
}

/// The values around the lost place: none, the safest above and below it,
/// and looser ones above, below and both. A store takes some 50 ms to load
/// in a debug build, so not every pair is looked at.
fn arounds(known: &[Known]) -> Vec<Around> {
    [
        (None, None),
        (Some(0), Some(0)),
        (Some(1), None),
        (Some(0), Some(1)),
        (Some(2), Some(1)),
    ]
    .into_iter()
    .map(|(application, narrower)| Around {
        application: entries(known, Section::Application, application),
        account: entries(known, Section::Account, narrower),
        room: entries(known, Section::Room, narrower),
    })
    .collect()
}

/// Compares a store that lost a place with the stores in which it held each
/// value, and none: a setting with an order that the place may set is never
/// less safe, and any other setting is as if the place held nothing. Answers
/// how many settings the loss changed.
fn compare(
    known: &[Known],
    scope: Section,
    lost: &[Value],
    none: &[Value],
    held: &[Vec<Value>],
    what: &str,
) -> usize {
    let mut changed = 0;
    for (at, k) in known.iter().enumerate() {
        let key = k.meta.key;
        if !(k.ordered && may_set(k.meta, scope)) {
            assert_eq!(lost[at], none[at], "{what}: {key} changed");
            continue;
        }
        let lost = place(k, &lost[at]);
        for held in held.iter().map(Vec::as_slice).chain([none]) {
            assert!(
                lost <= place(k, &held[at]),
                "{what}: {key} is less safe than with a value"
            );
        }
        changed += usize::from(lost != place(k, &none[at]));
    }
    changed
}

/// Every value a place may hold, all settings at once.
fn held(known: &[Known], scope: Section) -> Vec<Map<String, Value>> {
    let most = known.iter().map(|k| k.values.len()).max().unwrap_or(0);
    (0..most)
        .map(|turn| entries(known, scope, Some(turn)))
        .collect()
}

#[test]
fn a_lost_place_is_never_less_safe_than_any_value_it_held() {
    let known = known();
    assert!(known.iter().filter(|k| k.ordered).count() > 10);
    let dir = directory("places");
    for row in rows() {
        let held = held(&known, row.scope);
        let mut changed = vec![0; row.broken.len()];
        for around in arounds(&known) {
            let read = |entries: &Map<String, Value>| {
                in_room(&store(&dir, &(row.readable)(entries, &around)), &known)
            };
            let none = read(&Map::new());
            let held: Vec<Vec<Value>> = held.iter().map(read).collect();
            for (way, broken) in row.broken.iter().enumerate() {
                let lost = in_room(&store(&dir, &broken(&around)), &known);
                let what = format!("{}, way {way}", row.name);
                changed[way] += compare(&known, row.scope, &lost, &none, &held, &what);
            }
        }
        // Each way is a loss, and not read as nothing.
        assert!(changed.iter().all(|n| *n > 0), "{}: {changed:?}", row.name);
    }
}

/// "A key is given twice, is null or fails the schema or its type", and a
/// group of keys that is no object: in the profile's file.
#[test]
fn a_lost_key_or_group_is_never_less_safe_than_any_value_it_held() {
    let known = known();
    let dir = directory("keys");
    let scope = Section::Profile;
    let all = entries(&known, scope, Some(0));
    let keys = |text: fn(&str, &Value) -> String| {
        let list: Vec<String> = all.iter().map(|(key, value)| text(key, value)).collect();
        format!("{{ {} }}", list.join(", "))
    };
    let mut groups: Vec<&str> = all.keys().filter_map(|key| key.split('.').next()).collect();
    groups.dedup();
    let ways = [
        keys(|key, _| format!("{}: null", json!(key))),
        keys(|key, _| format!("{}: [[]]", json!(key))),
        keys(|key, value| format!("{0}: {value}, {0}: {value}", json!(key))),
        object(
            &Map::new(),
            &groups
                .iter()
                .map(|group| format!("{}: 1", json!(group)))
                .collect::<Vec<_>>(),
        ),
    ];
    for around in arounds(&known) {
        let read = |text: String| {
            let files = files([
                (APPLICATION, object(&around.application, &[])),
                (PROFILE, text),
                (ACCOUNT, account_file(&around)),
            ]);
            in_room(&store(&dir, &files), &known)
        };
        let none = read("{}".to_owned());
        let held: Vec<Vec<Value>> = held(&known, scope)
            .iter()
            .map(|entries| read(object(entries, &[])))
            .collect();
        for (way, text) in ways.iter().enumerate() {
            let lost = read(text.clone());
            compare(
                &known,
                scope,
                &lost,
                &none,
                &held,
                &format!("key way {way}"),
            );
        }
        // One lost key alone changes no other. Looked at with nothing
        // around it, since a store for each key takes its time.
        let bare = around.application.is_empty() && around.account.is_empty();
        for k in known.iter().filter(|k| bare && may_set(k.meta, scope)) {
            let lost = read(format!("{{ {}: null }}", json!(k.meta.key)));
            for (at, other) in known.iter().enumerate() {
                if other.meta.key != k.meta.key {
                    assert_eq!(lost[at], none[at], "{} changed", other.meta.key);
                }
            }
        }
    }
}

/// The sealed room settings, which take the place of the tables.
#[test]
fn lost_sealed_settings_are_never_less_safe_than_any_they_held() {
    let known = known();
    let dir = directory("sealed");
    for around in arounds(&known) {
        let read = |rooms: RoomsText| {
            let files = files([
                (APPLICATION, object(&around.application, &[])),
                (ACCOUNT, object(&around.account, &[])),
            ]);
            let mut settings = store(&dir, &files);
            settings.set_rooms(ACCT, rooms).expect("the store takes it");
            in_room(&settings, &known)
        };
        let sealed = |entries: &Map<String, Value>| {
            RoomsText::Text(format!(
                "{{ {} }}",
                tables("rooms", ROOM, &object(entries, &[]))
            ))
        };
        let none = read(RoomsText::Missing);
        let held: Vec<Vec<Value>> = held(&known, Section::Room)
            .iter()
            .map(|entries| read(sealed(entries)))
            .collect();
        for lost in [RoomsText::Unread, RoomsText::Text("{".to_owned())] {
            let lost = read(lost);
            compare(&known, Section::Room, &lost, &none, &held, "sealed");
        }
    }
}

/// A chain of eight profiles whose base would be the ninth, against the same
/// chain one profile shorter, whose last base is read.
#[test]
fn a_ninth_profile_is_never_less_safe_than_any_value_it_held() {
    let known = known();
    let dir = directory("ninth");
    let chain = |length: usize, last: &Map<String, Value>, around: &Around| {
        let mut files = based(around, r#""extends": "p1""#);
        for at in 1..length {
            let name = format!("profiles/p{at}/settings.jsonc");
            let text = if at + 1 == length {
                object(last, &[])
            } else {
                format!(r#"{{ "extends": "p{}" }}"#, at + 1)
            };
            files.insert(name, text);
        }
        in_room(&store(&dir, &files), &known)
    };
    for around in arounds(&known) {
        let none = chain(8, &Map::new(), &around);
        let held: Vec<Vec<Value>> = held(&known, Section::Profile)
            .iter()
            .map(|entries| chain(8, entries, &around))
            .collect();
        for entries in [Map::new(), entries(&known, Section::Profile, Some(1))] {
            let lost = chain(9, &entries, &around);
            compare(&known, Section::Profile, &lost, &none, &held, "ninth");
        }
    }
}

/// "These are not unreadable."
#[test]
fn what_was_never_in_force_changes_nothing() {
    let known = known();
    let dir = directory("nothing");
    let cases: [Named; 7] = [
        ("a key that names no setting", |around| {
            let mut files = based(around, r#""network.require_torr": null"#);
            files.insert(POLICY.to_owned(), r#"{ "nothing.here": null }"#.to_owned());
            files
        }),
        ("a condition Kyubi does not know", |around| {
            based(around, r#""[full_moon]": 1"#)
        }),
        ("a table keyed by an alias", |around| {
            let mut files = based(around, "");
            files.insert(
                ACCOUNT.to_owned(),
                object(
                    &around.account,
                    &[tables("rooms", ROOM, &object(&around.room, &[]))
                        .replace(" }}", r##" }, "#room:example.org": 1 }"##)],
                ),
            );
            files
        }),
        ("an extends in default", |around| {
            let mut files = based(around, r#""extends": "default""#);
            files.insert(
                "profiles/default/settings.jsonc".to_owned(),
                r#"{ "extends": 5 }"#.to_owned(),
            );
            files
        }),
        ("a base already in the chain", |around| {
            let mut files = based(around, r#""extends": "other""#);
            files.insert(
                "profiles/other/settings.jsonc".to_owned(),
                r#"{ "extends": "work" }"#.to_owned(),
            );
            files
        }),
        ("a profile that is its own base", |around| {
            based(around, r#""extends": "work""#)
        }),
        ("a file that does not exist", |around| {
            let mut files = based(around, "");
            files.remove(PROFILE);
            files
        }),
    ];
    for around in arounds(&known) {
        let none = in_room(&store(&dir, &based(&around, "")), &known);
        for (name, broken) in &cases {
            let read = in_room(&store(&dir, &broken(&around)), &known);
            assert_eq!(read, none, "{name}");
        }
        // A key its layer may not set: broken in the account's file.
        let mut outside = based(&around, "");
        let keys: Vec<String> = known
            .iter()
            .filter(|k| !may_set(k.meta, Section::Account))
            .map(|k| format!("{}: null", json!(k.meta.key)))
            .collect();
        assert_ne!(keys.len(), 0, "no setting is refused in an account's file");
        let mut more = keys;
        more.push(room_table(&around));
        outside.insert(ACCOUNT.to_owned(), object(&around.account, &more));
        assert_eq!(in_room(&store(&dir, &outside), &known), none);
    }
}
