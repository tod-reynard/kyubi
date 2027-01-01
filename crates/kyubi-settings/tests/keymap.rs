// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The form of the user's keymap file (D531): the same entries from each of
//! the three formats, what is said of a file that is not one, and which file
//! of a directory it is.

use std::path::PathBuf;

use kyubi_settings::keymap::{KeymapEntry, KeymapRead, load, new_file, read};
use kyubi_settings::read::Diagnostic;
use kyubi_settings::schema::FileFormat;

const FORMATS: [FileFormat; 3] = [FileFormat::Toml, FileFormat::Yaml, FileFormat::Jsonc];

fn entries(text: &str, format: FileFormat) -> Vec<KeymapEntry> {
    let (read, diagnostics) = read(text, format);
    assert_eq!(diagnostics, Vec::<Diagnostic>::new(), "{text}");
    let KeymapRead::Entries(entries) = read else {
        unreachable!("the file is a keymap: {text}");
    };
    entries
}

/// An entry without its places in the text.
fn plain(entry: &KeymapEntry) -> String {
    let keys: Vec<&str> = entry.keys.iter().map(|k| k.value.as_str()).collect();
    format!(
        "{} {:?} {} {:?}",
        keys.join(","),
        entry.action.value,
        entry
            .args
            .as_ref()
            .map_or_else(String::new, |a| a.value.to_string()),
        entry.when.as_ref().map(|w| &w.value)
    )
}

fn directory(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-keymap")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(&dir).expect("the directory is made");
    dir
}

#[test]
fn the_three_formats_hold_the_same_entries() {
    let toml = r#"
[[bindings]]
keys = ["g g", "f4"]
action = "a::B"
args = { side = "left" }
when = "Timeline"

[[bindings]]
keys = "l"
action = false
"#;
    let yaml = "bindings:\n  - keys: [g g, f4]\n    action: a::B\n    args: { side: left }\n    when: Timeline\n  - keys: l\n    action: false\n";
    let jsonc = r#"{ "$schema": "x", "bindings": [ // two
  { "keys": ["g g", "f4"], "action": "a::B", "args": { "side": "left" }, "when": "Timeline" },
  { "keys": "l", "action": false },
] }"#;
    let want = [
        r#"g g,f4 Some("a::B") {"side":"left"} Some("Timeline")"#,
        "l None  None",
    ];
    for (text, format) in [
        (toml, FileFormat::Toml),
        (yaml, FileFormat::Yaml),
        (jsonc, FileFormat::Jsonc),
    ] {
        let got: Vec<String> = entries(text, format).iter().map(plain).collect();
        assert_eq!(got, want, "{format:?}");
        for entry in entries(text, format) {
            for keys in &entry.keys {
                let written = text.get(keys.span.clone()).expect("a place in the text");
                assert!(written.contains(&keys.value), "{written}");
            }
        }
    }
}

#[test]
fn a_file_with_nothing_in_it_has_no_entries() {
    for (text, format) in [
        ("", FileFormat::Toml),
        ("# only this\n", FileFormat::Toml),
        ("", FileFormat::Yaml),
        ("bindings:\n", FileFormat::Yaml),
        ("{}", FileFormat::Jsonc),
    ] {
        assert_eq!(entries(text, format), Vec::new(), "{text:?}");
    }
    for format in FORMATS {
        assert_eq!(entries(&new_file(format), format), Vec::new(), "{format:?}");
    }
}

/// A file that cannot be read as a keymap says so, and is not an empty one:
/// the keys stay as they were.
#[test]
fn a_file_that_is_no_keymap_is_unread() {
    for (text, format) in [
        ("[[bindings]", FileFormat::Toml),
        ("{ \"bindings\": [", FileFormat::Jsonc),
        ("[]", FileFormat::Jsonc),
        ("just words", FileFormat::Yaml),
    ] {
        let (read, diagnostics) = read(text, format);
        assert_eq!(read, KeymapRead::Unread, "{text}");
        assert_eq!(diagnostics.len(), 1, "{text}");
    }
}

#[test]
fn only_one_keymap_file_is_read() {
    let dir = directory("one");
    let file = load(&dir).expect("a look");
    assert_eq!((file.path, file.read), (None, KeymapRead::None));
    std::fs::write(dir.join("keymap.yml"), "bindings: []\n").expect("written");
    let file = load(&dir).expect("a look");
    assert_eq!(file.path, Some(dir.join("keymap.yml")));
    assert_eq!(file.read, KeymapRead::Entries(Vec::new()));
    std::fs::write(dir.join("keymap.toml"), "").expect("written");
    let file = load(&dir).expect("a look");
    assert_eq!((file.path, file.read), (None, KeymapRead::None));
    let codes: Vec<&str> = file.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["two-files"]);
}
