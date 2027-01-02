// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The index's database (D890): one SQLite file beside the event cache's,
//! encrypted page by page under the account's key as every other database of
//! the account is (D630, `kyubi_sqlite`).
//!
//! `words` is a full-text index of three-letter runs over the folded texts of
//! `message`. It holds no text of its own, so taking a message out needs the
//! text it was put in with, which [`fold`](super::content::fold) makes again.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use kyubi_core::history::Cover;
use kyubi_core::history::shared::older_part;
use kyubi_core::map_view::is_to_people;
use kyubi_core::message_index::{
    Held, Kind, Sent, edit_may_change, event_step, reads_again, starts_over,
};
use kyubi_core::message_search::{
    EditSeen, Hit, Stretch, hit_put, lookups, message_wanted, standing_edit,
};
use matrix_sdk::ruma::{EventId, OwnedEventId, OwnedRoomId, OwnedUserId, RoomId};
use rusqlite::{Connection, OptionalExtension as _, Result, Row, params};

use super::super::search::{HAS_LINK, Has, RESULTS};
use super::content::{Entry, Says, fold, fold_into};
use super::lines::{Holds, Lent};

/// The index's file, in the account's cache directory.
pub(in crate::account) const FILE: &str = "messages.sqlite3";

/// The note beside it that the index may lack what it does not know of: some
/// was stored while it could not be written to. Holds [`ANEW`] when the
/// index was found damaged, and nothing otherwise.
const BEHIND: &str = "messages.behind";

const ANEW: &str = "anew";

/// Raised whenever the tables change, or what a message is read as. An index
/// of another layout gives way to an empty one, and what was fetched into it
/// (D893) has to be fetched again: rather have [`open`] change the tables of
/// the one before.
const LAYOUT: u64 = 4;

/// How many runs of three letters a query is looked up by at most; more of
/// them rule out little more.
const LOOKUPS: usize = 32;

/// Up to how many rooms a search that no word narrows reads room by room;
/// for more, the whole index is read once from its start.
const FEW_ROOMS: usize = 8;

/// How many messages are looked through between two looks at whether the
/// search is still wanted.
const STOP_EVERY: usize = 256;

/// The version of Unicode that the words are folded by.
fn folding() -> u64 {
    let (major, minor, patch) = char::UNICODE_VERSION;
    (u64::from(major) << 16) | (u64::from(minor) << 8) | u64::from(patch)
}

const TABLES: &str = "
CREATE TABLE room (
    id INTEGER PRIMARY KEY,
    room TEXT NOT NULL UNIQUE,
    -- Whether every event stored before the index followed the room is read.
    whole INTEGER NOT NULL DEFAULT 0,
    -- Whether events may have been stored that the index does not hold.
    marked INTEGER NOT NULL DEFAULT 0,
    -- Raised when events were stored that nobody read, so that a reading
    -- under way does not count as whole.
    missed INTEGER NOT NULL DEFAULT 0,
    -- Whether the user wants nothing of it kept.
    off INTEGER NOT NULL DEFAULT 0,
    -- The number of its top line (`lines`), none while it is not followed;
    -- since when what arrives in it counts, whether the line has an event, and
    -- the line that the room's creation is in.
    line INTEGER,
    began INTEGER,
    -- Since when only what arrives is wanted of it: 0 where more or nothing is,
    -- none while its setting was never read.
    arriving INTEGER,
    noted INTEGER NOT NULL DEFAULT 0,
    created INTEGER,
    -- What is older than this moment was deleted (`limits`).
    cut INTEGER NOT NULL DEFAULT 0,
    -- Whether not every member could always read its history, and when a sync
    -- last brought something of it (D895).
    closed INTEGER NOT NULL DEFAULT 0,
    synced INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE person (
    id INTEGER PRIMARY KEY,
    person TEXT NOT NULL UNIQUE
) STRICT;
CREATE TABLE event (
    -- Never given twice: a search tells by it what came after it looked.
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    room INTEGER NOT NULL,
    event TEXT NOT NULL,
    held INTEGER NOT NULL,
    -- The line it came in; none for one that came another way.
    line INTEGER,
    UNIQUE (room, event)
) STRICT;
CREATE INDEX event_unreadable ON event (room) WHERE held = 1;
CREATE TABLE message (
    id INTEGER PRIMARY KEY,
    room INTEGER NOT NULL,
    time INTEGER NOT NULL,
    sender INTEGER NOT NULL,
    kind INTEGER NOT NULL,
    encrypted INTEGER NOT NULL,
    -- What stands: the message's own text, or its edit's.
    has INTEGER,
    text TEXT NOT NULL,
    -- The message's own, while an edit stands.
    own_has INTEGER,
    own_text TEXT
) STRICT;
CREATE INDEX message_room ON message (room, time, sender);
CREATE TABLE edit (
    id INTEGER PRIMARY KEY,
    room INTEGER NOT NULL,
    target TEXT NOT NULL,
    time INTEGER NOT NULL,
    sender INTEGER NOT NULL,
    kind INTEGER NOT NULL,
    encrypted INTEGER NOT NULL,
    has INTEGER,
    -- None where it cannot be read.
    text TEXT
) STRICT;
CREATE INDEX edit_target ON edit (room, target);
CREATE VIRTUAL TABLE words USING fts5 (
    text, content = 'message', content_rowid = 'id', columnsize = 0,
    detail = none, tokenize = 'trigram case_sensitive 1'
);
INSERT INTO words (words, rank) VALUES ('secure-delete', 1);
";

/// Whom a message is to: those it mentions, and who wrote what it answers.
/// Came after the other tables, so an index made before is given them when it
/// is opened ([`add_talk`]). They go with the message, whoever deletes it.
const TALK: &str = "
CREATE TABLE mention (
    message INTEGER NOT NULL,
    person INTEGER NOT NULL,
    PRIMARY KEY (message, person)
) STRICT, WITHOUT ROWID;
CREATE TABLE answer (
    message INTEGER PRIMARY KEY,
    target TEXT NOT NULL
) STRICT;
CREATE TRIGGER message_gone AFTER DELETE ON message BEGIN
    DELETE FROM mention WHERE message = OLD.id;
    DELETE FROM answer WHERE message = OLD.id;
END;
";

/// Opens a connection to the index at `path`. Every one is given its key as
/// it opens (`kyubi_sqlite`).
pub(super) fn connect(path: &Path) -> Result<Connection> {
    let connection = Connection::open(path)?;
    connection.busy_timeout(std::time::Duration::from_secs(10))?;
    // What SQLite would put into a temporary file stays in memory.
    connection.pragma_update(None, "temp_store", "MEMORY")?;
    // What is deleted is overwritten.
    connection.pragma_update(None, "secure_delete", "ON")?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(connection)
}

/// How an index was opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Opened {
    /// It is the one kept.
    Kept,
    /// There was none.
    New,
    /// The one kept was of another version, or could not be read, and gave
    /// way to an empty one.
    Anew,
}

/// Notes beside the index in `dir` that every room has to be read again at
/// the next start, or that the index has to be made anew.
pub(super) fn note_behind(dir: &Path, anew: bool) -> io::Result<()> {
    let path = dir.join(BEHIND);
    if !anew && path.exists() {
        return Ok(());
    }
    let mut note = std::fs::File::create(path)?;
    if anew {
        note.write_all(ANEW.as_bytes())?;
    }
    note.sync_all()
}

/// Whether an error says that the index is damaged, rather than that it
/// cannot be used just now: a full disk, or another program that holds it.
pub(super) fn is_damage(error: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    matches!(
        error.sqlite_error_code(),
        Some(DatabaseCorrupt | NotADatabase)
    )
}

/// Whether an error at reading the version says that there is none: a damaged
/// file, one without the table or its row, or one with something else there.
fn is_without_version(error: &rusqlite::Error) -> bool {
    is_damage(error)
        || matches!(
            error.sqlite_error_code(),
            // SQLite's for a table that is not there.
            Some(rusqlite::ErrorCode::Unknown) | None
        )
}

/// Opens the index in `dir`, making it anew where the core says so (MI-7).
/// One that cannot be opened just now is left as it is.
pub(super) fn open(dir: &Path) -> Result<(Connection, Opened)> {
    let path = dir.join(FILE);
    let behind = dir.join(BEHIND);
    // One that cannot be read counts as one that says less.
    let noted = behind
        .exists()
        .then(|| std::fs::read(&behind).unwrap_or_default());
    let was_there = path.exists();
    if was_there && noted.as_deref() != Some(ANEW.as_bytes()) {
        let kept = connect(&path).and_then(|connection| {
            let kept: i64 =
                connection.query_row("SELECT version FROM meta", [], |row| row.get(0))?;
            Ok((connection, kept))
        });
        // A database that cannot be read has no version.
        let (connection, kept) = match kept {
            Ok((connection, kept)) => (Some(connection), u64::try_from(kept).ok()),
            Err(error) if is_without_version(&error) => (None, None),
            Err(error) => return Err(error),
        };
        if !starts_over(LAYOUT, kept)
            && let Some(mut connection) = connection
        {
            fold_again(&mut connection)?;
            add_talk(&mut connection)?;
            if noted.is_some() {
                on_disk(&connection, |connection| {
                    connection.execute("UPDATE room SET whole = 0, missed = missed + 1", [])?;
                    // Nor did it hear of the syncs.
                    connection.execute("UPDATE history SET orderly = 0", [])
                })?;
                note_done(&behind)?;
            }
            return Ok((connection, Opened::Kept));
        }
    }
    for file in files(&path) {
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                return Err(rusqlite::Error::InvalidPath(PathBuf::from(FILE)));
            }
            _ => {}
        }
    }
    let mut connection = connect(&path)?;
    // What is deleted can be given back to the disk (`limits::give_back`).
    // It only holds for a file that has no table yet.
    connection.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM")?;
    let making = connection.transaction()?;
    making.execute_batch(TABLES)?;
    making.execute_batch(TALK)?;
    making.execute_batch(super::lines::TABLES)?;
    // Last, so that an index half made has no version.
    making.execute_batch(
        "CREATE TABLE meta (version INTEGER NOT NULL, folded INTEGER NOT NULL) STRICT",
    )?;
    making.execute(
        "INSERT INTO meta (version, folded) VALUES (?1, ?2)",
        [number(LAYOUT), number(folding())],
    )?;
    making.commit()?;
    // An empty index has every room read.
    note_done(&behind)?;
    let opened = if was_there { Opened::Anew } else { Opened::New };
    Ok((connection, opened))
}

/// Makes the words anew from the texts where another version of Unicode folded
/// them: the texts of what was fetched are nowhere else on this computer.
fn fold_again(connection: &mut Connection) -> Result<()> {
    let folded: i64 = connection.query_row("SELECT folded FROM meta", [], |row| row.get(0))?;
    if folded == number(folding()) {
        return Ok(());
    }
    let work = connection.transaction()?;
    work.execute("INSERT INTO words (words) VALUES ('delete-all')", [])?;
    {
        let mut texts = work.prepare("SELECT id, text FROM message")?;
        let mut rows = texts.query([])?;
        while let Some(row) = rows.next()? {
            words_in(&work, row.get(0)?, row.get_ref(1)?.as_str()?)?;
        }
    }
    work.execute("UPDATE meta SET folded = ?1", [number(folding())])?;
    work.commit()
}

/// Gives an index made before them the tables of whom messages are to, and has
/// every room read once more for it: what the event cache still has of a room
/// says it, and the index alone doesn't.
fn add_talk(connection: &mut Connection) -> Result<()> {
    let there: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'message_gone')",
        [],
        |row| row.get(0),
    )?;
    if there {
        return Ok(());
    }
    let work = connection.transaction()?;
    work.execute_batch(TALK)?;
    work.execute("UPDATE room SET whole = 0, missed = missed + 1", [])?;
    work.commit()
}

/// Takes the note away once what it asked for is done. One that stays only
/// has the rooms read once more, but would have an index made anew for ever.
fn note_done(behind: &Path) -> Result<()> {
    match std::fs::remove_file(behind) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            Err(rusqlite::Error::InvalidPath(PathBuf::from(BEHIND)))
        }
        _ => Ok(()),
    }
}

/// Runs `work`, whose changes are on the disk once this returns, whatever
/// happens to the computer then.
pub(super) fn on_disk<T>(
    connection: &Connection,
    work: impl FnOnce(&Connection) -> Result<T>,
) -> Result<T> {
    connection.pragma_update(None, "synchronous", "FULL")?;
    let done = work(connection);
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    done
}

/// The database at `path`, and the files SQLite keeps beside it.
pub(super) fn files(path: &Path) -> [PathBuf; 3] {
    ["", "-wal", "-shm"].map(|end| {
        let mut file = path.as_os_str().to_owned();
        file.push(end);
        PathBuf::from(file)
    })
}

/// A number as SQLite keeps it. None here comes near its greatest.
pub(super) fn number(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(super) fn whole_number(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

const fn held_number(held: Held) -> i64 {
    match held {
        Held::Nothing => 0,
        Held::Unreadable => 1,
        Held::Read => 2,
        Held::Gone => 3,
    }
}

/// What a number of the table says. One it never wrote counts as deleted: it
/// can then bring nothing back.
const fn held_of(number: i64) -> Held {
    match number {
        0 => Held::Nothing,
        1 => Held::Unreadable,
        2 => Held::Read,
        _ => Held::Gone,
    }
}

const fn kind_number(kind: Kind) -> i64 {
    match kind {
        Kind::Message => 0,
        Kind::Sticker => 1,
        Kind::Poll => 2,
    }
}

const fn kind_of(number: i64) -> Kind {
    match number {
        1 => Kind::Sticker,
        2 => Kind::Poll,
        _ => Kind::Message,
    }
}

const fn has_number(has: Has) -> i64 {
    match has {
        Has::Image => 1,
        Has::Video => 2,
        Has::Audio => 3,
        Has::File => 4,
        Has::Poll => 5,
        Has::Sticker => 6,
    }
}

const fn has_of(number: i64) -> Option<Has> {
    match number {
        1 => Some(Has::Image),
        2 => Some(Has::Video),
        3 => Some(Has::Audio),
        4 => Some(Has::File),
        5 => Some(Has::Poll),
        6 => Some(Has::Sticker),
        _ => None,
    }
}

/// The rooms the index holds whole. The others are to be read, and those
/// whose last writes may be missing are among them from now on (MI-6).
pub(super) fn whole_rooms(connection: &mut Connection) -> Result<HashSet<OwnedRoomId>> {
    let work = connection.transaction()?;
    let mut whole = HashSet::new();
    {
        let mut rooms = work.prepare("SELECT id, room, whole, marked FROM room")?;
        let mut rows = rooms.query([])?;
        while let Some(row) = rows.next()? {
            if reads_again(row.get(2)?, row.get(3)?) {
                work.prepare_cached("UPDATE room SET whole = 0, marked = 0 WHERE id = ?1")?
                    .execute([row.get::<_, i64>(0)?])?;
            } else if let Ok(room) = RoomId::parse(row.get::<_, String>(1)?) {
                whole.insert(room);
            }
        }
    }
    work.commit()?;
    Ok(whole)
}

/// Marks `room` as one whose stored events the index may not all hold. On
/// disk once this returns.
pub(super) fn mark(connection: &Connection, room: &RoomId) -> Result<()> {
    on_disk(connection, |connection| {
        connection
            .prepare_cached(
                "INSERT INTO room (room, marked) VALUES (?1, 1)
                 ON CONFLICT (room) DO UPDATE SET marked = 1",
            )?
            .execute([room.as_str()])
            .map(|_rows| ())
    })
}

/// Takes the marks of `rooms` away again.
pub(super) fn unmark(connection: &mut Connection, rooms: &[OwnedRoomId]) -> Result<()> {
    let work = connection.transaction()?;
    for room in rooms {
        work.prepare_cached("UPDATE room SET marked = 0 WHERE room = ?1")?
            .execute([room.as_str()])?;
    }
    work.commit()
}

/// Has the stored events of `room` read again at the next start: some were
/// stored, or are about to be, while nobody follows the event cache. On disk
/// once this returns.
pub(super) fn miss(connection: &Connection, room: &RoomId) -> Result<()> {
    on_disk(connection, |connection| {
        connection
            .prepare_cached(
                "INSERT INTO room (room) VALUES (?1)
                 ON CONFLICT (room) DO UPDATE SET whole = 0, missed = missed + 1",
            )?
            .execute([room.as_str()])
            .map(|_rows| ())
    })
}

/// How often events of `room` were missed; asked before its stored events
/// are read, for [`read_whole`].
pub(super) fn missed(connection: &Connection, room: &RoomId) -> Result<i64> {
    let id = room_id(connection, room)?;
    connection.query_row("SELECT missed FROM room WHERE id = ?1", [id], |row| {
        row.get(0)
    })
}

/// Notes that every stored event of `room` was read, unless some were missed
/// since [`missed`] answered `missed`.
pub(super) fn read_whole(connection: &Connection, room: &RoomId, missed: i64) -> Result<bool> {
    let rows = connection
        .prepare_cached("UPDATE room SET whole = 1 WHERE room = ?1 AND missed = ?2")?
        .execute(params![room.as_str(), missed])?;
    Ok(rows == 1)
}

pub(super) fn room_id(connection: &Connection, room: &RoomId) -> Result<i64> {
    let known = known_room(connection, room)?;
    if let Some(id) = known {
        return Ok(id);
    }
    connection
        .prepare_cached("INSERT INTO room (room) VALUES (?1)")?
        .insert([room.as_str()])
}

pub(super) fn known_room(connection: &Connection, room: &RoomId) -> Result<Option<i64>> {
    connection
        .prepare_cached("SELECT id FROM room WHERE room = ?1")?
        .query_row([room.as_str()], |row| row.get(0))
        .optional()
}

fn known_person(connection: &Connection, person: &str) -> Result<Option<i64>> {
    connection
        .prepare_cached("SELECT id FROM person WHERE person = ?1")?
        .query_row([person], |row| row.get(0))
        .optional()
}

fn person_id(connection: &Connection, person: &str) -> Result<i64> {
    if let Some(id) = known_person(connection, person)? {
        return Ok(id);
    }
    connection
        .prepare_cached("INSERT INTO person (person) VALUES (?1)")?
        .insert([person])
}

/// What taking events in changed of a room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Change {
    /// Whether anything did.
    pub any: bool,
    /// How many messages were added that the index did not hold.
    pub added: u64,
}

/// Takes events of `room` in, all or none of them.
pub(super) fn take_in(
    connection: &mut Connection,
    room: &RoomId,
    entries: &[Entry],
) -> Result<Change> {
    let work = connection.transaction()?;
    let mut change = Change::default();
    if !super::lines::is_off(&work, room)? {
        let id = room_id(&work, room)?;
        take_all(&work, id, entries, &mut change)?;
    }
    work.commit()?;
    Ok(change)
}

/// Takes events of `room` in, in the transaction of `work`.
pub(super) fn take_all(
    work: &Connection,
    room: i64,
    entries: &[Entry],
    change: &mut Change,
) -> Result<()> {
    entries
        .iter()
        .try_for_each(|entry| take(work, room, entry, change))
}

/// Lets go of all that the index holds of `room`, overwritten, but for the
/// words of many messages, which the next merge leaves out (`limits`).
pub(super) fn empty(work: &Connection, room: i64) -> Result<()> {
    let messages: i64 = work.query_row(
        "SELECT count(*) FROM message WHERE room = ?1",
        [room],
        |row| row.get(0),
    )?;
    super::limits::words_go(work, whole_number(messages), || {
        let mut texts = work.prepare("SELECT id, text FROM message WHERE room = ?1")?;
        let mut rows = texts.query([room])?;
        while let Some(row) = rows.next()? {
            words_out(work, row.get(0)?, row.get_ref(1)?.as_str()?)?;
        }
        Ok(())
    })?;
    for table in ["message", "edit", "event"] {
        work.execute(&format!("DELETE FROM {table} WHERE room = ?1"), [room])?;
    }
    Ok(())
}

fn take(work: &Connection, room: i64, entry: &Entry, change: &mut Change) -> Result<()> {
    let name = entry.event.as_str();
    let kept: Option<(i64, i64)> = work
        .prepare_cached("SELECT id, held FROM event WHERE room = ?1 AND event = ?2")?
        .query_row(params![room, name], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let held = kept.map_or(Held::Nothing, |(_, held)| held_of(held));
    let Some(next) = event_step(held, entry.seen) else {
        // Held since before the index kept whom a message is to.
        return match (kept, held, &entry.says) {
            (Some((id, _)), Held::Read, Some(says)) if says.edits.is_none() => {
                add_address(work, id, says)
            }
            _ => Ok(()),
        };
    };
    change.any = true;
    let id = if let Some((id, _)) = kept {
        work.prepare_cached("UPDATE event SET held = ?2 WHERE id = ?1")?
            .execute(params![id, held_number(next)])?;
        id
    } else {
        work.prepare_cached("INSERT INTO event (room, event, held) VALUES (?1, ?2, ?3)")?
            .insert(params![room, name, held_number(next)])?
    };
    if matches!(next, Held::Read | Held::Gone) {
        work.prepare_cached("DELETE FROM locked WHERE id = ?1")?
            .execute([id])?;
    }
    match (next, &entry.says) {
        (Held::Gone, _) => forget(work, room, id, name),
        (Held::Read, Some(says)) => match &says.edits {
            None => {
                add_message(work, room, id, says)?;
                change.added += 1;
                stand(work, room, id, name)
            }
            Some(target) => add_edit(work, room, id, target, says),
        },
        _ => Ok(()),
    }
}

/// Deletes what a deleted event said: a message with its edits, or an edit,
/// whose message then stands without it.
fn forget(work: &Connection, room: i64, id: i64, name: &str) -> Result<()> {
    let text: Option<String> = work
        .prepare_cached("DELETE FROM message WHERE id = ?1 RETURNING text")?
        .query_row([id], |row| row.get(0))
        .optional()?;
    if let Some(text) = text {
        words_out(work, id, &text)?;
    }
    work.prepare_cached("DELETE FROM edit WHERE room = ?1 AND target = ?2")?
        .execute(params![room, name])?;
    let target: Option<String> = work
        .prepare_cached("DELETE FROM edit WHERE id = ?1 RETURNING target")?
        .query_row([id], |row| row.get(0))
        .optional()?;
    match target {
        Some(target) => stand_named(work, room, &target),
        None => Ok(()),
    }
}

fn add_message(work: &Connection, room: i64, id: i64, says: &Says) -> Result<()> {
    // A message always has content; see `content::entry`.
    let (text, has) = match &says.content {
        Some((text, has)) => (text.as_str(), *has),
        None => ("", None),
    };
    work.prepare_cached(
        "INSERT INTO message (id, room, time, sender, kind, encrypted, has, text)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![
        id,
        room,
        number(says.time),
        person_id(work, says.sender.as_str())?,
        kind_number(says.kind),
        says.encrypted,
        has.map(has_number),
        text,
    ])?;
    add_address(work, id, says)?;
    words_in(work, id, text)
}

/// Notes whom the message `id` is to.
fn add_address(work: &Connection, id: i64, says: &Says) -> Result<()> {
    if let Some(target) = &says.answers {
        work.prepare_cached("INSERT OR IGNORE INTO answer (message, target) VALUES (?1, ?2)")?
            .execute(params![id, target.as_str()])?;
    }
    if !is_to_people(says.mentions.len()) {
        return Ok(());
    }
    for person in &says.mentions {
        work.prepare_cached("INSERT OR IGNORE INTO mention (message, person) VALUES (?1, ?2)")?
            .execute(params![id, person_id(work, person.as_str())?])?;
    }
    Ok(())
}

fn add_edit(work: &Connection, room: i64, id: i64, target: &EventId, says: &Says) -> Result<()> {
    // What an edit of a deleted message says is not kept.
    let target_held: Option<i64> = work
        .prepare_cached("SELECT held FROM event WHERE room = ?1 AND event = ?2")?
        .query_row(params![room, target.as_str()], |row| row.get(0))
        .optional()?;
    if target_held.is_some_and(|held| held_of(held) == Held::Gone) {
        return Ok(());
    }
    work.prepare_cached(
        "INSERT INTO edit (id, room, target, time, sender, kind, encrypted, has, text)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?
    .execute(params![
        id,
        room,
        target.as_str(),
        number(says.time),
        person_id(work, says.sender.as_str())?,
        kind_number(says.kind),
        says.encrypted,
        says.content
            .as_ref()
            .and_then(|(_, has)| has.map(has_number)),
        says.content.as_ref().map(|(text, _)| text.as_str()),
    ])?;
    stand_named(work, room, target.as_str())
}

/// Puts what the message `name` says now in place, if the index holds it.
fn stand_named(work: &Connection, room: i64, name: &str) -> Result<()> {
    let id: Option<i64> = work
        .prepare_cached("SELECT id FROM event WHERE room = ?1 AND event = ?2")?
        .query_row(params![room, name], |row| row.get(0))
        .optional()?;
    match id {
        Some(id) => stand(work, room, id, name),
        None => Ok(()),
    }
}

/// A message as it is kept.
struct Kept {
    sent: Sent,
    has: Option<i64>,
    text: String,
    own_has: Option<i64>,
    own_text: Option<String>,
}

fn sent(row: &Row<'_>) -> Result<Sent> {
    Ok(Sent {
        sender: whole_number(row.get(0)?),
        kind: kind_of(row.get(1)?),
        encrypted: row.get(2)?,
    })
}

/// Puts the text of the message `id` in place that stands: its standing
/// edit's (MI-3, MS-9), or its own.
fn stand(work: &Connection, room: i64, id: i64, name: &str) -> Result<()> {
    let kept: Option<Kept> = work
        .prepare_cached(
            "SELECT sender, kind, encrypted, has, text, own_has, own_text
             FROM message WHERE id = ?1",
        )?
        .query_row([id], |row| {
            Ok(Kept {
                sent: sent(row)?,
                has: row.get(3)?,
                text: row.get(4)?,
                own_has: row.get(5)?,
                own_text: row.get(6)?,
            })
        })
        .optional()?;
    let Some(kept) = kept else {
        return Ok(());
    };
    // Of edits with one time the greatest event ID stands, which is the
    // spec's rule and the last listed here: text is sorted by its bytes.
    let mut edits: Vec<(EditSeen, Option<i64>, Option<String>)> = work
        .prepare_cached(
            "SELECT edit.sender, edit.kind, edit.encrypted, edit.time, edit.has, edit.text
             FROM edit JOIN event ON event.id = edit.id
             WHERE edit.room = ?1 AND edit.target = ?2 ORDER BY event.event",
        )?
        .query_map(params![room, name], |row| {
            let text: Option<String> = row.get(5)?;
            Ok((
                EditSeen {
                    valid: edit_may_change(kept.sent, sent(row)?, text.is_some()),
                    time: whole_number(row.get(3)?),
                },
                row.get(4)?,
                text,
            ))
        })?
        .collect::<Result<_>>()?;
    let seen: Vec<EditSeen> = edits.iter().map(|(seen, _, _)| *seen).collect();
    let standing = standing_edit(&seen).map(|at| edits.swap_remove(at));
    let (own_has, own_text) = match kept.own_text {
        Some(own) => (kept.own_has, own),
        None => (kept.has, kept.text.clone()),
    };
    let (has, text, own) = match standing {
        Some((_, has, Some(text))) => (has, text, Some((own_has, own_text))),
        _ => (own_has, own_text, None),
    };
    let (own_has, own_text) = own.unzip();
    work.prepare_cached(
        "UPDATE message SET has = ?2, text = ?3, own_has = ?4, own_text = ?5 WHERE id = ?1",
    )?
    .execute(params![id, has, text, own_has.flatten(), own_text])?;
    if text != kept.text {
        words_out(work, id, &kept.text)?;
        words_in(work, id, &text)?;
    }
    Ok(())
}

fn words_in(work: &Connection, id: i64, text: &str) -> Result<()> {
    work.prepare_cached("INSERT INTO words (rowid, text) VALUES (?1, ?2)")?
        .execute(params![id, folded_text(text)])
        .map(|_rows| ())
}

pub(super) fn words_out(work: &Connection, id: i64, text: &str) -> Result<()> {
    work.prepare_cached("INSERT INTO words (words, rowid, text) VALUES ('delete', ?1, ?2)")?
        .execute(params![id, folded_text(text)])
        .map(|_rows| ())
}

fn folded_text(text: &str) -> String {
    fold(text).into_iter().filter_map(char::from_u32).collect()
}

/// What a search asks the index for.
pub(in crate::account) struct Query {
    /// Where to look.
    pub rooms: Vec<OwnedRoomId>,
    pub asks: Asks,
    /// What to look for, with its case folded: what is left of the query
    /// without its words on where and when (MS-15).
    pub words: Vec<u32>,
    /// Whether those words narrow the search. Without a word to look for it
    /// then finds every message they leave in (MS-18).
    pub narrows: bool,
    /// The moments whose messages are looked through (MS-17).
    pub stretch: Stretch,
    /// The words `from:` finds each sender of a room by; empty for a query
    /// that asks for none (`reads_senders`, MS-14).
    pub senders: HashMap<(OwnedRoomId, OwnedUserId), Vec<Vec<u32>>>,
    /// Whom the account ignores: their messages are not looked through.
    pub ignored: Vec<OwnedUserId>,
}

/// Which account asks.
pub(in crate::account) enum Asks {
    /// The index's own. The rooms whose older messages another account keeps
    /// (D895), each with the moment before which this one would have deleted
    /// them: what is not here of them is answered too.
    Own(HashMap<OwnedRoomId, u64>),
    /// Another account of the profile, for which this one keeps those rooms.
    Other(HashMap<OwnedRoomId, Older>),
}

/// What an index cannot answer for of a room that another account keeps.
#[derive(Clone)]
pub(in crate::account) struct Older {
    /// The moments, in place of the query's.
    pub stretch: Stretch,
    /// The messages that it has of them all the same.
    pub known: HashSet<String>,
    /// Since when it has everything.
    pub cover: Cover,
    /// What its account would have deleted for its age.
    pub cut_ms: u64,
}

/// What an index holds of an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::account) struct Holding {
    /// Its number, which grows; 0 for one that is not here.
    pub id: i64,
    pub held: Held,
    /// The edits of it.
    pub edits: BTreeSet<String>,
    /// Whether no other account may be shown it ([`SHOWN`]).
    pub withheld: bool,
}

/// Which messages another account may be shown: such as were not sent
/// encrypted and came in a line, with all edits by who sent them.
const SHOWN: &str = "event.line IS NOT NULL AND NOT message.encrypted AND NOT EXISTS (
    SELECT 1 FROM edit JOIN event AS its ON its.id = edit.id
    WHERE edit.room = message.room AND edit.target = event.event
        AND edit.sender = message.sender AND (edit.encrypted OR its.line IS NULL))";

/// A message a search found.
pub(in crate::account) struct FoundRow {
    pub room: OwnedRoomId,
    pub event: OwnedEventId,
    pub sender: OwnedUserId,
    pub time: u64,
    pub has: Option<Has>,
    pub text: String,
}

/// What a search found, and through how much it looked.
#[derive(Default)]
pub(in crate::account) struct Looked {
    /// The newest found, the newest first, [`RESULTS`] at most.
    pub rows: Vec<FoundRow>,
    /// How many were found.
    pub found: usize,
    /// How many messages the rooms hold from the stretch looked through.
    pub looked: usize,
    /// When the oldest of those was sent.
    pub oldest: Option<u64>,
    /// How many events of the rooms cannot be read, whenever they were sent.
    pub unreadable: usize,
    /// How much of each of the query's rooms was here; none for another
    /// account.
    pub holds: Vec<Holds>,
    /// What another index is to be asked for.
    pub older: HashMap<OwnedRoomId, Older>,
    /// Since when the index has all of each room that another account asked
    /// for, and until when.
    pub lent: HashMap<OwnedRoomId, Lent>,
    /// The number of the last event that was here ([`Holding::id`]).
    pub last: i64,
    /// Whether something was missing that no line says so of.
    pub lacks: bool,
    /// Up to when the account's room list has heard of every room, with all
    /// of it taken in.
    pub heard_ms: u64,
}

/// The marks of a message, by who sent it to which room, what it has, and
/// whether it has a link: the same for many.
type Marks = HashMap<(i64, i64, Option<i64>, bool), Vec<Vec<u32>>>;

/// The candidates looked through so far.
struct Looking<'a> {
    query: &'a Query,
    rooms: &'a HashMap<i64, (OwnedRoomId, Stretch)>,
    ignored: &'a [i64],
    connection: &'a Connection,
    stop: &'a AtomicBool,
    marks: Marks,
    codes: Vec<u32>,
    seen: usize,
    hits: Vec<Hit>,
    found: usize,
}

impl Looking<'_> {
    /// Whether the account that asks has the message itself, or may not be
    /// shown it.
    fn known(&self, room: &OwnedRoomId, id: i64) -> Result<bool> {
        let Asks::Other(rooms) = &self.query.asks else {
            return Ok(false);
        };
        let (event, shown): (String, bool) = self
            .connection
            .prepare_cached(&format!(
                "SELECT event.event, {SHOWN}
                 FROM event JOIN message ON message.id = event.id WHERE event.id = ?1",
            ))?
            .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let older = rooms.get(room);
        Ok(!shown || older.is_none_or(|older| older.known.contains(&event)))
    }

    /// Looks at each row of `rows`, which are messages: `id`, `room`,
    /// `time`, `sender`, `has`, `text`. Answers `false` when the search is no
    /// longer wanted.
    fn through(&mut self, rows: &mut rusqlite::Rows<'_>) -> Result<bool> {
        while let Some(row) = rows.next()? {
            self.seen += 1;
            if self.seen.is_multiple_of(STOP_EVERY) && self.stop.load(Ordering::Relaxed) {
                return Ok(false);
            }
            let (room, sender): (i64, i64) = (row.get(1)?, row.get(3)?);
            let Some((named, stretch)) = self.rooms.get(&room) else {
                continue;
            };
            if self.ignored.contains(&sender) {
                continue;
            }
            let text = row.get_ref(5)?.as_str()?;
            fold_into(text, &mut self.codes);
            let link = text.contains("https://") || text.contains("http://");
            let has = row.get(4)?;
            let marks = match self.marks.entry((room, sender, has, link)) {
                std::collections::hash_map::Entry::Occupied(marks) => marks.into_mut(),
                std::collections::hash_map::Entry::Vacant(place) => place.insert(marks_of(
                    self.connection,
                    self.query,
                    named,
                    (sender, has, link),
                )?),
            };
            let time = whole_number(row.get(2)?);
            let query = self.query;
            if message_wanted(
                &query.words,
                query.narrows,
                &self.codes,
                marks,
                time,
                *stretch,
            ) && !self.known(named, row.get(0)?)?
            {
                self.found += 1;
                hit_put(
                    &mut self.hits,
                    Hit {
                        time,
                        message: whole_number(row.get(0)?),
                    },
                    RESULTS,
                );
            }
        }
        Ok(true)
    }
}

/// What the filters find a message by.
fn marks_of(
    connection: &Connection,
    query: &Query,
    room: &OwnedRoomId,
    (sender, has, link): (i64, Option<i64>, bool),
) -> Result<Vec<Vec<u32>>> {
    let mut marks: Vec<Vec<u32>> = has
        .and_then(has_of)
        .map(Has::name)
        .into_iter()
        .chain(link.then_some(HAS_LINK))
        .map(|has| fold(&format!("has:{has}")))
        .collect();
    if !query.senders.is_empty()
        && let Some(person) = person(connection, sender)?
        && let Some(names) = query.senders.get(&(room.clone(), person))
    {
        marks.extend(names.iter().cloned());
    }
    Ok(marks)
}

fn person(connection: &Connection, id: i64) -> Result<Option<OwnedUserId>> {
    let person: Option<String> = connection
        .prepare_cached("SELECT person FROM person WHERE id = ?1")?
        .query_row([id], |row| row.get(0))
        .optional()?;
    Ok(person.and_then(|person| person.try_into().ok()))
}

/// What the full-text index is asked for a query: a message has to hold every
/// run of three letters the core names (MS-12). `None` where it names none,
/// and every message has to be looked at (MS-13).
fn asked_for(words: &[u32]) -> Option<String> {
    let runs: Vec<String> = lookups(words, LOOKUPS)
        .into_iter()
        .filter_map(|at| words.get(at..at.checked_add(3)?))
        .map(|run| {
            let run: String = run
                .iter()
                .filter_map(|code| char::from_u32(*code))
                .collect();
            format!("\"{}\"", run.replace('"', "\"\""))
        })
        .collect();
    (!runs.is_empty()).then(|| runs.join(" AND "))
}

/// Looks for `query`; `None` when `stop` was raised meanwhile. `given_up` are
/// the rooms that the homeserver gives no more of, and `untaken` says whether
/// something is missing that no line says so of.
pub(super) fn look(
    connection: &mut Connection,
    query: &Query,
    given_up: &BTreeSet<OwnedRoomId>,
    stop: &AtomicBool,
    untaken: &AtomicBool,
) -> Result<Option<Looked>> {
    let lacked = untaken.load(Ordering::Acquire);
    // One state of the index for all the questions below, from the first.
    let work = connection.transaction()?;
    let last = work.query_row("SELECT ifnull(max(id), 0) FROM event", [], |row| row.get(0))?;
    let mut looked = Looked {
        last,
        // Put on record just before that, or not yet.
        lacks: lacked || untaken.load(Ordering::Acquire),
        ..Looked::default()
    };
    if let Asks::Own(cuts) = &query.asks {
        looked.holds = super::lines::covers(&work, &query.rooms, given_up)?;
        for (room, hold) in query.rooms.iter().zip(&looked.holds) {
            let Some(&cut_ms) = cuts.get(room) else {
                continue;
            };
            let cover = match *hold {
                Holds::Off => continue,
                Holds::Since(cover) | Holds::GivenUp(cover) if !looked.lacks => cover,
                // Nothing is known to be here.
                _ => Cover::Since(u64::MAX),
            };
            if let Some(stretch) = older_part(query.stretch, cover, cut_ms) {
                let older = Older {
                    stretch,
                    known: known(&work, room, stretch)?,
                    cover,
                    cut_ms,
                };
                looked.older.insert(room.clone(), older);
            }
        }
    }
    let (from, until) = ends(query.stretch);
    let mut rooms: HashMap<i64, (OwnedRoomId, Stretch)> = HashMap::new();
    let mut ignored: Vec<i64> = Vec::new();
    for person in &query.ignored {
        ignored.extend(known_person(&work, person.as_str())?);
    }
    for room in &query.rooms {
        let Some(id) = known_room(&work, room)? else {
            continue;
        };
        let stretch = match &query.asks {
            Asks::Own(_) => query.stretch,
            Asks::Other(rooms) => {
                let stretch = rooms.get(room).map(|older| older.stretch);
                let Some((lent, stretch)) = super::lines::lent(&work, room)?.zip(stretch) else {
                    continue;
                };
                looked.lent.insert(room.clone(), lent);
                stretch
            }
        };
        let (from, until) = ends(stretch);
        let (count, oldest): (i64, Option<i64>) = work
            .prepare_cached(
                "SELECT count(*), min(time) FROM message
                 WHERE room = ?1 AND time BETWEEN ?2 AND ?3",
            )?
            .query_row([id, from, until], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut theirs: i64 = 0;
        for person in &ignored {
            theirs += work
                .prepare_cached(
                    "SELECT count(*) FROM message
                     WHERE room = ?1 AND time BETWEEN ?2 AND ?3 AND sender = ?4",
                )?
                .query_row([id, from, until, *person], |row| row.get::<_, i64>(0))?;
        }
        let count = usize::try_from(count - theirs).unwrap_or(0);
        if let Asks::Other(rooms) = &query.asks {
            let known = rooms.get(room).map_or(0, |older| older.known.len());
            looked.looked += count.saturating_sub(known);
        } else {
            let unreadable: i64 = work
                .prepare_cached("SELECT count(*) FROM event WHERE room = ?1 AND held = 1")?
                .query_row([id], |row| row.get(0))?;
            looked.looked += count;
            looked.unreadable += usize::try_from(unreadable).unwrap_or(0);
        }
        looked.oldest = match (looked.oldest, oldest.map(whole_number)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        rooms.insert(id, (room.clone(), stretch));
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
    }
    // A query without a word that narrows nothing finds nothing (MS-18), so
    // none is looked for.
    if !query.narrows && query.words.iter().all(|code| *code == u32::from(' ')) {
        return Ok(Some(looked));
    }
    let mut looking = Looking {
        query,
        rooms: &rooms,
        ignored: &ignored,
        connection: &work,
        stop,
        marks: Marks::default(),
        codes: Vec::new(),
        seen: 0,
        hits: Vec::new(),
        found: 0,
    };
    let wanted = match asked_for(&query.words) {
        Some(asked) => {
            let mut found = work.prepare_cached(
                "SELECT m.id, m.room, m.time, m.sender, m.has, m.text
                 FROM words JOIN message m ON m.id = words.rowid
                 WHERE words MATCH ?1 AND m.time BETWEEN ?2 AND ?3 ORDER BY words.rowid",
            )?;
            looking.through(&mut found.query(params![asked, from, until])?)?
        }
        None if rooms.len() <= FEW_ROOMS => {
            let mut all = work.prepare_cached(
                "SELECT id, room, time, sender, has, text FROM message
                 WHERE room = ?1 AND time BETWEEN ?2 AND ?3",
            )?;
            let mut wanted = true;
            for room in rooms.keys() {
                wanted = wanted && looking.through(&mut all.query([*room, from, until])?)?;
            }
            wanted
        }
        None => {
            let mut all = work.prepare_cached(
                "SELECT id, room, time, sender, has, text FROM message
                 WHERE time BETWEEN ?1 AND ?2",
            )?;
            looking.through(&mut all.query([from, until])?)?
        }
    };
    if !wanted {
        return Ok(None);
    }
    looked.found = looking.found;
    let hits = looking.hits;
    for hit in hits {
        looked
            .rows
            .extend(found_row(&work, &rooms, number(hit.message))?);
    }
    Ok(Some(looked))
}

/// The first and the last moment of a stretch.
fn ends(stretch: Stretch) -> (i64, i64) {
    let until = stretch
        .until
        .map_or(i64::MAX, |until| until.checked_sub(1).map_or(-1, number));
    (stretch.from.map_or(0, number), until)
}

/// The messages that the index holds of `room` from this stretch.
fn known(connection: &Connection, room: &RoomId, stretch: Stretch) -> Result<HashSet<String>> {
    let Some(id) = known_room(connection, room)? else {
        return Ok(HashSet::new());
    };
    let (from, until) = ends(stretch);
    connection
        .prepare_cached(
            "SELECT event.event FROM message JOIN event ON event.id = message.id
             WHERE message.room = ?1 AND message.time BETWEEN ?2 AND ?3",
        )?
        .query_map([id, from, until], |row| row.get(0))?
        .collect()
}

/// What the index holds of each of `events`, from one state of it.
pub(super) fn holdings(
    connection: &mut Connection,
    events: &[(OwnedRoomId, String)],
) -> Result<Vec<Holding>> {
    let work = connection.transaction()?;
    let nothing = || Holding {
        id: 0,
        held: Held::Nothing,
        edits: BTreeSet::new(),
        withheld: true,
    };
    let hold = |(room, event): &(OwnedRoomId, String)| {
        let Some(id) = known_room(&work, room)? else {
            return Ok(nothing());
        };
        let held: Option<Holding> = work
            .prepare_cached(&format!(
                "SELECT event.id, event.held, ifnull({SHOWN}, 0)
                 FROM event LEFT JOIN message ON message.id = event.id
                 WHERE event.room = ?1 AND event.event = ?2",
            ))?
            .query_row(params![id, event], |row| {
                Ok(Holding {
                    id: row.get(0)?,
                    held: held_of(row.get(1)?),
                    withheld: !row.get::<_, bool>(2)?,
                    ..nothing()
                })
            })
            .optional()?;
        let edits = work
            .prepare_cached(
                "SELECT event.event FROM edit JOIN event ON event.id = edit.id
                 WHERE edit.room = ?1 AND edit.target = ?2",
            )?
            .query_map(params![id, event], |row| row.get(0))?
            .collect::<Result<_>>()?;
        Ok(Holding {
            edits,
            ..held.unwrap_or_else(nothing)
        })
    };
    events.iter().map(hold).collect()
}

fn found_row(
    connection: &Connection,
    rooms: &HashMap<i64, (OwnedRoomId, Stretch)>,
    id: i64,
) -> Result<Option<FoundRow>> {
    connection
        .prepare_cached(
            "SELECT m.room, e.event, p.person, m.time, m.has, m.text
             FROM message m JOIN event e ON e.id = m.id JOIN person p ON p.id = m.sender
             WHERE m.id = ?1",
        )?
        .query_row([id], |row| {
            let (event, sender): (String, String) = (row.get(1)?, row.get(2)?);
            let has: Option<i64> = row.get(4)?;
            let named = rooms
                .get(&row.get(0)?)
                .map(|(room, _)| room.clone())
                .zip(event.try_into().ok())
                .zip(sender.try_into().ok());
            let Some(((room, event), sender)) = named else {
                return Ok(None);
            };
            Ok(Some(FoundRow {
                room,
                event,
                sender,
                time: whole_number(row.get(3)?),
                has: has.and_then(has_of),
                text: row.get(5)?,
            }))
        })
        .optional()
        .map(Option::flatten)
}

/// Who sent the messages of each of `rooms`.
pub(super) fn senders(
    connection: &Connection,
    rooms: &[OwnedRoomId],
) -> Result<Vec<(OwnedRoomId, OwnedUserId)>> {
    let mut all = Vec::new();
    for room in rooms {
        let Some(id) = known_room(connection, room)? else {
            continue;
        };
        let mut people = connection.prepare_cached(
            "SELECT DISTINCT p.person FROM message m JOIN person p ON p.id = m.sender
             WHERE m.room = ?1",
        )?;
        for person in people.query_map([id], |row| row.get::<_, String>(0))? {
            if let Ok(person) = person?.try_into() {
                all.push((room.clone(), person));
            }
        }
    }
    Ok(all)
}

/// Milliseconds in one day, for local activity span calculation.
const DAY_MS: u64 = 86_400_000;

/// Per-room activity aggregate read from the local encrypted message index
/// for the profile network map (D1070).
pub(in crate::account) struct RoomActivity {
    /// Whether every event stored before the index followed the room was read.
    pub whole: bool,
    /// Messages in the requested time window.
    pub msgs_in_window: u64,
    /// Observed local history span in whole days (at least 1).
    pub observed_span_days: u64,
}

/// Per-account activity summary read from the local encrypted message index
/// using the `message_room` index over `(room, time, sender)` alone (D1070).
#[derive(Default)]
pub(in crate::account) struct NetworkActivity {
    /// Per-room counts and local span.
    pub rooms: HashMap<OwnedRoomId, RoomActivity>,
    /// Per-(room, sender) message counts in the requested window.
    pub people: HashMap<(OwnedRoomId, OwnedUserId), u64>,
    /// Who spoke with whom in which room, each two once.
    pub talk: Vec<Talk>,
}

/// Two people of a room and how many messages one of them sent to the other,
/// as an answer or with a mention.
pub(in crate::account) struct Talk {
    pub room: OwnedRoomId,
    pub people: [OwnedUserId; 2],
    pub messages: u64,
}

/// Who spoke with whom since `cutoff`. An answer that also mentions whom it
/// answers, as most do, is one message to them.
fn talk(connection: &Connection, cutoff: i64) -> Result<Vec<Talk>> {
    let mut asked = connection.prepare_cached(
        "WITH spoken (message, room, sender, other) AS (
             SELECT message.id, message.room, message.sender, mention.person
             FROM mention JOIN message ON message.id = mention.message
             WHERE message.time >= ?1
             UNION
             SELECT message.id, message.room, message.sender, answered.sender
             FROM answer
             JOIN message ON message.id = answer.message
             JOIN event ON event.room = message.room AND event.event = answer.target
             JOIN message AS answered ON answered.id = event.id
             WHERE message.time >= ?1
         )
         SELECT room.room, one.person, two.person, count(*)
         FROM spoken
         JOIN room ON room.id = spoken.room
         JOIN person AS one ON one.id = min(spoken.sender, spoken.other)
         JOIN person AS two ON two.id = max(spoken.sender, spoken.other)
         WHERE spoken.sender <> spoken.other
         GROUP BY spoken.room, one.id, two.id",
    )?;
    let rows = asked.query_map([cutoff], |row| {
        Ok((
            row.get::<_, String>(0)?,
            [row.get::<_, String>(1)?, row.get(2)?],
            row.get(3)?,
        ))
    })?;
    let mut talk = Vec::new();
    for row in rows {
        let (room, [one, two], messages) = row?;
        if let (Ok(room), Ok(one), Ok(two)) = (
            OwnedRoomId::try_from(room),
            OwnedUserId::try_from(one),
            OwnedUserId::try_from(two),
        ) {
            talk.push(Talk {
                room,
                people: [one, two],
                messages: whole_number(messages),
            });
        }
    }
    Ok(talk)
}

/// Aggregates local message counts and per-sender activity for the profile
/// network map without reading message text or touching the network (D1070).
pub(super) fn network_activity(
    connection: &Connection,
    cutoff_ms: u64,
    now_ms: u64,
) -> Result<NetworkActivity> {
    let mut id_to_room: HashMap<i64, OwnedRoomId> = HashMap::new();
    let mut rooms: HashMap<OwnedRoomId, RoomActivity> = HashMap::new();
    {
        let mut stmt = connection.prepare_cached("SELECT id, room, whole FROM room")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)? != 0,
            ))
        })?;
        for row in rows {
            let (id, room_str, whole) = row?;
            if let Ok(room) = OwnedRoomId::try_from(room_str) {
                id_to_room.insert(id, room.clone());
                rooms.insert(
                    room,
                    RoomActivity {
                        whole,
                        msgs_in_window: 0,
                        observed_span_days: 1,
                    },
                );
            }
        }
    }
    if id_to_room.is_empty() {
        return Ok(NetworkActivity::default());
    }
    // Earliest indexed timestamp per room establishes the local observed span.
    {
        let mut stmt =
            connection.prepare_cached("SELECT room, MIN(time) FROM message GROUP BY room")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?))
        })?;
        for row in rows {
            let (room_id, min_time) = row?;
            if let Some(room) = id_to_room.get(&room_id)
                && let Some(entry) = rooms.get_mut(room)
                && let Some(min_time) = min_time
            {
                let earliest = whole_number(min_time);
                let elapsed_days = now_ms.saturating_sub(earliest) / DAY_MS;
                entry.observed_span_days = elapsed_days.max(1);
            }
        }
    }
    let cutoff = number(cutoff_ms);
    {
        let mut stmt = connection
            .prepare_cached("SELECT room, COUNT(*) FROM message WHERE time >= ?1 GROUP BY room")?;
        let rows = stmt.query_map([cutoff], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (room_id, count) = row?;
            if let Some(room) = id_to_room.get(&room_id)
                && let Some(entry) = rooms.get_mut(room)
            {
                entry.msgs_in_window = whole_number(count);
            }
        }
    }
    let mut people: HashMap<(OwnedRoomId, OwnedUserId), u64> = HashMap::new();
    {
        let mut stmt = connection.prepare_cached(
            "SELECT m.room, p.person, COUNT(*)
             FROM message m JOIN person p ON p.id = m.sender
             WHERE m.time >= ?1
             GROUP BY m.room, m.sender",
        )?;
        let rows = stmt.query_map([cutoff], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (room_id, person_str, count) = row?;
            if let Some(room) = id_to_room.get(&room_id)
                && let Ok(sender) = OwnedUserId::try_from(person_str)
            {
                people.insert((room.clone(), sender), whole_number(count));
            }
        }
    }
    Ok(NetworkActivity {
        rooms,
        people,
        talk: talk(connection, cutoff)?,
    })
}

#[cfg(test)]
#[path = "talk_tests.rs"]
mod talk_tests;
