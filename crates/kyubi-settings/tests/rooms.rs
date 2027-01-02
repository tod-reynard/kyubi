// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's sealed room settings as the store holds them
//! ([configuration.md, Sealed room settings](../../../docs/configuration.md#sealed-room-settings),
//! D146): what the actor gives resolves in the room, an edit gives the text
//! to seal, and what cannot be read counts as the safest values.

use std::path::PathBuf;
use std::sync::Arc;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings::{
    Facts, JoinRule, Membership, ParentEvent, RoomFacts, SpaceGraph, System,
};
use kyubi_settings::accounts::MemoryVault;
use kyubi_settings::edit::EditOp;
use kyubi_settings::rooms::{RoomReport, RoomsText};
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, FileId, Options, Origin, Place, Role, Settings};
use kyubi_settings::write::{Edit, Target, WriteError};
use serde_json::{Value, json};

const ACCT: &str = "acct-a";
const ROOM: &str = "!r:example.org";
const SPACE: &str = "!s:example.org";
const SUBSPACE: &str = "!inside:example.org";
const OTHER: &str = "!other:example.org";
const AUTOLOAD: &str = "privacy.media.autoload";
const TYPING: &str = "privacy.activity.typing_notices";
const SORT: &str = "interface.navigator.sort";

/// The store over an account file with `account`, and nothing else.
fn load(test: &str, account: &str) -> Settings {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-rooms")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    let file = dir.join("accounts").join(ACCT).join("settings.jsonc");
    std::fs::create_dir_all(file.parent().expect("a parent")).expect("directories");
    std::fs::write(file, account).expect("the account file");
    let mut settings = Settings::load(Options {
        config: dir,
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
            profile: "default".to_owned(),
            network: NetworkPolicy::Direct,
        },
    );
    settings
}

fn give(settings: &mut Settings, rooms: RoomsText) {
    settings.set_rooms(ACCT, rooms).expect("the store takes it");
}

/// `key` in [`ROOM`], which is in [`SPACE`], as the actor asks for it.
fn at(settings: &Settings, key: &str) -> Option<Value> {
    at_when(settings, key, false)
}

/// As [`at`], in a room that is encrypted and a favourite when `marked`.
fn at_when(settings: &Settings, key: &str, marked: bool) -> Option<Value> {
    let (facts, graph) = facts(marked);
    settings
        .room_values(ACCT, ROOM, facts, &graph, &[key.to_owned()])
        .remove(0)
}

/// What the actor says of [`ROOM`], encrypted and a favourite when `marked`,
/// and of [`SPACE`].
fn facts(marked: bool) -> (Facts, SpaceGraph) {
    let room = |id: &str, joined_space, children, parents| RoomFacts {
        id: id.as_bytes().to_vec(),
        joined_space,
        children,
        child_level: 50,
        parents,
        settings_parent: None,
    };
    let parent = ParentEvent {
        parent: SPACE.as_bytes().to_vec(),
        canonical: true,
        sender_level: 100,
    };
    let graph = SpaceGraph {
        rooms: vec![
            room(ROOM, false, Vec::new(), vec![parent]),
            room(SPACE, true, vec![ROOM.as_bytes().to_vec()], Vec::new()),
        ],
    };
    let facts = Facts {
        os: System::Linux,
        direct: false,
        encrypted: marked,
        join_rule: JoinRule::Invite,
        membership: Membership::Join,
        low_priority: false,
        favourite: marked,
        thread: false,
    };
    (facts, graph)
}

fn edit(target: Target, key: &str, op: EditOp) -> Edit {
    Edit {
        target,
        condition: None,
        key: key.to_owned(),
        op,
    }
}

fn room() -> Target {
    Target::Room {
        account: ACCT.to_owned(),
        room: ROOM.to_owned(),
    }
}

fn space() -> Target {
    Target::Space {
        account: ACCT.to_owned(),
        space: SPACE.to_owned(),
    }
}

/// A set reaches the room once the actor gives the text back, and not
/// before; a reset takes it away again; and each edit of a batch applies to
/// what the one before it gave.
#[test]
fn an_edit_holds_once_its_text_is_given_back() {
    let mut settings = load("edit", "{}");
    give(&mut settings, RoomsText::Missing);
    assert_eq!(at(&settings, AUTOLOAD), Some(json!("joined")));
    let text = settings
        .edit_rooms(
            ACCT,
            &[
                edit(room(), AUTOLOAD, EditOp::Set(json!("all"))),
                edit(room(), TYPING, EditOp::Set(json!(true))),
                edit(space(), AUTOLOAD, EditOp::Set(json!("never"))),
            ],
        )
        .expect("the edits apply");
    assert_eq!(
        at(&settings, AUTOLOAD),
        Some(json!("joined")),
        "not yet on disk"
    );
    give(&mut settings, RoomsText::Text(text));
    assert_eq!(at(&settings, AUTOLOAD), Some(json!("all")));
    assert_eq!(at(&settings, TYPING), Some(json!(true)));
    assert_eq!(
        settings.occurrences(TYPING).len(),
        1,
        "the editor's \"also set in\" finds it"
    );

    let text = settings
        .edit_rooms(ACCT, &[edit(room(), AUTOLOAD, EditOp::Remove)])
        .expect("the reset applies");
    give(&mut settings, RoomsText::Text(text));
    assert_eq!(
        at(&settings, AUTOLOAD),
        Some(json!("never")),
        "the space's value shows through"
    );
    assert_eq!(at(&settings, TYPING), Some(json!(true)));
    let held = settings.rooms(ACCT).expect("given");
    assert!(held.diagnostics.is_empty(), "{:?}", held.diagnostics);
}

/// Settings that could not be read, or do not parse, count as the safest in
/// every room and refuse an edit, which would lose them; before any were
/// given nothing resolves.
#[test]
fn room_settings_that_cannot_be_read_count_as_the_safest() {
    let mut settings = load("unread", r#"{ "privacy.media.autoload": "all" }"#);
    let set = edit(room(), TYPING, EditOp::Set(json!(true)));
    assert_eq!(at(&settings, AUTOLOAD), None);
    assert!(matches!(
        settings.edit_rooms(ACCT, std::slice::from_ref(&set)),
        Err(WriteError::RoomsUnread)
    ));
    for lost in [
        RoomsText::Unread,
        RoomsText::Text("{".to_owned()),
        RoomsText::Text("[]".to_owned()),
        RoomsText::Text(String::from(r#"{ "rooms": 1, "spaces": 1 }"#)),
    ] {
        give(&mut settings, lost.clone());
        assert_eq!(at(&settings, AUTOLOAD), Some(json!("never")));
        let id = FileId::Rooms(ACCT.to_owned());
        assert_eq!(settings.unread_files().collect::<Vec<_>>(), [&id]);
    }
    give(&mut settings, RoomsText::Unread);
    assert!(matches!(
        settings.edit_rooms(ACCT, std::slice::from_ref(&set)),
        Err(WriteError::RoomsUnread)
    ));
    give(&mut settings, RoomsText::Missing);
    assert_eq!(at(&settings, AUTOLOAD), Some(json!("all")));
    settings.reload().expect("reloads");
    assert_eq!(at(&settings, AUTOLOAD), Some(json!("all")), "kept");
    settings.forget_account(ACCT);
    assert!(settings.rooms(ACCT).is_none());
}

/// A table in the account's own settings still applies until it is moved; a
/// sealed value takes its place, also where the plain one is broken, and a
/// broken sealed one counts as the safest over a plain one.
#[test]
fn a_plain_table_applies_beneath_the_sealed_one() {
    let table = |inner: &str| format!(r#"{{ "rooms": {{ "{ROOM}": {{ {inner} }} }} }}"#);
    let sealed = |inner: &str| RoomsText::Text(table(inner));
    let mut settings = load("plain", &table(r#""privacy.media.autoload": "all""#));
    give(&mut settings, RoomsText::Missing);
    assert_eq!(at(&settings, AUTOLOAD), Some(json!("all")));
    give(
        &mut settings,
        sealed(r#""privacy.media.autoload": "joined""#),
    );
    assert_eq!(at(&settings, AUTOLOAD), Some(json!("joined")));
    give(&mut settings, sealed(r#""privacy.media.autoload": 1"#));
    assert_eq!(at(&settings, AUTOLOAD), Some(json!("never")));

    let mut settings = load("plain-broken", &table(r#""privacy.media.autoload": 1"#));
    give(&mut settings, RoomsText::Missing);
    assert_eq!(at(&settings, AUTOLOAD), Some(json!("never")));
    give(&mut settings, sealed(r#""privacy.media.autoload": "all""#));
    assert_eq!(at(&settings, AUTOLOAD), Some(json!("all")));
}

/// Where one of the two files is lost, no value and no condition block of
/// the other loosens the room: the lost one may have held a stricter block.
#[test]
fn neither_file_loosens_a_room_the_other_lost() {
    let table = |inner: &str| format!(r#"{{ "rooms": {{ "{ROOM}": {{ {inner} }} }} }}"#);
    let sealed = |inner: &str| RoomsText::Text(table(inner));
    let all = r#""privacy.media.autoload": "all""#;
    let block = |name: &str, value: &str| {
        format!(r#""[{name}]": {{ "privacy.media.autoload": "{value}" }}"#)
    };

    let mut settings = load("beside", &table(&block("encrypted", "never")));
    give(&mut settings, sealed(all));
    assert_eq!(at_when(&settings, AUTOLOAD, true), Some(json!("never")));
    assert_eq!(at(&settings, AUTOLOAD), Some(json!("all")));
    for (n, lost) in ["{ not JSON", r#"{ "rooms": 1 }"#].into_iter().enumerate() {
        let mut settings = load(&format!("beside-lost-{n}"), lost);
        for text in [all, &block("favourite", "all")] {
            give(&mut settings, sealed(text));
            assert_eq!(
                at_when(&settings, AUTOLOAD, true),
                Some(json!("never")),
                "{lost} beside {text}"
            );
        }
    }

    let mut settings = load("beside-block", &table(&block("favourite", "all")));
    give(&mut settings, RoomsText::Missing);
    assert_eq!(at_when(&settings, AUTOLOAD, true), Some(json!("all")));
    give(&mut settings, RoomsText::Unread);
    assert_eq!(at_when(&settings, AUTOLOAD, true), Some(json!("never")));
}

/// An edit is checked as every other one is, and is for a room or a space of
/// the account whose settings it changes.
#[test]
fn an_edit_is_for_a_room_of_its_account() {
    let mut settings = load("targets", "{}");
    give(&mut settings, RoomsText::Missing);
    let other = Target::Room {
        account: "acct-b".to_owned(),
        room: ROOM.to_owned(),
    };
    for target in [Target::Application, Target::Account(ACCT.to_owned()), other] {
        assert!(matches!(
            settings.edit_rooms(ACCT, &[edit(target, AUTOLOAD, EditOp::Set(json!("all")))]),
            Err(WriteError::InvalidTarget)
        ));
    }
    let tor = edit(room(), "network.tor.required", EditOp::Set(json!(false)));
    assert!(matches!(
        settings.edit_rooms(ACCT, &[tor]),
        Err(WriteError::NotPermitted(_))
    ));
}

/// `interface.navigator.sort` in each of two spaces, the second inside the first, as
/// the navigator asks for it: the space's own value, and the one that
/// applies.
fn orders(settings: &Settings) -> Vec<(Option<Value>, Option<Value>)> {
    let node = |id: &str, children| RoomFacts {
        id: id.as_bytes().to_vec(),
        joined_space: true,
        children,
        child_level: 50,
        parents: Vec::new(),
        settings_parent: None,
    };
    let graph = SpaceGraph {
        rooms: vec![
            node(SPACE, vec![SUBSPACE.as_bytes().to_vec()]),
            node(SUBSPACE, Vec::new()),
        ],
    };
    let facts = Facts {
        os: System::Linux,
        direct: false,
        encrypted: false,
        join_rule: JoinRule::Invite,
        membership: Membership::Join,
        low_priority: false,
        favourite: false,
        thread: false,
    };
    settings.in_spaces(ACCT, &[(SPACE, facts), (SUBSPACE, facts)], &graph, SORT)
}

/// D450: a space's own order is the one set on it, sealed or in the
/// account's plain file. A space inside it takes that order as any setting,
/// and has none of its own for it.
#[test]
fn a_space_s_own_order_is_not_the_one_it_takes() {
    let name = || Some(json!("name"));
    let none = [(None, None), (None, None)];
    let mut settings = load("own-order", "{}");
    assert_eq!(orders(&settings), none, "not given yet");
    give(&mut settings, RoomsText::Missing);
    assert_eq!(orders(&settings), none);

    let set = |target| edit(target, SORT, EditOp::Set(json!("name")));
    let text = settings
        .edit_rooms(ACCT, &[set(space())])
        .expect("a space takes an order");
    give(&mut settings, RoomsText::Text(text));
    let taken = "the inner space takes it, and has none of its own";
    assert_eq!(
        orders(&settings),
        [(name(), name()), (None, None)],
        "{taken}"
    );

    let refused = settings.edit_rooms(ACCT, &[set(room())]);
    assert!(refused.is_err(), "a room has no list to order");

    let text = settings
        .edit_rooms(ACCT, &[edit(space(), SORT, EditOp::Remove)])
        .expect("the way back");
    give(&mut settings, RoomsText::Text(text));
    assert_eq!(orders(&settings), none);

    give(&mut settings, RoomsText::Unread);
    assert_eq!(orders(&settings), none, "a lost file has no order");

    let plain =
        format!(r#"{{ "spaces": {{ "{SPACE}": {{ "interface.navigator.sort": "name" }} }} }}"#);
    let mut settings = load("own-order-plain", &plain);
    give(&mut settings, RoomsText::Missing);
    assert_eq!(orders(&settings)[0], (name(), name()));
    let refused = settings.edit_rooms(ACCT, &[edit(space(), SORT, EditOp::Remove)]);
    assert!(
        matches!(refused, Err(WriteError::InPlainFile)),
        "said, and not a change that changes nothing"
    );
}

fn report(settings: &Settings, space: bool) -> RoomReport {
    let (facts, graph) = facts(false);
    let place = if space {
        Place::Space {
            id: SPACE,
            facts,
            graph: &graph,
        }
    } else {
        Place::Room {
            id: ROOM,
            facts,
            graph: &graph,
        }
    };
    settings.report_room(ACCT, place).expect("a report")
}

/// A report lists what the room can hold, tells its own values from those of
/// its space, and names neither.
#[test]
fn a_report_says_where_a_rooms_values_come_from() {
    let mut settings = load("report", "{}");
    let text = json!({
        "spaces": { SPACE: { AUTOLOAD: "never", TYPING: true } },
        "rooms": { ROOM: { AUTOLOAD: "all" } },
    });
    give(&mut settings, RoomsText::Text(text.to_string()));

    let room = report(&settings, false);
    assert!(!room.space);
    assert!(!room.settings.contains_key("network.tor.required"));
    let autoload = &room.settings[AUTOLOAD];
    assert_eq!(autoload.inspection.value, json!("all"));
    assert_eq!(autoload.own, Some(json!("all")));
    let own = &autoload.inspection.layers[autoload.layer.expect("its own layer")];
    assert_eq!(own.role, Role::Winner);
    let receipts = &room.settings[TYPING];
    assert_eq!((receipts.layer, &receipts.own), (None, &None));
    let from: Vec<&Origin> = receipts
        .inspection
        .layers
        .iter()
        .map(|l| &l.origin)
        .collect();
    assert_eq!(from, [&Origin::Space(String::new())]);

    let space = report(&settings, true);
    assert!(space.space);
    let autoload = &space.settings[AUTOLOAD];
    assert_eq!(autoload.own, Some(json!("never")));
    assert!(autoload.layer.is_some());
    // The order a space's rooms are listed in is no setting of a room (D450).
    let has_order = |report: &RoomReport| report.settings.contains_key("interface.navigator.sort");
    assert!(has_order(&space) && !has_order(&room));
    for report in [&room, &space] {
        let said = format!("{report:?}");
        assert!(!said.contains("example.org") && !said.contains(ACCT));
    }
}

/// Clearing takes everything one room sets, what could not be read and its
/// condition blocks included, and nothing of another room or space.
#[test]
fn clearing_a_room_leaves_the_others() {
    const OTHER: &str = "!other:example.org";
    let mut settings = load("clear", "{}");
    let text = format!(
        r#"{{
  // Kept.
  "spaces": {{ "{SPACE}": {{ "{AUTOLOAD}": "never" }} }},
  "rooms": {{
    "{ROOM}": {{ "{AUTOLOAD}": "all", "{TYPING}": 3, "[encrypted]": {{ "{AUTOLOAD}": "all" }} }},
    "{OTHER}": {{ "{TYPING}": true }},
  }},
}}
"#
    );
    give(&mut settings, RoomsText::Text(text));
    let text = settings.clear_room(ACCT, &room()).expect("cleared");
    assert!(!text.contains(ROOM));
    assert!(text.contains(OTHER) && text.contains("// Kept."));
    give(&mut settings, RoomsText::Text(text.clone()));
    assert_eq!(at_when(&settings, AUTOLOAD, true), Some(json!("never")));
    assert_eq!(settings.unread_files().count(), 0);

    let again = settings.clear_room(ACCT, &room()).expect("nothing to do");
    assert_eq!(again, text);
    let text = settings.clear_room(ACCT, &space()).expect("cleared");
    assert!(text.contains(OTHER) && !text.contains(SPACE));
    assert!(matches!(
        settings.clear_room(ACCT, &Target::Application),
        Err(WriteError::InvalidTarget)
    ));
    give(&mut settings, RoomsText::Unread);
    assert!(matches!(
        settings.clear_room(ACCT, &room()),
        Err(WriteError::RoomsUnread)
    ));
}

const LEVEL: &str = "notifications.messages.level";

/// `notifications.messages.level` in two rooms of the account, the first in the
/// space and the second in none, as the account's actor asks for it: the
/// value, whether the room sets it, and whether a policy does.
fn levels(settings: &Settings) -> Vec<Option<(Value, bool, bool)>> {
    let (facts, mut graph) = facts(false);
    graph.rooms.push(RoomFacts {
        id: OTHER.as_bytes().to_vec(),
        joined_space: false,
        children: Vec::new(),
        child_level: 0,
        parents: Vec::new(),
        settings_parent: None,
    });
    let found = settings.in_rooms(ACCT, &[(ROOM, facts), (OTHER, facts)], &graph, LEVEL);
    found
        .into_iter()
        .map(|found| found.map(|f| (f.value, f.own, f.locked)))
        .collect()
}

/// D500: a room without a level of its own takes its space's, and else the
/// account's; and every room is answered as it is alone.
#[test]
fn a_room_s_level_defers_to_the_next_scope_outside_it() {
    let is = |value: &str, own| Some((json!(value), own, false));
    let mut settings = load("levels", "{}");
    assert_eq!(levels(&settings), [None, None], "not given yet");
    give(&mut settings, RoomsText::Missing);
    let outermost = [is("mentions", false), is("mentions", false)];
    assert_eq!(levels(&settings), outermost);

    let set = |target, level: &str| edit(target, LEVEL, EditOp::Set(json!(level)));
    let steps = [
        (
            set(space(), "quiet"),
            [is("quiet", false), is("mentions", false)],
        ),
        (set(room(), "all"), [is("all", true), is("mentions", false)]),
        (
            edit(space(), LEVEL, EditOp::Remove),
            [is("all", true), is("mentions", false)],
        ),
        (edit(room(), LEVEL, EditOp::Remove), outermost.clone()),
    ];
    for (change, expected) in steps {
        let text = settings.edit_rooms(ACCT, &[change]).expect("allowed");
        give(&mut settings, RoomsText::Text(text));
        assert_eq!(levels(&settings), expected);
        // The shared answer is the one each room has by itself.
        let alone = at(&settings, LEVEL);
        assert_eq!(
            alone,
            expected[0].as_ref().map(|(value, _, _)| value.clone())
        );
    }

    let mut settings = load(
        "levels-account",
        r#"{ "notifications.messages.level": "mute" }"#,
    );
    give(&mut settings, RoomsText::Missing);
    assert_eq!(levels(&settings), [is("mute", false), is("mute", false)]);

    let blocks = r#"{ "[favourite]": { "notifications.messages.level": "all" } }"#;
    let mut settings = load("levels-condition", blocks);
    give(&mut settings, RoomsText::Missing);
    assert_eq!(levels(&settings), outermost, "neither is a favourite");
}

/// Rooms alike in all that a value can depend on share one answer. Each room
/// here is in some of two spaces with a level each, says itself that it is
/// in one or not, with or without the power to say so, and is a favourite or
/// not, which a condition asks; one sets its own level and one is given a
/// parent by the user. Every answer is the one the room has by itself.
#[test]
fn every_room_has_the_answer_it_has_by_itself() {
    const SPACES: [&str; 2] = ["!s0:example.org", "!s1:example.org"];
    let (plain, _) = facts(false);
    let bytes = |id: &str| id.as_bytes().to_vec();
    let node = |id: &str, joined_space| RoomFacts {
        id: bytes(id),
        joined_space,
        children: Vec::new(),
        child_level: 50,
        parents: Vec::new(),
        settings_parent: None,
    };
    let mut graph = SpaceGraph {
        rooms: SPACES.map(|id| node(id, true)).into(),
    };
    let mut rooms = Vec::new();
    for n in 0..80_usize {
        let (id, says) = (format!("!r{n}:example.org"), n / 4 % 5);
        for (at, space) in graph.rooms.iter_mut().take(2).enumerate() {
            if n >> at & 1 == 1 {
                space.children.push(bytes(&id));
            }
        }
        let mut room = node(&id, false);
        room.parents.extend((says > 0).then(|| ParentEvent {
            parent: bytes(SPACES[says % 2]),
            canonical: n % 3 == 0,
            sender_level: if says > 2 { 100 } else { 0 },
        }));
        graph.rooms.push(room);
        let favourite = n / 20 % 2 == 1;
        rooms.push((id, Facts { favourite, ..plain }));
    }
    let text = r#"{ "[favourite]": { "notifications.messages.level": "mute" },
        "rooms": { "!r7:example.org": { "settings_parent": "!s0:example.org" } } }"#;
    let mut settings = load("levels-kin", text);
    give(&mut settings, RoomsText::Missing);
    let in_space = |space: &str| Target::Space {
        account: ACCT.to_owned(),
        space: space.to_owned(),
    };
    let own = Target::Room {
        account: ACCT.to_owned(),
        room: "!r9:example.org".to_owned(),
    };
    let level = |target, level: &str| edit(target, LEVEL, EditOp::Set(json!(level)));
    let changes = [
        level(in_space(SPACES[0]), "quiet"),
        level(in_space(SPACES[1]), "all"),
        level(own, "mentions"),
    ];
    let text = settings.edit_rooms(ACCT, &changes).expect("allowed");
    give(&mut settings, RoomsText::Text(text));

    let asked: Vec<(&str, Facts)> = rooms.iter().map(|(id, f)| (id.as_str(), *f)).collect();
    let together = settings.in_rooms(ACCT, &asked, &graph, LEVEL);
    let mut met = std::collections::BTreeSet::new();
    for ((id, facts), found) in asked.iter().zip(&together) {
        let alone = settings.room_values(ACCT, id, *facts, &graph, &[LEVEL.to_owned()]);
        let found = found.as_ref().map(|found| found.value.clone());
        assert_eq!(found, alone[0], "{id}");
        met.insert(found.map(|value| value.to_string()));
    }
    assert_eq!(met.len(), 4, "each level is met: {met:?}");
}

/// A value is called certain only where neither the facts of the room nor its
/// spaces could make it another: where no condition sets it, and no space
/// unless the room itself does. Each answer is compared with the ones the room
/// has as a favourite and in the space.
#[test]
fn a_certain_value_is_the_same_whatever_the_room_is_in() {
    const UPLOAD: &str = "security.encryption.backup_upload";
    const SPACE: &str = "!s:example.org";
    let (plain, _) = facts(false);
    let favourite = Facts {
        favourite: true,
        ..plain
    };
    let node = |id: &str, children: &[&str]| RoomFacts {
        id: id.as_bytes().to_vec(),
        joined_space: !children.is_empty(),
        children: children.iter().map(|c| c.as_bytes().to_vec()).collect(),
        child_level: 50,
        parents: Vec::new(),
        settings_parent: None,
    };
    let apart = SpaceGraph {
        rooms: vec![node(ROOM, &[])],
    };
    let inside = SpaceGraph {
        rooms: vec![node(ROOM, &[]), node(SPACE, &[ROOM])],
    };
    let space = || Target::Space {
        account: ACCT.to_owned(),
        space: SPACE.to_owned(),
    };
    let room = || Target::Room {
        account: ACCT.to_owned(),
        room: ROOM.to_owned(),
    };
    let off = |target| edit(target, UPLOAD, EditOp::Set(json!(false)));
    let on = |target| edit(target, UPLOAD, EditOp::Set(json!(true)));
    let if_favourite = r#"{ "[favourite]": { "security.encryption.backup_upload": false } }"#;
    let all_off = r#"{ "security.encryption.backup_upload": false }"#;
    for (name, text, changes, certain) in [
        ("default", "{}", vec![], true),
        ("account", all_off, vec![], true),
        ("condition", if_favourite, vec![], false),
        ("space", "{}", vec![off(space())], false),
        ("room", "{}", vec![on(room())], true),
        ("both", "{}", vec![off(space()), on(room())], true),
        ("all", if_favourite, vec![off(space()), on(room())], false),
    ] {
        let mut settings = load(&format!("certain-{name}"), text);
        give(&mut settings, RoomsText::Missing);
        if !changes.is_empty() {
            let text = settings.edit_rooms(ACCT, &changes).expect("allowed");
            give(&mut settings, RoomsText::Text(text));
        }
        let mut values = std::collections::BTreeSet::new();
        for facts in [plain, favourite] {
            for graph in [&apart, &inside, &SpaceGraph { rooms: Vec::new() }] {
                let found = settings.in_rooms(ACCT, &[(ROOM, facts)], graph, UPLOAD);
                let found = found[0].as_ref().expect("it resolves");
                assert_eq!(found.certain, certain, "{name}");
                values.insert(found.value == json!(true));
            }
        }
        assert!(!certain || values.len() == 1, "{name}: {values:?}");
    }

    let mut settings = load("certain-lost", "{}");
    give(&mut settings, RoomsText::Unread);
    let found = settings.in_rooms(ACCT, &[(ROOM, plain)], &apart, UPLOAD);
    assert!(found[0].as_ref().is_none_or(|found| !found.certain));
}
