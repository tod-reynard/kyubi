// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The start rules of a development build's data root: the independent
//! check [D77](../../../docs/architecture.md#decision-records) asks for of
//! the automation gate, the choice of the secret store and the state key's
//! action, asked in `main`'s order. Written by neither Verus role, without
//! the specification, for the bugs B64 and B65.
//!
//! The expected answers come from
//! [testing-and-automation.md](../../../docs/testing-and-automation.md#gating-dev-builds-only)
//! ("Runtime opt-in, harness only", "The data-root override", "The fixture
//! credential store", and "Harness homeservers and the `https` rule"):
//!
//! - the endpoint starts only with `--automation`, in a development build,
//!   under a data-root override, in a root with a harness file, when every
//!   account stored there is on that file's allowlist, and never with an
//!   empty allowlist;
//! - a homeserver is on the list by its scheme, host and port, as the
//!   network policy compares them;
//! - a registry in a root with a harness file, whose key is not in the
//!   fixture store, is neither read as empty nor moved, and the start is
//!   refused;
//! - the fixture store is used under an override with a harness file, in
//!   development builds alone; a release build ignores `KYUBI_DATA_ROOT`.
//!
//! No root here holds a `keys.enc` (D392), whose rules are others' to check.
//! No test reads or writes an entry of the OS keyring: roots on the disk are
//! run only where the core chose the fixture store. Every name is synthetic.

use std::path::{Path, PathBuf};

use kyubi_core::dirs::{BuildKind, RootSource, choose_root};
use kyubi_core::egress::NetworkPolicy as Policy;
use kyubi_core::network::{Environment, policy_check};
use kyubi_core::storage::{
    KeyStorage, SecretStore as Store, StateKeyAction, choose_secret_store, state_key_action,
};
use kyubi_matrix::account::url_parts;
use kyubi_matrix::storage::{AccountBook, AcctId, FileStore, NetworkPolicy, StateKey};

use super::{Dirs, fixture_store, harness_parts, open_accounts, read_harness, start_gate};

/// `SplitMix64`, so that every run draws the same inputs.
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn coin(&mut self) -> bool {
        self.next() & 1 == 1
    }

    fn of<T: Copy>(&mut self, from: &[T]) -> T {
        let len = u64::try_from(from.len()).expect("a short list");
        let at = usize::try_from(self.next() % len).expect("an index");
        *from.get(at).expect("a list that is not empty")
    }

    /// `text` with the case of each letter drawn.
    fn cased(&mut self, text: &str) -> String {
        text.chars()
            .map(|c| {
                if self.coin() {
                    c.to_ascii_uppercase()
                } else {
                    c
                }
            })
            .collect()
    }
}

/// Whether the gate lets the endpoint start in a harness root with the
/// allowlist `list` that stores accounts on `stored`.
fn gate(list: &[String], stored: &[String]) -> bool {
    let root = PathBuf::from("unused");
    start_gate(
        BuildKind::Development,
        true,
        RootSource::Flag,
        Some(&root),
        Some(list),
        stored,
    )
    .is_ok_and(|endpoint| endpoint.is_some())
}

/// Whether the network policy lets an account connect to `typed` under the
/// allowlist `list`.
fn connects(list: &[String], typed: &str) -> bool {
    let list = harness_parts(list).expect("the list holds URLs");
    url_parts(typed, "homeserver").is_ok_and(|server| {
        policy_check(
            &server,
            Policy::Direct,
            None,
            false,
            Environment::Plain,
            false,
            Policy::Direct,
            &list,
        )
        .homeserver_accepted
    })
}

/// A homeserver by what the design compares: the scheme, the host and the
/// port that is connected to.
type Server = (&'static str, &'static str, u16);

const HOSTS: [&str; 4] = ["hs.test", "other.hs.test", "127.0.0.1", "[::1]"];

fn server(draw: &mut Draw) -> Server {
    (
        draw.of(&["http", "https"]),
        draw.of(&HOSTS),
        draw.of(&[80, 443, 20123, 20124]),
    )
}

/// One way to type `server`: letter case, the default port written out or
/// left out, white space around it, and what may follow the port.
fn spelled(draw: &mut Draw, (scheme, host, port): Server) -> String {
    let default = if scheme == "http" { 80 } else { 443 };
    let port = if port == default && draw.coin() {
        String::new()
    } else {
        format!(":{port}")
    };
    let end = draw.of(&["", "/", "//", "/_matrix/client", "/?a=b", "#c", "/ "]);
    let start = draw.of(&["", "", " "]);
    format!(
        "{start}{}://{}{port}{end}",
        draw.cased(scheme),
        draw.cased(host)
    )
}

/// B64: however a homeserver is typed, in the harness file or for the
/// account, connecting to it is admitted exactly when the gate counts it as
/// a harness homeserver, and both exactly when it is a listed one.
#[test]
fn connecting_and_the_gate_agree_on_every_spelling() {
    let mut draw = Draw(64);
    let mut admitted = 0;
    for _ in 0..20_000 {
        let listed: Vec<Server> = (0..draw.of(&[1, 2, 3]))
            .map(|_| server(&mut draw))
            .collect();
        let list: Vec<String> = listed.iter().map(|s| spelled(&mut draw, *s)).collect();
        let wanted = if draw.coin() {
            draw.of(&listed)
        } else {
            server(&mut draw)
        };
        let typed = spelled(&mut draw, wanted);
        let expected = listed.contains(&wanted);
        admitted += u32::from(expected);
        assert_eq!(connects(&list, &typed), expected, "{typed:?} of {list:?}");
        assert_eq!(
            gate(&list, std::slice::from_ref(&typed)),
            expected,
            "{typed:?} of {list:?}"
        );
    }
    assert!((8_000..16_000).contains(&admitted), "{admitted} admitted");
}

/// The same agreement where the design does not say which servers are the
/// same: names with a final dot, other schemes, and text that is no URL.
#[test]
fn connecting_and_the_gate_agree_on_odd_homeservers() {
    let texts: Vec<String> = [
        "http://hs.test",
        "http://hs.test.",
        "http://HS.test.:80/",
        "http://hs.test..",
        "https://hs.test",
        "https://hs.test.:443",
        "http://hs.test:443",
        "ftp://hs.test",
        "ftp://hs.test:21",
        "ftp://hs.test:80",
        "ws://hs.test",
        "wss://hs.test:443",
        "matrix://hs.test",
        "MATRIX://HS.test",
        "http://user@hs.test",
        "http://%68s.test",
        "http://127.0.0.1",
        "http://127.1",
        "http://0x7f000001:80",
    ]
    .map(str::to_owned)
    .to_vec();
    let mut apart = Vec::new();
    for listed in &texts {
        let list = std::slice::from_ref(listed);
        let no_urls = ["", "hs.test", "hs.test:80", "no URL", "http://"].map(str::to_owned);
        for typed in texts.iter().chain(&no_urls) {
            let (connects, gate) = (
                connects(list, typed),
                gate(list, std::slice::from_ref(typed)),
            );
            if connects != gate {
                apart.push(format!(
                    "{typed} of {listed}: connects {connects}, gate {gate}"
                ));
            }
        }
    }
    assert!(apart.is_empty(), "{apart:#?}");
}

/// What the harness file of a data root is.
#[derive(Clone, Copy, Debug)]
enum Harness {
    Absent,
    Damaged,
    Lists(&'static [&'static str]),
}

/// Which store's key sealed the account registry of a data root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sealed {
    Keyring,
    Fixture,
}

/// A data root before a start.
#[derive(Clone, Copy, Debug)]
struct Root {
    harness: Harness,
    /// The registry, by what sealed it, and its accounts' homeservers.
    registry: Option<(Sealed, &'static [&'static str])>,
    /// Whether the fixture store in the root holds a state key.
    fixture_key: bool,
}

const HARNESSES: [Harness; 5] = [
    Harness::Absent,
    Harness::Damaged,
    Harness::Lists(&[]),
    Harness::Lists(&["http://hs.test:20123"]),
    Harness::Lists(&["http://hs.test:20123", "http://127.0.0.1:20124"]),
];

/// The homeservers of the accounts a root may store: none, one and two of
/// the longer list, and accounts elsewhere, alone and beside a listed one.
const STORED: [&[&str]; 5] = [
    &[],
    &["http://hs.test:20123"],
    &["http://127.0.0.1:20124", "http://hs.test:20123"],
    &["https://elsewhere.hs.test"],
    &["http://hs.test:20123", "https://elsewhere.hs.test"],
];

/// Every root of the values above.
fn roots() -> Vec<Root> {
    let mut registries = vec![None];
    for stored in STORED {
        registries.push(Some((Sealed::Keyring, stored)));
        registries.push(Some((Sealed::Fixture, stored)));
    }
    let mut roots = Vec::new();
    for harness in HARNESSES {
        for registry in &registries {
            for fixture_key in [false, true] {
                roots.push(Root {
                    harness,
                    registry: *registry,
                    fixture_key,
                });
            }
        }
    }
    roots
}

/// What came of a start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Outcome {
    /// Whether kyubi went on, rather than exit with a reason.
    started: bool,
    /// Whether the endpoint runs.
    endpoint: bool,
    /// Whether the start created, moved or changed anything of the accounts'.
    changed: bool,
}

const REFUSED: Outcome = Outcome {
    started: false,
    endpoint: false,
    changed: false,
};

/// Whether the design lets the endpoint start: its conditions one by one.
/// `overridden` says that a data-root override is in effect.
fn endpoint_by_the_design(build: BuildKind, flag: bool, overridden: bool, root: &Root) -> bool {
    let Harness::Lists(list) = root.harness else {
        return false;
    };
    let accounts_allowed = match root.registry {
        None => true,
        Some((sealed, stored)) => {
            sealed == Sealed::Fixture
                && root.fixture_key
                && stored.iter().all(|server| list.contains(server))
        }
    };
    build == BuildKind::Development && flag && overridden && !list.is_empty() && accounts_allowed
}

fn owned(servers: &[&str]) -> Vec<String> {
    servers.iter().map(|s| (*s).to_owned()).collect()
}

/// `main`'s questions in `main`'s order, over plain data: the harness file,
/// the gate as for a root with no account, the store, the state key, and the
/// gate with the accounts. `keyring_key` says whether the OS keyring opens,
/// and then whether it holds the state key.
fn start(
    build: BuildKind,
    flag: bool,
    source: RootSource,
    root: &Root,
    keyring_key: Option<bool>,
) -> Outcome {
    let path = PathBuf::from("unused");
    let overridden = source != RootSource::PlatformDefaults;
    let harness = match root.harness {
        Harness::Lists(list) if overridden => Some(owned(list)),
        Harness::Damaged if overridden => return REFUSED,
        _ => None,
    };
    let ask = |stored: &[String]| {
        let path = overridden.then_some(&path);
        start_gate(build, flag, source, path, harness.as_deref(), stored)
    };
    if ask(&[]).is_err() {
        return REFUSED;
    }
    let choice = choose_secret_store(
        build,
        source,
        harness.is_some(),
        KeyStorage::Keyring,
        keyring_key.is_some(),
        false,
    );
    let harness_root = build == BuildKind::Development && harness.is_some();
    assert!(
        (choice.store == Store::FixtureFile) == harness_root,
        "the fixture store is for harness roots of development builds: {root:?}"
    );
    let (key, opens) = match choice.store {
        Store::FixtureFile => (root.fixture_key, Sealed::Fixture),
        Store::OsKeyring => (keyring_key == Some(true), Sealed::Keyring),
        Store::Passphrase => return REFUSED,
    };
    let (stored, changed) = match state_key_action(choice.store, key, root.registry.is_some()) {
        StateKeyAction::Refuse => return REFUSED,
        StateKeyAction::UseExisting => match root.registry {
            None => (Vec::new(), false),
            Some((sealed, stored)) if sealed == opens => (owned(stored), false),
            // Its key is another store's: the registry does not open.
            Some(_) => return REFUSED,
        },
        StateKeyAction::CreateFresh => {
            assert!(root.registry.is_none(), "read as empty: {root:?}");
            (Vec::new(), true)
        }
        StateKeyAction::SetAsideRegistry => {
            assert!(!harness_root, "a harness root's registry moved: {root:?}");
            (Vec::new(), true)
        }
    };
    match ask(&stored) {
        Ok(endpoint) => Outcome {
            started: true,
            endpoint: endpoint.is_some(),
            changed,
        },
        Err(_) => Outcome { changed, ..REFUSED },
    }
}

/// B65: over every root above, build kind, flag, way to name the root and
/// state of the keyring, the endpoint starts exactly when the design's
/// conditions hold, and a start that is refused changes nothing.
#[test]
fn every_start_follows_the_design() {
    let (mut endpoints, mut refused) = (0, 0);
    for root in roots() {
        for bits in 0..16_u8 {
            let [release, flag, by_flag, by_env] = [1, 2, 4, 8].map(|bit| bits & bit != 0);
            let build = if release {
                BuildKind::Release
            } else {
                BuildKind::Development
            };
            let overridden = by_flag || (by_env && !release);
            let source = choose_root(build, by_flag, by_env).source;
            assert_eq!(source != RootSource::PlatformDefaults, overridden);
            for keyring_key in [None, Some(false), Some(true)] {
                let case = format!(
                    "release {release}, --automation {flag}, --data-root {by_flag}, \
                     KYUBI_DATA_ROOT {by_env}, keyring {keyring_key:?}, {root:?}"
                );
                let outcome = start(build, flag, source, &root, keyring_key);
                let expected = endpoint_by_the_design(build, flag, overridden, &root);
                assert_eq!(outcome.endpoint, expected, "{case}");
                assert!(outcome.started || !outcome.changed, "{case}");
                assert!(!flag || outcome.started == expected, "{case}");
                endpoints += u32::from(outcome.endpoint);
                refused += u32::from(!outcome.started);
            }
        }
    }
    assert!(endpoints > 0 && refused > 0, "both answers are reached");
}

/// The names of all files and directories under `dir`, with each file's
/// bytes.
fn tree(dir: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("a directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            found.extend(tree(&path));
            found.push((path, None));
        } else {
            let bytes = std::fs::read(&path).expect("a file");
            found.push((path, Some(bytes)));
        }
    }
    found.sort();
    found
}

/// Makes `root` on the disk under `at`. A second file store outside the root
/// stands in for the OS keyring.
fn make(root: &Root, at: &Path) -> Dirs {
    let _clean = std::fs::remove_dir_all(at);
    let path = at.join("root");
    let dirs = Dirs {
        config: path.join("config"),
        data: path.join("data"),
        cache: path.join("cache"),
        root: Some(path.clone()),
    };
    std::fs::create_dir_all(&dirs.data).expect("the data directory");
    let fixture = dirs.data.join("fixture-secrets");
    if let Some((sealed, stored)) = root.registry {
        let secrets = match sealed {
            Sealed::Keyring => at.join("keyring"),
            Sealed::Fixture => fixture.clone(),
        };
        let store = FileStore::new(&secrets).expect("a store");
        let book = AccountBook::open(&store, &dirs.data).expect("a book");
        for (server, id) in stored.iter().zip(1..) {
            let _added = book
                .add(
                    AcctId::from_u128(id),
                    server,
                    NetworkPolicy::Direct,
                    "default",
                )
                .expect("an account is recorded");
        }
    }
    if root.fixture_key && !fixture.exists() {
        let store = FileStore::new(&fixture).expect("a store");
        let _key = StateKey::create(&store).expect("a key");
    } else if !root.fixture_key && fixture.exists() {
        std::fs::remove_dir_all(&fixture).expect("the fixture store goes");
    }
    let text = match root.harness {
        Harness::Absent => None,
        Harness::Damaged => Some("{ \"homeservers\": [\"http://hs".to_owned()),
        Harness::Lists(list) => Some(serde_json::json!({ "homeservers": list }).to_string()),
    };
    if let Some(text) = text {
        std::fs::write(path.join("harness.json"), text).expect("a harness file");
    }
    dirs
}

/// `main`'s steps on a root on the disk, up to the gate's second answer;
/// `None` where the OS keyring would be opened.
fn start_on_disk(flag: bool, dirs: &Dirs) -> Option<(bool, bool)> {
    let (build, source) = (BuildKind::Development, RootSource::Flag);
    let Ok(harness) = read_harness(dirs.root.as_deref()?) else {
        return Some((false, false));
    };
    let ask = |stored: &[String]| {
        let root = dirs.root.as_ref();
        start_gate(build, flag, source, root, harness.as_deref(), stored)
    };
    if ask(&[]).is_err() {
        return Some((false, false));
    }
    let present = harness.is_some();
    let choice = choose_secret_store(build, source, present, KeyStorage::Keyring, true, false);
    if choice.store != Store::FixtureFile {
        return None;
    }
    let opened = fixture_store(dirs, harness.as_deref())
        .and_then(|(store, allowlist)| open_accounts(dirs, store, allowlist));
    let Ok(accounts) = opened else {
        return Some((false, false));
    };
    let registry = accounts.book.registry().expect("the registry");
    let stored: Vec<String> = registry
        .accounts
        .into_iter()
        .map(|a| a.homeserver)
        .collect();
    Some(ask(&stored).map_or((false, false), |endpoint| (true, endpoint.is_some())))
}

/// The same with the functions `main` calls, on real roots: a refused start
/// leaves the root as it was, byte for byte, and what starts is what the
/// plain data said.
#[test]
fn a_refused_start_leaves_the_root_as_it_was() {
    let at = std::env::temp_dir().join(format!("kyubi-start-rules-{}", std::process::id()));
    let mut ran = 0;
    for root in roots() {
        // The book writes its registry with the first account, so `make` has
        // no way to one without any.
        if root.registry.is_some_and(|(_, stored)| stored.is_empty()) {
            continue;
        }
        for flag in [false, true] {
            let dirs = make(&root, &at);
            let before = tree(&at);
            let Some((started, endpoint)) = start_on_disk(flag, &dirs) else {
                continue;
            };
            ran += 1;
            let case = format!("--automation {flag}, {root:?}");
            let expected = endpoint_by_the_design(BuildKind::Development, flag, true, &root);
            assert_eq!(endpoint, expected, "{case}");
            let plain = start(BuildKind::Development, flag, RootSource::Flag, &root, None);
            assert_eq!(started, plain.started, "{case}");
            assert!(started || tree(&at) == before, "{case}");
        }
    }
    assert!(ran > 100, "{ran} starts ran");
    let _removed = std::fs::remove_dir_all(&at);
}
