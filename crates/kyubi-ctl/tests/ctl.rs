// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi-ctl` against a fake endpoint: the built binary, run on a temporary
//! data root (`--data-root`) whose discovery file names a listener in this
//! test process that answers with canned responses. No app, no window and no
//! homeserver, so these run in `just test` on every platform
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#subcommands)).

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericFilePath, GenericNamespaced, ListenerOptions};
use kyubi_automation_proto::{
    AccountSnapshot, DISCOVERY_DIR, Discovery, EntrySnapshot, NodeSnapshot, NotificationsSnapshot,
    PROTOCOL_VERSION, PanelModel, PanelSnapshot, RailSnapshot, RegionSnapshot, Request, Response,
    RowSnapshot, RowThreadSnapshot, Snapshot, TabSnapshot,
};
use serde_json::{Value, json};

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// A fresh, empty directory for one test.
fn temp_root(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "kyubi-ctl-test-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _gone = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(DISCOVERY_DIR))
        .expect("the temporary root should be creatable");
    dir
}

/// The canned snapshot: a navigator in the left dock and a timeline in the
/// centre, with one non-ASCII room name.
fn snapshot(unredacted: bool) -> Snapshot {
    let text = |s: &str| {
        if unredacted {
            s.to_owned()
        } else {
            format!("(redacted, {} chars)", s.chars().count())
        }
    };
    let navigator = PanelSnapshot {
        id: 1,
        view: "navigator".to_owned(),
        label: "Rooms".to_owned(),
        model: Some(PanelModel::Navigator {
            account: Some("acct:1".to_owned()),
            rail: vec![RailSnapshot {
                reference: "acct:1".to_owned(),
                label: text("Alice"),
                colour: 0,
                tag: None,
                selected: true,
            }],
            tabs: vec![TabSnapshot {
                reference: "tab:outside".to_owned(),
                name: "Rooms".to_owned(),
                selected: true,
            }],
            entries: vec![
                EntrySnapshot {
                    reference: "room:1".to_owned(),
                    account: "acct:1".to_owned(),
                    name: text("general"),
                    selected: true,
                },
                EntrySnapshot {
                    reference: "room:2".to_owned(),
                    account: "acct:1".to_owned(),
                    name: text("caf\u{e9}"),
                    selected: false,
                },
            ],
        }),
    };
    let timeline = PanelSnapshot {
        id: 3,
        view: "timeline".to_owned(),
        label: text("general"),
        model: Some(PanelModel::Timeline {
            account: "acct:1".to_owned(),
            account_label: text("Alice"),
            room: "room:1".to_owned(),
            room_name: text("general"),
            rows: vec![
                RowSnapshot {
                    reference: "msg:1".to_owned(),
                    from: Some("user:2".to_owned()),
                    own: false,
                    state: "remote".to_owned(),
                    text: Some(text("hello there")),
                    undecryptable: false,
                    pool: None,
                    thread: None,
                },
                RowSnapshot {
                    reference: "msg:2".to_owned(),
                    from: Some("user:2".to_owned()),
                    own: false,
                    state: "remote".to_owned(),
                    text: Some(text("a question")),
                    undecryptable: false,
                    pool: None,
                    thread: Some(RowThreadSnapshot {
                        thread: "thread:7".to_owned(),
                        role: "root".to_owned(),
                        replies: Some(2),
                        latest_sender: Some(text("Bob")),
                        latest_text: Some(text("a reply")),
                        mark: Some("unread".to_owned()),
                        count: Some(2),
                        mentions: Some(0),
                    }),
                },
            ],
            draft_chars: 0,
            selected: None,
            reply_to: None,
            confirm: None,
            send_as: None,
            pinned: None,
            report: None,
        }),
    };
    Snapshot {
        appearance: "dark".to_owned(),
        regions: vec![
            RegionSnapshot {
                region: "centre".to_owned(),
                visibility: "shown".to_owned(),
                size: 0,
                tree: Some(NodeSnapshot::TabGroup {
                    id: "2.0".to_owned(),
                    panels: vec![timeline],
                    active: 0,
                    collapsed: false,
                }),
            },
            RegionSnapshot {
                region: "left".to_owned(),
                visibility: "shown".to_owned(),
                size: 30,
                tree: Some(NodeSnapshot::TabGroup {
                    id: "1.0".to_owned(),
                    panels: vec![navigator],
                    active: 0,
                    collapsed: false,
                }),
            },
        ],
        focus_group: "2.0".to_owned(),
        focus_panel: 3,
        zoomed: None,
        revision: 7,
        data_revision: 9,
        busy: 0,
        unredacted,
        accounts: vec![AccountSnapshot {
            reference: "acct:1".to_owned(),
            label: text("Alice"),
            state: "syncing".to_owned(),
            rooms: 2,
        }],
        hints: Vec::new(),
        announcement: None,
        notifications: NotificationsSnapshot::default(),
    }
}

fn answer(request: &Request) -> Response {
    match request {
        Request::Hello { .. } => Response::Hello {
            protocol_version: PROTOCOL_VERSION,
            build_id: "test".to_owned(),
        },
        Request::Snapshot { unredacted } => Response::Snapshot(Box::new(snapshot(*unredacted))),
        Request::Idle => Response::Idle {
            busy: 0,
            revision: 7,
            data_revision: 9,
        },
        // Not a fixture session, so the OS-channel `a11y` subcommands
        // must refuse before they touch the OS tree.
        Request::Session => Response::Session { fixture: false },
        _ => Response::Done,
    }
}

/// Serves one connection: one request per line, answered from [`answer`].
fn serve(stream: interprocess::local_socket::Stream) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
        let Ok(request) = serde_json::from_str::<Request>(&line) else {
            return;
        };
        let mut out = serde_json::to_string(&answer(&request)).expect("a response should encode");
        out.push('\n');
        if reader.get_mut().write_all(out.as_bytes()).is_err() {
            return;
        }
        line.clear();
    }
}

/// Starts a fake endpoint for `root` and writes its discovery file. The
/// listener thread lives until the test process ends.
fn fake_app(root: &Path) -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let (endpoint, listener) = if cfg!(windows) {
        let name = format!("kyubi-ctl-test-{}-{n}", std::process::id());
        let ns = name
            .clone()
            .to_ns_name::<GenericNamespaced>()
            .expect("the pipe name should be valid");
        (
            format!("ns:{name}"),
            ListenerOptions::new().name(ns).create_sync(),
        )
    } else {
        let path = root.join(DISCOVERY_DIR).join("fake.sock");
        let text = path.display().to_string();
        let fs = text
            .clone()
            .to_fs_name::<GenericFilePath>()
            .expect("the socket path should be valid");
        (
            format!("fs:{text}"),
            ListenerOptions::new().name(fs).create_sync(),
        )
    };
    let listener = listener.expect("the fake endpoint should listen");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            serve(stream);
        }
    });
    let started_at = 1_700_000_000_000 + n;
    let discovery = Discovery {
        pid: 4_000_000 + u32::try_from(n).unwrap_or(0),
        started_at,
        endpoint,
        token: TOKEN.to_owned(),
        protocol_version: PROTOCOL_VERSION,
        build_id: "test".to_owned(),
    };
    std::fs::write(
        root.join(DISCOVERY_DIR)
            .join(format!("{}.json", discovery.pid)),
        serde_json::to_string(&discovery).expect("the discovery file should encode"),
    )
    .expect("the discovery file should be writable");
    started_at
}

/// Runs `kyubi-ctl` with `args` and returns its exit code, its JSON and its
/// raw stdout.
fn ctl(args: &[&str]) -> (i32, Value, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kyubi-ctl"))
        .args(args)
        .output()
        .expect("kyubi-ctl should run");
    let raw = String::from_utf8(out.stdout).expect("stdout should be UTF-8");
    let value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({ "unparsed": raw }));
    (out.status.code().unwrap_or(-1), value, raw)
}

fn root_arg(root: &Path) -> String {
    root.display().to_string()
}

/// The recording for a root's fake instance.
fn recording(root: &Path, started_at: u64) -> PathBuf {
    let name = root
        .file_name()
        .expect("a temporary root has a name")
        .to_string_lossy()
        .into_owned();
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/kyubi-ctl/sessions")
        .join(format!("{name}-{started_at}.jsonl"))
}

#[test]
fn a_usage_error_is_json_on_stdout_with_exit_2() {
    let (code, value, _) = ctl(&["no-such-subcommand"]);
    assert_eq!(code, 2);
    assert_eq!(value["error"]["kind"], "Usage");
}

#[test]
fn launch_refuses_a_data_root() {
    let root = temp_root("launch");
    let (code, value, _) = ctl(&["--data-root", &root_arg(&root), "launch"]);
    assert_eq!(code, 2, "{value}");
    assert_eq!(value["error"]["kind"], "Usage");
    let _gone = std::fs::remove_dir_all(&root);
}

#[test]
fn data_root_and_fixture_together_are_a_usage_error() {
    let root = temp_root("both");
    let (code, value, _) = ctl(&[
        "--data-root",
        &root_arg(&root),
        "--fixture",
        "x",
        "snapshot",
    ]);
    assert_eq!(code, 2, "{value}");
    let _gone = std::fs::remove_dir_all(&root);
}

#[test]
fn a_root_without_an_instance_exits_3() {
    let root = temp_root("none");
    let (code, value, _) = ctl(&["--data-root", &root_arg(&root), "snapshot"]);
    assert_eq!(code, 3, "{value}");
    assert_eq!(value["error"]["kind"], "NoInstance");
    let _gone = std::fs::remove_dir_all(&root);
}

/// A call that names a root where nothing was launched says so, and names
/// the roots beside it that have an instance, rather than an OS error
/// about a path (found 2026-12-04: calls on another root than `launch`
/// used answered "the system cannot find the path specified" while the
/// app ran on its own root).
#[test]
fn a_root_never_launched_names_the_roots_that_were() {
    let parent = temp_root("parent");
    std::fs::create_dir_all(parent.join("live").join(DISCOVERY_DIR))
        .expect("the live root should be creatable");
    std::fs::write(parent.join("live").join(DISCOVERY_DIR).join("1.json"), "{}")
        .expect("the discovery file should be writable");
    let gone = parent.join("gone");
    let (code, value, _) = ctl(&["--data-root", &root_arg(&gone), "snapshot"]);
    assert_eq!(code, 3, "{value}");
    assert_eq!(value["error"]["kind"], "NoInstance");
    let message = value["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("no instance was launched at the root `gone`"),
        "{message}"
    );
    assert!(
        message.ends_with("roots beside it with a discovery file: live"),
        "{message}"
    );
    let _gone = std::fs::remove_dir_all(&parent);
}

#[test]
fn snapshot_as_aria_text_is_ascii_and_names_refs() {
    let root = temp_root("aria");
    let started_at = fake_app(&root);
    let (code, value, raw) = ctl(&[
        "--data-root",
        &root_arg(&root),
        "snapshot",
        "--format",
        "aria",
        "--unredacted",
    ]);
    assert_eq!(code, 0, "{value}");
    assert!(raw.is_ascii(), "stdout must be ASCII: {raw}");
    assert!(
        raw.contains("caf\\u00e9"),
        "non-ASCII must be escaped: {raw}"
    );
    let aria = value["aria"].as_str().expect("the aria field is a string");
    assert!(aria.starts_with("- window \"kyubi\""), "{aria}");
    assert!(aria.contains("[focused-panel=panel:timeline#3]"), "{aria}");
    assert!(
        aria.contains("- option \"general\" [ref=room:1] [selected] [account=acct:1]"),
        "{aria}"
    );
    assert!(
        aria.contains(
            "- article \"msg:1\" [ref=msg:1] [from=user:2] [state=remote] text=\"hello there\""
        ),
        "{aria}"
    );
    // A thread root's row names its thread, its role, its replies and its
    // mark (features-and-mscs.md, Threads).
    assert!(
        aria.contains(
            "- article \"msg:2\" [ref=msg:2] [from=user:2] [state=remote] [thread=thread:7] [thread-role=root] [replies=2] [thread-mark=unread] text=\"a question\""
        ),
        "{aria}"
    );
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

#[test]
fn a11y_reads_the_os_tree_only_in_a_fixture_session() {
    let root = temp_root("a11y-gate");
    let started_at = fake_app(&root);
    let r = root_arg(&root);
    // `--timeout` after the subcommand, as the CI probe passes it.
    for args in [
        ["a11y", "find", "*", "--timeout", "1s"],
        ["a11y", "press", "kyubi.status", "--timeout", "1s"],
    ] {
        let (code, value, _) = ctl(&[&["--data-root", r.as_str()][..], &args[..]].concat());
        assert_eq!(code, 1, "{value}");
        assert_eq!(value["error"]["kind"], "NotFixtureSession", "{value}");
    }
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

#[test]
fn find_returns_refs_by_text_and_role() {
    let root = temp_root("find");
    let started_at = fake_app(&root);
    let r = root_arg(&root);
    let (code, value, _) = ctl(&["--data-root", &r, "find", "GENERAL", "--unredacted"]);
    assert_eq!(code, 0, "{value}");
    let refs: Vec<&str> = value["matches"]
        .as_array()
        .expect("matches is a list")
        .iter()
        .filter_map(|m| m["ref"].as_str())
        .collect();
    assert_eq!(refs, ["panel:timeline#3", "room:1"], "{value}");
    let (_, value, _) = ctl(&[
        "--data-root",
        &r,
        "find",
        "general",
        "--role",
        "option",
        "--unredacted",
    ]);
    assert_eq!(
        value["matches"].as_array().map(Vec::len),
        Some(1),
        "{value}"
    );
    // Redacted, the text is not there to find.
    let (_, value, _) = ctl(&["--data-root", &r, "find", "hello"]);
    assert_eq!(
        value["matches"].as_array().map(Vec::len),
        Some(0),
        "{value}"
    );
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

#[test]
fn snapshot_panel_prints_one_view_model() {
    let root = temp_root("panel");
    let started_at = fake_app(&root);
    let r = root_arg(&root);
    for wanted in ["panel:timeline#3", "3", "panel:#3"] {
        let (code, value, _) = ctl(&["--data-root", &r, "snapshot", "--panel", wanted]);
        assert_eq!(code, 0, "{wanted}: {value}");
        assert_eq!(value["ref"], "panel:timeline#3");
        assert_eq!(value["panel"]["model"]["kind"], "timeline");
    }
    let (code, value, _) = ctl(&[
        "--data-root",
        &r,
        "snapshot",
        "--panel",
        "panel:navigator#3",
    ]);
    assert_eq!(code, 1, "{value}");
    assert_eq!(value["error"]["kind"], "NotFound");
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

#[test]
fn calls_are_recorded_and_replay_matches_or_reports_the_difference() {
    let root = temp_root("replay");
    let started_at = fake_app(&root);
    let r = root_arg(&root);
    let file = recording(&root, started_at);
    let _gone = std::fs::remove_file(&file);
    assert_eq!(
        ctl(&["--data-root", &r, "snapshot", "--format", "aria"]).0,
        0
    );
    assert_eq!(
        ctl(&["--data-root", &r, "snapshot", "--panel", "nine"]).0,
        1
    );
    let text = std::fs::read_to_string(&file).expect("the calls should be recorded");
    let lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).expect("each recorded line is JSON"))
        .collect();
    assert_eq!(lines.len(), 2, "{text}");
    // The instance options are not recorded; the rest is, with the exit code.
    assert_eq!(lines[0]["args"], json!(["snapshot", "--format", "aria"]));
    assert_eq!(lines[1]["exit"], 1);

    let (code, value, _) = ctl(&["--data-root", &r, "replay", &file.display().to_string()]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["matched"], true);
    assert_eq!(value["steps"].as_array().map(Vec::len), Some(2));
    // Replay records nothing, neither itself nor the calls it runs.
    assert_eq!(
        std::fs::read_to_string(&file)
            .map(|t| t.lines().count())
            .ok(),
        Some(2)
    );

    // A recording whose output differs is reported, step by step.
    let tampered = root.join("tampered.jsonl");
    std::fs::write(&tampered, text.replace("chars)", "chars!)")).expect("writable");
    let (code, value, _) = ctl(&[
        "--data-root",
        &r,
        "replay",
        &tampered.display().to_string(),
        "--stop-on-diff",
    ]);
    assert_eq!(code, 1, "{value}");
    assert_eq!(value["error"]["kind"], "ReplayMismatch");
    assert_eq!(value["error"]["steps"][0]["matched"], false);
    assert_eq!(value["error"]["steps"].as_array().map(Vec::len), Some(1));
    let _gone = std::fs::remove_file(&file);
    let _gone = std::fs::remove_dir_all(&root);
}

#[test]
fn a_rebuilt_binary_marks_every_output_stale() {
    let root = temp_root("stale");
    let started_at = fake_app(&root);
    let r = root_arg(&root);
    let profile = format!("test-stale-{}", std::process::id());
    let bin = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/kyubi-ctl/bin")
        .join(&profile);
    std::fs::create_dir_all(&bin).expect("the sidecar directory should be creatable");
    std::fs::write(bin.join("kyubi.build-id"), "one\n").expect("writable");
    std::fs::write(
        root.join("launched.json"),
        json!({ "profile": profile, "build": "one" }).to_string(),
    )
    .expect("writable");
    let (_, value, _) = ctl(&["--data-root", &r, "snapshot", "--panel", "3"]);
    assert!(value.get("stale_build").is_none(), "{value}");
    std::fs::write(bin.join("kyubi.build-id"), "two\n").expect("writable");
    let (_, value, _) = ctl(&["--data-root", &r, "snapshot", "--panel", "3"]);
    assert_eq!(value["stale_build"], true, "{value}");
    let _gone = std::fs::remove_dir_all(&bin);
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}
