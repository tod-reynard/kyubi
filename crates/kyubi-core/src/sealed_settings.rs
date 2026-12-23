// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sealed settings: which of an account's settings files counts and when an
//! old plain one may go (D620), and what becomes of a save, of a change made
//! in the app, and of the file, while sealed settings are edited as text
//! (D622).
//!
//! Component 129 of [verification.md](../../../docs/verification.md),
//! properties SD-1 to SD-8. The shell reads and opens the files, compares
//! their texts and says what it found; the core answers what is done. A file
//! that is there and could not be read is never passed as one that is not.
use vstd::prelude::*;

verus! {

/// SD-3. Whether something that is there could not be read, or the two files
/// say different things: nobody can say what the account's settings are.
pub closed spec fn spec_unknown(sealed: SealedFound, plain: PlainFound) -> bool {
    ||| sealed is Unopened
    ||| plain is Broken
    ||| sealed is Opened && plain is Whole && !plain->same
}

/// SD-1 to SD-3. Which file counts, and what becomes of the plain one.
pub closed spec fn spec_source(sealed: SealedFound, plain: PlainFound) -> AccountSource {
    if spec_unknown(sealed, plain) {
        AccountSource::Unread
    } else if sealed is Opened {
        AccountSource::Sealed { drop_plain: plain is Whole }
    } else if plain is Whole {
        AccountSource::Move
    } else {
        AccountSource::Nothing
    }
}

/// SD-5. Whether the editing session ends where there is no new text to take
/// first: never unasked, always when it is given up, and when the user is done
/// unless the file may hold something that is not in force.
pub closed spec fn spec_ends(wish: EditWish, disk: DiskText) -> bool {
    ||| wish is GiveUp
    ||| wish is Done && !(disk is Bad || disk is Unreadable)
}

/// SD-4 to SD-7. What becomes of what the file holds, of a change made in the
/// app that is not in it yet, and of the session.
pub closed spec fn spec_step(wish: EditWish, disk: DiskText, behind: bool) -> EditStep {
    if disk is Good {
        EditStep::Take
    } else if spec_ends(wish, disk) {
        EditStep::End
    } else if disk is Bad || wish is Done {
        EditStep::Refuse
    } else if disk is Same && behind {
        EditStep::Rewrite
    } else {
        EditStep::Wait
    }
}

/// What stands in the place of an account's sealed settings file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SealedFound {
    /// There is no such file.
    Missing,
    /// It opened, and its document was understood.
    Opened,
    /// It is there, and could not be read, opened or understood.
    Unopened,
}

/// What stands in the place of an account's old plain settings file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlainFound {
    /// There is no such file.
    None,
    /// There is exactly one, it parses, and the values that identify someone
    /// can be taken out of its text.
    Whole {
        /// Whether sealing it would give exactly the document the sealed file
        /// holds. It says something only where that file opened, and only
        /// where one registry of settings made both documents: which values
        /// are kept apart from the text is the registry's to say.
        same: bool,
    },
    /// Anything else: it does not parse, there are two, a link leads nowhere,
    /// or it cannot be read.
    Broken,
}

/// Where an account's settings come from, and what becomes of its files.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AccountSource {
    /// The account has no settings of its own.
    Nothing,
    /// The sealed document counts.
    Sealed {
        /// Whether the plain file is left over from a move and may be deleted.
        drop_plain: bool,
    },
    /// The plain file is to be sealed. This answer deletes nothing: the shell
    /// writes the sealed copy, looks at both files anew and asks again, and
    /// the plain file goes only on `Sealed` with `drop_plain`.
    Move,
    /// Every setting counts as its safest value, no file is touched, and
    /// changes are refused.
    Unread,
}

/// What is wanted of an editing session.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditWish {
    /// The user is editing.
    Live,
    /// The user said that the editing is done.
    Done,
    /// The settings editor closed, the account stopped, kyubi quits, or the
    /// user discards what the file holds and kyubi has not taken.
    GiveUp,
}

/// What the file of an editing session holds, once it has settled: the shell
/// passes a text, or that the file is gone, only when that has stayed so for
/// the time it waits for a save to settle.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DiskText {
    /// The file is not there, and has stayed away for that time. Some editors
    /// save by deleting and creating.
    Gone,
    /// It is there, and could not be read now.
    Unreadable,
    /// It holds what kyubi last wrote to it or last took from it.
    Same,
    /// It holds another text, which can be taken whole.
    Good,
    /// It holds another text, with a mistake in it, or one that was to be
    /// applied and could not be. A text that sets a value that identifies
    /// someone has a mistake in it (D621).
    Bad,
}

/// What an editing session does next.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditStep {
    /// Nothing; the session goes on.
    Wait,
    /// The text is applied, and the core is asked again at once for the same
    /// wish: with `Same` if it was applied, with `Bad` if it could not be.
    Take,
    /// What is wrong is said, the settings stay as they are, and the session
    /// goes on with its file.
    Refuse,
    /// The app's present text is written to the file; the session goes on.
    Rewrite,
    /// The file is deleted, if it is there, and the session ends.
    End,
}

/// Decides which of an account's settings files counts and what becomes of the
/// plain one, each time its settings are read while the state key is open: at
/// its start, after a move, and at any time in a run.
///
/// SD-1: an account has no settings of its own exactly when neither file is
/// there. SD-2: the plain file may go exactly when the sealed one opened and
/// holds the same, and is moved exactly when there is no sealed one and it can
/// be moved whole. SD-3: where something that is there could not be read, or
/// the two say different things, the settings count as unread, so a sealed
/// file that did not open is never written over. SD-8: no precondition and no
/// panic.
pub fn account_settings_source(sealed: SealedFound, plain: PlainFound) -> (source: AccountSource)
    ensures
        source == spec_source(sealed, plain),
        // SD-1. Nothing only where nothing is.
        source is Nothing <==> sealed is Missing && plain is None,
        // SD-2. The leftover of a move goes, and nothing else does.
        source == (AccountSource::Sealed { drop_plain: true }) <==> sealed is Opened && plain == (
        PlainFound::Whole { same: true }),
        // SD-2. The sealed document alone.
        source == (AccountSource::Sealed { drop_plain: false }) <==> sealed is Opened
            && plain is None,
        // SD-2. A move writes no sealed file over another, and does not ask
        // how the two compare.
        source is Move <==> sealed is Missing && (plain == (PlainFound::Whole { same: true })
            || plain == (PlainFound::Whole { same: false })),
        // SD-3. A sealed file that did not open, whatever stands beside it.
        sealed is Unopened ==> source is Unread,
        // SD-3. A plain file that could not be read, whatever stands beside it.
        plain is Broken ==> source is Unread,
        // SD-3. Two files that say different things.
        sealed is Opened && plain == (PlainFound::Whole { same: false }) ==> source is Unread,
{
    match (sealed, plain) {
        (SealedFound::Missing, PlainFound::None) => AccountSource::Nothing,
        (SealedFound::Missing, PlainFound::Whole { .. }) => AccountSource::Move,
        (SealedFound::Opened, PlainFound::None) => AccountSource::Sealed { drop_plain: false },
        (SealedFound::Opened, PlainFound::Whole { same: true }) => AccountSource::Sealed {
            drop_plain: true,
        },
        _ => AccountSource::Unread,
    }
}

/// Decides what an editing session does: each time its file or the app's
/// settings may have changed, after each text it took, and when the session is
/// to end. `behind` says that a change was made in the app since the file last
/// held what the app has, and is not in the file yet.
///
/// SD-4: a text is applied exactly when it is a new one without a mistake,
/// whatever is wanted of the session and whatever was changed in the app.
/// SD-5: the session never ends unasked; given up, it ends unless there is a
/// text to take first; done, it ends exactly when the file is gone or holds
/// nothing new. SD-6: what is wrong is said exactly where that keeps a session
/// from ending, and of a mistake while the user edits. SD-7: a change made in
/// the app is written to the file exactly while the user edits and the file
/// holds what kyubi last wrote to it or took from it, so no save is written
/// over. SD-8: no precondition and no panic.
pub fn text_edit_step(wish: EditWish, disk: DiskText, behind: bool) -> (step: EditStep)
    ensures
        step == spec_step(wish, disk, behind),
        // SD-4. Every new text that can be taken is, and no other.
        step is Take <==> disk is Good,
        // SD-5. While the user edits, the session goes on.
        wish is Live ==> !(step is End),
        // SD-5. Given up, it ends once there is no text to take.
        wish is GiveUp ==> (step is End <==> !(disk is Good)),
        // SD-5. Done, it ends where nothing typed can be lost.
        wish is Done ==> (step is End <==> disk is Gone || disk is Same),
        // SD-6. What is refused, and so said.
        step is Refuse <==> (wish is Live && disk is Bad) || (wish is Done && (disk is Bad
            || disk is Unreadable)),
        // SD-6. What is waited for in silence.
        step is Wait <==> wish is Live && (disk is Gone || disk is Unreadable || (disk is Same
            && !behind)),
        // SD-7. The file follows the app while the user edits, and only where
        // it holds what kyubi last wrote or took: no save is written over.
        step is Rewrite <==> wish is Live && disk is Same && behind,
{
    match (wish, disk) {
        (_, DiskText::Good) => EditStep::Take,
        (EditWish::GiveUp, _) | (EditWish::Done, DiskText::Gone | DiskText::Same) => { EditStep::End
        },
        (_, DiskText::Bad) | (EditWish::Done, DiskText::Unreadable) => EditStep::Refuse,
        (EditWish::Live, DiskText::Same) if behind => EditStep::Rewrite,
        (EditWish::Live, DiskText::Gone | DiskText::Unreadable | DiskText::Same) => { EditStep::Wait
        },
    }
}

/// SD-2. A move that is cut short is finished when the files are next looked
/// at: a plain file is moved; found again beside the sealed copy of itself it
/// only goes; and without it the sealed copy counts. So no look between takes
/// the settings from nowhere, or as unread.
pub proof fn lemma_sd2_a_move_cut_short_is_finished(same: bool)
    ensures
        spec_source(SealedFound::Missing, PlainFound::Whole { same }) == AccountSource::Move,
        spec_source(SealedFound::Opened, PlainFound::Whole { same: true }) == (
        AccountSource::Sealed { drop_plain: true }),
        spec_source(SealedFound::Opened, PlainFound::None) == (AccountSource::Sealed {
            drop_plain: false,
        }),
{
}

/// SD-4 and SD-5. What follows a text that was to be taken. The next answer is
/// never to take it again. Applied, it ends the session that was to end, and
/// the other goes on. Not applied, it is refused, and the session keeps its
/// file, unless it was given up.
pub proof fn lemma_sd5_what_follows_a_take(wish: EditWish, behind: bool)
    ensures
        spec_step(wish, DiskText::Good, behind) is Take,
        // Asked again, whatever came of it, no session takes twice.
        !(spec_step(wish, DiskText::Same, behind) is Take),
        !(spec_step(wish, DiskText::Bad, behind) is Take),
        // It was applied.
        spec_step(EditWish::Live, DiskText::Same, false) is Wait,
        spec_step(EditWish::Live, DiskText::Same, true) is Rewrite,
        spec_step(EditWish::Done, DiskText::Same, behind) is End,
        spec_step(EditWish::GiveUp, DiskText::Same, behind) is End,
        // It could not be applied.
        spec_step(EditWish::Live, DiskText::Bad, behind) is Refuse,
        spec_step(EditWish::Done, DiskText::Bad, behind) is Refuse,
        spec_step(EditWish::GiveUp, DiskText::Bad, behind) is End,
{
}

/// SD-7. A change made in the app that is not in the file changes one answer,
/// which is to wait at a file that holds nothing new, and no other: it neither
/// holds back a save nor keeps or ends a session.
pub proof fn lemma_sd7_behind_changes_one_answer(wish: EditWish, disk: DiskText)
    ensures
        spec_step(wish, disk, true) != spec_step(wish, disk, false) <==> wish is Live
            && disk is Same,
{
}

/// SD-7. The change stays owed: while the user edits and the file is gone,
/// could not be read or holds a mistake, nothing is written or taken and the
/// session goes on; it is written once the file holds again what kyubi last
/// wrote to it or took from it.
pub proof fn lemma_sd7_a_change_stays_owed(disk: DiskText)
    requires
        disk is Gone || disk is Unreadable || disk is Bad,
    ensures
        !(disk is Bad) ==> spec_step(EditWish::Live, disk, true) is Wait,
        disk is Bad ==> spec_step(EditWish::Live, disk, true) is Refuse,
        spec_step(EditWish::Live, DiskText::Same, true) is Rewrite,
{
}

} // verus!
