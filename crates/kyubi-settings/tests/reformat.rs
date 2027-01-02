// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A settings or keymap file written again in another format: the values and
//! comments it keeps, that there is never more than one file for a scope, and
//! what is refused
//! ([configuration.md](../../../docs/configuration.md#another-format)).

use std::path::{Path, PathBuf};

use kyubi_core::network::EnvFindings;
use kyubi_settings::edit::EditOp;
use kyubi_settings::reformat::{ReformatError, defaults_text, reformat_keymap};
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{FileId, Options, Settings};
use kyubi_settings::write::{Edit, Target, WriteError};
use kyubi_settings::{Registry, keymap};
use proptest::prelude::*;
use serde_json::json;

const FORMATS: [FileFormat; 3] = [FileFormat::Toml, FileFormat::Yaml, FileFormat::Jsonc];

fn directory(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-reformat")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(&dir).expect("the directory is made");
    dir
}

fn load(dir: &Path) -> Settings {
    Settings::load(Options {
        config: dir.to_path_buf(),
        machine_policy: None,
        env: EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Toml,
    })
    .expect("the store loads")
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("a directory")
        .map(|e| {
            let name = e.expect("an entry").file_name();
            name.to_string_lossy().into_owned()
        })
        .collect();
    names.sort();
    names
}

const JSONC: &str = r#"{
  // My settings, kept with my other files.
  // Second line.

  "$schema": "./schemas/application.schema.json",
  // Bigger on the laptop.
  "appearance.size.zoom": 110, // percent
  "writing.composer": {
    /* Send with
     * two keys. */
    "send_key": "ctrl-enter"
  },
  "advanced.logs.filter": "warn,kyubi=info # not a comment",
  "[os=windows]": {
    // Its screen is small.
    "appearance.size.zoom": 125
  }
  // The end.
}
"#;

const TOML: &str = r#"#:schema ./schemas/application.schema.json

# My settings, kept with my other files.
# Second line.

[appearance.size]
# Bigger on the laptop.
zoom = 110 # percent

[writing.composer]
# Send with
# two keys.
send_key = "ctrl-enter"

[advanced.logs]
filter = "warn,kyubi=info # not a comment"

["[os=windows]".appearance.size]
# Its screen is small.
zoom = 125

# The end.
"#;

const YAML: &str = r#"# yaml-language-server: $schema=./schemas/application.schema.json

# My settings, kept with my other files.
# Second line.

# Bigger on the laptop.
appearance.size.zoom: 110 # percent
# Send with
# two keys.
writing.composer.send_key: "ctrl-enter"
advanced.logs.filter: "warn,kyubi=info # not a comment"
"[os=windows]":
  # Its screen is small.
  appearance.size.zoom: 125
# The end.
"#;

/// The file a user has in JSONC, in each other format and back.
#[test]
fn a_file_keeps_its_values_order_and_comments() {
    let dir = directory("keeps");
    let texts = [
        (FileFormat::Toml, "settings.toml", TOML),
        (FileFormat::Yaml, "settings.yaml", YAML),
    ];
    std::fs::write(dir.join("settings.jsonc"), JSONC).expect("written");
    for (to, name, want) in texts {
        let mut settings = load(&dir);
        let done = settings
            .reformat(&FileId::Application, to)
            .expect("it is converted");
        assert_eq!(done.path, dir.join(name));
        let got = std::fs::read_to_string(&done.path).expect("the new file");
        assert_eq!(got, want, "{to:?}");
        // The store holds the new file.
        let file = settings.file(&FileId::Application).expect("the file");
        assert_eq!(file.path.as_deref(), Some(done.path.as_path()));
        assert!(file.diagnostics.is_empty(), "{:?}", file.diagnostics);
    }
    assert_eq!(
        names(&dir),
        ["settings.jsonc.bak", "settings.toml.bak", "settings.yaml"]
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("settings.jsonc.bak")).expect("the old file"),
        JSONC
    );
    let mut settings = load(&dir);
    settings
        .reformat(&FileId::Application, FileFormat::Jsonc)
        .expect("it is converted");
    let mut settings = load(&dir);
    settings
        .reformat(&FileId::Application, FileFormat::Toml)
        .expect("it is converted");
    assert_eq!(
        std::fs::read_to_string(dir.join("settings.toml")).expect("the file"),
        TOML,
        "round all three formats"
    );
    // A second old file never takes the place of the first.
    assert!(dir.join("settings.jsonc.bak1").exists());
}

/// The new file takes an edit like any other.
#[test]
fn a_converted_file_can_be_edited() {
    for to in [FileFormat::Toml, FileFormat::Yaml] {
        let dir = directory("edited");
        std::fs::write(dir.join("settings.jsonc"), JSONC).expect("written");
        let mut settings = load(&dir);
        settings
            .reformat(&FileId::Application, to)
            .expect("it is converted");
        for (key, value) in [
            ("writing.composer.markdown", json!(false)),
            ("writing.composer.send_key", json!("enter")),
            ("network.tor.required", json!(true)),
        ] {
            settings
                .write(&Edit {
                    target: Target::Application,
                    condition: None,
                    key: key.to_owned(),
                    op: EditOp::Set(value.clone()),
                })
                .expect("the edit is written");
            let file = settings.file(&FileId::Application).expect("the file");
            assert!(
                file.diagnostics.is_empty(),
                "{to:?}: {:?}",
                file.diagnostics
            );
        }
    }
}

#[test]
fn what_would_lose_something_is_refused_and_changes_nothing() {
    let dir = directory("refused");
    let mut settings = load(&dir);
    let app = FileId::Application;
    assert!(matches!(
        settings.reformat(&app, FileFormat::Toml),
        Err(ReformatError::NoFile)
    ));
    // A value that does not fit is in the file, and nowhere after it.
    std::fs::write(
        dir.join("settings.jsonc"),
        "{ \"appearance.size.zoom\": \"big\" }",
    )
    .expect("written");
    let mut settings = load(&dir);
    assert!(matches!(
        settings.reformat(&app, FileFormat::Toml),
        Err(ReformatError::Unread)
    ));
    assert!(matches!(
        settings.reformat(&app, FileFormat::Jsonc),
        Err(ReformatError::Already | ReformatError::Unread)
    ));
    assert_eq!(names(&dir), ["settings.jsonc"]);
    std::fs::write(dir.join("settings.toml"), "").expect("written");
    let mut settings = load(&dir);
    assert!(matches!(
        settings.reformat(&app, FileFormat::Yaml),
        Err(ReformatError::Write(WriteError::TwoFiles))
    ));
    assert!(matches!(
        settings.reformat(&FileId::Account("acct-a".to_owned()), FileFormat::Toml),
        Err(ReformatError::Write(WriteError::NotWritable))
    ));
    assert_eq!(names(&dir), ["settings.jsonc", "settings.toml"]);
}

const KEYMAP: &str = r#"#:schema ./schemas/keymap.schema.json

# Mine.

# Down.
[[bindings]]
keys = "secondary-j"
action = "timeline::SelectNextRow"
when = "Timeline" # only there

[[bindings]]
keys = ["f4", "ctrl-alt-n"]
action = "workspace::ToggleDock"
# Which one.
args = { side = "left" }

# Gone.
[[bindings]]
keys = "l"
action = false
"#;

#[test]
fn a_keymap_file_goes_round_the_formats() {
    let dir = directory("keymap");
    std::fs::write(dir.join("keymap.toml"), KEYMAP).expect("written");
    let done = reformat_keymap(&dir, FileFormat::Jsonc).expect("it is converted");
    let jsonc = std::fs::read_to_string(done.path).expect("the new file");
    assert_eq!(
        jsonc,
        r#"{
  "$schema": "./schemas/keymap.schema.json",
  // Mine.

  "bindings": [
    // Down.
    { "keys": "secondary-j",
      "action": "timeline::SelectNextRow",
      "when": "Timeline" }, // only there
    { "keys": ["f4","ctrl-alt-n"],
      "action": "workspace::ToggleDock",
      // Which one.
      "args": {"side":"left"} },
    // Gone.
    { "keys": "l",
      "action": false }
  ]
}
"#
    );
    reformat_keymap(&dir, FileFormat::Yaml).expect("it is converted");
    reformat_keymap(&dir, FileFormat::Toml).expect("it is converted");
    assert_eq!(
        std::fs::read_to_string(dir.join("keymap.toml")).expect("the file"),
        KEYMAP
    );
    assert_eq!(keymap::load(&dir).expect("a look").diagnostics, Vec::new());
}

/// The new keymap file kyubi makes has comments alone, which stay.
#[test]
fn a_file_of_comments_keeps_them() {
    for from in FORMATS {
        for to in FORMATS {
            if from == to {
                continue;
            }
            let dir = directory("comments");
            let path = dir.join(format!("keymap.{}", from.extension()));
            std::fs::write(path, keymap::new_file(from)).expect("written");
            let done = reformat_keymap(&dir, to).expect("it is converted");
            let text = std::fs::read_to_string(done.path).expect("the new file");
            assert!(text.contains("Your keyboard shortcuts."), "{text}");
            assert!(text.contains("secondary-shift-l"), "{text}");
        }
    }
}

/// `config defaults` in each format is a settings file that sets every
/// setting it can to what it is anyway.
#[test]
fn the_defaults_are_a_file_of_each_format() {
    let registry = Registry::collect().expect("the registry");
    for format in FORMATS {
        let dir = directory("defaults");
        let text = defaults_text(&registry, format).expect("the defaults are written");
        std::fs::write(dir.join(format!("settings.{}", format.extension())), &text)
            .expect("written");
        let settings = load(&dir);
        let file = settings.file(&FileId::Application).expect("the file");
        let wrong: Vec<_> = file
            .diagnostics
            .iter()
            .filter(|d| d.severity != kyubi_settings::read::Severity::Info)
            .collect();
        assert!(wrong.is_empty(), "{format:?}: {wrong:?}");
    }
}

/// A comment as someone may write it, with the signs of all three formats.
fn comment() -> impl Strategy<Value = String> {
    "[a-z#/*\"' =:,{}\\[\\]-]{1,16}".prop_map(|c| c.replace("*/", "").trim().to_owned())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Whatever stands in the comments, the values stay what they were and no
    /// comment is lost, from each format into each other and back.
    #[test]
    fn no_comment_changes_a_value(
        said in proptest::collection::vec(comment(), 4),
        zoom in 80..200_u16,
        filter in "[a-z#=, ]{1,12}",
        from in 0..3_usize,
        to in 0..3_usize,
    ) {
        prop_assume!(from != to);
        let [a, b, c, d] = <[String; 4]>::try_from(said).expect("four");
        let filter = json!(filter);
        let text = match FORMATS[from] {
            FileFormat::Toml => format!(
                "# {a}\nadvanced.logs.filter = {filter} # {b}\n\n# {c}\n[\"[os=linux]\".appearance.size]\nzoom = {zoom}\n# {d}\n"
            ),
            FileFormat::Yaml => format!(
                "# {a}\nadvanced.logs.filter: {filter} # {b}\n\n# {c}\n\"[os=linux]\":\n  appearance.size.zoom: {zoom}\n# {d}\n"
            ),
            FileFormat::Jsonc => format!(
                "{{\n// {a}\n\"advanced.logs.filter\": {filter}, // {b}\n\n/* {c} */ \"[os=linux]\": {{\n \"appearance.size.zoom\": {zoom}\n}}\n// {d}\n}}\n"
            ),
        };
        let dir = directory(&format!("random-{from}-{to}"));
        let path = dir.join(format!("settings.{}", FORMATS[from].extension()));
        std::fs::write(path, &text).expect("written");
        let mut settings = load(&dir);
        let before = settings.file(&FileId::Application).expect("the file").read.sections.clone();
        prop_assume!(settings.file(&FileId::Application).is_some_and(|f| f.read.unread.is_empty()));
        let done = settings.reformat(&FileId::Application, FORMATS[to]);
        let done = done.map_err(|e| TestCaseError::fail(format!("{e}\n{text}")))?;
        let got = std::fs::read_to_string(done.path).expect("the new file");
        let after = settings.file(&FileId::Application).expect("the file");
        prop_assert_eq!(&before, &after.read.sections, "{}", got);
        for said in [a, b, c, d] {
            let said = said.trim_start_matches('*').trim();
            prop_assert!(got.contains(said), "{said:?} is not in\n{got}");
        }
    }
}
