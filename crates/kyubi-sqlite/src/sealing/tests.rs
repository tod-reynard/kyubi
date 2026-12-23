// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::io::{BufRead as _, BufReader};
use std::process::{Child, ChildStdout, Command, Stdio};

use super::*;
use crate::{Databases, guard};

/// What the tests write, to be found in a file that is not encrypted.
const MARK: &str = "synthetic-mark-3141";
const STORE_KEY: [u8; 32] = [7; 32];
const FILE: &str = "matrix-sdk-crypto.sqlite3";
/// Tells a child process which directory to work in.
const DIR_VAR: &str = "KYUBI_SQLITE_TEST_DIR";
/// Tells it where to stop.
const STOP_VAR: &str = "KYUBI_SQLITE_TEST_STOP";

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi sqlite {}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("a directory is made");
        Self(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join(FILE)
    }

    fn copy(&self) -> PathBuf {
        suffixed(&self.file(), COPY)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

fn key() -> PageKey {
    PageKey::derive(&STORE_KEY)
}

/// Makes a database that is not encrypted, the way matrix-sdk does, and with
/// what a copy could get wrong: gaps in the row numbers, a table without them,
/// every type of value. Leaves its last rows in the log.
fn make_plain(path: &Path, rows: u32) {
    let db = Connection::open(path).expect("a database is made");
    assert_eq!(
        text(&db, "PRAGMA journal_mode = WAL").expect("a log"),
        "wal"
    );
    db.execute_batch(
        "PRAGMA user_version = 7;
         CREATE TABLE session (id BLOB PRIMARY KEY NOT NULL, pickle BLOB NOT NULL) WITHOUT ROWID;
         CREATE TABLE kv (key TEXT, value);
         CREATE TABLE counted (id INTEGER PRIMARY KEY AUTOINCREMENT, value REAL);
         CREATE INDEX kv_key ON kv (key);",
    )
    .expect("the tables are made");
    let add = |from: u32, to: u32| {
        db.execute_batch("BEGIN").expect("a transaction");
        for n in from..to {
            db.execute(
                "INSERT INTO session VALUES (?1, ?2)",
                (
                    n.to_be_bytes(),
                    format!("{MARK}{n}").repeat(20).into_bytes(),
                ),
            )
            .expect("a session is written");
            db.execute(
                "INSERT INTO kv VALUES (?1, ?2)",
                (format!("{MARK}{n}"), (n % 3 != 0).then_some(n)),
            )
            .expect("a value is written");
            db.execute("INSERT INTO counted (value) VALUES (?1)", [f64::from(n)])
                .expect("a number is written");
        }
        db.execute_batch("COMMIT").expect("the transaction ends");
    };
    add(0, rows);
    db.execute("DELETE FROM kv WHERE value % 5 = 0", ())
        .expect("rows go");
    text(&db, "PRAGMA journal_mode").expect("the log is still on");
    let _busy: i64 = db
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", (), |row| row.get(0))
        .expect("the log is played in");
    add(rows, rows + 10);
    // As after a crash: the log stays, with the last rows in it.
    db.execute_batch("PRAGMA wal_autocheckpoint = 0")
        .expect("no checkpoint");
    db.set_db_config(
        rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
        true,
    )
    .expect("closing plays nothing in");
}

/// All the rows, read without the code under test.
fn dump(db: &Connection) -> Vec<String> {
    let mut all = vec![format!(
        "version {}",
        db.query_row("PRAGMA user_version", (), |row| row.get::<_, i64>(0))
            .expect("a version")
    )];
    for sql in [
        "SELECT hex(id) || hex(pickle) FROM session ORDER BY id",
        "SELECT key || ' ' || typeof(value) || ' ' || quote(value) FROM kv ORDER BY key",
        "SELECT id || ' ' || typeof(value) || ' ' || value FROM counted ORDER BY id",
        "SELECT name || ' ' || seq FROM sqlite_sequence",
        "SELECT type || name || coalesce(sql, '') FROM sqlite_schema ORDER BY name",
    ] {
        let mut query = db.prepare(sql).expect("the table is there");
        let rows = query
            .query_map((), |row| row.get::<_, String>(0))
            .expect("it is read");
        all.extend(rows.map(|row| row.expect("a row")));
    }
    all
}

/// What the plain database at `path` holds, asked of a copy of its files.
fn dump_plain(path: &Path) -> Vec<String> {
    let aside = Dir::new();
    for suffix in ["", "-wal", "-journal"] {
        let from = suffixed(path, suffix);
        if from.exists() {
            std::fs::copy(from, suffixed(&aside.file(), suffix)).expect("copied aside");
        }
    }
    dump(&Connection::open(aside.file()).expect("it opens"))
}

/// Opens a database as matrix-sdk would.
fn connect(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.query_row("SELECT count(*) FROM sqlite_schema", (), |row| {
        row.get::<_, i64>(0)
    })?;
    Ok(db)
}

fn assert_refused(path: &Path) {
    connect(path).expect_err("it has no key, or may not be opened");
}

fn assert_encrypted(dir: &Dir, expected: &[String]) {
    assert_eq!(seen(&dir.file()), FileSeen::Other);
    for entry in std::fs::read_dir(&dir.0).expect("the directory is read") {
        let path = entry.expect("an entry").path();
        let bytes = std::fs::read(&path).expect("a file is read");
        for mark in [MARK.as_bytes(), b"CREATE TABLE"] {
            assert!(
                !bytes.windows(mark.len()).any(|part| part == mark),
                "a file holds what it should not"
            );
        }
    }
    let db = connect(&dir.file()).expect("it opens with its key");
    assert_eq!(dump(&db), expected);
    assert_eq!(text(&db, "PRAGMA journal_mode").expect("a mode"), "wal");
    assert_eq!(text(&db, "PRAGMA integrity_check").expect("a check"), "ok");
}

fn outcome(databases: &Databases) -> &Outcome {
    let [moved] = moved(databases) else {
        panic!("one database is not encrypted: {databases:?}");
    };
    assert_eq!(moved.file, FILE);
    &moved.outcome
}

/// Opens the databases of `dir` as an account does.
fn open(dir: &Path, key: &PageKey) -> Result<Databases, OpenError> {
    let databases = crate::open(dir, key)?;
    databases.move_existing()?;
    Ok(databases)
}

fn moved(databases: &Databases) -> &[Moved] {
    databases.move_existing().expect("the directory was read")
}

/// The same, telling `watch` the steps.
fn open_watched(dir: &Dir, watch: Watch<'_>) -> Databases {
    let databases = crate::open(&dir.0, &key()).expect("it opens");
    databases
        .moves
        .get_or_init(|| move_all_watched(&databases.dir, &databases.real, &key(), watch));
    databases
}

thread_local! {
    /// Whether the disk takes a flush, on this test's thread.
    static FLUSHES: Cell<bool> = const { Cell::new(true) };
}

pub(super) fn may_flush() -> std::io::Result<()> {
    if FLUSHES.get() {
        Ok(())
    } else {
        Err(std::io::Error::other("the test's disk refuses"))
    }
}

/// The original stayed, as it was, and is used without a key.
fn assert_kept(dir: &Dir, databases: &Databases, expected: &[String]) {
    assert!(
        matches!(outcome(databases), Outcome::Kept(_)),
        "{databases:?}"
    );
    assert_eq!(seen(&dir.file()), FileSeen::Plain);
    assert_eq!(beside(&dir.copy()), Beside::Absent);
    let db = connect(&dir.file()).expect("it opens as it is");
    assert_eq!(dump(&db), expected);
    assert_eq!(text(&db, "PRAGMA journal_mode").expect("a mode"), "wal");
}

#[test]
fn a_plain_database_becomes_an_equal_encrypted_one() {
    let dir = Dir::new();
    make_plain(&dir.file(), 500);
    assert_eq!(beside(&suffixed(&dir.file(), "-wal")), Beside::Filled);
    let expected = dump_plain(&dir.file());
    let databases = open(&dir.0, &key()).expect("it opens");
    assert!(matches!(outcome(&databases), Outcome::Encrypted));
    assert_eq!(beside(&dir.copy()), Beside::Absent);
    assert_encrypted(&dir, &expected);
    drop(databases);
    // The next start has nothing to move.
    let databases = open(&dir.0, &key()).expect("it opens again");
    assert!(moved(&databases).is_empty());
    assert_encrypted(&dir, &expected);
}

#[test]
fn a_new_database_is_encrypted_from_its_first_page() {
    let dir = Dir::new();
    let _databases = open(&dir.0, &key()).expect("it opens");
    make_plain(&dir.file(), 50);
    let expected = dump(&connect(&dir.file()).expect("it opens"));
    assert_encrypted(&dir, &expected);
}

#[test]
fn only_the_right_key_opens_a_database() {
    let dir = Dir::new();
    let databases = open(&dir.0, &key()).expect("it opens");
    make_plain(&dir.file(), 5);
    let other = PageKey::derive(&[8; 32]);
    assert!(matches!(open(&dir.0, &other), Err(OpenError::OtherKey)));
    drop(databases);
    let refused = connect(&dir.file()).expect_err("no key was given");
    assert_eq!(
        refused.sqlite_error_code(),
        Some(rusqlite::ErrorCode::AuthorizationForStatementDenied)
    );
    let before = std::fs::read(dir.file()).expect("the file is read");
    let _databases = open(&dir.0, &other).expect("nothing says it is the wrong key yet");
    let refused = connect(&dir.file()).expect_err("the key is another");
    assert_eq!(
        refused.sqlite_error_code(),
        Some(rusqlite::ErrorCode::NotADatabase)
    );
    assert!(before == std::fs::read(dir.file()).expect("the file is read"));
    // A copy of the file elsewhere has no key at all.
    let aside = Dir::new();
    std::fs::copy(dir.file(), aside.file()).expect("copied aside");
    assert_refused(&aside.file());
}

#[test]
fn a_guarded_directory_opens_nothing_that_has_no_key() {
    let root = Dir::new();
    guard(&root.0).expect("SQLite takes the function");
    let inside = root.0.join("account");
    std::fs::create_dir_all(&inside).expect("a directory is made");
    assert_refused(&inside.join(FILE));
    // Outside of it, and in memory, everything is as it was.
    let outside = Dir::new();
    make_plain(&outside.file(), 1);
    assert_eq!(seen(&outside.file()), FileSeen::Plain);
    Connection::open_in_memory()
        .and_then(|db| db.execute_batch("CREATE TABLE a (b)"))
        .expect("a database in memory works");
}

#[test]
fn a_second_holder_keeps_the_key_until_both_are_gone() {
    let dir = Dir::new();
    let first = open(&dir.0, &key()).expect("it opens");
    make_plain(&dir.file(), 5);
    let second = open(&dir.0, &key()).expect("it opens twice");
    drop(first);
    connect(&dir.file()).expect("the second still holds it");
    drop(second);
    assert_refused(&dir.file());
}

#[test]
fn nobody_else_opens_a_database_while_it_moves() {
    let dir = Dir::new();
    make_plain(&dir.file(), 20);
    let expected = dump_plain(&dir.file());
    let mut steps = Vec::new();
    let databases = open_watched(&dir, &mut |step| {
        assert_refused(&dir.file());
        steps.push(step);
    });
    assert!(matches!(outcome(&databases), Outcome::Encrypted));
    assert_eq!(steps[..5], STEPS[..5]);
    assert_encrypted(&dir, &expected);
}

#[test]
fn a_copy_that_is_not_the_original_never_replaces_it() {
    type Harm = fn(&Dir);
    let harms: [(Step, Harm); 6] = [
        // A byte of the copy is not what was written.
        (Step::Copied, |dir| {
            let mut bytes = std::fs::read(dir.copy()).expect("the copy is read");
            let middle = bytes.len() / 2;
            bytes[middle] ^= 1;
            std::fs::write(dir.copy(), bytes).expect("the copy is written");
        }),
        // It ends too early.
        (Step::Copied, |dir| {
            let bytes = std::fs::read(dir.copy()).expect("the copy is read");
            std::fs::write(dir.copy(), &bytes[..bytes.len() / 2]).expect("it is written");
        }),
        // It is a sound database, with a row less.
        (Step::Copied, |dir| {
            Connection::open(dir.copy())
                .and_then(|db| db.execute("DELETE FROM session WHERE id = x'00000003'", ()))
                .expect("a row goes");
        }),
        // It is a sound database, with one value changed.
        (Step::Copied, |dir| {
            Connection::open(dir.copy())
                .and_then(|db| db.execute("UPDATE counted SET value = 0.5 WHERE id = 3", ()))
                .expect("a value changes");
        }),
        // Something is left beside it.
        (Step::ReadBack, |dir| {
            std::fs::write(suffixed(&dir.copy(), "-wal"), b"left").expect("a log is written");
        }),
        // It cannot be renamed.
        (Step::Allowed, |dir| {
            std::fs::remove_file(dir.copy()).expect("the copy goes");
        }),
    ];
    for (n, (at, harm)) in harms.into_iter().enumerate() {
        let dir = Dir::new();
        make_plain(&dir.file(), 100);
        let expected = dump_plain(&dir.file());
        let databases = open_watched(&dir, &mut |step| {
            if step == at {
                harm(&dir);
            }
        });
        assert!(
            matches!(outcome(&databases), Outcome::Kept(_)),
            "harm {n}: {databases:?}"
        );
        assert_kept(&dir, &databases, &expected);
        drop(databases);
        // The next start tries again.
        let databases = open(&dir.0, &key()).expect("it opens");
        assert!(
            matches!(outcome(&databases), Outcome::Encrypted),
            "harm {n}"
        );
        assert_encrypted(&dir, &expected);
    }
}

#[test]
fn a_database_that_is_gone_is_not_made_anew() {
    let dir = Dir::new();
    std::fs::write(dir.copy(), b"all that is left").expect("a copy is there");
    for _start in 0..2 {
        let databases = open(&dir.0, &key()).expect("the directory is read");
        assert!(matches!(outcome(&databases), Outcome::Shut(_)));
        assert_refused(&dir.file());
        // SQLite makes the file before it asks for the key.
        assert_eq!(seen(&dir.file()), FileSeen::Empty);
        assert_eq!(beside(&dir.copy()), Beside::Filled);
    }
}

#[test]
fn every_database_of_a_directory_is_moved_and_nothing_else() {
    let dir = Dir::new();
    let files = ["matrix-sdk-crypto.sqlite3", "matrix-sdk-state.sqlite3"];
    for file in files {
        make_plain(&dir.0.join(file), 10);
    }
    std::fs::write(dir.0.join("other.bin"), b"SQLite format 3\0 but not ours").expect("written");
    let databases = open(&dir.0, &key()).expect("it opens");
    let moved: Vec<_> = moved(&databases).iter().map(|moved| &moved.file).collect();
    assert_eq!(moved, files);
    for file in files {
        assert_eq!(seen(&dir.0.join(file)), FileSeen::Other);
    }
    assert_eq!(seen(&dir.0.join("other.bin")), FileSeen::Plain);
}

const STEPS: &[Step] = &[
    Step::Held,
    Step::Copied,
    Step::ReadBack,
    Step::Flushed,
    Step::Allowed,
    Step::Renamed,
    #[cfg(unix)]
    Step::Wiped,
];

/// Runs one of the `child_` tests below in a process of its own.
fn child(test: &str, dir: &Dir, stop: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().expect("the tests have a name"));
    command
        .args(["--exact", "--ignored", "--nocapture"])
        .arg(format!("sealing::tests::{test}"))
        .env(DIR_VAR, &dir.0)
        .env(STOP_VAR, stop)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command
}

/// Waits until the child says that it is where the test wants it. Its output
/// is to be kept until it ends, which it could not write otherwise.
fn wait_ready(child: &mut Child) -> BufReader<ChildStdout> {
    let mut out = BufReader::new(child.stdout.take().expect("the output is piped"));
    let ready = out
        .by_ref()
        .lines()
        .any(|line| line.is_ok_and(|line| line.contains("ready")));
    assert!(ready, "the child never got there");
    out
}

/// Whatever a stopped move left, the name holds all of the original, and the
/// next start finishes the work.
fn assert_recovers(dir: &Dir, expected: &[String], when: &str) {
    match seen(&dir.file()) {
        FileSeen::Plain => assert_eq!(dump_plain(&dir.file()), expected, "{when}"),
        FileSeen::Other => {}
        other => panic!("{when}: the database is {other:?}"),
    }
    let databases = open(&dir.0, &key()).expect("it opens");
    for moved in moved(&databases) {
        assert!(matches!(moved.outcome, Outcome::Encrypted), "{when}");
    }
    assert_eq!(beside(&dir.copy()), Beside::Absent, "{when}");
    assert_encrypted(dir, expected);
}

#[test]
#[ignore = "run by a_process_that_dies_at_any_step_loses_nothing"]
fn child_dies_at_a_step() {
    let dir = PathBuf::from(std::env::var_os(DIR_VAR).expect("told the directory"));
    let stop = std::env::var(STOP_VAR).expect("told the step");
    let databases = crate::open(&dir, &key()).expect("it opens");
    let _moved = move_all_watched(&dir, &databases.real, &key(), &mut |step| {
        if format!("{step:?}") == stop {
            // No destructor runs, and no buffer is written.
            std::process::abort();
        }
    });
}

#[test]
fn a_process_that_dies_at_any_step_loses_nothing() {
    for step in STEPS {
        let dir = Dir::new();
        make_plain(&dir.file(), 300);
        let expected = dump_plain(&dir.file());
        let when = format!("{step:?}");
        let ended = child("child_dies_at_a_step", &dir, &when)
            .status()
            .expect("the child runs");
        assert!(!ended.success(), "{when}: the child did not die");
        let renamed = matches!(step, Step::Renamed) || cfg!(unix) && when == "Wiped";
        let expected_now = if renamed {
            FileSeen::Other
        } else {
            FileSeen::Plain
        };
        assert_eq!(seen(&dir.file()), expected_now, "{when}");
        assert_recovers(&dir, &expected, &when);
    }
}

#[test]
#[ignore = "run by a_process_killed_at_any_moment_loses_nothing"]
fn child_moves() {
    let dir = PathBuf::from(std::env::var_os(DIR_VAR).expect("told the directory"));
    println!("ready");
    let databases = open(&dir, &key()).expect("it opens");
    assert!(matches!(outcome(&databases), Outcome::Encrypted));
}

#[test]
fn a_process_killed_at_any_moment_loses_nothing() {
    let model = Dir::new();
    make_plain(&model.file(), 8000);
    let expected = dump_plain(&model.file());
    let fresh = || {
        let dir = Dir::new();
        for suffix in ["", "-wal"] {
            std::fs::copy(
                suffixed(&model.file(), suffix),
                suffixed(&dir.file(), suffix),
            )
            .expect("the database is copied");
        }
        dir
    };
    // How long a whole move takes here, to spread the kills over it.
    let dir = fresh();
    let mut whole = child("child_moves", &dir, "").spawn().expect("it runs");
    let _out = wait_ready(&mut whole);
    let start = Instant::now();
    assert!(whole.wait().expect("it ends").success());
    let long = start.elapsed();
    assert_recovers(&dir, &expected, "a whole move");
    for part in 0..16 {
        let dir = fresh();
        let mut moving = child("child_moves", &dir, "").spawn().expect("it runs");
        let _out = wait_ready(&mut moving);
        std::thread::park_timeout(long * part / 15);
        moving.kill().expect("it is killed");
        moving.wait().expect("it ends");
        assert_recovers(&dir, &expected, &format!("killed at {part} of 15"));
    }
}

#[test]
#[ignore = "run by a_database_another_process_has_open_stays_as_it_is"]
fn child_holds() {
    let dir = PathBuf::from(std::env::var_os(DIR_VAR).expect("told the directory"));
    let _held = connect(&dir.join(FILE)).expect("it opens");
    println!("ready");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).expect("told to end");
}

#[test]
fn a_database_another_process_has_open_stays_as_it_is() {
    let dir = Dir::new();
    make_plain(&dir.file(), 50);
    let expected = dump_plain(&dir.file());
    let mut holder = child("child_holds", &dir, "").spawn().expect("it runs");
    let _out = wait_ready(&mut holder);
    let databases = open(&dir.0, &key()).expect("the directory is read");
    assert_kept(&dir, &databases, &expected);
    drop(databases);
    // Ends the holder's input.
    drop(holder.stdin.take());
    assert!(holder.wait().expect("it ends").success());
    let databases = open(&dir.0, &key()).expect("it opens");
    assert!(matches!(outcome(&databases), Outcome::Encrypted));
    assert_encrypted(&dir, &expected);
}

#[test]
#[ignore = "run by a_full_disk_changes_nothing"]
fn child_has_no_room() {
    // The parent's directory, which the parent removes.
    let dir = std::mem::ManuallyDrop::new(Dir(PathBuf::from(
        std::env::var_os(DIR_VAR).expect("told the directory"),
    )));
    let databases = open(&dir.0, &key()).expect("the directory is read");
    assert!(matches!(outcome(&databases), Outcome::Kept(_)));
    assert_eq!(beside(&dir.copy()), Beside::Absent);
}

/// A limit on how long a file may get stands in for the disk that is full: to
/// SQLite both are a write that fails.
#[cfg(unix)]
#[test]
fn a_full_disk_changes_nothing() {
    let dir = Dir::new();
    make_plain(&dir.file(), 3000);
    let expected = dump_plain(&dir.file());
    let length = std::fs::metadata(dir.file()).expect("it is there").len();
    assert!(length > 1024 * 1024, "the copy would fit");
    let ended = Command::new("sh")
        .arg("-c")
        // In blocks of 512 bytes. The signal the limit sends would end the
        // process.
        .arg("trap '' XFSZ; ulimit -f 512; exec \"$0\" --exact --ignored \"$1\"")
        .arg(std::env::current_exe().expect("the tests have a name"))
        .arg("sealing::tests::child_has_no_room")
        .env(DIR_VAR, &dir.0)
        .output()
        .expect("the child runs");
    assert!(ended.status.success(), "{ended:?}");
    assert_eq!(seen(&dir.file()), FileSeen::Plain);
    assert_eq!(dump_plain(&dir.file()), expected);
    assert_recovers(&dir, &expected, "with room again");
}

#[test]
fn a_disk_that_refuses_a_flush_keeps_what_is_sure() {
    // From which step on the disk refuses, and whether the copy has the name.
    for (from, renamed) in [
        (Step::ReadBack, false),
        (Step::Flushed, false),
        (Step::Allowed, true),
    ] {
        let dir = Dir::new();
        make_plain(&dir.file(), 50);
        let expected = dump_plain(&dir.file());
        let databases = open_watched(&dir, &mut |step| {
            if step == from {
                FLUSHES.set(false);
            }
        });
        FLUSHES.set(true);
        if renamed {
            // The rename may still be undone, so nothing is written yet.
            assert!(
                matches!(outcome(&databases), Outcome::Shut(Some(_))),
                "{databases:?}"
            );
            assert_eq!(seen(&dir.file()), FileSeen::Other);
            assert_refused(&dir.file());
        } else {
            assert_kept(&dir, &databases, &expected);
        }
        drop(databases);
        assert_recovers(&dir, &expected, "the disk works again");
    }
}

#[test]
fn a_directory_that_cannot_be_locked_is_used_as_it_is() {
    let dir = Dir::new();
    make_plain(&dir.file(), 50);
    let expected = dump_plain(&dir.file());
    // Nothing can be created under the name of the lock.
    let lock = dir.0.join("moving.lock");
    std::fs::create_dir(&lock).expect("a directory is made");
    let databases = open(&dir.0, &key()).expect("the directory is read");
    assert_kept(&dir, &databases, &expected);
    drop(databases);
    std::fs::remove_dir(&lock).expect("it goes");
    assert_recovers(&dir, &expected, "it can be locked again");
}

#[test]
fn no_error_repeats_the_key() {
    let dir = Dir::new();
    make_plain(&dir.file(), 5);
    let databases = open_watched(&dir, &mut |step| {
        if step == Step::Held {
            // Where the copy is to be written, so that SQLite cannot.
            std::fs::create_dir(dir.copy()).expect("a directory is made");
        }
    });
    let Outcome::Kept(error) = outcome(&databases) else {
        panic!("{databases:?}");
    };
    assert_eq!(error.word(), "copied");
    assert_ne!(error.code(), 0);
    let start = key().0.first_chunk().copied().map(u32::from_be_bytes);
    let hex = format!("{:08x}", start.expect("a key is longer"));
    let told = format!("{databases:?} {error}").to_lowercase();
    assert!(!told.contains("raw:") && !told.contains(&hex));
    std::fs::remove_dir(dir.copy()).expect("it goes");
}

#[test]
fn every_holder_hears_what_became_of_the_databases() {
    let dir = Dir::new();
    make_plain(&dir.file(), 2000);
    let first = crate::open(&dir.0, &key()).expect("it opens");
    let second = crate::open(&dir.0, &key()).expect("it opens twice");
    std::thread::scope(|threads| {
        for holder in [&first, &second] {
            threads.spawn(|| {
                assert!(matches!(outcome(holder), Outcome::Encrypted));
                connect(&dir.file()).expect("it opens at once");
            });
        }
    });
}

#[test]
#[ignore = "run by no_other_process_reaches_the_original_while_it_moves"]
fn child_writes() {
    let path = PathBuf::from(std::env::var_os(DIR_VAR).expect("told the directory")).join(FILE);
    // A kyubi before this one, which waits for nobody here.
    let db = Connection::open(path).expect("SQLite opens it");
    db.busy_timeout(Duration::ZERO).expect("no waiting");
    for sql in ["SELECT count(*) FROM kv", "DELETE FROM kv"] {
        let refused = db.execute_batch(sql).expect_err("it is held");
        assert_eq!(
            refused.sqlite_error_code(),
            Some(rusqlite::ErrorCode::DatabaseBusy)
        );
    }
}

#[test]
fn no_other_process_reaches_the_original_while_it_moves() {
    let dir = Dir::new();
    make_plain(&dir.file(), 50);
    let expected = dump_plain(&dir.file());
    let databases = open_watched(&dir, &mut |step| {
        if matches!(
            step,
            Step::Held | Step::Copied | Step::ReadBack | Step::Flushed | Step::Allowed
        ) {
            let ended = child("child_writes", &dir, "").output().expect("it runs");
            assert!(ended.status.success(), "at {step:?}: {ended:?}");
        }
    });
    assert!(matches!(outcome(&databases), Outcome::Encrypted));
    assert_encrypted(&dir, &expected);
}
