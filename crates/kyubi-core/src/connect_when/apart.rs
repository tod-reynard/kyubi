// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Profiles that never run at the same time (D596).
//!
//! Properties CW-7 to CW-17 of component 146 of
//! [verification.md](../../../../docs/verification.md).
//!
//! [`Connections`] holds the process's table of profiles
//! ([`Profiles`], component 92) and is the only way to change it, so no
//! profile is connected past the groups. Beside the table it holds the groups
//! of `privacy.timing.apart`, when each profile last ended, and which profile
//! waits to be connected, with its random wait. The reads of the table are
//! [`Connections::table`]'s.
//!
//! A profile *runs* from the moment it is connected until its last account
//! has ended: while it is active and while it is stopping. Two profiles are
//! *apart* when they stand in one group. One profile *waits* at a time.
//!
//! How the shell steps it, one step at a time:
//!
//! 1. The user picks a profile: [`Connections::ask`], with nothing agreed. On
//!    `Ask` it puts the question; after the user's yes it asks again with
//!    that list as `agreed`, a fresh seed for each, and after a no it does
//!    nothing.
//! 2. On `Waits` it disconnects each profile of `disconnect` at its own time
//!    with [`Connections::unload`], as if the user had disconnected it, as
//!    long as the profile that was asked for still waits; and it looks at
//!    [`Connections::held`].
//! 3. Each time a profile has ended it calls [`Connections::stopped`] and
//!    looks at `held` again; so it does after a change of the groups and
//!    whenever the time `held` gave is over.
//! 4. When that time is 0 it connects the profile that waits with
//!    [`Connections::connect_due`], or calls [`Connections::leave`] when the
//!    profile cannot be connected.
use crate::layout::ProfileRef;
#[cfg(verus_only)]
use crate::profiles::{
    Phase, spec_phase, spec_show, spec_show_step, spec_shown, spec_stopped, spec_unload,
    spec_unload_step,
};
use crate::profiles::{ProfileDraw, ProfileStep, Profiles, ShowStep, Table, UnloadStep};
use vstd::prelude::*;

verus! {

/// CW-7. Whether two profiles are apart: they are two, and one group holds
/// both.
pub open spec fn spec_apart(groups: Seq<Vec<ProfileRef>>, a: ProfileRef, b: ProfileRef) -> bool {
    a != b && exists|g: int|
        0 <= g < groups.len() && (#[trigger] groups[g])@.contains(a) && groups[g]@.contains(b)
}

/// Whether a profile runs: it is connected, or its accounts have not all
/// ended yet.
pub open spec fn spec_runs(t: Table, p: ProfileRef) -> bool {
    t.active.contains(p) || t.stopping.contains(p)
}

/// CW-8. The random wait, in milliseconds: the seed's place between the two
/// bounds, whichever of them is the greater.
pub closed spec fn spec_wait_ms(draw: WaitDraw) -> u64 {
    let (least, most) = if draw.from_minutes <= draw.to_minutes {
        (draw.from_minutes * 60_000, draw.to_minutes * 60_000)
    } else {
        (draw.to_minutes * 60_000, draw.from_minutes * 60_000)
    };
    (least + draw.seed as int % (most - least + 1)) as u64
}

/// What [`Connections`] holds, as a specification reads it.
#[verifier::ext_equal]
pub ghost struct Kept {
    /// The table of profiles (component 92).
    pub table: Table,
    /// The groups, as the user's lists have them.
    pub groups: Seq<Vec<ProfileRef>>,
    /// When each profile ended that has not been connected since.
    pub ended: Seq<Ended>,
    /// The profile that waits, if one does.
    pub waiting: Option<Waiting>,
}

impl Kept {
    /// The table is sound; a profile ended once; and one that runs has neither
    /// ended nor waits.
    pub open spec fn wf(self) -> bool {
        &&& self.table.wf()
        &&& forall|i: int, j: int|
            0 <= i < j < self.ended.len() ==> (#[trigger] self.ended[i]).profile != (
            #[trigger] self.ended[j]).profile
        &&& forall|i: int|
            0 <= i < self.ended.len() ==> !spec_runs(self.table, (#[trigger] self.ended[i]).profile)
        &&& self.waiting matches Some(waiting) ==> !spec_runs(self.table, waiting.profile)
    }

    /// CW-9. Whether `q` keeps `p` from being connected: the two are apart
    /// and `q` runs.
    pub open spec fn blocks(self, p: ProfileRef, q: ProfileRef) -> bool {
        spec_apart(self.groups, p, q) && spec_runs(self.table, q)
    }

    /// CW-9. Whether some profile keeps `p` from being connected.
    pub open spec fn blocked(self, p: ProfileRef) -> bool {
        exists|q: ProfileRef| #[trigger] self.blocks(p, q)
    }

    /// Whether `p` waits.
    pub open spec fn waits(self, p: ProfileRef) -> bool {
        self.waiting matches Some(waiting) && waiting.profile == p
    }

    /// CW-9. Whether `wait` has passed, at `now`, since each profile that is
    /// apart from `p` ended.
    pub open spec fn rested(self, p: ProfileRef, wait: u64, now: u64) -> bool {
        forall|i: int|
            0 <= i < self.ended.len() && spec_apart(
                self.groups,
                p,
                (#[trigger] self.ended[i]).profile,
            ) ==> now - self.ended[i].at >= wait
    }

    /// CW-9. Whether nothing keeps `p`, whose wait is `wait`, from being
    /// connected at `now`.
    pub open spec fn free(self, p: ProfileRef, wait: u64, now: u64) -> bool {
        !self.blocked(p) && self.rested(p, wait, now)
    }
}

/// The seed that counts for `p`: that of its first place among the draws.
pub closed spec fn spec_seed_of(draws: Seq<ProfileDraw>, p: ProfileRef) -> u64
    decreases draws.len(),
{
    if draws.len() == 0 {
        0
    } else if draws.first().profile == p {
        draws.first().seed
    } else {
        spec_seed_of(draws.drop_first(), p)
    }
}

/// Whether the user agreed to disconnect `p`: some draw is for it.
pub open spec fn spec_agreed(agreed: Seq<ProfileDraw>, p: ProfileRef) -> bool {
    exists|i: int| 0 <= i < agreed.len() && (#[trigger] agreed[i]).profile == p
}

/// How long, at `now`, until `wait` has passed since each profile that is
/// apart from `p` ended.
pub closed spec fn spec_left(
    groups: Seq<Vec<ProfileRef>>,
    ended: Seq<Ended>,
    p: ProfileRef,
    wait: u64,
    now: u64,
) -> int
    decreases ended.len(),
{
    if ended.len() == 0 {
        0
    } else {
        let before = spec_left(groups, ended.drop_last(), p, wait, now);
        let last = ended.last();
        if spec_apart(groups, p, last.profile) && last.at + wait - now > before {
            last.at + wait - now
        } else {
            before
        }
    }
}

/// A time in milliseconds as an answer gives it: at most the largest there
/// is.
pub open spec fn spec_capped(ms: int) -> int {
    if ms > u64::MAX {
        u64::MAX as int
    } else {
        ms
    }
}

/// The endings of other profiles than `p`.
pub closed spec fn spec_ended_but(p: ProfileRef) -> spec_fn(Ended) -> bool {
    |ended: Ended| ended.profile != p
}

/// CW-11. What is kept once `p` is connected, with the table as it is then:
/// `p` waits no more, and neither does a profile apart from it.
pub closed spec fn spec_connected(kept: Kept, table: Table, p: ProfileRef) -> Kept {
    Kept {
        table,
        groups: kept.groups,
        ended: kept.ended.filter(spec_ended_but(p)),
        waiting: match kept.waiting {
            Some(waiting) => if waiting.profile == p || spec_apart(
                kept.groups,
                p,
                waiting.profile,
            ) {
                None
            } else {
                Some(waiting)
            },
            None => None,
        },
    }
}

/// CW-9. The wait that counts for `p`: the one drawn when it began to wait,
/// or else the one drawn now.
pub closed spec fn spec_wait_for(kept: Kept, p: ProfileRef, draw: WaitDraw) -> u64 {
    match kept.waiting {
        Some(waiting) => if waiting.profile == p {
            waiting.wait
        } else {
            spec_wait_ms(draw)
        },
        None => spec_wait_ms(draw),
    }
}

/// CW-17. What is kept once `p` waits, for so long: whatever other profile
/// waited does so no more.
pub closed spec fn spec_waiting(kept: Kept, p: ProfileRef, wait: u64) -> Kept {
    Kept { waiting: Some(Waiting { profile: p, wait }), ..kept }
}

/// CW-9. Whether the user has to be asked about `q` before `p` waits for it:
/// `q` keeps `p` from being connected, the user did not agree to it, and it
/// is not one that only has to end while `p` waits already.
pub open spec fn spec_asks_about(
    kept: Kept,
    p: ProfileRef,
    agreed: Seq<ProfileDraw>,
    q: ProfileRef,
) -> bool {
    kept.blocks(p, q) && !spec_agreed(agreed, q) && !(kept.waits(p) && !kept.table.active.contains(
        q,
    ))
}

/// CW-9. What is kept after `p` was asked for.
pub closed spec fn spec_ask(
    kept: Kept,
    p: ProfileRef,
    agreed: Seq<ProfileDraw>,
    draw: WaitDraw,
    now: u64,
) -> Kept {
    let wait = spec_wait_for(kept, p, draw);
    if spec_runs(kept.table, p) {
        Kept { table: spec_show(kept.table, p), ..kept }
    } else if exists|q: ProfileRef| #[trigger] spec_asks_about(kept, p, agreed, q) {
        kept
    } else if kept.free(p, wait, now) {
        spec_connected(kept, spec_show(kept.table, p), p)
    } else {
        spec_waiting(kept, p, wait)
    }
}

/// CW-10. What is kept after `p` was to be connected now.
pub closed spec fn spec_connect_now(kept: Kept, p: ProfileRef) -> Kept {
    if spec_runs(kept.table, p) {
        Kept { table: spec_show(kept.table, p), ..kept }
    } else if kept.blocked(p) {
        kept
    } else {
        spec_connected(kept, spec_show(kept.table, p), p)
    }
}

/// CW-12. The table once a profile is connected that waited: the profile that
/// was shown is shown still.
pub closed spec fn spec_show_behind(t: Table, p: ProfileRef) -> Table {
    match spec_shown(t) {
        Some(shown) => spec_show(spec_show(t, p), shown),
        None => spec_show(t, p),
    }
}

/// CW-12. What is kept after a wait was found to be over.
pub closed spec fn spec_connect_due(kept: Kept, p: ProfileRef, now: u64) -> Kept {
    match kept.waiting {
        Some(waiting) => if waiting.profile == p && kept.free(p, waiting.wait, now) {
            spec_connected(kept, spec_show_behind(kept.table, p), p)
        } else {
            kept
        },
        None => kept,
    }
}

/// CW-11. What is kept after the wish to connect `p` was taken back.
pub closed spec fn spec_taken_back(kept: Kept, p: ProfileRef) -> Kept {
    Kept {
        waiting: if kept.waits(p) {
            None
        } else {
            kept.waiting
        },
        ..kept
    }
}

/// CW-11. What is kept after a profile was reported to have ended.
pub closed spec fn spec_ended(kept: Kept, p: ProfileRef, now: u64) -> Kept {
    if kept.table.stopping.contains(p) {
        Kept {
            table: spec_stopped(kept.table, p),
            ended: kept.ended.filter(spec_ended_but(p)).push(Ended { profile: p, at: now }),
            ..kept
        }
    } else {
        kept
    }
}

/// What a random wait is drawn from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WaitDraw {
    /// The seed, fresh from the operating system's random source.
    pub seed: u64,
    /// The one bound of the setting, in minutes.
    pub from_minutes: u32,
    /// The other.
    pub to_minutes: u32,
}

/// When a profile's last account ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Ended {
    /// The profile.
    pub profile: ProfileRef,
    /// When, in milliseconds of the shell's clock.
    pub at: u64,
}

/// A profile that waits to be connected.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// The profile.
    pub profile: ProfileRef,
    /// How long after the last ending of a profile apart from it it is
    /// connected, in milliseconds.
    pub wait: u64,
}

/// What the shell does about a profile the user picked.
#[derive(PartialEq, Eq)]
pub enum AskStep {
    /// Nothing: it is the one shown.
    Already,
    /// Put its workspace in the window. It is active already.
    Switched,
    /// Start its accounts, and put its workspace in the window.
    Started {
        /// The profile that waited and does not any more, being apart from
        /// this one: say so.
        ends: Option<ProfileRef>,
    },
    /// Nothing: it is still stopping.
    Refused,
    /// Nothing yet: ask the user whether these are to be disconnected for it.
    /// Some of them may be stopping already.
    Ask(Vec<ProfileRef>),
    /// It waits.
    Waits {
        /// The profiles that are active and that the user agreed to
        /// disconnect, each with the time from now at which it is, in
        /// milliseconds.
        disconnect: Vec<ProfileStep>,
        /// The profile that waited until now and does not any more, since one
        /// waits at a time: say so.
        ends: Option<ProfileRef>,
    },
}

/// Which profile waits, and for what: for the list of profiles, and for the
/// shell to know when to look again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// None waits.
    Nobody,
    /// This one waits for a profile that still runs. No time will do: look
    /// again when a profile has ended.
    ForAnother(ProfileRef),
    /// This one is connected in so many milliseconds. With 0 it is due:
    /// [`Connections::connect_due`]. Else look again when they are over.
    For(ProfileRef, u64),
}

/// The profiles that run and the one that waits to (D134, D596). Its fields are
/// private: the table of profiles inside changes only by the steps here.
pub struct Connections {
    table: Profiles,
    groups: Vec<Vec<ProfileRef>>,
    ended: Vec<Ended>,
    waiting: Option<Waiting>,
}

impl View for Connections {
    type V = Kept;

    closed spec fn view(&self) -> Kept {
        Kept { table: self.table@, groups: self.groups@, ended: self.ended@, waiting: self.waiting }
    }
}

/// CW-7. Decides whether two profiles are apart: whether they are two and one
/// group holds both. A group's order, a name that stands in it twice, and a
/// group of one say nothing.
pub fn apart(groups: &[Vec<ProfileRef>], a: ProfileRef, b: ProfileRef) -> (yes: bool)
    ensures
        yes == spec_apart(groups@, a, b),
        a == b ==> !yes,
        yes ==> exists|g: int, i: int, j: int|
            0 <= g < groups@.len() && 0 <= i < groups@[g]@.len() && 0 <= j < groups@[g]@.len() && i
                != j && #[trigger] groups@[g]@[i] == a && #[trigger] groups@[g]@[j] == b,
        a != b ==> forall|g: int, i: int, j: int|
            0 <= g < groups@.len() && 0 <= i < groups@[g]@.len() && 0 <= j < groups@[g]@.len()
                && #[trigger] groups@[g]@[i] == a && #[trigger] groups@[g]@[j] == b ==> yes,
{
    // The stub of the frozen spec: no two are apart.
    let _ = (groups, a, b);
    false
}

/// CW-8. Decides how long a profile waits after another of its group ended,
/// in milliseconds, from a seed the shell drew.
///
/// At least the lesser of the two bounds and at most the greater, whichever
/// way round they are, and every millisecond between is some seed's. The
/// function has no precondition, never panics and never overflows.
pub fn wait_ms(draw: WaitDraw) -> (ms: u64)
    ensures
        ms == spec_wait_ms(draw),
        draw.from_minutes <= draw.to_minutes ==> {
            &&& draw.from_minutes * 60_000 <= ms <= draw.to_minutes * 60_000
            &&& ms - draw.from_minutes * 60_000 == draw.seed as int % (draw.to_minutes * 60_000
                - draw.from_minutes * 60_000 + 1)
        },
        draw.from_minutes > draw.to_minutes ==> {
            &&& draw.to_minutes * 60_000 <= ms <= draw.from_minutes * 60_000
            &&& ms - draw.to_minutes * 60_000 == draw.seed as int % (draw.from_minutes * 60_000
                - draw.to_minutes * 60_000 + 1)
        },
{
    // The stub of the frozen spec: no wait.
    let _ = draw;
    0
}

impl Connections {
    /// What every step keeps.
    #[verifier::type_invariant]
    closed spec fn inv(&self) -> bool {
        self@.wf()
    }

    /// CW-11. No profile runs and none waits, as when kyubi starts, and the
    /// groups are those of `privacy.timing.apart`.
    pub fn new(groups: Vec<Vec<ProfileRef>>) -> (r: Connections)
        ensures
            r@ == spec_nothing(groups@),
            r@.wf(),
    {
        Connections { table: Profiles::new(), groups, ended: Vec::new(), waiting: None }
    }

    /// The table of profiles, to read. It cannot be changed past the steps
    /// here.
    pub fn table(&self) -> (table: &Profiles)
        ensures
            table@ == self@.table,
    {
        &self.table
    }

    /// CW-11. Takes the groups of `privacy.timing.apart` as they are now, when
    /// the setting changed.
    ///
    /// Nothing else changes: no profile is disconnected or connected, and the
    /// one that waits goes on waiting, for the groups as they are now. Two
    /// profiles of one group that both run already go on running (CW-13).
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the stub of the frozen spec keeps nothing; goes with the body"
    )]
    pub fn set_groups(&mut self, groups: Vec<Vec<ProfileRef>>)
        ensures
            final(self)@ == (Kept { groups: groups@, ..old(self)@ }),
            final(self)@.table == old(self)@.table,
    {
        // The stub of the frozen spec: the groups stay.
        let _ = (&self.table, &groups);
    }

    /// CW-9. Takes the user's wish to see `p`, and decides what happens.
    ///
    /// A profile that is active is shown and one that is stopping is refused,
    /// as [`Profiles::show`] has it. Any other is connected at once when none
    /// of its groups holds a profile that runs, and its own wait has passed
    /// since the last one ended. Where one runs, active or still stopping,
    /// the user is asked first, and `agreed` holds those the user said yes
    /// to, each with a fresh seed; then, and where only the wait is left, the
    /// profile waits, and one that waited until then does not any more.
    ///
    /// Those to disconnect go one after another as at a quit
    /// ([`quit_schedule`](crate::profiles::quit_schedule), PF-10): one at once,
    /// all within ten seconds, each by its own seed. Each brings its seed with
    /// it, so there are never fewer seeds than profiles; of one that is named
    /// twice the first seed counts.
    ///
    /// `draw` is for the wait, should one begin: a profile that waits already
    /// keeps the one it has.
    pub fn ask(&mut self, p: ProfileRef, agreed: &[ProfileDraw], draw: WaitDraw, now: u64) -> (r:
        AskStep)
        ensures
            final(self)@ == spec_ask(old(self)@, p, agreed@, draw, now),
            // One that runs.
            r is Refused <==> old(self)@.table.stopping.contains(p),
            r is Already <==> old(self)@.table.active.len() > 0 && old(self)@.table.active.last()
                == p,
            r is Switched <==> old(self)@.table.active.contains(p) && old(self)@.table.active.last()
                != p,
            // One that does not.
            r is Ask <==> !spec_runs(old(self)@.table, p) && exists|q: ProfileRef| #[trigger]
                spec_asks_about(old(self)@, p, agreed@, q),
            r is Started <==> !spec_runs(old(self)@.table, p) && old(self)@.free(
                p,
                spec_wait_for(old(self)@, p, draw),
                now,
            ),
            // The user is asked about every profile in the way, each once.
            r matches AskStep::Ask(others) ==> {
                &&& others@.no_duplicates()
                &&& forall|q: ProfileRef| #[trigger]
                    others@.contains(q) <==> old(self)@.blocks(p, q)
            },
            // What is to be disconnected is what is in the way and active,
            // each once, and the user agreed to each.
            r matches AskStep::Waits { disconnect, .. } ==> {
                &&& forall|q: ProfileRef|
                    old(self)@.blocks(p, q) && #[trigger] old(self)@.table.active.contains(q)
                        <==> exists|i: int|
                        0 <= i < disconnect@.len() && (#[trigger] disconnect@[i]).profile == q
                &&& forall|i: int, j: int|
                    0 <= i < j < disconnect@.len() ==> (#[trigger] disconnect@[i]).profile != (
                    #[trigger] disconnect@[j]).profile
                &&& forall|i: int|
                    0 <= i < disconnect@.len() ==> spec_agreed(
                        agreed@,
                        (#[trigger] disconnect@[i]).profile,
                    )
            },
            // One goes at once, none after ten seconds, and they lie as far
            // apart as their seeds put them.
            r matches AskStep::Waits { disconnect, .. } ==> {
                &&& forall|i: int|
                    0 <= i < disconnect@.len() ==> (#[trigger] disconnect@[i]).at <= 10_000
                &&& disconnect@.len() > 0 ==> exists|i: int|
                    0 <= i < disconnect@.len() && (#[trigger] disconnect@[i]).at == 0
                &&& forall|i: int, j: int|
                    0 <= i < disconnect@.len() && 0 <= j < disconnect@.len() ==> (
                    #[trigger] disconnect@[i]).at - (#[trigger] disconnect@[j]).at == spec_seed_of(
                        agreed@,
                        disconnect@[i].profile,
                    ) as int % 10_001 - spec_seed_of(agreed@, disconnect@[j].profile) as int
                        % 10_001
            },
            // It waits, alone, for as long as it did already or for a time
            // drawn now, and the wish of any other that waited is over.
            r matches AskStep::Waits { ends, .. } ==> {
                &&& final(self)@.waits(p)
                &&& old(self)@.waits(p) ==> final(self)@.waiting == old(self)@.waiting
                &&& !old(self)@.waits(p) ==> final(self)@.waiting->0.wait == spec_wait_ms(draw)
                &&& forall|q: ProfileRef|
                    ends == Some(q) <==> q != p && #[trigger] old(self)@.waits(q)
            },
            // The later wish counts: a profile apart from `p` that waited
            // does so no more, and any other goes on.
            r matches AskStep::Started { ends } ==> forall|q: ProfileRef|
                {
                    &&& ends == Some(q) <==> #[trigger] old(self)@.waits(q) && spec_apart(
                        old(self)@.groups,
                        p,
                        q,
                    )
                    &&& final(self)@.waits(q) <==> q != p && old(self)@.waits(q) && ends != Some(q)
                },
            // Nothing changes before the user's yes, and no phase before a
            // profile is connected.
            r is Refused || r is Already || r is Ask ==> final(self)@ == old(self)@,
            r is Switched ==> final(self)@.waiting == old(self)@.waiting,
            r is Waits ==> final(self)@.table == old(self)@.table,
            // One that is connected is shown, alone of its groups.
            r is Started ==> {
                &&& final(self)@.table.active.len() > 0
                &&& final(self)@.table.active.last() == p
                &&& forall|q: ProfileRef| #[trigger]
                    spec_apart(old(self)@.groups, p, q) ==> !spec_runs(final(self)@.table, q)
            },
            // No other profile's phase changes, nor a group.
            forall|q: ProfileRef|
                q != p ==> #[trigger] spec_phase(final(self)@.table, q) == spec_phase(
                    old(self)@.table,
                    q,
                ),
            final(self)@.groups == old(self)@.groups,
    {
        // The stub of the frozen spec: every wish is refused.
        let _ = (&self.table, p, agreed, draw, now);
        AskStep::Refused
    }

    /// CW-10. Connects `p` without the rest of its wait (*Connect now*).
    ///
    /// The wait alone is left out: while a profile of one of its groups runs,
    /// or `p` itself is still stopping, the answer is `Refused` and nothing
    /// changes. The profile that waits is the one this is offered for. Asked
    /// for another, it ends the wish of the one that waits only where the two
    /// are apart, as [`Connections::ask`] does.
    pub fn connect_now(&mut self, p: ProfileRef) -> (r: ShowStep)
        ensures
            final(self)@ == spec_connect_now(old(self)@, p),
            r is Refused <==> old(self)@.table.stopping.contains(p) || !spec_runs(
                old(self)@.table,
                p,
            ) && exists|q: ProfileRef| #[trigger]
                spec_apart(old(self)@.groups, p, q) && spec_runs(old(self)@.table, q),
            r is Refused ==> final(self)@ == old(self)@,
            !(r is Refused) ==> r == spec_show_step(old(self)@.table, p),
            !(r is Refused) ==> final(self)@.table == spec_show(old(self)@.table, p),
            r is Started ==> !final(self)@.waits(p) && forall|q: ProfileRef| #[trigger]
                spec_apart(old(self)@.groups, p, q) ==> !spec_runs(final(self)@.table, q),
            // No wait ends but that of a profile apart from it.
            r is Started ==> forall|q: ProfileRef|
                q != p ==> (#[trigger] final(self)@.waits(q) <==> old(self)@.waits(q)
                    && !spec_apart(old(self)@.groups, p, q)),
            !(r is Started) ==> final(self)@.waiting == old(self)@.waiting,
            final(self)@.groups == old(self)@.groups,
    {
        // The stub of the frozen spec: every wish is refused.
        let _ = (&self.table, p);
        ShowStep::Refused
    }

    /// CW-11. Disconnects a profile, as [`Profiles::unload`] does. Nothing
    /// else changes: the profile that waits does so still.
    pub fn unload(&mut self, p: ProfileRef) -> (r: UnloadStep)
        ensures
            r == spec_unload_step(old(self)@.table, p),
            final(self)@ == (Kept { table: spec_unload(old(self)@.table, p), ..old(self)@ }),
            r is Refused <==> !old(self)@.table.active.contains(p),
            // It runs until it is reported to have ended.
            old(self)@.table.active.contains(p) ==> final(self)@.table.stopping.contains(p),
    {
        // The stub of the frozen spec: nothing is disconnected.
        let _ = (&self.table, p);
        UnloadStep::Refused
    }

    /// CW-11. Takes the report that a profile has ended: every account of it
    /// has, and its stores are closed. True when it was stopping, and from
    /// `now` on the profiles of its groups wait; false when it was not, and
    /// nothing changes.
    pub fn stopped(&mut self, p: ProfileRef, now: u64) -> (r: bool)
        ensures
            final(self)@ == spec_ended(old(self)@, p, now),
            r <==> old(self)@.table.stopping.contains(p),
            !r ==> final(self)@ == old(self)@,
            r ==> {
                &&& !spec_runs(
                    final(self)@.table,
                    p,
                )
                // Kept from now on, whether a group holds it or not.
                &&& final(self)@.ended.contains(
                    Ended { profile: p, at: now },
                )
                // The endings of the others stay as they were.
                &&& forall|e: Ended|
                    e.profile != p ==> (#[trigger] final(self)@.ended.contains(e) <==> old(
                        self,
                    )@.ended.contains(e))
                &&& final(self)@.table.active == old(self)@.table.active
            },
            final(self)@.waiting == old(self)@.waiting,
            final(self)@.groups == old(self)@.groups,
    {
        // The stub of the frozen spec: no report counts.
        let _ = (&self.table, p, now);
        false
    }

    /// CW-11. Takes back the user's wish to connect `p`. True when it waited,
    /// and it does not any more. Nothing changes for another one that waits.
    pub fn leave(&mut self, p: ProfileRef) -> (r: bool)
        ensures
            final(self)@ == spec_taken_back(old(self)@, p),
            r <==> old(self)@.waits(p),
            !final(self)@.waits(p),
            forall|q: ProfileRef|
                q != p ==> #[trigger] final(self)@.waits(q) == old(self)@.waits(q),
            !r ==> final(self)@ == old(self)@,
    {
        // The stub of the frozen spec: no wait ends.
        let _ = (&self.table, p);
        false
    }

    /// CW-12. Connects `p` once its wait is over. True when it did: the shell
    /// starts its accounts. False, and nothing changes, when `p` does not
    /// wait, or a profile of its groups runs, or its wait is not over.
    ///
    /// Then none waits: no second one is connected before the user asks for
    /// it (CW-17).
    ///
    /// The window keeps what it shows: `p` stands behind the profile shown,
    /// and is shown only when none was.
    pub fn connect_due(&mut self, p: ProfileRef, now: u64) -> (r: bool)
        ensures
            final(self)@ == spec_connect_due(old(self)@, p, now),
            r <==> (old(self)@.waiting matches Some(waiting) && waiting.profile == p && old(
                self,
            )@.free(p, waiting.wait, now)),
            !r ==> final(self)@ == old(self)@,
            r ==> {
                &&& final(self)@.table.active.contains(p)
                &&& final(self)@.waiting is None
                &&& forall|q: ProfileRef| #[trigger]
                    spec_apart(old(self)@.groups, p, q) ==> !spec_runs(final(self)@.table, q)
                &&& old(self)@.table.active.len() == 0 ==> final(self)@.table.active == seq![p]
                &&& old(self)@.table.active.len() > 0 ==> final(self)@.table.active.last() == old(
                    self,
                )@.table.active.last()
            },
            forall|q: ProfileRef|
                q != p ==> #[trigger] spec_phase(final(self)@.table, q) == spec_phase(
                    old(self)@.table,
                    q,
                ),
            final(self)@.groups == old(self)@.groups,
    {
        // The stub of the frozen spec: none is connected.
        let _ = (&self.table, p, now);
        false
    }

    /// CW-12. Decides which profile waits, and whether for another to end or
    /// for a time, and how long it still takes.
    ///
    /// The time is exact, unless it is longer than a number holds. It is 0
    /// exactly when [`Connections::connect_due`] would connect the profile.
    pub fn held(&self, now: u64) -> (r: Held)
        ensures
            r is Nobody <==> self@.waiting is None,
            r matches Held::ForAnother(p) ==> self@.waits(p) && self@.blocked(p),
            r matches Held::For(p, ms) ==> {
                &&& self@.waits(p)
                &&& !self@.blocked(p)
                &&& ms == spec_capped(
                    spec_left(self@.groups, self@.ended, p, self@.waiting->0.wait, now),
                )
                &&& ms == 0 <==> self@.free(p, self@.waiting->0.wait, now)
            },
    {
        // The stub of the frozen spec: none waits.
        let _ = (&self.groups, &self.ended, &self.waiting, now);
        Held::Nobody
    }
}

// ---------------------------------------------------------------------------
// Runs of steps (CW-13 to CW-15, CW-17).
// ---------------------------------------------------------------------------
/// One step, as the shell can make it.
pub ghost enum Step {
    /// [`Connections::set_groups`].
    Groups(Seq<Vec<ProfileRef>>),
    /// [`Connections::ask`].
    Ask {
        /// The profile.
        p: ProfileRef,
        /// What the user agreed to disconnect, each with a seed.
        agreed: Seq<ProfileDraw>,
        /// The draw for its wait.
        draw: WaitDraw,
        /// When.
        now: u64,
    },
    /// [`Connections::connect_now`].
    ConnectNow {
        /// The profile.
        p: ProfileRef,
    },
    /// [`Connections::connect_due`].
    ConnectDue {
        /// The profile.
        p: ProfileRef,
        /// When.
        now: u64,
    },
    /// [`Connections::unload`].
    Unload {
        /// The profile.
        p: ProfileRef,
    },
    /// [`Connections::stopped`].
    Stopped {
        /// The profile.
        p: ProfileRef,
        /// When.
        now: u64,
    },
    /// [`Connections::leave`].
    Leave {
        /// The profile.
        p: ProfileRef,
    },
}

/// Nothing runs and nothing waits, with these groups.
pub open spec fn spec_nothing(groups: Seq<Vec<ProfileRef>>) -> Kept {
    Kept {
        table: Table { active: Seq::empty(), stopping: Set::empty() },
        groups,
        ended: Seq::empty(),
        waiting: None,
    }
}

/// What is kept after a step.
pub open spec fn spec_step(kept: Kept, step: Step) -> Kept {
    match step {
        Step::Groups(groups) => Kept { groups, ..kept },
        Step::Ask { p, agreed, draw, now } => spec_ask(kept, p, agreed, draw, now),
        Step::ConnectNow { p } => spec_connect_now(kept, p),
        Step::ConnectDue { p, now } => spec_connect_due(kept, p, now),
        Step::Unload { p } => Kept { table: spec_unload(kept.table, p), ..kept },
        Step::Stopped { p, now } => spec_ended(kept, p, now),
        Step::Leave { p } => spec_taken_back(kept, p),
    }
}

/// What is kept after a run of steps.
pub open spec fn spec_steps(kept: Kept, steps: Seq<Step>) -> Kept
    decreases steps.len(),
{
    if steps.len() == 0 {
        kept
    } else {
        spec_step(spec_steps(kept, steps.drop_last()), steps.last())
    }
}

/// Whether two profiles run at the same time.
pub open spec fn spec_both_run(kept: Kept, a: ProfileRef, b: ProfileRef) -> bool {
    spec_runs(kept.table, a) && spec_runs(kept.table, b)
}

/// Whether a step connects a profile that did not run.
pub open spec fn spec_starts(kept: Kept, step: Step, p: ProfileRef) -> bool {
    !spec_runs(kept.table, p) && spec_runs(spec_step(kept, step).table, p)
}

/// Whether no step of a run changes the groups.
pub open spec fn spec_same_groups(steps: Seq<Step>) -> bool {
    forall|i: int| 0 <= i < steps.len() ==> !(#[trigger] steps[i] is Groups)
}

/// Whether a step is the user's own wish for `p`.
pub open spec fn spec_wishes(step: Step, p: ProfileRef) -> bool {
    ||| step matches Step::Ask { p: q, .. } && p == q
    ||| step matches Step::ConnectNow { p: q } && p == q
}

/// CW-7. The groups `{a, b}` and `{b, c}`, with `a` typed twice, a group of
/// `d` alone and an empty one: being apart goes both ways, and does not pass
/// from one group on to the next.
pub proof fn lemma_cw7_groups_in_values(
    groups: Seq<Vec<ProfileRef>>,
    a: ProfileRef,
    b: ProfileRef,
    c: ProfileRef,
    d: ProfileRef,
)
    requires
        a != b && a != c && a != d && b != c && b != d && c != d,
        groups.len() == 4,
        groups[0]@ == seq![a, b, a],
        groups[1]@ == seq![b, c],
        groups[2]@ == seq![d],
        groups[3]@ == Seq::<ProfileRef>::empty(),
    ensures
        spec_apart(groups, a, b),
        spec_apart(groups, b, a),
        spec_apart(groups, b, c),
        !spec_apart(groups, a, c),
        !spec_apart(groups, a, a),
        !spec_apart(groups, d, d),
        !spec_apart(groups, a, d),
        !spec_apart(groups, d, b),
{
}

/// CW-8. Waits in values: 5 to 30 minutes, the bounds the wrong way round,
/// one bound twice, none at all, and the longest there is.
pub proof fn lemma_cw8_waits_in_values()
    ensures
        spec_wait_ms(WaitDraw { seed: 0, from_minutes: 5, to_minutes: 30 }) == 300_000,
        spec_wait_ms(WaitDraw { seed: 1, from_minutes: 5, to_minutes: 30 }) == 300_001,
        spec_wait_ms(WaitDraw { seed: 1_500_000, from_minutes: 5, to_minutes: 30 }) == 1_800_000,
        spec_wait_ms(WaitDraw { seed: 1_500_001, from_minutes: 5, to_minutes: 30 }) == 300_000,
        spec_wait_ms(WaitDraw { seed: 1, from_minutes: 30, to_minutes: 5 }) == 300_001,
        spec_wait_ms(WaitDraw { seed: 77, from_minutes: 5, to_minutes: 5 }) == 300_000,
        spec_wait_ms(WaitDraw { seed: 77, from_minutes: 0, to_minutes: 0 }) == 0,
        spec_wait_ms(WaitDraw { seed: 9, from_minutes: u32::MAX, to_minutes: u32::MAX })
            == 257_698_037_700_000,
{
}

/// CW-9 to CW-12. Two profiles of one group and one of none, step by step.
pub proof fn lemma_cw9_a_change_of_profile_in_values(
    groups: Seq<Vec<ProfileRef>>,
    a: ProfileRef,
    b: ProfileRef,
    c: ProfileRef,
)
    requires
        a != b && a != c && b != c,
        groups.len() == 1,
        groups[0]@ == seq![a, b],
    ensures
        ({
            // Ten minutes, and what a second draw would be.
            let ten = WaitDraw { seed: 300_000, from_minutes: 5, to_minutes: 30 };
            let five = WaitDraw { seed: 0, from_minutes: 5, to_minutes: 30 };
            let none = Seq::<ProfileDraw>::empty();
            let yes = |p: ProfileRef| seq![ProfileDraw { profile: p, seed: 7 }];
            let table = |active: Seq<ProfileRef>, stopping: Set<ProfileRef>|
                Table { active, stopping };
            let start = spec_nothing(groups);
            // `a` and `c` run, `a` in the window.
            let both = Kept { table: table(seq![c, a], Set::empty()), ..start };
            let waits = Kept { waiting: Some(Waiting { profile: b, wait: 600_000 }), ..both };
            let stops = Kept { table: table(seq![c], Set::empty().insert(a)), ..waits };
            let rests = Kept {
                table: table(seq![c], Set::empty()),
                ended: seq![Ended { profile: a, at: 1_000_000 }],
                ..waits
            };
            let runs = Kept { waiting: None, ..rests };
            &&& spec_step(
                spec_step(start, Step::Ask { p: c, agreed: none, draw: ten, now: 0 }),
                Step::Ask { p: a, agreed: none, draw: ten, now: 0 },
            )
                == both
            // `b` is asked for: nothing changes before the yes, and a yes for
            // another profile is none.
            &&& spec_step(both, Step::Ask { p: b, agreed: none, draw: ten, now: 0 }) == both
            &&& spec_step(both, Step::Ask { p: b, agreed: yes(c), draw: ten, now: 0 }) == both
            &&& spec_step(both, Step::Ask { p: b, agreed: yes(a), draw: ten, now: 0 }) == waits
            &&& spec_step(waits, Step::Unload { p: a })
                == stops
            // While `a` stops, neither the time nor "Connect now" helps, and
            // to ask again changes no wait.
            &&& spec_step(stops, Step::ConnectDue { p: b, now: u64::MAX }) == stops
            &&& spec_step(stops, Step::ConnectNow { p: b }) == stops
            &&& spec_step(stops, Step::Ask { p: b, agreed: none, draw: five, now: 0 })
                == stops
            // One that stops is asked about too, where the user has not said
            // yet that `b` may wait for it.
            &&& spec_step(
                Kept { waiting: None, ..stops },
                Step::Ask { p: b, agreed: none, draw: ten, now: 0 },
            ) == (Kept { waiting: None, ..stops })
            &&& spec_step(stops, Step::Stopped { p: a, now: 1_000_000 })
                == rests
            // A millisecond early, on time, with the clock put back, and now.
            &&& spec_step(rests, Step::ConnectDue { p: b, now: 1_599_999 }) == rests
            &&& spec_step(rests, Step::ConnectDue { p: b, now: 1_600_000 }) == (Kept {
                table: table(seq![b, c], Set::empty()),
                ..runs
            })
            &&& spec_step(rests, Step::ConnectDue { p: b, now: 900_000 }) == rests
            &&& spec_step(rests, Step::ConnectNow { p: b }) == (Kept {
                table: table(seq![c, b], Set::empty()),
                ..runs
            })
            // To ask again draws no shorter wait.
            &&& spec_step(rests, Step::Ask { p: b, agreed: none, draw: five, now: 1_400_000 })
                == rests
            // `a` itself waits for nobody, and `b` then waits no more.
            &&& spec_step(rests, Step::Ask { p: a, agreed: none, draw: ten, now: 1_000_001 }) == (
            Kept {
                table: table(seq![c, a], Set::empty()),
                ended: seq![],
                ..runs
            })
            // The user takes it back.
            &&& spec_step(rests, Step::Leave { p: b }) == runs
            &&& spec_step(runs, Step::ConnectDue { p: b, now: u64::MAX }) == runs
        }),
{
}

/// CW-12. The time left in values, for `c` after two others of its group: the
/// later ending counts, whichever stands first, and that of `d`, of no group,
/// does not.
pub proof fn lemma_cw12_time_left_in_values(
    groups: Seq<Vec<ProfileRef>>,
    a: ProfileRef,
    b: ProfileRef,
    c: ProfileRef,
    d: ProfileRef,
)
    requires
        a != b && a != c && a != d && b != c && b != d && c != d,
        groups.len() == 1,
        groups[0]@ == seq![a, b, c],
    ensures
        ({
            let ended = seq![
                Ended { profile: b, at: 1_200_000 },
                Ended { profile: a, at: 1_000_000 },
                Ended { profile: d, at: 1_290_000 },
            ];
            let left = |now: u64| spec_left(groups, ended, c, 600_000, now);
            &&& left(1_300_000) == 500_000
            &&& left(1_799_999) == 1
            &&& left(1_800_000) == 0
            &&& left(9_000_000) == 0
            // The clock was put back.
            &&& left(1_000_000) == 800_000
            &&& spec_left(
                groups,
                seq![Ended { profile: a, at: 1_000_000 }, Ended { profile: b, at: 1_200_000 }],
                c,
                600_000,
                1_300_000,
            ) == 500_000
            // `d` waits for nobody.
            &&& spec_left(groups, ended, d, 600_000, 1_300_000) == 0
        }),
{
}

/// CW-9. Whose seed counts, in values: one that is named twice has its first.
pub proof fn lemma_cw9_seeds_in_values(a: ProfileRef, b: ProfileRef)
    requires
        a != b,
    ensures
        ({
            let draws = seq![
                ProfileDraw { profile: a, seed: 11 },
                ProfileDraw { profile: b, seed: 22 },
                ProfileDraw { profile: a, seed: 33 },
            ];
            &&& spec_seed_of(draws, a) == 11
            &&& spec_seed_of(draws, b) == 22
        }),
{
}

/// CW-17. The night of the audit, step by step: `a` and `b` are apart, and so
/// are `c` and `d`. `a` and `c` ended, and the user asked for `b` and then for
/// `d`, both with a wait of ten minutes. Whenever kyubi looks again, `d` is
/// connected and `b` is not, until the user asks for it.
pub proof fn lemma_cw17_one_waits_in_values(
    groups: Seq<Vec<ProfileRef>>,
    a: ProfileRef,
    b: ProfileRef,
    c: ProfileRef,
    d: ProfileRef,
)
    requires
        a != b && a != c && a != d && b != c && b != d && c != d,
        groups.len() == 2,
        groups[0]@ == seq![a, b],
        groups[1]@ == seq![c, d],
    ensures
        ({
            let ten = WaitDraw { seed: 0, from_minutes: 10, to_minutes: 10 };
            let none = Seq::<ProfileDraw>::empty();
            let table = |active: Seq<ProfileRef>| Table { active, stopping: Set::empty() };
            let rests = Kept {
                ended: seq![
                    Ended { profile: a, at: 1_000_000 },
                    Ended { profile: c, at: 1_000_000 },
                ],
                ..spec_nothing(groups)
            };
            let first = Kept { waiting: Some(Waiting { profile: b, wait: 600_000 }), ..rests };
            let second = Kept { waiting: Some(Waiting { profile: d, wait: 600_000 }), ..rests };
            let one = Kept { table: table(seq![d]), ..rests };
            let two = Kept { table: table(seq![d, b]), ..rests };
            &&& spec_step(rests, Step::Ask { p: b, agreed: none, draw: ten, now: 1_100_000 })
                == first
            &&& spec_step(first, Step::Ask { p: d, agreed: none, draw: ten, now: 1_100_000 })
                == second
            &&& spec_step(second, Step::ConnectDue { p: b, now: 9_000_000 }) == second
            &&& spec_step(second, Step::ConnectDue { p: d, now: 9_000_000 }) == one
            &&& spec_step(one, Step::ConnectDue { p: b, now: 9_000_000 }) == one
            &&& spec_step(one, Step::Ask { p: b, agreed: none, draw: ten, now: 9_000_001 })
                == two
            // One that need not wait leaves the wish of another that is not
            // apart from it.
            &&& spec_step(first, Step::ConnectNow { p: d }) == (Kept {
                table: table(seq![d]),
                ..first
            })
            // To take back a wish that is over ends no other.
            &&& spec_step(second, Step::Leave { p: b }) == second
        }),
{
}

/// CW-11. Every step leaves what is kept sound.
pub proof fn lemma_cw11_every_step_keeps_it_sound(kept: Kept, step: Step)
    requires
        kept.wf(),
    ensures
        spec_step(kept, step).wf(),
{
}

/// CW-13. No step but a change of the groups brings two profiles of one group
/// to run at the same time.
pub proof fn lemma_cw13_no_step_brings_two_together(
    kept: Kept,
    step: Step,
    a: ProfileRef,
    b: ProfileRef,
)
    requires
        kept.wf(),
        !(step is Groups),
        spec_apart(kept.groups, a, b),
        spec_both_run(spec_step(kept, step), a, b),
    ensures
        spec_both_run(kept, a, b),
{
}

/// CW-13. From the start of kyubi on, with the groups the setting has, no two
/// profiles of one group run at the same time, whatever steps are made.
pub proof fn lemma_cw13_never_two_of_a_group(
    groups: Seq<Vec<ProfileRef>>,
    steps: Seq<Step>,
    a: ProfileRef,
    b: ProfileRef,
)
    requires
        spec_same_groups(steps),
        spec_apart(groups, a, b),
    ensures
        !spec_both_run(spec_steps(spec_nothing(groups), steps), a, b),
{
}

/// CW-13. After a change of the groups, `start` being what was kept right
/// after it: two profiles of one group that both run have both run ever since
/// the change. So once one of them has ended, they never run at the same time
/// again.
pub proof fn lemma_cw13_after_a_change(
    start: Kept,
    steps: Seq<Step>,
    a: ProfileRef,
    b: ProfileRef,
    k: int,
)
    requires
        start.wf(),
        spec_same_groups(steps),
        spec_apart(start.groups, a, b),
        spec_both_run(spec_steps(start, steps), a, b),
        0 <= k <= steps.len(),
    ensures
        spec_both_run(spec_steps(start, steps.take(k)), a, b),
    decreases steps.len(),
{
}

/// CW-14. Nothing but the user's *Disconnect*, asked for or agreed to,
/// disconnects a profile: no question, no wait and no change of the setting.
pub proof fn lemma_cw14_only_unload_disconnects(kept: Kept, step: Step, p: ProfileRef)
    requires
        kept.wf(),
        kept.table.active.contains(p),
        !spec_step(kept, step).table.active.contains(p),
    ensures
        step == (Step::Unload { p }),
{
}

/// CW-14. A profile that neither runs nor waits, as every one does when kyubi
/// starts and after the user took the wish back, runs later only when the
/// user asked for it since.
pub proof fn lemma_cw14_only_what_was_asked_for_connects(
    start: Kept,
    steps: Seq<Step>,
    p: ProfileRef,
)
    requires
        start.wf(),
        !spec_runs(start.table, p),
        !start.waits(p),
        spec_runs(spec_steps(start, steps).table, p),
    ensures
        exists|i: int| 0 <= i < steps.len() && #[trigger] spec_wishes(steps[i], p),
    decreases steps.len(),
{
}

/// CW-15. Between the end of one profile and the start of another of its
/// group, without *Connect now*, lies at least the least wait: `q` ended at
/// `at`, was not connected again, every wait was drawn from bounds of `least`
/// minutes or more, and the step `last` connects `p`.
pub proof fn lemma_cw15_a_gap_between_two(
    start: Kept,
    q: ProfileRef,
    at: u64,
    steps: Seq<Step>,
    last: Step,
    p: ProfileRef,
    least: u32,
)
    requires
        start.wf(),
        start.table.stopping.contains(q),
        start.waiting matches Some(waiting) ==> waiting.wait >= least * 60_000,
        forall|i: int|
            #![trigger steps[i]]
            0 <= i < steps.len() ==> !spec_wishes(steps[i], q) && (steps[i] matches Step::Ask {
                draw,
                ..
            } ==> draw.from_minutes >= least && draw.to_minutes >= least),
        !start.waits(q),
        ({
            let before = spec_steps(spec_step(start, Step::Stopped { p: q, now: at }), steps);
            &&& !spec_runs(before.table, p)
            &&& spec_runs(spec_step(before, last).table, p)
            &&& spec_apart(before.groups, p, q)
        }),
        last matches Step::Ask { draw, .. } ==> draw.from_minutes >= least && draw.to_minutes
            >= least,
    ensures
        match last {
            Step::Ask { p: asked, now, .. } => asked == p && now - at >= least * 60_000,
            Step::ConnectDue { p: due, now } => due == p && now - at >= least * 60_000,
            Step::ConnectNow { p: pressed } => pressed == p,
            _ => false,
        },
    decreases steps.len(),
{
}

/// CW-17. One step connects one profile at most.
pub proof fn lemma_cw17_a_step_connects_one(kept: Kept, step: Step, p: ProfileRef, q: ProfileRef)
    requires
        kept.wf(),
        spec_starts(kept, step, p),
        spec_starts(kept, step, q),
    ensures
        p == q,
{
}

/// CW-17. **Two starts take two acts of the user.** The step `first` connects
/// `p` and, after any run of steps, `last` connects `q`. Then the user picked
/// `p` with `first` itself, or asked for `q` since. So two profiles whose
/// waits are over are never connected one after the other, however late kyubi
/// looks and whatever the bounds, the clock and the groups are.
pub proof fn lemma_cw17_two_starts_take_two_acts(
    start: Kept,
    first: Step,
    steps: Seq<Step>,
    last: Step,
    p: ProfileRef,
    q: ProfileRef,
)
    requires
        start.wf(),
        spec_starts(start, first, p),
        spec_starts(spec_steps(spec_step(start, first), steps), last, q),
    ensures
        spec_wishes(first, p) || spec_wishes(last, q) || exists|i: int|
            0 <= i < steps.len() && #[trigger] spec_wishes(steps[i], q),
{
}

} // verus!
