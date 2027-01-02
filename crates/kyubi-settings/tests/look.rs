// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings files read again while kyubi runs, and the watch over their
//! directories
//! ([configuration.md, Watching files](../../../docs/configuration.md#watching-files),
//! D533). Expected values come from that section.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_settings::edit::EditOp;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Context, FileId, Options, Settings};
use kyubi_settings::watch::{Changed, Watcher};
use kyubi_settings::write::{Edit, Target};
use serde_json::{Value, json};

/// A setting with a safety order, whose safest value is `true`.
const TOR: &str = "network.tor.required";
/// One without.
const LOG: &str = "advanced.logs.filter";
const FILE: &str = "settings.jsonc";

fn config(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-look")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(&dir).expect("the directory");
    for (file, text) in files {
        write(&dir, file, text);
    }
    dir
}

fn write(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
    std::fs::write(path, text).expect("the file is written");
}

fn load(dir: &Path) -> Settings {
    Settings::load(Options {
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
    .expect("loads")
}

fn value(settings: &Settings, key: &str) -> Value {
    let window = Context::Window { profile: "default" };
    let stack = settings.stack(&window).expect("a stack");
    stack.get(key).expect("resolves").value
}

/// Looks, takes what is found, and gives what changed.
fn again(settings: &mut Settings) -> Vec<FileId> {
    let look = settings.look();
    let changed = look.changed().to_vec();
    settings.take(look);
    changed
}

#[test]
fn a_look_finds_what_a_user_saved_and_not_what_kyubi_wrote() {
    let dir = config(
        "saved",
        &[(FILE, "{}"), ("profiles/work/settings.jsonc", "{}")],
    );
    let mut settings = load(&dir);
    assert_eq!(again(&mut settings), []);
    write(&dir, FILE, r#"{ "advanced.logs.filter": "debug" }"#);
    assert_eq!(again(&mut settings), [FileId::Application]);
    assert_eq!(value(&settings, LOG), json!("debug"));
    settings
        .write(&Edit {
            target: Target::Application,
            condition: None,
            key: LOG.to_owned(),
            op: EditOp::Set(json!("warn")),
        })
        .expect("written");
    assert_eq!(again(&mut settings), [], "kyubi's own write");
    // A profile that is new, and one that is gone.
    write(&dir, "profiles/home/settings.jsonc", "{}");
    std::fs::remove_dir_all(dir.join("profiles/work")).expect("removed");
    let profile = |name: &str| FileId::Profile(name.to_owned());
    assert_eq!(again(&mut settings), [profile("home"), profile("work")]);
    assert_eq!(settings.profiles(), ["default", "home"]);
}

/// An account's settings are sealed elsewhere (D620): a look neither reads
/// nor moves an old plain file of one, and keeps what the store holds.
#[test]
fn a_look_leaves_the_accounts_alone() {
    let file = "accounts/acct-a/settings.jsonc";
    let sealed = r#"{ "advanced.logs.filter": "debug" }"#;
    let dir = config("accounts", &[(file, sealed)]);
    let mut settings = load(&dir);
    settings.set_account(
        "acct-a",
        AccountInfo {
            profile: "default".to_owned(),
            network: NetworkPolicy::Direct,
        },
    );
    let mut settings = settings.with_memory_accounts();
    assert!(!dir.join(file).exists(), "it is sealed");
    let typed = r#"{ "advanced.logs.filter": "#;
    write(&dir, file, typed);
    write(&dir, FILE, "{}");
    assert_eq!(again(&mut settings), [FileId::Application]);
    let account = FileId::Account("acct-a".to_owned());
    assert_eq!(settings.file(&account).expect("held").text, sealed);
    let left = std::fs::read_to_string(dir.join(file)).expect("still there");
    assert_eq!(left, typed);
}

/// Makes a directory's settings file one that cannot be read.
type Spoil = fn(&Path);

/// A mistake keeps what the scope held, however often it is looked at, and
/// says where it is. That is so for each way a whole file cannot be read.
#[test]
fn a_mistake_keeps_the_last_good_values() {
    let good = r#"{ "network.tor.required": false, "advanced.logs.filter": "debug" }"#;
    let ways: [(&str, &str, Spoil); 4] = [
        ("half", "syntax", |dir| {
            write(dir, FILE, "{\n  \"advanced.logs.filter\": ");
        }),
        ("list", "syntax", |dir| write(dir, FILE, "[]")),
        ("two", "two-files", |dir| write(dir, "settings.toml", "")),
        ("directory", "not-a-file", |dir| {
            std::fs::remove_file(dir.join(FILE)).expect("removed");
            std::fs::create_dir(dir.join(FILE)).expect("a directory in its place");
        }),
    ];
    for (name, code, spoil) in ways {
        let dir = config(name, &[(FILE, good)]);
        let mut settings = load(&dir);
        spoil(&dir);
        assert_eq!(settings.look().lost(), [], "{name}");
        assert_eq!(again(&mut settings), [FileId::Application], "{name}");
        assert_eq!(again(&mut settings), [], "{name}: the second look");
        settings.reload().expect("reloads");
        assert_eq!(value(&settings, LOG), json!("debug"), "{name}");
        assert_eq!(value(&settings, TOR), json!(false), "{name}");
        let file = settings.file(&FileId::Application).expect("held");
        let codes: Vec<_> = file.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, [code], "{name}");
        // At the next start nothing is known of what it held (D147).
        assert_eq!(value(&load(&dir), TOR), json!(true), "{name}");
    }
}

/// What a file held is known through a mistake, so it is lost when the file
/// with the mistake goes.
#[test]
fn a_file_with_a_mistake_is_lost_when_it_goes() {
    let dir = config(
        "mistake-gone",
        &[(FILE, r#"{ "advanced.logs.filter": "debug" }"#)],
    );
    let mut settings = load(&dir);
    write(&dir, "settings.toml", "");
    assert_eq!(again(&mut settings), [FileId::Application]);
    for file in [FILE, "settings.toml"] {
        std::fs::remove_file(dir.join(file)).expect("removed");
    }
    assert_eq!(settings.look().lost(), [FileId::Application]);
}

/// A block that is no table keeps the values the block had.
#[test]
fn a_block_with_a_mistake_keeps_its_last_values() {
    let block = format!("[os={}]", std::env::consts::OS);
    let text = json!({ (block.as_str()): { "advanced.logs.filter": "debug" } });
    let dir = config("block", &[(FILE, &text.to_string())]);
    let mut settings = load(&dir);
    write(&dir, FILE, &json!({ (block.as_str()): 5 }).to_string());
    assert_eq!(again(&mut settings), [FileId::Application]);
    assert_eq!(value(&settings, LOG), json!("debug"));
}

/// A file that cannot be opened keeps its values and holds up no other: here
/// a link that leads to itself.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_opened_holds_up_no_other() {
    let work = "profiles/work/settings.jsonc";
    let dir = config(
        "unreadable",
        &[(FILE, r#"{ "advanced.logs.filter": "debug" }"#)],
    );
    let mut settings = load(&dir);
    std::fs::remove_file(dir.join(FILE)).expect("removed");
    std::os::unix::fs::symlink(FILE, dir.join(FILE)).expect("a link");
    write(&dir, work, r#"{ "network.tor.required": true }"#);
    let look = settings.look();
    assert_eq!(look.lost(), [FileId::Application]);
    let profile = FileId::Profile("work".to_owned());
    assert_eq!(look.changed(), [FileId::Application, profile]);
    settings.take(look);
    assert_eq!(value(&settings, LOG), json!("debug"));
    let window = Context::Window { profile: "work" };
    let stack = settings.stack(&window).expect("a stack");
    assert_eq!(stack.get(TOR).expect("resolves").value, json!(true));
    let file = settings.file(&FileId::Application).expect("held");
    let codes: Vec<_> = file.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["unreadable"]);
    let look = settings.look();
    assert_eq!((look.changed(), look.lost()), (&[][..], &[][..]));
}

/// So does a second YAML document, which kyubi does not read.
#[test]
fn a_second_document_keeps_the_last_good_values() {
    let file = "settings.yaml";
    let dir = config("documents", &[(file, "network.tor.required: false\n")]);
    let mut settings = load(&dir);
    write(
        &dir,
        file,
        "advanced.logs.filter: debug\n---\nadvanced.logs.filter: warn\n",
    );
    assert_eq!(again(&mut settings), [FileId::Application]);
    assert_eq!(value(&settings, TOR), json!(false));
    assert_ne!(value(&settings, LOG), json!("debug"));
    assert_eq!(value(&load(&dir), TOR), json!(true));
}

/// A file that starts to exist with a mistake in it changes nothing either:
/// its scope was read before, and set nothing.
#[test]
fn a_new_file_with_a_mistake_changes_nothing() {
    let dir = config("new", &[]);
    let mut settings = load(&dir);
    write(&dir, FILE, "{");
    assert_eq!(again(&mut settings), [FileId::Application]);
    assert_eq!(value(&settings, TOR), json!(false));
    write(&dir, FILE, r#"{ "network.tor.required": true }"#);
    assert_eq!(again(&mut settings), [FileId::Application]);
    assert_eq!(value(&settings, TOR), json!(true));
}

/// A value of the wrong type is the safest where there is one, and else the
/// one the setting had; the rest of the file holds.
#[test]
fn a_value_of_the_wrong_type_is_the_safest_or_the_last() {
    let dir = config(
        "type",
        &[(
            FILE,
            r#"{ "network.tor.required": false, "advanced.logs.filter": "debug" }"#,
        )],
    );
    let mut settings = load(&dir);
    write(
        &dir,
        FILE,
        r#"{ "network.tor.required": "no", "advanced.logs.filter": 5, "writing.composer.markdown": false }"#,
    );
    assert_eq!(again(&mut settings), [FileId::Application]);
    assert_eq!(value(&settings, TOR), json!(true));
    assert_eq!(value(&settings, LOG), json!("debug"));
    assert_eq!(value(&settings, "writing.composer.markdown"), json!(false));
    write(&dir, FILE, "{}");
    assert_eq!(again(&mut settings), [FileId::Application]);
    assert_eq!(value(&settings, TOR), json!(false));
    assert_ne!(value(&settings, LOG), json!("debug"), "not set any more");
}

/// A file that is gone or empty is told apart from one that was changed.
#[test]
fn a_file_that_is_gone_or_empty_is_lost() {
    let text = r#"{ "network.tor.required": true }"#;
    let dir = config("lost", &[(FILE, text)]);
    let mut settings = load(&dir);
    write(&dir, FILE, "");
    assert_eq!(settings.look().lost(), [FileId::Application]);
    std::fs::remove_file(dir.join(FILE)).expect("removed");
    let look = settings.look();
    assert_eq!(look.lost(), [FileId::Application]);
    assert_eq!(value(&settings, TOR), json!(true), "a look changes nothing");
    write(&dir, FILE, text);
    let look_again = settings.look();
    assert_eq!(look_again.lost(), []);
    assert_eq!(look_again.changed(), []);
    // What else changed need not wait for the second look.
    write(&dir, "profiles/work/settings.jsonc", text);
    std::fs::remove_file(dir.join(FILE)).expect("removed");
    let part = settings.look();
    let lost = part.lost().to_vec();
    let part = part.without(&lost, &settings);
    assert_eq!(part.changed(), [FileId::Profile("work".to_owned())]);
    settings.take(part);
    assert_eq!(value(&settings, TOR), json!(true));
    // Taken all the same, a deleted file sets nothing.
    settings.take(look);
    assert_eq!(value(&settings, TOR), json!(false));
}

/// Waits until a report names `path`.
fn hears(told: &Receiver<Changed>, path: &Path) -> bool {
    while let Ok(changed) = told.recv_timeout(Duration::from_secs(10)) {
        match changed {
            Changed::Paths(paths) if !paths.iter().any(|p| p.file_name() == path.file_name()) => {}
            _ => return true,
        }
    }
    false
}

/// A save in place and one that replaces the file are both heard, more than
/// once; a look is not.
#[test]
fn a_watch_hears_every_kind_of_save_and_no_look() {
    let dir = config("watch", &[(FILE, "{}")]);
    let settings = load(&dir);
    let (tell, told) = channel();
    let _watcher = Watcher::new(&settings.watched(), move |changed| {
        let _gone = tell.send(changed);
    })
    .expect("a watch");
    let file = dir.join(FILE);
    for text in ["{ }", "{  }"] {
        write(&dir, FILE, text);
        assert!(hears(&told, &file), "in place");
        write(&dir, "new.tmp", text);
        std::fs::rename(dir.join("new.tmp"), &file).expect("replaced");
        assert!(hears(&told, &file), "replaced");
    }
    // What the saves above still have to say.
    while told.recv_timeout(Duration::from_millis(500)).is_ok() {}
    settings.look();
    let heard = told.recv_timeout(Duration::from_millis(500)).ok();
    assert_eq!(heard, None);
}

/// A directory that cannot be watched leaves the others watched.
#[test]
fn a_directory_that_is_not_there_ends_no_watch() {
    let dir = config("part", &[]);
    let missing = dir.join("missing");
    let (tell, told) = channel();
    let told_of = |tell: &Sender<Changed>| {
        let tell = tell.clone();
        move |changed| {
            let _gone = tell.send(changed);
        }
    };
    let watcher = Watcher::new(&[missing.clone(), dir.clone()], told_of(&tell)).expect("a watch");
    assert_eq!(watcher.unwatched(), Some("file_not_found"));
    write(&dir, FILE, "{}");
    assert!(hears(&told, &dir.join(FILE)));
    let failed = Watcher::new(&[missing], told_of(&tell)).expect_err("nothing to watch");
    assert_eq!(failed.0, "file_not_found");
}

/// The directory a link leads to is watched too, as dotfile managers need.
#[cfg(unix)]
#[test]
fn the_directory_behind_a_link_is_watched() {
    let dir = config(
        "links",
        &[("dotfiles/kyubi.jsonc", "{}"), ("config/other", "")],
    );
    std::os::unix::fs::symlink(
        dir.join("dotfiles/kyubi.jsonc"),
        dir.join("config/settings.jsonc"),
    )
    .expect("a link");
    let watched = load(&dir.join("config")).watched();
    let real = |name: &str| std::fs::canonicalize(dir.join(name)).expect("there");
    assert_eq!(watched, [real("config"), real("dotfiles")]);
}
