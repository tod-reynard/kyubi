// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The test of `threads::NextUnread`'s move that waits for the thread list
//! that does not come from the specification (TH-14 to TH-16,
//! [D77](../../../../docs/architecture.md#decision-records)), written by
//! neither Verus role from ui-and-keyboard.md's thread panel text and the
//! property TODO.md's item gives, not from `spec_unread_press` or
//! `spec_unread_look`. It checks only what rests on none of Q320's seven
//! readings: a move is made at most once, only in a focused panel that
//! shows the thread it was asked from and holds no draft, only from a list
//! whose first page has ended, and it waits no longer than that page. The
//! cases that rest on a reading are listed in TODO.md's item and not
//! asserted here: a press while a move waits, beyond that a move waits
//! after it; a press between the first page's threads and its end; a press
//! on a list whose last page failed; which drop a look
//! answers where more than one applies; a draft before the page has ended;
//! a look that finds no list, beyond that it shows nothing; and a move
//! that survives its panel losing focus and getting it back.
//!
//! The file reads only `kyubi_core` and the standard library, so that it
//! also runs in a scratch crate on `kyubi-core` alone, at the frozen
//! specification and at the proof.

use std::iter::successors;

use kyubi_core::thread_rules::{
    ThreadListFacts, ThreadMark, UnreadDrop, UnreadLook, UnreadMove, UnreadPress, UnreadWait,
};

/// The mark after `mark` in the test's list. A match with no wildcard, so
/// that a mark added to the core fails to build here until the list takes
/// it.
fn next_mark(mark: ThreadMark) -> Option<ThreadMark> {
    match mark {
        ThreadMark::None => Some(ThreadMark::Quiet),
        ThreadMark::Quiet => Some(ThreadMark::Unread),
        ThreadMark::Unread => Some(ThreadMark::Mention),
        ThreadMark::Mention => None,
    }
}

/// The direction after `step`, the same way.
fn next_step(step: UnreadMove) -> Option<UnreadMove> {
    match step {
        UnreadMove::Next => Some(UnreadMove::Prev),
        UnreadMove::Prev => None,
    }
}

fn marks() -> Vec<ThreadMark> {
    successors(Some(ThreadMark::None), |m| next_mark(*m)).collect()
}

fn steps() -> Vec<UnreadMove> {
    successors(Some(UnreadMove::Next), |s| next_step(*s)).collect()
}

/// Every list of up to three marks.
fn mark_lists() -> Vec<Vec<ThreadMark>> {
    let mut lists = vec![Vec::new()];
    let mut last = vec![Vec::new()];
    for _ in 0..3 {
        let mut longer = Vec::new();
        for list in &last {
            for mark in marks() {
                let mut l: Vec<ThreadMark> = list.clone();
                l.push(mark);
                longer.push(l);
            }
        }
        lists.extend(longer.iter().cloned());
        last = longer;
    }
    lists
}

/// Every way a room's thread list may stand: held or not, its first page
/// ended or not, its last page failed or not.
fn list_facts() -> Vec<ThreadListFacts> {
    let mut all = Vec::new();
    for held in [false, true] {
        for first_page_ended in [false, true] {
            for failed in [false, true] {
                all.push(ThreadListFacts {
                    held,
                    first_page_ended,
                    failed,
                });
            }
        }
    }
    all
}

/// Every place of the panel's own thread in a list of `len`, or none.
fn places(len: usize) -> Vec<Option<usize>> {
    let mut all = vec![None];
    all.extend((0..len).map(Some));
    all
}

/// Whether a thread with this mark is one the two keys go to:
/// ui-and-keyboard.md's "the nearest listed thread with something unread
/// [...] never a quiet one" (TH-13, TH-5).
fn is_stop(mark: ThreadMark) -> bool {
    match mark {
        ThreadMark::None | ThreadMark::Quiet => false,
        ThreadMark::Unread | ThreadMark::Mention => true,
    }
}

/// The thread the two keys go to, worked out by walking the list: the
/// nearest listed thread in the key's direction with something unread,
/// wrapping at the ends, never the panel's own; from no place, the first
/// such thread down the list for `Next` and the last for `Prev`.
fn nearest_unread(marks: &[ThreadMark], at: Option<usize>, step: UnreadMove) -> Option<usize> {
    let len = marks.len();
    match at {
        Some(own) if own < len => (1..len)
            .map(|k| match step {
                UnreadMove::Next => (own + k) % len,
                UnreadMove::Prev => (own + len - k) % len,
            })
            .find(|i| is_stop(marks[*i])),
        _ => match step {
            UnreadMove::Next => (0..len).find(|i| is_stop(marks[*i])),
            UnreadMove::Prev => (0..len).rev().find(|i| is_stop(marks[*i])),
        },
    }
}

fn press_text(press: UnreadPress) -> String {
    match press {
        UnreadPress::Show(i) => format!("Show({i})"),
        UnreadPress::Nothing => "Nothing".to_owned(),
        UnreadPress::Ask => "Ask".to_owned(),
        UnreadPress::Wait => "Wait".to_owned(),
    }
}

fn drop_text(why: UnreadDrop) -> &'static str {
    match why {
        UnreadDrop::Left => "Left",
        UnreadDrop::NoList => "NoList",
        UnreadDrop::Failed => "Failed",
        UnreadDrop::Draft => "Draft",
        UnreadDrop::NoneUnread => "NoneUnread",
    }
}

fn look_text(look: UnreadLook) -> String {
    match look {
        UnreadLook::Idle => "Idle".to_owned(),
        UnreadLook::Waits => "Waits".to_owned(),
        UnreadLook::Show(i) => format!("Show({i})"),
        UnreadLook::Dropped(why) => format!("Dropped({})", drop_text(why)),
    }
}

fn facts_text(list: ThreadListFacts) -> String {
    format!(
        "held {}, first page ended {}, failed {}",
        list.held, list.first_page_ended, list.failed
    )
}

/// The thread key the test gives the panel's own thread.
const OWN: u64 = 7;
/// Another thread's key.
const OTHER: u64 = 8;

/// A panel in which a move pressed in `step` from `OWN` waits: the press
/// found no list held, which ui-and-keyboard.md has ask for one and wait.
fn waiting(step: UnreadMove) -> UnreadWait {
    let mut wait = UnreadWait::none();
    let not_held = ThreadListFacts {
        held: false,
        first_page_ended: false,
        failed: false,
    };
    let press = wait.pressed(OWN, step, not_held, &[], None);
    assert!(
        matches!(press, UnreadPress::Ask) && wait.waits(),
        "a press with no list held asks for one and waits, got {}",
        press_text(press)
    );
    wait
}

/// Every press, from a panel where no move waits and from one where a move
/// waits, over every list of up to three marks, every place of the panel's
/// own thread or none, both directions and every way the list stands.
///
/// - Only from a list whose first page has ended is a thread shown.
/// - A held list whose first page has ended and whose last page did not
///   fail answers at once: the panel shows the nearest unread thread in
///   the key's direction, or the shell says there is none; and no move
///   waits afterwards, so an earlier one is not made later as well ("when
///   a later move is answered at once").
/// - With no list held the press asks for one and the move waits ("the
///   first move asks for it through the panel's own account, says so, and
///   waits").
/// - With a held list whose first page has not ended and that holds no
///   thread yet and has not failed, nothing is shown, nothing is said to be
///   unread, and the move waits. Whether a press waits once the first
///   page's threads have arrived and before the page ends rests on Q320's
///   third reading, and is not asserted.
#[test]
fn th14_a_press_shows_a_thread_only_from_a_list_whose_first_page_ended() {
    let mut checked = 0_u32;
    for before in [false, true] {
        for step in steps() {
            for list in list_facts() {
                for marks in mark_lists() {
                    for at in places(marks.len()) {
                        let mut wait = if before {
                            waiting(step)
                        } else {
                            UnreadWait::none()
                        };
                        let press = wait.pressed(OWN, step, list, &marks, at);
                        let case = format!(
                            "{} waiting before, {}, marks {}, at {at:?}: got {}",
                            if before { "a move" } else { "nothing" },
                            facts_text(list),
                            marks.len(),
                            press_text(press)
                        );
                        if matches!(press, UnreadPress::Show(_)) {
                            assert!(list.held && list.first_page_ended, "{case}");
                        }
                        if list.held && list.first_page_ended && !list.failed {
                            let answered = match nearest_unread(&marks, at, step) {
                                Some(i) => matches!(press, UnreadPress::Show(j) if j == i),
                                None => matches!(press, UnreadPress::Nothing),
                            };
                            assert!(answered, "{case}");
                            assert!(!wait.waits(), "a move waits after {case}");
                        }
                        if !list.held {
                            assert!(matches!(press, UnreadPress::Ask), "{case}");
                            assert!(wait.waits(), "no move waits after {case}");
                        }
                        if list.held && !list.first_page_ended && marks.is_empty() && !list.failed {
                            assert!(
                                !matches!(press, UnreadPress::Show(_) | UnreadPress::Nothing),
                                "{case}"
                            );
                            assert!(wait.waits(), "no move waits after {case}");
                        }
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 5_000);
}

/// Every look: with no move waiting and with a move waiting in each
/// direction, the panel focused or not, showing the thread the move was
/// asked from or another, every way the list stands, a draft or none, over
/// every list of up to three marks and every place of the panel's thread
/// or none.
///
/// - A look where no move waits shows nothing and leaves none waiting: a
///   move is made at most once.
/// - A thread is shown only in the focused panel, showing the thread the
///   move was asked from, with no draft, from a held list whose first page
///   has ended; and it is the nearest unread thread in the move's
///   direction.
/// - After a look that shows a thread or drops the move, no move waits;
///   and after a look at a held list whose first page has ended, none
///   waits either: the move waits no longer than that page.
/// - Where everything allows it (focus, the same thread, no draft, a held
///   list whose first page ended and did not fail) the move is made by
///   itself, or dropped because no other thread is unread; and where only
///   the page has not ended, the move goes on waiting.
#[test]
fn th15_th16_a_look_makes_a_move_once_only_where_the_design_allows_it() {
    let mut shown = 0_u32;
    let mut waits_on = 0_u32;
    let mut befores = vec![None];
    befores.extend(steps().into_iter().map(Some));
    for before in befores {
        for focused in [false, true] {
            for thread in [OWN, OTHER] {
                for list in list_facts() {
                    for draft in [false, true] {
                        for marks in mark_lists() {
                            for at in places(marks.len()) {
                                let mut wait = match before {
                                    Some(step) => waiting(step),
                                    None => UnreadWait::none(),
                                };
                                let look = wait.looked(focused, thread, list, draft, &marks, at);
                                let waits = wait.waits();
                                let case = format!(
                                    "move {}, focused {focused}, same thread {}, {}, draft \
                                     {draft}, marks {}, at {at:?}: got {}, waits after {waits}",
                                    before.is_some(),
                                    thread == OWN,
                                    facts_text(list),
                                    marks.len(),
                                    look_text(look)
                                );
                                let Some(step) = before else {
                                    assert!(!matches!(look, UnreadLook::Show(_)), "{case}");
                                    assert!(!waits, "{case}");
                                    continue;
                                };
                                if let UnreadLook::Show(i) = look {
                                    assert!(
                                        focused
                                            && thread == OWN
                                            && !draft
                                            && list.held
                                            && list.first_page_ended,
                                        "{case}"
                                    );
                                    assert_eq!(Some(i), nearest_unread(&marks, at, step), "{case}");
                                    shown += 1;
                                }
                                if matches!(look, UnreadLook::Show(_) | UnreadLook::Dropped(_)) {
                                    assert!(!waits, "{case}");
                                }
                                if list.held && list.first_page_ended {
                                    assert!(!waits, "{case}");
                                }
                                let allowed = focused && thread == OWN && !draft && list.held;
                                if allowed && list.first_page_ended && !list.failed {
                                    let made = match nearest_unread(&marks, at, step) {
                                        Some(i) => matches!(look, UnreadLook::Show(j) if j == i),
                                        None => matches!(
                                            look,
                                            UnreadLook::Dropped(UnreadDrop::NoneUnread)
                                        ),
                                    };
                                    assert!(made, "{case}");
                                }
                                if allowed && !list.first_page_ended && !list.failed {
                                    assert!(matches!(look, UnreadLook::Waits), "{case}");
                                    assert!(waits, "{case}");
                                    waits_on += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(
        shown > 100 && waits_on > 100,
        "shown {shown}, waits on {waits_on}"
    );
}

/// A seeded generator, so that a failure can be run again.
struct Lcg(u64);

impl Lcg {
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }

    fn chance(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

/// The room's thread list as the test's shell holds it: its threads, each
/// with its key and mark, in order.
struct List {
    facts: ThreadListFacts,
    threads: Vec<(u64, ThreadMark)>,
}

impl List {
    fn marks(&self) -> Vec<ThreadMark> {
        self.threads.iter().map(|(_, m)| *m).collect()
    }

    fn place(&self, thread: u64) -> Option<usize> {
        self.threads.iter().position(|(k, _)| *k == thread)
    }
}

/// One thread panel and the room's thread list, as the shell will hold
/// them, and what the run has seen, kept apart from the core's state.
struct Run {
    wait: UnreadWait,
    focused: bool,
    thread: u64,
    draft: bool,
    list: List,
    /// The threads presses were made from since the last thread was shown
    /// by a move: a move is asked from one of them.
    pressed_from: Vec<u64>,
    /// Threads shown by moves since the last press.
    shown_since_press: u32,
    /// Threads shown by looks, over the run.
    shown_by_looks: u32,
}

impl Run {
    fn show(&mut self, place: usize, case: &str) {
        let (key, _) = self.list.threads[place];
        self.shown_since_press += 1;
        assert!(
            self.shown_since_press <= 1,
            "a press showed two threads: {case}"
        );
        self.pressed_from.clear();
        self.thread = key;
        // A draft goes with the old panel.
        self.draft = false;
    }

    fn press(&mut self, step: UnreadMove) {
        let at = self.list.place(self.thread);
        let marks = self.list.marks();
        let press = self
            .wait
            .pressed(self.thread, step, self.list.facts, &marks, at);
        let case = format!(
            "press {}, {}",
            press_text(press),
            facts_text(self.list.facts)
        );
        self.shown_since_press = 0;
        self.pressed_from.push(self.thread);
        match press {
            UnreadPress::Show(place) => {
                assert!(
                    self.list.facts.held && self.list.facts.first_page_ended,
                    "{case}"
                );
                self.show(place, &case);
            }
            UnreadPress::Ask => {
                // The shell asks the panel's own account and holds the
                // list from then on, its first page not ended.
                self.list = List {
                    facts: ThreadListFacts {
                        held: true,
                        first_page_ended: false,
                        failed: false,
                    },
                    threads: Vec::new(),
                };
            }
            UnreadPress::Nothing | UnreadPress::Wait => {}
        }
    }

    /// The shell looks for a panel where a move waits, after every change.
    fn look(&mut self) {
        if !self.wait.waits() {
            return;
        }
        let at = self.list.place(self.thread);
        let marks = self.list.marks();
        let facts = self.list.facts;
        let look = self
            .wait
            .looked(self.focused, self.thread, facts, self.draft, &marks, at);
        let case = format!(
            "look {}, focused {}, draft {}, {}",
            look_text(look),
            self.focused,
            self.draft,
            facts_text(facts)
        );
        if let UnreadLook::Show(place) = look {
            assert!(
                self.focused && !self.draft && facts.held && facts.first_page_ended,
                "{case}"
            );
            assert!(
                self.pressed_from.contains(&self.thread),
                "a move made from a thread it was not asked from: {case}"
            );
            self.show(place, &case);
            self.shown_by_looks += 1;
        }
        if facts.held && facts.first_page_ended {
            assert!(
                !self.wait.waits(),
                "a move waits past the first page: {case}"
            );
        }
    }

    fn random_mark(rng: &mut Lcg) -> ThreadMark {
        let all = marks();
        all[usize::try_from(rng.below(all.len() as u64)).expect("small")]
    }

    fn change(&mut self, rng: &mut Lcg, next_key: &mut u64) {
        match rng.below(12) {
            0..=2 => {
                if self.focused {
                    let step = if rng.chance(2) {
                        UnreadMove::Next
                    } else {
                        UnreadMove::Prev
                    };
                    self.press(step);
                }
            }
            3 => self.focused = !self.focused,
            4 => {
                // The user opens another thread in the panel, one of the
                // list's or one it does not hold.
                let len = self.list.threads.len() as u64;
                let pick = rng.below(len + 1);
                let listed = usize::try_from(pick)
                    .ok()
                    .and_then(|p| self.list.threads.get(p))
                    .map(|(key, _)| *key);
                *next_key += 1;
                self.thread = listed.unwrap_or(*next_key);
                self.draft = false;
            }
            5 => self.draft = !self.draft,
            6 | 7 => {
                // A page's threads arrive.
                if self.list.facts.held {
                    for _ in 0..rng.below(3) {
                        *next_key += 1;
                        let mark = Self::random_mark(rng);
                        self.list.threads.push((*next_key, mark));
                    }
                }
            }
            8 => {
                // A page ends: the first page, or a later one.
                if self.list.facts.held {
                    self.list.facts.first_page_ended = true;
                }
            }
            9 => {
                if self.list.facts.held && rng.chance(3) {
                    self.list.facts.failed = true;
                }
            }
            10 => {
                // A thread's mark changes.
                let len = self.list.threads.len() as u64;
                if len > 0 {
                    let place = usize::try_from(rng.below(len)).expect("small");
                    self.list.threads[place].1 = Self::random_mark(rng);
                }
            }
            _ => {
                // The shell drops the list, or asks for it anew.
                let held = rng.chance(2);
                self.list = List {
                    facts: ThreadListFacts {
                        held,
                        first_page_ended: false,
                        failed: false,
                    },
                    threads: Vec::new(),
                };
            }
        }
    }
}

/// Runs of presses, changes and looks over one thread panel, the shell
/// looking after every change as the item says it will, counting the
/// threads shown: at most one for each press, only from a thread a move
/// was asked from, only in the focused panel with no draft and only from a
/// held list whose first page has ended, and no move left waiting by a
/// look once that page has ended. Losing focus and getting it back is part
/// of the runs; what becomes of a move then rests on Q320's sixth reading,
/// and only that no thread is shown while the panel lacks focus is
/// checked.
#[test]
fn th16_runs_show_at_most_one_thread_for_each_press() {
    let mut rng = Lcg(0x7416_2026_1215);
    let mut shown_by_looks = 0_u32;
    for _ in 0..2_000 {
        let mut next_key = 100;
        let mut run = Run {
            wait: UnreadWait::none(),
            focused: true,
            thread: 1,
            draft: false,
            list: List {
                facts: ThreadListFacts {
                    held: false,
                    first_page_ended: false,
                    failed: false,
                },
                threads: Vec::new(),
            },
            pressed_from: Vec::new(),
            shown_since_press: 0,
            shown_by_looks: 0,
        };
        for _ in 0..40 {
            run.change(&mut rng, &mut next_key);
            run.look();
        }
        shown_by_looks += run.shown_by_looks;
    }
    assert!(
        shown_by_looks > 100,
        "only {shown_by_looks} moves were made by a look"
    );
}
