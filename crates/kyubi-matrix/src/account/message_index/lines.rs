// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What may be missing of each room, in the index's database beside the
//! messages (D893): the line that each event came in, and the gaps below the
//! lines with the homeserver's tokens to go on from.
//!
//! What a line and a gap are, which event belongs to which, and what a sync or
//! a page changes is `kyubi_core::history`'s to say (HF-1 to HF-18). This file
//! keeps its [`Record`] of each room, and what the events of a room came with
//! is written in the transaction that changes the record: section 187 of
//! verification.md, points 1 to 6, says what for.

use std::collections::BTreeSet;

use kyubi_core::history::limits::cover_above;
use kyubi_core::history::{After, Cover, GapAt, Next, Record, Top, arrives_from, covers_all};
use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId, RoomId};
use rusqlite::{Connection, OptionalExtension as _, Result, params};

use super::content::{Entry, Locked};
use super::table::{Change, known_room, number, on_disk, room_id, take_all, whole_number};

/// The tables of the lines. `room` and `event` have columns of theirs too.
pub(super) const TABLES: &str = "
CREATE TABLE gap (
    room INTEGER NOT NULL,
    -- The line that the gap lies right below.
    line INTEGER NOT NULL,
    reached INTEGER NOT NULL,
    -- Where the homeserver goes on. None: not known.
    token TEXT,
    -- The oldest event of the line, by the homeserver's order.
    oldest TEXT,
    PRIMARY KEY (room, line)
) STRICT, WITHOUT ROWID;
-- The events that could not be decrypted, as they came, until their key does.
CREATE TABLE locked (
    id INTEGER PRIMARY KEY,
    room INTEGER NOT NULL,
    session TEXT NOT NULL,
    time INTEGER NOT NULL,
    event TEXT NOT NULL
) STRICT;
CREATE INDEX locked_session ON locked (room, session);
CREATE TABLE history (
    -- Whether the last run ended with every sync taken in.
    orderly INTEGER NOT NULL,
    -- Whether the user paused the fetching.
    paused INTEGER NOT NULL,
    -- When the user last cancelled it.
    cancelled INTEGER NOT NULL,
    -- What the account's own setting was then, until it is another.
    resting TEXT,
    -- The cut that keeps the index to its space (`limits`), and what the
    -- setting allowed when it was made.
    cut INTEGER NOT NULL DEFAULT 0,
    allowed INTEGER NOT NULL DEFAULT 0,
    -- Whether the word index is to be written anew without what was deleted
    -- from it in bulk (`limits`).
    merging INTEGER NOT NULL DEFAULT 0
) STRICT;
-- An index that follows no room yet has missed nothing.
INSERT INTO history (orderly, paused, cancelled) VALUES (1, 0, 0);
";

/// An event as the record needs it.
pub(super) struct Came {
    /// None for one that has no readable ID.
    pub event: Option<OwnedEventId>,
    /// When it says that it was sent; the greatest number where it does not.
    pub time: u64,
    /// Whether the index holds something of it.
    pub kept: bool,
    /// Whether it created the room.
    pub creation: bool,
}

/// Events of a room that came together, by a sync or by a page, with nothing
/// between them left out.
#[derive(Default)]
pub(super) struct Part {
    /// What the index takes in of them.
    pub entries: Vec<Entry>,
    /// Those that cannot be read yet.
    pub locked: Vec<Locked>,
    /// All of them, in the order that they came in.
    pub events: Vec<Came>,
    /// Whether one says that not every member could always read the room's
    /// history (D895).
    pub closes: bool,
}

impl Part {
    /// The lines that events of the part are noted in.
    fn met(&self, work: &Connection, room: i64) -> Result<BTreeSet<u64>> {
        let mut asked = work.prepare_cached(
            "SELECT line FROM event WHERE room = ?1 AND event = ?2 AND line IS NOT NULL",
        )?;
        let mut met = BTreeSet::new();
        for event in self.events.iter().filter_map(|came| came.event.as_ref()) {
            let line: Option<i64> = asked
                .query_row(params![room, event.as_str()], |row| row.get(0))
                .optional()?;
            met.extend(line.map(whole_number));
        }
        Ok(met)
    }

    /// Notes the part's events in `line`, those that the index holds nothing
    /// of only where they are the first, the last or the room's creation.
    /// Answers whether any was; one that is noted in a line keeps that.
    fn note(&self, work: &Connection, room: i64, line: u64) -> Result<bool> {
        let mut noting = work.prepare_cached(
            "INSERT INTO event (room, event, held, line) VALUES (?1, ?2, 0, ?3)
             ON CONFLICT (room, event) DO UPDATE SET line = excluded.line WHERE line IS NULL",
        )?;
        let last = self.events.len().saturating_sub(1);
        let mut any = false;
        for (at, came) in self.events.iter().enumerate() {
            let Some(event) = &came.event else {
                continue;
            };
            if came.kept || came.creation || at == 0 || at == last {
                let noted = noting.execute(params![room, event.as_str(), number(line)])? > 0;
                any |= noted;
                if noted && came.creation {
                    work.execute(
                        "UPDATE room SET created = ?2 WHERE id = ?1",
                        params![room, number(line)],
                    )?;
                }
            }
        }
        if any {
            // Only the top line can be one without an event.
            work.execute("UPDATE room SET noted = 1 WHERE id = ?1", [room])?;
        }
        Ok(any)
    }

    /// Takes in what the part says, and keeps what cannot be read yet.
    fn take(&self, work: &Connection, room: i64, change: &mut Change) -> Result<()> {
        if self.closes {
            work.execute("UPDATE room SET closed = 1 WHERE id = ?1", [room])?;
        }
        take_all(work, room, &self.entries, change)?;
        for locked in &self.locked {
            work.prepare_cached(
                "INSERT INTO locked (id, room, session, time, event)
                 SELECT id, room, ?3, ?4, ?5 FROM event WHERE room = ?1 AND event = ?2 AND held = 1
                 ON CONFLICT (id) DO NOTHING",
            )?
            .execute(params![
                room,
                locked.event.as_str(),
                locked.session,
                number(locked.time),
                locked.json
            ])?;
        }
        Ok(())
    }
}

/// What a sync brought of a room.
pub(super) struct Synced {
    /// When the answer came, by the clock.
    pub came_ms: u64,
    pub part: Part,
    /// Whether the homeserver says that it left events out before these.
    pub limited: bool,
    /// Where it goes on before these.
    pub token: Option<String>,
}

/// A page of a room's old events, the newest first.
pub(super) struct Page {
    pub part: Part,
    /// The token it was asked with; none for the room's newest events.
    pub asked: Option<String>,
    /// The token to go on with, if there is one.
    pub next: Option<String>,
    /// When it came.
    pub at_ms: u64,
}

/// What became of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::account) enum Paged {
    /// The record says this of its gap.
    Said(After),
    /// The room is not kept any more, or it has events by now that the page
    /// was asked for without a token. Nothing of it was taken in.
    Dropped,
}

/// The record of a room, and what else its lines have.
struct Kept {
    id: i64,
    record: Record,
    /// Since when what arrives counts.
    began_ms: u64,
    /// Whether the top line has an event.
    noted: bool,
    /// The line that the room's creation is noted in.
    created: Option<u64>,
    /// What is older was deleted (`limits`).
    cut_ms: u64,
}

fn gaps(work: &Connection, id: i64) -> Result<Vec<GapAt>> {
    work.prepare_cached("SELECT line, reached FROM gap WHERE room = ?1 ORDER BY line DESC")?
        .query_map([id], |row| {
            Ok(GapAt {
                line: whole_number(row.get(0)?),
                reached_ms: whole_number(row.get(1)?),
            })
        })?
        .collect()
}

/// The record of `room`; `None` for one that is not followed.
fn kept(work: &Connection, room: &RoomId) -> Result<Option<Kept>> {
    let row = work
        .prepare_cached("SELECT id, line, began, noted, created, cut FROM room WHERE room = ?1")?
        .query_row([room.as_str()], |row| {
            Ok((
                row.get(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get(3)?,
                row.get::<_, Option<i64>>(4)?,
                row.get(5)?,
            ))
        })
        .optional()?;
    let Some((id, Some(line), began, noted, created, cut)) = row else {
        return Ok(None);
    };
    Ok(Some(Kept {
        id,
        record: Record::restored(whole_number(line), &gaps(work, id)?),
        began_ms: whole_number(began.unwrap_or(0)),
        noted,
        created: created.map(whole_number),
        cut_ms: whole_number(cut),
    }))
}

/// How much of one room an index holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::account) enum Holds {
    /// Nothing, because the user wants so.
    Off,
    /// Since when nothing is missing, up to the latest sync (HF-9).
    Since(Cover),
    /// The same, but the homeserver gives no more of it.
    GivenUp(Cover),
    /// That is not known yet.
    Unknown,
}

/// How much of some rooms an index holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reaches {
    /// Since when nothing is missing, up to the latest sync (HF-9), in the
    /// rooms that are not counted below. `None` where that is not known yet
    /// for one of them.
    pub cover: Option<Cover>,
    /// How many rooms that is said of.
    pub rooms: usize,
    /// How many rooms nothing is kept of, because the user wants so.
    pub off: usize,
    /// How many rooms the homeserver gives no more of, though older messages
    /// are missing.
    pub given_up: usize,
}

impl Reaches {
    /// Those of rooms of which so much is held.
    pub(in crate::account) fn of(rooms: impl IntoIterator<Item = Holds>) -> Self {
        let mut covers = Vec::new();
        let mut unknown = false;
        let mut reaches = Self::default();
        for room in rooms {
            match room {
                Holds::Off => reaches.off += 1,
                Holds::GivenUp(Cover::Since(_)) => reaches.given_up += 1,
                Holds::Since(cover) | Holds::GivenUp(cover) => covers.push(cover),
                Holds::Unknown => unknown = true,
            }
        }
        reaches.rooms = covers.len() + usize::from(unknown);
        reaches.cover = (!unknown).then(|| covers_all(&covers));
        reaches
    }
}

/// Up to when the index has what was sent in a room, and since when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::account) struct Lent {
    /// Its cuts counted in.
    pub cover: Cover,
    /// When a sync last brought something of it.
    pub synced_ms: u64,
}

/// What another account may be told of `room` (point 6 of section 192);
/// `None` where nothing of it may be shown to another one, or it is not
/// followed.
pub(super) fn lent(work: &Connection, room: &RoomId) -> Result<Option<Lent>> {
    let row = work
        .prepare_cached("SELECT synced FROM room WHERE room = ?1 AND off = 0 AND closed = 0")?
        .query_row([room.as_str()], |row| row.get(0))
        .optional()?;
    let Some(synced_ms) = row.map(whole_number) else {
        return Ok(None);
    };
    Ok(kept(work, room)?.map(|kept| Lent {
        cover: cover_above(kept.record.covers(), kept.cut_ms),
        synced_ms,
    }))
}

/// Puts on record that not every member can read all of `room`.
pub(super) fn close(connection: &Connection, room: &RoomId) -> Result<()> {
    connection
        .execute(
            "UPDATE room SET closed = 1 WHERE room = ?1",
            [room.as_str()],
        )
        .map(|_rows| ())
}

/// Whether the index holds nothing of `room` because the user wants so.
pub(super) fn is_off(work: &Connection, room: &RoomId) -> Result<bool> {
    let off: Option<bool> = work
        .prepare_cached("SELECT off FROM room WHERE room = ?1")?
        .query_row([room.as_str()], |row| row.get(0))
        .optional()?;
    Ok(off.unwrap_or(false))
}

/// Makes the rows of the gaps those of the record. A gap that has no row yet
/// gets `token` and `oldest`.
fn write_gaps(
    work: &Connection,
    id: i64,
    record: &Record,
    token: Option<&str>,
    oldest: Option<&str>,
) -> Result<()> {
    let open: BTreeSet<u64> = record.gaps().iter().map(|gap| gap.line).collect();
    for gap in gaps(work, id)? {
        if !open.contains(&gap.line) {
            work.prepare_cached("DELETE FROM gap WHERE room = ?1 AND line = ?2")?
                .execute(params![id, number(gap.line)])?;
        }
    }
    for gap in record.gaps() {
        work.prepare_cached(
            "INSERT INTO gap (room, line, reached, token, oldest) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (room, line) DO UPDATE SET reached = excluded.reached",
        )?
        .execute(params![
            id,
            number(gap.line),
            number(gap.reached_ms),
            token,
            oldest
        ])?;
    }
    work.prepare_cached("UPDATE room SET line = ?2 WHERE id = ?1")?
        .execute(params![id, number(record.top())])?;
    Ok(())
}

/// Begins to follow `room` (point 1), unless it is followed.
fn follow_one(work: &Connection, room: &RoomId, now_ms: u64) -> Result<Kept> {
    if let Some(kept) = kept(work, room)? {
        return Ok(kept);
    }
    let id = room_id(work, room)?;
    let record = Record::begin(now_ms);
    write_gaps(work, id, &record, None, None)?;
    work.execute(
        "UPDATE room SET began = ?2, noted = 0, created = NULL WHERE id = ?1",
        params![id, number(now_ms)],
    )?;
    Ok(Kept {
        id,
        record,
        began_ms: now_ms,
        noted: false,
        created: None,
        cut_ms: 0,
    })
}

/// Follows `room` anew, as if it had never been followed, with an earlier cut
/// (point 5 of section 191): what the index has of it is in no line then.
pub(super) fn anew(work: &Connection, room: &RoomId, cut_ms: u64, now_ms: u64) -> Result<()> {
    let Some(Kept { id, .. }) = kept(work, room)? else {
        return Ok(());
    };
    for change in [
        "DELETE FROM gap WHERE room = ?1",
        "UPDATE event SET line = NULL WHERE room = ?1",
        "UPDATE room SET line = NULL WHERE id = ?1",
    ] {
        work.execute(change, [id])?;
    }
    let _followed = follow_one(work, room, now_ms)?;
    work.execute(
        "UPDATE room SET cut = ?2 WHERE id = ?1",
        params![id, number(cut_ms)],
    )
    .map(|_rows| ())
}

/// Begins to follow those of `rooms` that are not followed, but for those of
/// which nothing is kept. Answers for which it began.
pub(super) fn follow(
    connection: &mut Connection,
    rooms: &[OwnedRoomId],
    now_ms: u64,
) -> Result<Vec<OwnedRoomId>> {
    let mut began = Vec::new();
    let work = connection.transaction()?;
    for room in rooms {
        if !is_off(&work, room)? && kept(&work, room)?.is_none() {
            let _followed = follow_one(&work, room, now_ms)?;
            began.push(room.clone());
        }
    }
    work.commit()?;
    Ok(began)
}

/// Takes in what a sync brought of `room` (points 2 and 3). Also whether there
/// is a gap that was not there before.
pub(super) fn synced(
    connection: &mut Connection,
    room: &RoomId,
    came: &Synced,
    now_ms: u64,
) -> Result<(Change, bool)> {
    let mut change = Change::default();
    let work = connection.transaction()?;
    if is_off(&work, room)? {
        return Ok((change, false));
    }
    let new = kept(&work, room)?.is_none();
    let Kept {
        id,
        mut record,
        began_ms,
        noted,
        ..
    } = follow_one(&work, room, now_ms)?;
    let before = record.top();
    let top = if !noted {
        Top::Blank
    } else if came.part.met(&work, id)?.contains(&before) {
        Top::Met
    } else {
        Top::Apart
    };
    let begins = record.synced(top, came.limited, false, now_ms);
    let first = came.part.events.first();
    let oldest = first.and_then(|came| came.event.as_ref());
    if begins {
        work.execute("UPDATE room SET noted = 0 WHERE id = ?1", [id])?;
    }
    let from_ms = arrives_from(began_ms, top, first.map(|came| came.time), now_ms);
    if from_ms != began_ms {
        work.execute(
            "UPDATE room SET began = ?2 WHERE id = ?1",
            params![id, number(from_ms)],
        )?;
    }
    write_gaps(
        &work,
        id,
        &record,
        came.token.as_deref(),
        oldest.map(|event| event.as_str()),
    )?;
    came.part.take(&work, id, &mut change)?;
    work.prepare_cached("UPDATE room SET synced = ?2 WHERE id = ?1")?
        .execute(params![id, number(came.came_ms)])?;
    let any = came.part.note(&work, id, record.top())?;
    if any && !begins && !noted {
        // The gap of a line that got its first events goes on before them.
        work.execute(
            "UPDATE gap SET token = ?3, oldest = ?4 WHERE room = ?1 AND line = ?2",
            params![
                id,
                number(record.top()),
                came.token,
                oldest.map(|event| event.as_str())
            ],
        )?;
    }
    work.commit()?;
    Ok((change, begins || new))
}

/// Takes events of `room` in that came some other way: they are noted in no
/// line.
pub(super) fn beside(connection: &mut Connection, room: &RoomId, part: &Part) -> Result<Change> {
    let mut change = Change::default();
    let work = connection.transaction()?;
    if !is_off(&work, room)? {
        let id = room_id(&work, room)?;
        part.take(&work, id, &mut change)?;
    }
    work.commit()?;
    Ok(change)
}

/// Puts on record that something may be missing above the newest events of
/// `room`, or of every room that is followed (point 4). On disk once this
/// returns.
pub(super) fn lost(connection: &mut Connection, room: Option<&RoomId>, now_ms: u64) -> Result<()> {
    on_disk(connection, |connection| {
        let work = connection.unchecked_transaction()?;
        let rooms: Vec<String> = match room {
            Some(room) => vec![room.as_str().to_owned()],
            None => work
                .prepare("SELECT room FROM room WHERE line IS NOT NULL")?
                .query_map([], |row| row.get(0))?
                .collect::<Result<_>>()?,
        };
        for room in rooms.iter().filter_map(|room| RoomId::parse(room).ok()) {
            let Some(mut kept) = kept(&work, &room)? else {
                continue;
            };
            let top = if kept.noted { Top::Apart } else { Top::Blank };
            if kept.record.synced(top, false, true, now_ms) {
                work.execute("UPDATE room SET noted = 0 WHERE id = ?1", [kept.id])?;
            }
            write_gaps(&work, kept.id, &kept.record, None, None)?;
        }
        work.commit()
    })
}

/// Takes in the answer to the request that went on from the gap below `line`
/// (point 6).
pub(super) fn paged(
    connection: &mut Connection,
    room: &RoomId,
    line: u64,
    page: &Page,
) -> Result<(Change, Paged)> {
    let mut change = Change::default();
    let work = connection.transaction()?;
    let Some(Kept {
        id,
        mut record,
        noted,
        created,
        ..
    }) = kept(&work, room)?
    else {
        return Ok((change, Paged::Dropped));
    };
    if page.asked.is_none() && (noted || record.top() != line) {
        return Ok((change, Paged::Dropped));
    }
    let times: Vec<u64> = page.part.events.iter().map(|came| came.time).collect();
    let met: Vec<u64> = page.part.met(&work, id)?.into_iter().collect();
    let begins = page.part.events.iter().any(|came| came.creation) || created == Some(line);
    let next = match &page.next {
        None => Next::None,
        Some(next) if page.asked.as_ref() == Some(next) => Next::Same,
        Some(_) => Next::Other,
    };
    let newest = page.asked.is_none().then_some(page.at_ms);
    let after = record.paged(line, &times, &met, begins, next, newest);
    page.part.take(&work, id, &mut change)?;
    if after != After::NoSuchGap {
        let _any = page.part.note(&work, id, line)?;
        write_gaps(&work, id, &record, None, None)?;
        if after == After::GoesOn {
            work.prepare_cached("UPDATE gap SET token = ?3 WHERE room = ?1 AND line = ?2")?
                .execute(params![id, number(line), page.next])?;
        }
        let last = page.part.events.last().and_then(|came| came.event.as_ref());
        if let Some(oldest) = last {
            work.prepare_cached("UPDATE gap SET oldest = ?3 WHERE room = ?1 AND line = ?2")?
                .execute(params![id, number(line), oldest.as_str()])?;
        }
    }
    work.commit()?;
    Ok((change, Paged::Said(after)))
}

/// Gives the gap below `line` another token, or none.
pub(super) fn token(
    connection: &Connection,
    room: &RoomId,
    line: u64,
    token: Option<&str>,
) -> Result<()> {
    connection
        .prepare_cached(
            "UPDATE gap SET token = ?3
             WHERE room = (SELECT id FROM room WHERE room = ?1) AND line = ?2",
        )?
        .execute(params![room.as_str(), number(line), token])
        .map(|_rows| ())
}

/// A gap, and how to go on from it.
#[derive(Clone, Debug)]
pub(in crate::account) struct Gap {
    pub at: GapAt,
    pub token: Option<String>,
    pub oldest: Option<OwnedEventId>,
}

/// What may be missing of a room.
#[derive(Clone, Debug)]
pub(in crate::account) struct Missing {
    pub room: OwnedRoomId,
    pub top: u64,
    /// Since when what arrives in it counts, or since when only that is
    /// wanted, if that is later.
    pub since_ms: u64,
    /// What is older was deleted, and is not to be fetched.
    pub cut_ms: u64,
    /// Whether its creation is noted in a line.
    pub created: bool,
    /// Whether not every member could always read its history, as far as that
    /// is known (D895).
    pub closed: bool,
    /// The newest first; none where nothing is missing.
    pub gaps: Vec<Gap>,
}

/// The rooms that are followed, with what may be missing of each.
pub(super) fn missing(connection: &Connection) -> Result<Vec<Missing>> {
    let mut rows = connection.prepare_cached(
        "SELECT room.room, room.line, room.began, gap.line, gap.reached, gap.token, gap.oldest,
             room.arriving, room.cut, room.created IS NOT NULL, room.closed
         FROM room LEFT JOIN gap ON gap.room = room.id
         WHERE room.line IS NOT NULL ORDER BY room.id, gap.line DESC",
    )?;
    let mut rows = rows.query([])?;
    let mut all: Vec<Missing> = Vec::new();
    while let Some(row) = rows.next()? {
        let name = row.get_ref(0)?.as_str()?;
        if all.last().is_none_or(|last| last.room != name) {
            let Ok(room) = RoomId::parse(name) else {
                continue;
            };
            all.push(Missing {
                room,
                top: whole_number(row.get(1)?),
                since_ms: [2, 7]
                    .into_iter()
                    .map(|at| Ok(whole_number(row.get::<_, Option<i64>>(at)?.unwrap_or(0))))
                    .try_fold(0, |latest: u64, ms: Result<u64>| {
                        ms.map(|ms| latest.max(ms))
                    })?,
                cut_ms: whole_number(row.get(8)?),
                created: row.get(9)?,
                closed: row.get(10)?,
                gaps: Vec::new(),
            });
        }
        let Some(line) = row.get(3)? else {
            continue;
        };
        let gap = Gap {
            at: GapAt {
                line: whole_number(line),
                reached_ms: whole_number(row.get(4)?),
            },
            token: row.get(5)?,
            oldest: row
                .get::<_, Option<String>>(6)?
                .and_then(|event| event.try_into().ok()),
        };
        if let Some(last) = all.last_mut() {
            last.gaps.push(gap);
        }
    }
    Ok(all)
}

/// How much the index holds of each of `rooms`, of which the homeserver gives
/// no more of those in `given_up`.
pub(super) fn covers(
    connection: &Connection,
    rooms: &[OwnedRoomId],
    given_up: &BTreeSet<OwnedRoomId>,
) -> Result<Vec<Holds>> {
    let hold = |room: &OwnedRoomId| {
        if is_off(connection, room)? {
            return Ok(Holds::Off);
        }
        let cover =
            kept(connection, room)?.map(|kept| cover_above(kept.record.covers(), kept.cut_ms));
        Ok(match cover {
            Some(cover) if given_up.contains(room) => Holds::GivenUp(cover),
            Some(cover) => Holds::Since(cover),
            None => Holds::Unknown,
        })
    };
    rooms.iter().map(hold).collect()
}

/// Has the index hold nothing of `room`, or follow it again from now on.
/// Answers whether that is a change. What it held is overwritten.
pub(super) fn switch(connection: &mut Connection, room: &RoomId, off: bool) -> Result<bool> {
    let work = connection.transaction()?;
    if is_off(&work, room)? == off {
        return Ok(false);
    }
    let id = room_id(&work, room)?;
    if off {
        super::table::empty(&work, id)?;
        for table in ["gap", "locked"] {
            work.execute(&format!("DELETE FROM {table} WHERE room = ?1"), [id])?;
        }
    }
    // What the event cache has of it is read again once it is on.
    work.execute(
        "UPDATE room SET off = ?2, line = NULL, began = NULL, arriving = NULL, noted = 0,
             created = NULL, cut = 0, closed = 0, synced = 0, whole = 0, missed = missed + 1
         WHERE id = ?1",
        params![id, off],
    )?;
    work.commit()?;
    Ok(true)
}

/// What the user wants of a room.
pub(in crate::account) struct Wish {
    pub room: OwnedRoomId,
    /// Whether anything of it is kept.
    pub kept: bool,
    /// Whether only what arrives is wanted.
    pub arriving: bool,
}

/// Notes whether only what arrives is wanted of `room`, from `now_ms` on where
/// that is new. One whose setting is read for the first time counts from when
/// it was followed. That more is wanted is noted of a room the index does not
/// have yet too: its setting can be read before its first sync is written.
pub(super) fn arrive(
    connection: &Connection,
    room: &RoomId,
    only: bool,
    now_ms: u64,
) -> Result<()> {
    if only {
        connection
            .prepare_cached(
                "UPDATE room SET arriving = CASE WHEN arriving IS NULL THEN began ELSE ?2 END
                 WHERE room = ?1 AND ifnull(arriving, 0) = 0",
            )?
            .execute(params![room.as_str(), number(now_ms)])?;
    } else {
        connection
            .prepare_cached(
                "INSERT INTO room (room, arriving) VALUES (?1, 0)
                 ON CONFLICT (room) DO UPDATE SET arriving = 0 WHERE arriving IS NOT 0",
            )?
            .execute([room.as_str()])?;
    }
    Ok(())
}

/// The rooms that something may be kept of.
pub(super) fn held(connection: &Connection) -> Result<BTreeSet<OwnedRoomId>> {
    named(connection, "SELECT room FROM room WHERE off = 0")
}

/// The rooms of which nothing is kept.
pub(super) fn switched_off(connection: &Connection) -> Result<BTreeSet<OwnedRoomId>> {
    named(connection, "SELECT room FROM room WHERE off = 1")
}

fn named(connection: &Connection, query: &str) -> Result<BTreeSet<OwnedRoomId>> {
    connection
        .prepare(query)?
        .query_map([], |row| row.get::<_, String>(0))?
        .filter_map(|room| room.map(|room| RoomId::parse(room).ok()).transpose())
        .collect()
}

/// One of the events of `room` that wait for the key of `session`.
pub(super) fn one_locked(
    connection: &Connection,
    room: &RoomId,
    session: &str,
) -> Result<Option<String>> {
    let Some(id) = known_room(connection, room)? else {
        return Ok(None);
    };
    connection
        .prepare_cached("SELECT event FROM locked WHERE room = ?1 AND session = ?2 LIMIT 1")?
        .query_row(params![id, session], |row| row.get(0))
        .optional()
}

/// The events of `room` that wait for the key of `session`, as they came.
pub(super) fn locked(connection: &Connection, room: &RoomId, session: &str) -> Result<Vec<String>> {
    let Some(id) = known_room(connection, room)? else {
        return Ok(Vec::new());
    };
    connection
        .prepare_cached("SELECT event FROM locked WHERE room = ?1 AND session = ?2")?
        .query_map(params![id, session], |row| row.get(0))?
        .collect()
}

/// Some of the sessions that events wait for, and where those after them
/// begin.
#[derive(Debug, Default)]
pub(super) struct Sessions {
    pub some: Vec<(OwnedRoomId, String)>,
    /// None once these are the last.
    pub next: Option<i64>,
}

/// The sessions that events wait for, those of the newest events first, `most`
/// of them, from where `next` of the call before says.
pub(super) fn sessions(connection: &Connection, from: i64, most: usize) -> Result<Sessions> {
    let mut asked = connection.prepare_cached(
        "SELECT room.room, locked.session, max(locked.id) AS newest
         FROM locked JOIN room ON room.id = locked.room
         GROUP BY locked.room, locked.session HAVING newest < ?1
         ORDER BY newest DESC LIMIT ?2",
    )?;
    let most = i64::try_from(most).unwrap_or(i64::MAX);
    let mut rows = asked.query([from, most])?;
    let mut sessions = Sessions::default();
    while let Some(row) = rows.next()? {
        sessions.next = Some(row.get(2)?);
        if let Ok(room) = RoomId::parse(row.get_ref(0)?.as_str()?) {
            sessions.some.push((room, row.get(1)?));
        }
    }
    Ok(sessions)
}

/// Takes the note away that the last run ended with every sync taken in, and
/// answers whether it stood. On disk once this returns (point 4).
pub(super) fn begin_run(connection: &Connection) -> Result<bool> {
    on_disk(connection, |connection| {
        let orderly = connection.query_row("SELECT orderly FROM history", [], |row| row.get(0))?;
        connection.execute("UPDATE history SET orderly = 0", [])?;
        Ok(orderly)
    })
}

/// Notes that every sync of the run was taken in.
pub(super) fn end_run(connection: &Connection) -> Result<()> {
    on_disk(connection, |connection| {
        connection
            .execute("UPDATE history SET orderly = 1", [])
            .map(|_rows| ())
    })
}

/// What the user wants of the fetching, over all runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::account) struct Wanted {
    pub paused: bool,
    /// When the user last cancelled it; 0 for never.
    pub cancelled_ms: u64,
    /// What the account's own `messages.search.history` was then, until it is another:
    /// nothing is fetched before that.
    pub resting: Option<String>,
}

pub(super) fn wanted(connection: &Connection) -> Result<Wanted> {
    connection.query_row(
        "SELECT paused, cancelled, resting FROM history",
        [],
        |row| {
            Ok(Wanted {
                paused: row.get(0)?,
                cancelled_ms: whole_number(row.get(1)?),
                resting: row.get(2)?,
            })
        },
    )
}

pub(super) fn want(connection: &Connection, wanted: &Wanted) -> Result<()> {
    connection
        .execute(
            "UPDATE history SET paused = ?1, cancelled = ?2, resting = ?3",
            params![wanted.paused, number(wanted.cancelled_ms), wanted.resting],
        )
        .map(|_rows| ())
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
