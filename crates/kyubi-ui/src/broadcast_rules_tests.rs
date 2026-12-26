// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::broadcast` (component 49 of
//! verification.md; D77), kept in the shell that calls it because the
//! verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by neither Verus role, and without reading the module, its
//! specification or the views that call it: from D132, D230 and D231, Q402
//! to Q410, [the plan](../../../docs/plans/multi-room-send.md) and the
//! comments of the public types. The models are plain lists and sets, and
//! the flags are read with the standard library. Where the design is silent
//! the tests accept any answer, and say so. Two fragments of verification.md
//! on the blanks after a flag were seen by accident; what they say is one of
//! the points left open here. Tested here, verified in `kyubi-core`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use kyubi_core::broadcast::{
    Barred, Checks, ConfirmAccounts, Flags, Heard, Listed, Next, PanelAt, Plan, Planned, Question,
    Refusal, Relations, Run, Selection, Share, Target, TargetFacts, barred, plan, read_flags,
    relation_targets,
};
use kyubi_core::layout::AcctRef;
use proptest::prelude::*;
use proptest::sample::Index;

/// A target in the tests' own terms: account, room, thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    account: u32,
    room: u64,
    thread: Option<u64>,
}

impl Place {
    fn target(self) -> Target {
        Target {
            account: AcctRef::new(self.account),
            room: self.room,
            thread: self.thread,
        }
    }
}

fn at(account: u32, room: u64, thread: Option<u64>) -> Place {
    Place {
        account,
        room,
        thread,
    }
}

fn place(target: Target) -> Place {
    at(target.account.raw(), target.room, target.thread)
}

fn places(targets: &[Target]) -> Vec<Place> {
    targets.iter().copied().map(place).collect()
}

fn targets(places: &[Place]) -> Vec<Target> {
    places.iter().map(|p| p.target()).collect()
}

fn accounts(raw: &[u32]) -> Vec<AcctRef> {
    raw.iter().copied().map(AcctRef::new).collect()
}

fn sorted(mut places: Vec<Place>) -> Vec<Place> {
    places.sort_unstable();
    places
}

/// Whether nothing is listed twice.
fn all_differ(places: &[Place]) -> bool {
    places.iter().collect::<BTreeSet<_>>().len() == places.len()
}

/// Whether every room is reached through one account alone.
fn one_account_a_room(places: &[Place]) -> bool {
    let through: BTreeSet<(u64, u32)> = places.iter().map(|p| (p.room, p.account)).collect();
    let rooms: BTreeSet<u64> = places.iter().map(|p| p.room).collect();
    through.len() == rooms.len()
}

/// Whether the places of one account stand together.
fn account_by_account(places: &[Place]) -> bool {
    let mut order: Vec<u32> = places.iter().map(|p| p.account).collect();
    order.dedup();
    order.iter().collect::<BTreeSet<_>>().len() == order.len()
}

/// The number of places of each account that has any.
fn counts(places: &[Place]) -> BTreeMap<u32, usize> {
    let mut counts = BTreeMap::new();
    for place in places {
        *counts.entry(place.account).or_insert(0) += 1;
    }
    counts
}

/// The shares as a map, after checking that no account has two.
fn shared(shares: &[Share]) -> BTreeMap<u32, usize> {
    let map: BTreeMap<u32, usize> = shares
        .iter()
        .map(|s| (s.account.raw(), s.targets))
        .collect();
    assert_eq!(map.len(), shares.len(), "an account has two shares");
    map
}

// Who may receive.

/// The facts whose bits are set in `bits`.
fn facts(bits: u8) -> TargetFacts {
    let bit = |n: u8| bits & (1 << n) != 0;
    TargetFacts {
        joined: bit(0),
        space: bit(1),
        upgraded: bit(2),
        encrypted: bit(3),
        may_send_message: bit(4),
        may_send_encrypted: bit(5),
        threads_active: bit(6),
        // Not varied here yet: "The second check of rooms kept out" of
        // TODO.md (D237).
        kept_out: None,
        online: bit(7),
    }
}

/// The facts of an ordinary room that can receive.
const CLEAR: u8 = 0b1101_0001;

fn reason(barred: Option<Barred>) -> &'static str {
    match barred {
        None => "can receive",
        Some(Barred::NotJoined) => "not joined",
        Some(Barred::Space) => "space",
        Some(Barred::Upgraded) => "upgraded",
        Some(Barred::CannotSend) => "cannot send",
        Some(Barred::NoThreads) => "no threads",
        Some(Barred::KeptOut(_)) => "kept out",
        Some(Barred::Offline) => "offline",
    }
}

/// D132's list of who may receive, in the order of [`Barred`].
fn model_reason(thread: bool, facts: TargetFacts) -> &'static str {
    let may_send = if facts.encrypted {
        facts.may_send_encrypted
    } else {
        facts.may_send_message
    };
    [
        (!facts.joined, "not joined"),
        (facts.space, "space"),
        (facts.upgraded, "upgraded"),
        (!may_send, "cannot send"),
        (thread && !facts.threads_active, "no threads"),
        (!facts.online, "offline"),
    ]
    .into_iter()
    .find_map(|(holds, why)| holds.then_some(why))
    .unwrap_or("can receive")
}

fn can_receive(place: Place, bits: u8) -> bool {
    model_reason(place.thread.is_some(), facts(bits)) == "can receive"
}

#[test]
fn every_combination_of_facts() {
    let mut receiving = 0;
    for bits in 0..=u8::MAX {
        for thread in [None, Some(7)] {
            let place = at(1, 2, thread);
            let expected = model_reason(thread.is_some(), facts(bits));
            assert_eq!(
                reason(barred(place.target(), facts(bits))),
                expected,
                "{bits:08b} {thread:?}"
            );
            let listed = Listed::new(place.target(), facts(bits));
            assert_eq!(reason(listed.barred()), expected);
            assert_eq!(self::place(listed.target()), place);
            receiving += usize::from(expected == "can receive");
        }
    }
    // Joined, no space, no tombstone and online leave four of the 16
    // combinations of the rest for each of the two event types, which are
    // eight for a room; a thread needs its bit too.
    assert_eq!(receiving, 8 + 4);
}

// Relations.

#[derive(Clone, Copy, Debug)]
struct Panel {
    group: u64,
    active: bool,
    shown: bool,
    place: Option<Place>,
}

fn relations(bits: u8) -> Relations {
    Relations {
        group: bits & 1 != 0,
        shown: bits & 2 != 0,
        open: bits & 4 != 0,
    }
}

fn panel_at(panel: &Panel) -> PanelAt {
    PanelAt {
        group: panel.group,
        active: panel.active,
        shown: panel.shown,
        target: panel.place.map(Place::target),
    }
}

fn model_relation(panels: &[Panel], group: u64, wanted: u8) -> BTreeSet<Place> {
    let mut found = BTreeSet::new();
    if wanted & 1 != 0 {
        found.extend(
            panels
                .iter()
                .filter(|p| p.group == group)
                .filter_map(|p| p.place),
        );
    }
    if wanted & 2 != 0 {
        found.extend(
            panels
                .iter()
                .filter(|p| p.active && p.shown)
                .filter_map(|p| p.place),
        );
    }
    if wanted & 4 != 0 {
        found.extend(panels.iter().filter_map(|p| p.place));
    }
    found
}

fn any_place(accounts: u32) -> impl Strategy<Value = Place> {
    (
        0..accounts,
        0_u64..4,
        prop_oneof![2 => Just(None), 1 => (0_u64..2).prop_map(Some)],
    )
        .prop_map(|(account, room, thread)| at(account, room, thread))
}

fn panels() -> impl Strategy<Value = Vec<Panel>> {
    let one = (
        0_u64..3,
        any::<bool>(),
        any::<bool>(),
        prop::option::weighted(0.8, any_place(3)),
    )
        .prop_map(|(group, active, shown, place)| Panel {
            group,
            active,
            shown,
            place,
        });
    prop::collection::vec(one, 0..9)
}

// The picker.

/// The state of a parent's checkbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Nothing,
    Part,
    All,
}

fn state(checks: Checks) -> State {
    match checks {
        Checks::None => State::Nothing,
        Checks::Some => State::Part,
        Checks::All => State::All,
    }
}

/// A row of the picker: a target and its facts.
type Row = (Place, u8);

fn listed(rows: &[Row]) -> Vec<Listed> {
    rows.iter()
        .map(|(place, bits)| Listed::new(place.target(), facts(*bits)))
        .collect()
}

/// Which of the accounts that offer a room gets it, when none has it yet:
/// the composer's, else the first in the rail. The design says nothing of
/// two accounts that are neither.
fn first_choice(offering: &BTreeSet<u32>, composer: u32, rail: &[u32]) -> Option<u32> {
    if offering.len() == 1 || offering.contains(&composer) {
        return offering
            .get(&composer)
            .or_else(|| offering.first())
            .copied();
    }
    rail.iter().copied().find(|a| offering.contains(a))
}

/// A naive picker: what is checked, in the order it was.
#[derive(Clone, Debug, Default)]
struct Picker {
    held: Vec<Place>,
}

/// What checking a parent does.
struct Added {
    /// What becomes checked.
    new: BTreeSet<Place>,
    /// The rooms that stay with the account they were checked through, though
    /// another offers them here.
    stay: usize,
    /// The rooms that two accounts offer here and none had.
    ties: usize,
}

impl Picker {
    /// The account that a room is checked through.
    fn through(&self, room: u64) -> Option<u32> {
        self.held.iter().find(|p| p.room == room).map(|p| p.account)
    }

    /// Whether this one could be checked now, moving nothing.
    fn free(&self, (place, bits): Row) -> bool {
        can_receive(place, bits)
            && !self.held.contains(&place)
            && self.through(place.room).is_none_or(|a| a == place.account)
    }

    fn state(&self, rows: &[Row]) -> State {
        if !rows.iter().any(|(place, _)| self.held.contains(place)) {
            State::Nothing
        } else if rows.iter().any(|row| self.free(*row)) {
            State::Part
        } else {
            State::All
        }
    }

    fn toggle_one(&mut self, (place, bits): Row) {
        if self.held.contains(&place) {
            self.held.retain(|p| *p != place);
        } else if can_receive(place, bits) {
            self.held
                .retain(|p| p.room != place.room || p.account == place.account);
            self.held.push(place);
        }
    }

    fn adding(&self, rows: &[Row], composer: u32, rail: &[u32]) -> Added {
        let mut offers: BTreeMap<u64, BTreeSet<Place>> = BTreeMap::new();
        for (place, bits) in rows {
            if can_receive(*place, *bits) {
                offers.entry(place.room).or_default().insert(*place);
            }
        }
        let mut added = Added {
            new: BTreeSet::new(),
            stay: 0,
            ties: 0,
        };
        for (room, offers) in offers {
            let offering: BTreeSet<u32> = offers.iter().map(|p| p.account).collect();
            let account = if let Some(account) = self.through(room) {
                added.stay += usize::from(offering.iter().any(|a| *a != account));
                Some(account)
            } else {
                added.ties += usize::from(offering.len() > 1);
                first_choice(&offering, composer, rail)
            };
            added.new.extend(
                offers
                    .into_iter()
                    .filter(|p| Some(p.account) == account && !self.held.contains(p)),
            );
        }
        added
    }

    fn keep_offered(&mut self, rows: &[Row]) {
        self.held.retain(|p| {
            rows.iter()
                .any(|(place, bits)| place == p && can_receive(*place, *bits))
        });
    }
}

/// A selection of these, checked one by one.
fn select(places: &[Place]) -> Selection {
    let mut selection = Selection::empty();
    for place in places {
        selection.toggle_one(Listed::new(place.target(), facts(CLEAR)));
    }
    selection
}

/// One press in the picker, or one change of what it lists.
#[derive(Clone, Debug)]
enum Press {
    Leaf(Index),
    Parent(Index),
    /// A relation's key: it checks and never unchecks.
    Relation(Index),
    /// A row's facts change, or it goes, and the picker lists its rows anew.
    Change(Index, Option<u8>),
}

fn press() -> impl Strategy<Value = Press> {
    prop_oneof![
        5 => any::<Index>().prop_map(Press::Leaf),
        4 => any::<Index>().prop_map(Press::Parent),
        1 => any::<Index>().prop_map(Press::Relation),
        1 => (any::<Index>(), prop::option::weighted(0.8, any_facts()))
            .prop_map(|(row, bits)| Press::Change(row, bits)),
    ]
}

fn any_facts() -> impl Strategy<Value = u8> {
    prop_oneof![
        4 => Just(CLEAR),
        // One fact away from an ordinary room.
        2 => (0_u8..8).prop_map(|bit| CLEAR ^ (1 << bit)),
        1 => any::<u8>(),
    ]
}

/// Three accounts with three rooms and up to two threads in each: the leaves.
fn leaves() -> impl Strategy<Value = Vec<Row>> {
    prop::collection::vec(prop::option::weighted(0.6, any_facts()), 27).prop_map(|facts| {
        let mut rows = Vec::new();
        let mut facts = facts.into_iter();
        for account in 0..3 {
            for room in 0..3 {
                for thread in [None, Some(0), Some(1)] {
                    if let Some(Some(bits)) = facts.next() {
                        rows.push((at(account, room, thread), bits));
                    }
                }
            }
        }
        rows
    })
}

/// A parent as places in the leaves: a node of one account, or any others,
/// some twice.
#[derive(Clone, Debug)]
enum Parent {
    Account(u32),
    Room(u32, u64),
    These(Vec<Index>),
}

fn parents() -> impl Strategy<Value = Vec<Parent>> {
    prop::collection::vec(prop::collection::vec(any::<Index>(), 0..10), 1..4).prop_map(|all| {
        let mut parents: Vec<Parent> = all.into_iter().map(Parent::These).collect();
        for account in 0..3 {
            parents.push(Parent::Account(account));
            parents.push(Parent::Room(account, 1));
        }
        parents
    })
}

fn under(parent: &Parent, leaves: &[Row]) -> Vec<Row> {
    match parent {
        Parent::Account(account) => leaves
            .iter()
            .copied()
            .filter(|(p, _)| p.account == *account)
            .collect(),
        Parent::Room(account, room) => leaves
            .iter()
            .copied()
            .filter(|(p, _)| p.account == *account && p.room == *room)
            .collect(),
        Parent::These(_) if leaves.is_empty() => Vec::new(),
        Parent::These(these) => these.iter().map(|i| *i.get(leaves)).collect(),
    }
}

/// Checks what a parent's check left behind against the model's, and takes
/// the order of what is new from the core: the design has no order there.
fn take_added(
    selection: &Selection,
    model: &mut Picker,
    added: &Added,
    left: usize,
) -> Result<(), TestCaseError> {
    let now = places(selection.targets());
    let before = model.held.len();
    prop_assert!(now.len() >= before, "a check unchecked something");
    prop_assert_eq!(&now[..before], &model.held[..]);
    prop_assert!(all_differ(&now));
    let new: BTreeSet<Place> = now[before..].iter().copied().collect();
    prop_assert_eq!(&new, &added.new);
    // Whether a room that two accounts offer here, and none had, counts as
    // left with one of them is not said.
    prop_assert!(
        (added.stay..=added.stay + added.ties).contains(&left),
        "{left} rooms left, {} stay and {} are ties",
        added.stay,
        added.ties
    );
    model.held = now;
    Ok(())
}

fn rail() -> impl Strategy<Value = Vec<u32>> {
    Just(vec![0, 1, 2]).prop_shuffle()
}

/// Some of four accounts, in any order.
fn some_rail() -> impl Strategy<Value = Vec<u32>> {
    (Just(vec![0, 1, 2, 3]).prop_shuffle(), 0_usize..=4).prop_map(|(mut rail, len)| {
        rail.truncate(len);
        rail
    })
}

// Plans and questions.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Ready,
    Ask,
    Running,
    Empty,
    OutsideProfile,
    Changed,
}

fn refusal(refusal: Refusal) -> Answer {
    match refusal {
        Refusal::Running => Answer::Running,
        Refusal::Empty => Answer::Empty,
        Refusal::OutsideProfile => Answer::OutsideProfile,
        Refusal::Changed => Answer::Changed,
    }
}

fn answer(planned: &Planned) -> Answer {
    match planned {
        Planned::Ready(_) => Answer::Ready,
        Planned::Ask(_) => Answer::Ask,
        Planned::Refused(why) => refusal(*why),
    }
}

/// Q405, D132 and D230. `allow` is whether the setting is known to be that.
fn model_plan(
    held: &[Place],
    rail: &[u32],
    composer: Option<u32>,
    allow: bool,
    quiet: &[Place],
    running: bool,
) -> Answer {
    let through: BTreeSet<u32> = held.iter().map(|p| p.account).collect();
    if running {
        return Answer::Running;
    }
    if held.is_empty() {
        return Answer::Empty;
    }
    if through.iter().any(|a| !rail.contains(a)) {
        return Answer::OutsideProfile;
    }
    let another = composer.is_some_and(|c| through.iter().any(|a| *a != c));
    let accounts_ask = !allow && (through.len() > 1 || another);
    let targets_ask = held.iter().any(|p| !quiet.contains(p));
    if accounts_ask || targets_ask {
        Answer::Ask
    } else {
        Answer::Ready
    }
}

fn confirm_accounts(setting: u8) -> Option<ConfirmAccounts> {
    match setting {
        0 => None,
        1 => Some(ConfirmAccounts::Ask),
        _ => Some(ConfirmAccounts::Allow),
    }
}

/// The question about these places, which all lie in the rail.
fn ask(places: &[Place]) -> Question {
    let planned = plan(
        &select(places),
        &accounts(&[0, 1, 2]),
        None,
        Some(ConfirmAccounts::Allow),
        &[],
        false,
    );
    match planned {
        Planned::Ask(question) => question,
        _ => panic!("a target that is not quiet asks"),
    }
}

/// A plan for these places that asks nothing.
fn ready(places: &[Place]) -> Plan {
    let planned = plan(
        &select(places),
        &accounts(&[0, 1, 2]),
        None,
        Some(ConfirmAccounts::Allow),
        &targets(places),
        false,
    );
    match planned {
        Planned::Ready(plan) => plan,
        _ => panic!("nothing asks here"),
    }
}

/// Places of which no two take one room through two accounts, so that all of
/// them can be checked.
fn selectable(accounts: u32, most: usize) -> impl Strategy<Value = Vec<Place>> {
    prop::collection::vec(
        (
            0..accounts,
            0_u64..7,
            prop_oneof![2 => Just(None), 1 => Just(Some(0))],
        ),
        0..=most,
    )
    .prop_map(|all| {
        let mut held: Vec<Place> = Vec::new();
        for (account, room, thread) in all {
            let place = at(account, room, thread);
            if !held.contains(&place) && held.iter().all(|p| p.room != room || p.account == account)
            {
                held.push(place);
            }
        }
        held
    })
}

// Runs.

/// What a run is told, by the places of its plan.
#[derive(Clone, Debug)]
enum Told {
    /// Of one of the sends under way.
    UnderWay(Index, bool),
    /// Of any target of the plan: sent already, waiting, or under way.
    OfPlan(Index, bool),
    /// Of any target at all.
    Any(Place, bool),
    Stop,
}

fn told() -> impl Strategy<Value = Told> {
    prop_oneof![
        8 => (any::<Index>(), any::<bool>()).prop_map(|(i, ok)| Told::UnderWay(i, ok)),
        3 => (any::<Index>(), any::<bool>()).prop_map(|(i, ok)| Told::OfPlan(i, ok)),
        2 => (any_place(5), any::<bool>()).prop_map(|(p, ok)| Told::Any(p, ok)),
        1 => Just(Told::Stop),
    ]
}

/// One queue for each account, and what has come of the sends.
struct Queues {
    waiting: BTreeMap<u32, VecDeque<Place>>,
    /// The send under way of each account.
    sending: BTreeMap<u32, Place>,
    sent: BTreeSet<Place>,
    failed: BTreeSet<Place>,
    stopped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Send(Place),
    Wait,
    Done,
}

fn then(next: Next) -> Then {
    match next {
        Next::Send(target) => Then::Send(place(target)),
        Next::Wait => Then::Wait,
        Next::Done => Then::Done,
    }
}

impl Queues {
    /// Every account starts at once, with the first of its places.
    fn start(places: &[Place]) -> Queues {
        let mut waiting: BTreeMap<u32, VecDeque<Place>> = BTreeMap::new();
        for place in places {
            waiting.entry(place.account).or_default().push_back(*place);
        }
        let sending = waiting
            .iter_mut()
            .filter_map(|(account, queue)| Some((*account, queue.pop_front()?)))
            .collect();
        Queues {
            waiting,
            sending,
            sent: BTreeSet::new(),
            failed: BTreeSet::new(),
            stopped: false,
        }
    }

    fn pause(&self) -> Then {
        if self.sending.is_empty() {
            Then::Done
        } else {
            Then::Wait
        }
    }

    fn outcome(&mut self, place: Place, ok: bool) -> Then {
        // A target that is not under way has no outcome to hear.
        if self.sending.get(&place.account) != Some(&place) {
            return self.pause();
        }
        self.sending.remove(&place.account);
        if ok {
            self.sent.insert(place);
        } else {
            self.failed.insert(place);
        }
        if !self.stopped
            && let Some(next) = self
                .waiting
                .get_mut(&place.account)
                .and_then(VecDeque::pop_front)
        {
            self.sending.insert(next.account, next);
            return Then::Send(next);
        }
        self.pause()
    }

    fn stop(&mut self) -> Then {
        self.stopped = true;
        self.pause()
    }

    /// Sent, failed, under way and waiting.
    fn tally(&self) -> [usize; 4] {
        [
            self.sent.len(),
            self.failed.len(),
            self.sending.len(),
            self.waiting.values().map(VecDeque::len).sum(),
        ]
    }
}

fn heard(place: Place, ok: bool) -> Heard {
    if ok {
        Heard::Sent(place.target())
    } else {
        Heard::Failed(place.target())
    }
}

/// The run and the model stand at the same point.
fn same_point(run: &Run, queues: &Queues, whole: usize) -> Result<(), TestCaseError> {
    let tally = run.tally();
    let counts = [tally.sent, tally.failed, tally.sending, tally.waiting];
    prop_assert_eq!(counts, queues.tally());
    prop_assert_eq!(counts.iter().sum::<usize>(), whole);
    let failed = sorted(places(&run.failed()));
    prop_assert_eq!(failed, queues.failed.iter().copied().collect::<Vec<_>>());
    Ok(())
}

// Flags.

/// What ends a word, as SL-3 has it for a command's name. The design does not
/// say whether the rarer white space of ASCII and Unicode does too.
const BLANK: [char; 4] = [' ', '\t', '\n', '\r'];

/// [`Flags`] with the relations as bits and the places as text.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Read {
    Pick { text: String },
    Relations { wanted: u8, text: String },
    Bad { from: usize, word: String },
}

/// The design does not say whether the blanks before the text belong to it.
fn text_of(text: &str) -> String {
    text.trim_start_matches(BLANK).to_owned()
}

/// A part of the text. The core's places fall between characters.
fn part(text: &str, from: usize, to: usize) -> &str {
    text.get(from..to)
        .unwrap_or_else(|| panic!("{from}..{to} is no part of {text:?}"))
}

fn core_reads(args: &str) -> Read {
    match read_flags(args.as_bytes()) {
        Flags::Pick { text } => Read::Pick {
            text: text_of(part(args, text, args.len())),
        },
        Flags::Relations { wanted, text } => Read::Relations {
            wanted: u8::from(wanted.group)
                | u8::from(wanted.shown) << 1
                | u8::from(wanted.open) << 2,
            text: text_of(part(args, text, args.len())),
        },
        Flags::Bad { from, to } => Read::Bad {
            from,
            word: part(args, from, to).to_owned(),
        },
    }
}

/// BR-13 in the plan, word by word.
fn model_reads(args: &str) -> Read {
    let mut wanted = 0;
    let mut rest = args;
    loop {
        let words = rest.trim_start_matches(BLANK);
        let word = words.split(BLANK).next().unwrap_or_default();
        let after = words.strip_prefix(word).unwrap_or_default();
        match word {
            "--group" => wanted |= 1,
            "--shown" => wanted |= 2,
            "--open" => wanted |= 4,
            "--" => {
                rest = after;
                break;
            }
            _ if word.starts_with("--") => {
                return Read::Bad {
                    from: args.len() - words.len(),
                    word: word.to_owned(),
                };
            }
            _ => break,
        }
        rest = after;
    }
    let text = text_of(rest);
    if wanted == 0 {
        Read::Pick { text }
    } else {
        Read::Relations { wanted, text }
    }
}

#[test]
fn flags_by_hand() {
    let pick = |text: &str| Read::Pick { text: text.into() };
    let to = |wanted, text: &str| Read::Relations {
        wanted,
        text: text.into(),
    };
    let bad = |from, word: &str| Read::Bad {
        from,
        word: word.into(),
    };
    let table = [
        ("", pick("")),
        ("hello --group", pick("hello --group")),
        ("-group hi", pick("-group hi")),
        ("-- --group hi", pick("--group hi")),
        ("--group hi", to(1, "hi")),
        ("--group", to(1, "")),
        ("--open --group --open hi", to(5, "hi")),
        ("--shown -- --open", to(2, "--open")),
        ("--shown -- -- a", to(2, "-- a")),
        ("--shown a -- b", to(2, "a -- b")),
        ("--groups hi", bad(0, "--groups")),
        ("--Group hi", bad(0, "--Group")),
        ("--shown --all hi", bad(8, "--all")),
        ("--group--shown hi", bad(0, "--group--shown")),
        ("--- hi", bad(0, "---")),
        ("--\u{e9}t\u{e9} hi", bad(0, "--\u{e9}t\u{e9}")),
    ];
    for (args, expected) in table {
        assert_eq!(core_reads(args), expected, "{args:?}");
        assert_eq!(model_reads(args), expected, "the model, {args:?}");
    }
    for end in ["\n", "\r\n", "\r", "\n\n"] {
        let args = format!("--group{end}--open{end}one{end}--two{end}");
        assert_eq!(core_reads(&args), to(5, &format!("one{end}--two{end}")));
        let args = format!("--group{end}--{end}--two");
        assert_eq!(core_reads(&args), to(1, "--two"));
        let args = format!("--shown{end}--two{end}three");
        assert_eq!(core_reads(&args), bad(7 + end.len(), "--two"));
    }
}

fn args() -> impl Strategy<Value = String> {
    let blank = prop::sample::select(vec!["", " ", "  ", "\t", "\n", "\r\n", "\r", "\n\n", " \n"]);
    let word = prop_oneof![
        6 => prop::sample::select(vec!["--group", "--shown", "--open"]),
        2 => Just("--"),
        2 => prop::sample::select(vec!["---", "--groups", "--ope", "--Shown", "--\u{e9}", "--group="]),
        3 => prop::sample::select(vec!["", "-", "-g", "hi", "\u{e9}", "\u{2014}", "\u{1f98a}"]),
    ];
    let blank = prop_oneof![3 => Just(" "), 4 => blank];
    prop::collection::vec((blank, word), 0..7)
        .prop_map(|parts| parts.into_iter().flat_map(|(b, w)| [b, w]).collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    /// Each relation, and their union, with every target once.
    #[test]
    fn relations_name_their_panels(panels in panels(), group in 0_u64..4, wanted in 0_u8..8) {
        let at: Vec<PanelAt> = panels.iter().map(panel_at).collect();
        let found = places(&relation_targets(&at, group, relations(wanted)));
        prop_assert!(all_differ(&found));
        let found: BTreeSet<Place> = found.into_iter().collect();
        prop_assert_eq!(found, model_relation(&panels, group, wanted));
    }

    /// The picker does as the naive one, press by press. After each, no room
    /// is through two accounts and nothing barred is checked, and every
    /// parent's state says what its toggle does.
    #[test]
    fn the_picker_does_as_the_model(
        mut leaves in leaves(),
        parents in parents(),
        presses in prop::collection::vec(press(), 1..14),
        composer in 0_u32..4,
        rail in rail(),
    ) {
        let (acting, order) = (AcctRef::new(composer), accounts(&rail));
        let mut selection = Selection::empty();
        let mut model = Picker::default();
        for press in presses {
            if leaves.is_empty() {
                break;
            }
            match press {
                Press::Leaf(leaf) => {
                    let row = *leaf.get(&leaves);
                    selection.toggle_one(Listed::new(row.0.target(), facts(row.1)));
                    model.toggle_one(row);
                }
                Press::Parent(parent) => {
                    let rows = under(parent.get(&parents), &leaves);
                    let unchecks = model.state(&rows) == State::All;
                    let left = selection.toggle_all(&listed(&rows), acting, &order);
                    if unchecks {
                        model.held.retain(|p| rows.iter().all(|(row, _)| row != p));
                    } else {
                        let added = model.adding(&rows, composer, &rail);
                        take_added(&selection, &mut model, &added, left)?;
                    }
                }
                Press::Relation(parent) => {
                    let rows = under(parent.get(&parents), &leaves);
                    let added = model.adding(&rows, composer, &rail);
                    let left = selection.check_all(&listed(&rows), acting, &order);
                    take_added(&selection, &mut model, &added, left)?;
                }
                Press::Change(leaf, bits) => {
                    let place = leaf.index(leaves.len());
                    match bits {
                        Some(bits) => leaves[place].1 = bits,
                        None => {
                            leaves.remove(place);
                        }
                    }
                    selection.keep_offered(&listed(&leaves));
                    model.keep_offered(&leaves);
                }
            }
            let held = places(selection.targets());
            prop_assert_eq!(&held, &model.held);
            prop_assert!(all_differ(&held));
            prop_assert!(one_account_a_room(&held));
            for (place, bits) in &leaves {
                prop_assert_eq!(selection.holds(place.target()), held.contains(place));
                prop_assert!(can_receive(*place, *bits) || !held.contains(place));
            }
            prop_assert_eq!(shared(&selection.shares(&order)), counts(&held));
            for parent in &parents {
                let rows = under(parent, &leaves);
                let says = state(selection.checks(&listed(&rows)));
                prop_assert_eq!(says, model.state(&rows), "{:?}", parent);
                // On a copy, so that the walk goes on from here.
                let mut copy = select(&held);
                copy.toggle_all(&listed(&rows), acting, &order);
                let after = Picker { held: places(copy.targets()) };
                if says == State::All {
                    prop_assert_eq!(after.state(&rows), State::Nothing);
                    prop_assert!(after.held.len() < held.len());
                } else {
                    prop_assert!(rows.iter().all(|row| !after.free(*row)));
                    prop_assert!(held.iter().all(|p| after.held.contains(p)));
                }
            }
        }
    }

    /// Lists that give a target two answers. Which of them counts is not said,
    /// so only what holds either way is asked.
    #[test]
    fn two_answers_for_one_target(
        rows in prop::collection::vec((any_place(3), any_facts()), 1..9),
        presses in prop::collection::vec((any::<Index>(), any::<bool>()), 1..6),
        composer in 0_u32..3,
        rail in rail(),
    ) {
        let (acting, order) = (AcctRef::new(composer), accounts(&rail));
        let all = listed(&rows);
        let every = |place: Place, can: bool| {
            rows.iter()
                .filter(|(p, _)| *p == place)
                .all(|(p, bits)| can_receive(*p, *bits) == can)
        };
        let mut selection = Selection::empty();
        for (row, parent) in presses {
            if parent {
                let says = state(selection.checks(&all));
                let before = places(selection.targets());
                selection.toggle_all(&all, acting, &order);
                let after = Picker { held: places(selection.targets()) };
                if says == State::All {
                    prop_assert!(!before.is_empty());
                    prop_assert!(after.held.is_empty());
                } else {
                    prop_assert!(before.iter().all(|p| after.held.contains(p)));
                    prop_assert!(rows.iter().all(|row| !every(row.0, true) || !after.free(*row)));
                    // A second press now unchecks, if there is anything.
                    let expected = if after.held.is_empty() { State::Nothing } else { State::All };
                    prop_assert_eq!(state(selection.checks(&all)), expected);
                }
            } else {
                let row = *row.get(&rows);
                selection.toggle_one(Listed::new(row.0.target(), facts(row.1)));
            }
            let held = places(selection.targets());
            prop_assert!(all_differ(&held));
            prop_assert!(one_account_a_room(&held));
            prop_assert!(held.iter().all(|p| !every(*p, false)));
        }
        let before = places(selection.targets());
        selection.keep_offered(&all);
        let after = places(selection.targets());
        prop_assert!(after.iter().all(|p| before.contains(p)));
        prop_assert!(before.iter().all(|p| after.contains(p) || !every(*p, true)));
    }

    /// Rooms that several accounts offer go through the composer's, else the
    /// first in the rail's order (Q406), also when some are not in the rail.
    #[test]
    fn ties_go_by_composer_and_rail(
        rows in prop::collection::vec((any_place(4), any_facts()), 0..12),
        composer in 0_u32..5,
        rail in some_rail(),
    ) {
        // One answer for each target.
        let rows: Vec<Row> = rows.into_iter().collect::<BTreeMap<_, _>>().into_iter().collect();
        let mut selection = Selection::empty();
        selection.check_all(&listed(&rows), AcctRef::new(composer), &accounts(&rail));
        let held = places(selection.targets());
        prop_assert!(all_differ(&held));
        prop_assert!(one_account_a_room(&held));
        let can: Vec<Place> =
            rows.iter().filter(|(p, bits)| can_receive(*p, *bits)).map(|(p, _)| *p).collect();
        prop_assert!(held.iter().all(|p| can.contains(p)));
        for room in 0..4 {
            let offering: BTreeSet<u32> =
                can.iter().filter(|p| p.room == room).map(|p| p.account).collect();
            let got = held.iter().find(|p| p.room == room).map(|p| p.account);
            prop_assert_eq!(got.is_some(), !offering.is_empty());
            if let Some(expected) = first_choice(&offering, composer, &rail) {
                prop_assert_eq!(got, Some(expected));
            }
            // All that the account offers of the room is checked.
            prop_assert!(can
                .iter()
                .filter(|p| p.room == room && Some(p.account) == got)
                .all(|p| held.contains(p)));
        }
    }

    /// When a selection is sent, asked about or refused.
    #[test]
    fn plans_ask_as_the_design_says(
        held in selectable(4, 6),
        few in prop::option::of(0_u32..4),
        rail in prop_oneof![
            3 => Just(vec![0, 1, 2, 3]).prop_shuffle().boxed(),
            1 => some_rail().boxed(),
        ],
        composer in prop::option::of(0_u32..5),
        setting in 0_u8..3,
        loud in prop::option::weighted(0.4, any::<Index>()),
        strangers in prop::collection::vec(any_place(5), 0..3),
        running in prop::bool::weighted(0.1),
    ) {
        // One account alone, about half of the time.
        let held: Vec<Place> = held
            .into_iter()
            .filter(|p| few.is_none_or(|account| p.account == account))
            .collect();
        let mut quiet = held.clone();
        if let Some(loud) = loud && !quiet.is_empty() {
            quiet.remove(loud.index(quiet.len()));
        }
        quiet.extend(strangers);
        let selection = select(&held);
        prop_assert_eq!(&places(selection.targets()), &held);
        let planned = plan(
            &selection,
            &accounts(&rail),
            composer.map(AcctRef::new),
            confirm_accounts(setting),
            &targets(&quiet),
            running,
        );
        let expected = model_plan(&held, &rail, composer, setting == 2, &quiet, running);
        prop_assert_eq!(answer(&planned), expected);
        let (listed, shares) = match &planned {
            Planned::Ready(plan) => (places(plan.targets()), plan.shares()),
            Planned::Ask(question) => (places(question.targets()), question.shares()),
            Planned::Refused(_) => return Ok(()),
        };
        prop_assert!(account_by_account(&listed));
        prop_assert_eq!(shared(&shares), counts(&held));
        prop_assert_eq!(sorted(listed), sorted(held));
        if let Planned::Ready(plan) = planned {
            prop_assert!(!Run::start(plan).0.confirmed());
        }
    }

    /// A question is confirmed only while each of its targets is listed and
    /// can receive, and no other run goes on.
    #[test]
    fn confirming_looks_again(
        held in selectable(3, 6),
        others in prop::collection::vec((any_place(4), any::<u8>()), 0..5),
        change in prop::option::weighted(0.7, (any::<Index>(), prop::option::of(any_facts()))),
        twice in any::<bool>(),
        running in prop::bool::weighted(0.2),
    ) {
        prop_assume!(!held.is_empty());
        let mut rows: Vec<Row> = held.iter().map(|p| (*p, CLEAR)).collect();
        if let Some((which, bits)) = change {
            let which = which.index(rows.len());
            match bits {
                Some(bits) => rows[which].1 = bits,
                None => {
                    rows.remove(which);
                }
            }
        }
        // What is not asked about does not matter, nor does a row listed twice.
        rows.extend(others.into_iter().filter(|(p, _)| !held.contains(p)));
        if twice {
            rows.extend(rows.clone());
        }
        let question = ask(&held);
        let asked = places(question.targets());
        let still = held
            .iter()
            .all(|p| rows.iter().any(|(row, bits)| row == p && can_receive(*p, *bits)));
        match question.confirm(running, &listed(&rows)) {
            Ok(plan) => {
                prop_assert!(still && !running);
                prop_assert_eq!(places(plan.targets()), asked);
                prop_assert_eq!(shared(&plan.shares()), counts(&held));
                prop_assert!(Run::start(plan).0.confirmed());
            }
            Err(why) => {
                let expected = if running { Answer::Running } else { Answer::Changed };
                prop_assert_eq!(refusal(why), expected);
                prop_assert!(running || !still);
            }
        }
    }

    /// A run against one queue for each account, told outcomes in any order,
    /// twice, of targets that wait or are none of its own, and after a stop.
    #[test]
    fn runs_go_as_one_queue_an_account(
        held in selectable(3, 8),
        told in prop::collection::vec(told(), 0..16),
    ) {
        prop_assume!(!held.is_empty());
        let plan = ready(&held);
        let order = places(plan.targets());
        let mut queues = Queues::start(&order);
        let (mut run, first) = Run::start(plan);
        let first = places(&first);
        prop_assert!(all_differ(&first));
        prop_assert_eq!(
            first.into_iter().collect::<BTreeSet<_>>(),
            queues.sending.values().copied().collect::<BTreeSet<_>>()
        );
        same_point(&run, &queues, held.len())?;
        for told in told {
            let under_way: Vec<Place> = queues.sending.values().copied().collect();
            let (place, ok) = match told {
                Told::Stop => {
                    prop_assert_eq!(then(run.step(Heard::Stop)), queues.stop());
                    same_point(&run, &queues, held.len())?;
                    continue;
                }
                Told::UnderWay(_, _) if under_way.is_empty() => continue,
                Told::UnderWay(which, ok) => (*which.get(&under_way), ok),
                Told::OfPlan(which, ok) => (*which.get(&order), ok),
                Told::Any(place, ok) => (place, ok),
            };
            prop_assert_eq!(then(run.step(heard(place, ok))), queues.outcome(place, ok));
            same_point(&run, &queues, held.len())?;
        }
        // The rest is sent, and the run ends with every target accounted for.
        while let Some(place) = queues.sending.values().next().copied() {
            prop_assert_eq!(then(run.step(heard(place, true))), queues.outcome(place, true));
            same_point(&run, &queues, held.len())?;
        }
        prop_assert!(queues.stopped || run.tally().waiting == 0);
        prop_assert_eq!(then(run.step(Heard::Stop)), Then::Done);
    }

    /// From a flag to the plan: the relation's rooms that can receive, each
    /// through the composer's account or the first in the rail's order, and a
    /// question when another account than the composer's sends (D230).
    #[test]
    fn a_flag_sends_as_the_design_says(
        panels in panels(),
        group in 0_u64..3,
        wanted in 1_u8..8,
        offline in prop::option::of(0_u32..3),
        composer in 0_u32..3,
        rail in rail(),
    ) {
        let at: Vec<PanelAt> = panels.iter().map(panel_at).collect();
        let found = places(&relation_targets(&at, group, relations(wanted)));
        // An account that is offline only lacks the last bit.
        let row = |p: Place| (p, if offline == Some(p.account) { CLEAR ^ 0x80 } else { CLEAR });
        let rows: Vec<Row> = found.into_iter().map(row).collect();
        let mut selection = Selection::empty();
        selection.check_all(&listed(&rows), AcctRef::new(composer), &accounts(&rail));
        let relation = model_relation(&panels, group, wanted);
        let expected: Vec<Place> = relation
            .iter()
            .copied()
            .filter(|p| {
                let offering = relation
                    .iter()
                    .filter(|o| o.room == p.room && offline != Some(o.account))
                    .map(|o| o.account)
                    .collect();
                first_choice(&offering, composer, &rail) == Some(p.account)
            })
            .collect();
        let held = places(selection.targets());
        prop_assert_eq!(sorted(held.clone()), expected.clone());
        let planned = plan(
            &selection,
            &accounts(&rail),
            Some(AcctRef::new(composer)),
            Some(ConfirmAccounts::Ask),
            &targets(&held),
            false,
        );
        let answers = if expected.is_empty() {
            Answer::Empty
        } else if expected.iter().all(|p| p.account == composer) {
            Answer::Ready
        } else {
            Answer::Ask
        };
        prop_assert_eq!(answer(&planned), answers);
    }

    /// Flags among other words, with every kind of line end between them.
    #[test]
    fn flags_are_read_word_by_word(args in args()) {
        prop_assert_eq!(core_reads(&args), model_reads(&args));
    }
}
