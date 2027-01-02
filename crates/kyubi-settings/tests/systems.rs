// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Blocks for one operating system through whole files (D530): what holds on
//! which system, what a file says of a block that cannot, and where an edit
//! goes ([configuration.md](../../../docs/configuration.md#syntax-and-content)).

use std::path::{Path, PathBuf};

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_core::settings::{Facts, JoinRule, Membership, SpaceGraph, System};
use kyubi_settings::edit::EditOp;
use kyubi_settings::read::Severity;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Context, FileId, Options, Place, Settings};
use kyubi_settings::write::{Edit, Target, WriteError};
use serde_json::{Value, json};

const ACCT: &str = "acct-a";
const ROOM: &str = "!r:example.org";
const SYSTEMS: [System; 3] = [System::Linux, System::MacOs, System::Windows];

fn load(test: &str, files: &[(&str, &str)]) -> (PathBuf, Settings) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-systems")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(&dir).expect("the directory is made");
    for (file, text) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
        std::fs::write(path, text).expect("the file is written");
    }
    let mut settings = Settings::load(Options {
        config: dir.clone(),
        machine_policy: None,
        env: EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Toml,
    })
    .expect("the store loads");
    settings.set_account(
        ACCT,
        AccountInfo {
            profile: "default".to_owned(),
            network: NetworkPolicy::Direct,
        },
    );
    (dir, settings.with_memory_accounts())
}

fn text(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).expect("the file exists")
}

/// What `key` is in a window, on each of [`SYSTEMS`].
fn on_each(settings: &mut Settings, key: &str) -> [Value; 3] {
    SYSTEMS.map(|system| {
        settings.set_system(system);
        settings
            .stack(&Context::Window { profile: "default" })
            .expect("the stack builds")
            .get(key)
            .expect("resolves")
            .value
    })
}

/// What `key` is in the room, with facts that name another system than the
/// store's, which must not matter.
fn in_room(settings: &Settings, key: &str, direct: bool) -> Value {
    let facts = Facts {
        os: match settings.system() {
            System::Linux => System::Windows,
            System::MacOs | System::Windows => System::Linux,
        },
        direct,
        encrypted: false,
        join_rule: JoinRule::Invite,
        membership: Membership::Join,
        low_priority: false,
        favourite: false,
        thread: false,
    };
    let graph = SpaceGraph { rooms: Vec::new() };
    let place = Place::Room {
        id: ROOM,
        facts,
        graph: &graph,
    };
    settings
        .stack(&Context::Account {
            account: ACCT,
            place,
        })
        .expect("the stack builds")
        .get(key)
        .expect("resolves")
        .value
}

fn edit(target: Target, key: &str, op: EditOp) -> Edit {
    Edit {
        target,
        condition: None,
        key: key.to_owned(),
        op,
    }
}

const ZOOM: &str = "appearance.size.zoom";

/// One file for three machines: each takes its own block, and the plain
/// value where it has none. A setting no room may set can be in such a block,
/// in all three formats.
#[test]
fn a_block_holds_on_its_system_alone() {
    for (format, file, content) in [
        (
            "toml",
            "settings.toml",
            "[appearance.size]\nzoom = 110\n\n[\"[os=windows]\".appearance.size]\nzoom = 125\n\n\
             [\"[os=macos]\"]\nappearance.size.zoom = 90\n",
        ),
        (
            "jsonc",
            "settings.jsonc",
            "{ \"appearance.size.zoom\": 110, \"[os=windows]\": { \"appearance\": { \"size\": { \"zoom\": 125 } } },\n\
             \"[os=macos]\": { \"appearance.size.zoom\": 90 } }",
        ),
        (
            "yaml",
            "settings.yaml",
            "appearance:\n  size:\n    zoom: 110\n\"[os=windows]\":\n  appearance.size.zoom: 125\n\
             \"[os=macos]\":\n  appearance.size.zoom: 90\n",
        ),
    ] {
        let (_, mut settings) = load(&format!("holds-{format}"), &[(file, content)]);
        let application = settings.file(&FileId::Application).expect("read");
        assert_eq!(application.diagnostics, [], "{format}");
        assert_eq!(
            on_each(&mut settings, ZOOM),
            [json!(110), json!(90), json!(125)],
            "{format}"
        );
    }
}

/// The store says which system it is, not whoever gathered a room's facts;
/// and a block of a room and a system needs both.
#[test]
fn a_room_takes_the_stores_system() {
    let (_, mut settings) = load(
        "rooms",
        &[(
            "settings.toml",
            "[writing.composer]\nsend_key = \"enter\"\n\n[\"[dm][os=windows]\".writing.composer]\n\
             send_key = \"ctrl-enter\"\n",
        )],
    );
    for system in SYSTEMS {
        settings.set_system(system);
        let expected = if system == System::Windows {
            "ctrl-enter"
        } else {
            "enter"
        };
        assert_eq!(
            in_room(&settings, "writing.composer.send_key", true),
            expected
        );
        assert_eq!(
            in_room(&settings, "writing.composer.send_key", false),
            "enter"
        );
    }
}

/// What a file says of a block that is wrong, on whatever system it is read.
#[test]
fn a_block_that_cannot_hold_is_reported() {
    for (name, block, severity, code, says) in [
        (
            "unknown",
            "[os=macosx]",
            Severity::Error,
            "unknown-key",
            "names no system",
        ),
        (
            "bare",
            "[os]",
            Severity::Error,
            "unknown-key",
            "names no system",
        ),
        (
            "double",
            "[os==macos]",
            Severity::Error,
            "unknown-key",
            "names no system",
        ),
        (
            "unknown-beside",
            "[dm][os=win]",
            Severity::Error,
            "unknown-key",
            "names no system",
        ),
        (
            "case",
            "[DM]",
            Severity::Error,
            "unknown-key",
            "is not a condition block",
        ),
        (
            "case-beside",
            "[os=linux][DM]",
            Severity::Error,
            "unknown-key",
            "is not a condition block",
        ),
        (
            "two",
            "[os=linux][os=macos]",
            Severity::Warning,
            "never-holds",
            "asks for two systems",
        ),
        (
            "broad",
            "[dm][os=linux]",
            Severity::Warning,
            "condition-content",
            "only a block of `[os=…]` alone",
        ),
    ] {
        let content = format!("[\"{block}\"]\nappearance.size.zoom = 125\n");
        let (_, mut settings) = load(&format!("wrong-{name}"), &[("settings.toml", &content)]);
        let found = &settings
            .file(&FileId::Application)
            .expect("read")
            .diagnostics;
        assert_eq!(found.len(), 1, "{block}: {found:?}");
        assert_eq!((found[0].severity, found[0].code), (severity, code));
        assert!(found[0].message.contains(says), "{}", found[0].message);
        assert_eq!(
            on_each(&mut settings, ZOOM),
            [100, 100, 100].map(Value::from)
        );
    }
}

/// An edit goes where the value is: on Windows to the Windows block, and the
/// other systems keep theirs. A reset takes the block's value away first, and
/// the plain one with the next.
#[test]
fn an_edit_goes_to_the_block_that_holds_here() {
    let original = "# mine\n[appearance.size]\nzoom = 100\n\n[\"[os=windows]\".appearance.size]\nzoom = 125 # far away\n";
    let (dir, mut settings) = load("edit", &[("settings.toml", original)]);
    let write = |settings: &mut Settings, system, op| {
        settings.set_system(system);
        settings
            .write(&edit(Target::Application, ZOOM, op))
            .expect("writes");
    };
    write(&mut settings, System::Windows, EditOp::Set(json!(150)));
    assert_eq!(
        text(&dir, "settings.toml"),
        original.replace("125", "150"),
        "nothing else of the file changes"
    );
    assert_eq!(
        on_each(&mut settings, ZOOM),
        [100, 100, 150].map(Value::from)
    );
    write(&mut settings, System::MacOs, EditOp::Set(json!(80)));
    assert_eq!(on_each(&mut settings, ZOOM), [80, 80, 150].map(Value::from));
    write(&mut settings, System::Windows, EditOp::Remove);
    assert_eq!(on_each(&mut settings, ZOOM), [80, 80, 80].map(Value::from));
    write(&mut settings, System::Windows, EditOp::Remove);
    assert_eq!(
        on_each(&mut settings, ZOOM),
        [100, 100, 100].map(Value::from)
    );
}

/// The block takes the edit also where its value cannot be read, since that
/// value's stand-in would hold over a plain one (D147).
#[test]
fn an_edit_mends_a_value_of_the_block_that_cannot_be_read() {
    let key = "network.tor.required";
    let content =
        "[network.tor]\nrequired = false\n\n[\"[os=linux]\".network.tor]\nrequired = \"no\"\n";
    let (_, mut settings) = load("mend", &[("settings.toml", content)]);
    assert_eq!(
        on_each(&mut settings, key),
        [true, false, false].map(Value::from)
    );
    settings.set_system(System::Linux);
    settings
        .write(&edit(Target::Application, key, EditOp::Set(json!(false))))
        .expect("writes");
    assert_eq!(
        on_each(&mut settings, key),
        [false, false, false].map(Value::from)
    );
}

/// A block lost whole holds the safest value of every setting ordered by
/// safety. An edit beneath it would be saved and change nothing, so it is
/// refused; on another system, and for a setting nothing stands in for, it is
/// not.
#[test]
fn an_edit_beneath_a_block_that_cannot_be_read_is_refused() {
    let key = "network.tor.required";
    let content = "\"[os=linux]\" = 3\n\n[network.tor]\nrequired = false\n";
    let (dir, mut settings) = load("lost", &[("settings.toml", content)]);
    assert_eq!(
        on_each(&mut settings, key),
        [true, false, false].map(Value::from)
    );
    settings.set_system(System::Linux);
    for op in [EditOp::Set(json!(false)), EditOp::Remove] {
        assert!(matches!(
            settings.write(&edit(Target::Application, key, op)),
            Err(WriteError::BlockUnread)
        ));
    }
    assert_eq!(text(&dir, "settings.toml"), content);
    settings
        .write(&edit(Target::Application, ZOOM, EditOp::Set(json!(110))))
        .expect("no safer zoom stands in the block");
    assert_eq!(
        on_each(&mut settings, ZOOM),
        [110, 110, 110].map(Value::from)
    );
    settings.set_system(System::Windows);
    settings
        .write(&edit(Target::Application, key, EditOp::Remove))
        .expect("the block is not for this system");
}

/// A room's values may still stand in the account's settings, whose block
/// for this system would hold over a sealed plain value. The edit then makes
/// the block in the sealed text.
#[test]
fn a_rooms_edit_holds_over_a_block_of_the_plain_file() {
    let key = "writing.composer.send_key";
    let plain =
        format!("[rooms.\"{ROOM}\".\"[os=windows]\".composer]\nsend_key = \"ctrl-enter\"\n");
    let (_, mut settings) = load(
        "plain-rooms",
        &[("accounts/acct-a/settings.toml", plain.as_str())],
    );
    settings.set_rooms(ACCT, RoomsText::Missing).expect("given");
    settings.set_system(System::Windows);
    assert_eq!(in_room(&settings, key, false), "ctrl-enter");
    let target = Target::Room {
        account: ACCT.to_owned(),
        room: ROOM.to_owned(),
    };
    assert!(matches!(
        settings.edit_rooms(ACCT, &[edit(target.clone(), key, EditOp::Remove)]),
        Err(WriteError::InPlainFile)
    ));
    let sealed = settings
        .edit_rooms(ACCT, &[edit(target, key, EditOp::Set(json!("enter")))])
        .expect("the edit applies");
    settings
        .set_rooms(ACCT, RoomsText::Text(sealed))
        .expect("given");
    assert_eq!(in_room(&settings, key, false), "enter");
}

/// A value that identifies someone is kept beside the account's text, and an
/// edit goes to its block there just the same (D620).
#[test]
fn an_edit_goes_to_the_block_beside_an_accounts_text() {
    let key = "accounts.names.tag";
    let content =
        "[accounts.names]\ntag = \"P\"\n\n[\"[os=windows]\".accounts.names]\ntag = \"W\"\n";
    let (_, mut settings) = load("beside", &[("accounts/acct-a/settings.toml", content)]);
    let held = |settings: &Settings| {
        let file = settings
            .file(&FileId::Account(ACCT.to_owned()))
            .expect("known");
        assert!(!file.text.contains("accounts.names"), "{}", file.text);
        SYSTEMS.map(|system| {
            let name = match system {
                System::Linux => "os=linux",
                System::MacOs => "os=macos",
                System::Windows => "os=windows",
            };
            file.read
                .sections
                .iter()
                .find(|(section, _)| section.condition.as_deref() == Some(&[name.to_owned()]))
                .and_then(|(_, values)| values.get(key).cloned())
        })
    };
    let write = |settings: &mut Settings, op| {
        settings
            .write(&edit(Target::Account(ACCT.to_owned()), key, op))
            .expect("writes");
    };
    let now = |settings: &Settings| {
        settings
            .account_values(ACCT, &[key.to_owned()])
            .pop()
            .flatten()
    };
    settings.set_system(System::Windows);
    assert_eq!(now(&settings), Some(json!("W")));
    write(&mut settings, EditOp::Set(json!("X")));
    assert_eq!(held(&settings), [None, None, Some(json!("X"))]);
    assert_eq!(now(&settings), Some(json!("X")));
    write(&mut settings, EditOp::Remove);
    assert_eq!(held(&settings), [None, None, None]);
    assert_eq!(now(&settings), Some(json!("P")), "the plain one is left");
    settings.set_system(System::Linux);
    write(&mut settings, EditOp::Set(json!("L")));
    assert_eq!(now(&settings), Some(json!("L")));
    assert_eq!(held(&settings), [None, None, None]);
}

/// Old plain values of a room that move to the sealed settings go beneath a
/// block for this system there, and not into it (D146, D620).
#[test]
fn old_values_of_a_room_do_not_replace_a_sealed_block() {
    let key = "writing.composer.send_key";
    let plain = format!("[rooms.\"{ROOM}\".composer]\nsend_key = \"ctrl-enter\"\n");
    let (_, mut settings) = load(
        "fold-beneath",
        &[("accounts/acct-a/settings.toml", plain.as_str())],
    );
    settings.set_system(System::Windows);
    let sealed =
        format!(r#"{{ "rooms": {{ "{ROOM}": {{ "[os=windows]": {{ "{key}": "enter" }} }} }} }}"#);
    settings
        .set_rooms(ACCT, RoomsText::Text(sealed))
        .expect("given");
    assert_eq!(in_room(&settings, key, false), "enter");
    let folded = settings.fold_rooms(ACCT).expect("folds").expect("a text");
    settings
        .set_rooms(ACCT, RoomsText::Text(folded))
        .expect("given");
    assert_eq!(settings.fold_rooms(ACCT).expect("folds"), None);
    assert_eq!(in_room(&settings, key, false), "enter");
    settings.set_system(System::Linux);
    assert_eq!(in_room(&settings, key, false), "ctrl-enter");
}
