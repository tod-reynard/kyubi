// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The source panel: which source of its row a source panel shows.
//!
//! Component 31 of [verification.md](../../../../docs/verification.md),
//! property RN-13. `timeline::ViewSource` opens a panel with a row's
//! original JSON. "The panel keeps the source it took when it opened, and
//! shows it once the account's mirror of the room's timeline no longer holds
//! the row"
//! ([features-and-mscs.md](../../../../docs/features-and-mscs.md#the-generic-fallback-and-view-source)).
//! Whenever it draws, copies or describes itself the panel asks here (D15):
//!
//! - [`source_shown`]: nothing, the source the account's mirror holds for
//!   the row, or the source the panel took when it opened.
//!
//! Nothing here holds a source: the inputs say what is held, and where.
use vstd::prelude::*;

verus! {

/// RN-13. The source a source panel shows. Nothing once its account is no
/// longer held; while the account's mirror holds the row, the mirror's
/// source, and nothing when the mirror's row has none; once the mirror no
/// longer holds the row, the source the panel took when it opened, if it
/// took one.
pub closed spec fn spec_source_shown(
    account_held: bool,
    mirror: MirrorRow,
    taken: bool,
) -> SourceShown {
    if !account_held {
        SourceShown::Nothing
    } else {
        match mirror {
            MirrorRow::WithSource => SourceShown::Mirror,
            MirrorRow::WithoutSource => SourceShown::Nothing,
            MirrorRow::Absent => if taken {
                SourceShown::Taken
            } else {
                SourceShown::Nothing
            },
        }
    }
}

/// What an account's mirror of a room's timeline holds for a source panel's
/// row.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MirrorRow {
    /// The mirror does not hold the row.
    Absent,
    /// The mirror holds the row, and the row has no source.
    WithoutSource,
    /// The mirror holds the row with a source.
    WithSource,
}

/// Which source a source panel shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SourceShown {
    /// No source.
    Nothing,
    /// The source of the row the account's mirror holds.
    Mirror,
    /// The source the panel took when it opened.
    Taken,
}

/// Decides which source a source panel shows. `account_held` says whether
/// the panel's account is held and not removed, `mirror` what the account's
/// mirror of the room's timeline holds for the panel's row, and `taken`
/// whether the panel holds a source it took when it opened.
///
/// RN-13: nothing once the account is gone; the mirror's source while the
/// mirror holds the row, which is nothing when that row has none; and the
/// taken source once the mirror no longer holds the row. Three readings the
/// owner has not confirmed are built in, as `kyubi-ui` had them on
/// 2026-12-13: the panel keeps showing what it took after the timeline
/// dropped the row; the mirror's row wins while it is held, so a later edit
/// replaces what was taken, and a held row without a source shows nothing
/// though the panel took one; and the panel shows nothing once its account
/// is removed. No precondition and no panic.
pub fn source_shown(account_held: bool, mirror: MirrorRow, taken: bool) -> (shown: SourceShown)
    ensures
        shown == spec_source_shown(account_held, mirror, taken),
        shown is Mirror <==> account_held && mirror is WithSource,
        shown is Taken <==> account_held && mirror is Absent && taken,
        // Reading: nothing once the account is removed.
        !account_held ==> shown is Nothing,
        // Reading: the mirror's row wins while it is held, a row without a
        // source too.
        account_held && mirror is WithoutSource ==> shown is Nothing,
        account_held && mirror is Absent && !taken ==> shown is Nothing,
{
    if !account_held {
        return SourceShown::Nothing;
    }
    match mirror {
        MirrorRow::WithSource => SourceShown::Mirror,
        MirrorRow::WithoutSource => SourceShown::Nothing,
        MirrorRow::Absent => {
            if taken {
                SourceShown::Taken
            } else {
                SourceShown::Nothing
            }
        },
    }
}

/// RN-13, in values: every case of a held account, and of one that is gone.
pub proof fn lemma_rn13_cases()
    ensures
        spec_source_shown(true, MirrorRow::WithSource, true) == SourceShown::Mirror,
        spec_source_shown(true, MirrorRow::WithSource, false) == SourceShown::Mirror,
        spec_source_shown(true, MirrorRow::WithoutSource, true) == SourceShown::Nothing,
        spec_source_shown(true, MirrorRow::WithoutSource, false) == SourceShown::Nothing,
        spec_source_shown(true, MirrorRow::Absent, true) == SourceShown::Taken,
        spec_source_shown(true, MirrorRow::Absent, false) == SourceShown::Nothing,
        spec_source_shown(false, MirrorRow::WithSource, true) == SourceShown::Nothing,
        spec_source_shown(false, MirrorRow::WithSource, false) == SourceShown::Nothing,
        spec_source_shown(false, MirrorRow::WithoutSource, true) == SourceShown::Nothing,
        spec_source_shown(false, MirrorRow::WithoutSource, false) == SourceShown::Nothing,
        spec_source_shown(false, MirrorRow::Absent, true) == SourceShown::Nothing,
        spec_source_shown(false, MirrorRow::Absent, false) == SourceShown::Nothing,
{
}

/// RN-13. A source is shown only where one is held, and the taken one only
/// once the mirror has let the row go: the mirror's source is shown only
/// when the mirror holds the row with one; the taken source only when the
/// panel took one and the mirror does not hold the row; whether the panel
/// took a source changes nothing while the mirror holds the row; and nothing
/// is shown for an account that is gone, whatever is held.
pub proof fn lemma_rn13_a_source_is_shown_only_where_one_is_held(
    account_held: bool,
    mirror: MirrorRow,
    taken: bool,
)
    ensures
        spec_source_shown(account_held, mirror, taken) is Mirror ==> mirror is WithSource,
        spec_source_shown(account_held, mirror, taken) is Taken ==> taken && mirror is Absent,
        !(mirror is Absent) ==> spec_source_shown(account_held, mirror, taken) == spec_source_shown(
            account_held,
            mirror,
            !taken,
        ),
        spec_source_shown(false, mirror, taken) is Nothing,
        account_held && mirror is Absent ==> (spec_source_shown(
            account_held,
            mirror,
            taken,
        ) is Taken <==> taken),
{
}

} // verus!
