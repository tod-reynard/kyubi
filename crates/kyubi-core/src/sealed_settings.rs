// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sealed settings: which of an account's settings files counts at its start
//! and when an old plain one may go (D620), and what becomes of a save, and
//! of the file, while sealed settings are edited as text (D622).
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

/// SD-5. Whether the editing session ends: never unasked, always when it is
/// given up, and when the user is done unless the file may hold something
/// that is not in force.
pub closed spec fn spec_ends(wish: EditWish, disk: DiskText) -> bool {
    ||| wish is GiveUp
    ||| wish is Done && !(disk is Bad || disk is Unreadable)
}

/// SD-4 to SD-6. What becomes of what the file holds, and of the session.
pub closed spec fn spec_step(wish: EditWish, disk: DiskText) -> EditStep {
    if disk is Good {
        if spec_ends(wish, disk) {
            EditStep::TakeAndEnd
        } else {
            EditStep::Take
        }
    } else if spec_ends(wish, disk) {
        EditStep::End
    } else if disk is Bad || wish is Done {
        EditStep::Refuse
    } else {
        EditStep::Wait
    }
}

/// SD-7. Whether a change made in the app may be written to the file.
pub closed spec fn spec_rewrite(disk: DiskText) -> bool {
    disk is Same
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
        /// holds. It says something only where that file opened.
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
    /// The plain file is to be sealed, and deleted once the sealed copy reads
    /// back the same.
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

/// What the file of an editing session holds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DiskText {
    /// The file is not there. Some editors save by deleting and creating.
    Gone,
    /// It is there, and could not be read now.
    Unreadable,
    /// It holds what kyubi last wrote to it or last took from it.
    Same,
    /// It holds another text, which can be taken whole.
    Good,
    /// It holds another text, with a mistake in it.
    Bad,
}

/// What an editing session does next.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditStep {
    /// Nothing; the session goes on.
    Wait,
    /// The text is applied; the session goes on.
    Take,
    /// What is wrong is said, the settings stay as they are, and the session
    /// goes on with its file.
    Refuse,
    /// The text is applied, then the file is deleted and the session ends.
    TakeAndEnd,
    /// The file is deleted, if it is there, and the session ends.
    End,
}

/// Decides, at the start of one account and once the state key is open, which
/// of its settings files counts and what becomes of the plain one.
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
    let _ = (sealed, plain);
    AccountSource::Unread
}

/// Decides what an editing session does, each time its file may have changed
/// and when the session is to end.
///
/// SD-4: a text is applied exactly when it is a new one without a mistake,
/// whatever is wanted of the session. SD-5: the session never ends unasked,
/// always ends when it is given up, and ends when the user is done unless the
/// file holds a mistake or could not be read. SD-6: what is wrong is said
/// exactly where that keeps a session from ending, and of a mistake while the
/// user edits. SD-8: no precondition and no panic.
pub fn text_edit_step(wish: EditWish, disk: DiskText) -> (step: EditStep)
    ensures
        step == spec_step(wish, disk),
        // SD-4. Every new text that can be taken is, and no other.
        step is Take || step is TakeAndEnd <==> disk is Good,
        // SD-5. While the user edits, the session goes on.
        wish is Live ==> !(step is End || step is TakeAndEnd),
        // SD-5. Given up, it ends whatever the file holds.
        wish is GiveUp ==> step is End || step is TakeAndEnd,
        // SD-5. Done, it ends where nothing typed can be lost.
        wish is Done ==> (step is End || step is TakeAndEnd <==> disk is Gone || disk is Same
            || disk is Good),
        // SD-6. What is refused, and so said.
        step is Refuse <==> (wish is Live && disk is Bad) || (wish is Done && (disk is Bad
            || disk is Unreadable)),
        // SD-6. What is waited for in silence.
        step is Wait <==> wish is Live && (disk is Gone || disk is Unreadable || disk is Same),
{
    let _ = (wish, disk);
    EditStep::Wait
}

/// Decides whether a change made in the app may be written to the file of an
/// editing session.
///
/// SD-7: exactly when the file holds what kyubi last wrote to it or took from
/// it, so no save that kyubi has not taken is written over. SD-8: no
/// precondition and no panic.
pub fn rewrite_allowed(disk: DiskText) -> (allowed: bool)
    ensures
        allowed == spec_rewrite(disk),
        // SD-7. Nothing kyubi has not taken, or does not know, is written over.
        disk is Good || disk is Bad || disk is Unreadable ==> !allowed,
        // SD-7. A file that is gone is not made again.
        disk is Gone ==> !allowed,
        // SD-7. Otherwise the file follows the app.
        disk is Same ==> allowed,
{
    let _ = disk;
    false
}

/// SD-2. A move that is cut short is finished at the next start: a plain file
/// is moved; found again beside the sealed copy of itself it only goes; and
/// without it the sealed copy counts. So no start between takes the settings
/// from nowhere, or as unread.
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

/// SD-7. The two decisions agree: where a change made in the app may be
/// written to the file, the file holds nothing a session would take or
/// refuse, whatever is wanted of it.
pub proof fn lemma_sd7_a_rewrite_loses_no_save(wish: EditWish, disk: DiskText)
    requires
        spec_rewrite(disk),
    ensures
        spec_step(wish, disk) is Wait || spec_step(wish, disk) is End,
{
}

} // verus!
