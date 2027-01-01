// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Letting go of old messages (D894): the cut of each room, before which the
//! index holds nothing, and the deletion of what is older.
//!
//! Where a cut goes is `kyubi_core::history::limits`' to say (HL-1 to HL-10).
//! Section 191 of verification.md, points 1 to 7, says what is asked of this
//! file.

use kyubi_core::history::DAY_MS;
use kyubi_core::history::limits::{Day, SpaceCut};
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use rusqlite::{Connection, Result, params};

use super::table::{number, whole_number, words_out};

/// How many messages are deleted in one transaction. Others write in between.
const AT_ONCE: usize = 500;

/// How many pages of the word index are written, or given back to the disk, in
/// one transaction.
const PAGES: i64 = 1_000;

/// Where a room's cut goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::account) struct Cut {
    pub room: OwnedRoomId,
    pub cut_ms: u64,
    /// Whether the room is followed anew.
    pub anew: bool,
}

/// The rooms that something may be kept of, with their cuts.
pub(super) fn cuts(connection: &Connection) -> Result<Vec<(OwnedRoomId, u64)>> {
    connection
        .prepare_cached("SELECT room, cut FROM room WHERE off = 0")?
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))?
        .filter_map(|row| {
            row.map(|(room, cut)| Some((RoomId::parse(room).ok()?, whole_number(cut))))
                .transpose()
        })
        .collect()
}

/// The days that the index has messages of, the oldest first. A time is the
/// sender's to say: what claims to be from later than now is of today, or it
/// could have the cut go to a day that never comes.
pub(super) fn days(connection: &Connection, now_ms: u64) -> Result<Vec<Day>> {
    connection
        .prepare_cached(
            "SELECT day, sum(messages) FROM (
                 SELECT min(time, ?2) / ?1 AS day, count(*) AS messages FROM message GROUP BY day
                 UNION ALL
                 SELECT min(time, ?2) / ?1 AS day, count(*) FROM locked GROUP BY day
             ) GROUP BY day ORDER BY day",
        )?
        .query_map([number(DAY_MS), number(now_ms)], |row| {
            Ok(Day {
                since_ms: whole_number(row.get(0)?).saturating_mul(DAY_MS),
                messages: whole_number(row.get(1)?),
            })
        })?
        .collect()
}

/// The cut that keeps the index to its space.
pub(super) fn space(connection: &Connection) -> Result<SpaceCut> {
    connection.query_row("SELECT cut, allowed FROM history", [], |row| {
        Ok(SpaceCut {
            cut_ms: whole_number(row.get(0)?),
            limit: whole_number(row.get(1)?),
        })
    })
}

/// Puts the cuts where they are to be, all or none.
pub(super) fn cut(
    connection: &mut Connection,
    space: SpaceCut,
    cuts: &[Cut],
    now_ms: u64,
) -> Result<()> {
    let work = connection.transaction()?;
    work.execute(
        "UPDATE history SET cut = ?1, allowed = ?2",
        params![number(space.cut_ms), number(space.limit)],
    )?;
    for Cut { room, cut_ms, anew } in cuts {
        if *anew {
            super::lines::anew(&work, room, *cut_ms, now_ms)?;
        } else {
            work.prepare_cached("UPDATE room SET cut = ?2 WHERE room = ?1")?
                .execute(params![room.as_str(), number(*cut_ms)])?;
        }
    }
    work.commit()
}

/// What is next in letting go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::account) enum Next {
    /// Some of what is older than the cut of its room is deleted.
    Delete,
    /// The word index is written anew without what was deleted in bulk, if
    /// something was, and `begun` says whether some of it is already.
    Merge { begun: bool },
    /// The space goes back to the disk.
    GiveBack,
}

/// Does a part of letting go. Answers which rooms lost something, and what is
/// next.
pub(super) fn go_on(
    connection: &mut Connection,
    next: Next,
) -> Result<(Vec<OwnedRoomId>, Option<Next>)> {
    let next = match next {
        Next::Delete => {
            let gone = delete(connection)?;
            let next = if gone.all {
                Next::Merge { begun: false }
            } else {
                Next::Delete
            };
            return Ok((gone.rooms, Some(next)));
        }
        Next::Merge { begun } if is_merging(connection)? => {
            if merge(connection, begun)? {
                Some(Next::Merge { begun: true })
            } else {
                connection.execute("UPDATE history SET merging = 0", [])?;
                Some(Next::GiveBack)
            }
        }
        Next::Merge { .. } => Some(Next::GiveBack),
        Next::GiveBack => give_back(connection)?.then_some(Next::GiveBack),
    };
    Ok((Vec::new(), next))
}

/// Runs `out`, which takes the words of so many messages out of the index.
///
/// The word index overwrites what is deleted from it, which took a hundred times
/// as long as only noting it (2026-12-27, SQLite 3.55.0, 20,000 messages). So
/// many are only noted, and it is on record that the index is to be merged,
/// which writes it anew without them. What is deleted one by one meanwhile is
/// overwritten, in what is being merged too.
pub(super) fn words_go(
    work: &Connection,
    messages: u64,
    out: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if messages < AT_ONCE as u64 {
        return out();
    }
    let say = |what: &str, value: i64| {
        work.prepare_cached("INSERT INTO words (words, rank) VALUES (?1, ?2)")?
            .execute(params![what, value])
    };
    say("secure-delete", 0)?;
    out()?;
    // Merges nothing, and has the notes written before the index overwrites
    // again.
    say("merge", 0)?;
    say("secure-delete", 1)?;
    work.execute("UPDATE history SET merging = 1", [])?;
    Ok(())
}

fn is_merging(connection: &Connection) -> Result<bool> {
    connection.query_row("SELECT merging FROM history", [], |row| row.get(0))
}

/// Writes some of the word index anew. Whether there may be more, as SQLite
/// says to tell (<https://sqlite.org/fts5.html#the_merge_command>).
fn merge(connection: &Connection, begun: bool) -> Result<bool> {
    let before = connection.total_changes();
    connection.execute(
        "INSERT INTO words (words, rank) VALUES ('merge', ?1)",
        [if begun { PAGES } else { -PAGES }],
    )?;
    Ok(!begun || connection.total_changes().saturating_sub(before) >= 2)
}

/// What a deletion did.
struct Gone {
    /// The rooms that lost something.
    rooms: Vec<OwnedRoomId>,
    /// Whether nothing is left that is older than its room's cut.
    all: bool,
}

/// Deletes some of what is older than the cut of its room.
fn delete(connection: &mut Connection) -> Result<Gone> {
    let work = connection.transaction()?;
    let mut rooms = std::collections::BTreeSet::new();
    let old: Vec<(i64, i64, String, String)> = work
        .prepare_cached(
            "SELECT message.id, message.room, event.event, message.text
             FROM room JOIN message ON message.room = room.id AND message.time < room.cut
                 JOIN event ON event.id = message.id
             WHERE room.cut > 0 LIMIT ?1",
        )?
        .query_map([i64::try_from(AT_ONCE).unwrap_or(i64::MAX)], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<Result<_>>()?;
    let all = old.is_empty();
    words_go(&work, old.len() as u64, || {
        old.iter()
            .try_for_each(|(id, _, _, text)| words_out(&work, *id, text))
    })?;
    for (id, room, event, _text) in old {
        for change in [
            "DELETE FROM event WHERE id IN (SELECT id FROM edit WHERE room = ?1 AND target = ?2)",
            "DELETE FROM edit WHERE room = ?1 AND target = ?2",
        ] {
            work.prepare_cached(change)?.execute(params![room, event])?;
        }
        for change in [
            "DELETE FROM message WHERE id = ?1",
            "DELETE FROM event WHERE id = ?1",
        ] {
            work.prepare_cached(change)?.execute([id])?;
        }
        rooms.insert(room);
    }
    if all {
        // An edit goes with its message, and by its own time without one.
        for change in [
            "DELETE FROM edit WHERE id IN (
                     SELECT edit.id FROM room JOIN edit ON edit.room = room.id
                         AND edit.time < room.cut
                     WHERE room.cut > 0 AND NOT EXISTS (
                         SELECT 1 FROM event JOIN message ON message.id = event.id
                         WHERE event.room = edit.room AND event.event = edit.target)
                 ) RETURNING id, room",
            "DELETE FROM locked WHERE id IN (
                     SELECT locked.id FROM room JOIN locked ON locked.room = room.id
                         AND locked.time < room.cut
                     WHERE room.cut > 0
                 ) RETURNING id, room",
        ] {
            let gone: Vec<(i64, i64)> = work
                .prepare_cached(change)?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_>>()?;
            for (id, room) in gone {
                work.prepare_cached("DELETE FROM event WHERE id = ?1")?
                    .execute([id])?;
                rooms.insert(room);
            }
        }
    }
    let rooms = rooms
        .into_iter()
        .map(|id| {
            work.prepare_cached("SELECT room FROM room WHERE id = ?1")?
                .query_row([id], |row| row.get::<_, String>(0))
        })
        .collect::<Result<Vec<_>>>()?;
    work.commit()?;
    Ok(Gone {
        rooms: rooms
            .into_iter()
            .filter_map(|room| RoomId::parse(room).ok())
            .collect(),
        all,
    })
}

/// Gives some of the space of what was deleted back to the disk. Whether there
/// is more.
fn give_back(connection: &Connection) -> Result<bool> {
    let free = |connection: &Connection| -> Result<i64> {
        connection.query_row("PRAGMA freelist_count", [], |row| row.get(0))
    };
    let before = free(connection)?;
    if before > 0 {
        // Each step frees one page, and `execute_batch` takes only one.
        let mut vacuum = connection.prepare(&format!("PRAGMA incremental_vacuum({PAGES})"))?;
        let mut freed = vacuum.query([])?;
        while freed.next()?.is_some() {}
        if (1..before).contains(&free(connection)?) {
            return Ok(true);
        }
    }
    let busy: bool =
        connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
    if busy {
        // The log has its old size, and what was deleted in it.
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
            None,
        ));
    }
    Ok(false)
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
