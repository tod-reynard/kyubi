// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tests of the event panel's newer rows and its reopening that do not
//! come from the specification (TL-20 to TL-24,
//! [D77](../../../docs/architecture.md#decision-records)), written by
//! neither Verus role from TODO.md's two items (the wanted properties and
//! what rests on no reading), TL-11 to TL-13 and TL-20 to TL-24's prose,
//! and ui-and-keyboard.md's event panel, not from `spec_newer_due` or
//! `spec_event_open`. They check only what rests on none of Q321's readings:
//!
//! - `NewerWatch`: at most one request for newer rows is out, none is asked
//!   for once the end is reached, and one is asked for only near the end;
//!   and, at its plainest, the older rows' trigger read from the end: a
//!   fresh watch whose screen ends a few rows from the list's end asks.
//! - `open_event`: an event a shown panel holds is never asked for again
//!   unless its timeline failed, and keeps its number; any other event gets
//!   a number no shown panel holds.
//!
//! Left out, each on Q321 and listed in TODO.md's items: where exactly
//! "near the end" stops (the bound of ten rows, a screen ending past the
//! list or before its first row), an empty list, a request asked again
//! after a failed one, an answer to a request the list was replaced under,
//! an answer nobody waits for, whether a replaced list forgets the end;
//! and, for `open_event`, whether targets of two kinds or two link numbers
//! are one event, two panels that hold one event, and what a fresh number
//! a panel holds opens.
//!
//! Every list here is of messages, rows the selection may rest on, so the
//! count of TL-20 as amended on 2026-12-19 (rows the selection may rest on,
//! reading 37, which Q370 keeps open) is the count of rows, as it was.
//!
//! The file reads only `kyubi_core` and the standard library, so that it
//! also runs in a scratch crate on `kyubi-core` alone, at the frozen
//! specification and at the proof.

use std::iter::successors;

use kyubi_core::key_pool::RowKind;
use kyubi_core::timeline_list::{
    EventLoad, EventOpen, EventPanel, EventTarget, ListRow, NewerOutcome, NewerSeen, NewerWatch,
    open_event,
};

/// ui-and-keyboard.md's bound for the older rows, "within 10 items of the
/// oldest loaded item", which TODO.md's item reads from the end.
const BOUND: usize = 10;

/// A list of `len` messages, with the keys 1, 2, ...
fn messages(len: usize) -> Vec<ListRow> {
    (1..)
        .take(len)
        .map(|key| ListRow {
            key,
            kind: RowKind::Message,
        })
        .collect()
}

/// Whether the screen's last row is near the end of a list of `len` rows
/// under any reading of the bound: the screen ends inside the list, after
/// its first row, and its last row has at most `BOUND - 2` rows after it.
fn screen_clearly_near(len: usize, seen: NewerSeen) -> bool {
    seen.visible_end
        .is_some_and(|end| (1..=len).contains(&end) && len - end <= BOUND - 2)
}

/// Whether the selected row is near the end under any reading of the
/// bound, the same way.
fn selected_clearly_near(len: usize, seen: NewerSeen) -> bool {
    seen.selected
        .is_some_and(|place| place < len && len - 1 - place <= BOUND - 2)
}

/// Whether the panel shows nothing near the end under any reading: no
/// screen known, or one whose last row is a row of the list with more than
/// `BOUND` rows after it; and no row selected, or one with more than
/// `BOUND` rows after it.
fn clearly_far(len: usize, seen: NewerSeen) -> bool {
    let screen = match seen.visible_end {
        None => true,
        Some(end) => (1..=len).contains(&end) && len - end > BOUND,
    };
    let selected = match seen.selected {
        None => true,
        Some(place) => place < len && len - 1 - place > BOUND,
    };
    screen && selected
}

fn seen_text(len: usize, seen: NewerSeen) -> String {
    format!(
        "len {len}, screen end {:?}, selected {:?}",
        seen.visible_end, seen.selected
    )
}

/// The length of the list the runs below show.
const LEN: usize = 30;

/// A panel whose screen ends at its list's end, nothing selected.
const AT_THE_END: NewerSeen = NewerSeen {
    visible_end: Some(LEN),
    selected: None,
};

/// A panel near the start of a long list.
const FAR: NewerSeen = NewerSeen {
    visible_end: Some(5),
    selected: Some(3),
};

/// How a watch stood before the step under test, built by its own steps.
#[derive(Clone, Copy)]
enum Before {
    /// A fresh watch.
    Fresh,
    /// A request is out.
    Out,
    /// A request was answered with a page that did not reach the end.
    Loaded,
    /// A request was answered with the end of the timeline.
    Ended,
    /// A request failed.
    Failed,
}

/// The state after `before` in the test's list. A match with no wildcard.
fn next_before(before: Before) -> Option<Before> {
    match before {
        Before::Fresh => Some(Before::Out),
        Before::Out => Some(Before::Loaded),
        Before::Loaded => Some(Before::Ended),
        Before::Ended => Some(Before::Failed),
        Before::Failed => None,
    }
}

fn watch(before: Before) -> NewerWatch {
    let mut watch = NewerWatch::idle();
    let answer = match before {
        Before::Fresh => return watch,
        Before::Out => None,
        Before::Loaded => Some(NewerOutcome::Loaded { reached_end: false }),
        Before::Ended => Some(NewerOutcome::Loaded { reached_end: true }),
        Before::Failed => Some(NewerOutcome::Failed),
    };
    assert!(
        watch.step(&messages(LEN), AT_THE_END),
        "a fresh watch at the list's end asks for newer rows"
    );
    if let Some(outcome) = answer {
        watch.answered(outcome);
    }
    watch
}

/// The plainest run: at the list's end a fresh watch asks; asked again at
/// once it does not, as one request is out; after a page that did not
/// reach the end, it asks for the next; after the end, it never asks.
#[test]
fn tl20_tl22_newer_rows_are_asked_at_the_end_one_at_a_time_until_the_end() {
    let rows = messages(LEN);
    let mut watch = NewerWatch::idle();
    assert!(
        watch.step(&rows, AT_THE_END),
        "a fresh watch at the end asks"
    );
    assert!(
        !watch.step(&rows, AT_THE_END),
        "a second request while one is out"
    );
    watch.answered(NewerOutcome::Loaded { reached_end: false });
    assert!(
        watch.step(&rows, AT_THE_END),
        "the next page after a loaded one"
    );
    watch.answered(NewerOutcome::Loaded { reached_end: true });
    assert!(!watch.step(&rows, AT_THE_END), "a request past the end");
    assert!(
        !watch.step(&rows, FAR),
        "a request past the end, away from it"
    );
}

/// One step from each way a watch may stand, over every list of up to 24
/// rows, every screen end up to two past the list or none, and every
/// selected place up to one past the list or none:
///
/// - a step asks only where the panel shows something near the end;
/// - no step asks while a request is out, or once the end is reached;
/// - from a fresh watch, and after a page that did not reach the end, a
///   step whose screen ends clearly near the end asks, whatever else is
///   selected near it.
#[test]
fn tl20_tl21_a_step_asks_only_near_the_end_and_never_while_out_or_past_it() {
    let mut asked = 0_u32;
    for before in successors(Some(Before::Fresh), |b| next_before(*b)) {
        for len in 0..=24 {
            let rows = messages(len);
            let ends = successors(Some(None), |e: &Option<usize>| match e {
                None => Some(Some(0)),
                Some(end) if *end < len + 2 => Some(Some(end + 1)),
                Some(_) => None,
            });
            for visible_end in ends {
                for selected in (0..=len + 1).map(Some).chain([None]) {
                    let seen = NewerSeen {
                        visible_end,
                        selected,
                    };
                    let mut w = watch(before);
                    let ask = w.step(&rows, seen);
                    if ask {
                        asked += 1;
                        assert!(
                            !clearly_far(len, seen),
                            "asked far: {}",
                            seen_text(len, seen)
                        );
                    }
                    match before {
                        Before::Out | Before::Ended => {
                            assert!(
                                !ask,
                                "asked while out or past the end: {}",
                                seen_text(len, seen)
                            );
                        }
                        Before::Fresh | Before::Loaded => {
                            if screen_clearly_near(len, seen)
                                && (selected.is_none() || selected_clearly_near(len, seen))
                            {
                                assert!(ask, "not asked at the end: {}", seen_text(len, seen));
                            }
                        }
                        Before::Failed => {}
                    }
                }
            }
        }
    }
    assert!(asked > 1_000, "only {asked} steps asked");
}

/// One event of a run.
#[derive(Clone, Copy)]
enum Event {
    /// A step that finds the panel at the list's end.
    Near,
    /// A step that finds it far from the end.
    Away,
    /// An answer.
    Answer(NewerOutcome),
    /// The list is replaced.
    Replaced,
}

fn next_event(event: Event) -> Option<Event> {
    match event {
        Event::Near => Some(Event::Away),
        Event::Away => Some(Event::Answer(NewerOutcome::Loaded { reached_end: false })),
        Event::Answer(NewerOutcome::Loaded { reached_end: false }) => {
            Some(Event::Answer(NewerOutcome::Loaded { reached_end: true }))
        }
        Event::Answer(NewerOutcome::Loaded { reached_end: true }) => {
            Some(Event::Answer(NewerOutcome::Failed))
        }
        Event::Answer(NewerOutcome::Failed) => Some(Event::Replaced),
        Event::Replaced => None,
    }
}

fn event_text(event: Event) -> &'static str {
    match event {
        Event::Near => "near",
        Event::Away => "away",
        Event::Answer(NewerOutcome::Loaded { reached_end: false }) => "loaded",
        Event::Answer(NewerOutcome::Loaded { reached_end: true }) => "end",
        Event::Answer(NewerOutcome::Failed) => "failed",
        Event::Replaced => "replaced",
    }
}

/// What the run has done, kept apart from the watch.
#[derive(Default)]
struct History {
    /// A request was asked for and not answered.
    out: bool,
    /// The request out was asked for since the list was last replaced.
    out_on_this_list: bool,
    /// An answer to a request asked for on this list said the end was
    /// reached, and the list was not replaced since.
    end: bool,
    /// Nothing happened that rests on a reading: no answer nobody waited
    /// for, no failed request, no replaced list.
    plain: bool,
}

/// Every run of up to five events (a step near the end or away from it, an
/// answer of each kind, a replaced list), against a history of the run
/// kept apart from the watch: no step asks while a request is out, after
/// the end, or away from the end; and in a run with nothing that rests on
/// a reading, a step at the end with nothing out asks.
#[test]
fn tl21_tl22_every_short_run_keeps_one_request_out_and_none_past_the_end() {
    let all: Vec<Event> = successors(Some(Event::Near), |e| next_event(*e)).collect();
    let mut runs = vec![Vec::new()];
    let mut last: Vec<Vec<Event>> = vec![Vec::new()];
    for _ in 0..5 {
        let mut longer = Vec::new();
        for run in &last {
            for event in &all {
                let mut r = run.clone();
                r.push(*event);
                longer.push(r);
            }
        }
        runs.extend(longer.iter().cloned());
        last = longer;
    }
    let mut asked = 0_u32;
    for run in &runs {
        let text = run
            .iter()
            .map(|e| event_text(*e))
            .collect::<Vec<_>>()
            .join(" ");
        let mut watch = NewerWatch::idle();
        let mut history = History {
            plain: true,
            ..History::default()
        };
        for event in run {
            match *event {
                Event::Near | Event::Away => {
                    let seen = match *event {
                        Event::Near => AT_THE_END,
                        _ => FAR,
                    };
                    let ask = watch.step(&messages(LEN), seen);
                    if ask {
                        asked += 1;
                        assert!(!history.out, "a second request out: {text}");
                        assert!(!history.end, "a request past the end: {text}");
                        assert!(matches!(*event, Event::Near), "asked away: {text}");
                        history.out = true;
                        history.out_on_this_list = true;
                    } else if matches!(*event, Event::Near)
                        && history.plain
                        && !history.out
                        && !history.end
                    {
                        panic!("not asked at the end: {text}");
                    }
                }
                Event::Answer(outcome) => {
                    if history.out {
                        if !history.out_on_this_list {
                            history.plain = false;
                        }
                        match outcome {
                            NewerOutcome::Loaded { reached_end } => {
                                if reached_end && history.out_on_this_list {
                                    history.end = true;
                                }
                            }
                            NewerOutcome::Failed => history.plain = false,
                        }
                        history.out = false;
                        history.out_on_this_list = false;
                    } else {
                        history.plain = false;
                    }
                    watch.answered(outcome);
                }
                Event::Replaced => {
                    history.end = false;
                    history.out_on_this_list = false;
                    history.plain = false;
                    watch.replaced();
                }
            }
        }
    }
    assert!(asked > 1_000, "only {asked} steps asked");
}

/// The kind after `target`'s in the test's list, with the same number. A
/// match with no wildcard.
fn next_kind(target: EventTarget) -> Option<EventTarget> {
    match target {
        EventTarget::Pinned(n) => Some(EventTarget::Thread(n)),
        EventTarget::Thread(n) => Some(EventTarget::Link(n)),
        EventTarget::Link(_) => None,
    }
}

/// The load after `load`, the same way.
fn next_load(load: EventLoad) -> Option<EventLoad> {
    match load {
        EventLoad::Asked => Some(EventLoad::Shown),
        EventLoad::Shown => Some(EventLoad::Failed),
        EventLoad::Failed => None,
    }
}

/// Two targets of each kind.
fn targets() -> Vec<EventTarget> {
    let mut all = Vec::new();
    for n in [1, 2] {
        all.extend(successors(Some(EventTarget::Pinned(n)), |t| next_kind(*t)));
    }
    all
}

fn loads() -> Vec<EventLoad> {
    successors(Some(EventLoad::Asked), |l| next_load(*l)).collect()
}

/// Every panel over two accounts, two rooms, the six targets, three
/// numbers and the three loads.
fn panels() -> Vec<EventPanel> {
    let mut all = Vec::new();
    for account in [1, 2] {
        for room in [10, 20] {
            for target in targets() {
                for number in [1, 2, 3] {
                    for load in loads() {
                        all.push(EventPanel {
                            account,
                            room,
                            target,
                            number,
                            load,
                        });
                    }
                }
            }
        }
    }
    all
}

fn target_text(target: EventTarget) -> String {
    match target {
        EventTarget::Pinned(n) => format!("Pinned({n})"),
        EventTarget::Thread(n) => format!("Thread({n})"),
        EventTarget::Link(n) => format!("Link({n})"),
    }
}

fn load_text(load: EventLoad) -> &'static str {
    match load {
        EventLoad::Asked => "Asked",
        EventLoad::Shown => "Shown",
        EventLoad::Failed => "Failed",
    }
}

fn open_text(open: EventOpen) -> String {
    match open {
        EventOpen::Held { number, ask } => format!("Held {{ number: {number}, ask: {ask} }}"),
        EventOpen::New { number } => format!("New {{ number: {number} }}"),
        EventOpen::Refused => "Refused".to_owned(),
    }
}

fn shown_text(shown: &[EventPanel]) -> String {
    shown
        .iter()
        .map(|p| {
            format!(
                "({}, {}, {}, {}, {})",
                p.account,
                p.room,
                target_text(p.target),
                p.number,
                load_text(p.load)
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Checks one opening of `target` of (`account`, `room`) over `shown`
/// against the wanted property, written with `find` and `any`:
///
/// - where a shown panel of the same account and room was opened on the
///   same target, that panel's number is answered, and its timeline is
///   asked for again exactly when it failed;
/// - where no shown panel is of the same account and room, the event is
///   held by none: it is never answered as held, and with a fresh number
///   no panel holds it gets a new panel under that number;
/// - a new panel's number is never one a shown panel holds.
///
/// A panel of the same account and room on another target is left to
/// Q321 (whether two targets are one event): only the last clause is
/// checked there.
fn check_open(shown: &[EventPanel], account: u64, room: u64, target: EventTarget, fresh: u64) {
    let open = open_event(shown, account, room, target, fresh);
    let case = || {
        format!(
            "{} of ({account}, {room}) over [{}], fresh {fresh}: got {}",
            target_text(target),
            shown_text(shown),
            open_text(open)
        )
    };
    let holds = |p: &EventPanel| p.account == account && p.room == room && p.target == target;
    let same_room = |p: &EventPanel| p.account == account && p.room == room;
    if let EventOpen::New { number } = open {
        assert!(!shown.iter().any(|p| p.number == number), "{}", case());
    }
    if shown.iter().any(holds) {
        let held = match open {
            EventOpen::Held { number, ask } => Some((number, ask)),
            EventOpen::New { .. } | EventOpen::Refused => None,
        };
        assert!(
            held.is_some_and(|(number, ask)| shown.iter().any(|p| holds(p)
                && p.number == number
                && ask == matches!(p.load, EventLoad::Failed))),
            "a held event is not shown in its panel as it stands: {}",
            case()
        );
    } else if !shown.iter().any(same_room) {
        assert!(!matches!(open, EventOpen::Held { .. }), "{}", case());
        if !shown.iter().any(|p| p.number == fresh) {
            assert!(
                matches!(open, EventOpen::New { number } if number == fresh),
                "{}",
                case()
            );
        }
    }
}

/// Every list of up to two panels from the universe, every event asked
/// for, and fresh numbers held and free.
#[test]
fn tl23_tl24_every_opening_over_up_to_two_panels() {
    let universe = panels();
    let mut lists: Vec<Vec<EventPanel>> = vec![Vec::new()];
    for a in &universe {
        lists.push(vec![*a]);
        for b in &universe {
            lists.push(vec![*a, *b]);
        }
    }
    for shown in &lists {
        for account in [1, 2] {
            for room in [10, 20] {
                for target in targets() {
                    for fresh in [1, 2, 3, 4] {
                        check_open(shown, account, room, target, fresh);
                    }
                }
            }
        }
    }
}

/// A seeded generator, so that a failure can be run again.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).expect("31 bits") % n
    }
}

/// Lists of three and four panels, 100,000 of them drawn from the universe
/// with a fixed seed, every event asked for, and fresh numbers held and
/// free.
#[test]
fn tl23_tl24_openings_over_three_and_four_panels() {
    let universe = panels();
    let mut rng = Lcg(0x2026_1215_7123);
    for i in 0..100_000 {
        let len = 3 + i % 2;
        let shown: Vec<EventPanel> = (0..len)
            .map(|_| universe[rng.below(universe.len())])
            .collect();
        for account in [1, 2] {
            for room in [10, 20] {
                for target in targets() {
                    for fresh in [1, 2, 3, 4] {
                        check_open(&shown, account, room, target, fresh);
                    }
                }
            }
        }
    }
}

/// What the actor answers a panel's request between two openings, if
/// anything.
#[derive(Clone, Copy)]
enum Reply {
    None,
    Shown,
    Failed,
}

fn next_reply(reply: Reply) -> Option<Reply> {
    match reply {
        Reply::None => Some(Reply::Shown),
        Reply::Shown => Some(Reply::Failed),
        Reply::Failed => None,
    }
}

fn replies() -> Vec<Reply> {
    successors(Some(Reply::None), |r| next_reply(*r)).collect()
}

/// The test's shell: the panels it holds, its counter of numbers (which
/// gives no number twice), and the requests it sent for each number.
struct Shell {
    shown: Vec<EventPanel>,
    counter: u64,
    requests: Vec<u64>,
}

impl Shell {
    fn open(&mut self, account: u64, room: u64, target: EventTarget) -> EventOpen {
        let open = open_event(&self.shown, account, room, target, self.counter);
        match open {
            EventOpen::New { number } => {
                self.shown.push(EventPanel {
                    account,
                    room,
                    target,
                    number,
                    load: EventLoad::Asked,
                });
                self.counter += 1;
                self.requests.push(number);
            }
            EventOpen::Held { number, ask } => {
                if ask {
                    for p in self.shown.iter_mut().filter(|p| p.number == number) {
                        p.load = EventLoad::Asked;
                    }
                    self.requests.push(number);
                }
            }
            EventOpen::Refused => {}
        }
        open
    }

    fn reply(&mut self, number: u64, reply: Reply) {
        let load = match reply {
            Reply::None => return,
            Reply::Shown => EventLoad::Shown,
            Reply::Failed => EventLoad::Failed,
        };
        for p in self.shown.iter_mut().filter(|p| p.number == number) {
            p.load = load;
        }
    }

    fn requests_for(&self, number: u64) -> usize {
        self.requests.iter().filter(|n| **n == number).count()
    }
}

/// Runs of openings of one event, the shell carrying each answer out: the
/// first opening asks once under a fresh number; each later one shows the
/// same panel and asks again only when the actor answered its last request
/// with a failure. Other panels of another room or account are held from
/// the start, and another room's event is opened between the first two
/// openings.
#[test]
fn tl23_openings_of_one_event_ask_once_and_again_only_across_a_failure() {
    let others: Vec<EventPanel> = panels()
        .into_iter()
        .filter(|p| !(p.account == 1 && p.room == 10) && p.number == 1)
        .collect();
    let mut starts: Vec<Vec<EventPanel>> = vec![Vec::new()];
    for a in &others {
        starts.push(vec![*a]);
        for b in &others {
            starts.push(vec![*a, EventPanel { number: 2, ..*b }]);
        }
    }
    let mut runs = 0_u32;
    for start in &starts {
        for target in targets() {
            for first in replies() {
                for between in [false, true] {
                    for second in replies() {
                        let mut shell = Shell {
                            counter: start.len() as u64 + 1,
                            shown: start.clone(),
                            requests: Vec::new(),
                        };
                        let case =
                            || format!("{} over [{}]", target_text(target), shown_text(start));
                        let EventOpen::New { number } = shell.open(1, 10, target) else {
                            panic!("a first opening opens no new panel: {}", case());
                        };
                        assert_eq!(shell.requests_for(number), 1, "{}", case());
                        shell.reply(number, first);
                        if between {
                            let _other = shell.open(1, 20, EventTarget::Link(9));
                        }
                        let again = matches!(first, Reply::Failed);
                        let open = shell.open(1, 10, target);
                        assert!(
                            matches!(open, EventOpen::Held { number: n, ask } if n == number && ask == again),
                            "second opening: {}: got {}",
                            case(),
                            open_text(open)
                        );
                        assert_eq!(
                            shell.requests_for(number),
                            1 + usize::from(again),
                            "{}",
                            case()
                        );
                        if again {
                            shell.reply(number, second);
                        }
                        let again2 = again && matches!(second, Reply::Failed);
                        let open = shell.open(1, 10, target);
                        assert!(
                            matches!(open, EventOpen::Held { number: n, ask } if n == number && ask == again2),
                            "third opening: {}: got {}",
                            case(),
                            open_text(open)
                        );
                        assert_eq!(
                            shell.requests_for(number),
                            1 + usize::from(again) + usize::from(again2),
                            "{}",
                            case()
                        );
                        runs += 1;
                    }
                }
            }
        }
    }
    assert!(runs > 10_000);
}
