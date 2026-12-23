// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The move of the data folder over real files (D792): whole starts that are
//! stopped at every point, on one volume and on two, and what each leaves.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU32, Ordering};

use kyubi_matrix::storage::{AccountBook, PassphraseStore, Stretch};

use super::*;

/// A user's two folders, removed at the end.
struct Home {
    root: PathBuf,
    folders: Folders,
}

impl Home {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("kyubi-move-{}-{n}", std::process::id()));
        let _earlier = std::fs::remove_dir_all(&root);
        for known in ["Roaming", "Local"] {
            std::fs::create_dir_all(root.join(known)).expect("a known folder");
        }
        let folders = Folders::between(
            &root.join("Roaming/kyubi/data"),
            &root.join("Local/kyubi/data"),
        )
        .expect("two folders");
        Self { root, folders }
    }

    /// One in which an earlier version ran.
    fn with_data() -> Self {
        let home = Self::new();
        fill(&home.folders.old);
        home
    }

    fn settle(&self, disk: &dyn Disk) -> Result<Settled, String> {
        settle(&self.folders, disk, Duration::ZERO)
    }

    /// The names in the two kyubi folders.
    fn names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for known in ["Roaming", "Local"] {
            let Ok(entries) = std::fs::read_dir(self.root.join(known).join("kyubi")) else {
                continue;
            };
            for entry in entries {
                let name = entry.expect("an entry").file_name();
                names.push(format!("{known}/{}", name.to_string_lossy()));
            }
        }
        names.sort();
        names
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.root);
    }
}

/// Files as `<data>` has them, one of them larger than what is compared at
/// once.
fn files() -> BTreeMap<PathBuf, Vec<u8>> {
    let large = (0..80_000_u32).flat_map(u32::to_le_bytes).collect();
    [
        ("accounts.enc", b"the list".to_vec()),
        ("keys.enc", b"the keys".to_vec()),
        ("1/settings.enc", Vec::new()),
        ("1/store/crypto.sqlite3", large),
        ("1/store/crypto.sqlite3-wal", b"newest".to_vec()),
    ]
    .map(|(name, bytes)| (PathBuf::from(name), bytes))
    .into()
}

fn fill(data: &Path) {
    for (name, bytes) in files() {
        let path = data.join(name);
        std::fs::create_dir_all(parent(&path)).expect("a folder");
        std::fs::write(path, bytes).expect("a file");
    }
}

/// Whether `data` has every file of [`files`] as it was.
fn whole(data: &Path) -> bool {
    files()
        .iter()
        .all(|(name, bytes)| std::fs::read(data.join(name)).is_ok_and(|read| read == *bytes))
}

/// A disk that can have two volumes, that can stop a start, and on which
/// steps can fail.
#[derive(Default)]
struct TestDisk {
    /// Whether the two folders are on different volumes.
    apart: bool,
    /// After how many changes the start is killed, half way through one.
    dies_at: Option<u32>,
    /// The changes so far.
    changes: Cell<u32>,
    /// A rename of a folder of this name fails.
    in_use: Option<&'static str>,
    /// No file can be copied.
    full: bool,
    /// The file system does not say what it holds.
    unsure: bool,
    /// No folder can be deleted.
    keeps: bool,
}

/// What a killed start unwinds with.
struct Killed;

impl TestDisk {
    /// Counts a change; `half` is what is done of one that is cut short.
    fn change(&self, half: impl FnOnce()) {
        let n = self.changes.get();
        self.changes.set(n + 1);
        if self.dies_at == Some(n) {
            half();
            std::panic::resume_unwind(Box::new(Killed));
        }
    }
}

impl Disk for TestDisk {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.change(|| ());
        if self.in_use.is_some_and(|name| from.ends_with(name)) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        if self.apart && parent(from) != parent(to) {
            return Err(io::Error::from(io::ErrorKind::CrossesDevices));
        }
        RealDisk.rename(from, to)
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        self.change(|| ());
        RealDisk.create_dir(path)
    }

    fn copy_file(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.change(|| {
            let bytes = std::fs::read(from).expect("the original");
            std::fs::write(to, bytes.get(..bytes.len() / 2).expect("a half")).expect("a half");
        });
        if self.full {
            return Err(io::Error::from(io::ErrorKind::StorageFull));
        }
        RealDisk.copy_file(from, to)
    }

    fn mark(&self, path: &Path) -> io::Result<()> {
        self.change(|| ());
        RealDisk.mark(path)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        self.change(|| ());
        RealDisk.remove_file(path)
    }

    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        self.change(|| ());
        RealDisk.remove_dir(path)
    }

    fn remove_tree(&self, path: &Path) -> io::Result<()> {
        self.change(|| {
            let _some = std::fs::remove_file(path.join("keys.enc"));
        });
        if self.keeps && there(path) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        RealDisk.remove_tree(path)
    }

    fn flush_names(&self, dir: &Path) -> io::Result<bool> {
        Ok(RealDisk.flush_names(dir)? && !self.unsure)
    }

    fn in_use(&self, e: &io::Error) -> bool {
        e.kind() == io::ErrorKind::PermissionDenied
    }
}

/// On one volume and on two, everything arrives, the roaming folder keeps
/// none of it, and the next start has nothing to do.
#[test]
fn the_data_arrive_and_nothing_stays_behind() {
    for apart in [false, true] {
        let home = Home::with_data();
        let disk = TestDisk {
            apart,
            ..TestDisk::default()
        };
        let settled = home.settle(&disk).expect("a start");
        assert_eq!(settled.data, home.folders.new);
        assert!(settled.moved);
        assert_eq!(settled.behind, None);
        assert!(whole(&home.folders.new), "apart: {apart}");
        assert!(!home.folders.new.join(COPIED).exists());
        assert_eq!(
            home.names(),
            ["Local/data", "Local/kyubi.lock", "Roaming/kyubi.lock"],
            "apart: {apart}"
        );
        drop(settled);

        let next = home.settle(&disk).expect("the next start");
        assert!(!next.moved);
        assert_eq!(
            (next.data.as_path(), next.behind),
            (&*home.folders.new, None)
        );
    }
}

/// A start that is killed at any point, and the next one at any point too,
/// loses nothing: the start after them has all of it in the new folder.
#[test]
fn a_start_killed_anywhere_loses_nothing() {
    for apart in [false, true] {
        // The first kill comes later and later, until no start is killed.
        for first in 0.. {
            let mut left_alone = 0;
            for second in 0.. {
                let home = Home::with_data();
                left_alone = 0;
                for dies_at in [first, second] {
                    let disk = TestDisk {
                        apart,
                        dies_at: Some(dies_at),
                        ..TestDisk::default()
                    };
                    match catch_unwind(AssertUnwindSafe(|| home.settle(&disk))) {
                        Ok(settled) => {
                            left_alone += 1;
                            assert!(whole(&settled.expect("a start").data));
                        }
                        Err(killed) => assert!(killed.is::<Killed>()),
                    }
                    let places = [&home.folders.old, &home.folders.aside, &home.folders.new];
                    assert!(
                        places.iter().any(|place| whole(place)),
                        "apart: {apart}, killed at {first} and {second}"
                    );
                }
                let disk = TestDisk {
                    apart,
                    ..TestDisk::default()
                };
                let settled = home.settle(&disk).expect("a start that is left alone");
                assert_eq!((&settled.data, settled.behind), (&home.folders.new, None));
                assert!(whole(&home.folders.new));
                assert_eq!(
                    home.names(),
                    ["Local/data", "Local/kyubi.lock", "Roaming/kyubi.lock"]
                );
                if left_alone > 0 {
                    break;
                }
            }
            if left_alone == 2 {
                assert!(first > 1, "no change was counted");
                break;
            }
        }
    }
}

/// A new user's data begin in the new folder, and nothing is made before the
/// caller does.
#[test]
fn without_data_nothing_is_made() {
    let home = Home::new();
    let settled = home.settle(&RealDisk).expect("a start");
    assert_eq!((&settled.data, settled.behind), (&home.folders.new, None));
    assert!(!settled.moved);
    assert_eq!(home.names(), [""; 0]);
}

/// Data that a program holds on to is used where it is, for this run. The
/// first time that program may be a kyubi from before the lock, so the start
/// says so and ends.
#[test]
fn data_that_cannot_be_moved_are_used_where_they_are() {
    let home = Home::with_data();
    let disk = TestDisk {
        in_use: Some("data"),
        ..TestDisk::default()
    };
    let why = home
        .settle(&disk)
        .expect_err("no start beside an old kyubi");
    assert!(why.contains("older version"), "{why}");
    assert!(whole(&home.folders.old) && !home.folders.new.exists());
    let settled = home.settle(&disk).expect("a start");
    assert_eq!(settled.data, home.folders.old);
    assert_eq!(settled.behind, Some(Behind::InUse));
    assert!(whole(&home.folders.old));
    assert!(!home.folders.new.exists());
    // Until this kyubi ends no other computer moves the folder.
    let roaming = home.root.join("Roaming/kyubi");
    let _held = hold_instance(&roaming, Duration::ZERO).unwrap_err();
    drop(settled);
    let next = home.settle(&TestDisk::default()).expect("the next start");
    assert_eq!((&next.data, next.behind), (&home.folders.new, None));
    assert!(whole(&next.data));
}

/// The same with Windows' own answer to a rename of a folder in which a file
/// is open.
#[cfg(windows)]
#[test]
fn windows_moves_no_folder_with_an_open_file() {
    let home = Home::with_data();
    let open = File::open(home.folders.old.join("1/store/crypto.sqlite3")).expect("a file");
    let why = home.settle(&RealDisk).expect_err("no start");
    assert!(why.contains("older version"), "{why}");
    let settled = home.settle(&RealDisk).expect("a start");
    assert_eq!(
        (&settled.data, settled.behind),
        (&home.folders.old, Some(Behind::InUse))
    );
    drop((settled, open));
    let next = home.settle(&RealDisk).expect("the next start");
    assert_eq!((&next.data, next.behind), (&home.folders.new, None));
    assert!(whole(&next.data));
}

/// What is left of the old copy is named until it is gone, and a mark that
/// an earlier move left in the data is in nobody's way.
#[test]
fn an_old_copy_that_cannot_be_deleted_is_named() {
    let home = Home::with_data();
    std::fs::write(home.folders.old.join(COPIED), "").expect("a mark");
    let disk = TestDisk {
        apart: true,
        keeps: true,
        ..TestDisk::default()
    };
    for _start in 0..2 {
        let settled = home.settle(&disk).expect("a start");
        assert_eq!(settled.behind, Some(Behind::Copied));
        assert!(whole(&settled.data) && whole(&home.folders.done));
    }
    let settled = home.settle(&RealDisk).expect("a start");
    assert_eq!(settled.behind, None);
    assert!(!home.folders.done.exists());
}

/// A copy that fails stops the start, makes no new folder that would hide
/// the data, and is tried again.
#[test]
fn a_failed_copy_stops_the_start_and_makes_no_new_folder() {
    let home = Home::with_data();
    let full = TestDisk {
        apart: true,
        full: true,
        ..TestDisk::default()
    };
    for _start in 0..2 {
        let why = home.settle(&full).expect_err("no start");
        assert!(why.contains("Nothing was lost"), "{why}");
        assert!(whole(&home.folders.aside));
        assert!(!home.folders.new.exists());
    }
    let apart = TestDisk {
        apart: true,
        ..TestDisk::default()
    };
    let settled = home.settle(&apart).expect("a start");
    assert!(whole(&settled.data) && !home.folders.aside.exists());
}

/// Data set aside go only when the new folder is known to be their copy: not
/// beside a folder somebody put there, nor where the disk does not say that
/// it holds the copy's name.
#[test]
fn data_set_aside_stay_unless_the_new_folder_is_their_copy() {
    let home = Home::new();
    fill(&home.folders.aside);
    std::fs::create_dir_all(&home.folders.new).expect("a folder");
    std::fs::write(home.folders.new.join("accounts.enc"), "a part").expect("a file");
    let settled = home.settle(&RealDisk).expect("a start");
    assert_eq!(settled.data, home.folders.new);
    assert_eq!(settled.behind, Some(Behind::Aside));
    assert!(whole(&home.folders.aside));

    let home = Home::with_data();
    let unsure = TestDisk {
        apart: true,
        unsure: true,
        ..TestDisk::default()
    };
    let settled = home.settle(&unsure).expect("a start");
    assert_eq!(settled.behind, Some(Behind::Aside));
    assert!(whole(&home.folders.aside) && whole(&settled.data));
}

/// Data that an older version made later stay, and the user is told.
#[test]
fn data_an_older_version_made_since_stay() {
    let home = Home::with_data();
    drop(home.settle(&RealDisk).expect("a start"));
    std::fs::create_dir_all(&home.folders.old).expect("a folder");
    std::fs::write(home.folders.old.join("accounts.enc"), "later").expect("a file");
    let settled = home.settle(&RealDisk).expect("a start");
    assert_eq!(
        (&settled.data, settled.behind),
        (&home.folders.new, Some(Behind::Old))
    );
    assert!(whole(&home.folders.new));
    assert!(home.folders.old.join("accounts.enc").exists());
    assert_eq!(settled.behind.map(Behind::name), Some("old"));
    assert!(Behind::Old.text().contains("Roaming"));
}

/// Nothing moves while a kyubi runs on either folder, or while another start
/// moves; a new folder with nothing but its lock file makes room.
#[test]
fn nothing_moves_under_a_running_kyubi() {
    for data in ["Roaming/kyubi/data", "Local/kyubi/data", "Local/kyubi"] {
        let home = Home::with_data();
        let running = hold_instance(&home.root.join(data), Duration::ZERO).expect("a kyubi");
        let why = home.settle(&RealDisk).expect_err("no start");
        assert!(why.contains("already running"), "{data}: {why}");
        assert!(whole(&home.folders.old));
        drop(running);
        let settled = home.settle(&RealDisk).expect("a start");
        assert!(whole(&settled.data), "{data}");
    }
    let home = Home::with_data();
    let roaming = home.root.join("Roaming/kyubi");
    let _other = hold_instance(&roaming, Duration::ZERO).expect("another computer");
    let why = home.settle(&RealDisk).expect_err("no start");
    assert!(why.contains("another computer"), "{why}");
}

/// A folder that cannot be read is never taken for one that is not there.
#[test]
fn what_cannot_be_told_stops_the_start() {
    let home = Home::new();
    std::fs::create_dir_all(home.root.join("Roaming/kyubi")).expect("a folder");
    std::fs::write(&home.folders.aside, "a file").expect("a file");
    let _why = home.settle(&RealDisk).expect_err("no start");
    assert!(!home.folders.new.exists());

    // As a server or a drive that is away: "not found", all the way up.
    let away = home.root.join("away");
    assert!(matches!(place(&away.join("kyubi/data")), Place::Unusable));
    assert!(matches!(
        place(&home.root.join("Local/kyubi/data")),
        Place::Missing
    ));
}

/// One folder under two names is no move.
#[test]
fn one_folder_is_not_moved() {
    let home = Home::with_data();
    let old = &home.folders.old;
    assert!(Folders::between(old, old).is_none());
    assert!(Folders::between(old, &old.join("../data")).is_none());
}

/// What kyubi keeps there opens in the new folder as it did in the old one,
/// copied or renamed: the key file under its passphrase, the sealed list of
/// accounts and an encrypted database.
#[test]
fn keys_accounts_and_databases_open_after_the_move() {
    const PASSPHRASE: &str = "correct horse battery staple";
    for apart in [false, true] {
        let home = Home::new();
        let old = &home.folders.old;
        let stretch = Stretch {
            m_kib: 16_384,
            passes: 1,
            lanes: 1,
        };
        let store = PassphraseStore::create_with(old, PASSPHRASE, stretch).expect("keys");
        let book = AccountBook::open(&store, old).expect("a list");
        book.write_windows(b"the windows").expect("a sealed file");
        let key = kyubi_sqlite::PageKey::derive(&[7; 32]);
        in_database(&old.join("1"), &key, |db| {
            db.execute_batch("CREATE TABLE t (x TEXT); INSERT INTO t VALUES ('kept');")
                .expect("a row");
        });
        drop((book, store));

        let disk = TestDisk {
            apart,
            ..TestDisk::default()
        };
        let data = home.settle(&disk).expect("a start").data;
        assert_eq!(data, home.folders.new);
        let store = PassphraseStore::open(&data, PASSPHRASE).expect("the keys");
        let book = AccountBook::open(&store, &data).expect("the list");
        let windows = book.read_windows().expect("a sealed file").expect("one");
        assert_eq!(**windows, *b"the windows");
        in_database(&data.join("1"), &key, |db| {
            let kept: String = db
                .query_row("SELECT x FROM t", [], |row| row.get(0))
                .expect("the row");
            assert_eq!(kept, "kept");
        });
    }
}

/// Runs `with` on an encrypted database in `dir`.
fn in_database(dir: &Path, key: &kyubi_sqlite::PageKey, with: impl FnOnce(&rusqlite::Connection)) {
    let _keyed = kyubi_sqlite::open(dir, key).expect("a key");
    let db = rusqlite::Connection::open(dir.join("state.sqlite3")).expect("a database");
    with(&db);
}

/// What D792 says of the three places, for every one there can be. Written
/// from its prose and not from the specification functions (D77).
#[test]
fn every_answer_is_the_one_the_design_gives() {
    use Place::{Bare, Holds, Missing, Stays, Unusable};
    let places = [Missing, Bare, Holds, Unusable, Stays];
    // A place added to the core belongs in the list above.
    for place in places {
        match place {
            Missing | Bare | Holds | Unusable | Stays => {}
        }
    }
    for old in places {
        for aside in places {
            for new in places {
                let wanted = match (new, aside, old) {
                    (Unusable | Stays, _, _) => MoveStep::Stop,
                    (Holds, Holds | Bare, _) | (Missing | Bare, Bare, _) => MoveStep::DeleteAside,
                    (Holds, Missing | Unusable | Stays, _) => MoveStep::UseNew {
                        old_left: matches!(old, Holds | Stays),
                    },
                    (Missing | Bare, Holds, _) => MoveStep::CopyAside,
                    (Missing | Bare, Unusable | Stays, _) | (Missing | Bare, Missing, Unusable) => {
                        MoveStep::Stop
                    }
                    (Missing | Bare, Missing, Holds) => MoveStep::MoveOld,
                    (Missing | Bare, Missing, Stays) => MoveStep::UseOld,
                    (Missing | Bare, Missing, Missing | Bare) => {
                        MoveStep::UseNew { old_left: false }
                    }
                };
                let step = next_step(old, aside, new);
                assert!(
                    step == wanted,
                    "old {}, aside {}, new {}",
                    old as u8,
                    aside as u8,
                    new as u8
                );
            }
        }
    }
}
