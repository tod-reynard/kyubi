// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The log files from a ring to `kyubi logs`, over a harness root whose keys
//! are in the fixture store. Expected values come from D635's text.

use std::time::Instant;

use kyubi_matrix::storage::{FileStore, SecretStore as _};
use kyubi_ui::logs::{FieldValue, LogText, Record};

use super::*;

struct Root {
    dir: PathBuf,
    ring: LogRing,
}

impl Root {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("kyubi-log-files-{name}-{}", std::process::id()));
        let _before = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("data")).expect("a root");
        fs::write(dir.join("harness.json"), "{\"homeservers\":[]}").expect("a harness file");
        Self {
            dir,
            ring: LogRing::default(),
        }
    }

    fn state_key(&self) -> StateKey {
        let store = FileStore::at(&self.dir.join("data").join("fixture-secrets"));
        let _none = store
            .get(kyubi_matrix::storage::SecretName::StateKey)
            .expect("the store is read");
        StateKey::create(&store).expect("a state key")
    }

    fn push(&self, name: &str) {
        self.ring.push(Record {
            seq: 0,
            time_ms: 0,
            level: "info",
            target: "kyubi".to_owned(),
            name: name.to_owned(),
            spans: Vec::new(),
            fields: vec![(
                "user".to_owned(),
                FieldValue::Str(LogText::with_clear(
                    "<mxid::0a1b2c3d>",
                    zeroize::Zeroizing::new("@qz:example.org".to_owned()),
                )),
            )],
        });
    }

    fn files(&self) -> Vec<OsString> {
        list(&self.dir.join("cache").join(FOLDER)).expect("listed")
    }

    fn logs(&self, words: &[&str]) -> String {
        let mut all = words.to_vec();
        let root = self.dir.to_string_lossy();
        all.extend(["--data-root", root.as_ref()]);
        printed(&all)
    }

    fn start(&self) -> Writing {
        let repeats = crate::logs::repeats::Repeats::new(self.ring.clone());
        let saying = repeats.start().expect("a thread");
        LogFiles::start(self.ring.clone(), saying, &self.dir.join("cache")).expect("a thread")
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _removed = fs::remove_dir_all(&self.dir);
    }
}

fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "never: {what}");
        std::thread::park_timeout(Duration::from_millis(20));
    }
}

/// What was logged before the keys were open is in the file, and so is the
/// last record before the end; `kyubi logs` lists the file and prints it.
#[test]
fn a_run_is_written_and_read() {
    let root = Root::new("run");
    let mut writing = root.start();
    let files = writing.files();
    root.push("before.the.key");
    files.set_to_file(true);
    files.unlocked(&root.state_key());
    eventually("a file", || root.files().len() == 1);
    root.push("at.the.end");
    writing.end();

    let names = root.files();
    let [name] = names.as_slice() else {
        panic!("one file: {names:?}");
    };
    let name = name.to_str().expect("text");
    assert!(root.logs(&[]).starts_with(&format!("{name}\t")));
    let outline = root.logs(&[name]);
    assert_eq!(outline.lines().count(), 2, "{outline}");
    assert!(outline.contains("before.the.key") && outline.contains("at.the.end"));
    assert!(!outline.contains("mxid"), "an outline shows no value");
    let shown = root.logs(&[name, "--show", "user"]);
    assert!(shown.contains("<mxid::0a1b2c3d>") && !shown.contains("@qz"));

    let raw = fs::read(root.dir.join("cache").join(FOLDER).join(name)).expect("read");
    assert!(
        !raw.windows(6).any(|w| w == b"before"),
        "nothing in the clear"
    );
}

/// Off, nothing reaches the disk; without a key, neither.
#[test]
fn nothing_is_written_unasked_or_without_a_key() {
    let root = Root::new("off");
    let mut writing = root.start();
    writing.files().unlocked(&root.state_key());
    root.push("a.record");
    writing.end();
    assert!(!root.dir.join("cache").exists());

    let mut writing = root.start();
    writing.files().set_to_file(true);
    writing.end();
    assert!(!root.dir.join("cache").exists());
}

/// Ten files are kept, and the oldest go.
#[test]
fn the_newest_ten_are_kept() {
    let root = Root::new("ten");
    let folder = root.dir.join("cache").join(FOLDER);
    fs::create_dir_all(&folder).expect("a folder");
    for n in 0..12 {
        fs::write(folder.join(format!("200001{n:02}T000000Z.kylog")), b"").expect("an old one");
    }
    fs::write(folder.join("notes.txt"), b"mine").expect("another's file");
    let mut writing = root.start();
    writing.files().set_to_file(true);
    writing.files().unlocked(&root.state_key());
    root.push("a.record");
    writing.end();
    let names = root.files();
    assert_eq!(names.len(), 10);
    assert_eq!(names.first().expect("ten"), "20000103T000000Z.kylog");
    assert!(folder.join("notes.txt").exists());
}

/// A clock that went back: the files of a later date are not newer, and the
/// one that was just begun is not deleted for them.
#[test]
fn the_file_of_this_run_stays() {
    let root = Root::new("later");
    let folder = root.dir.join("cache").join(FOLDER);
    fs::create_dir_all(&folder).expect("a folder");
    for n in 0..12 {
        let name = format!("300001{:02}T000000Z.kylog", n + 1);
        fs::write(folder.join(name), b"").expect("a later one");
    }
    let mut writing = root.start();
    writing.files().set_to_file(true);
    writing.files().unlocked(&root.state_key());
    root.push("a.record");
    writing.end();
    let names = root.files();
    assert_eq!(names.len(), 10);
    let own = names.first().and_then(|name| name.to_str()).expect("ten");
    assert!(!own.starts_with("3000"), "{own}");
    assert!(root.logs(&[own]).contains("a.record"));
}

#[test]
fn the_words_after_logs() {
    let parsed = |words: &[&str]| parse(&mut words.iter().map(OsString::from));
    assert_eq!(parsed(&[]), Ok(Command::default()));
    let all = parsed(&[
        "a.kylog",
        "--show",
        "state",
        "--show",
        "rows",
        "--key-file",
        "k",
    ]);
    let all = all.expect("they parse");
    assert_eq!(all.file, Some(PathBuf::from("a.kylog")));
    assert_eq!(all.show, ["state", "rows"]);
    let _refused = parsed(&["a", "b"]).expect_err("two files");
    let _refused = parsed(&["--passphrase", "x"]).expect_err("no such option");
}
