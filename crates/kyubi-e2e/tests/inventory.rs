// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The egress inventory checked against the code (D16; milestone M4).
//!
//! Clippy's `disallowed-methods` and `disallowed-types` refuse every client
//! constructor and raw socket outside a function that carries
//! `#[expect(clippy::disallowed_..)]`; this test checks the other half,
//! that those exceptions are exactly the sanctioned sites of
//! [docs/implementation/rust.md](../../../docs/implementation/rust.md#sanctioned-sites),
//! and that the egress inventory's code paths exist:
//!
//! - every `disallowed_methods` or `disallowed_types` exception in either
//!   workspace is on the list below, with its reason class, and an
//!   exception that is not fails the test;
//! - client constructors (`reqwest::Client::builder`, `Client::builder()`)
//!   and raw outgoing sockets (`TcpStream::connect`) appear only in the
//!   sanctioned files;
//! - every row of the table "Rows with a code path" in
//!   privacy-and-security.md names functions that exist, and the two
//!   shipping client constructors are named by a row.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The repository root.
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Why an exception exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    /// A shipping client constructor (architecture boundary 3).
    ShippingConstructor,
    /// Dev-only test support that connects to loopback only.
    DevNetwork,
    /// A blocking wait in a process or test with no executor, or on a
    /// blocking thread of the runtime; not network.
    BlockingSleep,
    /// A candidate's call of `Room::decrypt_event` for another account,
    /// under a `KeyPoolPermit` (D46).
    PooledDecryption,
    /// The requesting account's call of `Room::decrypt_event` in its own
    /// client, under an `OwnReadPermit` (KS-45, D114).
    OwnRead,
    /// An account's call of `Room::decrypt_event` in its own client, for a
    /// replied-to message it fetched (D690), for the type of an event that
    /// its search for messages to delete read (D467), or for the index of
    /// its own messages (D893).
    QuotedRead,
    /// The same of a room's encrypted state (D1090).
    StateRead,
    /// The one place that has the SDK send a room's state (D1092).
    StateSend,
    /// A state event that a scripted peer sends, or that a test has the SDK
    /// send.
    DevState,
    /// A test's look at whether an invented account got a message's key.
    DevRead,
    /// The one upload of an attachment, under its `AttachmentPermit`
    /// (verification.md section 17, AT-7).
    AttachmentUpload,
    /// The one upload of a picture the account is shown with, which asks
    /// the core for its `AttachmentPermit` itself (D469).
    OwnPictureUpload,
    /// A dev-only probe of the transport that uploads bytes it made itself.
    DevUpload,
    /// The one upload and to-device message of a bundle of room keys, under a
    /// `SharePermit` or an `AheadPermit` that names the room and the person
    /// (D1100, D1104, inventory rows 87 and 89).
    HistoryShare,
    /// The one hand-over of a link to the operating system's browser, on
    /// the core's `Confirm` (inventory row 9).
    LinkOpener,
    /// Decodes the icon of a browser installed on this computer (D841).
    InstalledIcon,
    /// A folder Kyubi made, shown in the file manager: no address, no
    /// browser (rust.md, `open_with_system`).
    OwnFolder,
    /// The one reader of the OS time zone: the display formatter of a
    /// timeline row's accessible label, which never leaves the machine.
    OsTimeZone,
    /// The one call of `Room::leave`, under a `LeavePermit` that says the
    /// room names no predecessor (D281, inventory row 51).
    RoomLeave,
    /// A scripted peer's call of it, on the test homeserver.
    DevLeave,
    /// The one call of `Client::knock`, under a `KnockPermit` that names the
    /// room and the reason (D740, inventory row 63).
    RoomKnock,
    /// A scripted peer's call of it, on the test homeserver.
    DevKnock,
    /// Decodes or parses a file (D841, D850): the decoding process's own
    /// code, a file the user sends, one kyubi wrote itself, or a test's.
    Decoding,
    /// The one request made with the account's own HTTP client past the SDK,
    /// for a file that plays while it is fetched (D851, inventory row 3).
    StreamedFile,
    /// The sockets a confined process tries to open, none of which it can
    /// (D850).
    TriedConfined,
}

/// Every exception site: file, the item that follows the attribute (or
/// `crate` for a crate-level one), and its class. Adding a site means
/// adding it here and to rust.md's Sanctioned sites in the same change.
const SANCTIONED: &[(&str, &str, Class)] = &[
    (
        "crates/kyubi-net/src/lib.rs",
        "crate",
        Class::ShippingConstructor,
    ),
    (
        "crates/kyubi-net/src/lib.rs",
        "make_http_client",
        Class::ShippingConstructor,
    ),
    (
        "crates/kyubi-net/src/lib.rs",
        "cleartext_http2",
        Class::DevNetwork,
    ),
    (
        "crates/kyubi-matrix/src/account.rs",
        "build_client_telling",
        Class::ShippingConstructor,
    ),
    (
        "crates/kyubi-matrix/src/key_pool.rs",
        "decrypt_for",
        Class::PooledDecryption,
    ),
    (
        "crates/kyubi-matrix/src/key_pool.rs",
        "read_own",
        Class::OwnRead,
    ),
    (
        "crates/kyubi-matrix/src/key_pool.rs",
        "read_quoted",
        Class::QuotedRead,
    ),
    (
        "crates/kyubi-matrix/src/key_pool.rs",
        "read_own_state",
        Class::StateRead,
    ),
    (
        "crates/kyubi-matrix/src/account/state_writes.rs",
        "send",
        Class::StateSend,
    ),
    (
        "crates/kyubi-e2e-peer/src/lib.rs",
        "set_room_display_name",
        Class::DevState,
    ),
    (
        "crates/kyubi-e2e-peer/src/lib.rs",
        "add_to_space",
        Class::DevState,
    ),
    ("crates/kyubi-e2e-peer/src/lib.rs", "pin", Class::DevState),
    (
        "crates/kyubi-matrix/tests/pins.rs",
        "pin_every_list",
        Class::DevState,
    ),
    (
        "crates/kyubi-matrix/tests/pins.rs",
        "unpin_every_list",
        Class::DevState,
    ),
    (
        "crates/kyubi-matrix/src/key_pool.rs",
        "read_type",
        Class::QuotedRead,
    ),
    (
        "crates/kyubi-matrix/src/key_pool.rs",
        "read_indexed",
        Class::QuotedRead,
    ),
    (
        "crates/kyubi-matrix/tests/device_block.rs",
        "reads",
        Class::DevRead,
    ),
    (
        "crates/kyubi-matrix/src/account/attachments.rs",
        "upload",
        Class::AttachmentUpload,
    ),
    (
        "crates/kyubi-matrix/src/account/history_share.rs",
        "send_key",
        Class::HistoryShare,
    ),
    (
        "crates/kyubi-matrix/src/account/history_share.rs",
        "upload",
        Class::HistoryShare,
    ),
    (
        "crates/kyubi-matrix/src/account/history_share_tests.rs",
        "reads",
        Class::DevRead,
    ),
    (
        "crates/kyubi-matrix/src/account/attachments.rs",
        "upload_own",
        Class::OwnPictureUpload,
    ),
    (
        "crates/kyubi-e2e/src/bin/kyubi-leak-probe.rs",
        "account",
        Class::DevUpload,
    ),
    (
        "crates/kyubi-e2e/tests/wire.rs",
        "login_requests_match_a_plain_sdk_client_and_the_golden_headers",
        Class::DevUpload,
    ),
    (
        "crates/kyubi-e2e-peer/src/lib.rs",
        "build_client",
        Class::DevNetwork,
    ),
    (
        "crates/kyubi-e2e-peer/src/leak.rs",
        "connect",
        Class::DevNetwork,
    ),
    (
        "crates/kyubi-e2e-peer/src/relay.rs",
        "connect",
        Class::DevNetwork,
    ),
    (
        "crates/kyubi-net/tests/loopback.rs",
        "open",
        Class::DevNetwork,
    ),
    (
        "crates/kyubi-matrix/tests/adding.rs",
        "visit",
        Class::DevNetwork,
    ),
    (
        "crates/kyubi-matrix/tests/require_tor.rs",
        "relayed",
        Class::DevNetwork,
    ),
    (
        "crates/kyubi-ctl/src/main.rs",
        "sleep",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-e2e/tests/gui.rs",
        "pause",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-matrix/src/account/removal.rs",
        "sleep",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-matrix/src/storage/account_settings.rs",
        "lock",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-ui/src/workspace/link_opener.rs",
        "open_in_browser",
        Class::LinkOpener,
    ),
    (
        "crates/kyubi-ui/src/workspace/link_opener.rs",
        "hand_over",
        Class::LinkOpener,
    ),
    (
        "crates/kyubi-ui/src/workspace/link_browsers.rs",
        // Attributes inside `pixels` and `tiff`.
        "crate",
        Class::InstalledIcon,
    ),
    (
        "crates/kyubi-ui/src/workspace/commands.rs",
        "show_folder",
        Class::OwnFolder,
    ),
    (
        "crates/kyubi-ui/src/workspace/labels.rs",
        "system_zone",
        Class::OsTimeZone,
    ),
    (
        "crates/kyubi-matrix/src/account/membership.rs",
        "leave",
        Class::RoomLeave,
    ),
    (
        "crates/kyubi-platform/src/session/windows.rs",
        "sleep_waits_for_the_hold",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-decoder/tests/it/client.rs",
        "pause",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-player/src/bin/hostile.rs",
        "crate",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-player/tests/it/hostile_play.rs",
        "sleep",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-player/tests/it/playback.rs",
        "sleep",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-sound/examples/tone.rs",
        "main",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-sound/src/pulse.rs",
        "open",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-matrix/src/account/streams.rs",
        "asked",
        Class::StreamedFile,
    ),
    ("crates/kyubi-e2e-peer/src/lib.rs", "leave", Class::DevLeave),
    (
        "crates/kyubi-matrix/src/account/knocking.rs",
        "send",
        Class::RoomKnock,
    ),
    ("crates/kyubi-e2e-peer/src/lib.rs", "knock", Class::DevKnock),
    (
        "crates/kyubi-media/src/decode.rs",
        "prepare_within",
        Class::Decoding,
    ),
    (
        "crates/kyubi-media/src/decode.rs",
        "dimensions",
        Class::Decoding,
    ),
    (
        "crates/kyubi-media/src/decode.rs",
        "png_header",
        Class::Decoding,
    ),
    (
        "crates/kyubi-media/src/avatar.rs",
        "the_shorter_side_is_the_one_asked_for",
        Class::Decoding,
    ),
    (
        "crates/kyubi-media/src/animation.rs",
        "open",
        Class::Decoding,
    ),
    (
        "crates/kyubi-media/src/animation.rs",
        "reel",
        Class::Decoding,
    ),
    ("crates/kyubi-media/src/item.rs", "with", Class::Decoding),
    (
        "crates/kyubi-media/src/process.rs",
        "animated",
        Class::Decoding,
    ),
    (
        "crates/kyubi-media/src/process.rs",
        "prepared",
        Class::Decoding,
    ),
    ("crates/kyubi-media/src/sized.rs", "png", Class::Decoding),
    (
        "crates/kyubi-media/tests/it/main.rs",
        "unknown",
        Class::Decoding,
    ),
    ("crates/kyubi-decoder/src/lib.rs", "decode", Class::Decoding),
    ("crates/kyubi-decoder/src/lib.rs", "film", Class::Decoding),
    (
        "crates/kyubi-decoder/src/lib.rs",
        "clean_font",
        Class::Decoding,
    ),
    (
        "crates/kyubi-fonts/tests/it/main.rs",
        "crate",
        Class::Decoding,
    ),
    (
        "crates/kyubi-decoder/src/drawing.rs",
        "drawing",
        Class::Decoding,
    ),
    (
        "crates/kyubi-decoder/src/drawing.rs",
        "colour",
        Class::Decoding,
    ),
    (
        "crates/kyubi-decoder/src/main.rs",
        "answer",
        Class::Decoding,
    ),
    (
        "crates/kyubi-decoder/src/client.rs",
        "picture_here",
        Class::Decoding,
    ),
    (
        "crates/kyubi-decoder/src/client.rs",
        "drawing_here",
        Class::Decoding,
    ),
    (
        "crates/kyubi-decoder/tests/it/drawings.rs",
        "draw",
        Class::Decoding,
    ),
    (
        "crates/kyubi-decoder/tests/it/own_svg.rs",
        "draw",
        Class::Decoding,
    ),
    (
        "crates/kyubi-decoder/tests/it/theme.rs",
        "draw",
        Class::Decoding,
    ),
    (
        "crates/kyubi-decoder/tests/it/theme.rs",
        "draw_large",
        Class::Decoding,
    ),
    (
        "crates/kyubi-decoder/tests/it/pictures.rs",
        "decode",
        Class::Decoding,
    ),
    (
        "crates/kyubi-matrix/src/account/attachments.rs",
        "picture",
        Class::Decoding,
    ),
    (
        "crates/kyubi-matrix/src/account/file_facts.rs",
        "read",
        Class::Decoding,
    ),
    (
        "crates/kyubi-matrix/tests/attachments.rs",
        "a_picture_goes_out_re_encoded_with_its_own_size",
        Class::Decoding,
    ),
    (
        "crates/kyubi-matrix/tests/attachments.rs",
        "photo",
        Class::Decoding,
    ),
    (
        "crates/kyubi-matrix/tests/media_on_disk.rs",
        "rgba",
        Class::Decoding,
    ),
    (
        "crates/kyubi-ui/src/workspace/avatars.rs",
        "loaded",
        Class::Decoding,
    ),
    (
        "crates/kyubi-ui/src/workspace/pasted.rs",
        "a_screenshot_is_opaque_and_a_broken_one_refused",
        Class::Decoding,
    ),
    (
        "crates/kyubi-platform/src/confined.rs",
        "reach",
        Class::TriedConfined,
    ),
    (
        "crates/kyubi-decoder/src/bin/hostile.rs",
        "crate",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-decoder/tests/it/confinement.rs",
        "ends",
        Class::BlockingSleep,
    ),
    (
        "crates/kyubi-automation/src/lib.rs",
        "stall_on_purpose",
        Class::BlockingSleep,
    ),
];

/// Text that builds a client, opens an outgoing socket or names an endpoint
/// that needs the core's word first, and the only files it may appear in.
const CONSTRUCTORS: &[(&str, &[&str])] = &[
    ("reqwest::Client::builder", &["crates/kyubi-net/src/lib.rs"]),
    ("reqwest::Client::new", &[]),
    ("ClientBuilder::new", &[]),
    ("reqwest::get(", &[]),
    (
        "Client::builder()",
        &[
            "crates/kyubi-net/src/lib.rs",
            "crates/kyubi-matrix/src/account.rs",
            "crates/kyubi-e2e-peer/src/lib.rs",
            // `arti_client::TorClient::builder()`: the helper's one Tor
            // client, not an HTTP client (D5; rust.md, Sanctioned sites).
            "tor/kyubi-tor/src/tor.rs",
        ],
    ),
    (
        "TcpStream::connect",
        &[
            "crates/kyubi-e2e-peer/src/leak.rs",
            "crates/kyubi-e2e-peer/src/relay.rs",
            "crates/kyubi-matrix/tests/adding.rs",
            "crates/kyubi-matrix/tests/require_tor.rs",
            "crates/kyubi-net/tests/loopback.rs",
            // What a confined process tries and must fail at (D850).
            "crates/kyubi-platform/src/confined.rs",
        ],
    ),
    ("UdpSocket", &["crates/kyubi-platform/src/confined.rs"]),
    ("TcpSocket", &[]),
    ("lookup_host", &[]),
    // Sends a room's state in the clear, which only the place that asks the
    // core first may do (D1092).
    (
        "send_state_event::v3",
        &["crates/kyubi-matrix/src/account/state_writes.rs"],
    ),
    ("send_delayed_event", &[]),
    ("to_socket_addrs", &[]),
];

/// The tests' mock server, a copy of a published crate that opens sockets and
/// builds clients in its examples (D337). No program that ships holds it, see
/// [`the_mock_server_is_for_tests_alone`].
const MOCK_SERVER: &str = "crates/wiremock/";

/// The copy of matrix-sdk-base, matrix-sdk's own code as published but for one
/// line (D1095). It is a dependency like the rest of matrix-sdk, which these
/// tests don't read either.
const SDK_COPY: &str = "crates/matrix-sdk-base/";

/// Text that makes, writes or names a file, wherever the standard library
/// or a crate of ours offers it.
const WRITES: &[&str] = &[
    "File::create",
    "File::options",
    "OpenOptions::new",
    "fs::write(",
    "fs::copy(",
    "fs::hard_link(",
    "tokio::fs",
    "temp_dir(",
    "tempfile",
    "CreateFileW",
    "memfd_create",
    "get_media_file",
    "save_with_format(",
    "save_buffer",
];

/// Every file outside the tests that holds one of [`WRITES`], with what it
/// writes. Nothing of received media is among it but what the user saves
/// (D637). A new writer goes on this list and into rust.md's Files
/// kyubi writes, where a reviewer sees it.
const WRITERS: &[(&str, &str)] = &[
    (
        "crates/kyubi/src/data_move.rs",
        "copies the data directory as it is, encrypted files and all (D792)",
    ),
    (
        "crates/kyubi/src/links/linux.rs",
        "the desktop's entry for links and the user's list, without a link in them",
    ),
    (
        "crates/kyubi-automation/src/lib.rs",
        "a development build's automation socket and the file that names it",
    ),
    ("crates/kyubi-ctl/src/main.rs", "development tool"),
    ("crates/kyubi-ctl/src/peer.rs", "development tool"),
    ("crates/kyubi-ctl/src/session.rs", "development tool"),
    ("crates/kyubi-e2e-peer/src/fixture.rs", "development tool"),
    ("crates/kyubi-e2e-peer/src/lib.rs", "development tool"),
    (
        "crates/kyubi-matrix/src/account/message_index/table.rs",
        "a file of one word at most that says rooms are read into the message index again",
    ),
    (
        "crates/kyubi-matrix/src/storage/account_settings.rs",
        "the locks beside sealed settings, which stay empty",
    ),
    (
        "crates/kyubi-matrix/src/storage/key_file.rs",
        "the lock beside the key file, which stays empty",
    ),
    (
        "crates/kyubi-matrix/src/storage/key_move.rs",
        "an empty file that says keys are still to be deleted",
    ),
    (
        "crates/kyubi-matrix/src/storage/log_stream.rs",
        "the log, encrypted; as plain lines in a development build alone",
    ),
    (
        "crates/kyubi-matrix/src/storage/sealed.rs",
        "sealed files: the registry, sessions, keys and window layouts",
    ),
    (
        "crates/kyubi-platform/src/confined.rs",
        "an empty file the decoding process tries to make, which must fail",
    ),
    (
        "crates/kyubi-platform/src/instance.rs",
        "the empty file whose lock the running kyubi holds",
    ),
    (
        "crates/kyubi-platform/src/received.rs",
        "a received file the user saves, and its mark",
    ),
    (
        "crates/kyubi-platform/src/windows.rs",
        "the null device, as a child's output",
    ),
    (
        "crates/kyubi-settings/src/profiles.rs",
        "the copy of a renamed profile's settings folder",
    ),
    (
        "crates/kyubi-settings/src/edit_dir.rs",
        "sealed settings the user edits as text, until they are done (D622)",
    ),
    (
        "crates/kyubi-settings/src/schema.rs",
        "the settings' schemas",
    ),
    ("crates/kyubi-settings/src/write.rs", "the settings files"),
    (
        "crates/kyubi-sqlite/src/sealing.rs",
        "a database's encrypted copy while it is moved, and its locks",
    ),
];

/// What takes received bytes to the disk, and the one file that may call it:
/// there the core is asked for a permit first (D841).
const UNDER_PERMIT: &[(&str, &str)] = &[
    (
        "write_received(",
        "crates/kyubi-matrix/src/account/downloads.rs",
    ),
    (
        "add_media_content(",
        "crates/kyubi-matrix/src/account/received.rs",
    ),
    // Reading one is in one place too, since the store compares no hash.
    (
        ".get_media_content(request)",
        "crates/kyubi-matrix/src/account/received.rs",
    ),
    (
        // With the account's store key, which encrypts each file.
        ".key(Some(spec.store_key.as_bytes()));",
        "crates/kyubi-matrix/src/account.rs",
    ),
    ("SqliteStoreConfig::", "crates/kyubi-matrix/src/account.rs"),
    // The store of what is fetched, opened with that key (D890: the stores are
    // opened one by one, so that the message index stands before its own).
    (
        "SqliteMediaStore::open_with_config(&cached)",
        "crates/kyubi-matrix/src/account.rs",
    ),
    ("SqliteMediaStore::", "crates/kyubi-matrix/src/account.rs"),
    (".sqlite_store", NOWHERE),
];

/// No file: what nothing calls.
const NOWHERE: &str = "";

/// How `kyubi-matrix` may fetch by the SDK's media calls: `false` keeps the
/// SDK from putting the file into the store itself, unasked.
const FETCH: &str = "media.get_media_content(&request,false)";

/// `text` without the modules that hold tests alone, and without comments.
fn shipping_code(text: &str) -> String {
    let mut lines = text.lines().peekable();
    let mut shipping = Vec::new();
    while let Some(line) = lines.next() {
        if line == "#[cfg(test)]" || line.starts_with("#[cfg(all(test,") {
            while lines.next_if(|line| line.starts_with("#[")).is_some() {}
            // A module written here ends at the brace in the first column.
            if lines
                .next()
                .is_some_and(|line| line.contains("mod ") && line.ends_with('{'))
            {
                let _tests = lines.by_ref().find(|line| *line == "}");
            }
        } else if !line.trim_start().starts_with("//") {
            shipping.push(line);
        }
    }
    shipping.join("\n")
}

/// What follows a test module ships, and is looked at.
#[test]
fn code_after_a_test_module_ships() {
    let text = "a\n#[cfg(test)]\n#[path = \"x.rs\"]\nmod tests {\n    b\n}\nc\n\
                #[cfg(test)]\nmod more;\n// d\ne\n#[cfg(all(test, unix))]\nmod last {\nf\n}\ng";
    assert_eq!(shipping_code(text), "a\nc\ne\ng");
}

/// Whether `path` is compiled for tests alone.
fn is_for_tests(path: &str) -> bool {
    path.contains("/tests/")
        || path.contains("_tests/")
        || path.contains("/benches/")
        || path.ends_with("/tests.rs")
        || path.ends_with("_tests.rs")
        || path.ends_with("/build.rs")
}

/// Every `.rs` file of both workspaces, relative to the root with `/`.
/// The lint canary, which must break the rules, and build output are left
/// out.
fn sources() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for top in ["crates", "tor"] {
        walk(&Path::new(ROOT).join(top), &mut out);
    }
    out.sort();
    out
}

fn walk(dir: &Path, out: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "target" && !relative(&path).starts_with(SDK_COPY.trim_end_matches('/')) {
                walk(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(&path).expect("a readable source file");
            out.push((relative(&path), text));
        }
    }
}

fn relative(path: &Path) -> String {
    let root = PathBuf::from(ROOT)
        .canonicalize()
        .expect("the repository root");
    let full = path.canonicalize().expect("a source path");
    full.strip_prefix(&root)
        .expect("under the root")
        .to_string_lossy()
        .replace('\\', "/")
}

/// The item an attribute applies to: the name after the next `fn`, or
/// `sleep` when the next code line calls `thread::sleep`, or `crate` for an
/// inner attribute.
fn item_after(lines: &[&str], at: usize, inner: bool) -> String {
    if inner {
        return "crate".to_owned();
    }
    for line in lines.iter().skip(at + 1).take(12) {
        let line = line.trim();
        if line.contains("thread::sleep(") {
            return "sleep".to_owned();
        }
        if let Some(rest) = line.split("fn ").nth(1)
            && (line.starts_with("fn ")
                || line.starts_with("pub fn ")
                || line.starts_with("pub async fn ")
                || line.starts_with("async fn ")
                || line.starts_with("pub(crate) fn ")
                || line.starts_with("pub(super) fn ")
                || line.starts_with("pub(crate) async fn ")
                || line.starts_with("pub(super) async fn "))
        {
            return rest
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .next()
                .unwrap_or_default()
                .to_owned();
        }
    }
    "unknown".to_owned()
}

/// Every exception site in the sources.
fn exception_sites(files: &[(String, String)]) -> BTreeSet<(String, String)> {
    let mut sites = BTreeSet::new();
    for (path, text) in files {
        let lines: Vec<&str> = text.lines().collect();
        let mut attr_start: Option<(usize, bool)> = None;
        for (i, line) in lines.iter().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("#![expect(") || trimmed.starts_with("#![allow(") {
                attr_start = Some((i, true));
            } else if trimmed.starts_with("#[expect(") || trimmed.starts_with("#[allow(") {
                attr_start = Some((i, false));
            }
            if (line.contains("clippy::disallowed_methods")
                || line.contains("clippy::disallowed_types"))
                && let Some((_, inner)) = attr_start
            {
                // The attribute ends at the first line that closes it.
                let end = lines
                    .iter()
                    .enumerate()
                    .skip(i)
                    .find(|(_, l)| l.trim_end().ends_with(")]"))
                    .map_or(i, |(n, _)| n);
                sites.insert((path.clone(), item_after(&lines, end, inner)));
            }
        }
    }
    sites
}

/// Every exception to the disallowed-path lints is a sanctioned site, and
/// every sanctioned site still exists.
#[test]
fn every_lint_exception_is_a_sanctioned_site() {
    let files = sources();
    let found = exception_sites(&files);
    let listed: BTreeSet<(String, String)> = SANCTIONED
        .iter()
        .map(|(file, item, _)| ((*file).to_owned(), (*item).to_owned()))
        .collect();
    let unlisted: Vec<_> = found.difference(&listed).collect();
    assert!(
        unlisted.is_empty(),
        "exceptions to the disallowed-path lints that are not sanctioned sites: {unlisted:#?}"
    );
    let gone: Vec<_> = listed.difference(&found).collect();
    assert!(
        gone.is_empty(),
        "sanctioned sites that no longer exist: {gone:#?}"
    );
}

/// Client constructors and outgoing sockets appear only in their sanctioned
/// files; comments count too, so a commented-out constructor is noticed.
#[test]
fn constructors_appear_only_at_sanctioned_sites() {
    let files = sources();
    let mut stray = Vec::new();
    for (path, text) in &files {
        if path == "crates/kyubi-e2e/tests/inventory.rs" || path.starts_with(MOCK_SERVER) {
            continue;
        }
        for (token, allowed) in CONSTRUCTORS {
            if text.contains(token) && !allowed.contains(&path.as_str()) {
                stray.push(format!("{token} in {path}"));
            }
        }
    }
    assert!(
        stray.is_empty(),
        "client constructors or sockets outside the sanctioned sites: {stray:#?}"
    );
}

/// Who makes the two ends that steer a job, how often and what for (D1364).
/// The interface does it in the one file that lists the job in Tasks; an
/// account does for what it starts by itself, or for one room.
const STEERED: [(&str, usize, &str); 7] = [
    (
        "crates/kyubi-matrix/src/account/history.rs",
        1,
        "the fetching of old messages, which Tasks lists by its own row",
    ),
    (
        "crates/kyubi-matrix/src/account/history_share/ahead.rs",
        2,
        "keys shared ahead: the run is handed to Tasks, and one room's is short",
    ),
    (
        "crates/kyubi-matrix/src/account/mark_read.rs",
        1,
        "one room, which nothing pauses",
    ),
    (
        "crates/kyubi-matrix/src/account/pins.rs",
        1,
        "one change of one room's pins",
    ),
    (
        "crates/kyubi-matrix/src/account/resend_state.rs",
        2,
        "the checks of one room",
    ),
    (
        "crates/kyubi-matrix/src/account/room_admin.rs",
        1,
        "the Manage view's reading of one room",
    ),
    (
        "crates/kyubi-matrix/src/account/several_rooms.rs",
        1,
        "what a question about several rooms waits for",
    ),
];

/// What the interface runs without a line in Tasks, and why: `unlisted` of
/// `job.rs`, by which a feature could go past the list.
const UNLISTED: [(&str, usize, &str); 6] = [
    (
        "crates/kyubi-ui/src/workspace/deleting.rs",
        1,
        "the search for messages, whose question counts along and ends it",
    ),
    (
        "crates/kyubi-ui/src/workspace/own_member.rs",
        1,
        "the user's own name or picture in one room",
    ),
    (
        "crates/kyubi-ui/src/workspace/people_commands.rs",
        1,
        "who joined lately, read for the question, which ends with the command",
    ),
    (
        "crates/kyubi-ui/src/workspace/resend_state.rs",
        1,
        "one room's encrypted state, sent again in a few requests",
    ),
    (
        "crates/kyubi-ui/src/workspace/room_commands.rs",
        2,
        "what a command would change, for its question, and one room's change",
    ),
    (
        "crates/kyubi-ui/src/workspace/upgrade.rs",
        1,
        "what an upgrade of a room would mean, for its question",
    ),
];

/// Nothing else steers work of its own, past Tasks. With `Command::pace`,
/// which asks a job for its `Stop`, this is what notices a job that Tasks
/// does not run.
#[test]
fn only_tasks_steers_a_job() {
    let hint = "a job is run with `Workspace::run_job`, which lists it in Tasks; \
                see docs/implementation/rust.md, \"Slow work goes through Tasks\"";
    assert_eq!(calls_of("stopper()"), places(&STEERED), "{hint}");
    assert_eq!(calls_of("unlisted()"), places(&UNLISTED), "{hint}");
}

fn places(listed: &[(&str, usize, &str)]) -> Vec<(String, usize)> {
    listed
        .iter()
        .map(|(path, calls, _)| ((*path).to_owned(), *calls))
        .collect()
}

/// The files that ship and call `name`, with how often, but for the two that
/// define what steers a job.
fn calls_of(name: &str) -> Vec<(String, usize)> {
    sources()
        .into_iter()
        .filter(|(path, _)| {
            !is_for_tests(path)
                && path != "crates/kyubi-matrix/src/account/steer.rs"
                && path != "crates/kyubi-ui/src/workspace/tasks/job.rs"
        })
        .map(|(path, text)| (path, shipping_code(&text).matches(name).count()))
        .filter(|(_, calls)| *calls > 0)
        .collect()
}

/// The mock server, and matrix-sdk's feature that brings it, are named among
/// the dependencies of tests alone (D337).
#[test]
fn the_mock_server_is_for_tests_alone() {
    let root = Path::new(ROOT);
    let mut manifests = vec![root.join("Cargo.toml")];
    for entry in std::fs::read_dir(root.join("crates")).expect("the crates") {
        manifests.push(entry.expect("a crate").path().join("Cargo.toml"));
    }
    let mut for_tests = 0;
    for manifest in manifests.iter().filter(|m| m.is_file()) {
        let text = std::fs::read_to_string(manifest).expect("a readable manifest");
        let mut section = "";
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                section = line;
            } else if section.contains("dependencies")
                && (line.starts_with("wiremock") || line.contains("\"testing\""))
            {
                let path = relative(manifest);
                assert!(section.contains("dev-dependencies"), "{line} in {path}");
                for_tests += 1;
            }
        }
    }
    assert!(for_tests > 0, "the feature has another name now");
}

/// A place that writes a file is known by name, so that no picture, preview
/// or avatar comes to be on disk in the clear by a new one (D637).
#[test]
fn every_place_that_writes_a_file_is_listed() {
    let found: BTreeSet<String> = sources()
        .into_iter()
        .filter(|(path, _)| !is_for_tests(path))
        .filter(|(_, text)| {
            let code = shipping_code(text);
            WRITES.iter().any(|token| code.contains(token))
        })
        .map(|(path, _)| path)
        .collect();
    let listed: BTreeSet<String> = WRITERS.iter().map(|(path, _)| (*path).to_owned()).collect();
    let unlisted: Vec<_> = found.difference(&listed).collect();
    assert!(
        unlisted.is_empty(),
        "files that write files and are not listed: {unlisted:#?}"
    );
    let gone: Vec<_> = listed.difference(&found).collect();
    assert!(gone.is_empty(), "listed, and write nothing: {gone:#?}");
}

/// Received bytes reach the disk by two functions alone, each of which asks
/// the core for a permit first, and never by the SDK's own cache of what it
/// fetches (D841; RF-12 to RF-17).
#[test]
fn received_bytes_are_written_under_a_permit() {
    let mut stray = Vec::new();
    for (path, text) in sources() {
        // Where the one is written, and a peer that only tests start.
        let not_here = [
            "crates/kyubi-platform/src/received.rs",
            "crates/kyubi-e2e-peer/src/lib.rs",
        ];
        if is_for_tests(&path) || not_here.contains(&path.as_str()) {
            continue;
        }
        let code: String = shipping_code(&text).split_whitespace().collect();
        for (token, place) in UNDER_PERMIT {
            let calls = code.matches(token).count();
            let right = if path == *place {
                calls == 1
            } else {
                calls == 0
            };
            if !right {
                stray.push(format!("{token} {calls} times in {path}"));
            }
        }
        // Every other call that fetches media, whatever it is given.
        let others = code
            .replace(FETCH, "")
            .replace(".get_media_content(request)", "");
        for call in [
            "get_media_content(",
            "get_file(",
            "get_thumbnail(",
            "get_media_file(",
        ] {
            if path.starts_with("crates/kyubi-matrix/") && others.contains(call) {
                stray.push(format!("{call} in {path}, which the SDK may keep"));
            }
        }
        if path == "crates/kyubi-matrix/src/account/received.rs" {
            assert!(code.contains("file_permit(self.facts,asked)?"));
            assert!(code.contains("file_permit(body.facts,asked)"));
        }
    }
    assert!(stray.is_empty(), "written without a permit: {stray:#?}");
}

/// The request that leaves a room is written in one shipping file only,
/// which no lint can see (D281, inventory row 51).
#[test]
fn a_room_is_left_in_one_place() {
    let token = concat!("leave_room", "::v3");
    let sites: Vec<_> = sources()
        .into_iter()
        .filter(|(_, text)| text.contains(token))
        .map(|(path, _)| path)
        .collect();
    assert_eq!(sites, ["crates/kyubi-matrix/src/account/membership.rs"]);
}

/// The sanctioned sites in rust.md name every shipping constructor.
#[test]
fn rust_md_names_every_shipping_constructor() {
    let rust_md = std::fs::read_to_string(Path::new(ROOT).join("docs/implementation/rust.md"))
        .expect("rust.md");
    for (_, item, class) in SANCTIONED {
        if *class == Class::ShippingConstructor && *item != "crate" {
            assert!(
                rust_md.contains(item),
                "rust.md's Sanctioned sites names {item}"
            );
        }
    }
}

/// The table "Rows with a code path" of privacy-and-security.md: each row
/// names an inventory row and the functions that carry it out, written as
/// `crate::module::function`.
fn inventory_code_paths() -> Vec<(u32, Vec<String>)> {
    let doc = std::fs::read_to_string(Path::new(ROOT).join("docs/privacy-and-security.md"))
        .expect("privacy-and-security.md");
    let start = doc
        .find("### Rows with a code path")
        .expect("privacy-and-security.md has the section Rows with a code path");
    let mut rows = Vec::new();
    for line in doc.get(start..).unwrap_or_default().lines().skip(1) {
        if line.starts_with("### ") || line.starts_with("## ") {
            break;
        }
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        let Some(number) = cells.get(1).and_then(|c| c.parse::<u32>().ok()) else {
            continue;
        };
        let paths = cells.get(2).map_or_else(Vec::new, |cell| {
            cell.split('`')
                .skip(1)
                .step_by(2)
                .filter(|p| p.contains("::"))
                .map(str::to_owned)
                .collect()
        });
        rows.push((number, paths));
    }
    rows
}

/// Resolves `kyubi_matrix::account::actor::start` to
/// `crates/kyubi-matrix/src/account/actor.rs` and `start`.
fn resolve(path: &str) -> (PathBuf, String) {
    let parts: Vec<&str> = path.split("::").collect();
    let (krate, rest) = parts.split_first().expect("a crate");
    let (function, modules) = rest.split_last().expect("a function");
    let mut file = Path::new(ROOT)
        .join("crates")
        .join(krate.replace('_', "-"))
        .join("src");
    if modules.is_empty() {
        file.push("lib.rs");
    } else {
        for (i, module) in modules.iter().enumerate() {
            if i + 1 == modules.len() {
                file.push(format!("{module}.rs"));
            } else {
                file.push(module);
            }
        }
    }
    (file, (*function).to_owned())
}

/// Each inventory row with a code path names functions that exist, and the
/// shipping constructors are reached from a row.
#[test]
fn inventory_rows_name_code_that_exists() {
    let rows = inventory_code_paths();
    assert!(!rows.is_empty(), "the table has rows");
    let mut named = BTreeSet::new();
    for (row, paths) in &rows {
        assert!(!paths.is_empty(), "row {row} names a code path");
        for path in paths {
            let (file, function) = resolve(path);
            let text = std::fs::read_to_string(&file)
                .unwrap_or_else(|_| panic!("row {row}: {path} resolves to a readable file"));
            assert!(
                text.contains(&format!("fn {function}("))
                    || text.contains(&format!("fn {function}<")),
                "row {row}: {path} is a function in {}",
                file.display()
            );
            named.insert(function);
        }
    }
    for (_, item, class) in SANCTIONED {
        if *class == Class::ShippingConstructor && *item != "crate" {
            assert!(
                named.contains(*item),
                "an inventory row names the constructor {item}"
            );
        }
    }
}

/// The one attachment upload takes the core's `AttachmentPermit` by value,
/// with the send-as permit, and the processed item (verification.md section
/// 17, AT-7): clippy refuses every SDK upload and attachment method
/// elsewhere, and the test above holds the exceptions to the sanctioned
/// sites. It is given bytes, never a path: the SDK's `AttachmentSource`,
/// which can name one, appears nowhere.
#[test]
fn no_upload_path_lacks_the_attachment_permit() {
    let files = sources();
    let upload = files
        .iter()
        .find(|(path, _)| path == "crates/kyubi-matrix/src/account/attachments.rs")
        .map(|(_, text)| text)
        .expect("the attachment upload's file");
    let start = upload
        .find("async fn upload(")
        .expect("the upload function");
    let signature: String = upload
        .get(start..)
        .and_then(|rest| rest.split(") ->").next())
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for parameter in [
        "send: SendPermit,",
        "permit: AttachmentPermit,",
        "item: &Prepared,",
    ] {
        assert!(
            signature.contains(parameter),
            "the upload takes {parameter} {signature}"
        );
    }
    let uploads: Vec<_> = SANCTIONED
        .iter()
        .filter(|(_, _, class)| *class == Class::AttachmentUpload)
        .collect();
    assert_eq!(uploads.len(), 1, "one shipping upload site");
    let own = upload
        .split("async fn upload_own(")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("the upload of an own picture");
    let asked = own.find("attachment_permit(").expect("it asks the core");
    let sent = own.find(".upload(").expect("it uploads");
    assert!(asked < sent, "the permit comes before the upload");
    let mut stray = Vec::new();
    for (path, text) in &files {
        if path == "crates/kyubi-e2e/tests/inventory.rs" {
            continue;
        }
        if text.contains("AttachmentSource") {
            stray.push(path);
        }
    }
    assert!(
        stray.is_empty(),
        "attachment sources that may name a path: {stray:#?}"
    );
}
