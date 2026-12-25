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
use crate::profiles::{Phase, ProfileDraw, ProfileStep, Profiles, ShowStep, Table, UnloadStep};
#[cfg(verus_only)]
use crate::profiles::{
    lemma_an_active_one_leaves_its_place, lemma_the_answers_by_what_they_hold,
    lemma_the_steps_by_what_they_hold, spec_phase, spec_show, spec_show_step, spec_shown,
    spec_stopped, spec_unload, spec_unload_step,
};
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
    if a.same(b) {
        return false;
    }
    let mut g = 0;
    while g < groups.len()
        invariant
            a != b,
            g <= groups@.len(),
            forall|k: int|
                0 <= k < g ==> !((#[trigger] groups@[k])@.contains(a) && groups@[k]@.contains(b)),
        decreases groups@.len() - g,
    {
        if holds(&groups[g], a) && holds(&groups[g], b) {
            return true;
        }
        g += 1;
    }
    false
}

/// Whether a group holds a profile.
fn holds(group: &[ProfileRef], p: ProfileRef) -> (yes: bool)
    ensures
        yes == group@.contains(p),
{
    let mut i = 0;
    while i < group.len()
        invariant
            i <= group@.len(),
            forall|k: int| 0 <= k < i ==> group@[k] != p,
        decreases group@.len() - i,
    {
        if group[i].same(p) {
            return true;
        }
        i += 1;
    }
    false
}

/// The profiles that keep `p` from being connected, each once.
fn in_the_way(table: &Profiles, groups: &[Vec<ProfileRef>], p: ProfileRef) -> (others: Vec<
    ProfileRef,
>)
    ensures
        others@.no_duplicates(),
        forall|q: ProfileRef| #[trigger]
            others@.contains(q) <==> spec_apart(groups@, p, q) && spec_runs(table@, q),
{
    let mut others: Vec<ProfileRef> = Vec::new();
    let mut g = 0;
    while g < groups.len()
        invariant
            g <= groups@.len(),
            others@.no_duplicates(),
            forall|q: ProfileRef| #[trigger]
                others@.contains(q) ==> spec_apart(groups@, p, q) && spec_runs(table@, q),
            forall|h: int, q: ProfileRef|
                0 <= h < g && groups@[h]@.contains(p) && #[trigger] groups@[h]@.contains(q) && q
                    != p && spec_runs(table@, q) ==> others@.contains(q),
        decreases groups@.len() - g,
    {
        let group = &groups[g];
        if holds(group, p) {
            let mut i = 0;
            while i < group.len()
                invariant
                    g < groups@.len(),
                    group@ == groups@[g as int]@,
                    group@.contains(p),
                    i <= group@.len(),
                    others@.no_duplicates(),
                    forall|q: ProfileRef| #[trigger]
                        others@.contains(q) ==> spec_apart(groups@, p, q) && spec_runs(table@, q),
                    forall|h: int, q: ProfileRef|
                        0 <= h < g && groups@[h]@.contains(p) && #[trigger] groups@[h]@.contains(q)
                            && q != p && spec_runs(table@, q) ==> others@.contains(q),
                    forall|k: int|
                        0 <= k < i && #[trigger] group@[k] != p && spec_runs(table@, group@[k])
                            ==> others@.contains(group@[k]),
                decreases group@.len() - i,
            {
                let q = group[i];
                assert(groups@[g as int]@.contains(q));
                let runs = !matches!(table.phase(q), Phase::Inactive);
                if runs && !q.same(p) && !holds(&others, q) {
                    proof {
                        assert(spec_apart(groups@, p, q));
                        lemma_held_after_a_push(others@, q);
                    }
                    others.push(q);
                }
                i += 1;
            }
        }
        g += 1;
    }
    others
}

/// The seed drawn for `p`, if the user agreed to disconnect it.
fn seed_of(draws: &[ProfileDraw], p: ProfileRef) -> (seed: Option<u64>)
    ensures
        seed is Some <==> spec_agreed(draws@, p),
        seed matches Some(seed) ==> seed == spec_seed_of(draws@, p),
{
    let mut i = 0;
    while i < draws.len()
        invariant
            i <= draws@.len(),
            forall|k: int| 0 <= k < i ==> (#[trigger] draws@[k]).profile != p,
        decreases draws@.len() - i,
    {
        if draws[i].profile.same(p) {
            proof {
                lemma_seed_is(draws@, p, i as int);
            }
            return Some(draws[i].seed);
        }
        i += 1;
    }
    None
}

/// How long, at `now`, until `wait` has passed since each profile that is
/// apart from `p` ended, as an answer gives it.
fn time_left(
    groups: &[Vec<ProfileRef>],
    ended: &[Ended],
    p: ProfileRef,
    wait: u64,
    now: u64,
) -> (left: u64)
    ensures
        left == spec_capped(spec_left(groups@, ended@, p, wait, now)),
        left == 0 <==> spec_all_rested(groups@, ended@, p, wait, now),
{
    let mut left: u64 = 0;
    let mut i = 0;
    while i < ended.len()
        invariant
            i <= ended@.len(),
            left == spec_capped(spec_left(groups@, ended@.take(i as int), p, wait, now)),
        decreases ended@.len() - i,
    {
        proof {
            assert(ended@.take(i + 1).drop_last() =~= ended@.take(i as int));
            lemma_left(groups@, ended@.take(i as int), p, wait, now);
        }
        let last = ended[i];
        if apart(groups, p, last.profile) {
            let still = if last.at >= now {
                (last.at - now).saturating_add(wait)
            } else {
                wait.saturating_sub(now - last.at)
            };
            if still > left {
                left = still;
            }
        }
        i += 1;
    }
    proof {
        assert(ended@.take(i as int) =~= ended@);
        lemma_left(groups@, ended@, p, wait, now);
    }
    left
}

/// The endings of other profiles than `p`.
fn ended_but(ended: &[Ended], p: ProfileRef) -> (others: Vec<Ended>)
    ensures
        others@ == ended@.filter(spec_ended_but(p)),
{
    let mut others: Vec<Ended> = Vec::new();
    let mut i = 0;
    proof {
        reveal(Seq::filter);
    }
    while i < ended.len()
        invariant
            i <= ended@.len(),
            others@ == ended@.take(i as int).filter(spec_ended_but(p)),
        decreases ended@.len() - i,
    {
        proof {
            reveal(Seq::filter);
            assert(ended@.take(i + 1).drop_last() =~= ended@.take(i as int));
        }
        if !ended[i].profile.same(p) {
            others.push(ended[i]);
        }
        i += 1;
    }
    assert(ended@.take(i as int) =~= ended@);
    others
}

/// Whether the user has to be asked about one of `others`, the profiles that
/// keep one from being connected. `waits` says that this one waits already.
fn has_to_ask(table: &Profiles, others: &[ProfileRef], agreed: &[ProfileDraw], waits: bool) -> (yes:
    bool)
    ensures
        yes <==> exists|i: int|
            0 <= i < others@.len() && !spec_agreed(agreed@, #[trigger] others@[i]) && !(waits
                && !table@.active.contains(others@[i])),
{
    let mut i = 0;
    while i < others.len()
        invariant
            i <= others@.len(),
            forall|k: int|
                0 <= k < i ==> spec_agreed(agreed@, #[trigger] others@[k]) || waits
                    && !table@.active.contains(others@[k]),
        decreases others@.len() - i,
    {
        let q = others[i];
        let ends_already = waits && !matches!(table.phase(q), Phase::Active);
        if !ends_already && seed_of(agreed, q).is_none() {
            return true;
        }
        i += 1;
    }
    false
}

/// When each active profile of `others` is disconnected (CW-9), each by the
/// seed the user's yes brought.
fn disconnects(table: &Profiles, others: &[ProfileRef], agreed: &[ProfileDraw]) -> (steps: Vec<
    ProfileStep,
>)
    requires
        others@.no_duplicates(),
        forall|i: int|
            0 <= i < others@.len() && table@.active.contains(#[trigger] others@[i]) ==> spec_agreed(
                agreed@,
                others@[i],
            ),
    ensures
        forall|q: ProfileRef|
            others@.contains(q) && #[trigger] table@.active.contains(q) ==> spec_names(steps@, q),
        forall|i: int|
            0 <= i < steps@.len() ==> others@.contains((#[trigger] steps@[i]).profile)
                && table@.active.contains(steps@[i].profile),
        forall|i: int, j: int|
            0 <= i < j < steps@.len() ==> (#[trigger] steps@[i]).profile != (
            #[trigger] steps@[j]).profile,
        forall|i: int|
            0 <= i < steps@.len() ==> spec_agreed(agreed@, (#[trigger] steps@[i]).profile),
        forall|i: int| 0 <= i < steps@.len() ==> (#[trigger] steps@[i]).at <= 10_000,
        steps@.len() > 0 ==> exists|i: int| 0 <= i < steps@.len() && (#[trigger] steps@[i]).at == 0,
        forall|i: int, j: int|
            0 <= i < steps@.len() && 0 <= j < steps@.len() ==> (#[trigger] steps@[i]).at - (
            #[trigger] steps@[j]).at == spec_seed_of(agreed@, steps@[i].profile) as int % 10_001
                - spec_seed_of(agreed@, steps@[j].profile) as int % 10_001,
{
    let mut draws: Vec<ProfileDraw> = Vec::new();
    // Where each draw's profile stands in `others`.
    let ghost mut places: Seq<int> = Seq::empty();
    let mut i = 0;
    while i < others.len()
        invariant
            i <= others@.len(),
            others@.no_duplicates(),
            forall|k: int|
                0 <= k < others@.len() && table@.active.contains(#[trigger] others@[k])
                    ==> spec_agreed(agreed@, others@[k]),
            places.len() == draws@.len(),
            forall|k: int|
                #![trigger draws@[k]]
                #![trigger places[k]]
                0 <= k < draws@.len() ==> {
                    &&& 0 <= places[k] < i
                    &&& others@[places[k]] == draws@[k].profile
                    &&& table@.active.contains(draws@[k].profile)
                    &&& spec_agreed(agreed@, draws@[k].profile)
                    &&& draws@[k].seed == spec_seed_of(agreed@, draws@[k].profile)
                },
            forall|k: int, l: int|
                0 <= k < l < draws@.len() ==> (#[trigger] places[k]) < #[trigger] places[l],
            forall|k: int|
                0 <= k < i && table@.active.contains(#[trigger] others@[k]) ==> spec_agreed(
                    draws@,
                    others@[k],
                ),
        decreases others@.len() - i,
    {
        let q = others[i];
        let seed = if matches!(table.phase(q), Phase::Active) {
            seed_of(agreed, q)
        } else {
            None
        };
        if let Some(seed) = seed {
            let draw = ProfileDraw { profile: q, seed };
            proof {
                places = places.push(i as int);
                lemma_agreed_after_a_push(draws@, draw);
            }
            draws.push(draw);
        }
        i += 1;
    }
    let steps = crate::profiles::quit_schedule(&draws);
    proof {
        assert forall|q: ProfileRef|
            others@.contains(q) && #[trigger] table@.active.contains(q) implies spec_names(
            steps@,
            q,
        ) by {
            assert(others@[others@.index_of(q)] == q);
            let k = choose|k: int| 0 <= k < draws@.len() && (#[trigger] draws@[k]).profile == q;
            assert(steps@[k].profile == q);
        }
        assert forall|i: int| 0 <= i < steps@.len() implies others@.contains(
            (#[trigger] steps@[i]).profile,
        ) && table@.active.contains(steps@[i].profile) by {
            assert(steps@[i].profile == draws@[i].profile);
        }
    }
    steps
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
    let (least, most) = if draw.from_minutes <= draw.to_minutes {
        (u64::from(draw.from_minutes) * 60_000, u64::from(draw.to_minutes) * 60_000)
    } else {
        (u64::from(draw.to_minutes) * 60_000, u64::from(draw.from_minutes) * 60_000)
    };
    least + draw.seed % (most - least + 1)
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
        let table = Profiles::new();
        proof {
            assert forall|p: ProfileRef| !table@.stopping.contains(p) by {
                lemma_the_answers_by_what_they_hold(table@, p);
                assert(spec_phase(table@, p) is Inactive);
            }
            assert(table@ =~= spec_nothing(groups@).table);
        }
        Connections { table, groups, ended: Vec::new(), waiting: None }
    }

    /// Takes everything out, for a step to put it back whole: the table can
    /// not be changed in its place, past what every step keeps.
    fn take(&mut self) -> (r: (Profiles, Vec<Vec<ProfileRef>>, Vec<Ended>, Option<Waiting>))
        ensures
            old(self)@ == (Kept { table: r.0@, groups: r.1@, ended: r.2@, waiting: r.3 }),
    {
        let mut taken = Connections::new(Vec::new());
        core::mem::swap(self, &mut taken);
        (taken.table, taken.groups, taken.ended, taken.waiting)
    }

    /// Shows a profile that runs, and changes nothing else.
    fn show_running(&mut self, p: ProfileRef) -> (r: ShowStep)
        requires
            spec_runs(old(self)@.table, p),
        ensures
            final(self)@ == (Kept { table: spec_show(old(self)@.table, p), ..old(self)@ }),
            r == spec_show_step(old(self)@.table, p),
    {
        proof {
            use_type_invariant(&*self);
            lemma_the_steps_by_what_they_hold(self@.table, p);
        }
        let (mut table, groups, ended, waiting) = self.take();
        let step = table.show(p);
        *self = Connections { table, groups, ended, waiting };
        step
    }

    /// Connects a profile that does not run (CW-11): in front, or behind the
    /// one shown.
    fn connect(&mut self, p: ProfileRef, behind: bool)
        requires
            !spec_runs(old(self)@.table, p),
        ensures
            final(self)@ == spec_connected(
                old(self)@,
                if behind {
                    spec_show_behind(old(self)@.table, p)
                } else {
                    spec_show(old(self)@.table, p)
                },
                p,
            ),
    {
        proof {
            use_type_invariant(&*self);
            lemma_the_steps_by_what_they_hold(self@.table, p);
            lemma_show_behind(self@.table, p);
            lemma_connected(self@, spec_show(self@.table, p), p);
            lemma_connected(self@, spec_show_behind(self@.table, p), p);
        }
        let (mut table, groups, ended, waiting) = self.take();
        let in_front = if behind {
            table.shown()
        } else {
            None
        };
        table.show(p);
        if let Some(shown) = in_front {
            table.show(shown);
        }
        let ended = ended_but(&ended, p);
        let waiting = match waiting {
            Some(waiting) if !waiting.profile.same(p) && !apart(&groups, p, waiting.profile) => {
                Some(waiting)
            },
            _ => None,
        };
        *self = Connections { table, groups, ended, waiting };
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
    pub fn set_groups(&mut self, groups: Vec<Vec<ProfileRef>>)
        ensures
            final(self)@ == (Kept { groups: groups@, ..old(self)@ }),
            final(self)@.table == old(self)@.table,
    {
        proof {
            use_type_invariant(&*self);
        }
        let (table, _, ended, waiting) = self.take();
        *self = Connections { table, groups, ended, waiting };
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
        proof {
            use_type_invariant(&*self);
            lemma_the_steps_by_what_they_hold(self@.table, p);
            lemma_the_answers_by_what_they_hold(self@.table, p);
            lemma_other_phases(self@.table, p);
            lemma_connected(self@, spec_show(self@.table, p), p);
        }
        match self.table.phase(p) {
            Phase::Stopping => return AskStep::Refused,
            Phase::Active => {
                return if let ShowStep::Already = self.show_running(p) {
                    AskStep::Already
                } else {
                    AskStep::Switched
                };
            },
            Phase::Inactive => {},
        }
        let others = in_the_way(&self.table, &self.groups, p);
        let own_wait = match self.waiting {
            Some(waiting) if waiting.profile.same(p) => Some(waiting.wait),
            _ => None,
        };
        proof {
            assert(forall|q: ProfileRef|
                #![trigger others@.contains(q)]
                #![trigger self@.blocks(p, q)]
                #![trigger spec_apart(self@.groups, p, q)]
                others@.contains(q) <==> self@.blocks(p, q));
            assert(own_wait is Some <==> self@.waits(p));
        }
        if has_to_ask(&self.table, &others, agreed, own_wait.is_some()) {
            proof {
                let i = choose|i: int|
                    0 <= i < others@.len() && !spec_agreed(agreed@, #[trigger] others@[i]) && !(
                    own_wait is Some && !self@.table.active.contains(others@[i]));
                assert(others@.contains(others@[i]));
                assert(spec_asks_about(self@, p, agreed@, others@[i]));
            }
            return AskStep::Ask(others);
        }
        proof {
            assert forall|q: ProfileRef| !#[trigger] spec_asks_about(self@, p, agreed@, q) by {
                if self@.blocks(p, q) {
                    assert(others@.contains(q));
                    assert(others@[others@.index_of(q)] == q);
                }
            }
            if others@.len() > 0 {
                assert(others@.contains(others@[0]));
                assert(self@.blocks(p, others@[0]));
            }
        }
        let wait = match own_wait {
            Some(wait) => wait,
            None => wait_ms(draw),
        };
        if others.is_empty() && time_left(&self.groups, &self.ended, p, wait, now) == 0 {
            assert(self@.free(p, wait, now));
            let ends = match self.waiting {
                Some(waiting) if apart(&self.groups, p, waiting.profile) => Some(waiting.profile),
                _ => None,
            };
            self.connect(p, false);
            return AskStep::Started { ends };
        }
        assert(!self@.free(p, wait, now));
        proof {
            assert forall|i: int|
                0 <= i < others@.len() && self@.table.active.contains(
                    #[trigger] others@[i],
                ) implies spec_agreed(agreed@, others@[i]) by {
                assert(others@.contains(others@[i]));
                assert(!spec_asks_about(self@, p, agreed@, others@[i]));
            }
        }
        let disconnect = disconnects(&self.table, &others, agreed);
        proof {
            assert forall|q: ProfileRef|
                self@.blocks(p, q) && #[trigger] self@.table.active.contains(q) <==> exists|i: int|
                    0 <= i < disconnect@.len() && (#[trigger] disconnect@[i]).profile == q by {
                assert(others@.contains(q) <==> self@.blocks(p, q));
                assert(spec_names(disconnect@, q) <==> exists|i: int|
                    0 <= i < disconnect@.len() && (#[trigger] disconnect@[i]).profile == q);
            }
        }
        let (table, groups, ended, before) = self.take();
        let ends = match before {
            Some(waiting) if !waiting.profile.same(p) => Some(waiting.profile),
            _ => None,
        };
        let waiting = Some(Waiting { profile: p, wait });
        *self = Connections { table, groups, ended, waiting };
        AskStep::Waits { disconnect, ends }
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
        proof {
            use_type_invariant(&*self);
            lemma_the_steps_by_what_they_hold(self@.table, p);
            lemma_the_answers_by_what_they_hold(self@.table, p);
            lemma_connected(self@, spec_show(self@.table, p), p);
        }
        match self.table.phase(p) {
            Phase::Stopping => ShowStep::Refused,
            Phase::Active => self.show_running(p),
            Phase::Inactive => {
                let others = in_the_way(&self.table, &self.groups, p);
                assert(forall|q: ProfileRef|
                    #![trigger others@.contains(q)]
                    #![trigger self@.blocks(p, q)]
                    #![trigger spec_apart(self@.groups, p, q)]
                    others@.contains(q) <==> self@.blocks(p, q));
                if !others.is_empty() {
                    assert(others@.contains(others@[0]));
                    return ShowStep::Refused;
                }
                self.connect(p, false);
                ShowStep::Started
            },
        }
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
        proof {
            use_type_invariant(&*self);
            lemma_the_steps_by_what_they_hold(self@.table, p);
        }
        let (mut table, groups, ended, waiting) = self.take();
        let step = table.unload(p);
        *self = Connections { table, groups, ended, waiting };
        step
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
        proof {
            use_type_invariant(&*self);
            lemma_ended(self@, p, now);
        }
        if !matches!(self.table.phase(p), Phase::Stopping) {
            return false;
        }
        let (mut table, groups, ended, waiting) = self.take();
        table.stopped(p);
        let mut ended = ended_but(&ended, p);
        ended.push(Ended { profile: p, at: now });
        *self = Connections { table, groups, ended, waiting };
        true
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
        let waits = matches!(self.waiting, Some(waiting) if waiting.profile.same(p));
        if waits {
            proof {
                use_type_invariant(&*self);
            }
            let (table, groups, ended, _) = self.take();
            *self = Connections { table, groups, ended, waiting: None };
        }
        waits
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
        proof {
            use_type_invariant(&*self);
            lemma_show_behind(self@.table, p);
        }
        let Held::For(q, 0) = self.held(now) else {
            return false;
        };
        if !q.same(p) {
            return false;
        }
        assert(forall|q: ProfileRef|
            #![trigger spec_apart(self@.groups, p, q)]
            spec_apart(self@.groups, p, q) && spec_runs(self@.table, q) ==> self@.blocks(p, q));
        self.connect(p, true);
        true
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
        let Some(waiting) = self.waiting else {
            return Held::Nobody;
        };
        let p = waiting.profile;
        let others = in_the_way(&self.table, &self.groups, p);
        if !others.is_empty() {
            proof {
                assert(others@.contains(others@[0]));
                assert(self@.blocks(p, others@[0]));
            }
            return Held::ForAnother(p);
        }
        proof {
            assert forall|q: ProfileRef| !#[trigger] self@.blocks(p, q) by {
                assert(!others@.contains(q));
            }
        }
        Held::For(p, time_left(&self.groups, &self.ended, p, waiting.wait, now))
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

/// Whether some step of a schedule is for `q`.
spec fn spec_names(steps: Seq<ProfileStep>, q: ProfileRef) -> bool {
    exists|i: int| 0 <= i < steps.len() && (#[trigger] steps[i]).profile == q
}

/// Whether `wait` has passed, at `now`, since each profile of a list that is
/// apart from `p` ended ([`Kept::rested`]).
spec fn spec_all_rested(
    groups: Seq<Vec<ProfileRef>>,
    ended: Seq<Ended>,
    p: ProfileRef,
    wait: u64,
    now: u64,
) -> bool {
    forall|i: int|
        0 <= i < ended.len() && spec_apart(groups, p, (#[trigger] ended[i]).profile) ==> now
            - ended[i].at >= wait
}

/// Whether each profile of a list of endings stands in it once.
spec fn spec_each_once(ended: Seq<Ended>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < ended.len() ==> (#[trigger] ended[i]).profile != (#[trigger] ended[j]).profile
}

/// What a list of profiles holds once one more was put behind it.
proof fn lemma_held_after_a_push(list: Seq<ProfileRef>, p: ProfileRef)
    ensures
        forall|q: ProfileRef| #[trigger] list.push(p).contains(q) <==> list.contains(q) || q == p,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

}

/// Whom a yes is for once one more draw was put behind the others.
proof fn lemma_agreed_after_a_push(draws: Seq<ProfileDraw>, draw: ProfileDraw)
    ensures
        forall|p: ProfileRef|
            #![trigger spec_agreed(draws.push(draw), p)]
            spec_agreed(draws, p) || p == draw.profile ==> spec_agreed(draws.push(draw), p),
{
    let after = draws.push(draw);
    assert(after[draws.len() as int] == draw);
    assert forall|p: ProfileRef| #[trigger] spec_agreed(draws, p) implies spec_agreed(after, p) by {
        let k = choose|k: int| 0 <= k < draws.len() && (#[trigger] draws[k]).profile == p;
        assert(after[k].profile == p);
    }
}

/// The seed of the first place among the draws that is for `p`.
proof fn lemma_seed_is(draws: Seq<ProfileDraw>, p: ProfileRef, at: int)
    requires
        0 <= at < draws.len(),
        draws[at].profile == p,
        forall|k: int| 0 <= k < at ==> (#[trigger] draws[k]).profile != p,
    ensures
        spec_seed_of(draws, p) == draws[at].seed,
    decreases at,
{
    if at > 0 {
        assert(draws[0].profile != p);
        lemma_seed_is(draws.drop_first(), p, at - 1);
    }
}

/// The time left is never below nothing, and is nothing exactly when the
/// wait has passed since every ending that counts.
proof fn lemma_left(
    groups: Seq<Vec<ProfileRef>>,
    ended: Seq<Ended>,
    p: ProfileRef,
    wait: u64,
    now: u64,
)
    ensures
        spec_left(groups, ended, p, wait, now) >= 0,
        spec_left(groups, ended, p, wait, now) == 0 <==> spec_all_rested(
            groups,
            ended,
            p,
            wait,
            now,
        ),
    decreases ended.len(),
{
    if ended.len() > 0 {
        let before = ended.drop_last();
        lemma_left(groups, before, p, wait, now);
        assert(forall|i: int| 0 <= i < before.len() ==> #[trigger] before[i] == ended[i]);
        assert(ended.last() == ended[ended.len() - 1]);
        if spec_all_rested(groups, before, p, wait, now) {
            assert forall|i: int|
                0 <= i < ended.len() && spec_apart(groups, p, (#[trigger] ended[i]).profile) && i
                    < before.len() implies now - ended[i].at >= wait by {
                assert(before[i] == ended[i]);
            }
        } else {
            let i = choose|i: int|
                0 <= i < before.len() && spec_apart(groups, p, (#[trigger] before[i]).profile) && !(
                now - before[i].at >= wait);
            assert(ended[i] == before[i]);
        }
    }
}

/// A list of endings without those of `p`.
proof fn lemma_ended_but(ended: Seq<Ended>, p: ProfileRef)
    ensures
        forall|e: Ended| #[trigger]
            ended.filter(spec_ended_but(p)).contains(e) <==> ended.contains(e) && e.profile != p,
        spec_each_once(ended) ==> spec_each_once(ended.filter(spec_ended_but(p))),
    decreases ended.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    reveal(Seq::filter);
    if ended.len() > 0 {
        let before = ended.drop_last();
        let last = ended.last();
        let kept = before.filter(spec_ended_but(p));
        lemma_ended_but(before, p);
        assert(ended =~= before.push(last));
        if spec_each_once(ended) {
            assert(forall|i: int| 0 <= i < before.len() ==> #[trigger] before[i] == ended[i]);
            assert(spec_each_once(before));
            assert forall|i: int| 0 <= i < kept.len() implies (#[trigger] kept[i]).profile
                != last.profile by {
                assert(kept.contains(kept[i]));
                let k = before.index_of(kept[i]);
                assert(ended[k] == kept[i]);
                assert(ended[ended.len() - 1] == last);
            }
        }
    }
}

/// CW-12. What a profile that comes behind the one shown does to the table.
proof fn lemma_show_behind(t: Table, p: ProfileRef)
    requires
        t.wf(),
    ensures
        !spec_runs(t, p) ==> {
            let after = spec_show_behind(t, p);
            &&& after.wf()
            &&& after.stopping == t.stopping
            &&& forall|q: ProfileRef| #[trigger]
                after.active.contains(q) <==> t.active.contains(q) || q == p
            &&& t.active.len() == 0 ==> after.active == seq![p]
            &&& t.active.len() > 0 ==> after.active.len() > 0 && after.active.last()
                == t.active.last()
            &&& forall|q: ProfileRef| q != p ==> #[trigger] spec_phase(after, q) == spec_phase(t, q)
        },
{
    if !spec_runs(t, p) {
        let first = spec_show(t, p);
        lemma_the_steps_by_what_they_hold(t, p);
        lemma_the_answers_by_what_they_hold(t, p);
        if t.active.len() > 0 {
            let shown = t.active.last();
            assert(t.active.contains(shown));
            lemma_the_steps_by_what_they_hold(first, shown);
        } else {
            assert(t.active.push(p) =~= seq![p]);
        }
        let after = spec_show_behind(t, p);
        assert forall|q: ProfileRef| q != p implies #[trigger] spec_phase(after, q) == spec_phase(
            t,
            q,
        ) by {
            lemma_the_answers_by_what_they_hold(after, q);
            lemma_the_answers_by_what_they_hold(t, q);
        }
    }
}

/// PF-3. To show one profile changes no other's phase.
proof fn lemma_other_phases(t: Table, p: ProfileRef)
    requires
        t.wf(),
    ensures
        forall|q: ProfileRef|
            q != p ==> #[trigger] spec_phase(spec_show(t, p), q) == spec_phase(t, q),
{
    lemma_the_steps_by_what_they_hold(t, p);
    assert forall|q: ProfileRef| q != p implies #[trigger] spec_phase(spec_show(t, p), q)
        == spec_phase(t, q) by {
        lemma_the_answers_by_what_they_hold(spec_show(t, p), q);
        lemma_the_answers_by_what_they_hold(t, q);
    }
}

/// CW-11. What is kept is sound once `p` is connected, whichever place the
/// table gives it.
proof fn lemma_connected(kept: Kept, table: Table, p: ProfileRef)
    requires
        kept.wf(),
    ensures
        ({
            let after = spec_connected(kept, table, p);
            &&& table.wf() && (forall|q: ProfileRef| #[trigger]
                spec_runs(table, q) <==> spec_runs(kept.table, q) || q == p) ==> after.wf()
            &&& !after.waits(p)
            &&& forall|e: Ended| #[trigger]
                after.ended.contains(e) <==> kept.ended.contains(e) && e.profile != p
        }),
{
    lemma_ended_but(kept.ended, p);
    assert(spec_each_once(kept.ended));
    let after = spec_connected(kept, table, p);
    assert(spec_each_once(after.ended));
    if table.wf() && forall|q: ProfileRef| #[trigger]
        spec_runs(table, q) <==> spec_runs(kept.table, q) || q == p {
        assert forall|i: int| 0 <= i < after.ended.len() implies !spec_runs(
            table,
            (#[trigger] after.ended[i]).profile,
        ) by {
            let e = after.ended[i];
            assert(after.ended.contains(e));
        }
    }
}

/// CW-11. What is kept once a profile was reported to have ended.
proof fn lemma_ended(kept: Kept, p: ProfileRef, now: u64)
    requires
        kept.wf(),
    ensures
        ({
            let after = spec_ended(kept, p, now);
            &&& after.wf()
            &&& !kept.table.stopping.contains(p) ==> after == kept
            &&& kept.table.stopping.contains(p) ==> {
                &&& !spec_runs(after.table, p)
                &&& after.table.active == kept.table.active
                &&& after.ended.contains(Ended { profile: p, at: now })
                &&& forall|e: Ended|
                    e.profile != p ==> (#[trigger] after.ended.contains(e) <==> kept.ended.contains(
                        e,
                    ))
            }
        }),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if kept.table.stopping.contains(p) {
        lemma_the_steps_by_what_they_hold(kept.table, p);
        lemma_ended_but(kept.ended, p);
        assert(spec_each_once(kept.ended));
        let others = kept.ended.filter(spec_ended_but(p));
        let after = spec_ended(kept, p, now);
        assert forall|i: int| 0 <= i < others.len() implies (#[trigger] others[i]).profile != p
            && !spec_runs(kept.table, others[i].profile) by {
            let e = others[i];
            assert(others.contains(e));
            assert(kept.ended[kept.ended.index_of(e)] == e);
        }
        assert(after.ended.last() == Ended { profile: p, at: now });
        assert(after.ended.contains(Ended { profile: p, at: now }));
    }
}

/// CW-11 to CW-17. What any step does, as far as one profile goes: it leaves
/// all sound, and changes the groups only when that is the step; it connects
/// `q` only as the user's wish or at the end of its wait, and then nothing
/// keeps `q` back; it makes `q` wait only as the user's wish, for a time drawn
/// then; and it forgets no ending of a profile that does not run after it.
proof fn lemma_a_step(kept: Kept, step: Step, q: ProfileRef)
    requires
        kept.wf(),
    ensures
        ({
            let after = spec_step(kept, step);
            &&& after.wf()
            &&& step is Groups || after.groups == kept.groups
            &&& kept.table.active.contains(q) && !after.table.active.contains(q) ==> step == (
            Step::Unload { p: q })
            &&& spec_starts(kept, step, q) ==> {
                &&& !kept.blocked(q)
                &&& !after.waits(q)
                &&& match step {
                    Step::Ask { p, draw, now, .. } => p == q && kept.rested(
                        q,
                        spec_wait_for(kept, q, draw),
                        now,
                    ),
                    Step::ConnectNow { p } => p == q,
                    Step::ConnectDue { p, now } => {
                        &&& p == q
                        &&& kept.waits(q)
                        &&& kept.rested(q, kept.waiting->0.wait, now)
                        &&& after.waiting is None
                    },
                    _ => false,
                }
            }
            &&& after.waits(q) && !kept.waits(q) ==> spec_wishes(step, q)
            &&& after.waiting is Some && after.waiting != kept.waiting ==> {
                &&& step is Ask
                &&& after.waiting->0.wait == spec_wait_ms(step->Ask_draw)
            }
            &&& forall|e: Ended| #[trigger]
                kept.ended.contains(e) && !spec_runs(after.table, e.profile)
                    ==> after.ended.contains(e)
        }),
{
    assert forall|e: Ended| #[trigger] kept.ended.contains(e) implies !spec_runs(
        kept.table,
        e.profile,
    ) by {
        assert(kept.ended[kept.ended.index_of(e)] == e);
    }
    match step {
        Step::Groups(_) => {},
        Step::Ask { p, .. } => {
            lemma_the_steps_by_what_they_hold(kept.table, p);
            lemma_connected(kept, spec_show(kept.table, p), p);
        },
        Step::ConnectNow { p } => {
            lemma_the_steps_by_what_they_hold(kept.table, p);
            lemma_connected(kept, spec_show(kept.table, p), p);
        },
        Step::ConnectDue { p, .. } => {
            lemma_show_behind(kept.table, p);
            lemma_connected(kept, spec_show_behind(kept.table, p), p);
        },
        Step::Unload { p } => {
            lemma_the_steps_by_what_they_hold(kept.table, p);
        },
        Step::Stopped { p, now } => {
            lemma_the_steps_by_what_they_hold(kept.table, p);
            lemma_ended(kept, p, now);
        },
        Step::Leave { p } => {},
    }
}

/// CW-11. A run of steps leaves what is kept sound, and the groups where none
/// of the steps changes them.
proof fn lemma_a_run(start: Kept, steps: Seq<Step>)
    requires
        start.wf(),
    ensures
        spec_steps(start, steps).wf(),
        spec_same_groups(steps) ==> spec_steps(start, steps).groups == start.groups,
    decreases steps.len(),
{
    if steps.len() > 0 {
        let before = steps.drop_last();
        lemma_a_run(start, before);
        lemma_cw11_every_step_keeps_it_sound(spec_steps(start, before), steps.last());
        if spec_same_groups(steps) {
            assert(forall|i: int| 0 <= i < before.len() ==> #[trigger] before[i] == steps[i]);
            assert(!(steps[steps.len() - 1] is Groups));
        }
    }
}

/// CW-14 and CW-17. A profile that did not wait waits after a run of steps
/// only when one of them is the user's wish for it.
proof fn lemma_waits_only_when_wished(start: Kept, steps: Seq<Step>, p: ProfileRef)
    requires
        start.wf(),
        !start.waits(p),
        spec_steps(start, steps).waits(p),
    ensures
        exists|i: int| 0 <= i < steps.len() && #[trigger] spec_wishes(steps[i], p),
    decreases steps.len(),
{
    let before = steps.drop_last();
    lemma_a_run(start, before);
    lemma_a_step(spec_steps(start, before), steps.last(), p);
    if spec_steps(start, before).waits(p) {
        lemma_waits_only_when_wished(start, before, p);
        let i = choose|i: int| 0 <= i < before.len() && #[trigger] spec_wishes(before[i], p);
    } else {
        assert(spec_wishes(steps[steps.len() - 1], p));
    }
}

/// CW-15. What a run of steps keeps once `q` ended at `at`, where the user
/// does not ask for `q` and every wait is drawn from `least` minutes on.
proof fn lemma_an_ending_is_kept(start: Kept, steps: Seq<Step>, q: ProfileRef, at: u64, least: u32)
    requires
        start.wf(),
        !spec_runs(start.table, q),
        !start.waits(q),
        start.ended.contains(Ended { profile: q, at }),
        start.waiting matches Some(waiting) ==> waiting.wait >= least * 60_000,
        forall|i: int|
            #![trigger steps[i]]
            0 <= i < steps.len() ==> !spec_wishes(steps[i], q) && (steps[i] matches Step::Ask {
                draw,
                ..
            } ==> draw.from_minutes >= least && draw.to_minutes >= least),
    ensures
        ({
            let after = spec_steps(start, steps);
            &&& after.wf()
            &&& !spec_runs(after.table, q)
            &&& !after.waits(q)
            &&& after.ended.contains(Ended { profile: q, at })
            &&& after.waiting matches Some(waiting) ==> waiting.wait >= least * 60_000
        }),
    decreases steps.len(),
{
    if steps.len() > 0 {
        let before = steps.drop_last();
        assert(forall|i: int| 0 <= i < before.len() ==> #[trigger] before[i] == steps[i]);
        lemma_an_ending_is_kept(start, before, q, at, least);
        let last = steps[steps.len() - 1];
        assert(last == steps.last());
        lemma_a_step(spec_steps(start, before), last, q);
        if let Step::Ask { draw, .. } = last {
            lemma_a_wait_is_at_least(draw, least);
        }
    }
}

/// CW-8. A wait is no shorter than the least of its bounds.
proof fn lemma_a_wait_is_at_least(draw: WaitDraw, least: u32)
    requires
        draw.from_minutes >= least,
        draw.to_minutes >= least,
    ensures
        spec_wait_ms(draw) >= least * 60_000,
{
}

/// CW-7. Two profiles that stand in one group of two, and in no other, are
/// apart from each other and from none else.
proof fn lemma_a_pair(groups: Seq<Vec<ProfileRef>>, g: int, a: ProfileRef, b: ProfileRef)
    requires
        a != b,
        0 <= g < groups.len(),
        groups[g]@ == seq![a, b],
        forall|h: int|
            0 <= h < groups.len() && h != g ==> !(#[trigger] groups[h])@.contains(a)
                && !groups[h]@.contains(b),
    ensures
        forall|q: ProfileRef| #[trigger] spec_apart(groups, a, q) <==> q == b,
        forall|q: ProfileRef| #[trigger] spec_apart(groups, b, q) <==> q == a,
{
    let group = groups[g]@;
    assert(group[0] == a && group[1] == b);
    assert(group.contains(a) && group.contains(b));
    assert(forall|q: ProfileRef| #[trigger] group.contains(q) ==> q == a || q == b);
}

/// CW-7. A profile of no group is apart from none.
proof fn lemma_in_no_group(groups: Seq<Vec<ProfileRef>>, p: ProfileRef)
    requires
        forall|h: int| 0 <= h < groups.len() ==> !(#[trigger] groups[h])@.contains(p),
    ensures
        forall|q: ProfileRef| !#[trigger] spec_apart(groups, p, q),
        forall|q: ProfileRef| !#[trigger] spec_apart(groups, q, p),
{
}

/// CW-11. The endings of others than `p` in lists of none, one and two.
proof fn lemma_short_lists_of_endings(first: Ended, second: Ended, p: ProfileRef)
    ensures
        Seq::<Ended>::empty().filter(spec_ended_but(p)) == Seq::<Ended>::empty(),
        seq![first].filter(spec_ended_but(p)) == (if first.profile == p {
            Seq::empty()
        } else {
            seq![first]
        }),
        first.profile != p && second.profile != p ==> seq![first, second].filter(spec_ended_but(p))
            == seq![first, second],
{
    reveal_with_fuel(Seq::filter, 3);
    assert(seq![first].drop_last() =~= Seq::empty());
    assert(seq![first, second].drop_last() =~= seq![first]);
}

/// CW-11. A profile that neither runs nor is kept back is connected in front
/// (`ask`, `connect_now`), or behind the one shown (`connect_due`).
proof fn lemma_a_start_in_values(t: Table, p: ProfileRef)
    requires
        t.wf(),
        !spec_runs(t, p),
    ensures
        spec_show(t, p) == (Table { active: t.active.push(p), stopping: t.stopping }),
        t.active.len() == 1 ==> spec_show_behind(t, p) == (Table {
            active: seq![p, t.active[0]],
            stopping: t.stopping,
        }),
        t.active.len() == 0 ==> spec_show_behind(t, p) == (Table {
            active: seq![p],
            stopping: t.stopping,
        }),
{
    lemma_the_steps_by_what_they_hold(t, p);
    lemma_the_answers_by_what_they_hold(t, p);
    let first = spec_show(t, p);
    if t.active.len() == 1 {
        assert(t.active.contains(t.active[0]));
        lemma_an_active_one_leaves_its_place(first, t.active[0], 0);
        assert(first.active.remove(0).push(t.active[0]) =~= seq![p, t.active[0]]);
    } else if t.active.len() == 0 {
        assert(first.active =~= seq![p]);
    }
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
    assert(spec_wait_ms(WaitDraw { seed: 0, from_minutes: 5, to_minutes: 30 }) == 300_000)
        by (compute);
    assert(spec_wait_ms(WaitDraw { seed: 1, from_minutes: 5, to_minutes: 30 }) == 300_001)
        by (compute);
    assert(spec_wait_ms(WaitDraw { seed: 1_500_000, from_minutes: 5, to_minutes: 30 }) == 1_800_000)
        by (compute);
    assert(spec_wait_ms(WaitDraw { seed: 1_500_001, from_minutes: 5, to_minutes: 30 }) == 300_000)
        by (compute);
    assert(spec_wait_ms(WaitDraw { seed: 1, from_minutes: 30, to_minutes: 5 }) == 300_001)
        by (compute);
    assert(spec_wait_ms(WaitDraw { seed: 77, from_minutes: 5, to_minutes: 5 }) == 300_000)
        by (compute);
    assert(spec_wait_ms(WaitDraw { seed: 77, from_minutes: 0, to_minutes: 0 }) == 0) by (compute);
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
    let ten = WaitDraw { seed: 300_000, from_minutes: 5, to_minutes: 30 };
    let five = WaitDraw { seed: 0, from_minutes: 5, to_minutes: 30 };
    assert(spec_wait_ms(WaitDraw { seed: 300_000, from_minutes: 5, to_minutes: 30 }) == 600_000)
        by (compute);
    let none = Seq::<ProfileDraw>::empty();
    let yes = |p: ProfileRef| seq![ProfileDraw { profile: p, seed: 7 }];
    let free = Set::<ProfileRef>::empty();
    let start = spec_nothing(groups);
    let first = Kept { table: Table { active: seq![c], stopping: free }, ..start };
    let both = Kept { table: Table { active: seq![c, a], stopping: free }, ..start };
    let waits = Kept { waiting: Some(Waiting { profile: b, wait: 600_000 }), ..both };
    let stops = Kept { table: Table { active: seq![c], stopping: free.insert(a) }, ..waits };
    let ended = Ended { profile: a, at: 1_000_000 };
    let rests = Kept {
        table: Table { active: seq![c], stopping: free },
        ended: seq![ended],
        ..waits
    };
    let runs = Kept { waiting: None, ..rests };
    assert(!groups[0]@.contains(c));
    lemma_a_pair(groups, 0, a, b);
    lemma_in_no_group(groups, c);
    lemma_short_lists_of_endings(ended, ended, a);
    lemma_short_lists_of_endings(ended, ended, b);
    lemma_short_lists_of_endings(ended, ended, c);
    // Who runs.
    assert(both.table.active[0] == c && both.table.active[1] == a);
    assert(spec_runs(both.table, a) && !spec_runs(both.table, b));
    assert(stops.table.active[0] == c && spec_runs(stops.table, a) && !spec_runs(stops.table, b));
    assert(!spec_runs(rests.table, a) && !spec_runs(rests.table, b));
    // `c` and `a` start.
    assert(spec_step(start, Step::Ask { p: c, agreed: none, draw: ten, now: 0 }) =~~= first) by {
        lemma_a_start_in_values(start.table, c);
        assert(start.table.active.push(c) =~= seq![c]);
        assert(start.free(c, spec_wait_for(start, c, ten), 0));
        assert(forall|q: ProfileRef| !#[trigger] spec_asks_about(start, c, none, q));
    }
    assert(spec_step(first, Step::Ask { p: a, agreed: none, draw: ten, now: 0 }) =~~= both) by {
        lemma_a_start_in_values(first.table, a);
        assert(first.table.active.push(a) =~= seq![c, a]);
        assert(!spec_runs(first.table, b));
        assert(first.free(a, spec_wait_for(first, a, ten), 0));
        assert(forall|q: ProfileRef| !#[trigger] spec_asks_about(first, a, none, q));
    }
    // `b` is asked for while `a` runs.
    assert(both.blocks(b, a) && waits.blocks(b, a) && stops.blocks(b, a));
    assert(spec_asks_about(both, b, none, a));
    assert(yes(c)[0].profile == c && yes(a)[0].profile == a);
    assert(spec_asks_about(both, b, yes(c), a));
    assert(spec_step(waits, Step::Unload { p: a }) =~~= stops) by {
        lemma_an_active_one_leaves_its_place(waits.table, a, 1);
        assert(seq![c, a].remove(1) =~= seq![c]);
    }
    assert(forall|q: ProfileRef| !#[trigger] spec_asks_about(stops, b, none, q));
    assert(spec_step(stops, Step::Ask { p: b, agreed: none, draw: five, now: 0 }) =~~= stops);
    let unasked = Kept { waiting: None, ..stops };
    assert(unasked.blocks(b, a) && spec_asks_about(unasked, b, none, a));
    assert(spec_step(stops, Step::Stopped { p: a, now: 1_000_000 }) =~~= rests) by {
        lemma_the_steps_by_what_they_hold(stops.table, a);
        assert(free.insert(a).remove(a) =~= free);
        assert(Seq::<Ended>::empty().push(ended) =~= seq![ended]);
    }
    // Nothing runs that is apart from `b`, or from `a`.
    assert(!rests.blocked(b) && !rests.blocked(a));
    assert(rests.ended[0] == ended);
    lemma_a_start_in_values(rests.table, b);
    lemma_a_start_in_values(rests.table, a);
    assert(seq![c].push(b) =~= seq![c, b]);
    assert(seq![c].push(a) =~= seq![c, a]);
    assert(!rests.rested(b, 600_000, 1_599_999));
    assert(!rests.rested(b, 600_000, 900_000));
    assert(!rests.rested(b, 600_000, 1_400_000));
    assert(rests.rested(b, 600_000, 1_600_000));
    assert(rests.rested(a, 600_000, 1_000_001));
    assert(forall|q: ProfileRef| !#[trigger] spec_asks_about(rests, b, none, q));
    assert(forall|q: ProfileRef| !#[trigger] spec_asks_about(rests, a, none, q));
    assert(spec_step(rests, Step::Ask { p: b, agreed: none, draw: five, now: 1_400_000 })
        =~~= rests);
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
    let group = groups[0]@;
    assert(group[0] == a && group[1] == b && group[2] == c);
    reveal_with_fuel(spec_left, 4);
    let first = Ended { profile: b, at: 1_200_000 };
    let second = Ended { profile: a, at: 1_000_000 };
    let third = Ended { profile: d, at: 1_290_000 };
    let ended = seq![first, second, third];
    assert(ended.drop_last() =~= seq![first, second]);
    assert(seq![first, second].drop_last() =~= seq![first]);
    assert(seq![first].drop_last() =~= Seq::empty());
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
    let draws = seq![
        ProfileDraw { profile: a, seed: 11 },
        ProfileDraw { profile: b, seed: 22 },
        ProfileDraw { profile: a, seed: 33 },
    ];
    lemma_seed_is(draws, a, 0);
    lemma_seed_is(draws, b, 1);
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
    let ten = WaitDraw { seed: 0, from_minutes: 10, to_minutes: 10 };
    let none = Seq::<ProfileDraw>::empty();
    let one = Ended { profile: a, at: 1_000_000 };
    let other = Ended { profile: c, at: 1_000_000 };
    let rests = Kept { ended: seq![one, other], ..spec_nothing(groups) };
    let first = Kept { waiting: Some(Waiting { profile: b, wait: 600_000 }), ..rests };
    let second = Kept { waiting: Some(Waiting { profile: d, wait: 600_000 }), ..rests };
    let runs = Kept { table: Table { active: seq![d], stopping: Set::empty() }, ..rests };
    assert(!groups[1]@.contains(a) && !groups[1]@.contains(b));
    lemma_a_pair(groups, 0, a, b);
    lemma_a_pair(groups, 1, c, d);
    lemma_short_lists_of_endings(one, other, b);
    lemma_short_lists_of_endings(one, other, d);
    assert(rests.ended[0] == one && rests.ended[1] == other);
    // Nothing keeps `b` or `d` back but the wait.
    assert(!spec_runs(runs.table, a) && !spec_runs(runs.table, b));
    assert(!rests.rested(b, 600_000, 1_100_000) && !first.rested(d, 600_000, 1_100_000));
    assert(second.rested(d, 600_000, 9_000_000) && runs.rested(b, 600_000, 9_000_001));
    assert(forall|q: ProfileRef| !#[trigger] spec_asks_about(rests, b, none, q));
    lemma_a_start_in_values(rests.table, d);
    lemma_a_start_in_values(runs.table, b);
    assert(Seq::<ProfileRef>::empty().push(d) =~= seq![d]);
    assert(seq![d].push(b) =~= seq![d, b]);
}

/// CW-11. Every step leaves what is kept sound.
pub proof fn lemma_cw11_every_step_keeps_it_sound(kept: Kept, step: Step)
    requires
        kept.wf(),
    ensures
        spec_step(kept, step).wf(),
{
    let q = arbitrary::<ProfileRef>();
    lemma_a_step(kept, step, q);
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
    lemma_a_step(kept, step, a);
    lemma_a_step(kept, step, b);
    assert(kept.blocks(a, b) <==> spec_runs(kept.table, b));
    assert(kept.blocks(b, a) <==> spec_runs(kept.table, a));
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
    let start = spec_nothing(groups);
    if spec_both_run(spec_steps(start, steps), a, b) {
        lemma_cw13_after_a_change(start, steps, a, b, 0);
    }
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
    if k == steps.len() {
        assert(steps.take(k) =~= steps);
    } else {
        let before = steps.drop_last();
        lemma_a_run(start, before);
        lemma_cw13_no_step_brings_two_together(spec_steps(start, before), steps.last(), a, b);
        lemma_cw13_after_a_change(start, before, a, b, k);
        assert(before.take(k) =~= steps.take(k));
    }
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
    lemma_a_step(kept, step, p);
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
    let before = steps.drop_last();
    let kept = spec_steps(start, before);
    lemma_a_run(start, before);
    if spec_runs(kept.table, p) {
        lemma_cw14_only_what_was_asked_for_connects(start, before, p);
        let i = choose|i: int| 0 <= i < before.len() && #[trigger] spec_wishes(before[i], p);
    } else {
        lemma_a_step(kept, steps.last(), p);
        if kept.waits(p) {
            lemma_waits_only_when_wished(start, before, p);
            let i = choose|i: int| 0 <= i < before.len() && #[trigger] spec_wishes(before[i], p);
        } else {
            assert(spec_wishes(steps[steps.len() - 1], p));
        }
    }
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
    let ended = spec_step(start, Step::Stopped { p: q, now: at });
    lemma_ended(start, q, at);
    lemma_an_ending_is_kept(ended, steps, q, at, least);
    let before = spec_steps(ended, steps);
    lemma_a_step(before, last, p);
    let i = before.ended.index_of(Ended { profile: q, at });
    if let Step::Ask { draw, .. } = last {
        lemma_a_wait_is_at_least(draw, least);
    }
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
    lemma_a_step(kept, step, p);
    lemma_a_step(kept, step, q);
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
    let after = spec_step(start, first);
    lemma_a_step(start, first, p);
    lemma_a_run(after, steps);
    lemma_a_step(spec_steps(after, steps), last, q);
    if !spec_wishes(first, p) && !spec_wishes(last, q) {
        lemma_waits_only_when_wished(after, steps, q);
    }
}

} // verus!
