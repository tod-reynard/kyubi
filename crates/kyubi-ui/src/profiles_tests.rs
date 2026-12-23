// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::profiles` (component 92 of
//! verification.md; D77), kept in the shell that calls it because the
//! verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by neither Verus role and without reading the specification
//! functions, from D134, D240, D241, D242 and configuration.md's "How a
//! window picks its profile". The table of profiles is compared with a
//! plain list of showings, a name with one made by hand, and the small
//! domains are walked whole. Cases the design does not settle are not
//! asked about, and the test that skips one says so. Tested here,
//! verified in `kyubi-core`.

use std::collections::BTreeSet;

use kyubi_core::layout::ProfileRef;
use kyubi_core::profiles::{
    Exit, Launch, MoveStep, Phase, ProfileDraw, Profiles, ShowStep, Start, UnloadStep, Wanted,
    hide_while_switching, launch_profile, own_delay, profile_name, quit_schedule, share_an_exit,
};
use proptest::prelude::*;

/// How many profiles the random runs have.
const PROFILES: u32 = 4;

/// The longest a quit may take, in the milliseconds the shell waits.
const QUIT_MILLIS: u32 = 10_000;

// Launch.

/// A name as the command line, the setting or the record gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Name {
    Unset,
    Unknown,
    Known(u32),
}

impl Name {
    fn wanted(self) -> Wanted {
        match self {
            Self::Unset => Wanted::Unset,
            Self::Unknown => Wanted::Unknown,
            Self::Known(p) => Wanted::Known(ProfileRef::new(p)),
        }
    }
}

/// `application.start_profile`.
#[derive(Clone, Copy, Debug)]
enum Setting {
    Last,
    Ask,
    Named(Name),
}

/// What a launch does, in a form that can be printed.
#[derive(Debug, PartialEq, Eq)]
enum Launched {
    Activates(u32),
    Asks,
    Refuses,
}

/// The numbered list of configuration.md.
fn listed_launch(flag: Name, setting: Setting, last: Name, default: u32) -> Launched {
    // 1. The command line.
    match flag {
        Name::Known(p) => return Launched::Activates(p),
        Name::Unknown => return Launched::Refuses,
        Name::Unset => {}
    }
    // 2. The setting.
    let name = match setting {
        Setting::Ask => return Launched::Asks,
        Setting::Named(name) => name,
        // 3. The profile last shown, and `default` with no record of one.
        Setting::Last if last == Name::Unset => Name::Known(default),
        Setting::Last => last,
    };
    match name {
        Name::Known(p) => Launched::Activates(p),
        Name::Unset | Name::Unknown => Launched::Asks,
    }
}

/// Every launch of three profiles. A setting that is a name and yet unset
/// is not in the design, so it is not asked about.
#[test]
fn a_launch_follows_the_numbered_list() {
    let known = (0..3).map(Name::Known);
    let given: Vec<Name> = known.chain([Name::Unknown]).collect();
    let names: Vec<Name> = given.iter().copied().chain([Name::Unset]).collect();
    let settings: Vec<Setting> = given
        .iter()
        .map(|name| Setting::Named(*name))
        .chain([Setting::Last, Setting::Ask])
        .collect();
    for flag in &names {
        for setting in &settings {
            for last in &names {
                for default in 0..3 {
                    let start = match setting {
                        Setting::Last => Start::Last,
                        Setting::Ask => Start::Ask,
                        Setting::Named(name) => Start::Named(name.wanted()),
                    };
                    let default_ref = ProfileRef::new(default);
                    let launched =
                        match launch_profile(flag.wanted(), start, last.wanted(), default_ref) {
                            Launch::Activate(p) => Launched::Activates(p.raw()),
                            Launch::Ask => Launched::Asks,
                            Launch::Refuse => Launched::Refuses,
                        };
                    assert_eq!(
                        launched,
                        listed_launch(*flag, *setting, *last, default),
                        "--profile {flag:?}, {setting:?}, last {last:?}, default {default}"
                    );
                }
            }
        }
    }
}

// The table of profiles.

/// The test's own table: every showing of a profile since it was last
/// started, oldest first, and the profiles that are stopping. The shown
/// profile is the last showing's.
#[derive(Debug, Default)]
struct History {
    showings: Vec<u32>,
    stopping: BTreeSet<u32>,
}

impl History {
    fn shown(&self) -> Option<u32> {
        self.showings.last().copied()
    }

    /// The active profiles, the one shown latest first.
    fn active(&self) -> Vec<u32> {
        let mut active = Vec::new();
        for p in self.showings.iter().rev() {
            if !active.contains(p) {
                active.push(*p);
            }
        }
        active
    }

    fn phase(&self, p: u32) -> &'static str {
        if self.stopping.contains(&p) {
            "stopping"
        } else if self.showings.contains(&p) {
            "active"
        } else {
            "inactive"
        }
    }

    fn show(&mut self, p: u32) -> &'static str {
        let step = match self.phase(p) {
            "stopping" => return "refused",
            "inactive" => "started",
            _ if self.shown() == Some(p) => "already",
            _ => "switched",
        };
        self.showings.push(p);
        step
    }

    /// Whether `p` stops.
    fn unload(&mut self, p: u32) -> bool {
        let stops = self.phase(p) == "active";
        if stops {
            self.showings.retain(|shown| *shown != p);
            self.stopping.insert(p);
        }
        stops
    }

    /// Whether the account is stopped first and started after, or `None`
    /// for a move that is refused.
    fn move_account(&self, from: u32, to: u32) -> Option<(bool, bool)> {
        let stopping = self.stopping.contains(&from) || self.stopping.contains(&to);
        (!stopping).then(|| (self.phase(from) == "active", self.phase(to) == "active"))
    }

    /// The first other active profile met on a walk over `order` from the
    /// shown one, round at the end.
    fn neighbour(&self, order: &[u32], forward: bool) -> Option<u32> {
        let shown = self.shown()?;
        let mut walk = order.to_vec();
        if !forward {
            walk.reverse();
        }
        let at = walk.iter().position(|p| *p == shown)?;
        walk.rotate_left(at);
        let mut others = walk.into_iter().skip(1);
        others.find(|p| self.phase(*p) == "active")
    }
}

/// Everything the table answers without changing, against the history.
fn check(table: &Profiles, history: &History, order: &[u32]) -> Result<(), TestCaseError> {
    let active: Vec<u32> = table.active().into_iter().map(ProfileRef::raw).collect();
    prop_assert_eq!(active, history.active(), "active, {:?}", history);
    let shown = table.shown().map(ProfileRef::raw);
    prop_assert_eq!(shown, history.shown(), "shown, {:?}", history);
    for p in 0..PROFILES {
        let phase = match table.phase(ProfileRef::new(p)) {
            Phase::Inactive => "inactive",
            Phase::Active => "active",
            Phase::Stopping => "stopping",
        };
        prop_assert_eq!(phase, history.phase(p), "phase of {}, {:?}", p, history);
        // A move to the profile the account is in already is not in D242.
        for to in (0..PROFILES).filter(|to| *to != p) {
            let step = match table.move_account(ProfileRef::new(p), ProfileRef::new(to)) {
                MoveStep::Refused => None,
                MoveStep::Go { stop, start } => Some((stop, start)),
            };
            let expected = history.move_account(p, to);
            prop_assert_eq!(step, expected, "move {} to {}, {:?}", p, to, history);
        }
    }
    let refs: Vec<ProfileRef> = order.iter().map(|p| ProfileRef::new(*p)).collect();
    // Where a walk starts in a list without the shown profile is not in the
    // design.
    if history.shown().is_none_or(|shown| order.contains(&shown)) {
        for forward in [true, false] {
            let next = table.neighbour(&refs, forward).map(ProfileRef::raw);
            let expected = history.neighbour(order, forward);
            prop_assert_eq!(
                next,
                expected,
                "neighbour in {:?}, forward {}, {:?}",
                order,
                forward,
                history
            );
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Show(u32),
    Unload(u32),
    Stopped(u32),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0..PROFILES).prop_map(Step::Show),
        2 => (0..PROFILES).prop_map(Step::Unload),
        2 => (0..PROFILES).prop_map(Step::Stopped),
    ]
}

/// Some of the profiles, each once, in any order.
fn order() -> impl Strategy<Value = Vec<u32>> {
    let all: Vec<u32> = (0..PROFILES).collect();
    prop::sample::subsequence(all, 0..=PROFILES as usize).prop_shuffle()
}

#[test]
fn disconnecting_goes_back_through_the_profiles_shown() {
    let [home, work, club] = [0, 1, 2].map(ProfileRef::new);
    let mut table = Profiles::new();
    assert!(table.shown().is_none(), "nothing is active at first");
    assert!(matches!(table.show(home), ShowStep::Started));
    assert!(matches!(table.show(work), ShowStep::Started));
    assert!(matches!(table.show(club), ShowStep::Started));
    assert!(matches!(table.show(home), ShowStep::Switched));
    assert!(matches!(table.show(home), ShowStep::Already));
    // `home` goes, and `club` was shown just before it.
    let step = table.unload(home);
    assert!(
        matches!(step, UnloadStep::Stop { next: Some(p), shown_changes: true } if p.raw() == 2)
    );
    assert!(matches!(table.show(home), ShowStep::Refused));
    // `work` goes in the background.
    let step = table.unload(work);
    assert!(matches!(
        step,
        UnloadStep::Stop {
            shown_changes: false,
            ..
        }
    ));
    assert_eq!(table.shown().map(ProfileRef::raw), Some(2));
    // The last one leaves none.
    let step = table.unload(club);
    assert!(matches!(
        step,
        UnloadStep::Stop {
            next: None,
            shown_changes: true
        }
    ));
    assert!(table.shown().is_none(), "nothing is active again");
    table.stopped(home);
    assert!(matches!(table.show(home), ShowStep::Started));
}

proptest! {
    /// Any run of steps. Two answers are not checked, since the design
    /// does not give them: `next` where a profile in the background is
    /// disconnected, and what `stopped` returns.
    #[test]
    fn the_table_is_the_history_of_showings(
        steps in prop::collection::vec((step(), order()), 1..40),
    ) {
        let mut table = Profiles::new();
        let mut history = History::default();
        check(&table, &history, &[0, 1, 2, 3])?;
        for (step, order) in steps {
            match step {
                Step::Show(p) => {
                    let said = match table.show(ProfileRef::new(p)) {
                        ShowStep::Already => "already",
                        ShowStep::Switched => "switched",
                        ShowStep::Started => "started",
                        ShowStep::Refused => "refused",
                    };
                    prop_assert_eq!(said, history.show(p), "{:?}", step);
                }
                Step::Unload(p) => {
                    let before = history.shown();
                    let stops = history.unload(p);
                    match table.unload(ProfileRef::new(p)) {
                        UnloadStep::Refused => prop_assert!(!stops, "{:?} refused", step),
                        UnloadStep::Stop { next, shown_changes } => {
                            prop_assert!(stops, "{:?} not refused", step);
                            prop_assert_eq!(shown_changes, before == Some(p), "{:?}", step);
                            if shown_changes {
                                let next = next.map(ProfileRef::raw);
                                prop_assert_eq!(next, history.shown(), "{:?}", step);
                            }
                        }
                    }
                }
                // Only a stopping profile is changed: an active one runs
                // until the user disconnects it (D134), and an inactive
                // one starts only when the user activates it.
                Step::Stopped(p) => {
                    table.stopped(ProfileRef::new(p));
                    history.stopping.remove(&p);
                }
            }
            check(&table, &history, &order)?;
        }
    }
}

// Delays.

/// Seeds that look random and are the same in every run (`SplitMix64`).
fn seeds() -> impl Iterator<Item = u64> {
    (1_u64..).map(|n| {
        let mut z = n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    })
}

#[test]
fn an_accounts_own_delay_differs_from_seed_to_seed() {
    for max_secs in [1, 2, 30, 60, 3600] {
        let delays: BTreeSet<u32> = seeds()
            .take(256)
            .map(|seed| own_delay(true, seed, max_secs))
            .collect();
        assert!(delays.len() > 1, "always {delays:?} of {max_secs} s");
    }
}

/// When each of the profiles `0..seeds.len()` stops, by its number, once
/// it is checked that each has one step.
fn quit(seeds: &[u64]) -> Vec<u32> {
    let numbers = 0..u32::try_from(seeds.len()).expect("a short list");
    let draws: Vec<ProfileDraw> = numbers
        .clone()
        .zip(seeds)
        .map(|(p, seed)| ProfileDraw {
            profile: ProfileRef::new(p),
            seed: *seed,
        })
        .collect();
    let mut steps: Vec<(u32, u32)> = quit_schedule(&draws)
        .iter()
        .map(|step| (step.profile.raw(), step.at))
        .collect();
    steps.sort_unstable();
    let stopped: Vec<u32> = steps.iter().map(|(p, _)| *p).collect();
    assert_eq!(stopped, numbers.collect::<Vec<_>>(), "one step for each");
    steps.into_iter().map(|(_, at)| at).collect()
}

/// The order and the gaps are random (D134): three profiles stop in every
/// order there is, and the last does not always stop at one moment.
#[test]
fn a_quit_stops_profiles_in_every_order() {
    let mut orders = BTreeSet::new();
    let mut ends = BTreeSet::new();
    let seeds: Vec<u64> = seeds().take(3 * 512).collect();
    for draw in seeds.as_chunks::<3>().0 {
        let at = quit(draw);
        ends.insert(at.iter().max().copied());
        // Two that stop at the same moment have no order.
        if at[0] != at[1] && at[1] != at[2] && at[0] != at[2] {
            let mut order = [0, 1, 2];
            order.sort_by_key(|p| at[*p]);
            orders.insert(order);
        }
    }
    assert_eq!(orders.len(), 6, "{orders:?}");
    assert!(ends.len() > 1, "always {ends:?}");
}

proptest! {
    #[test]
    fn an_accounts_own_delay_is_bounded(
        seed in any::<u64>(),
        max_secs in prop_oneof![0..=60_u32, any::<u32>()],
    ) {
        prop_assert_eq!(own_delay(false, seed, max_secs), 0);
        prop_assert!(own_delay(true, seed, max_secs) <= max_secs);
    }

    /// Seeds from a small range too, so that some are the same.
    #[test]
    fn a_quit_starts_at_once_and_ends_in_time(
        seeds in prop::collection::vec(prop_oneof![0..3_u64, any::<u64>()], 0..24),
    ) {
        let at = quit(&seeds);
        prop_assert!(at.iter().all(|at| *at <= QUIT_MILLIS), "{:?}", at);
        // A lone profile is the one that stops at once.
        prop_assert!(at.is_empty() || at.contains(&0), "{:?}", at);
    }
}

// Exits.

/// Every pair of lists of up to two exits, over two proxies.
#[test]
fn profiles_share_an_exit_when_an_account_of_each_uses_it() {
    /// The exit's name where it can be shared.
    type Shared = Option<&'static str>;
    let exits: [Shared; 4] = [Some("direct"), Some("proxy 0"), Some("proxy 1"), None];
    let mut lists: Vec<Vec<Shared>> = vec![Vec::new()];
    for first in exits {
        lists.push(vec![first]);
        lists.extend(exits.map(|second| vec![first, second]));
    }
    let made = |list: &[Shared]| -> Vec<Exit> {
        list.iter()
            .map(|exit| match exit {
                Some("direct") => Exit::Direct,
                Some("proxy 0") => Exit::Proxy(0),
                Some(_) => Exit::Proxy(1),
                None => Exit::Isolated,
            })
            .collect()
    };
    for a in &lists {
        for b in &lists {
            let shared = a.iter().flatten().any(|exit| b.contains(&Some(*exit)));
            assert_eq!(share_an_exit(&made(a), &made(b)), shared, "{a:?} and {b:?}");
        }
    }
}

// Names.

/// The names no new profile gets.
const RESERVED: [&str; 26] = [
    "last", "ask", "default", "private", "con", "prn", "aux", "nul", "com1", "com2", "com3",
    "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6",
    "lpt7", "lpt8", "lpt9",
];

/// Whether `name` matches `[a-z0-9][a-z0-9_-]{0,31}`.
fn is_a_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    name.len() <= 32
        && name.starts_with(plain)
        && name.chars().all(|c| plain(c) || c == '_' || c == '-')
}

/// The name a label gives before what is taken is looked at.
fn stem(label: &str) -> String {
    let mut stem = String::new();
    for c in label.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            stem.push(c.to_ascii_lowercase());
        } else if !stem.ends_with('-') {
            stem.push('-');
        }
    }
    let ends = ['-', '_'];
    let trimmed = stem.trim_matches(ends);
    let cut: String = trimmed.chars().take(28).collect();
    match cut.trim_end_matches(ends) {
        "" => "profile".to_owned(),
        left => left.to_owned(),
    }
}

/// The stem, then the stem with each number from 2 to 999.
fn candidates(label: &str) -> Vec<String> {
    let stem = stem(label);
    let numbered = (2..=999).map(|n| format!("{stem}-{n}"));
    std::iter::once(stem.clone()).chain(numbered).collect()
}

fn named(label: &str, taken: &[String]) -> Option<String> {
    let label: Vec<char> = label.chars().collect();
    let taken: Vec<Vec<u8>> = taken.iter().map(|name| name.clone().into_bytes()).collect();
    profile_name(&label, &taken).map(|name| String::from_utf8(name).expect("a name is text"))
}

#[test]
fn labels_give_the_names_a_person_expects() {
    let a27 = "a".repeat(27);
    let a28 = "a".repeat(28);
    for (label, name) in [
        ("Work", "work"),
        ("Dr. Who & Co.", "dr-who-co"),
        ("a -- b", "a-b"),
        ("a_-_b", "a_-_b"),
        ("  __Club 7__  ", "club-7"),
        ("Café", "caf"),
        // Neither the Kelvin sign nor an Arabic digit is ASCII.
        ("x\u{212A}\u{0663}y", "x-y"),
        ("日本", "profile"),
        ("", "profile"),
        ("-_-", "profile"),
        ("Last", "last-2"),
        ("ask", "ask-2"),
        ("default", "default-2"),
        ("Private!", "private-2"),
        ("CON", "con-2"),
        ("lpt9", "lpt9-2"),
        ("com0", "com0"),
        ("com10", "com10"),
        (&"a".repeat(40), &a28),
        // The cut falls just after a hyphen, which goes too.
        (&format!("{a27} b"), &a27),
    ] {
        assert_eq!(named(label, &[]).as_deref(), Some(name), "{label:?}");
    }
}

#[test]
fn a_reserved_name_is_never_given() {
    for word in RESERVED {
        assert_eq!(named(word, &[]), Some(format!("{word}-2")));
        let second = [format!("{word}-2")];
        assert_eq!(named(word, &second), Some(format!("{word}-3")));
    }
}

#[test]
fn names_run_out_after_999() {
    for label in ["Work", "last", "", &"z".repeat(40)] {
        let mut taken = candidates(label);
        assert_eq!(named(label, &taken), None, "{label:?}");
        let last = taken.pop();
        assert_eq!(named(label, &taken), last, "{label:?}");
        // The first gap is used, whatever the order of what is taken.
        let gap = taken.remove(499);
        taken.reverse();
        assert_eq!(named(label, &taken), Some(gap), "{label:?}");
    }
}

/// Labels of kept and other characters, and labels close to a reserved
/// name.
fn label() -> impl Strategy<Value = String> {
    let letters = vec![
        'a', 'Z', 'm', '0', '9', '_', '-', ' ', '.', '/', '\0', 'é', '\u{212A}', '日', '🦊',
    ];
    let any_label = prop::collection::vec(prop::sample::select(letters), 0..45)
        .prop_map(|letters| letters.into_iter().collect());
    let reserved = (
        prop::sample::select(RESERVED.to_vec()),
        "[ _.-]{0,2}",
        any::<bool>(),
    );
    let near = reserved.prop_map(|(word, ends, upper)| {
        let word = if upper {
            word.to_uppercase()
        } else {
            word.to_owned()
        };
        format!("{ends}{word}{ends}")
    });
    prop_oneof![3 => any_label, 1 => near]
}

proptest! {
    #[test]
    fn a_name_is_the_first_free_one(
        label in label(),
        // Which candidates are taken, mostly from the front.
        taken in prop::collection::vec(prop_oneof![4 => 0..6_usize, 1 => 0..999_usize], 0..10),
        others in prop::collection::vec("[a-z0-9][a-z0-9_-]{0,5}", 0..4),
    ) {
        let candidates = candidates(&label);
        let taken: Vec<String> = taken
            .iter()
            .map(|at| candidates[*at].clone())
            .chain(others)
            .collect();
        let name = named(&label, &taken);
        if let Some(name) = &name {
            prop_assert!(is_a_name(name), "{:?}", name);
            prop_assert!(!taken.contains(name), "{:?} is taken", name);
            prop_assert!(!RESERVED.contains(&name.as_str()), "{:?} is reserved", name);
        }
        let free = candidates
            .into_iter()
            .find(|name| !taken.contains(name) && !RESERVED.contains(&name.as_str()));
        prop_assert_eq!(name, free);
    }
}

// Capture.

#[test]
fn a_switch_is_hidden_when_either_profile_is_excluded() {
    for (leaving, entering, hidden) in [
        (false, false, false),
        (false, true, true),
        (true, false, true),
        (true, true, true),
    ] {
        assert_eq!(
            hide_while_switching(leaving, entering),
            hidden,
            "leaving {leaving}, entering {entering}"
        );
    }
}
