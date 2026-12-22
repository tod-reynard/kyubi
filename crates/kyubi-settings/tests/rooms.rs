// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's sealed room settings as the store holds them
//! ([configuration.md, Sealed room settings](../../../docs/configuration.md#sealed-room-settings),
//! D146): what the actor gives resolves in the room, an edit gives the text
//! to seal, and what cannot be read counts as the safest values.

use std::path::PathBuf;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings::{Facts, JoinRule, Membership, ParentEvent, RoomFacts, SpaceGraph};
use kyubi_settings::edit::EditOp;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, FileId, Options, Settings};
use kyubi_settings::write::{Edit, Target, WriteError};
use serde_json::{Value, json};

const ACCT: &str = "acct-a";
const ROOM: &str = "!r:example.org";
const SPACE: &str = "!s:example.org";
const AUTOLOAD: &str = "privacy.media.autoload";
const RECEIPTS: &str = "privacy.receipts.public";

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
        direct: false,
        encrypted: marked,
        join_rule: JoinRule::Invite,
        membership: Membership::Join,
        low_priority: false,
        favourite: marked,
        thread: false,
    };
    settings
        .room_values(ACCT, ROOM, facts, &graph, &[key.to_owned()])
        .remove(0)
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
                edit(room(), RECEIPTS, EditOp::Set(json!(true))),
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
    assert_eq!(at(&settings, RECEIPTS), Some(json!(true)));
    assert_eq!(
        settings.occurrences(RECEIPTS).len(),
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
    assert_eq!(at(&settings, RECEIPTS), Some(json!(true)));
    let held = settings.rooms(ACCT).expect("given");
    assert!(held.diagnostics.is_empty(), "{:?}", held.diagnostics);
}

/// Settings that could not be read, or do not parse, count as the safest in
/// every room and refuse an edit, which would lose them; before any were
/// given nothing resolves.
#[test]
fn room_settings_that_cannot_be_read_count_as_the_safest() {
    let mut settings = load("unread", r#"{ "privacy.media.autoload": "all" }"#);
    let set = edit(room(), RECEIPTS, EditOp::Set(json!(true)));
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

/// A table in the account's settings file still applies, with a warning; a
/// sealed value takes its place, also where the plain one is broken, and a
/// broken sealed one counts as the safest over a plain one.
#[test]
fn a_plain_table_applies_beneath_the_sealed_one() {
    let table = |inner: &str| format!(r#"{{ "rooms": {{ "{ROOM}": {{ {inner} }} }} }}"#);
    let sealed = |inner: &str| RoomsText::Text(table(inner));
    let mut settings = load("plain", &table(r#""privacy.media.autoload": "all""#));
    let codes: Vec<_> = settings
        .file(&FileId::Account(ACCT.to_owned()))
        .expect("the account's file")
        .diagnostics
        .iter()
        .map(|d| d.code)
        .collect();
    assert_eq!(codes, ["unsealed-rooms"]);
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
    let tor = edit(room(), "network.require_tor", EditOp::Set(json!(false)));
    assert!(matches!(
        settings.edit_rooms(ACCT, &[tor]),
        Err(WriteError::NotPermitted(_))
    ));
}
