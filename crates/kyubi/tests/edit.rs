// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi config edit` ended by a signal: the built binary over a data root
//! of its own, with an account that was never signed in
//! ([configuration.md](../../../docs/configuration.md#editing-from-a-terminal)).

#![cfg(unix)]

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::process::ExitStatusExt as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use kyubi_matrix::storage::registry::NetworkPolicy;
use kyubi_matrix::storage::{AccountBook, AcctId, FileStore, StoreKey};

/// A data root with one account, as the harness makes one.
fn root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("kyubi-end-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&root);
    let data = root.join("data");
    std::fs::create_dir_all(root.join("config")).expect("a directory");
    std::fs::create_dir_all(&data).expect("a directory");
    std::fs::write(root.join("harness.json"), r#"{ "homeservers": [] }"#).expect("written");
    let keys = FileStore::new(&data.join("fixture-secrets")).expect("a store");
    let book = AccountBook::open(&keys, &data).expect("a new book");
    let acct = AcctId::new_random();
    StoreKey::create(&keys, acct).expect("a key");
    std::fs::create_dir_all(data.join("accounts").join(acct.to_string())).expect("a directory");
    book.add(
        acct,
        "https://example.org",
        NetworkPolicy::Direct,
        "default",
    )
    .expect("added");
    root
}

/// How many texts lie in the cache of `root`.
fn texts(root: &std::path::Path) -> usize {
    let Ok(edits) = std::fs::read_dir(root.join("cache").join("edit")) else {
        return 0;
    };
    let dirs = edits.filter_map(Result::ok).map(|entry| entry.path());
    dirs.filter(|path| path.is_dir()).count()
}

/// Whether an editor runs or a question is asked, a signal deletes the text;
/// Ctrl-C while the editor runs is the editor's.
#[test]
fn a_signal_deletes_the_text() {
    // What the editor does, and the signal sent once it said so. An editor
    // that ends at once has the command ask, and that is waited for too.
    let runs = "echo ready; read line; echo and more";
    for (name, editor, signal, code) in [
        ("term", runs, "TERM", 143),
        ("hup", runs, "HUP", 129),
        ("asked", "echo ready", "INT", 130),
    ] {
        let root = root(name);
        let script = root.join("editor.sh");
        std::fs::write(&script, editor).expect("written");
        let mut child = Command::new(env!("CARGO_BIN_EXE_kyubi"))
            .arg("--data-root")
            .arg(&root)
            .args(["config", "edit"])
            .env_remove("KYUBI_DATA_ROOT")
            .env_remove("VISUAL")
            .env("EDITOR", format!("sh '{}'", script.display()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("kyubi runs");
        let mut input = child.stdin.take().expect("its input");
        let mut lines = BufReader::new(child.stdout.take().expect("its output"));
        let mut line = String::new();
        lines.read_line(&mut line).expect("a line");
        assert_eq!(line, "ready\n", "{name}");
        assert_eq!(texts(&root), 1, "{name}");
        let send = |signal: &str| {
            let sent = Command::new("kill")
                .args(["-s", signal, &child.id().to_string()])
                .status();
            assert!(sent.expect("kill runs").success());
        };
        if name == "asked" {
            let mut question = vec![0; "Press Enter".len()];
            std::io::Read::read_exact(&mut lines, &mut question).expect("the question");
        } else {
            send("INT");
            std::thread::yield_now();
        }
        send(signal);
        let status = child.wait().expect("it ends");
        assert_eq!(
            (status.code(), status.signal()),
            (Some(code), None),
            "{name}"
        );
        assert_eq!(texts(&root), 0, "{name}");
        // The editor is left alone, and ends with its input.
        let _gone = input.write_all(b"\n");
        let _removed = std::fs::remove_dir_all(&root);
    }
}
