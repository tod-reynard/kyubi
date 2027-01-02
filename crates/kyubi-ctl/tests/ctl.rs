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
    AccountSnapshot, ActionInfo, CreateJoinSnapshot, DISCOVERY_DIR, Discovery, EntrySnapshot,
    NodeSnapshot, NotificationsSnapshot, PROTOCOL_VERSION, PanelModel, PanelSnapshot, RailSnapshot,
    RegionSnapshot, RemovalSnapshot, Reply, Request, Response, RichSnapshot, RowSnapshot,
    RowThreadSnapshot, SendAsSnapshot, Snapshot, Stamp, TabSnapshot,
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
/// centre, with one non-ASCII room name. With `dialog`, the timeline holds
/// its send-as confirmation open.
fn snapshot(unredacted: bool, dialog: bool) -> Snapshot {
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
        preview: false,
        unread: false,
        mentions: 0,
        model: Some(PanelModel::Navigator {
            leaving: None,
            rooms: None,
            account: Some("acct:1".to_owned()),
            rail: vec![RailSnapshot {
                reference: "acct:1".to_owned(),
                label: text("Alice"),
                tag: None,
                selected: true,
                count: 1,
                unread: true,
            }],
            tabs: vec![TabSnapshot {
                reference: "tab:outside".to_owned(),
                name: "Rooms".to_owned(),
                selected: true,
                marked: false,
                unread: true,
                mentions: 1,
            }],
            filter: None,
            sort: Some("name".to_owned()),
            sort_own: true,
            rows: Some("preview".to_owned()),
            create: dialog.then(|| CreateJoinSnapshot {
                page: "room".to_owned(),
                chars: 6,
                encrypted: true,
                encrypted_state: None,
                submit: "Create room".to_owned(),
                sending: false,
                problem: Some("refused".to_owned()),
            }),
            entries: vec![
                EntrySnapshot {
                    reference: "room:1".to_owned(),
                    account: "acct:1".to_owned(),
                    name: text("general"),
                    depth: 0,
                    space: false,
                    open: false,
                    selected: true,
                    marked: false,
                    unread: true,
                    count: 1,
                    mentions: 1,
                    muted: true,
                    level: Some("quiet".to_owned()),
                    sign: Some("quiet".to_owned()),
                    membership: None,
                    latest: Some(text("Hana: hello")),
                },
                EntrySnapshot {
                    reference: "room:2".to_owned(),
                    account: "acct:1".to_owned(),
                    name: text("caf\u{e9}"),
                    depth: 0,
                    space: false,
                    open: false,
                    selected: false,
                    marked: false,
                    unread: false,
                    count: 0,
                    mentions: 0,
                    muted: false,
                    level: None,
                    sign: None,
                    membership: None,
                    latest: None,
                },
            ],
            report: None,
        }),
    };
    let timeline = PanelSnapshot {
        id: 3,
        view: "timeline".to_owned(),
        label: text("general"),
        preview: false,
        unread: false,
        mentions: 0,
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
                    failure: None,
                    text: Some(text("hello there")),
                    undecryptable: false,
                    readers: 1,
                    pinned: true,
                    pool: None,
                    thread: None,
                    time: Some(1_797_152_730_250),
                    rich: Some(RichSnapshot {
                        file: None,
                        text: None,
                        metadata: None,
                        shortened: true,
                        spoilers: Some("masked".to_owned()),
                        drawings: Vec::new(),
                        details: vec!["closed".to_owned()],
                        image: Some("held".to_owned()),
                        motion: None,
                        quote: Some("failed".to_owned()),
                    }),
                },
                RowSnapshot {
                    reference: "msg:2".to_owned(),
                    from: Some("user:2".to_owned()),
                    own: false,
                    state: "remote".to_owned(),
                    failure: None,
                    text: Some(text("a question")),
                    undecryptable: false,
                    readers: 1,
                    pinned: false,
                    pool: None,
                    time: None,
                    rich: None,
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
            typing: 0,
            draft_chars: 0,
            selected: None,
            selection_shown: false,
            reply_to: None,
            reply_bell: None,
            editing: None,
            deletion: None,
            unsent: None,
            identity: None,
            completion: None,
            vim: None,
            command: None,
            rooms: None,
            emoji_picker: None,
            confirm: None,
            send_as: dialog.then(|| SendAsSnapshot {
                send: "message".to_owned(),
                account: "acct:1".to_owned(),
                text: text("Send as Alice?"),
            }),
            long_message: None,
            read_only: false,
            paste: None,
            link: None,
            pinned: None,
            report: None,
            poll: None,
            attachment: None,
            invite: None,
            failed_invites: Vec::new(),
            offered_history: Vec::new(),
            invitation: None,
            put_out: None,
            leaving: None,
            members: None,
            threads: None,
            lacking_keys: None,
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
            id: "acct-00000000-0000-4000-8000-000000000001".to_owned(),
            label: text("Alice"),
            state: "syncing".to_owned(),
            rooms: 2,
            recovery: None,
            marks: Vec::new(),
        }],
        hints: Vec::new(),
        announcement: None,
        notifications: NotificationsSnapshot::default(),
        profiles: Vec::new(),
        switcher: None,
        link_question: None,
        broadcast: None,
        viewer: None,
        acting: None,
        deleting: None,
        knock: None,
        sharing_history: None,
        requests: Vec::new(),
    }
}

fn answer(request: &Request, dialog: bool) -> Response {
    match request {
        Request::Hello { .. } => Response::Hello {
            protocol_version: PROTOCOL_VERSION,
            build_id: "test".to_owned(),
        },
        Request::Snapshot { unredacted } => {
            Response::Snapshot(Box::new(snapshot(*unredacted, dialog)))
        }
        Request::Idle => Response::Idle {
            busy: 0,
            revision: 7,
            data_revision: 9,
        },
        // Not a fixture session, so the OS-channel `a11y` subcommands
        // must refuse before they touch the OS tree.
        Request::Session => Response::Session { fixture: false },
        Request::Actions => Response::Actions {
            actions: vec![
                ActionInfo {
                    name: "navigator::Open".to_owned(),
                    doc: Some("Open the selected room.".to_owned()),
                    schema: None,
                    binding: Some("enter".to_owned()),
                    available: true,
                },
                ActionInfo {
                    name: "navigator::BrowseAccount".to_owned(),
                    doc: Some("Browse an account.".to_owned()),
                    schema: Some(json!({ "type": "object" })),
                    binding: None,
                    available: true,
                },
                ActionInfo {
                    name: "spaces::Expand".to_owned(),
                    doc: Some("Expand a subspace in place.".to_owned()),
                    schema: None,
                    binding: None,
                    available: false,
                },
            ],
        },
        Request::Do { .. } => Response::Dispatched {
            revision_changed: false,
        },
        _ => Response::Done,
    }
}

/// The stamp the fake answers every request but `hello` with.
const STAMP: Stamp = Stamp {
    revision: 7,
    frame: 42,
};

/// How a fake endpoint answers a request.
type Respond = std::sync::Arc<dyn Fn(&Request) -> Response + Send + Sync>;

/// Serves one connection: one request per line, answered by `respond`.
fn serve(stream: interprocess::local_socket::Stream, respond: &Respond) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
        let Ok(request) = serde_json::from_str::<Request>(&line) else {
            return;
        };
        let reply = Reply {
            at: (!matches!(request, Request::Hello { .. })).then_some(STAMP),
            response: respond(&request),
        };
        let mut out = serde_json::to_string(&reply).expect("a reply should encode");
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
    fake_app_with(root, false)
}

/// As [`fake_app`], with the timeline's send-as dialog open when `dialog`.
fn fake_app_with(root: &Path, dialog: bool) -> u64 {
    fake_app_answering(root, std::sync::Arc::new(move |r| answer(r, dialog)))
}

/// A fake endpoint for `root` that answers with `respond`.
fn fake_app_answering(root: &Path, respond: Respond) -> u64 {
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
    // As a running kyubi does (D790): without it the discovery file is one
    // a crash left behind.
    let held = kyubi_platform::hold_instance(&root.join("data"), std::time::Duration::ZERO)
        .expect("the fake app holds its root");
    std::thread::spawn(move || {
        let _held = held;
        for stream in listener.incoming().flatten() {
            serve(stream, &respond);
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

/// A discovery file whose kyubi is gone names no instance, whatever else
/// answers at its endpoint, and is removed (D790).
#[test]
fn a_file_a_crash_left_is_no_instance() {
    let root = temp_root("crashed");
    let file = root.join(DISCOVERY_DIR).join("4000000.json");
    let discovery = Discovery {
        pid: 4_000_000,
        started_at: 1,
        endpoint: "fs:/nowhere".to_owned(),
        token: TOKEN.to_owned(),
        protocol_version: PROTOCOL_VERSION,
        build_id: "test".to_owned(),
    };
    let text = serde_json::to_string(&discovery).expect("the discovery file should encode");
    std::fs::write(&file, text).expect("the discovery file should be writable");
    let (code, value, _) = ctl(&["--data-root", &root_arg(&root), "snapshot"]);
    assert_eq!(code, 3, "{value}");
    assert_eq!(value["error"]["kind"], "NoInstance");
    assert!(!file.exists(), "the stale file is removed");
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
        aria.contains(
            "- option \"general\" [ref=room:1] [selected] [account=acct:1] [unread=1] [mentions=1]"
        ),
        "{aria}"
    );
    assert!(
        aria.contains(
            "- article \"msg:1\" [ref=msg:1] [from=user:2] [state=remote] [pinned] [readers=1] [shortened] [spoilers=masked] [image=held] [quote=failed] text=\"hello there\""
        ),
        "{aria}"
    );
    // A thread root's row names its thread, its role, its replies and its
    // mark (features-and-mscs.md, Threads).
    assert!(
        aria.contains(
            "- article \"msg:2\" [ref=msg:2] [from=user:2] [state=remote] [readers=1] [thread=thread:7] [thread-role=root] [replies=2] [thread-mark=unread] text=\"a question\""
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
        ["a11y", "increment", "kyubi.status", "--timeout", "1s"],
        ["a11y", "decrement", "kyubi.status", "--timeout", "1s"],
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

#[test]
fn every_answer_carries_the_revision_and_frame_it_came_at() {
    let root = temp_root("stamp");
    let started_at = fake_app(&root);
    let r = root_arg(&root);
    let (code, value, _) = ctl(&["--data-root", &r, "snapshot", "--panel", "3"]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["revision"], 7);
    assert_eq!(value["frame"], 42);
    let (_, value, _) = ctl(&["--data-root", &r, "logs"]);
    assert_eq!(value["frame"], 42, "{value}");
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

#[test]
fn actions_filter_by_name_text_and_availability() {
    let root = temp_root("actions");
    let started_at = fake_app(&root);
    let r = root_arg(&root);
    let names = |value: &Value| -> Vec<String> {
        value["actions"]
            .as_array()
            .expect("actions")
            .iter()
            .filter_map(|a| a["name"].as_str().map(str::to_owned))
            .collect()
    };
    let (_, all, _) = ctl(&["--data-root", &r, "actions"]);
    assert_eq!(names(&all).len(), 3, "{all}");
    let (_, available, _) = ctl(&["--data-root", &r, "actions", "--available"]);
    assert_eq!(
        names(&available),
        ["navigator::Open", "navigator::BrowseAccount"]
    );
    let (_, filtered, _) = ctl(&["--data-root", &r, "actions", "--filter", "SUBSPACE"]);
    assert_eq!(
        names(&filtered),
        ["spaces::Expand"],
        "the documentation counts"
    );
    let (code, one, _) = ctl(&["--data-root", &r, "actions", "navigator::BrowseAccount"]);
    assert_eq!(code, 0, "{one}");
    assert_eq!(one["action"]["schema"]["type"], "object");
    let (code, none, _) = ctl(&["--data-root", &r, "actions", "no::Such"]);
    assert_eq!(code, 1, "{none}");
    assert_eq!(none["error"]["kind"], "NotFound");
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

#[test]
fn do_with_a_panel_names_it_by_ref_and_refuses_an_unknown_one() {
    let root = temp_root("do-panel");
    let started_at = fake_app(&root);
    let r = root_arg(&root);
    let (code, value, _) = ctl(&[
        "--data-root",
        &r,
        "do",
        "--panel",
        "panel:timeline#3",
        "--no-settle",
        "timeline::FocusComposer",
    ]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["dispatched"], true);
    let (code, value, _) = ctl(&[
        "--data-root",
        &r,
        "do",
        "--panel",
        "panel:timeline#9",
        "timeline::FocusComposer",
    ]);
    assert_eq!(code, 1, "{value}");
    assert_eq!(value["error"]["kind"], "NotFound");
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

#[test]
fn snapshot_narrows_to_a_subtree_a_depth_and_a_part() {
    let root = temp_root("narrow");
    let started_at = fake_app(&root);
    let r = root_arg(&root);
    let (code, value, _) = ctl(&[
        "--data-root",
        &r,
        "snapshot",
        "--format",
        "aria",
        "--root",
        "panel:timeline#3",
        "--depth",
        "0",
    ]);
    assert_eq!(code, 0, "{value}");
    let aria = value["aria"].as_str().expect("aria text");
    assert_eq!(aria.lines().count(), 1, "{aria}");
    assert!(aria.starts_with("- panel "), "{aria}");
    assert!(aria.contains("[ref=panel:timeline#3]"), "{aria}");
    let (_, tree, _) = ctl(&["--data-root", &r, "snapshot", "--root", "dock:left"]);
    assert_eq!(tree["tree"]["ref"], "dock:left", "{tree}");
    let (_, layout, _) = ctl(&["--data-root", &r, "snapshot", "--only", "layout"]);
    assert!(layout["regions"].is_array(), "{layout}");
    assert!(!layout.to_string().contains("\"model\""), "{layout}");
    let (_, focus, _) = ctl(&["--data-root", &r, "snapshot", "--only", "focus"]);
    assert_eq!(focus["focused_panel"], "panel:timeline#3", "{focus}");
    assert_eq!(focus["blocking"], false);
    let (code, missing, _) = ctl(&["--data-root", &r, "snapshot", "--root", "panel:x#9"]);
    assert_eq!(code, 1, "{missing}");
    assert_eq!(missing["error"]["kind"], "NotFound");
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

/// Each dialog a panel holds open is named in the focus part with its
/// panel's ref, role and name, and `blocking` says that it waits for an
/// answer (CT-10); the focused panel is still found by its number (CT-12).
#[test]
fn the_focus_part_names_an_open_dialog_and_blocks() {
    let root = temp_root("dialog");
    let started_at = fake_app_with(&root, true);
    let r = root_arg(&root);
    let (code, focus, _) = ctl(&["--data-root", &r, "snapshot", "--only", "focus"]);
    assert_eq!(code, 0, "{focus}");
    assert_eq!(focus["blocking"], true, "{focus}");
    assert_eq!(focus["focused_panel"], "panel:timeline#3", "{focus}");
    let dialogs = focus["dialogs"].as_array().cloned().unwrap_or_default();
    let named: Vec<[&Value; 3]> = dialogs
        .iter()
        .map(|dialog| [&dialog["panel"], &dialog["role"], &dialog["name"]])
        .collect();
    assert_eq!(
        named,
        [
            ["panel:timeline#3", "alertdialog", "(redacted, 14 chars)"],
            ["panel:navigator#1", "dialog", "create or join"],
        ],
        "{focus}"
    );
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

#[test]
fn wait_conditions_match_the_snapshot_or_time_out() {
    let root = temp_root("wait");
    let started_at = fake_app(&root);
    let r = root_arg(&root);
    for args in [
        &["wait", "focus", "panel:timeline#3"][..],
        &["wait", "account", "acct:1", "syncing"],
        &["wait", "revision", "7"],
        &["wait", "gone", "text no snapshot holds"],
        &["wait", "layout", "PANEL:TIMELINE"],
        &["wait", "action", "navigator::Open"],
    ] {
        let (code, value, _) = ctl(&[&["--data-root", r.as_str()][..], args].concat());
        assert_eq!(code, 0, "{args:?}: {value}");
        assert_eq!(value["matched"], true, "{args:?}");
        assert_eq!(value["frame"], 42, "{args:?}");
    }
    for args in [
        &["wait", "revision", "8", "--timeout", "300ms"][..],
        &["wait", "action", "spaces::Expand", "--timeout", "300ms"],
        &["wait", "focus", "panel:navigator#1", "--timeout", "300ms"],
    ] {
        let (code, value, _) = ctl(&[&["--data-root", r.as_str()][..], args].concat());
        assert_eq!(code, 1, "{args:?}: {value}");
        assert_eq!(value["error"]["kind"], "Timeout", "{args:?}");
    }
    let (code, value, _) = ctl(&["--data-root", &r, "wait", "account", "acct:1"]);
    assert_eq!(code, 2, "{value}");
    assert_eq!(value["error"]["kind"], "Usage");
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

/// `KYUBI_DATA_ROOT` names the root when no option does, and `--pid`
/// narrows the root's discovery files to that process.
#[test]
fn the_data_root_variable_and_pid_choose_the_instance() {
    let root = temp_root("env");
    let started_at = fake_app(&root);
    let out = Command::new(env!("CARGO_BIN_EXE_kyubi-ctl"))
        .args(["snapshot", "--panel", "3"])
        .env("KYUBI_DATA_ROOT", &root)
        .output()
        .expect("kyubi-ctl should run");
    let value: Value = serde_json::from_slice(&out.stdout).expect("JSON");
    assert_eq!(out.status.code(), Some(0), "{value}");
    assert_eq!(value["ref"], "panel:timeline#3");
    let (code, value, _) = ctl(&["--data-root", &root_arg(&root), "--pid", "1", "snapshot"]);
    assert_eq!(code, 3, "{value}");
    assert_eq!(value["error"]["kind"], "NoInstance");
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

/// What the removal fake was told and where its dialog is.
#[derive(Default)]
struct RemovalFake {
    /// Whether the dialog warns of the loss of keys after `Confirm`.
    key_loss: bool,
    /// Each action dispatched, with its arguments.
    done: Vec<(String, Value)>,
    /// The dialog's stage, while it is open.
    stage: Option<&'static str>,
    removed: bool,
}

/// The canned snapshot with an account manager focused, holding the
/// removal fake's dialog, and `acct:1` removed once the fake removed it.
fn removal_snapshot(fake: &RemovalFake) -> Snapshot {
    let mut snap = snapshot(false, false);
    let manager = PanelSnapshot {
        id: 5,
        view: "account_manager".to_owned(),
        label: "Accounts".to_owned(),
        preview: false,
        unread: false,
        mentions: 0,
        model: Some(PanelModel::AccountManager {
            selected: Some("acct:1".to_owned()),
            rename: None,
            removal: fake.stage.map(|stage| RemovalSnapshot {
                account: "acct:1".to_owned(),
                kind: "remove".to_owned(),
                stage: stage.to_owned(),
                step: None,
            }),
            add: None,
            connection: None,
            devices: None,
            deed: None,
            exits: None,
            exit: false,
            reconnecting: false,
            left_stopped: false,
            circuit: None,
        }),
    };
    snap.regions[0].tree = Some(NodeSnapshot::TabGroup {
        id: "2.0".to_owned(),
        panels: vec![manager],
        active: 0,
        collapsed: false,
    });
    snap.focus_panel = 5;
    if fake.removed {
        "removed".clone_into(&mut snap.accounts[0].state);
    }
    snap
}

/// A fake app whose account manager removes `acct:1` as the app's
/// dialog does: `Confirm` removes it, or, with `key_loss`, shows the
/// warning first, and `ConfirmKeyLoss` then removes it.
fn removal_app(
    root: &Path,
    key_loss: bool,
) -> (u64, std::sync::Arc<std::sync::Mutex<RemovalFake>>) {
    let fake = std::sync::Arc::new(std::sync::Mutex::new(RemovalFake {
        key_loss,
        ..RemovalFake::default()
    }));
    let state = std::sync::Arc::clone(&fake);
    let started_at = fake_app_answering(
        root,
        std::sync::Arc::new(move |request| {
            let mut fake = state.lock().unwrap();
            match request {
                Request::Snapshot { .. } => Response::Snapshot(Box::new(removal_snapshot(&fake))),
                Request::Do { action, args, .. } => {
                    fake.done.push((action.clone(), args.clone()));
                    match action.as_str() {
                        "account_manager::RemoveAccount" => fake.stage = Some("confirm"),
                        "account_removal::Confirm" if fake.key_loss => {
                            fake.stage = Some("key_loss");
                        }
                        "account_removal::Confirm" | "account_removal::ConfirmKeyLoss" => {
                            fake.stage = None;
                            fake.removed = true;
                        }
                        _ => {}
                    }
                    Response::Dispatched {
                        revision_changed: true,
                    }
                }
                other => answer(other, false),
            }
        }),
    );
    (started_at, fake)
}

/// `fixture remove` removes one account through the account manager's own
/// actions, in a user's order, goes on past the key-loss warning when the
/// dialog shows it, and answers once the snapshot says `removed`; an
/// account that is already removed, or a reference that is not one, is a
/// usage error.
#[test]
fn fixture_remove_drives_the_dialog_until_the_account_is_removed() {
    for key_loss in [false, true] {
        let root = temp_root("remove");
        let (started_at, fake) = removal_app(&root, key_loss);
        let r = root_arg(&root);
        let (code, value, _) = ctl(&["--data-root", &r, "fixture", "remove", "acct:1"]);
        assert_eq!(code, 0, "{value}");
        assert_eq!(value["account"], "acct:1");
        assert_eq!(value["removed"], true);
        assert_eq!(value["key_loss_confirmed"], key_loss);
        let done: Vec<(String, Value)> = fake.lock().unwrap().done.clone();
        let mut expected = vec![
            ("workspace::OpenAccountManager".to_owned(), Value::Null),
            (
                "account_manager::Select".to_owned(),
                json!({ "account": 1 }),
            ),
            ("account_manager::RemoveAccount".to_owned(), Value::Null),
            ("account_removal::Confirm".to_owned(), Value::Null),
        ];
        if key_loss {
            expected.push(("account_removal::ConfirmKeyLoss".to_owned(), Value::Null));
        }
        assert_eq!(done, expected);

        let (code, value, _) = ctl(&["--data-root", &r, "fixture", "remove", "1"]);
        assert_eq!(code, 2, "{value}");
        assert_eq!(value["error"]["kind"], "Usage");
        let (code, value, _) = ctl(&["--data-root", &r, "fixture", "remove", "acct:x"]);
        assert_eq!(code, 2, "{value}");
        let _gone = std::fs::remove_file(recording(&root, started_at));
        let _gone = std::fs::remove_dir_all(&root);
    }
}

/// The fake's account `n` (from 1) in `state`.
fn login_account(n: usize, state: &str) -> AccountSnapshot {
    AccountSnapshot {
        reference: format!("acct:{n}"),
        id: format!("acct-00000000-0000-4000-8000-{n:012}"),
        label: format!("Account {n}"),
        state: state.to_owned(),
        rooms: 0,
        recovery: None,
        marks: Vec::new(),
    }
}

/// A fake app whose account manager adds one syncing account for each
/// `account_manager::AddPassword`; it holds each account's state.
fn login_app(root: &Path) -> (u64, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    login_app_restoring(root, 0, 0)
}

/// As [`login_app`], starting as an app does whose window lists `restored`
/// syncing accounts of its registry: for its first `busy_for` answers to
/// `idle` it reports itself busy and lists none, then it lists them.
fn login_app_restoring(
    root: &Path,
    restored: usize,
    busy_for: usize,
) -> (u64, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let accounts = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let state = std::sync::Arc::clone(&accounts);
    let idles = std::sync::Arc::new(AtomicU64::new(0));
    let started_at = fake_app_answering(
        root,
        std::sync::Arc::new(move |request| {
            let mut accounts = state.lock().unwrap();
            match request {
                Request::Idle => {
                    let seen = idles.fetch_add(1, Ordering::Relaxed);
                    let listing = seen < u64::try_from(busy_for).unwrap_or(u64::MAX);
                    if !listing && accounts.len() < restored {
                        accounts.resize(restored, "syncing".to_owned());
                    }
                    Response::Idle {
                        busy: usize::from(listing),
                        revision: 7,
                        data_revision: 9,
                    }
                }
                Request::Snapshot { .. } => {
                    let mut snap = snapshot(false, false);
                    snap.accounts = accounts
                        .iter()
                        .enumerate()
                        .map(|(i, state)| login_account(i + 1, state))
                        .collect();
                    Response::Snapshot(Box::new(snap))
                }
                Request::Do { action, .. } if action == "account_manager::AddPassword" => {
                    accounts.push("syncing".to_owned());
                    Response::Dispatched {
                        revision_changed: true,
                    }
                }
                other => answer(other, false),
            }
        }),
    );
    (started_at, accounts)
}

/// A second `fixture login` of the same user in one root finds the
/// account the first made, by the `acct-id` it recorded, and adds none; a
/// user it never logged in is logged in.
#[test]
fn a_second_fixture_login_of_the_same_user_finds_its_account() {
    let root = temp_root("login");
    let (started_at, accounts) = login_app(&root);
    let fixture = root.join("fixture.json");
    std::fs::write(
        &fixture,
        json!({
            "run_id": "r1",
            "scenario": "empty",
            "homeserver": "http://127.0.0.1:9",
            "registration_token": "synthetic",
            "users": {
                "kyubi-a": {
                    "localpart": "kyubi-a-r1",
                    "user_id": "@kyubi-a-r1:localhost",
                    "password": "synthetic",
                },
                "kyubi-b": {
                    "localpart": "kyubi-b-r1",
                    "user_id": "@kyubi-b-r1:localhost",
                    "password": "synthetic",
                },
            },
            "rooms": {},
        })
        .to_string(),
    )
    .expect("the fixture file should be writable");
    let r = root_arg(&root);
    let f = fixture.display().to_string();
    let login = |role: &str| {
        ctl(&[
            "--data-root",
            &r,
            "--fixture-file",
            &f,
            "fixture",
            "login",
            role,
            "--timeout",
            "5s",
        ])
    };
    let (code, value, _) = login("kyubi-a");
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["account"], "acct:1");
    assert!(value.get("existing").is_none(), "{value}");
    let (code, value, _) = login("kyubi-a");
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["account"], "acct:1");
    assert_eq!(value["existing"], true);
    assert_eq!(accounts.lock().unwrap().len(), 1, "no second account");
    let (code, value, _) = login("kyubi-b");
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["account"], "acct:2");
    assert_eq!(accounts.lock().unwrap().len(), 2);
    // Removed in this session, the account is not found again.
    "removed".clone_into(&mut accounts.lock().unwrap()[0]);
    let (code, value, _) = login("kyubi-a");
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["account"], "acct:3");
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}

/// A relaunched app lists its restored accounts only after its window
/// opened: `fixture login` waits until the app is idle before it looks, so
/// it finds the recorded account rather than adding a second.
#[test]
fn fixture_login_waits_for_the_restored_accounts_before_it_looks() {
    let root = temp_root("relaunch");
    let (started_at, accounts) = login_app_restoring(&root, 1, 3);
    let fixture = root.join("fixture.json");
    std::fs::write(
        &fixture,
        json!({
            "run_id": "r1",
            "scenario": "empty",
            "homeserver": "http://127.0.0.1:9",
            "registration_token": "synthetic",
            "users": {
                "kyubi-a": {
                    "localpart": "kyubi-a-r1",
                    "user_id": "@kyubi-a-r1:localhost",
                    "password": "synthetic",
                },
            },
            "rooms": {},
        })
        .to_string(),
    )
    .expect("the fixture file should be writable");
    // The record an earlier session's login left.
    std::fs::write(
        root.join("fixture-logins.json"),
        json!({ "kyubi-a-r1": "acct-00000000-0000-4000-8000-000000000001" }).to_string(),
    )
    .expect("the record should be writable");
    let r = root_arg(&root);
    let f = fixture.display().to_string();
    let (code, value, _) = ctl(&[
        "--data-root",
        &r,
        "--fixture-file",
        &f,
        "fixture",
        "login",
        "kyubi-a",
        "--timeout",
        "5s",
    ]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["account"], "acct:1");
    assert_eq!(value["existing"], true);
    assert_eq!(accounts.lock().unwrap().len(), 1, "no second account");
    let _gone = std::fs::remove_file(recording(&root, started_at));
    let _gone = std::fs::remove_dir_all(&root);
}
