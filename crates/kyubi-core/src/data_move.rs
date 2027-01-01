// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The move of the data folder: what a start on Windows does next, when
//! kyubi's data is still in the folder that roams (B621, D792).
//!
//! Component 149 of [verification.md](../../../docs/verification.md), "The
//! move of the data folder", properties DM-1 to DM-9. A wrong answer can
//! delete every account's encryption keys, or start kyubi with an empty
//! folder while they are in another.
//!
//! The data was in OLD (`Roaming\kyubi\data`) and is to be in NEW
//! (`Local\kyubi\data`). Where the two are on different volumes it goes
//! through ASIDE (`Roaming\kyubi\data.moving`). The shell looks at the three,
//! asks [`next_step`], does what it says, and looks and asks again, until the
//! answer is [`MoveStep::UseNew`], [`MoveStep::UseOld`] or [`MoveStep::Stop`].
//! No path is passed in.
use vstd::prelude::*;

verus! {

/// DM-1 to DM-5, DM-9. What a start does next.
pub closed spec fn spec_next_step(old: Place, aside: Place, new: Place) -> MoveStep {
    match new {
        Place::Unusable | Place::Stays => MoveStep::Stop,
        Place::Holds => match aside {
            Place::Holds | Place::Bare => MoveStep::DeleteAside,
            Place::Missing | Place::Unusable | Place::Stays => MoveStep::UseNew {
                old_left: old is Holds || old is Stays,
            },
        },
        Place::Missing | Place::Bare => match aside {
            Place::Unusable | Place::Stays => MoveStep::Stop,
            Place::Holds => MoveStep::CopyAside,
            Place::Bare => MoveStep::DeleteAside,
            Place::Missing => match old {
                Place::Unusable => MoveStep::Stop,
                Place::Holds => MoveStep::MoveOld,
                Place::Stays => MoveStep::UseOld,
                Place::Missing | Place::Bare => MoveStep::UseNew { old_left: false },
            },
        },
    }
}

/// What the shell saw of one of the three places.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// There is nothing of the name.
    Missing,
    /// A folder with no entry, or with the lock file alone: nothing in it can
    /// be lost.
    Bare,
    /// Anything else: there is something in it. NEW is given so only once the
    /// folder it is in was flushed to the disk in this start, after NEW was
    /// seen in it; where that failed, NEW is [`Place::Unusable`].
    Holds,
    /// The shell could not tell what is there; or [`MoveStep::CopyAside`] or
    /// [`MoveStep::DeleteAside`] failed in this start, and then ASIDE is given
    /// so until the next.
    Unusable,
    /// OLD alone: it holds something, as [`Place::Holds`], and
    /// [`MoveStep::MoveOld`] failed in this start, so that it is still where
    /// it was. What it holds is looked at again after the failure: if nothing
    /// of the name is there any more, OLD is [`Place::Missing`]. The shell
    /// gives it for neither of the other two, where it counts as
    /// [`Place::Unusable`].
    Stays,
}

/// What a start does next.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MoveStep {
    /// Remove NEW if it is there, which is bare, with a call that removes no
    /// folder that holds something. Then rename OLD to NEW or, where the two
    /// are on different volumes, to ASIDE, which is missing.
    MoveOld,
    /// Delete PARTIAL, copy ASIDE to it, flush and compare every file, remove
    /// NEW if it is there, as above, and rename PARTIAL to NEW.
    CopyAside,
    /// Delete ASIDE with all that is in it: NEW has its data, or it is bare.
    /// The shell renames it to `data.done` first, so that nothing half deleted
    /// is ever ASIDE; the lemmas do without that.
    DeleteAside,
    /// There is nothing more to move. Open NEW, or create it where there is
    /// no data anywhere. Only this answer lets anything open or create it.
    UseNew {
        /// Whether OLD holds data too, which stays there unused, and of which
        /// the user is told.
        old_left: bool,
    },
    /// Open OLD where it is, for this run: it could not be moved, and the
    /// other two hold nothing. The next start tries again.
    UseOld,
    /// Open and create nothing, and tell the user: there may be data that the
    /// shell cannot reach, and a new, empty folder would hide it, and would
    /// have it deleted later if it is in ASIDE.
    Stop,
}

/// DM-6. A place, as the specification follows it.
pub ghost struct Folder {
    /// What it looks like.
    pub seen: Place,
    /// The data it holds complete, by a number that stands for one
    /// installation's data; `None` where nothing is, or only a part, or a copy
    /// that kyubi has since gone on without.
    pub whole: Option<int>,
}

/// DM-6. Whether the rename that made NEW is on the disk; if not, a machine
/// that stops may leave it undone.
pub ghost enum Renamed {
    /// It is, or NEW was not made by a rename.
    OnDisk,
    /// Undone, NEW is OLD again.
    FromOld,
    /// Undone, NEW is PARTIAL again, which is rubbish.
    FromPartial,
}

/// DM-6. The three places. PARTIAL is not followed, since nothing reads what
/// an earlier start left of it.
pub ghost struct Folders {
    /// OLD.
    pub old: Folder,
    /// ASIDE.
    pub aside: Folder,
    /// NEW.
    pub new: Folder,
    /// The rename that made NEW.
    pub renamed: Renamed,
}

/// DM-6. What the shell can tell when it looks: of each place, whether it is
/// told as it is, or as [`Place::Unusable`].
pub ghost struct Sight {
    /// OLD.
    pub old: bool,
    /// Whether the move of OLD failed in this start, so that an OLD that holds
    /// something is told as [`Place::Stays`].
    pub old_stays: bool,
    /// ASIDE.
    pub aside: bool,
    /// NEW, and whether its name was flushed.
    pub new: bool,
}

/// DM-6. How far a step came.
pub ghost enum Reach {
    /// It failed or was stopped before it changed anything.
    NotBegun,
    /// It failed or was stopped in the middle. A copy left PARTIAL
    /// incomplete, NEW may have been removed where it was bare, and a deletion
    /// left some of the files or, if `emptied`, the bare folder.
    PartWay {
        /// Whether no file is left of what is deleted.
        emptied: bool,
    },
    /// It was done.
    Done,
}

/// DM-6. What happens to the places, one thing at a time.
pub ghost enum MoveEvent {
    /// A start looks and asks, and does what it is told, so far. One that is
    /// interrupted is followed by others, of this start or the next.
    Asks {
        /// What it can tell.
        sight: Sight,
        /// Whether OLD and NEW are on one volume.
        one_volume: bool,
        /// How far it comes.
        reach: Reach,
        /// The data of an installation that begins here, if one does.
        fresh: int,
    },
    /// An older version of kyubi runs: it knows OLD alone, and where that
    /// holds nothing it begins an installation there.
    OlderVersionRuns {
        /// The data of that installation.
        fresh: int,
    },
    /// The machine stops, and what was not on the disk may be undone.
    MachineStops {
        /// Whether the rename that made NEW is undone, if it can be.
        new_undone: bool,
        /// Whether ASIDE is OLD again, if it can be: it holds something, and
        /// nothing was made under the name OLD since.
        aside_undone: bool,
    },
}

/// DM-6. A place with nothing of the name.
pub closed spec fn spec_no_folder() -> Folder {
    Folder { seen: Place::Missing, whole: None }
}

/// DM-6. A folder with nothing in it to lose.
pub closed spec fn spec_bare_folder() -> Folder {
    Folder { seen: Place::Bare, whole: None }
}

/// DM-6. A folder that holds `data`, complete.
pub closed spec fn spec_whole_folder(data: int) -> Folder {
    Folder { seen: Place::Holds, whole: Some(data) }
}

/// DM-6. A folder that holds something, but not complete.
pub closed spec fn spec_broken_folder() -> Folder {
    Folder { seen: Place::Holds, whole: None }
}

/// DM-6. What the shell gives for a place.
pub closed spec fn spec_told(folder: Folder, can_tell: bool) -> Place {
    if can_tell {
        folder.seen
    } else {
        Place::Unusable
    }
}

/// DM-6. What the shell gives for OLD, of which it knows whether its move
/// failed in this start.
pub closed spec fn spec_old_told(folder: Folder, sight: Sight) -> Place {
    if sight.old && sight.old_stays && folder.seen is Holds {
        Place::Stays
    } else {
        spec_told(folder, sight.old)
    }
}

/// DM-6. The answer to a start that looks at the places.
pub closed spec fn spec_answer(folders: Folders, sight: Sight) -> MoveStep {
    spec_next_step(
        spec_old_told(folders.old, sight),
        spec_told(folders.aside, sight.aside),
        spec_told(folders.new, sight.new),
    )
}

/// DM-6. A place after kyubi ran on `used`, another one. That may have changed
/// the data there, so a copy of the same data is out of date from then on, and
/// no longer complete.
pub closed spec fn spec_overtaken(folder: Folder, used: Folder) -> Folder {
    if folder.whole is Some && folder.whole == used.whole {
        Folder { whole: None, ..folder }
    } else {
        folder
    }
}

/// DM-6. The places after some version found nothing in OLD and began an
/// installation there. Its number is no other's: with one that is, nothing
/// happens.
pub closed spec fn spec_begun_in_old(before: Folders, fresh: int) -> Folders {
    if spec_kept(before, fresh) {
        before
    } else {
        Folders {
            old: spec_whole_folder(fresh),
            // A folder made after a rename on its volume is not on the disk
            // without it.
            renamed: if before.renamed is FromOld {
                Renamed::OnDisk
            } else {
                before.renamed
            },
            ..before
        }
    }
}

/// DM-6. The places after kyubi ran on OLD, where it is.
pub closed spec fn spec_old_used(before: Folders, fresh: int) -> Folders {
    if before.old.seen is Holds {
        Folders {
            aside: spec_overtaken(before.aside, before.old),
            new: spec_overtaken(before.new, before.old),
            ..before
        }
    } else {
        spec_begun_in_old(before, fresh)
    }
}

/// DM-6. The places after kyubi ran on NEW.
pub closed spec fn spec_new_used(before: Folders, fresh: int) -> Folders {
    if before.new.seen is Holds {
        Folders {
            old: spec_overtaken(before.old, before.new),
            aside: spec_overtaken(before.aside, before.new),
            ..before
        }
    } else if spec_kept(before, fresh) {
        before
    } else {
        Folders { new: spec_whole_folder(fresh), ..before }
    }
}

/// DM-6. The places after a step that was done, or as far as it came. Nothing
/// here looks whether the step is a wise one: it overwrites and deletes what
/// is in its way.
pub closed spec fn spec_worked(
    before: Folders,
    step: MoveStep,
    one_volume: bool,
    reach: Reach,
    fresh: int,
) -> Folders {
    match (step, reach) {
        (_, Reach::NotBegun) => before,
        (MoveStep::Stop, _) => before,
        (MoveStep::MoveOld, Reach::PartWay { .. })
        | (MoveStep::CopyAside, Reach::PartWay { .. }) => Folders {
            new: spec_no_folder(),
            ..before
        },
        (MoveStep::MoveOld, Reach::Done) => if one_volume {
            Folders { old: spec_no_folder(), new: before.old, renamed: Renamed::FromOld, ..before }
        } else {
            Folders { old: spec_no_folder(), aside: before.old, ..before }
        },
        (MoveStep::CopyAside, Reach::Done) => Folders {
            new: before.aside,
            renamed: Renamed::FromPartial,
            ..before
        },
        (MoveStep::DeleteAside, Reach::PartWay { emptied }) => Folders {
            aside: if emptied || before.aside.seen is Bare {
                spec_bare_folder()
            } else {
                spec_broken_folder()
            },
            ..before
        },
        (MoveStep::DeleteAside, Reach::Done) => Folders { aside: spec_no_folder(), ..before },
        (MoveStep::UseNew { .. }, _) => spec_new_used(before, fresh),
        (MoveStep::UseOld, _) => spec_old_used(before, fresh),
    }
}

/// DM-6. The places after a machine stopped, with the rename that made NEW
/// undone or not. What it leaves is on the disk.
pub closed spec fn spec_new_undone(before: Folders, undone: bool) -> Folders {
    match before.renamed {
        Renamed::FromOld if undone => Folders {
            old: before.new,
            new: spec_no_folder(),
            renamed: Renamed::OnDisk,
            ..before
        },
        Renamed::FromPartial if undone => Folders {
            new: spec_no_folder(),
            renamed: Renamed::OnDisk,
            ..before
        },
        _ => Folders { renamed: Renamed::OnDisk, ..before },
    }
}

/// DM-6. The places after one more thing happened.
pub closed spec fn spec_after(before: Folders, event: MoveEvent) -> Folders {
    match event {
        MoveEvent::Asks { sight, one_volume, reach, fresh } => spec_worked(
        // NEW is told as it is only once its name is on the disk.

            if sight.new {
                Folders { renamed: Renamed::OnDisk, ..before }
            } else {
                before
            },
            spec_answer(before, sight),
            one_volume,
            reach,
            fresh,
        ),
        // Where it goes on with data in OLD of which NEW has a copy, that copy
        // is not followed as overtaken: section 149, "Not proved".
        MoveEvent::OlderVersionRuns { fresh } => if before.old.seen is Holds {
            before
        } else {
            spec_begun_in_old(before, fresh)
        },
        MoveEvent::MachineStops { new_undone, aside_undone } => {
            let left = spec_new_undone(before, new_undone);
            if aside_undone && left.aside.seen is Holds && !(left.old.seen is Holds) {
                Folders { old: left.aside, aside: spec_no_folder(), ..left }
            } else {
                left
            }
        },
    }
}

/// DM-6. The places after a run of events.
pub closed spec fn spec_run(start: Folders, events: Seq<MoveEvent>) -> Folders
    decreases events.len(),
{
    if events.len() == 0 {
        start
    } else {
        spec_after(spec_run(start, events.drop_last()), events.last())
    }
}

/// DM-6. The places as the first start of this design finds them: OLD is
/// missing, bare or an installation's data, complete, and the other two hold
/// nothing.
pub closed spec fn spec_first_start(folders: Folders) -> bool {
    &&& folders.old == spec_no_folder() || folders.old == spec_bare_folder() || exists|data: int|
        folders.old == #[trigger] spec_whole_folder(data)
    &&& folders.aside == spec_no_folder()
    &&& folders.new == spec_no_folder() || folders.new == spec_bare_folder()
    &&& folders.renamed is OnDisk
}

/// DM-6. Whether one of the places holds this data, complete.
pub closed spec fn spec_kept(folders: Folders, data: int) -> bool {
    ||| folders.old.whole == Some(data)
    ||| folders.aside.whole == Some(data)
    ||| folders.new.whole == Some(data)
}

/// DM-7. The places after a start did up to `count` steps, each to its end.
pub closed spec fn spec_goes_on(
    folders: Folders,
    sight: Sight,
    one_volume: bool,
    count: nat,
) -> Folders
    decreases count,
{
    let step = spec_answer(folders, sight);
    if count == 0 || step is UseNew || step is UseOld || step is Stop {
        folders
    } else {
        spec_goes_on(
            spec_after(
                folders,
                MoveEvent::Asks { sight, one_volume, reach: Reach::Done, fresh: 0 },
            ),
            sight,
            one_volume,
            (count - 1) as nat,
        )
    }
}

/// DM-1 to DM-5, DM-9. What a start does next, from what it saw of the three places.
/// It holds the lock that keeps every other start of this version out
/// (`Local\kyubi\kyubi.lock`, D790), from before it looks until kyubi stops,
/// and has opened nothing in any of them.
pub fn next_step(old: Place, aside: Place, new: Place) -> (r: MoveStep)
    ensures
        r == spec_next_step(old, aside, new),
        // DM-1: NEW comes to be only where nothing is in it, and ASIDE is
        // taken before OLD.
        r is CopyAside <==> (new == Place::Missing || new == Place::Bare) && aside == Place::Holds,
        // DM-2: OLD is moved only where both of the others can take it.
        r is MoveOld <==> {
            &&& new == Place::Missing || new == Place::Bare
            &&& aside == Place::Missing
            &&& old == Place::Holds
        },
        // DM-3: ASIDE is deleted once NEW holds the data, or when it is bare.
        r is DeleteAside <==> {
            ||| new == Place::Holds && (aside == Place::Holds || aside == Place::Bare)
            ||| (new == Place::Missing || new == Place::Bare) && aside == Place::Bare
        },
        // DM-4: NEW is used when it holds the data, or when there is none.
        r is UseNew <==> {
            ||| new == Place::Holds && (aside == Place::Missing || aside == Place::Unusable || aside
                == Place::Stays)
            ||| {
                &&& new == Place::Missing || new == Place::Bare
                &&& aside == Place::Missing
                &&& old == Place::Missing || old == Place::Bare
            }
        },
        // DM-4: the user is told of what OLD holds, and only of that.
        r matches MoveStep::UseNew { old_left } ==> (old_left <==> old == Place::Holds || old
            == Place::Stays),
        // DM-5: where there may be data out of reach, nothing is done.
        r is Stop <==> {
            ||| new == Place::Unusable || new == Place::Stays
            ||| new != Place::Holds && (aside == Place::Unusable || aside == Place::Stays)
            ||| new != Place::Holds && aside == Place::Missing && old == Place::Unusable
        },
        // DM-9: OLD is used where it is only when it could not be moved, and
        // it is known that neither of the others holds anything.
        r is UseOld <==> {
            &&& old == Place::Stays
            &&& aside == Place::Missing
            &&& new == Place::Missing || new == Place::Bare
        },
{
    match new {
        Place::Unusable | Place::Stays => MoveStep::Stop,
        Place::Holds => match aside {
            Place::Holds | Place::Bare => MoveStep::DeleteAside,
            Place::Missing | Place::Unusable | Place::Stays => MoveStep::UseNew {
                old_left: matches!(old, Place::Holds | Place::Stays),
            },
        },
        Place::Missing | Place::Bare => match aside {
            Place::Unusable | Place::Stays => MoveStep::Stop,
            Place::Holds => MoveStep::CopyAside,
            Place::Bare => MoveStep::DeleteAside,
            Place::Missing => match old {
                Place::Unusable => MoveStep::Stop,
                Place::Holds => MoveStep::MoveOld,
                Place::Stays => MoveStep::UseOld,
                Place::Missing | Place::Bare => MoveStep::UseNew { old_left: false },
            },
        },
    }
}

/// DM-1 to DM-5, DM-9. Every answer, in values.
pub proof fn lemma_dm1_each_answer_in_values()
    ensures
// NEW holds the data: what is left of ASIDE goes, OLD stays.

        forall|old: Place| #[trigger]
            spec_next_step(old, Place::Holds, Place::Holds) == MoveStep::DeleteAside,
        forall|old: Place| #[trigger]
            spec_next_step(old, Place::Bare, Place::Holds) == MoveStep::DeleteAside,
        spec_next_step(Place::Missing, Place::Missing, Place::Holds) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Bare, Place::Missing, Place::Holds) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Holds, Place::Missing, Place::Holds) == (MoveStep::UseNew {
            old_left: true,
        }),
        spec_next_step(Place::Unusable, Place::Missing, Place::Holds) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Stays, Place::Missing, Place::Holds) == (MoveStep::UseNew {
            old_left: true,
        }),
        spec_next_step(Place::Missing, Place::Unusable, Place::Holds) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Bare, Place::Unusable, Place::Holds) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Holds, Place::Unusable, Place::Holds) == (MoveStep::UseNew {
            old_left: true,
        }),
        spec_next_step(Place::Unusable, Place::Unusable, Place::Holds) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Stays, Place::Unusable, Place::Holds) == (MoveStep::UseNew {
            old_left: true,
        }),
        // Nothing gives ASIDE as one that stays; it would count as unusable.
        spec_next_step(Place::Missing, Place::Stays, Place::Holds) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Bare, Place::Stays, Place::Holds) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Holds, Place::Stays, Place::Holds) == (MoveStep::UseNew {
            old_left: true,
        }),
        spec_next_step(Place::Unusable, Place::Stays, Place::Holds) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Stays, Place::Stays, Place::Holds) == (MoveStep::UseNew {
            old_left: true,
        }),
        // NEW is missing: ASIDE first, whatever OLD is.
        forall|old: Place| #[trigger]
            spec_next_step(old, Place::Holds, Place::Missing) == MoveStep::CopyAside,
        forall|old: Place| #[trigger]
            spec_next_step(old, Place::Bare, Place::Missing) == MoveStep::DeleteAside,
        forall|old: Place| #[trigger]
            spec_next_step(old, Place::Unusable, Place::Missing) == MoveStep::Stop,
        forall|old: Place| #[trigger]
            spec_next_step(old, Place::Stays, Place::Missing) == MoveStep::Stop,
        spec_next_step(Place::Missing, Place::Missing, Place::Missing) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Bare, Place::Missing, Place::Missing) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Holds, Place::Missing, Place::Missing) == MoveStep::MoveOld,
        spec_next_step(Place::Unusable, Place::Missing, Place::Missing) == MoveStep::Stop,
        spec_next_step(Place::Stays, Place::Missing, Place::Missing) == MoveStep::UseOld,
        // A bare NEW is as good as none.
        forall|old: Place| #[trigger]
            spec_next_step(old, Place::Holds, Place::Bare) == MoveStep::CopyAside,
        forall|old: Place| #[trigger]
            spec_next_step(old, Place::Bare, Place::Bare) == MoveStep::DeleteAside,
        forall|old: Place| #[trigger]
            spec_next_step(old, Place::Unusable, Place::Bare) == MoveStep::Stop,
        forall|old: Place| #[trigger]
            spec_next_step(old, Place::Stays, Place::Bare) == MoveStep::Stop,
        spec_next_step(Place::Missing, Place::Missing, Place::Bare) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Bare, Place::Missing, Place::Bare) == (MoveStep::UseNew {
            old_left: false,
        }),
        spec_next_step(Place::Holds, Place::Missing, Place::Bare) == MoveStep::MoveOld,
        spec_next_step(Place::Unusable, Place::Missing, Place::Bare) == MoveStep::Stop,
        spec_next_step(Place::Stays, Place::Missing, Place::Bare) == MoveStep::UseOld,
        // NEW cannot be told, or is given as one that stays, which nothing does.
        forall|old: Place, aside: Place| #[trigger]
            spec_next_step(old, aside, Place::Unusable) == MoveStep::Stop,
        forall|old: Place, aside: Place| #[trigger]
            spec_next_step(old, aside, Place::Stays) == MoveStep::Stop,
{
}

/// DM-6. Whatever happens, and wherever a step is stopped, data that was
/// complete in one of the places at some moment is complete in one of them at
/// every later moment: the installation's that was in OLD, and one that an
/// older version began there since.
pub proof fn lemma_dm6_no_data_is_lost(
    start: Folders,
    events: Seq<MoveEvent>,
    moment: int,
    data: int,
)
    requires
        spec_first_start(start),
        0 <= moment <= events.len(),
        spec_kept(spec_run(start, events.take(moment)), data),
    ensures
        spec_kept(spec_run(start, events), data),
    decreases events.len(),
{
    if moment == events.len() {
        assert(events.take(moment) =~= events);
    } else {
        let before = events.drop_last();
        assert(before.take(moment) =~= events.take(moment));
        lemma_dm6_no_data_is_lost(start, before, moment, data);
        lemma_run_is_sound(start, before);
        lemma_event_keeps_data(spec_run(start, before), events.last());
    }
}

/// DM-6. After whatever happened, a start that is told to use NEW finds
/// complete data in it, that of ASIDE if ASIDE still has any; or there is no
/// data in any of the places. One that is told to use OLD finds complete data
/// in it, and none in the two others, not even the same. So kyubi never starts
/// empty beside its data, and never leaves an installation's data behind that
/// it had set aside or moved.
pub proof fn lemma_dm6_what_is_used_is_complete(
    start: Folders,
    events: Seq<MoveEvent>,
    sight: Sight,
)
    requires
        spec_first_start(start),
    ensures
        ({
            let folders = spec_run(start, events);
            let step = spec_answer(folders, sight);
            &&& step is UseNew ==> {
                &&& folders.new.whole is Some || forall|data: int|
                    !#[trigger] spec_kept(folders, data)
                &&& folders.aside.whole is Some ==> folders.new.whole == folders.aside.whole
            }
            &&& step is UseOld ==> {
                &&& folders.old.whole is Some
                &&& folders.aside.whole is None
                &&& folders.new.whole is None
            }
        }),
{
    lemma_run_is_sound(start, events);
}

/// DM-6. What holds of the places at every moment.
spec fn spec_sound(folders: Folders) -> bool {
    // What is in NEW is complete, and the same data as ASIDE has complete.
    &&& folders.new.seen is Holds ==> folders.new.whole is Some
    &&& folders.new.seen is Holds && folders.aside.whole is Some ==> folders.aside.whole
        == folders.new.whole
    // OLD and ASIDE hold a part, or a copy out of date, only beside a NEW that
    // is there to stay.
    &&& folders.old.seen is Holds && folders.old.whole is None ==> folders.new.whole is Some
        && folders.renamed is OnDisk
    &&& folders.aside.seen is Holds && folders.aside.whole is None ==> folders.new.whole is Some
        && folders.renamed is OnDisk
    // Where the rename that made NEW can be undone, nothing is lost by that.
    &&& folders.renamed is FromOld ==> folders.old.seen is Missing && folders.new.whole is Some
    &&& folders.renamed is FromPartial ==> folders.new.whole is Some && folders.aside.whole
        == folders.new.whole
    // A place looks like what it is, and only one that holds something can
    // hold complete data.
    &&& spec_folder_sound(folders.old)
    &&& spec_folder_sound(folders.aside)
    &&& spec_folder_sound(folders.new)
}

/// DM-6. Whether a place looks like what it is.
spec fn spec_folder_sound(folder: Folder) -> bool {
    &&& folder.seen is Missing || folder.seen is Bare || folder.seen is Holds
    &&& folder.whole is Some ==> folder.seen is Holds
}

/// DM-6. The step of the induction: one more thing that happens leaves the
/// places sound, and every complete data in one of them.
proof fn lemma_event_keeps_data(before: Folders, event: MoveEvent)
    requires
        spec_sound(before),
    ensures
        spec_sound(spec_after(before, event)),
        forall|data: int|
            spec_kept(before, data) ==> #[trigger] spec_kept(spec_after(before, event), data),
{
}

/// DM-6. The places are sound after every run.
proof fn lemma_run_is_sound(start: Folders, events: Seq<MoveEvent>)
    requires
        spec_first_start(start),
    ensures
        spec_sound(spec_run(start, events)),
    decreases events.len(),
{
    if events.len() > 0 {
        lemma_run_is_sound(start, events.drop_last());
        lemma_event_keeps_data(spec_run(start, events.drop_last()), events.last());
    }
}

/// DM-7. A start that nothing interrupts is told to use NEW or OLD, or to stop,
/// after four steps at the most, whatever the places are, and to stop only
/// where it cannot tell what one of them is. It is told to use OLD exactly when
/// OLD holds something and could not be moved, and there was nothing in the
/// two others, all of which it can tell.
pub proof fn lemma_dm7_the_steps_end(folders: Folders, sight: Sight, one_volume: bool)
    requires
        !(folders.old.seen is Unusable || folders.old.seen is Stays),
        !(folders.aside.seen is Unusable || folders.aside.seen is Stays),
        !(folders.new.seen is Unusable || folders.new.seen is Stays),
    ensures
        ({
            let end = spec_answer(spec_goes_on(folders, sight, one_volume, 4), sight);
            &&& end is UseNew || end is UseOld || end is Stop
            &&& sight.old && sight.aside && sight.new ==> !(end is Stop)
            &&& end is UseOld <==> {
                &&& sight.old && sight.aside && sight.new
                &&& sight.old_stays && folders.old.seen is Holds
                &&& !(folders.aside.seen is Holds) && !(folders.new.seen is Holds)
            }
        }),
{
    reveal_with_fuel(spec_goes_on, 5);
}

/// DM-9. A move of OLD that fails, however far it came, keeps nobody from their
/// accounts: OLD is as it was, and the next answer of this start is to use it.
/// The next start is told to move it again.
pub proof fn lemma_dm9_a_failed_move_starts(
    folders: Folders,
    sight: Sight,
    one_volume: bool,
    reach: Reach,
    fresh: int,
)
    requires
        spec_answer(folders, sight) is MoveOld,
        !(reach is Done),
    ensures
        ({
            let failed = spec_after(folders, MoveEvent::Asks { sight, one_volume, reach, fresh });
            let again = Sight { old_stays: true, ..sight };
            let used = spec_after(
                failed,
                MoveEvent::Asks { sight: again, one_volume, reach: Reach::Done, fresh },
            );
            &&& failed.old == folders.old
            &&& spec_answer(failed, again) is UseOld
            &&& used.old == folders.old
            &&& spec_answer(used, sight) is MoveOld
        }),
{
}

/// DM-7. The moves of the design that nothing interrupts, in values.
pub proof fn lemma_dm7_a_move_in_values()
    ensures
        ({
            let none = spec_no_folder();
            let bare = spec_bare_folder();
            let one = spec_whole_folder(1);
            let two = spec_whole_folder(2);
            let all = Sight { old: true, old_stays: false, aside: true, new: true };
            let places = |old: Folder, aside: Folder, new: Folder|
                Folders { old, aside, new, renamed: Renamed::OnDisk };
            // One volume, NEW missing or bare: one rename.
            &&& spec_goes_on(places(one, none, none), all, true, 4) == (Folders {
                renamed: Renamed::FromOld,
                ..places(none, none, one)
            })
            &&& spec_goes_on(places(one, none, bare), all, true, 4).new
                == one
            // Two volumes: set aside, copied, deleted.
            &&& spec_goes_on(places(one, none, none), all, false, 1) == places(none, one, none)
            &&& spec_goes_on(places(one, none, none), all, false, 2) == (Folders {
                renamed: Renamed::FromPartial,
                ..places(none, one, one)
            })
            &&& spec_goes_on(places(one, none, none), all, false, 3) == places(none, none, one)
            &&& spec_goes_on(places(one, none, none), all, false, 4) == places(
                none,
                none,
                one,
            )
            // A deletion that was stopped goes on.
            &&& spec_goes_on(places(none, spec_broken_folder(), one), all, false, 4) == places(
                none,
                none,
                one,
            )
            // An older version ran while ASIDE held the data: its own stays in
            // OLD, and the installation's is used.
            &&& spec_goes_on(places(two, one, none), all, false, 4) == places(two, none, one)
            &&& spec_answer(places(two, none, one), all) == (MoveStep::UseNew {
                old_left: true,
            })
            // The longest way: a bare ASIDE goes first.
            &&& spec_answer(spec_goes_on(places(one, bare, none), all, false, 3), all)
                == MoveStep::DeleteAside
            &&& spec_goes_on(places(one, bare, none), all, false, 4) == places(none, none, one)
        }),
{
    reveal_with_fuel(spec_goes_on, 5);
}

/// DM-6. A copy and a deletion that are stopped or fail, a machine that stops
/// and an older version in between, in values.
pub proof fn lemma_dm6_a_stopped_move_in_values()
    ensures
        ({
            let none = spec_no_folder();
            let one = spec_whole_folder(1);
            let two = spec_whole_folder(2);
            let all = Sight { old: true, old_stays: false, aside: true, new: true };
            let places = |old: Folder, aside: Folder, new: Folder|
                Folders { old, aside, new, renamed: Renamed::OnDisk };
            let asks = |sight: Sight, reach: Reach|
                MoveEvent::Asks { sight, one_volume: false, reach, fresh: 9 };
            let part = Reach::PartWay { emptied: false };
            let aside_failed = Sight { aside: false, ..all };
            let renamed = places(none, one, none);
            let copied = Folders { renamed: Renamed::FromPartial, ..places(none, one, one) };
            // Stopped in the middle of the copy, and of the deletion.
            &&& spec_after(renamed, asks(all, part)) == renamed
            &&& spec_after(copied, asks(all, part)) == places(
                none,
                spec_broken_folder(),
                one,
            )
            // The machine stops before the copy's rename is on the disk: ASIDE
            // is still complete, and copied again.
            &&& spec_after(
                copied,
                MoveEvent::MachineStops { new_undone: true, aside_undone: false },
            ) == renamed
            &&& spec_after(renamed, asks(all, Reach::Done))
                == copied
            // An older version runs in between.
            &&& spec_after(renamed, MoveEvent::OlderVersionRuns { fresh: 2 }) == places(
                two,
                one,
                none,
            )
            // A copy that failed: kyubi does not start, and nothing changes.
            &&& spec_answer(renamed, aside_failed) == MoveStep::Stop
            &&& spec_after(renamed, asks(aside_failed, Reach::Done))
                == renamed
            // A deletion that failed: it starts all the same, and what is left
            // of ASIDE is out of date from then on.
            &&& spec_answer(copied, aside_failed) == (MoveStep::UseNew { old_left: false })
            &&& spec_after(copied, asks(aside_failed, Reach::Done)) == places(
                none,
                spec_broken_folder(),
                one,
            )
        }),
{
}

/// DM-9. A move of OLD that fails, in values.
pub proof fn lemma_dm9_a_failed_move_in_values()
    ensures
        ({
            let none = spec_no_folder();
            let bare = spec_bare_folder();
            let one = spec_whole_folder(1);
            let two = spec_whole_folder(2);
            let all = Sight { old: true, old_stays: false, aside: true, new: true };
            let places = |old: Folder, aside: Folder, new: Folder|
                Folders { old, aside, new, renamed: Renamed::OnDisk };
            let asks = |sight: Sight, reach: Reach|
                MoveEvent::Asks { sight, one_volume: false, reach, fresh: 9 };
            let part = Reach::PartWay { emptied: false };
            let stays = Sight { old_stays: true, ..all };
            let begun = places(one, none, none);
            // It failed at the rename, once a bare NEW was removed: OLD is as
            // it was.
            &&& spec_answer(places(one, none, bare), all) == MoveStep::MoveOld
            &&& spec_after(places(one, none, bare), asks(all, part))
                == begun
            // Kyubi uses OLD, where its data stays, and the next start moves it.
            &&& spec_answer(begun, stays) == MoveStep::UseOld
            &&& spec_answer(places(one, none, bare), stays) == MoveStep::UseOld
            &&& spec_after(begun, asks(stays, Reach::Done)) == begun
            &&& spec_answer(begun, all)
                == MoveStep::MoveOld
            // The rename was done and reported as failed: it goes on with ASIDE.
            &&& spec_answer(places(none, one, none), stays)
                == MoveStep::CopyAside
            // OLD beside data in ASIDE or NEW is another installation's: it is
            // not used, whether it can be moved or not.
            &&& spec_answer(places(two, one, none), stays) == MoveStep::CopyAside
            &&& spec_answer(places(two, none, one), stays) == (MoveStep::UseNew { old_left: true })
        }),
{
}

} // verus!
