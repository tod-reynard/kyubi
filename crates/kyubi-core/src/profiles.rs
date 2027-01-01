// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Profiles while kyubi runs: which one launch activates, which are active,
//! shown and stopping, and the delays that keep them apart (D134, D240,
//! D241).
//!
//! Component 92 of [verification.md](../../../docs/verification.md),
//! properties PF-1 to PF-24.
//!
//! - [`launch_profile`]: the profile launch activates, if any;
//! - [`Profiles`]: the process's table of profiles, with a step for each
//!   thing that changes it, and the reads the profile switcher needs;
//! - [`own_delay`]: how long one account waits before it starts or stops
//!   with its profile;
//! - [`quit_schedule`]: when each active profile stops at a quit;
//! - [`share_an_exit`]: whether two profiles reach servers from one address;
//! - [`profile_name`]: the file name of a new profile, from its label;
//! - [`renamed_name`]: the file name of a profile that is renamed (D243);
//! - [`Work`], in the submodule `work`: whether a profile may be renamed or
//!   deleted or an account moved, one at a time, and in which steps (D242,
//!   D243, D244);
//! - [`hide_while_switching`]: whether the window is hidden from capture
//!   while it goes from one profile to another.
//!
//! A profile is a [`ProfileRef`], a number the shell interns from the
//! profile's name; no name is an input or an answer but in [`profile_name`]
//! and [`renamed_name`].
//! The core reads no clock and draws nothing: the shell draws each seed from
//! the operating system's random source, a fresh one for every delay.
use crate::layout::ProfileRef;
use crate::timing::delay_in;
#[cfg(verus_only)]
use crate::timing::{
    lemma_tm1_delay_is_within_its_bounds, lemma_tm9_delay_is_the_seed_modulo_the_span,
    spec_delay_in,
};
use vstd::prelude::*;
use vstd::slice::slice_subrange;

mod work;

pub use work::{
    AccountFate, DeletionFacts, DeletionRun, Job, LeavingAccount, RenameFacts, RenameRun,
    RenameStart, StepEnd, Ticket, Work, WorkAnswer, WorkEnd, WorkEvent, WorkHalt, WorkNext,
    WorkRefusal, WorkRun, WorkState, WorkStep, WorkTicket,
};

verus! {

/// PF-13. The most bytes a profile's name has.
pub const PROFILE_NAME_MAX: usize = 32;

/// PF-14. The most bytes of a new profile's name that come from its label:
/// with a number of up to three digits behind a `-` the name still fits.
pub const PROFILE_STEM_MAX: usize = 28;

/// PF-13. The last number tried behind a stem.
pub const PROFILE_NAME_TRIES: u32 = 999;

/// PF-10. The longest a quit's steps are apart, in milliseconds (Q414). It
/// is fixed here and is no setting's: with a total of none, every profile
/// would stop at one instant.
pub const QUIT_TOTAL_MS: u32 = 10_000;

/// PF-1. What launch does: what the command line names, and otherwise what
/// the setting says. A name that is no profile is never answered with
/// another profile.
pub closed spec fn spec_launch(
    flag: Wanted,
    start: Start,
    last: Wanted,
    default: ProfileRef,
) -> Launch {
    match flag {
        Wanted::Known(p) => Launch::Activate(p),
        Wanted::Unknown => Launch::Refuse,
        Wanted::Unset => match start {
            Start::Ask => Launch::Ask,
            Start::Named(Wanted::Known(p)) => Launch::Activate(p),
            Start::Named(_) => Launch::Ask,
            Start::Last => match last {
                Wanted::Known(p) => Launch::Activate(p),
                Wanted::Unknown => Launch::Ask,
                Wanted::Unset => Launch::Activate(default),
            },
        },
    }
}

/// PF-2. The table of profiles as a specification reads it.
#[verifier::ext_equal]
pub ghost struct Table {
    /// The active profiles in the order they were last shown in: the one
    /// shown now stands last.
    pub active: Seq<ProfileRef>,
    /// The profiles that are being disconnected.
    pub stopping: Set<ProfileRef>,
}

impl Table {
    /// PF-2. Each profile is active once at most, and none is active while
    /// it is being disconnected.
    pub open spec fn wf(self) -> bool {
        &&& self.active.no_duplicates()
        &&& forall|p: ProfileRef| #[trigger] self.active.contains(p) ==> !self.stopping.contains(p)
    }
}

/// PF-2. The phase a profile is in.
pub closed spec fn spec_phase(t: Table, p: ProfileRef) -> Phase {
    if t.active.contains(p) {
        Phase::Active
    } else if t.stopping.contains(p) {
        Phase::Stopping
    } else {
        Phase::Inactive
    }
}

/// PF-2. The profile shown: the active one shown most recently, if one is
/// active.
pub closed spec fn spec_shown(t: Table) -> Option<ProfileRef> {
    if t.active.len() == 0 {
        None
    } else {
        Some(t.active.last())
    }
}

/// The first place of a list that holds `p`, and the list's length when
/// none does.
pub closed spec fn spec_first_place(list: Seq<ProfileRef>, p: ProfileRef) -> int
    decreases list.len(),
{
    if list.len() == 0 || list.first() == p {
        0
    } else {
        1 + spec_first_place(list.drop_first(), p)
    }
}

/// A list without the first place that holds `p`.
pub closed spec fn spec_without(list: Seq<ProfileRef>, p: ProfileRef) -> Seq<ProfileRef> {
    if list.contains(p) {
        list.remove(spec_first_place(list, p))
    } else {
        list
    }
}

/// PF-3. The table after a profile was asked to be shown: the profile is the
/// one shown most recently, unless it is still being disconnected.
pub closed spec fn spec_show(t: Table, p: ProfileRef) -> Table {
    if t.stopping.contains(p) {
        t
    } else {
        Table { active: spec_without(t.active, p).push(p), stopping: t.stopping }
    }
}

/// PF-3. What the shell does to show a profile.
pub closed spec fn spec_show_step(t: Table, p: ProfileRef) -> ShowStep {
    match spec_phase(t, p) {
        Phase::Stopping => ShowStep::Refused,
        Phase::Inactive => ShowStep::Started,
        Phase::Active => if spec_shown(t) == Some(p) {
            ShowStep::Already
        } else {
            ShowStep::Switched
        },
    }
}

/// PF-4. The table after a profile was asked to be disconnected: an active
/// one is stopping, and the rest is as it was.
pub closed spec fn spec_unload(t: Table, p: ProfileRef) -> Table {
    if t.active.contains(p) {
        Table { active: spec_without(t.active, p), stopping: t.stopping.insert(p) }
    } else {
        t
    }
}

/// PF-4. What the shell does to disconnect a profile.
pub closed spec fn spec_unload_step(t: Table, p: ProfileRef) -> UnloadStep {
    if t.active.contains(p) {
        UnloadStep::Stop {
            next: spec_shown(spec_unload(t, p)),
            shown_changes: spec_shown(t) == Some(p),
        }
    } else {
        UnloadStep::Refused
    }
}

/// PF-5. The table after a profile was reported stopped.
pub closed spec fn spec_stopped(t: Table, p: ProfileRef) -> Table {
    Table { active: t.active, stopping: t.stopping.remove(p) }
}

/// PF-6. Whether both profiles are active and `later` was shown after
/// `earlier` was.
pub open spec fn spec_shown_after(t: Table, later: ProfileRef, earlier: ProfileRef) -> bool {
    exists|i: int, j: int|
        0 <= i < j < t.active.len() && #[trigger] t.active[i] == earlier && #[trigger] t.active[j]
            == later
}

/// PF-8. The profiles of a list in the order a walk forward from `shown`
/// meets them: those behind its first place, and then those before it. The
/// whole list, from its start, when the list does not hold it.
pub closed spec fn spec_round(order: Seq<ProfileRef>, shown: ProfileRef) -> Seq<ProfileRef> {
    if order.contains(shown) {
        let at = spec_first_place(order, shown);
        order.skip(at + 1) + order.take(at)
    } else {
        order
    }
}

/// PF-8. The first profile of a list that is active and not the one shown.
pub closed spec fn spec_first_other(t: Table, list: Seq<ProfileRef>) -> Option<ProfileRef>
    decreases list.len(),
{
    if list.len() == 0 {
        None
    } else if spec_phase(t, list.first()) is Active && spec_shown(t) != Some(list.first()) {
        Some(list.first())
    } else {
        spec_first_other(t, list.drop_first())
    }
}

/// PF-8. The active profile next to the one shown, in the list's order or
/// against it.
pub closed spec fn spec_neighbour(t: Table, order: Seq<ProfileRef>, forward: bool) -> Option<
    ProfileRef,
> {
    match spec_shown(t) {
        Some(shown) => {
            let round = spec_round(order, shown);
            spec_first_other(
                t,
                if forward {
                    round
                } else {
                    round.reverse()
                },
            )
        },
        None => None,
    }
}

/// PF-12. What moving an account from one profile to another takes.
pub closed spec fn spec_move(t: Table, from: ProfileRef, to: ProfileRef) -> MoveStep {
    if from == to || spec_phase(t, from) is Stopping || spec_phase(t, to) is Stopping {
        MoveStep::Refused
    } else {
        MoveStep::Go { stop: spec_phase(t, from) is Active, start: spec_phase(t, to) is Active }
    }
}

/// PF-9. The delay of one account within its profile.
pub closed spec fn spec_own_delay(spread: bool, seed: u64, max_secs: u32) -> u32 {
    if spread {
        crate::timing::spec_delay_in(seed, 0, max_secs)
    } else {
        0
    }
}

/// PF-10. The least of the delays drawn, and `total` when none is drawn.
pub closed spec fn spec_least_delay(draws: Seq<ProfileDraw>, total: u32) -> u32
    decreases draws.len(),
{
    if draws.len() == 0 {
        total
    } else {
        let before = spec_least_delay(draws.drop_last(), total);
        let last = crate::timing::spec_delay_in(draws.last().seed, 0, total);
        if last < before {
            last
        } else {
            before
        }
    }
}

/// PF-10. The steps of a quit: each profile at its own delay, counted from
/// the least of them.
pub closed spec fn spec_quit(draws: Seq<ProfileDraw>, total: u32) -> Seq<ProfileStep> {
    Seq::new(
        draws.len(),
        |i: int|
            ProfileStep {
                profile: draws[i].profile,
                at: (crate::timing::spec_delay_in(draws[i].seed, 0, total) - spec_least_delay(
                    draws,
                    total,
                )) as u32,
            },
    )
}

/// PF-11. Whether two exits show a server one address.
pub closed spec fn spec_same_exit(a: Exit, b: Exit) -> bool {
    match (a, b) {
        (Exit::Direct, Exit::Direct) => true,
        (Exit::Proxy(m), Exit::Proxy(n)) => m == n,
        _ => false,
    }
}

/// PF-11. Whether an exit of one list and an exit of the other show a server
/// one address.
pub closed spec fn spec_share(a: Seq<Exit>, b: Seq<Exit>) -> bool {
    exists|i: int, j: int|
        0 <= i < a.len() && 0 <= j < b.len() && spec_same_exit(#[trigger] a[i], #[trigger] b[j])
}

/// A small letter `a` to `z` or a digit, as an ASCII byte.
pub open spec fn spec_letter_or_digit(b: u8) -> bool {
    b'a' <= b <= b'z' || b'0' <= b <= b'9'
}

/// PF-13. A valid profile name, `[a-z0-9][a-z0-9_-]{0,31}`.
pub open spec fn spec_valid_name(name: Seq<u8>) -> bool {
    &&& 1 <= name.len() <= PROFILE_NAME_MAX
    &&& spec_letter_or_digit(name[0])
    &&& forall|k: int|
        0 <= k < name.len() ==> spec_letter_or_digit(#[trigger] name[k]) || name[k] == b'_'
            || name[k] == b'-'
}

/// PF-13. The device names of Windows, which name no directory there, as far
/// as a valid profile name can be one: `con`, `prn`, `aux`, `nul`, and `com`
/// or `lpt` with a digit from 1 to 9.
pub open spec fn spec_device(name: Seq<u8>) -> bool {
    ||| name =~= seq![b'c', b'o', b'n']
    ||| name =~= seq![b'p', b'r', b'n']
    ||| name =~= seq![b'a', b'u', b'x']
    ||| name =~= seq![b'n', b'u', b'l']
    ||| name.len() == 4 && b'1' <= name[3] <= b'9' && (name.take(3) =~= seq![b'c', b'o', b'm']
        || name.take(3) =~= seq![b'l', b'p', b't'])
}

/// PF-13. A name a new profile never gets: `last` and `ask`, which
/// `application.start_profile` gives a meaning, `default`, which every kyubi
/// has, `private`, the built-in profile whose settings it would get, and the
/// device names of Windows.
pub open spec fn spec_reserved(name: Seq<u8>) -> bool {
    ||| name =~= seq![b'l', b'a', b's', b't']
    ||| name =~= seq![b'a', b's', b'k']
    ||| name =~= seq![b'd', b'e', b'f', b'a', b'u', b'l', b't']
    ||| name =~= seq![b'p', b'r', b'i', b'v', b'a', b't', b'e']
    ||| spec_device(name)
}

/// PF-13. Whether a name is one of those taken.
pub open spec fn spec_taken(name: Seq<u8>, taken: Seq<Vec<u8>>) -> bool {
    exists|i: int| 0 <= i < taken.len() && (#[trigger] taken[i])@ =~= name
}

/// PF-14. What a character of a label is in the name: an ASCII letter as its
/// small letter, a digit or `_` as it is, and any other character none.
pub closed spec fn spec_kept(c: char) -> Option<u8> {
    if 'A' <= c <= 'Z' {
        Some((c as u8 + 32) as u8)
    } else if 'a' <= c <= 'z' || '0' <= c <= '9' || c == '_' {
        Some(c as u8)
    } else {
        None
    }
}

/// PF-14. A label with each run of characters that are not kept as one `-`.
pub closed spec fn spec_dashed(label: Seq<char>) -> Seq<u8>
    decreases label.len(),
{
    if label.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_dashed(label.drop_last());
        match spec_kept(label.last()) {
            Some(b) => before.push(b),
            None => if before.len() > 0 && before.last() == b'-' {
                before
            } else {
                before.push(b'-')
            },
        }
    }
}

/// PF-14. A text without the `-` and `_` it starts with.
pub closed spec fn spec_trim_start(text: Seq<u8>) -> Seq<u8>
    decreases text.len(),
{
    if text.len() > 0 && (text.first() == b'-' || text.first() == b'_') {
        spec_trim_start(text.drop_first())
    } else {
        text
    }
}

/// PF-14. A text without the `-` and `_` it ends with.
pub closed spec fn spec_trim_end(text: Seq<u8>) -> Seq<u8>
    decreases text.len(),
{
    if text.len() > 0 && (text.last() == b'-' || text.last() == b'_') {
        spec_trim_end(text.drop_last())
    } else {
        text
    }
}

/// PF-14. A text's first 28 bytes, or all of a shorter one.
pub closed spec fn spec_cut(text: Seq<u8>) -> Seq<u8> {
    if text.len() > PROFILE_STEM_MAX {
        text.take(PROFILE_STEM_MAX as int)
    } else {
        text
    }
}

/// PF-14. The part of a new profile's name that comes from its label, and
/// `profile` for a label that gives none. What is trimmed from the end
/// before the cut would be trimmed after it too, so it is trimmed once.
pub closed spec fn spec_stem(label: Seq<char>) -> Seq<u8> {
    let stem = spec_trim_end(spec_cut(spec_trim_start(spec_dashed(label))));
    if stem.len() == 0 {
        seq![b'p', b'r', b'o', b'f', b'i', b'l', b'e']
    } else {
        stem
    }
}

/// PF-13. A number below 1000 in decimal digits.
pub closed spec fn spec_digits(n: int) -> Seq<u8> {
    let last = (b'0' + n % 10) as u8;
    if n < 10 {
        seq![last]
    } else if n < 100 {
        seq![(b'0' + n / 10) as u8, last]
    } else {
        seq![(b'0' + n / 100) as u8, (b'0' + n / 10 % 10) as u8, last]
    }
}

/// PF-13. The `n`th name tried: the stem, and from the second on the stem
/// with `-` and the number.
pub closed spec fn spec_candidate(stem: Seq<u8>, n: int) -> Seq<u8> {
    if n <= 1 {
        stem
    } else {
        stem.push(b'-') + spec_digits(n)
    }
}

/// PF-13. The first name from the `n`th on that is neither reserved nor
/// taken.
pub closed spec fn spec_first_free(stem: Seq<u8>, taken: Seq<Vec<u8>>, n: int) -> Option<Seq<u8>>
    decreases PROFILE_NAME_TRIES + 1 - n,
{
    if n > PROFILE_NAME_TRIES {
        None
    } else {
        let name = spec_candidate(stem, n);
        if spec_reserved(name) || spec_taken(name, taken) {
            spec_first_free(stem, taken, n + 1)
        } else {
            Some(name)
        }
    }
}

/// PF-13, PF-14. The name of a new profile.
pub closed spec fn spec_profile_name(label: Seq<char>, taken: Seq<Vec<u8>>) -> Option<Seq<u8>> {
    spec_first_free(spec_stem(label), taken, 1)
}

/// PF-17. The name `default`.
pub open spec fn spec_is_default(name: Seq<u8>) -> bool {
    name =~= seq![b'd', b'e', b'f', b'a', b'u', b'l', b't']
}

/// PF-17. Whether a label could have given a profile this name: it is one of
/// the names tried for the label, numbered or not, taken or reserved or not.
pub closed spec fn spec_could_give(label: Seq<char>, name: Seq<u8>) -> bool {
    exists|n: int|
        1 <= n <= PROFILE_NAME_TRIES && #[trigger] spec_candidate(spec_stem(label), n) == name
}

/// PF-17. The name of a profile after a rename: `default` keeps its own, any
/// other keeps one its new label could have given it, and gets what a new
/// profile of that label would where it could not.
pub closed spec fn spec_renamed_name(
    present: Seq<u8>,
    label: Seq<char>,
    taken: Seq<Vec<u8>>,
) -> Option<Seq<u8>> {
    if spec_is_default(present) || spec_could_give(label, present) {
        Some(present)
    } else {
        spec_profile_name(label, taken)
    }
}

/// PF-15. Whether the window is hidden from capture during a switch.
pub closed spec fn spec_hide_while_switching(leaving: bool, entering: bool) -> bool {
    leaving || entering
}

/// What a profile's name, looked up by the shell, came to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// No name was given or recorded.
    Unset,
    /// A name was given or recorded and no profile has it, or what was
    /// recorded could not be read.
    Unknown,
    /// The profile the name names.
    Known(ProfileRef),
}

/// The value of `application.start_profile` (D241).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// The profile last shown.
    Last,
    /// Show the list of profiles. Also a value that could not be read.
    Ask,
    /// A profile's name.
    Named(Wanted),
}

/// What launch does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    /// Activate this profile.
    Activate(ProfileRef),
    /// Show the list of profiles and connect nothing.
    Ask,
    /// End before anything starts: the command line names no profile there
    /// is.
    Refuse,
}

/// What a profile is doing (D134).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// None of its accounts runs and none of its stores is open.
    Inactive,
    /// Its accounts run, whether a window shows it or not.
    Active,
    /// It was disconnected and its accounts have not all stopped yet.
    Stopping,
}

/// What the shell does to show a profile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ShowStep {
    /// Nothing: it is the one shown.
    Already,
    /// Put its workspace in the window. It is active already.
    Switched,
    /// Start its accounts, and put its workspace in the window.
    Started,
    /// Nothing: it is still stopping.
    Refused,
}

/// What the shell does to disconnect a profile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UnloadStep {
    /// Nothing: the profile is not active.
    Refused,
    /// Stop its accounts, and report it with [`Profiles::stopped`] once all
    /// have stopped and their stores are closed.
    Stop {
        /// The profile shown afterwards, and none when no profile is active
        /// any more: the window then shows the list of profiles.
        next: Option<ProfileRef>,
        /// Whether the profile disconnected was the one shown, so that the
        /// window has to change.
        shown_changes: bool,
    },
}

/// What moving an account to another profile takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MoveStep {
    /// Nothing: the profiles are one, or one of them is still stopping.
    Refused,
    /// Move it.
    Go {
        /// Stop the account first: its old profile is active.
        stop: bool,
        /// Start the account afterwards: its new profile is active.
        start: bool,
    },
}

/// A seed the shell drew for one profile's place in a quit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ProfileDraw {
    /// The profile.
    pub profile: ProfileRef,
    /// The seed, fresh from the operating system's random source.
    pub seed: u64,
}

/// When one profile stops at a quit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ProfileStep {
    /// The profile.
    pub profile: ProfileRef,
    /// How long after the quit it stops, in milliseconds.
    pub at: u32,
}

/// Where a server sees an account come from, as its network policy says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// This machine's own address.
    Direct,
    /// A proxy, by the shell's number for its endpoint: equal numbers for
    /// equal endpoints and for no others.
    Proxy(u32),
    /// A Tor circuit of the account's own.
    Isolated,
}

/// The process's table of profiles (D134, D240): which are active, in which
/// order they were shown, and which are being disconnected. Its fields are
/// private: it starts from [`Profiles::new`] and changes only by
/// [`Profiles::show`], [`Profiles::unload`] and [`Profiles::stopped`].
pub struct Profiles {
    active: Vec<ProfileRef>,
    stopping: Vec<ProfileRef>,
}

impl View for Profiles {
    type V = Table;

    closed spec fn view(&self) -> Table {
        Table { active: self.active@, stopping: self.stopping@.to_set() }
    }
}

/// PF-1. Decides which profile launch activates.
///
/// `flag` is the name given with `--profile`, `start` the value of
/// `application.start_profile`, `last` the profile last shown as the last
/// session recorded it, and `default` the profile `default`.
///
/// The answer is the profile named, and never another in its place: a
/// `--profile` that names no profile refuses to start, and a setting or a
/// record that names none asks. `default` is activated in one case alone, a
/// first start: no `--profile`, the setting `last`, and nothing recorded.
pub fn launch_profile(flag: Wanted, start: Start, last: Wanted, default: ProfileRef) -> (r: Launch)
    ensures
        r == spec_launch(flag, start, last, default),
        // The command line refuses what is no profile, and nothing else does.
        r is Refuse <==> flag is Unknown,
        // A profile is activated only where it was named, or on a first
        // start.
        r matches Launch::Activate(p) ==> {
            ||| flag == Wanted::Known(p)
            ||| flag is Unset && start == Start::Named(Wanted::Known(p))
            ||| flag is Unset && start is Last && last == Wanted::Known(p)
            ||| flag is Unset && start is Last && last is Unset && p == default
        },
        // And there it is.
        flag matches Wanted::Known(p) ==> r == Launch::Activate(p),
        flag is Unset ==> (start matches Start::Named(Wanted::Known(p)) ==> r == Launch::Activate(
            p,
        )),
        flag is Unset && start is Last ==> (last matches Wanted::Known(p) ==> r == Launch::Activate(
            p,
        )),
        flag is Unset && start is Last && last is Unset ==> r == Launch::Activate(default),
{
    match flag {
        Wanted::Known(p) => Launch::Activate(p),
        Wanted::Unknown => Launch::Refuse,
        Wanted::Unset => match start {
            Start::Named(Wanted::Known(p)) => Launch::Activate(p),
            Start::Ask | Start::Named(_) => Launch::Ask,
            Start::Last => match last {
                Wanted::Known(p) => Launch::Activate(p),
                Wanted::Unknown => Launch::Ask,
                Wanted::Unset => Launch::Activate(default),
            },
        },
    }
}

/// The first place of `list` that holds `p`, and its length when none does.
fn first_place(list: &[ProfileRef], p: ProfileRef) -> (at: usize)
    ensures
        at == spec_first_place(list@, p),
        at <= list@.len(),
        at < list@.len() <==> list@.contains(p),
{
    let mut i = 0;
    while i < list.len() && !list[i].same(p)
        invariant
            i <= list@.len(),
            forall|k: int| 0 <= k < i ==> list@[k] != p,
        decreases list@.len() - i,
    {
        i += 1;
    }
    proof {
        lemma_first_place(list@, p);
    }
    i
}

/// `list` without the first place that holds `p`.
fn without(list: &[ProfileRef], p: ProfileRef) -> (r: Vec<ProfileRef>)
    ensures
        r@ == spec_without(list@, p),
{
    let at = first_place(list, p);
    let mut rest: Vec<ProfileRef> = Vec::new();
    let mut i = 0;
    while i < list.len()
        invariant
            i <= list@.len(),
            rest@ =~= (if i <= at {
                list@.take(i as int)
            } else {
                list@.take(at as int) + list@.subrange(at + 1, i as int)
            }),
        decreases list@.len() - i,
    {
        if i != at {
            rest.push(list[i]);
        }
        i += 1;
    }
    rest
}

impl Profiles {
    /// PF-2. Each profile once, and in one phase.
    #[verifier::type_invariant]
    closed spec fn inv(&self) -> bool {
        &&& self@.wf()
        &&& self.stopping@.no_duplicates()
    }

    /// PF-2. No profile is active and none is shown, as when kyubi starts.
    #[expect(
        clippy::new_without_default,
        reason = "the shell makes one table for the process, and asks for it by name"
    )]
    pub fn new() -> (r: Profiles)
        ensures
            r@.active.len() == 0,
            forall|p: ProfileRef| #[trigger] spec_phase(r@, p) is Inactive,
            spec_shown(r@) is None,
    {
        Profiles { active: Vec::new(), stopping: Vec::new() }
    }

    /// PF-2. Decides what a profile is doing.
    pub fn phase(&self, p: ProfileRef) -> (r: Phase)
        ensures
            r == spec_phase(self@, p),
            r is Active <==> self@.active.contains(p),
            r is Stopping <==> self@.stopping.contains(p),
    {
        proof {
            use_type_invariant(self);
        }
        if first_place(&self.active, p) < self.active.len() {
            Phase::Active
        } else if first_place(&self.stopping, p) < self.stopping.len() {
            Phase::Stopping
        } else {
            Phase::Inactive
        }
    }

    /// PF-2. Decides which profile is shown: the active one shown most
    /// recently, and none exactly when none is active.
    pub fn shown(&self) -> (r: Option<ProfileRef>)
        ensures
            r == spec_shown(self@),
            r matches Some(p) ==> spec_phase(self@, p) is Active,
            r is None <==> forall|p: ProfileRef| !(#[trigger] spec_phase(self@, p) is Active),
    {
        let count = self.active.len();
        if count == 0 {
            None
        } else {
            let p = self.active[count - 1];
            assert(spec_phase(self@, p) is Active);
            Some(p)
        }
    }

    /// PF-3. Shows a profile. An active one is shown now; an inactive one
    /// becomes active and is shown; one that is still stopping is refused
    /// and nothing changes.
    pub fn show(&mut self, p: ProfileRef) -> (r: ShowStep)
        ensures
            final(self)@ == spec_show(old(self)@, p),
            r == spec_show_step(old(self)@, p),
            // Each answer, exactly.
            r is Refused <==> old(self)@.stopping.contains(p),
            r is Started <==> !old(self)@.active.contains(p) && !old(self)@.stopping.contains(p),
            r is Already <==> old(self)@.active.len() > 0 && old(self)@.active.last() == p,
            // Nothing changes where the shell has nothing to do.
            r is Refused || r is Already ==> final(self)@ == old(self)@,
            // Else the profile is active, and is the one shown.
            !(r is Refused) ==> spec_phase(final(self)@, p) is Active && spec_shown(final(self)@)
                == Some(p),
            // No other profile's phase changes.
            forall|q: ProfileRef|
                q != p ==> #[trigger] spec_phase(final(self)@, q) == spec_phase(old(self)@, q),
    {
        proof {
            use_type_invariant(&*self);
            lemma_show(self@, p);
        }
        match self.phase(p) {
            Phase::Stopping => ShowStep::Refused,
            Phase::Inactive => {
                let mut active = without(&self.active, p);
                active.push(p);
                self.active = active;
                ShowStep::Started
            },
            Phase::Active => {
                if self.active[self.active.len() - 1].same(p) {
                    return ShowStep::Already;
                }
                let mut active = without(&self.active, p);
                active.push(p);
                self.active = active;
                ShowStep::Switched
            },
        }
    }

    /// PF-4. Disconnects a profile. An active one is stopping from now on,
    /// and the answer says what is shown afterwards; any other is refused
    /// and nothing changes.
    pub fn unload(&mut self, p: ProfileRef) -> (r: UnloadStep)
        ensures
            final(self)@ == spec_unload(old(self)@, p),
            r == spec_unload_step(old(self)@, p),
            // Refused exactly when the profile is not active.
            r is Refused <==> !old(self)@.active.contains(p),
            r is Refused ==> final(self)@ == old(self)@,
            // Else it is stopping, and what is shown is another profile.
            r matches UnloadStep::Stop { next, shown_changes } ==> {
                &&& spec_phase(final(self)@, p) is Stopping
                &&& next == spec_shown(final(self)@)
                &&& next != Some(p)
                &&& next is None <==> old(self)@.active.len() == 1
                &&& shown_changes <==> old(self)@.active.last()
                    == p
                // One in the background changes nothing on screen.
                &&& !shown_changes ==> next == Some(
                    old(self)@.active.last(),
                )
                // After the one shown comes the one shown before it.
                &&& shown_changes && next is Some ==> next == Some(
                    old(self)@.active[old(self)@.active.len() - 2],
                )
            },
            // No other profile's phase changes.
            forall|q: ProfileRef|
                q != p ==> #[trigger] spec_phase(final(self)@, q) == spec_phase(old(self)@, q),
    {
        proof {
            use_type_invariant(&*self);
            lemma_unload(self@, p);
        }
        let count = self.active.len();
        if first_place(&self.active, p) == count {
            return UnloadStep::Refused;
        }
        let shown_changes = self.active[count - 1].same(p);
        let mut stopping = without(&self.stopping, p);
        stopping.push(p);
        proof {
            broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

            assert(stopping@.to_set() =~= self@.stopping.insert(p));
        }
        *self = Profiles { active: without(&self.active, p), stopping };
        UnloadStep::Stop { next: self.shown(), shown_changes }
    }

    /// PF-5. Takes the report that a profile has stopped: every account of
    /// it has ended and its stores are closed. True when it was stopping,
    /// and it is inactive now; false when it was not, and nothing changes.
    pub fn stopped(&mut self, p: ProfileRef) -> (r: bool)
        ensures
            final(self)@ == spec_stopped(old(self)@, p),
            r <==> old(self)@.stopping.contains(p),
            r ==> spec_phase(final(self)@, p) is Inactive,
            !r ==> final(self)@ == old(self)@,
            // What is active, and what is shown, stays.
            final(self)@.active == old(self)@.active,
            // No other profile's phase changes.
            forall|q: ProfileRef|
                q != p ==> #[trigger] spec_phase(final(self)@, q) == spec_phase(old(self)@, q),
    {
        proof {
            use_type_invariant(&*self);
            lemma_without(self.stopping@, p);
        }
        let was = first_place(&self.stopping, p) < self.stopping.len();
        if was {
            self.stopping = without(&self.stopping, p);
        }
        was
    }

    /// PF-7. Lists the active profiles, the one shown most recently first.
    pub fn active(&self) -> (r: Vec<ProfileRef>)
        ensures
            r@ == self@.active.reverse(),
            // Every active profile, once, and nothing else.
            forall|p: ProfileRef| #[trigger] r@.contains(p) <==> spec_phase(self@, p) is Active,
            r@.no_duplicates(),
            // The one shown is first, and each was shown after the next.
            r@.len() > 0 ==> spec_shown(self@) == Some(r@[0]),
            forall|i: int, j: int|
                0 <= i < j < r@.len() ==> spec_shown_after(
                    self@,
                    #[trigger] r@[i],
                    #[trigger] r@[j],
                ),
    {
        proof {
            use_type_invariant(self);
        }
        let count = self.active.len();
        let mut list: Vec<ProfileRef> = Vec::new();
        while list.len() < count
            invariant
                count == self.active@.len(),
                list@.len() <= count,
                forall|k: int|
                    0 <= k < list@.len() ==> #[trigger] list@[k] == self.active@[count - 1 - k],
            decreases count - list@.len(),
        {
            list.push(self.active[count - 1 - list.len()]);
        }
        proof {
            lemma_reversed(self.active@);
            assert(list@ =~= self.active@.reverse());
        }
        list
    }

    /// PF-8. Decides which active profile stands next to the one shown in
    /// the switcher's list `order`: the next one, or with `forward` false
    /// the one before, going round at the ends. None when the list holds no
    /// other active profile.
    pub fn neighbour(&self, order: &[ProfileRef], forward: bool) -> (r: Option<ProfileRef>)
        ensures
            r == spec_neighbour(self@, order@, forward),
            // Only an active profile of the list that is not shown yet.
            r matches Some(p) ==> {
                &&& order@.contains(p)
                &&& spec_phase(self@, p) is Active
                &&& spec_shown(self@) != Some(p)
            },
            // None exactly when there is no such profile.
            r is None <==> forall|i: int|
                0 <= i < order@.len() ==> !self@.active.contains(#[trigger] order@[i])
                    || spec_shown(self@) == Some(order@[i]),
    {
        let shown = self.shown()?;
        // Where the walk forward starts, and how many profiles it meets.
        let at = first_place(order, shown);
        let (start, count) = if at < order.len() {
            (at + 1, order.len() - 1)
        } else {
            (0, order.len())
        };
        let ghost round = spec_round(order@, shown);
        let ghost walk = if forward {
            round
        } else {
            round.reverse()
        };
        proof {
            lemma_first_place(order@, shown);
            lemma_round(order@, shown);
            lemma_reversed(round);
            lemma_first_other(self@, walk);
        }
        let mut met = 0;
        while met < count
            invariant
                met <= count,
                count == walk.len(),
                count <= order@.len(),
                start <= order@.len(),
                spec_shown(self@) == Some(shown),
                round == spec_round(order@, shown),
                walk == (if forward {
                    round
                } else {
                    round.reverse()
                }),
                start == (if order@.contains(shown) {
                    spec_first_place(order@, shown) + 1
                } else {
                    0
                }),
                forall|k: int|
                    0 <= k < met ==> !(spec_phase(self@, #[trigger] walk[k]) is Active) || walk[k]
                        == shown,
            decreases count - met,
        {
            let k = if forward {
                met
            } else {
                count - 1 - met
            };
            let behind = order.len() - start;
            let p = if k < behind {
                order[start + k]
            } else {
                order[k - behind]
            };
            if matches!(self.phase(p), Phase::Active) && !p.same(shown) {
                proof {
                    lemma_first_other_at(self@, walk, met as int);
                }
                return Some(p);
            }
            met += 1;
        }
        None
    }

    /// PF-12. Decides whether an account may go from one profile to another
    /// now, and whether it has to stop before and start after. Refused when
    /// the two are one profile, and while either is still stopping.
    pub fn move_account(&self, from: ProfileRef, to: ProfileRef) -> (r: MoveStep)
        ensures
            r == spec_move(self@, from, to),
            r is Refused <==> from == to || self@.stopping.contains(from)
                || self@.stopping.contains(to),
            r matches MoveStep::Go { stop, start } ==> {
                &&& stop <==> self@.active.contains(from)
                &&& start <==> self@.active.contains(to)
            },
    {
        let old = self.phase(from);
        let new = self.phase(to);
        if from.same(to) || matches!(old, Phase::Stopping) || matches!(new, Phase::Stopping) {
            MoveStep::Refused
        } else {
            MoveStep::Go { stop: matches!(old, Phase::Active), start: matches!(new, Phase::Active) }
        }
    }
}

/// PF-9. Decides how long one account waits before it starts when its
/// profile is activated, or stops when its profile is disconnected, in
/// seconds. `spread` is the account's resolved
/// `privacy.timing.within_profile`, `seed` a fresh one for this account and
/// this start or stop, and `max_secs` the resolved
/// `privacy.timing.startup_delay_max_secs`.
///
/// Nothing without `spread`; with it `delay_in(seed, 0, max_secs)`, which no
/// other account's setting or seed enters.
pub fn own_delay(spread: bool, seed: u64, max_secs: u32) -> (secs: u32)
    ensures
        secs == spec_own_delay(spread, seed, max_secs),
        !spread ==> secs == 0,
        spread ==> secs as int == seed as int % (max_secs + 1),
        secs <= max_secs,
{
    if spread {
        delay_in(seed, 0, max_secs)
    } else {
        0
    }
}

/// The least of the delays drawn, and `total` when none is drawn.
fn least_delay(draws: &[ProfileDraw], total: u32) -> (least: u32)
    ensures
        least == spec_least_delay(draws@, total),
{
    let mut least = total;
    let mut i = 0;
    while i < draws.len()
        invariant
            i <= draws@.len(),
            least == spec_least_delay(draws@.take(i as int), total),
        decreases draws@.len() - i,
    {
        let delay = delay_in(draws[i].seed, 0, total);
        if delay < least {
            least = delay;
        }
        assert(draws@.take(i + 1).drop_last() =~= draws@.take(i as int));
        i += 1;
    }
    assert(draws@.take(i as int) =~= draws@);
    least
}

/// PF-10. Decides when each profile stops at a quit, from one seed for each,
/// in milliseconds counted from the quit.
///
/// Each profile's delay is `delay_in(seed, 0, QUIT_TOTAL_MS)`, and all are
/// counted from the least of them: some profile stops at once, none later
/// than the total, and a lone profile at once. Two profiles can draw one
/// instant, with a chance of one in 10,001. The steps stand in the order of
/// `draws`, not in that of their times.
pub fn quit_schedule(draws: &[ProfileDraw]) -> (steps: Vec<ProfileStep>)
    ensures
        steps@ == spec_quit(draws@, QUIT_TOTAL_MS),
        // A step for each draw, in its place.
        steps@.len() == draws@.len(),
        forall|i: int|
            0 <= i < draws@.len() ==> (#[trigger] steps@[i]).profile == draws@[i].profile,
        // None after ten seconds, and one at once.
        forall|i: int| 0 <= i < draws@.len() ==> (#[trigger] steps@[i]).at <= 10_000,
        draws@.len() > 0 ==> exists|i: int| 0 <= i < draws@.len() && (#[trigger] steps@[i]).at == 0,
        // As far apart as their seeds put them.
        forall|i: int, j: int|
            0 <= i < draws@.len() && 0 <= j < draws@.len() ==> (#[trigger] steps@[i]).at - (
            #[trigger] steps@[j]).at == draws@[i].seed as int % 10_001 - draws@[j].seed as int
                % 10_001,
{
    let least = least_delay(draws, QUIT_TOTAL_MS);
    proof {
        lemma_least_delay(draws@, QUIT_TOTAL_MS);
    }
    let mut steps: Vec<ProfileStep> = Vec::new();
    let mut i = 0;
    while i < draws.len()
        invariant
            i <= draws@.len(),
            least == spec_least_delay(draws@, QUIT_TOTAL_MS),
            forall|k: int|
                0 <= k < draws@.len() ==> least <= #[trigger] spec_delay_in(
                    draws@[k].seed,
                    0,
                    QUIT_TOTAL_MS,
                ),
            steps@ =~= spec_quit(draws@, QUIT_TOTAL_MS).take(i as int),
        decreases draws@.len() - i,
    {
        let draw = draws[i];
        steps.push(
            ProfileStep {
                profile: draw.profile,
                at: delay_in(draw.seed, 0, QUIT_TOTAL_MS) - least,
            },
        );
        i += 1;
    }
    proof {
        if draws@.len() > 0 {
            let first = choose|k: int|
                0 <= k < draws@.len() && #[trigger] spec_delay_in(draws@[k].seed, 0, QUIT_TOTAL_MS)
                    == least;
            assert(steps@[first].at == 0);
        }
        assert forall|i: int| 0 <= i < draws@.len() implies #[trigger] spec_delay_in(
            draws@[i].seed,
            0,
            QUIT_TOTAL_MS,
        ) == draws@[i].seed as int % 10_001 by {
            lemma_tm9_delay_is_the_seed_modulo_the_span(draws@[i].seed, 0, QUIT_TOTAL_MS);
        }
    }
    steps
}

/// Whether two exits show a server one address.
fn same_exit(a: Exit, b: Exit) -> (r: bool)
    ensures
        r == spec_same_exit(a, b),
{
    match (a, b) {
        (Exit::Direct, Exit::Direct) => true,
        (Exit::Proxy(m), Exit::Proxy(n)) => m == n,
        _ => false,
    }
}

/// PF-11. Decides whether two profiles reach servers from one address, from
/// the exits of their accounts: some account of each goes out directly, or
/// some account of each through the same proxy.
pub fn share_an_exit(a: &[Exit], b: &[Exit]) -> (r: bool)
    ensures
        r == spec_share(a@, b@),
        r <==> {
            ||| a@.contains(Exit::Direct) && b@.contains(Exit::Direct)
            ||| exists|n: u32| #[trigger] a@.contains(Exit::Proxy(n)) && b@.contains(Exit::Proxy(n))
        },
{
    let mut i = 0;
    while i < a.len()
        invariant
            i <= a@.len(),
            forall|x: int, y: int|
                0 <= x < i && 0 <= y < b@.len() ==> !spec_same_exit(
                    #[trigger] a@[x],
                    #[trigger] b@[y],
                ),
        decreases a@.len() - i,
    {
        let mut j = 0;
        while j < b.len()
            invariant
                i < a@.len(),
                j <= b@.len(),
                forall|y: int| 0 <= y < j ==> !spec_same_exit(a@[i as int], #[trigger] b@[y]),
            decreases b@.len() - j,
        {
            if same_exit(a[i], b[j]) {
                proof {
                    lemma_share(a@, b@);
                }
                return true;
            }
            j += 1;
        }
        i += 1;
    }
    proof {
        lemma_share(a@, b@);
    }
    false
}

/// What a character of a label is in the name.
fn kept(c: char) -> (r: Option<u8>)
    ensures
        r == spec_kept(c),
{
    match c {
        'A'..='Z' => Some(c as u8 + 32),
        _ if matches!(c, 'a'..='z' | '0'..='9' | '_') => Some(c as u8),
        _ => None,
    }
}

/// A label with each run of characters that are not kept as one `-`.
fn dashed(label: &[char]) -> (text: Vec<u8>)
    ensures
        text@ == spec_dashed(label@),
{
    let mut text: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < label.len()
        invariant
            i <= label@.len(),
            text@ == spec_dashed(label@.take(i as int)),
        decreases label@.len() - i,
    {
        assert(label@.take(i + 1).drop_last() =~= label@.take(i as int));
        if let Some(b) = kept(label[i]) {
            text.push(b);
        } else if text.is_empty() || text[text.len() - 1] != b'-' {
            text.push(b'-');
        }
        i += 1;
    }
    assert(label@.take(i as int) =~= label@);
    text
}

/// Whether a byte is trimmed at either end of a stem.
fn trimmed(b: u8) -> (r: bool)
    ensures
        r == spec_trimmed(b),
{
    b == b'-' || b == b'_'
}

/// The part of a new profile's name that comes from its label.
fn stem_of(label: &[char]) -> (stem: Vec<u8>)
    ensures
        stem@ == spec_stem(label@),
{
    let text = dashed(label);
    let mut start = 0;
    while start < text.len() && trimmed(text[start])
        invariant
            start <= text@.len(),
            forall|k: int| 0 <= k < start ==> spec_trimmed(#[trigger] text@[k]),
        decreases text@.len() - start,
    {
        start += 1;
    }
    let cut = if text.len() - start > PROFILE_STEM_MAX {
        start + PROFILE_STEM_MAX
    } else {
        text.len()
    };
    let mut end = cut;
    while start < end && trimmed(text[end - 1])
        invariant
            start <= end <= cut <= text@.len(),
            forall|k: int| end <= k < cut ==> spec_trimmed(#[trigger] text@[k]),
        decreases end,
    {
        end -= 1;
    }
    proof {
        lemma_stem_is(label@, start as int, cut as int, end as int);
    }
    if start == end {
        return vec![b'p', b'r', b'o', b'f', b'i', b'l', b'e'];
    }
    let mut stem: Vec<u8> = Vec::new();
    let mut i = start;
    while i < end
        invariant
            start <= i <= end <= text@.len(),
            stem@ =~= text@.subrange(start as int, i as int),
        decreases end - i,
    {
        stem.push(text[i]);
        i += 1;
    }
    stem
}

/// The `n`th name tried for a stem.
fn candidate(stem: &[u8], n: u32) -> (name: Vec<u8>)
    requires
        1 <= n <= PROFILE_NAME_TRIES,
    ensures
        name@ == spec_candidate(stem@, n as int),
{
    let mut name: Vec<u8> = Vec::new();
    name.extend_from_slice(stem);
    if n > 1 {
        name.push(b'-');
        if n >= 100 {
            name.push(b'0' + (n / 100 % 10) as u8);
        }
        if n >= 10 {
            name.push(b'0' + (n / 10 % 10) as u8);
        }
        name.push(b'0' + (n % 10) as u8);
        assert(name@ =~= spec_candidate(stem@, n as int));
    }
    name
}

/// Whether two texts are the same.
fn same_text(a: &[u8], b: &[u8]) -> (r: bool)
    ensures
        r == (a@ =~= b@),
{
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len()
        invariant
            i <= a@.len(),
            a@.len() == b@.len(),
            forall|k: int| 0 <= k < i ==> a@[k] == b@[k],
        decreases a@.len() - i,
    {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether a name is a device's on Windows.
#[expect(clippy::byte_char_slices, reason = "Verus gives a byte string no value")]
fn is_device(name: &[u8]) -> (r: bool)
    ensures
        r == spec_device(name@),
{
    if same_text(name, &[b'c', b'o', b'n']) || same_text(name, &[b'p', b'r', b'n']) {
        return true;
    }
    if same_text(name, &[b'a', b'u', b'x']) || same_text(name, &[b'n', b'u', b'l']) {
        return true;
    }
    if name.len() != 4 || name[3] < b'1' || name[3] > b'9' {
        return false;
    }
    let port = slice_subrange(name, 0, 3);
    same_text(port, &[b'c', b'o', b'm']) || same_text(port, &[b'l', b'p', b't'])
}

/// Whether a new profile never gets a name.
#[expect(clippy::byte_char_slices, reason = "Verus gives a byte string no value")]
fn reserved(name: &[u8]) -> (r: bool)
    ensures
        r == spec_reserved(name@),
{
    if same_text(name, &[b'l', b'a', b's', b't']) || same_text(name, &[b'a', b's', b'k']) {
        return true;
    }
    if same_text(name, &[b'd', b'e', b'f', b'a', b'u', b'l', b't']) {
        return true;
    }
    same_text(name, &[b'p', b'r', b'i', b'v', b'a', b't', b'e']) || is_device(name)
}

/// Whether a name is one of those taken.
fn is_taken(name: &[u8], taken: &[Vec<u8>]) -> (r: bool)
    ensures
        r == spec_taken(name@, taken@),
{
    let mut i = 0;
    while i < taken.len()
        invariant
            i <= taken@.len(),
            forall|k: int| 0 <= k < i ==> !((#[trigger] taken@[k])@ =~= name@),
        decreases taken@.len() - i,
    {
        if same_text(&taken[i], name) {
            return true;
        }
        i += 1;
    }
    false
}

/// PF-13, PF-14. Decides the file name of a new profile from the label the
/// user typed, given the names already taken.
///
/// PF-14: the stem is the label's ASCII letters as small letters, its digits
/// and its `_`, with every run of other characters as one `-`, no `-` or `_`
/// at either end, and at most 28 bytes; `profile` when nothing is left.
/// PF-13: the name is the first of the stem, the stem with `-2`, with `-3`
/// and so on to `-999` that is neither reserved nor taken, and none when all
/// are. It is always a valid name.
pub fn profile_name(label: &[char], taken: &[Vec<u8>]) -> (r: Option<Vec<u8>>)
    ensures
        match r {
            Some(name) => spec_profile_name(label@, taken@) == Some(name@),
            None => spec_profile_name(label@, taken@) is None,
        },
        // Valid, and free.
        r matches Some(name) ==> {
            &&& spec_valid_name(name@)
            &&& !spec_reserved(name@)
            &&& forall|i: int| 0 <= i < taken@.len() ==> (#[trigger] taken@[i])@ != name@
        },
        // None only when every name is taken.
        r is None ==> forall|n: int|
            2 <= n <= 999 ==> spec_taken(#[trigger] spec_candidate(spec_stem(label@), n), taken@),
{
    let stem = stem_of(label);
    let mut n = 1;
    while n <= PROFILE_NAME_TRIES
        invariant
            1 <= n <= PROFILE_NAME_TRIES + 1,
            stem@ == spec_stem(label@),
            spec_profile_name(label@, taken@) == spec_first_free(stem@, taken@, n as int),
        decreases PROFILE_NAME_TRIES + 1 - n,
    {
        let name = candidate(&stem, n);
        if !reserved(&name) && !is_taken(&name, taken) {
            proof {
                lemma_stem_shape(label@);
                lemma_candidate_is_valid(stem@, n as int);
            }
            return Some(name);
        }
        n += 1;
    }
    proof {
        lemma_none_free(stem@, taken@, 1);
    }
    None
}

/// Whether a name is that of the profile `default`.
#[expect(clippy::byte_char_slices, reason = "Verus gives a byte string no value")]
fn is_default(name: &[u8]) -> (r: bool)
    ensures
        r == spec_is_default(name@),
{
    same_text(name, &[b'd', b'e', b'f', b'a', b'u', b'l', b't'])
}

/// PF-17. Decides the file name of a profile once it is called `label`, from
/// the name it has, `present`, and the names already taken, which may hold
/// `present` too.
///
/// `default` keeps its name. Any other profile keeps the name it has where
/// the label could have given it that name: the label's stem, or the stem
/// with a number that [`profile_name`] tries, also where that name is
/// reserved for new profiles or a lower number has become free. Otherwise it
/// gets the name [`profile_name`] gives a new profile of that label. None
/// when no name is free.
pub fn renamed_name(present: &[u8], label: &[char], taken: &[Vec<u8>]) -> (r: Option<Vec<u8>>)
    ensures
        match r {
            Some(name) => spec_renamed_name(present@, label@, taken@) == Some(name@),
            None => spec_renamed_name(present@, label@, taken@) is None,
        },
        // `default` keeps its name, and nothing else gets it.
        spec_is_default(present@) ==> r is Some,
        r matches Some(name) ==> (spec_is_default(name@) <==> spec_is_default(present@)),
        // What the label gives stays, with a number and without.
        present@ == spec_stem(label@) ==> (r matches Some(name) && name@ == present@),
        forall|n: int|
            2 <= n <= 999 && present@ == #[trigger] spec_candidate(spec_stem(label@), n) ==> (
            r matches Some(name) && name@ == present@),
        // Another name than the present one is valid and free.
        r matches Some(name) ==> name@ == present@ || {
            &&& spec_valid_name(name@)
            &&& !spec_reserved(name@)
            &&& forall|i: int| 0 <= i < taken@.len() ==> (#[trigger] taken@[i])@ != name@
        },
        // Kept only where it is `default`'s or the label's stem comes first in
        // it.
        r matches Some(name) ==> name@ == present@ ==> spec_is_default(present@) || spec_stem(
            label@,
        ).is_prefix_of(present@),
        // None only when every name is taken, by others.
        r is None ==> forall|n: int|
            2 <= n <= 999 ==> spec_taken(#[trigger] spec_candidate(spec_stem(label@), n), taken@)
                && spec_candidate(spec_stem(label@), n) != present@,
{
    let stem = stem_of(label);
    let mut keeps = is_default(present);
    let mut n = 1;
    while !keeps && n <= PROFILE_NAME_TRIES
        invariant
            1 <= n <= PROFILE_NAME_TRIES + 1,
            stem@ == spec_stem(label@),
            keeps ==> spec_is_default(present@) || spec_could_give(label@, present@),
            !keeps ==> !spec_is_default(present@) && forall|m: int|
                1 <= m < n ==> #[trigger] spec_candidate(stem@, m) != present@,
        decreases PROFILE_NAME_TRIES + 1 - n,
    {
        keeps = same_text(present, &candidate(&stem, n));
        n += 1;
    }
    if !keeps {
        proof {
            lemma_the_first_free_is_tried(stem@, taken@, 1);
        }
        return profile_name(label, taken);
    }
    let mut name: Vec<u8> = Vec::new();
    name.extend_from_slice(present);
    Some(name)
}

/// PF-15. Decides whether the window is hidden from screen capture while it
/// goes from one profile to another, until the entered profile's first frame
/// has been drawn (D240). Each argument is whether the profile is excluded
/// from capture, as
/// [`capture_exclusion`](crate::capture::capture_exclusion) answered for it
/// (SC-1 to SC-4), so a setting that could not be read hides the window
/// here too. The window is left open to capture only when both allow it.
pub fn hide_while_switching(leaving_excluded: bool, entering_excluded: bool) -> (r: bool)
    ensures
        r == spec_hide_while_switching(leaving_excluded, entering_excluded),
        leaving_excluded ==> r,
        entering_excluded ==> r,
        !leaving_excluded && !entering_excluded ==> !r,
{
    leaving_excluded || entering_excluded
}

/// Whether a byte is trimmed at either end of a stem.
spec fn spec_trimmed(b: u8) -> bool {
    b == b'-' || b == b'_'
}

/// The first place of a list that holds `p`, in literal terms.
proof fn lemma_first_place(list: Seq<ProfileRef>, p: ProfileRef)
    ensures
        0 <= spec_first_place(list, p) <= list.len(),
        forall|k: int| 0 <= k < spec_first_place(list, p) ==> #[trigger] list[k] != p,
        spec_first_place(list, p) < list.len() ==> list[spec_first_place(list, p)] == p,
        list.contains(p) <==> spec_first_place(list, p) < list.len(),
    decreases list.len(),
{
    if list.len() > 0 && list.first() != p {
        let rest = list.drop_first();
        lemma_first_place(rest, p);
        assert(forall|k: int| 0 < k < list.len() ==> #[trigger] list[k] == rest[k - 1]);
    }
}

/// A list of profiles that each stand once, without one of them.
proof fn lemma_without(list: Seq<ProfileRef>, p: ProfileRef)
    requires
        list.no_duplicates(),
    ensures
        spec_without(list, p).no_duplicates(),
        spec_without(list, p).len() == list.len() - (if list.contains(p) {
            1int
        } else {
            0
        }),
        forall|q: ProfileRef| #[trigger]
            spec_without(list, p).contains(q) <==> list.contains(q) && q != p,
{
    lemma_first_place(list, p);
    let at = spec_first_place(list, p);
    let rest = spec_without(list, p);
    assert forall|q: ProfileRef| list.contains(q) && q != p implies #[trigger] rest.contains(q) by {
        let i = list.index_of(q);
        if list.contains(p) {
            assert(rest[if i < at {
                i
            } else {
                i - 1
            }] == q);
        }
    }
}

/// Whether a list holds `earlier` at some place before one that holds
/// `later`.
spec fn spec_stands_before(list: Seq<ProfileRef>, earlier: ProfileRef, later: ProfileRef) -> bool {
    exists|i: int, j: int|
        0 <= i < j < list.len() && #[trigger] list[i] == earlier && #[trigger] list[j] == later
}

/// Two profiles stand in one order with and without a third.
proof fn lemma_the_rest_keeps_its_order(
    list: Seq<ProfileRef>,
    p: ProfileRef,
    later: ProfileRef,
    earlier: ProfileRef,
)
    requires
        later != p,
        earlier != p,
    ensures
        spec_stands_before(spec_without(list, p), earlier, later) == spec_stands_before(
            list,
            earlier,
            later,
        ),
{
    lemma_first_place(list, p);
    if list.contains(p) {
        let rest = spec_without(list, p);
        let at = spec_first_place(list, p);
        assert(forall|k: int| 0 <= k < at ==> #[trigger] rest[k] == list[k]);
        assert(forall|k: int| at <= k < rest.len() ==> #[trigger] rest[k] == list[k + 1]);
        if spec_stands_before(list, earlier, later) {
            let (i, j) = choose|i: int, j: int|
                0 <= i < j < list.len() && #[trigger] list[i] == earlier && #[trigger] list[j]
                    == later;
            let x = if i < at {
                i
            } else {
                i - 1
            };
            let y = if j < at {
                j
            } else {
                j - 1
            };
            assert(rest[x] == earlier && rest[y] == later);
        }
    }
}

/// A list without a profile that first stands at `at`.
proof fn lemma_without_at(list: Seq<ProfileRef>, p: ProfileRef, at: int)
    requires
        0 <= at < list.len(),
        list[at] == p,
        forall|k: int| 0 <= k < at ==> #[trigger] list[k] != p,
    ensures
        spec_first_place(list, p) == at,
        spec_without(list, p) == list.remove(at),
{
    lemma_first_place(list, p);
}

/// What a step that shows a profile does to the table.
proof fn lemma_show(t: Table, p: ProfileRef)
    requires
        t.wf(),
    ensures
        spec_show(t, p).wf(),
        forall|q: ProfileRef|
            q != p ==> #[trigger] spec_phase(spec_show(t, p), q) == spec_phase(t, q),
        !t.stopping.contains(p) ==> spec_phase(spec_show(t, p), p) is Active,
        spec_shown(t) == Some(p) ==> spec_show(t, p) == t,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    lemma_without(t.active, p);
    lemma_first_place(t.active, p);
}

/// What a step that disconnects a profile does to the table.
proof fn lemma_unload(t: Table, p: ProfileRef)
    requires
        t.wf(),
    ensures
        spec_unload(t, p).wf(),
        forall|q: ProfileRef|
            q != p ==> #[trigger] spec_phase(spec_unload(t, p), q) == spec_phase(t, q),
        t.active.contains(p) ==> spec_phase(spec_unload(t, p), p) is Stopping,
        t.active.contains(p) && t.active.last() != p ==> spec_unload(t, p).active.last()
            == t.active.last(),
        t.active.contains(p) && t.active.last() == p && t.active.len() > 1 ==> spec_unload(
            t,
            p,
        ).active.last() == t.active[t.active.len() - 2],
{
    lemma_without(t.active, p);
    lemma_first_place(t.active, p);
}

/// PF-3 to PF-5, told by which profiles are active and which are stopping:
/// for `connect_when::apart`, to which the specification functions here are
/// closed.
pub(crate) proof fn lemma_the_steps_by_what_they_hold(t: Table, p: ProfileRef)
    requires
        t.wf(),
    ensures
        ({
            let shown = spec_show(t, p);
            let left = spec_unload(t, p);
            let ended = spec_stopped(t, p);
            &&& shown.wf() && left.wf() && ended.wf()
            &&& t.stopping.contains(p) || t.active.len() > 0 && t.active.last() == p ==> shown == t
            &&& !t.stopping.contains(p) ==> {
                &&& shown.stopping == t.stopping
                &&& shown.active.len() > 0 && shown.active.last() == p
                &&& forall|q: ProfileRef| #[trigger]
                    shown.active.contains(q) <==> t.active.contains(q) || q == p
            }
            &&& !t.stopping.contains(p) && !t.active.contains(p) ==> shown.active == t.active.push(
                p,
            )
            &&& !t.active.contains(p) ==> left == t
            &&& t.active.contains(p) ==> left.stopping == t.stopping.insert(p)
            &&& forall|q: ProfileRef| #[trigger]
                left.active.contains(q) <==> t.active.contains(q) && q != p
            &&& ended == (Table { active: t.active, stopping: t.stopping.remove(p) })
        }),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    lemma_show(t, p);
    lemma_unload(t, p);
    lemma_without(t.active, p);
}

/// PF-2 to PF-4. A profile's phase, the one shown, and the answers to a wish
/// to show or to disconnect one, told like the steps.
pub(crate) proof fn lemma_the_answers_by_what_they_hold(t: Table, p: ProfileRef)
    ensures
        spec_phase(t, p) == (if t.active.contains(p) {
            Phase::Active
        } else if t.stopping.contains(p) {
            Phase::Stopping
        } else {
            Phase::Inactive
        }),
        spec_shown(t) == (if t.active.len() == 0 {
            None
        } else {
            Some(t.active.last())
        }),
        t.active.contains(p) ==> spec_show_step(t, p) == (if t.active.last() == p {
            ShowStep::Already
        } else {
            ShowStep::Switched
        }),
        !t.active.contains(p) ==> spec_show_step(t, p) == (if t.stopping.contains(p) {
            ShowStep::Refused
        } else {
            ShowStep::Started
        }),
        spec_unload_step(t, p) is Refused <==> !t.active.contains(p),
{
}

/// PF-3 and PF-4. An active profile that is shown or disconnected leaves its
/// place in the order.
pub(crate) proof fn lemma_an_active_one_leaves_its_place(t: Table, p: ProfileRef, at: int)
    requires
        t.wf(),
        0 <= at < t.active.len(),
        t.active[at] == p,
    ensures
        spec_show(t, p) == (Table { active: t.active.remove(at).push(p), stopping: t.stopping }),
        spec_unload(t, p) == (Table {
            active: t.active.remove(at),
            stopping: t.stopping.insert(p),
        }),
{
    lemma_without_at(t.active, p, at);
    assert(t.active.contains(p));
}

/// A list of profiles that each stand once, from its end.
proof fn lemma_reversed(list: Seq<ProfileRef>)
    ensures
        forall|p: ProfileRef|
            #![trigger list.reverse().contains(p)]
            #![trigger list.contains(p)]
            list.reverse().contains(p) <==> list.contains(p),
{
    assert forall|p: ProfileRef| list.contains(p) implies #[trigger] list.reverse().contains(p) by {
        assert(list.reverse()[list.len() - 1 - list.index_of(p)] == p);
    }
}

/// Which profiles a walk round a list meets: those of the list, and all of
/// them but the one shown.
proof fn lemma_round(order: Seq<ProfileRef>, shown: ProfileRef)
    ensures
        forall|p: ProfileRef| #[trigger] spec_round(order, shown).contains(p) ==> order.contains(p),
        forall|i: int|
            0 <= i < order.len() && #[trigger] order[i] != shown ==> spec_round(
                order,
                shown,
            ).contains(order[i]),
{
    let at = spec_first_place(order, shown);
    let round = spec_round(order, shown);
    lemma_first_place(order, shown);
    assert forall|i: int|
        0 <= i < order.len() && #[trigger] order[i] != shown implies round.contains(order[i]) by {
        assert(round[if !order.contains(shown) {
            i
        } else if at < i {
            i - at - 1
        } else {
            order.len() - at - 1 + i
        }] == order[i]);
    }
}

/// The first active profile of a list that is not shown, in literal terms.
proof fn lemma_first_other(t: Table, list: Seq<ProfileRef>)
    ensures
        spec_first_other(t, list) matches Some(p) ==> {
            &&& list.contains(p)
            &&& spec_phase(t, p) is Active
            &&& spec_shown(t) != Some(p)
        },
        spec_first_other(t, list) is None ==> forall|p: ProfileRef| #[trigger]
            list.contains(p) ==> !(spec_phase(t, p) is Active) || spec_shown(t) == Some(p),
    decreases list.len(),
{
    if list.len() > 0 {
        let rest = list.drop_first();
        lemma_first_other(t, rest);
        assert(list =~= seq![list.first()] + rest);
        assert(forall|p: ProfileRef| #[trigger]
            list.contains(p) ==> p == list.first() || rest.contains(p));
    }
}

/// The answer of the neighbour, from the place `at` where the profile shown
/// first stands, the profiles a walk meets from there, and the place in
/// `walk` of the first that is active and not shown. Each is its list's
/// length where there is none.
proof fn lemma_neighbour_is(
    t: Table,
    order: Seq<ProfileRef>,
    at: int,
    forward: bool,
    walk: Seq<ProfileRef>,
    met: int,
)
    requires
        t.active.len() > 0,
        0 <= at <= order.len(),
        forall|k: int| 0 <= k < at ==> #[trigger] order[k] != t.active.last(),
        at < order.len() ==> order[at] == t.active.last(),
        walk =~= ({
            let round = if at < order.len() {
                order.skip(at + 1) + order.take(at)
            } else {
                order
            };
            if forward {
                round
            } else {
                round.reverse()
            }
        }),
        0 <= met <= walk.len(),
        forall|k: int|
            0 <= k < met ==> !t.active.contains(#[trigger] walk[k]) || walk[k] == t.active.last(),
        met < walk.len() ==> t.active.contains(walk[met]) && walk[met] != t.active.last(),
    ensures
        spec_neighbour(t, order, forward) == (if met < walk.len() {
            Some(walk[met])
        } else {
            None
        }),
{
    lemma_first_place(order, t.active.last());
    lemma_first_other_at(t, walk, met);
}

/// The first active profile of a list that is not shown, by its place.
proof fn lemma_first_other_at(t: Table, list: Seq<ProfileRef>, at: int)
    requires
        0 <= at <= list.len(),
        forall|k: int|
            0 <= k < at ==> !(spec_phase(t, #[trigger] list[k]) is Active) || spec_shown(t) == Some(
                list[k],
            ),
        at < list.len() ==> spec_phase(t, list[at]) is Active && spec_shown(t) != Some(list[at]),
    ensures
        spec_first_other(t, list) == (if at < list.len() {
            Some(list[at])
        } else {
            None
        }),
    decreases at,
{
    if at > 0 {
        let rest = list.drop_first();
        assert(forall|k: int| 0 <= k < rest.len() ==> #[trigger] rest[k] == list[k + 1]);
        lemma_first_other_at(t, rest, at - 1);
    }
}

/// The least delay is no draw's more, and is some draw's.
proof fn lemma_least_delay(draws: Seq<ProfileDraw>, total: u32)
    ensures
        spec_least_delay(draws, total) <= total,
        forall|i: int|
            0 <= i < draws.len() ==> spec_least_delay(draws, total) <= #[trigger] spec_delay_in(
                draws[i].seed,
                0,
                total,
            ),
        draws.len() > 0 ==> exists|i: int|
            0 <= i < draws.len() && #[trigger] spec_delay_in(draws[i].seed, 0, total)
                == spec_least_delay(draws, total),
    decreases draws.len(),
{
    if draws.len() > 0 {
        let rest = draws.drop_last();
        lemma_least_delay(rest, total);
        lemma_tm1_delay_is_within_its_bounds(draws.last().seed, 0, total);
        assert forall|i: int| 0 <= i < draws.len() implies spec_least_delay(draws, total)
            <= #[trigger] spec_delay_in(draws[i].seed, 0, total) by {
            if i < rest.len() {
                assert(rest[i] == draws[i]);
            } else {
                assert(draws[i] == draws.last());
            }
        }
        if rest.len() == 0 || spec_least_delay(draws, total) != spec_least_delay(rest, total) {
            assert(spec_delay_in(draws[draws.len() - 1].seed, 0, total) == spec_least_delay(
                draws,
                total,
            ));
        }
    }
}

/// Two profiles share an address in one of two ways.
proof fn lemma_share(a: Seq<Exit>, b: Seq<Exit>)
    ensures
        spec_share(a, b) <==> {
            ||| a.contains(Exit::Direct) && b.contains(Exit::Direct)
            ||| exists|n: u32| #[trigger] a.contains(Exit::Proxy(n)) && b.contains(Exit::Proxy(n))
        },
{
    if spec_share(a, b) {
        let (i, j) = choose|i: int, j: int|
            0 <= i < a.len() && 0 <= j < b.len() && spec_same_exit(
                #[trigger] a[i],
                #[trigger] b[j],
            );
        if let Exit::Proxy(n) = a[i] {
            assert(a.contains(Exit::Proxy(n)));
        }
    }
    if a.contains(Exit::Direct) && b.contains(Exit::Direct) {
        assert(spec_same_exit(a[a.index_of(Exit::Direct)], b[b.index_of(Exit::Direct)]));
    }
    assert forall|n: u32| #[trigger]
        a.contains(Exit::Proxy(n)) && b.contains(Exit::Proxy(n)) implies spec_share(a, b) by {
        assert(spec_same_exit(a[a.index_of(Exit::Proxy(n))], b[b.index_of(Exit::Proxy(n))]));
    }
}

/// A text trimmed at its start is the text from its first byte that stays.
proof fn lemma_trim_start(text: Seq<u8>, at: int)
    requires
        0 <= at <= text.len(),
        forall|k: int| 0 <= k < at ==> spec_trimmed(#[trigger] text[k]),
        at < text.len() ==> !spec_trimmed(text[at]),
    ensures
        spec_trim_start(text) == text.skip(at),
    decreases at,
{
    if at > 0 {
        let rest = text.drop_first();
        assert(forall|k: int| 0 <= k < rest.len() ==> #[trigger] rest[k] == text[k + 1]);
        lemma_trim_start(rest, at - 1);
    } else {
        assert(text.skip(0) =~= text);
    }
}

/// A text trimmed at its end is the text up to its last byte that stays.
proof fn lemma_trim_end(text: Seq<u8>, end: int)
    requires
        0 <= end <= text.len(),
        forall|k: int| end <= k < text.len() ==> spec_trimmed(#[trigger] text[k]),
        end > 0 ==> !spec_trimmed(text[end - 1]),
    ensures
        spec_trim_end(text) == text.take(end),
    decreases text.len() - end,
{
    if end < text.len() {
        lemma_trim_end(text.drop_last(), end);
    } else {
        assert(text.take(end) =~= text);
    }
}

/// Where a trim at the start of a text stops.
proof fn lemma_trim_start_stops(text: Seq<u8>) -> (at: int)
    ensures
        0 <= at <= text.len(),
        forall|k: int| 0 <= k < at ==> spec_trimmed(#[trigger] text[k]),
        at < text.len() ==> !spec_trimmed(text[at]),
    decreases text.len(),
{
    if text.len() > 0 && spec_trimmed(text[0]) {
        let rest = text.drop_first();
        let at = lemma_trim_start_stops(rest) + 1;
        assert(forall|k: int| 0 < k < text.len() ==> #[trigger] text[k] == rest[k - 1]);
        at
    } else {
        0
    }
}

/// Where a trim at the end of a text stops.
proof fn lemma_trim_end_stops(text: Seq<u8>) -> (end: int)
    ensures
        0 <= end <= text.len(),
        forall|k: int| end <= k < text.len() ==> spec_trimmed(#[trigger] text[k]),
        end > 0 ==> !spec_trimmed(text[end - 1]),
    decreases text.len(),
{
    if text.len() > 0 && spec_trimmed(text.last()) {
        let rest = text.drop_last();
        assert(forall|k: int| 0 <= k < rest.len() ==> #[trigger] text[k] == rest[k]);
        lemma_trim_end_stops(rest)
    } else {
        text.len() as int
    }
}

/// The stem of a label, from the places at which its dashed text is cut and
/// trimmed.
proof fn lemma_stem_is(label: Seq<char>, start: int, cut: int, end: int)
    requires
        0 <= start <= end <= cut <= spec_dashed(label).len(),
        forall|k: int| 0 <= k < start ==> spec_trimmed(#[trigger] spec_dashed(label)[k]),
        start < spec_dashed(label).len() ==> !spec_trimmed(spec_dashed(label)[start]),
        cut == (if spec_dashed(label).len() - start > PROFILE_STEM_MAX {
            start + PROFILE_STEM_MAX
        } else {
            spec_dashed(label).len() as int
        }),
        forall|k: int| end <= k < cut ==> spec_trimmed(#[trigger] spec_dashed(label)[k]),
        start < end ==> !spec_trimmed(spec_dashed(label)[end - 1]),
    ensures
        spec_stem(label) == (if start == end {
            seq![b'p', b'r', b'o', b'f', b'i', b'l', b'e']
        } else {
            spec_dashed(label).subrange(start, end)
        }),
{
    let text = spec_dashed(label);
    lemma_trim_start(text, start);
    let part = spec_cut(text.skip(start));
    assert(part =~= text.subrange(start, cut));
    lemma_trim_end(part, end - start);
}

/// A dashed label, one character longer.
broadcast proof fn lemma_dashed_push(label: Seq<char>, c: char)
    ensures
        #[trigger] spec_dashed(label.push(c)) == ({
            let before = spec_dashed(label);
            match spec_kept(c) {
                Some(b) => before.push(b),
                None => if before.len() > 0 && before.last() == b'-' {
                    before
                } else {
                    before.push(b'-')
                },
            }
        }),
{
    assert(label.push(c).drop_last() =~= label);
}

/// A label of characters that are all kept has no `-` put into it.
proof fn lemma_dashed_kept(label: Seq<char>)
    requires
        forall|k: int| 0 <= k < label.len() ==> spec_kept(#[trigger] label[k]) is Some,
    ensures
        spec_dashed(label) =~= Seq::new(label.len(), |k: int| spec_kept(label[k])->0),
    decreases label.len(),
{
    if label.len() > 0 {
        lemma_dashed_kept(label.drop_last());
    }
}

/// Every byte of a dashed label may stand in a name.
proof fn lemma_dashed_bytes(label: Seq<char>)
    ensures
        forall|k: int|
            0 <= k < spec_dashed(label).len() ==> spec_letter_or_digit(
                #[trigger] spec_dashed(label)[k],
            ) || spec_trimmed(spec_dashed(label)[k]),
    decreases label.len(),
{
    if label.len() > 0 {
        let before = spec_dashed(label.drop_last());
        lemma_dashed_bytes(label.drop_last());
        assert(forall|k: int|
            0 <= k < before.len() ==> #[trigger] spec_dashed(label)[k] == before[k]);
    }
}

/// A stem is a valid name of 28 bytes at most.
proof fn lemma_stem_shape(label: Seq<char>)
    ensures
        spec_valid_name(spec_stem(label)),
        spec_stem(label).len() <= PROFILE_STEM_MAX,
{
    let text = spec_dashed(label);
    lemma_dashed_bytes(label);
    let start = lemma_trim_start_stops(text);
    let cut = if text.len() - start > PROFILE_STEM_MAX {
        start + PROFILE_STEM_MAX
    } else {
        text.len() as int
    };
    let part = text.subrange(start, cut);
    let end = start + lemma_trim_end_stops(part);
    assert(forall|k: int| start <= k < cut ==> #[trigger] text[k] == part[k - start]);
    lemma_stem_is(label, start, cut, end);
}

/// Every name tried for a stem is valid.
proof fn lemma_candidate_is_valid(stem: Seq<u8>, n: int)
    requires
        spec_valid_name(stem),
        stem.len() <= PROFILE_STEM_MAX,
        1 <= n <= PROFILE_NAME_TRIES,
    ensures
        spec_valid_name(spec_candidate(stem, n)),
{
}

/// No reserved name holds a `-`.
proof fn lemma_no_reserved_name_has_a_dash(name: Seq<u8>, k: int)
    requires
        0 <= k < name.len(),
        name[k] == b'-',
    ensures
        !spec_reserved(name),
{
    assert(k < 3 <= name.len() ==> name.take(3)[k] == name[k]);
}

/// Where no name is free from the `from`th on, each with a number is taken.
proof fn lemma_none_free(stem: Seq<u8>, taken: Seq<Vec<u8>>, from: int)
    requires
        spec_first_free(stem, taken, from) is None,
    ensures
        forall|n: int|
            from <= n <= PROFILE_NAME_TRIES && 2 <= n ==> spec_taken(
                #[trigger] spec_candidate(stem, n),
                taken,
            ),
    decreases PROFILE_NAME_TRIES + 1 - from,
{
    if from <= PROFILE_NAME_TRIES {
        lemma_none_free(stem, taken, from + 1);
        if from >= 2 {
            assert(spec_candidate(stem, from)[stem.len() as int] == b'-');
            lemma_no_reserved_name_has_a_dash(spec_candidate(stem, from), stem.len() as int);
        }
    }
}

/// The first free name from the `from`th on, by its number.
proof fn lemma_first_free_is(stem: Seq<u8>, taken: Seq<Vec<u8>>, from: int, n: int)
    requires
        from <= n <= PROFILE_NAME_TRIES,
        forall|m: int|
            from <= m < n ==> spec_reserved(#[trigger] spec_candidate(stem, m)) || spec_taken(
                spec_candidate(stem, m),
                taken,
            ),
        !spec_reserved(spec_candidate(stem, n)),
        !spec_taken(spec_candidate(stem, n), taken),
    ensures
        spec_first_free(stem, taken, from) == Some(spec_candidate(stem, n)),
    decreases n - from,
{
    if from < n {
        lemma_first_free_is(stem, taken, from + 1, n);
    }
}

/// The first free name is one of those tried.
proof fn lemma_the_first_free_is_tried(stem: Seq<u8>, taken: Seq<Vec<u8>>, from: int)
    ensures
        spec_first_free(stem, taken, from) matches Some(name) ==> exists|n: int|
            from <= n <= PROFILE_NAME_TRIES && #[trigger] spec_candidate(stem, n) == name,
    decreases PROFILE_NAME_TRIES + 1 - from,
{
    if from <= PROFILE_NAME_TRIES {
        lemma_the_first_free_is_tried(stem, taken, from + 1);
    }
}

/// PF-1. The cases of launch, for a profile `p` that is named, a last one
/// `q` and the profile `default`.
pub proof fn lemma_pf1_launch_in_values(p: ProfileRef, q: ProfileRef, default: ProfileRef)
    ensures
// `--profile` with a profile's name, and with a name that is none.

        spec_launch(Wanted::Known(p), Start::Ask, Wanted::Known(q), default) == Launch::Activate(p),
        spec_launch(Wanted::Unknown, Start::Last, Wanted::Known(q), default) is Refuse,
        spec_launch(Wanted::Unknown, Start::Ask, Wanted::Unset, default) is Refuse,
        // `last`: recorded, gone, and a first start.
        spec_launch(Wanted::Unset, Start::Last, Wanted::Known(q), default) == Launch::Activate(q),
        spec_launch(Wanted::Unset, Start::Last, Wanted::Unknown, default) is Ask,
        spec_launch(Wanted::Unset, Start::Last, Wanted::Unset, default) == Launch::Activate(
            default,
        ),
        // `ask`, whatever was recorded.
        spec_launch(Wanted::Unset, Start::Ask, Wanted::Known(q), default) is Ask,
        spec_launch(Wanted::Unset, Start::Ask, Wanted::Unset, default) is Ask,
        // A name, and one that is no profile.
        spec_launch(Wanted::Unset, Start::Named(Wanted::Known(p)), Wanted::Known(q), default)
            == Launch::Activate(p),
        spec_launch(Wanted::Unset, Start::Named(Wanted::Unknown), Wanted::Known(q), default) is Ask,
        spec_launch(Wanted::Unset, Start::Named(Wanted::Unknown), Wanted::Unset, default) is Ask,
{
}

/// PF-2. No step makes a table in which a profile stands twice or is in two
/// phases, and the empty table is not one.
pub proof fn lemma_pf2_each_profile_in_one_phase(t: Table, p: ProfileRef)
    requires
        t.wf(),
    ensures
        spec_show(t, p).wf(),
        spec_unload(t, p).wf(),
        spec_stopped(t, p).wf(),
        (Table { active: Seq::empty(), stopping: Set::empty() }).wf(),
{
    lemma_show(t, p);
    lemma_unload(t, p);
}

/// PF-3 to PF-5. A run over three profiles, step by step: what is active,
/// the one shown last, and what is stopping.
pub proof fn lemma_pf3_a_run_in_values(a: ProfileRef, b: ProfileRef, c: ProfileRef)
    requires
        a != b,
        b != c,
        a != c,
    ensures
        ({
            let none = Set::<ProfileRef>::empty();
            let empty = Table { active: seq![], stopping: none };
            let all = Table { active: seq![a, b, c], stopping: none };
            let turned = Table { active: seq![b, c, a], stopping: none };
            let left = Table { active: seq![b, c], stopping: none.insert(a) };
            let last = Table { active: seq![c], stopping: none.insert(a).insert(b) };
            let idle = Table { active: seq![], stopping: none.insert(a).insert(b).insert(c) };
            // The three are shown one after another, and `a` again.
            &&& spec_show(empty, a) == Table { active: seq![a], stopping: none }
            &&& spec_show_step(empty, a) is Started
            &&& spec_show(spec_show(spec_show(empty, a), b), c) == all
            &&& spec_show_step(all, c) is Already
            &&& spec_show_step(all, a) is Switched
            &&& spec_show(all, a)
                == turned
            // `a` is disconnected while it is shown: `c` was shown before it.
            &&& spec_unload(turned, a) == left
            &&& spec_unload_step(turned, a) == (UnloadStep::Stop {
                next: Some(c),
                shown_changes: true,
            })
            // `a` cannot be shown, or disconnected again, while it stops.
            &&& spec_show(left, a) == left
            &&& spec_show_step(left, a) is Refused
            &&& spec_unload(left, a) == left
            &&& spec_unload_step(
                left,
                a,
            ) is Refused
            // `b` is disconnected in the background, and then `c`.
            &&& spec_unload(left, b) == last
            &&& spec_unload_step(left, b) == (UnloadStep::Stop {
                next: Some(c),
                shown_changes: false,
            })
            &&& spec_unload(last, c) == idle
            &&& spec_unload_step(last, c) == (UnloadStep::Stop {
                next: None,
                shown_changes: true,
            })
            // `a` has stopped, and can be shown again.
            &&& spec_stopped(left, a) == Table { active: seq![b, c], stopping: none }
            &&& spec_show_step(spec_stopped(left, a), a) is Started
            &&& spec_stopped(left, b) == left
        }),
{
    lemma_without_at(seq![a, b, c], a, 0);
    lemma_without_at(seq![b, c, a], a, 2);
    assert(seq![b, c].remove(0) =~= seq![c]);
    lemma_without_at(seq![c], c, 0);
}

/// PF-6. A look at another profile leaves no trace: to show `p`, active in
/// the background or not active, and then to disconnect it shows again what
/// was shown before, and the other active profiles stand as they did.
pub proof fn lemma_pf6_unloading_returns_to_the_one_shown_before(t: Table, p: ProfileRef)
    requires
        t.wf(),
        spec_shown(t) != Some(p),
        !(spec_phase(t, p) is Stopping),
    ensures
        spec_shown(spec_unload(spec_show(t, p), p)) == spec_shown(t),
        !(spec_phase(t, p) is Active) ==> spec_unload(spec_show(t, p), p).active == t.active,
{
    let before = spec_without(t.active, p);
    lemma_first_place(t.active, p);
    lemma_without(t.active, p);
    lemma_without_at(before.push(p), p, before.len() as int);
    assert(before.push(p).remove(before.len() as int) =~= before);
}

/// PF-6. No step changes in which order the other profiles were shown: of
/// two profiles that are not the step's own, the one shown later stays the
/// one shown later.
pub proof fn lemma_pf6_the_others_keep_their_order(
    t: Table,
    p: ProfileRef,
    later: ProfileRef,
    earlier: ProfileRef,
)
    requires
        t.wf(),
        later != p,
        earlier != p,
    ensures
        spec_shown_after(spec_show(t, p), later, earlier) <==> spec_shown_after(t, later, earlier),
        spec_shown_after(spec_unload(t, p), later, earlier) <==> spec_shown_after(
            t,
            later,
            earlier,
        ),
{
    lemma_the_rest_keeps_its_order(t.active, p, later, earlier);
    let rest = spec_without(t.active, p);
    let (i, j) = if spec_stands_before(rest, earlier, later) {
        choose|i: int, j: int|
            0 <= i < j < rest.len() && #[trigger] rest[i] == earlier && #[trigger] rest[j] == later
    } else {
        (0, 0)
    };
    let shown = rest.push(p);
    assert(forall|k: int| 0 <= k < rest.len() ==> #[trigger] shown[k] == rest[k]);
    assert(spec_stands_before(rest, earlier, later) ==> shown[i] == earlier && shown[j] == later);
    assert(spec_shown_after(spec_show(t, p), later, earlier) == spec_stands_before(
        spec_show(t, p).active,
        earlier,
        later,
    ));
    assert(spec_shown_after(spec_unload(t, p), later, earlier) == spec_stands_before(
        spec_unload(t, p).active,
        earlier,
        later,
    ));
}

/// PF-8. The profiles next to the one shown, in a list of four: `a` and `c`
/// are active, `b` is not and `d` is still stopping; then with `d` active as
/// well.
pub proof fn lemma_pf8_neighbours_in_values(
    a: ProfileRef,
    b: ProfileRef,
    c: ProfileRef,
    d: ProfileRef,
)
    requires
        a != b,
        a != c,
        a != d,
        b != c,
        b != d,
        c != d,
    ensures
        ({
            let list = seq![a, b, c, d];
            let none = Set::<ProfileRef>::empty();
            let on_a = Table { active: seq![c, a], stopping: none.insert(d) };
            let on_c = Table { active: seq![a, c], stopping: none.insert(d) };
            let three_a = Table { active: seq![c, d, a], stopping: none };
            let three_c = Table { active: seq![d, a, c], stopping: none };
            let three_d = Table { active: seq![a, c, d], stopping: none };
            let alone = Table { active: seq![a], stopping: none };
            let empty = Table { active: seq![], stopping: none };
            // Two active: each is the other's neighbour, both ways.
            &&& spec_neighbour(on_a, list, true) == Some(c)
            &&& spec_neighbour(on_a, list, false) == Some(c)
            &&& spec_neighbour(on_c, list, true) == Some(a)
            &&& spec_neighbour(on_c, list, false) == Some(
                a,
            )
            // Three: in the list's order and not in that of showing, and
            // round at both ends.
            &&& spec_neighbour(three_a, list, true) == Some(c)
            &&& spec_neighbour(three_a, list, false) == Some(d)
            &&& spec_neighbour(three_c, list, true) == Some(d)
            &&& spec_neighbour(three_c, list, false) == Some(a)
            &&& spec_neighbour(three_d, list, true) == Some(a)
            &&& spec_neighbour(three_d, list, false) == Some(
                c,
            )
            // A list without the one shown is walked from its ends.
            &&& spec_neighbour(three_a, seq![b, c, d], true) == Some(c)
            &&& spec_neighbour(three_a, seq![b, c, d], false) == Some(
                d,
            )
            // One that holds it twice is read from its first place.
            &&& spec_neighbour(three_a, seq![a, d, a, c], true) == Some(d)
            &&& spec_neighbour(three_a, seq![a, d, a, c], false) == Some(c)
            &&& spec_neighbour(three_a, seq![c, a, d, a], true) == Some(d)
            &&& spec_neighbour(three_a, seq![c, a, d, a], false) == Some(
                c,
            )
            // No other active profile.
            &&& spec_neighbour(alone, list, true) is None
            &&& spec_neighbour(alone, list, false) is None
            &&& spec_neighbour(on_a, seq![a, b, d], true) is None
            &&& spec_neighbour(empty, list, true) is None
        }),
{
    let list = seq![a, b, c, d];
    let none = Set::<ProfileRef>::empty();
    let on_a = Table { active: seq![c, a], stopping: none.insert(d) };
    let on_c = Table { active: seq![a, c], stopping: none.insert(d) };
    let three_a = Table { active: seq![c, d, a], stopping: none };
    let three_c = Table { active: seq![d, a, c], stopping: none };
    let three_d = Table { active: seq![a, c, d], stopping: none };
    let alone = Table { active: seq![a], stopping: none };
    lemma_neighbour_is(on_a, list, 0, true, seq![b, c, d], 1);
    lemma_neighbour_is(on_a, list, 0, false, seq![d, c, b], 1);
    lemma_neighbour_is(on_c, list, 2, true, seq![d, a, b], 1);
    lemma_neighbour_is(on_c, list, 2, false, seq![b, a, d], 1);
    lemma_neighbour_is(three_a, list, 0, true, seq![b, c, d], 1);
    lemma_neighbour_is(three_a, list, 0, false, seq![d, c, b], 0);
    lemma_neighbour_is(three_c, list, 2, true, seq![d, a, b], 0);
    lemma_neighbour_is(three_c, list, 2, false, seq![b, a, d], 1);
    lemma_neighbour_is(three_d, list, 3, true, seq![a, b, c], 0);
    lemma_neighbour_is(three_d, list, 3, false, seq![c, b, a], 0);
    lemma_neighbour_is(three_a, seq![b, c, d], 3, true, seq![b, c, d], 1);
    lemma_neighbour_is(three_a, seq![b, c, d], 3, false, seq![d, c, b], 0);
    lemma_neighbour_is(three_a, seq![a, d, a, c], 0, true, seq![d, a, c], 0);
    lemma_neighbour_is(three_a, seq![a, d, a, c], 0, false, seq![c, a, d], 0);
    lemma_neighbour_is(three_a, seq![c, a, d, a], 1, true, seq![d, a, c], 0);
    lemma_neighbour_is(three_a, seq![c, a, d, a], 1, false, seq![c, a, d], 0);
    lemma_neighbour_is(alone, list, 0, true, seq![b, c, d], 3);
    lemma_neighbour_is(alone, list, 0, false, seq![d, c, b], 3);
    lemma_neighbour_is(on_a, seq![a, b, d], 0, true, seq![b, d], 2);
}

/// PF-9. Delays within a profile: none without the setting, and with it one
/// of the 31 seconds from 0 to 30 under the default bound.
pub proof fn lemma_pf9_own_delays_in_values()
    ensures
        spec_own_delay(false, 17, 30) == 0,
        spec_own_delay(true, 17, 30) == 17,
        spec_own_delay(true, 30, 30) == 30,
        spec_own_delay(true, 31, 30) == 0,
        spec_own_delay(true, 48, 30) == 17,
        spec_own_delay(true, 17, 0) == 0,
{
    lemma_tm9_delay_is_the_seed_modulo_the_span(17, 0, 30);
    lemma_tm9_delay_is_the_seed_modulo_the_span(30, 0, 30);
    lemma_tm9_delay_is_the_seed_modulo_the_span(31, 0, 30);
    lemma_tm9_delay_is_the_seed_modulo_the_span(48, 0, 30);
    lemma_tm9_delay_is_the_seed_modulo_the_span(17, 0, 0);
}

/// PF-10. The steps of a quit: three profiles whose seeds give 5, 3 and 7
/// within 10 stop at 2, 0 and 4; a lone one stops at once.
pub proof fn lemma_pf10_quits_in_values(a: ProfileRef, b: ProfileRef, c: ProfileRef)
    ensures
        spec_quit(
            seq![
                ProfileDraw { profile: a, seed: 5 },
                ProfileDraw { profile: b, seed: 3 },
                ProfileDraw { profile: c, seed: 18 },
            ],
            10,
        ) == seq![
            ProfileStep { profile: a, at: 2 },
            ProfileStep { profile: b, at: 0 },
            ProfileStep { profile: c, at: 4 },
        ],
        spec_quit(seq![ProfileDraw { profile: a, seed: 9 }], 10) == seq![
            ProfileStep { profile: a, at: 0 },
        ],
        spec_quit(seq![], 10) == Seq::<ProfileStep>::empty(),
{
    reveal_with_fuel(spec_least_delay, 4);
    lemma_tm9_delay_is_the_seed_modulo_the_span(5, 0, 10);
    lemma_tm9_delay_is_the_seed_modulo_the_span(3, 0, 10);
    lemma_tm9_delay_is_the_seed_modulo_the_span(18, 0, 10);
    lemma_tm9_delay_is_the_seed_modulo_the_span(9, 0, 10);
    let x = ProfileDraw { profile: a, seed: 5 };
    let y = ProfileDraw { profile: b, seed: 3 };
    let z = ProfileDraw { profile: c, seed: 18 };
    assert(5int % 11 == 5 && 3int % 11 == 3 && 18int % 11 == 7 && 9int % 11 == 9);
    assert(spec_least_delay(seq![x, y, z], 10) == 3);
}

/// PF-11. Exits in values, and that it does not matter which profile comes
/// first.
pub proof fn lemma_pf11_exits_in_values(a: Seq<Exit>, b: Seq<Exit>)
    ensures
        spec_share(a, b) == spec_share(b, a),
        spec_share(seq![Exit::Isolated, Exit::Direct], seq![Exit::Proxy(1), Exit::Direct]),
        spec_share(seq![Exit::Proxy(2), Exit::Proxy(1)], seq![Exit::Proxy(1)]),
        !spec_share(seq![Exit::Proxy(1)], seq![Exit::Proxy(2)]),
        !spec_share(seq![Exit::Direct], seq![Exit::Proxy(1), Exit::Isolated]),
        !spec_share(seq![Exit::Isolated], seq![Exit::Isolated]),
        !spec_share(seq![Exit::Direct], seq![]),
{
    let two = seq![Exit::Proxy(2), Exit::Proxy(1)];
    let one = seq![Exit::Proxy(1)];
    assert(two[1] == Exit::Proxy(1) && one[0] == Exit::Proxy(1));
}

/// PF-12. Every pair of phases: `a` and `b` are active, `c` and `d` are not,
/// and `e` is still stopping.
pub proof fn lemma_pf12_moves_in_values(
    a: ProfileRef,
    b: ProfileRef,
    c: ProfileRef,
    d: ProfileRef,
    e: ProfileRef,
)
    requires
        seq![a, b, c, d, e].no_duplicates(),
    ensures
        ({
            let t = Table { active: seq![a, b], stopping: Set::empty().insert(e) };
            &&& spec_move(t, a, b) == (MoveStep::Go { stop: true, start: true })
            &&& spec_move(t, a, c) == (MoveStep::Go { stop: true, start: false })
            &&& spec_move(t, c, a) == (MoveStep::Go { stop: false, start: true })
            &&& spec_move(t, c, d) == (MoveStep::Go { stop: false, start: false })
            &&& spec_move(t, a, e) is Refused
            &&& spec_move(t, e, a) is Refused
            &&& spec_move(t, c, e) is Refused
            &&& spec_move(t, e, c) is Refused
            &&& spec_move(t, a, a) is Refused
            &&& spec_move(t, c, c) is Refused
        }),
{
}

/// PF-13. Which names are valid, and which a new profile never gets.
pub proof fn lemma_pf13_valid_names_in_values()
    ensures
        spec_valid_name(seq![b'a']),
        spec_valid_name(seq![b'7', b'_', b'-']),
        spec_valid_name(Seq::new(32, |k: int| b'z')),
        !spec_valid_name(Seq::new(33, |k: int| b'z')),
        !spec_valid_name(Seq::<u8>::empty()),
        !spec_valid_name(seq![b'-', b'a']),
        !spec_valid_name(seq![b'_', b'a']),
        !spec_valid_name(seq![b'a', b'B']),
        !spec_valid_name(seq![b'a', b'.', b'b']),
        !spec_valid_name(seq![b'a', b'/', b'b']),
        spec_reserved(seq![b'l', b'a', b's', b't']),
        spec_reserved(seq![b'a', b's', b'k']),
        spec_reserved(seq![b'd', b'e', b'f', b'a', b'u', b'l', b't']),
        spec_reserved(seq![b'p', b'r', b'i', b'v', b'a', b't', b'e']),
        spec_reserved(seq![b'n', b'u', b'l']),
        spec_reserved(seq![b'c', b'o', b'm', b'1']),
        spec_reserved(seq![b'l', b'p', b't', b'9']),
        !spec_reserved(seq![b'c', b'o', b'm']),
        !spec_reserved(seq![b'c', b'o', b'm', b'0']),
        !spec_reserved(seq![b'w', b'o', b'r', b'k']),
        !spec_reserved(seq![b'l', b'a', b's', b't', b'-', b'2']),
{
}

/// PF-13. The names tried for `work`: the first, the second, and the last
/// with one, two and three digits.
pub proof fn lemma_pf13_names_tried_in_values()
    ensures
        ({
            let work = seq![b'w', b'o', b'r', b'k'];
            &&& spec_candidate(work, 1) == work
            &&& spec_candidate(work, 2) == seq![b'w', b'o', b'r', b'k', b'-', b'2']
            &&& spec_candidate(work, 9) == seq![b'w', b'o', b'r', b'k', b'-', b'9']
            &&& spec_candidate(work, 10) == seq![b'w', b'o', b'r', b'k', b'-', b'1', b'0']
            &&& spec_candidate(work, 99) == seq![b'w', b'o', b'r', b'k', b'-', b'9', b'9']
            &&& spec_candidate(work, 100) == seq![b'w', b'o', b'r', b'k', b'-', b'1', b'0', b'0']
            &&& spec_candidate(work, 999) == seq![b'w', b'o', b'r', b'k', b'-', b'9', b'9', b'9']
        }),
{
}

/// PF-13. The first name that is free, for a label `Work` and for one that
/// gives a reserved name, by what is taken.
pub proof fn lemma_pf13_the_first_free_name_in_values(work: Vec<u8>, second: Vec<u8>)
    requires
        work@ == seq![b'w', b'o', b'r', b'k'],
        second@ == seq![b'w', b'o', b'r', b'k', b'-', b'2'],
    ensures
        ({
            let label = seq!['W', 'o', 'r', 'k'];
            &&& spec_profile_name(label, seq![]) == Some(seq![b'w', b'o', b'r', b'k'])
            &&& spec_profile_name(label, seq![second]) == Some(seq![b'w', b'o', b'r', b'k'])
            &&& spec_profile_name(label, seq![work]) == Some(
                seq![b'w', b'o', b'r', b'k', b'-', b'2'],
            )
            &&& spec_profile_name(label, seq![second, work]) == Some(
                seq![b'w', b'o', b'r', b'k', b'-', b'3'],
            )
            &&& spec_profile_name(seq!['L', 'a', 's', 't'], seq![]) == Some(
                seq![b'l', b'a', b's', b't', b'-', b'2'],
            )
            &&& spec_profile_name(seq!['A', 'U', 'X'], seq![]) == Some(
                seq![b'a', b'u', b'x', b'-', b'2'],
            )
        }),
{
    broadcast use lemma_dashed_push;

    let label = seq!['W', 'o', 'r', 'k'];
    assert(label =~= Seq::empty().push('W').push('o').push('r').push('k'));
    lemma_stem_is(label, 0, 4, 4);
    assert(spec_stem(label) =~= work@);
    lemma_first_free_is(work@, seq![], 1, 1);
    lemma_first_free_is(work@, seq![second], 1, 1);
    assert(spec_candidate(work@, 2) =~= second@);
    let third = seq![b'w', b'o', b'r', b'k', b'-', b'3'];
    assert(spec_candidate(work@, 3) =~= third);
    assert(third[5] != second@[5]);
    assert(seq![work][0] == work);
    lemma_first_free_is(work@, seq![work], 1, 2);
    assert(seq![second, work][0] == second && seq![second, work][1] == work);
    lemma_first_free_is(work@, seq![second, work], 1, 3);
    let last = seq!['L', 'a', 's', 't'];
    assert(last =~= Seq::empty().push('L').push('a').push('s').push('t'));
    lemma_stem_is(last, 0, 4, 4);
    assert(spec_candidate(spec_stem(last), 2) =~= seq![b'l', b'a', b's', b't', b'-', b'2']);
    lemma_first_free_is(spec_stem(last), seq![], 1, 2);
    let aux = seq!['A', 'U', 'X'];
    assert(aux =~= Seq::empty().push('A').push('U').push('X'));
    lemma_stem_is(aux, 0, 3, 3);
    assert(spec_candidate(spec_stem(aux), 2) =~= seq![b'a', b'u', b'x', b'-', b'2']);
    lemma_first_free_is(spec_stem(aux), seq![], 1, 2);
}

/// PF-14. Stems in values: `Work`, `My Team!`, ` __Op & C-D_2 `, `Büro
/// 7`, two labels that give nothing, and one that is cut behind a `-`.
pub proof fn lemma_pf14_stems_in_values()
    ensures
        spec_stem(seq!['W', 'o', 'r', 'k']) == seq![b'w', b'o', b'r', b'k'],
        spec_stem(seq!['M', 'y', ' ', 'T', 'e', 'a', 'm', '!']) == seq![
            b'm',
            b'y',
            b'-',
            b't',
            b'e',
            b'a',
            b'm',
        ],
        spec_stem(seq![' ', '_', '_', 'O', 'p', ' ', '&', ' ', 'C', '-', 'D', '_', '2', ' '])
            == seq![b'o', b'p', b'-', b'c', b'-', b'd', b'_', b'2'],
        spec_stem(seq!['B', '\u{fc}', 'r', 'o', ' ', '7']) == seq![
            b'b',
            b'-',
            b'r',
            b'o',
            b'-',
            b'7',
        ],
        spec_stem(seq![]) == seq![b'p', b'r', b'o', b'f', b'i', b'l', b'e'],
        spec_stem(seq!['-', '_', '\u{5bb6}', ' ']) == seq![
            b'p',
            b'r',
            b'o',
            b'f',
            b'i',
            b'l',
            b'e',
        ],
        spec_stem(Seq::new(27, |k: int| 'A') + seq![' ', 'b', 'c']) == Seq::new(27, |k: int| b'a'),
{
    broadcast use lemma_dashed_push;

    let work = seq!['W', 'o', 'r', 'k'];
    assert(work =~= Seq::empty().push('W').push('o').push('r').push('k'));
    let team = seq!['M', 'y', ' ', 'T', 'e', 'a', 'm', '!'];
    let my = Seq::empty().push('M').push('y').push(' ');
    assert(team =~= my.push('T').push('e').push('a').push('m').push('!'));
    lemma_stem_is(team, 0, 8, 7);
    let op = seq![' ', '_', '_', 'O', 'p', ' ', '&', ' ', 'C', '-', 'D', '_', '2', ' '];
    let and = Seq::empty().push(' ').push('_').push('_').push('O').push('p').push(' ').push('&');
    assert(op =~= and.push(' ').push('C').push('-').push('D').push('_').push('2').push(' '));
    lemma_stem_is(op, 3, 12, 11);
    let buro = seq!['B', '\u{fc}', 'r', 'o', ' ', '7'];
    assert(buro =~= Seq::empty().push('B').push('\u{fc}').push('r').push('o').push(' ').push('7'));
    let dashes = seq!['-', '_', '\u{5bb6}', ' '];
    assert(dashes =~= Seq::empty().push('-').push('_').push('\u{5bb6}').push(' '));
    lemma_stem_is(dashes, 3, 3, 3);
    let long = Seq::new(27, |k: int| 'A');
    let more = long + seq![' ', 'b', 'c'];
    lemma_dashed_kept(long);
    assert(more =~= long.push(' ').push('b').push('c'));
    lemma_stem_is(more, 0, 28, 27);
}

/// PF-14. A label of small ASCII letters and digits alone is its own stem,
/// up to its 28th character.
pub proof fn lemma_pf14_letters_and_digits_stay(label: Seq<char>)
    requires
        label.len() > 0,
        forall|k: int|
            0 <= k < label.len() ==> 'a' <= #[trigger] label[k] <= 'z' || '0' <= label[k] <= '9',
    ensures
        spec_stem(label).len() == (if label.len() < 28 {
            label.len()
        } else {
            28
        }),
        forall|k: int|
            0 <= k < spec_stem(label).len() ==> #[trigger] spec_stem(label)[k] as int
                == label[k] as int,
{
    lemma_dashed_kept(label);
}

/// PF-17. The same label moves nothing: a profile that got its name from this
/// label, when it was made or by a rename, keeps it whenever it is called so
/// again, whatever is taken by then.
pub proof fn lemma_pf17_the_same_label_moves_nothing(
    present: Seq<u8>,
    label: Seq<char>,
    taken: Seq<Vec<u8>>,
    later: Seq<Vec<u8>>,
    name: Seq<u8>,
)
    requires
        spec_profile_name(label, taken) == Some(name) || spec_renamed_name(present, label, taken)
            == Some(name),
    ensures
        spec_renamed_name(name, label, later) == Some(name),
{
    lemma_the_first_free_is_tried(spec_stem(label), taken, 1);
}

/// PF-17. Renames in values: of `work`, of `work-3`, of a `con` from before
/// it was reserved, and of `default`.
pub proof fn lemma_pf17_renames_in_values(
    work: Vec<u8>,
    third: Vec<u8>,
    ops: Vec<u8>,
    con: Vec<u8>,
    default: Vec<u8>,
)
    requires
        work@ == seq![b'w', b'o', b'r', b'k'],
        third@ == seq![b'w', b'o', b'r', b'k', b'-', b'3'],
        ops@ == seq![b'o', b'p', b's'],
        con@ == seq![b'c', b'o', b'n'],
        default@ == seq![b'd', b'e', b'f', b'a', b'u', b'l', b't'],
    ensures
// Capitals and a character no name holds.

        spec_renamed_name(work@, seq!['W', 'O', 'R', 'K'], seq![work]) == Some(work@),
        spec_renamed_name(work@, seq!['W', 'o', 'r', 'k', '!'], seq![work]) == Some(work@),
        // Another name, free and taken by another profile.
        spec_renamed_name(work@, seq!['O', 'p', 's'], seq![work]) == Some(ops@),
        spec_renamed_name(work@, seq!['O', 'p', 's'], seq![ops, work]) == Some(
            seq![b'o', b'p', b's', b'-', b'2'],
        ),
        // `work-3` stays `work-3` when it is called "Work" again, though
        // `work` and `work-2` are free, and also when `work` is another's.
        spec_renamed_name(third@, seq!['W', 'o', 'r', 'k'], seq![third]) == Some(third@),
        spec_renamed_name(third@, seq!['W', 'o', 'r', 'k'], seq![work, third]) == Some(third@),
        // `work` called "Work 3" is another name, and the number is no more
        // than a part of the label then.
        spec_renamed_name(work@, seq!['W', 'o', 'r', 'k', ' ', '3'], seq![work]) == Some(third@),
        // A reserved name is kept by the label that gives it and no other, and
        // got by none.
        spec_renamed_name(con@, seq!['C', 'o', 'n'], seq![con]) == Some(con@),
        spec_renamed_name(con@, seq!['O', 'p', 's'], seq![con]) == Some(ops@),
        spec_renamed_name(work@, seq!['C', 'o', 'n'], seq![work]) == Some(
            seq![b'c', b'o', b'n', b'-', b'2'],
        ),
        // `default` stays, whatever it is called.
        spec_renamed_name(default@, seq!['O', 'p', 's'], seq![default]) == Some(default@),
        spec_renamed_name(default@, seq![], seq![]) == Some(default@),
{
    broadcast use lemma_dashed_push;

    let capitals = seq!['W', 'O', 'R', 'K'];
    assert(capitals =~= Seq::empty().push('W').push('O').push('R').push('K'));
    let mark = seq!['W', 'o', 'r', 'k', '!'];
    assert(mark =~= Seq::empty().push('W').push('o').push('r').push('k').push('!'));
    lemma_stem_is(mark, 0, 5, 4);
    let other = seq!['O', 'p', 's'];
    assert(other =~= Seq::empty().push('O').push('p').push('s'));
    lemma_first_free_is(ops@, seq![ops, work], 1, 2);
    let label = seq!['W', 'o', 'r', 'k'];
    assert(label =~= Seq::empty().push('W').push('o').push('r').push('k'));
    assert(spec_candidate(work@, 3) =~= third@);
    let number = seq!['W', 'o', 'r', 'k', ' ', '3'];
    assert(number =~= Seq::empty().push('W').push('o').push('r').push('k').push(' ').push('3'));
    let device = seq!['C', 'o', 'n'];
    assert(device =~= Seq::empty().push('C').push('o').push('n'));
    lemma_first_free_is(con@, seq![work], 1, 2);
}

/// PF-18. What a rename of an active profile leaves behind, with nothing else
/// done meanwhile. The one shown is disconnected, reported stopped and shown
/// again: the table is as it was. One in the background is shown again and
/// after it the one shown before: that one is shown, the renamed one is
/// active, and what else is active or stopping is as it was.
pub proof fn lemma_pf18_a_rename_brings_the_profile_back(t: Table, p: ProfileRef)
    requires
        t.wf(),
        t.active.contains(p),
    ensures
        ({
            let again = spec_show(spec_stopped(spec_unload(t, p), p), p);
            &&& spec_shown(t) == Some(p) ==> again == t
            &&& spec_shown(t) matches Some(shown) ==> (shown != p ==> {
                let back = spec_show(again, shown);
                &&& spec_shown(back) == Some(shown)
                &&& spec_phase(back, p) is Active
                &&& forall|q: ProfileRef| #[trigger] spec_phase(back, q) == spec_phase(t, q)
            })
        }),
{
    let gone = spec_unload(t, p);
    let rested = spec_stopped(gone, p);
    let again = spec_show(rested, p);
    lemma_without(t.active, p);
    lemma_first_place(t.active, p);
    lemma_show(rested, p);
    let shown = t.active.last();
    if shown != p {
        lemma_show(again, shown);
    }
}

} // verus!
