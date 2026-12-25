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
    /// replied-to message it fetched (D690).
    QuotedRead,
    /// The one upload of an attachment, under its `AttachmentPermit`
    /// (verification.md section 17, AT-7).
    AttachmentUpload,
    /// A dev-only probe of the transport that uploads bytes it made itself.
    DevUpload,
    /// The one hand-over of a link to the operating system's browser, on
    /// the core's `Confirm` (inventory row 9).
    LinkOpener,
    /// The one reader of the OS time zone: the display formatter of a
    /// timeline row's accessible label, which never leaves the machine.
    OsTimeZone,
    /// The one call of `Room::leave`, under a `LeavePermit` that says the
    /// room names no predecessor (D281, inventory row 51).
    RoomLeave,
    /// A scripted peer's call of it, on the test homeserver.
    DevLeave,
    /// Decodes or parses a file (D841, D850): the decoding process's own
    /// code, a file the user sends, one kyubi wrote itself, or a test's.
    Decoding,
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
        "crates/kyubi-matrix/src/account/attachments.rs",
        "upload",
        Class::AttachmentUpload,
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
        "crates/kyubi-ui/src/workspace/labels.rs",
        "system_zone",
        Class::OsTimeZone,
    ),
    (
        "crates/kyubi-matrix/src/account/membership.rs",
        "leave",
        Class::RoomLeave,
    ),
    ("crates/kyubi-e2e-peer/src/lib.rs", "leave", Class::DevLeave),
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
    ("crates/kyubi-media/src/item.rs", "new", Class::Decoding),
    (
        "crates/kyubi-media/src/process.rs",
        "animated",
        Class::Decoding,
    ),
    (
        "crates/kyubi-media/src/process.rs",
        "re_encode",
        Class::Decoding,
    ),
    ("crates/kyubi-media/src/sized.rs", "png", Class::Decoding),
    (
        "crates/kyubi-media/tests/it/main.rs",
        "unknown",
        Class::Decoding,
    ),
    ("crates/kyubi-decoder/src/lib.rs", "decode", Class::Decoding),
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
];

/// Text that builds a client or opens an outgoing socket, and the only
/// files it may appear in.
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
    ("to_socket_addrs", &[]),
];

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
            if name != "target" {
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
        if path == "crates/kyubi-e2e/tests/inventory.rs" {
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
