// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Encrypted databases: how an account's SQLite files are opened, and
//! whether an encrypted copy may take the place of an unencrypted one (D630,
//! D631).
//!
//! Component 130 of [verification.md](../../../docs/verification.md),
//! "Encrypted databases", properties DB-1 to DB-7. A wrong answer of
//! [`end_of_move`] can lose the encryption keys of an account, one of
//! [`first_step`] or [`open_after_move`] can hide that they are lost, and one
//! of [`connection_step`] can write a database that is not encrypted. The
//! shell, `kyubi-sqlite`, asks:
//!
//! - [`first_step`] for each database of an account as the account starts,
//!   before matrix-sdk opens it, with what the file begins with and whether
//!   a copy was left over beside it;
//! - [`end_of_move`] once a copy is written and checked, with what the checks
//!   found; the rename takes the [`ReplacePermit`] of [`MoveEnd::Replace`];
//! - [`open_after_move`] once a move is over, however it ended;
//! - [`connection_step`] for every connection SQLite opens in the process.
//!
//! No path, name or key is passed in: the shell finds the file and holds the
//! key.
use vstd::prelude::*;

verus! {

/// DB-1. What a start does first with a database: it moves the one that
/// begins with SQLite's plain header, does not open one that holds nothing or
/// cannot be read while a copy is left over beside it, and opens any other
/// with the key.
pub closed spec fn spec_first_step(seen: FileSeen, leftover: bool) -> FirstStep {
    match seen {
        FileSeen::Plain => FirstStep::MoveFirst,
        FileSeen::Missing | FileSeen::Empty | FileSeen::Unreadable => if leftover {
            FirstStep::DoNotOpen
        } else {
            FirstStep::OpenWithKey
        },
        FileSeen::Other => FirstStep::OpenWithKey,
    }
}

/// DB-2. Whether a log or a journal is known to hold nothing.
pub closed spec fn spec_holds_nothing(beside: Beside) -> bool {
    beside is Absent || beside is Empty
}

/// DB-2, DB-3. How a move ends: the first thing in the way of the rename, or
/// `None` where nothing is and the copy may replace the original.
pub closed spec fn spec_unmet(facts: MoveFacts) -> Option<Unmet> {
    if !facts.original_held {
        Some(Unmet::NotAlone)
    } else if !spec_holds_nothing(facts.log) || !spec_holds_nothing(facts.journal) {
        Some(Unmet::LeftBeside)
    } else if !facts.beside_flushed {
        Some(Unmet::BesideNotFlushed)
    } else if !facts.copy_intact {
        Some(Unmet::CopyNotIntact)
    } else if !facts.copy_same {
        Some(Unmet::CopyDiffers)
    } else if !facts.copy_flushed {
        Some(Unmet::CopyNotFlushed)
    } else if !(facts.copy_seen is Other) {
        Some(Unmet::CopyNotEncrypted)
    } else {
        None
    }
}

/// DB-4. How a database is opened once its move is over: the original that is
/// still there without the key, the copy that has its name with the key once
/// the rename is on the disk, and nothing else.
pub closed spec fn spec_open_after_move(seen: FileSeen, flushed: bool) -> OpenWith {
    match seen {
        FileSeen::Plain => OpenWith::WithoutKey,
        FileSeen::Other => if flushed {
            OpenWith::WithKey
        } else {
            OpenWith::NotAtAll
        },
        FileSeen::Missing | FileSeen::Empty | FileSeen::Unreadable => OpenWith::NotAtAll,
    }
}

/// DB-5. What a new connection does. A place that cannot be told counts as an
/// account's.
pub closed spec fn spec_connection_step(
    place: Place,
    registered: Option<Registered>,
    has_bytes: bool,
    moves_own: bool,
) -> ConnectionStep {
    if place is Outside {
        ConnectionStep::LeaveAlone
    } else {
        match registered {
            None => ConnectionStep::Refuse,
            Some(Registered::WithKey) => if moves_own {
                ConnectionStep::Refuse
            } else {
                ConnectionStep::UseKey
            },
            Some(Registered::Moving) => if moves_own && has_bytes {
                ConnectionStep::OpenWithoutKey
            } else {
                ConnectionStep::Refuse
            },
            Some(Registered::WithoutKey) => if !moves_own && has_bytes {
                ConnectionStep::OpenWithoutKey
            } else {
                ConnectionStep::Refuse
            },
        }
    }
}

/// DB-4, DB-6. What the shell registers for a database whose move is over.
pub closed spec fn spec_registered_after_move(with: OpenWith) -> Option<Registered> {
    match with {
        OpenWith::WithKey => Some(Registered::WithKey),
        OpenWith::WithoutKey => Some(Registered::WithoutKey),
        OpenWith::NotAtAll => None,
    }
}

/// DB-1, DB-4, DB-6. What is registered for a database once its account may
/// open it: the answer of the start, from what was `seen` then and whether a
/// copy was left over; or, where that was to move it, the answer to the
/// move's end, from what the file begins with `after` it and whether the
/// directory was `flushed` since.
pub closed spec fn spec_registered(
    seen: FileSeen,
    leftover: bool,
    after: FileSeen,
    flushed: bool,
) -> Option<Registered> {
    match spec_first_step(seen, leftover) {
        FirstStep::OpenWithKey => Some(Registered::WithKey),
        FirstStep::DoNotOpen => None,
        FirstStep::MoveFirst => spec_registered_after_move(spec_open_after_move(after, flushed)),
    }
}

/// What the shell saw of a database file: its first 16 bytes, no more.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileSeen {
    /// There is no file of the name.
    Missing,
    /// The file has no bytes.
    Empty,
    /// It begins with SQLite's own header, `SQLite format 3` and a zero
    /// byte: a database that is not encrypted.
    Plain,
    /// It begins with 16 other bytes, as an encrypted database does.
    Other,
    /// It could not be read, or has 1 to 15 bytes, or the shell could not
    /// tell whether it is there.
    Unreadable,
}

/// What a start does first with a database.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FirstStep {
    /// Open it with the key. One that is missing or empty is created
    /// encrypted; one that is no database of this key fails there, and
    /// nothing moves, replaces or deletes it.
    OpenWithKey,
    /// Copy it into an encrypted database first.
    MoveFirst,
    /// Do not open it in this run, and leave it and the copy beside it as they
    /// are: its name holds nothing, or cannot be read, and the copy may be all
    /// that is left.
    DoNotOpen,
}

/// What the shell saw of the log (`-wal`) or the rollback journal
/// (`-journal`) beside a database.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    /// There is none.
    Absent,
    /// It has no bytes.
    Empty,
    /// It has bytes.
    Filled,
    /// The shell could not tell.
    Unknown,
}

/// What is known of a copy and its original just before the rename. The
/// shell gives a check it did not make, or that failed, as `false`,
/// [`Beside::Unknown`] or [`FileSeen::Unreadable`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MoveFacts {
    /// Whether one connection has held the original alone, in SQLite's
    /// exclusive mode, from before the copying began until now, and wrote
    /// nothing to it since.
    pub original_held: bool,
    /// The original's log.
    pub log: Beside,
    /// The original's rollback journal.
    pub journal: Beside,
    /// Whether the disk has the two as they are said to be here: the directory
    /// was synced after they were last changed, and so was either of them that
    /// is there and empty.
    pub beside_flushed: bool,
    /// Whether the copy was read back whole with the key, from its one file
    /// with no log or journal beside it, and passed SQLite's integrity check.
    pub copy_intact: bool,
    /// Whether it holds what the original holds: the schema, the user
    /// version and every table's rows.
    pub copy_same: bool,
    /// Whether the copy was flushed to the disk, after the last write to it.
    pub copy_flushed: bool,
    /// What the copy begins with.
    pub copy_seen: FileSeen,
}

/// The first thing in the way of the rename, for the log.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unmet {
    /// Something else may have the original open, or may have had.
    NotAlone,
    /// The original's log or journal holds something, or may.
    LeftBeside,
    /// The log or the journal may come back when the machine stops.
    BesideNotFlushed,
    /// The copy was not read back whole, or failed the integrity check.
    CopyNotIntact,
    /// The copy does not hold what the original holds.
    CopyDiffers,
    /// The copy may not be on the disk yet.
    CopyNotFlushed,
    /// The copy does not begin as an encrypted database does.
    CopyNotEncrypted,
}

/// The permission to rename one checked copy over its original. Only
/// [`end_of_move`] makes one, it cannot be copied, and the shell's rename
/// takes it by value.
pub struct ReplacePermit {
    /// What was known when it was issued. It is ghost state, erased from the
    /// built code; the underscore tells rustc the field is unread there on
    /// purpose.
    _facts: Ghost<MoveFacts>,
}

impl ReplacePermit {
    /// DB-2. The facts this permit was issued for.
    pub closed spec fn facts(self) -> MoveFacts {
        self._facts@
    }

    /// DB-2. A permit exists only for facts with nothing in the way.
    #[verifier::type_invariant]
    spec fn issued_with_nothing_in_the_way(self) -> bool {
        spec_unmet(self._facts@) is None
    }
}

/// How a move ends.
pub enum MoveEnd {
    /// The copy may be renamed over the original.
    Replace(ReplacePermit),
    /// The original stays, and the copy is of no use.
    Keep(Unmet),
}

/// How a database is opened in this run, once its move is over.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OpenWith {
    /// With the account's key.
    WithKey,
    /// As it is, not encrypted, until the account starts again.
    WithoutKey,
    /// Not at all: its name does not hold what the move left there, and a new
    /// database would hide that; or it holds the copy, and a machine that
    /// stops could still bring the original back. The shell registers nothing
    /// for it, and leaves the files as they are.
    NotAtAll,
}

/// What the shell registered for a database's file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Registered {
    /// It is opened with the account's key. A copy that is being checked is
    /// registered so too.
    WithKey,
    /// It is being moved: only the move's own connection opens it.
    Moving,
    /// It is not encrypted, and stays so until the account starts again.
    WithoutKey,
}

/// Where a connection's database is, as the shell can tell.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// In no account's directory.
    Outside,
    /// In a directory where every database is an account's.
    Inside,
    /// The shell cannot tell.
    Unknown,
}

/// What a new connection does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStep {
    /// Nothing: the database is no account's.
    LeaveAlone,
    /// Take the key.
    UseKey,
    /// Open without a key.
    OpenWithoutKey,
    /// Fail: the database is an account's, or may be, and this connection may
    /// not open it.
    Refuse,
}

/// DB-6. A file, as the specification follows it.
pub ghost struct FileModel {
    /// What it begins with.
    pub seen: FileSeen,
    /// What the whole database holds when it is opened as its first bytes
    /// call for, with the key or without; `None` for a file that is no whole
    /// database, such as a half-written copy.
    pub whole: Option<int>,
    /// Whether it is on the disk as it reads, so that a machine that stops
    /// leaves it as it is.
    pub on_disk: bool,
}

/// DB-6. The log and the rollback journal of the original, as the
/// specification follows them.
pub ghost struct BesideModel {
    /// Whether the log holds something.
    pub log: bool,
    /// Whether the journal does.
    pub journal: bool,
    /// Whether both are on the disk as they are, so that a machine that stops
    /// brings neither back.
    pub on_disk: bool,
}

/// DB-6. The directory of a database, as the specification follows it.
pub ghost struct DirectoryModel {
    /// The file that has the database's name.
    pub database: FileModel,
    /// What the original has beside that name.
    pub beside: BesideModel,
    /// The copy, whole or not, of this move or left over from an earlier one.
    pub copy: FileModel,
    /// Whether a copy was renamed over the original.
    pub replaced: bool,
    /// The original, as long as the rename over it can be undone: from the
    /// rename until the directory is flushed, a machine that stops may leave
    /// either under the name.
    pub undoable: Option<FileModel>,
}

/// DB-6. What happens to it, one thing at a time.
pub ghost enum MoveStep {
    /// The copy becomes any file: it is deleted, begun, written, or flushed.
    CopyBecomes(FileModel),
    /// The original's log and journal come to be any: they are written,
    /// emptied, deleted, or flushed. Once a copy has the name, a log or a
    /// journal beside it is the new database's own, and is not followed.
    BesideBecomes(BesideModel),
    /// The shell asks whether the copy may replace the original, with these
    /// facts, and renames it when the answer is yes. Nothing is moved over a
    /// copy that has the name already, since that is not plain (DB-1).
    Ends(MoveFacts),
    /// The directory is flushed, and a rename in it is on the disk from then
    /// on.
    DirectoryFlushed,
    /// The machine stops, and leaves whatever was not on the disk as any
    /// other.
    MachineStops {
        /// Whether a rename that was not on the disk is undone.
        undone: bool,
        /// What becomes of the database's file if it was not on the disk.
        database: FileModel,
        /// What becomes of the original's log and journal if they were not.
        beside: BesideModel,
        /// What becomes of the copy if it was not.
        copy: FileModel,
    },
}

/// DB-6. No file.
pub closed spec fn spec_no_file() -> FileModel {
    FileModel { seen: FileSeen::Missing, whole: None, on_disk: true }
}

/// DB-6. A database that holds `kept` and is not encrypted, on the disk.
pub closed spec fn spec_plain_database(kept: int) -> FileModel {
    FileModel { seen: FileSeen::Plain, whole: Some(kept), on_disk: true }
}

/// DB-6. A database that holds `kept` and is encrypted, on the disk.
pub closed spec fn spec_encrypted_database(kept: int) -> FileModel {
    FileModel { seen: FileSeen::Other, whole: Some(kept), on_disk: true }
}

/// DB-6. What becomes of a copy that has the database's name while the
/// original's log or journal is there and holds something: it is replayed into
/// the copy and ruins it.
pub closed spec fn spec_beside_replayed(database: FileModel, beside: BesideModel) -> FileModel {
    if beside.log || beside.journal {
        FileModel { whole: None, ..database }
    } else {
        database
    }
}

/// DB-6. A directory after one more thing happened. A rename is one step.
pub closed spec fn spec_move_step(before: DirectoryModel, step: MoveStep) -> DirectoryModel {
    match step {
        MoveStep::CopyBecomes(copy) => DirectoryModel { copy, ..before },
        MoveStep::BesideBecomes(beside) => if before.replaced {
            before
        } else {
            DirectoryModel { beside, ..before }
        },
        MoveStep::Ends(facts) => if spec_unmet(facts) is None && !before.replaced {
            DirectoryModel {
                database: spec_beside_replayed(before.copy, before.beside),
                copy: spec_no_file(),
                replaced: true,
                undoable: Some(before.database),
                ..before
            }
        } else {
            before
        },
        MoveStep::DirectoryFlushed => DirectoryModel { undoable: None, ..before },
        MoveStep::MachineStops { undone, database, beside, copy } => {
            let before = if undone && before.undoable is Some {
                DirectoryModel {
                    database: before.undoable->Some_0,
                    copy: before.database,
                    replaced: false,
                    undoable: None,
                    ..before
                }
            } else {
                DirectoryModel { undoable: None, ..before }
            };
            let database = if before.database.on_disk {
                before.database
            } else {
                database
            };
            let beside = if before.beside.on_disk {
                before.beside
            } else {
                beside
            };
            DirectoryModel {
                database: if before.replaced {
                    spec_beside_replayed(database, beside)
                } else {
                    database
                },
                beside,
                copy: if before.copy.on_disk {
                    before.copy
                } else {
                    copy
                },
                ..before
            }
        },
    }
}

/// DB-6. A directory after a run of steps.
pub closed spec fn spec_move_run(start: DirectoryModel, steps: Seq<MoveStep>) -> DirectoryModel
    decreases steps.len(),
{
    if steps.len() == 0 {
        start
    } else {
        spec_move_step(spec_move_run(start, steps.drop_last()), steps.last())
    }
}

/// DB-6. What the facts promise of a directory whose original holds `kept`,
/// which is what the shell answers for. That the copy reads as the original
/// did says that it is the original's equal only where it is intact too, and
/// where nobody could write to the original since.
pub closed spec fn spec_facts_hold(directory: DirectoryModel, facts: MoveFacts, kept: int) -> bool {
    &&& (facts.log is Absent || facts.log is Empty) ==> !directory.beside.log
    &&& (facts.journal is Absent || facts.journal is Empty) ==> !directory.beside.journal
    &&& facts.beside_flushed ==> directory.beside.on_disk
    &&& (facts.original_held && facts.copy_intact && facts.copy_same) ==> directory.copy.whole
        == Some(kept)
    &&& facts.copy_flushed ==> directory.copy.on_disk
    &&& facts.copy_seen is Other ==> directory.copy.seen is Other
}

/// DB-6. Whether the facts of every question asked in a run held when it was
/// asked.
pub closed spec fn spec_honest_run(start: DirectoryModel, steps: Seq<MoveStep>, kept: int) -> bool
    decreases steps.len(),
{
    steps.len() > 0 ==> {
        &&& spec_honest_run(start, steps.drop_last(), kept)
        &&& steps.last() matches MoveStep::Ends(facts) ==> spec_facts_hold(
            spec_move_run(start, steps.drop_last()),
            facts,
            kept,
        )
    }
}

/// DB-6. What a file gives when it is opened with the key or without: what it
/// holds, or `None` where it is opened in the way it is not written in.
pub closed spec fn spec_reads(file: FileModel, with_key: bool) -> Option<int> {
    if with_key && file.seen is Other || !with_key && file.seen is Plain {
        file.whole
    } else {
        None
    }
}

/// DB-5, DB-6. Whether a file has bytes.
pub closed spec fn spec_has_bytes(file: FileModel) -> bool {
    !(file.seen is Missing) && !(file.seen is Empty)
}

/// DB-6. What a connection reads from the file that has the database's name,
/// when it goes by what is `registered`.
pub closed spec fn spec_connection_reads(
    directory: DirectoryModel,
    registered: Option<Registered>,
    moves_own: bool,
) -> Option<int> {
    match spec_connection_step(
        Place::Inside,
        registered,
        spec_has_bytes(directory.database),
        moves_own,
    ) {
        ConnectionStep::UseKey => spec_reads(directory.database, true),
        ConnectionStep::OpenWithoutKey => spec_reads(directory.database, false),
        ConnectionStep::LeaveAlone | ConnectionStep::Refuse => None,
    }
}

/// DB-6. What an account reads from its database, when the file was `seen` so
/// as the account started, with or without a copy left over, and any move is
/// over, whether the directory is said to have been flushed since or not.
pub closed spec fn spec_account_reads(
    directory: DirectoryModel,
    seen: FileSeen,
    leftover: bool,
    flushed: bool,
) -> Option<int> {
    spec_connection_reads(
        directory,
        spec_registered(seen, leftover, directory.database.seen, flushed),
        false,
    )
}

/// DB-1. What a start does first with a database, from what its file begins
/// with, and whether a copy that an earlier move left is beside it, whole or
/// not. The shell gives a copy of which it cannot tell as left over. Where the
/// file begins with other bytes than the plain header, it flushes the
/// directory before it asks: a move may have been stopped right after its
/// rename.
pub fn first_step(seen: FileSeen, leftover: bool) -> (r: FirstStep)
    ensures
        r == spec_first_step(seen, leftover),
        // DB-1: only a database with the plain header is moved, and always.
        r is MoveFirst <==> seen == FileSeen::Plain,
        // DB-1: a name that holds nothing, or cannot be read, is not opened
        // beside a copy.
        r is DoNotOpen <==> leftover && {
            ||| seen == FileSeen::Missing
            ||| seen == FileSeen::Empty
            ||| seen == FileSeen::Unreadable
        },
        // DB-1: one with other bytes is opened with the key, copy or not.
        seen == FileSeen::Other ==> r is OpenWithKey,
{
    match seen {
        FileSeen::Plain => FirstStep::MoveFirst,
        FileSeen::Missing | FileSeen::Empty | FileSeen::Unreadable => if leftover {
            FirstStep::DoNotOpen
        } else {
            FirstStep::OpenWithKey
        },
        FileSeen::Other => FirstStep::OpenWithKey,
    }
}

/// DB-2, DB-3. Whether the copy may be renamed over the original, and
/// otherwise the first thing in the way.
pub fn end_of_move(facts: MoveFacts) -> (r: MoveEnd)
    ensures
        match r {
            MoveEnd::Replace(permit) => spec_unmet(facts) is None && permit.facts() == facts,
            MoveEnd::Keep(unmet) => spec_unmet(facts) == Some(unmet),
        },
        // DB-2: only if everything holds, and always then.
        r is Replace <==> {
            &&& facts.original_held
            &&& facts.log == Beside::Absent || facts.log == Beside::Empty
            &&& facts.journal == Beside::Absent || facts.journal == Beside::Empty
            &&& facts.beside_flushed
            &&& facts.copy_intact
            &&& facts.copy_same
            &&& facts.copy_flushed
            &&& facts.copy_seen == FileSeen::Other
        },
        // DB-3: what is named is missing.
        match r {
            MoveEnd::Replace(_) => true,
            MoveEnd::Keep(Unmet::NotAlone) => !facts.original_held,
            MoveEnd::Keep(Unmet::LeftBeside) => {
                ||| facts.log == Beside::Filled
                ||| facts.log == Beside::Unknown
                ||| facts.journal == Beside::Filled
                ||| facts.journal == Beside::Unknown
            },
            MoveEnd::Keep(Unmet::BesideNotFlushed) => !facts.beside_flushed,
            MoveEnd::Keep(Unmet::CopyNotIntact) => !facts.copy_intact,
            MoveEnd::Keep(Unmet::CopyDiffers) => !facts.copy_same,
            MoveEnd::Keep(Unmet::CopyNotFlushed) => !facts.copy_flushed,
            MoveEnd::Keep(Unmet::CopyNotEncrypted) => facts.copy_seen != FileSeen::Other,
        },
{
    let nothing_beside = matches!(facts.log, Beside::Absent | Beside::Empty)
        && matches!(facts.journal, Beside::Absent | Beside::Empty);
    if !facts.original_held {
        MoveEnd::Keep(Unmet::NotAlone)
    } else if !nothing_beside {
        MoveEnd::Keep(Unmet::LeftBeside)
    } else if !facts.beside_flushed {
        MoveEnd::Keep(Unmet::BesideNotFlushed)
    } else if !facts.copy_intact {
        MoveEnd::Keep(Unmet::CopyNotIntact)
    } else if !facts.copy_same {
        MoveEnd::Keep(Unmet::CopyDiffers)
    } else if !facts.copy_flushed {
        MoveEnd::Keep(Unmet::CopyNotFlushed)
    } else if !matches!(facts.copy_seen, FileSeen::Other) {
        MoveEnd::Keep(Unmet::CopyNotEncrypted)
    } else {
        MoveEnd::Replace(ReplacePermit { _facts: Ghost(facts) })
    }
}

/// DB-4. How a database is opened once its move is over, from what its file
/// begins with now, and whether the directory was synced after the last
/// attempt to rename the copy over it, with no such sync failing. Asked only
/// where [`first_step`] said [`FirstStep::MoveFirst`], so the name held a
/// database before. Whether the rename is said to have happened is not asked:
/// the name shows it.
pub fn open_after_move(seen: FileSeen, flushed: bool) -> (r: OpenWith)
    ensures
        r == spec_open_after_move(seen, flushed),
        // DB-4: without a key the original that is still there, and only that.
        r is WithoutKey <==> seen == FileSeen::Plain,
        // DB-4: with the key only a copy that cannot lose the name again.
        r is WithKey <==> seen == FileSeen::Other && flushed,
        // DB-4: a name that holds nothing or cannot be read is not opened, nor
        // a copy that has the name but may lose it.
        r is NotAtAll <==> {
            ||| seen == FileSeen::Missing
            ||| seen == FileSeen::Empty
            ||| seen == FileSeen::Unreadable
            ||| seen == FileSeen::Other && !flushed
        },
{
    match seen {
        FileSeen::Plain => OpenWith::WithoutKey,
        FileSeen::Other => if flushed {
            OpenWith::WithKey
        } else {
            OpenWith::NotAtAll
        },
        FileSeen::Missing | FileSeen::Empty | FileSeen::Unreadable => OpenWith::NotAtAll,
    }
}

/// DB-5. What a new connection does: where its database is, what is
/// registered for that directory and file, whether the file has bytes, and
/// whether the connection is a move's own, which reads the original. The shell
/// asks the file system for the bytes without opening the file, and gives a
/// file it cannot tell of as one without.
pub fn connection_step(
    place: Place,
    registered: Option<Registered>,
    has_bytes: bool,
    moves_own: bool,
) -> (r: ConnectionStep)
    ensures
        r == spec_connection_step(place, registered, has_bytes, moves_own),
        // DB-5: whatever is known to be no account's is left alone, and
        // nothing else.
        r is LeaveAlone <==> place == Place::Outside,
        // DB-5: without a key only a file that has bytes: the original for
        // its move, and what is registered so for everything else.
        r is OpenWithoutKey <==> {
            &&& place != Place::Outside
            &&& has_bytes
            &&& {
                ||| registered == Some(Registered::Moving) && moves_own
                ||| registered == Some(Registered::WithoutKey) && !moves_own
            }
        },
        // DB-5: with the key what is registered so, and only that.
        r is UseKey <==> {
            &&& place != Place::Outside
            &&& !moves_own
            &&& registered == Some(Registered::WithKey)
        },
        // DB-5: what has nothing registered does not open; nor what is being
        // moved, but for its move, and only while it has bytes; nor what is
        // registered without a key once it has none; nor does a move's own
        // connection open anything else.
        r is Refuse <==> {
            &&& place != Place::Outside
            &&& {
                ||| registered is None
                ||| registered == Some(Registered::Moving) && !(moves_own && has_bytes)
                ||| registered == Some(Registered::WithoutKey) && !has_bytes
                ||| registered != Some(Registered::Moving) && moves_own
            }
        },
{
    if matches!(place, Place::Outside) {
        return ConnectionStep::LeaveAlone;
    }
    match registered {
        Some(Registered::WithKey) if !moves_own => ConnectionStep::UseKey,
        Some(Registered::Moving) if moves_own && has_bytes => ConnectionStep::OpenWithoutKey,
        Some(Registered::WithoutKey) if !moves_own && has_bytes => ConnectionStep::OpenWithoutKey,
        _ => ConnectionStep::Refuse,
    }
}

/// DB-1. What a start does first, in values.
pub proof fn lemma_db1_each_file_in_values()
    ensures
        spec_first_step(FileSeen::Missing, false) == FirstStep::OpenWithKey,
        spec_first_step(FileSeen::Empty, false) == FirstStep::OpenWithKey,
        spec_first_step(FileSeen::Plain, false) == FirstStep::MoveFirst,
        spec_first_step(FileSeen::Other, false) == FirstStep::OpenWithKey,
        spec_first_step(FileSeen::Unreadable, false) == FirstStep::OpenWithKey,
        // With a copy left over beside it.
        spec_first_step(FileSeen::Missing, true) == FirstStep::DoNotOpen,
        spec_first_step(FileSeen::Empty, true) == FirstStep::DoNotOpen,
        spec_first_step(FileSeen::Plain, true) == FirstStep::MoveFirst,
        spec_first_step(FileSeen::Other, true) == FirstStep::OpenWithKey,
        spec_first_step(FileSeen::Unreadable, true) == FirstStep::DoNotOpen,
{
}

/// DB-4. How a database is opened once its move is over, in values.
pub proof fn lemma_db4_each_end_in_values()
    ensures
// The directory was not flushed since, or not that it is known.

        spec_open_after_move(FileSeen::Missing, false) == OpenWith::NotAtAll,
        spec_open_after_move(FileSeen::Empty, false) == OpenWith::NotAtAll,
        spec_open_after_move(FileSeen::Plain, false) == OpenWith::WithoutKey,
        spec_open_after_move(FileSeen::Other, false) == OpenWith::NotAtAll,
        spec_open_after_move(FileSeen::Unreadable, false) == OpenWith::NotAtAll,
        // It was.
        spec_open_after_move(FileSeen::Missing, true) == OpenWith::NotAtAll,
        spec_open_after_move(FileSeen::Empty, true) == OpenWith::NotAtAll,
        spec_open_after_move(FileSeen::Plain, true) == OpenWith::WithoutKey,
        spec_open_after_move(FileSeen::Other, true) == OpenWith::WithKey,
        spec_open_after_move(FileSeen::Unreadable, true) == OpenWith::NotAtAll,
{
}

/// DB-2, DB-3. Ends of a move, in values: everything holds; each thing is
/// missing alone; and of several the first is named.
pub proof fn lemma_db3_each_reason_in_values()
    ensures
        ({
            let good = MoveFacts {
                original_held: true,
                log: Beside::Absent,
                journal: Beside::Empty,
                beside_flushed: true,
                copy_intact: true,
                copy_same: true,
                copy_flushed: true,
                copy_seen: FileSeen::Other,
            };
            let nothing = MoveFacts {
                original_held: false,
                log: Beside::Unknown,
                journal: Beside::Unknown,
                beside_flushed: false,
                copy_intact: false,
                copy_same: false,
                copy_flushed: false,
                copy_seen: FileSeen::Unreadable,
            };
            let end = |facts: MoveFacts| spec_unmet(facts);
            &&& end(good) == None::<Unmet>
            &&& end(MoveFacts { log: Beside::Empty, journal: Beside::Absent, ..good }) == None::<
                Unmet,
            >
            // Each alone.
            &&& end(MoveFacts { original_held: false, ..good }) == Some(Unmet::NotAlone)
            &&& end(MoveFacts { log: Beside::Filled, ..good }) == Some(Unmet::LeftBeside)
            &&& end(MoveFacts { log: Beside::Unknown, ..good }) == Some(Unmet::LeftBeside)
            &&& end(MoveFacts { journal: Beside::Filled, ..good }) == Some(Unmet::LeftBeside)
            &&& end(MoveFacts { journal: Beside::Unknown, ..good }) == Some(Unmet::LeftBeside)
            &&& end(MoveFacts { beside_flushed: false, ..good }) == Some(Unmet::BesideNotFlushed)
            &&& end(MoveFacts { copy_intact: false, ..good }) == Some(Unmet::CopyNotIntact)
            &&& end(MoveFacts { copy_same: false, ..good }) == Some(Unmet::CopyDiffers)
            &&& end(MoveFacts { copy_flushed: false, ..good }) == Some(Unmet::CopyNotFlushed)
            &&& end(MoveFacts { copy_seen: FileSeen::Plain, ..good }) == Some(
                Unmet::CopyNotEncrypted,
            )
            &&& end(MoveFacts { copy_seen: FileSeen::Unreadable, ..good }) == Some(
                Unmet::CopyNotEncrypted,
            )
            &&& end(MoveFacts { copy_seen: FileSeen::Missing, ..good }) == Some(
                Unmet::CopyNotEncrypted,
            )
            &&& end(MoveFacts { copy_seen: FileSeen::Empty, ..good }) == Some(
                Unmet::CopyNotEncrypted,
            )
            // The checks made in order, the rest not made.
            &&& end(nothing) == Some(Unmet::NotAlone)
            &&& end(MoveFacts { original_held: true, ..nothing }) == Some(Unmet::LeftBeside)
            &&& end(
                MoveFacts {
                    log: Beside::Absent,
                    journal: Beside::Absent,
                    original_held: true,
                    ..nothing
                },
            ) == Some(Unmet::BesideNotFlushed)
            &&& end(
                MoveFacts {
                    copy_intact: false,
                    copy_same: false,
                    copy_flushed: false,
                    copy_seen: FileSeen::Unreadable,
                    ..good
                },
            ) == Some(Unmet::CopyNotIntact)
            &&& end(
                MoveFacts {
                    copy_same: false,
                    copy_flushed: false,
                    copy_seen: FileSeen::Unreadable,
                    ..good
                },
            ) == Some(Unmet::CopyDiffers)
            &&& end(MoveFacts { copy_flushed: false, copy_seen: FileSeen::Unreadable, ..good })
                == Some(Unmet::CopyNotFlushed)
        }),
{
}

/// DB-5. Every connection to a database that is an account's, in values.
pub proof fn lemma_db5_each_connection_in_values()
    ensures
// Nothing is registered: a move's own too.

        spec_connection_step(Place::Inside, None, false, false) == ConnectionStep::Refuse,
        spec_connection_step(Place::Inside, None, true, false) == ConnectionStep::Refuse,
        spec_connection_step(Place::Inside, None, false, true) == ConnectionStep::Refuse,
        spec_connection_step(Place::Inside, None, true, true) == ConnectionStep::Refuse,
        // Registered with the key: never a move's own.
        spec_connection_step(Place::Inside, Some(Registered::WithKey), false, false)
            == ConnectionStep::UseKey,
        spec_connection_step(Place::Inside, Some(Registered::WithKey), true, false)
            == ConnectionStep::UseKey,
        spec_connection_step(Place::Inside, Some(Registered::WithKey), false, true)
            == ConnectionStep::Refuse,
        spec_connection_step(Place::Inside, Some(Registered::WithKey), true, true)
            == ConnectionStep::Refuse,
        // Being moved: the move's own alone, and only what has bytes.
        spec_connection_step(Place::Inside, Some(Registered::Moving), false, false)
            == ConnectionStep::Refuse,
        spec_connection_step(Place::Inside, Some(Registered::Moving), true, false)
            == ConnectionStep::Refuse,
        spec_connection_step(Place::Inside, Some(Registered::Moving), false, true)
            == ConnectionStep::Refuse,
        spec_connection_step(Place::Inside, Some(Registered::Moving), true, true)
            == ConnectionStep::OpenWithoutKey,
        // Registered without a key: a file without bytes is not made anew.
        spec_connection_step(Place::Inside, Some(Registered::WithoutKey), false, false)
            == ConnectionStep::Refuse,
        spec_connection_step(Place::Inside, Some(Registered::WithoutKey), true, false)
            == ConnectionStep::OpenWithoutKey,
        spec_connection_step(Place::Inside, Some(Registered::WithoutKey), false, true)
            == ConnectionStep::Refuse,
        spec_connection_step(Place::Inside, Some(Registered::WithoutKey), true, true)
            == ConnectionStep::Refuse,
{
}

/// DB-5. Where the database is: one of which the shell cannot tell is opened
/// as an account's is, and one that is no account's is left alone, whatever
/// else is said.
pub proof fn lemma_db5_a_place_that_cannot_be_told(
    registered: Option<Registered>,
    has_bytes: bool,
    moves_own: bool,
)
    ensures
        spec_connection_step(Place::Unknown, registered, has_bytes, moves_own)
            == spec_connection_step(Place::Inside, registered, has_bytes, moves_own),
        spec_connection_step(Place::Outside, registered, has_bytes, moves_own)
            == ConnectionStep::LeaveAlone,
{
}

/// DB-1, DB-4, DB-5. From a start to its connections. `seen` and `leftover`
/// are what the start saw, `after` what the shell saw once a move was over,
/// `flushed` whether the directory was flushed by then, and `has_bytes` what
/// the file is like when an account's own connection opens it.
///
/// It opens without a key only what was plain before the move and after it,
/// and a file without bytes never. Where the name holds nothing though a move
/// had begun with a database, or though a copy is left over, it is refused, so
/// no new database hides the loss; where there never was one, it is created
/// with the key. A copy that a move put under the name is opened only once the
/// rename is on the disk.
pub proof fn lemma_db5_an_account_opens_as_answered(
    seen: FileSeen,
    leftover: bool,
    after: FileSeen,
    flushed: bool,
    has_bytes: bool,
)
    ensures
        ({
            let step = spec_connection_step(
                Place::Inside,
                spec_registered(seen, leftover, after, flushed),
                has_bytes,
                false,
            );
            let nothing = |file: FileSeen|
                file == FileSeen::Missing || file == FileSeen::Empty || file
                    == FileSeen::Unreadable;
            &&& step is OpenWithoutKey <==> seen == FileSeen::Plain && after == FileSeen::Plain
                && has_bytes
            &&& seen == FileSeen::Plain ==> (step is UseKey <==> after == FileSeen::Other
                && flushed)
            &&& nothing(seen) && leftover ==> step is Refuse
            &&& nothing(seen) && !leftover ==> step is UseKey
            &&& seen == FileSeen::Other ==> step is UseKey
            &&& !(step is LeaveAlone)
        }),
{
}

/// DB-6. At every step of a move the database's name has either the whole
/// original or an encrypted copy that is its equal, and is on the disk with
/// it. `steps` is any run, so whichever step a move, kyubi or the machine
/// stops after is the end of one; nothing is asked of the copy the run begins
/// with, which may be left over from an earlier move, nor of what is beside
/// the database. The facts of each question must have held as it was asked.
///
/// From there the account reads what was kept, or, while a machine that stops
/// could still undo the rename, opens nothing, so that it writes nothing that
/// could be lost with the name. That holds in the run that made the move,
/// where `flushed` is said only of a directory that was, and after the next
/// start, which flushes the directory first and goes by what it sees then,
/// with a copy `leftover` or not.
pub proof fn lemma_db6_the_name_never_loses_the_database(
    start: DirectoryModel,
    steps: Seq<MoveStep>,
    kept: int,
    leftover: bool,
    flushed: bool,
)
    requires
        start.database == spec_plain_database(kept),
        !start.replaced,
        start.undoable is None,
        spec_honest_run(start, steps, kept),
    ensures
        ({
            let now = spec_move_run(start, steps);
            let next = spec_move_step(now, MoveStep::DirectoryFlushed);
            &&& now.database.whole == Some(kept)
            &&& now.database.on_disk
            &&& !now.replaced ==> now.database == start.database
            &&& now.replaced ==> now.database.seen
                == FileSeen::Other
            // What a stopped machine may bring back is the original, as it was.
            &&& now.undoable is Some ==> now.replaced && now.undoable == Some(
                start.database,
            )
            // Nothing of the original's is left to be replayed into the copy,
            // and nothing comes back.
            &&& now.replaced ==> !now.beside.log && !now.beside.journal
                && now.beside.on_disk
            // The move's own connection reads the original, and no other
            // connection reads anything meanwhile.
            &&& !now.replaced ==> spec_connection_reads(now, Some(Registered::Moving), true)
                == Some(kept)
            &&& spec_connection_reads(now, Some(Registered::Moving), false) == None::<
                int,
            >
            // In the same run of kyubi: no connection of the account's while
            // the rename can be undone, and otherwise what was kept.
            &&& (flushed ==> now.undoable is None) ==> {
                &&& now.undoable is Some ==> spec_connection_step(
                    Place::Inside,
                    spec_registered(FileSeen::Plain, leftover, now.database.seen, flushed),
                    spec_has_bytes(now.database),
                    false,
                ) == ConnectionStep::Refuse
                &&& !now.replaced || flushed ==> spec_account_reads(
                    now,
                    FileSeen::Plain,
                    leftover,
                    flushed,
                ) == Some(kept)
            }
            // After the next start, before or without a move of its own.
            &&& next.undoable is None
            &&& spec_account_reads(next, next.database.seen, leftover, flushed) == Some(kept)
        }),
    decreases steps.len(),
{
    if steps.len() > 0 {
        lemma_db6_the_name_never_loses_the_database(
            start,
            steps.drop_last(),
            kept,
            leftover,
            flushed,
        );
    }
}

/// DB-6. A move in values, of a database that holds 7: a copy left over that
/// holds 9 is not what is opened; a copy that is half written, or whole, or
/// not on the disk as the machine stops, leaves the original, and so does a
/// deleted log that comes back beside it; the rename puts the copy under the
/// name, where the account opens it once the directory is flushed, and the
/// machine stopping before that may leave either; what was written to the copy
/// before that would be lost; and a log that held something at the rename, or
/// came back later, would have ruined the copy.
pub proof fn lemma_db6_a_move_in_values()
    ensures
        ({
            let facts = MoveFacts {
                original_held: true,
                log: Beside::Absent,
                journal: Beside::Absent,
                beside_flushed: true,
                copy_intact: true,
                copy_same: true,
                copy_flushed: true,
                copy_seen: FileSeen::Other,
            };
            let half = FileModel { seen: FileSeen::Other, whole: None, on_disk: false };
            let written = FileModel { seen: FileSeen::Other, whole: Some(7), on_disk: false };
            let a_log = BesideModel { log: true, journal: false, on_disk: true };
            let deleted = BesideModel { log: false, journal: false, on_disk: false };
            let gone = BesideModel { log: false, journal: false, on_disk: true };
            let stop = MoveStep::MachineStops {
                undone: false,
                database: half,
                beside: a_log,
                copy: half,
            };
            let undo = MoveStep::MachineStops {
                undone: true,
                database: half,
                beside: a_log,
                copy: half,
            };
            let start = DirectoryModel {
                database: spec_plain_database(7),
                beside: a_log,
                copy: spec_encrypted_database(9),
                replaced: false,
                undoable: None,
            };
            let held = spec_move_step(start, MoveStep::BesideBecomes(deleted));
            let begun = spec_move_step(held, MoveStep::CopyBecomes(half));
            let copied = spec_move_step(begun, MoveStep::CopyBecomes(written));
            let lost = spec_move_step(copied, stop);
            let flushed = spec_move_step(copied, MoveStep::CopyBecomes(spec_encrypted_database(7)));
            let ready = spec_move_step(flushed, MoveStep::BesideBecomes(gone));
            let kept = spec_move_step(
                ready,
                MoveStep::Ends(MoveFacts { copy_same: false, ..facts }),
            );
            let renamed = spec_move_step(ready, MoveStep::Ends(facts));
            let moved = spec_move_step(renamed, MoveStep::DirectoryFlushed);
            let undone = spec_move_step(renamed, undo);
            let written_to = DirectoryModel { database: spec_encrypted_database(8), ..renamed };
            let with_log = spec_move_step(
                DirectoryModel { beside: a_log, ..ready },
                MoveStep::Ends(facts),
            );
            let too_early = spec_move_step(flushed, MoveStep::Ends(facts));
            // Whatever the copy is, the original is opened, without a key.
            &&& spec_account_reads(start, FileSeen::Plain, true, false) == Some(7int)
            &&& spec_account_reads(begun, FileSeen::Plain, true, false) == Some(7int)
            &&& spec_account_reads(copied, FileSeen::Plain, true, false) == Some(7int)
            &&& spec_account_reads(lost, FileSeen::Plain, true, false) == Some(7int)
            &&& lost.database == spec_plain_database(7)
            &&& lost.beside == a_log
            &&& lost.copy == half
            &&& kept == ready
            &&& spec_account_reads(kept, FileSeen::Plain, true, false) == Some(
                7int,
            )
            // The rename, before the directory is flushed: nothing is opened.
            &&& renamed.database == spec_encrypted_database(7)
            &&& renamed.copy == spec_no_file()
            &&& renamed.replaced
            &&& renamed.undoable == Some(spec_plain_database(7))
            &&& spec_account_reads(renamed, FileSeen::Plain, false, false) == None::<
                int,
            >
            // The machine stopping then, which leaves the one or the other.
            &&& spec_move_step(renamed, stop) == moved
            &&& undone.database == spec_plain_database(7)
            &&& undone.beside == gone
            &&& undone.copy == spec_encrypted_database(7)
            &&& !undone.replaced
            &&& spec_account_reads(undone, FileSeen::Plain, true, false) == Some(
                7int,
            )
            // Flushed, the machine stopping after that, and the next start.
            &&& moved.database == spec_encrypted_database(7)
            &&& moved.undoable is None
            &&& spec_move_step(moved, stop) == moved
            &&& spec_move_step(moved, undo) == moved
            &&& spec_account_reads(moved, FileSeen::Plain, false, true) == Some(7int)
            &&& spec_account_reads(moved, FileSeen::Other, false, false) == Some(7int)
            &&& spec_reads(moved.database, false) == None::<
                int,
            >
            // What nobody may do before the flush: a start that asks without
            // one opens the copy, and what is written to it then is lost.
            &&& spec_account_reads(renamed, FileSeen::Other, false, false) == Some(7int)
            &&& spec_account_reads(spec_move_step(written_to, undo), FileSeen::Plain, true, false)
                == Some(
                7int,
            )
            // What the facts must not be wrong about: a log that is there,
            // and one whose removal is not on the disk.
            &&& !spec_facts_hold(DirectoryModel { beside: a_log, ..ready }, facts, 7)
            &&& with_log.database.whole == None::<int>
            &&& !spec_facts_hold(flushed, facts, 7)
            &&& too_early.database == spec_encrypted_database(7)
            &&& spec_move_step(too_early, stop).database.whole == None::<
                int,
            >
            // A check of the copy that was not made is wrong about nothing.
            &&& spec_facts_hold(
                ready,
                MoveFacts { copy_seen: FileSeen::Unreadable, copy_flushed: false, ..facts },
                7,
            )
        }),
{
}

} // verus!
