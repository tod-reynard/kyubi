// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of a space's own room order (component 113 of verification.md, SO-1
//! to SO-8), written from D450 by the shell's author, who is neither Verus
//! role ([D77](../../../../docs/architecture.md#decision-records)) and has
//! not used the specification's functions. The model is of the account: it
//! carries changes out in order, and its answers and reports arrive in any
//! order its two channels allow.

use std::collections::VecDeque;

use kyubi_core::room_order::{RoomOrder, WriteScope};
use kyubi_core::space_order::{ChangePlace, OrderNotice, SpaceOrder, change_place, offers_usual};
use proptest::prelude::*;

/// D450: what is changed is what is on screen, so the space while its tab
/// is, and else the usual order, in the file D175 names.
#[test]
fn a_change_is_for_the_tab_on_screen() {
    for in_account in [false, true] {
        for in_profile in [false, true] {
            let to = |on_space| change_place(on_space, in_account, in_profile);
            assert_eq!(to(true), ChangePlace::Space);
            let file = if in_account {
                WriteScope::Account
            } else {
                WriteScope::Profile
            };
            assert_eq!(to(false), ChangePlace::File(file));
        }
    }
}

/// D450's runs in words: a press shows at once, a refusal goes back and is
/// said, only the newest answer counts, and an own order that equals the
/// usual one stays when that changes.
#[test]
fn the_record_s_own_cases() {
    let mut space = SpaceOrder::unknown();
    assert_eq!(space.shown(RoomOrder::Name), RoomOrder::Name);
    assert!(!offers_usual(Some(&space)) && !offers_usual(None));

    let first = space.press(Some(RoomOrder::Name));
    assert_eq!(space.shown(RoomOrder::Recent), RoomOrder::Name);
    let second = space.press(Some(RoomOrder::Space));
    assert_eq!(space.answer(first, false), OrderNotice::Nothing);
    assert_eq!(space.shown(RoomOrder::Recent), RoomOrder::Space);
    assert_eq!(space.answer(second, false), OrderNotice::Refused);
    assert_eq!(space.shown(RoomOrder::Recent), RoomOrder::Recent);
    assert!(!offers_usual(Some(&space)));

    let same = space.press(Some(RoomOrder::Recent));
    assert!(!space.report(Some(RoomOrder::Recent), Some(RoomOrder::Recent)));
    assert_eq!(space.answer(same, true), OrderNotice::Nothing);
    assert_eq!(space.shown(RoomOrder::Name), RoomOrder::Recent);
    assert!(offers_usual(Some(&space)));

    let back = space.press(None);
    assert_eq!(space.shown(RoomOrder::Name), RoomOrder::Name);
    assert_eq!(space.answer(back, true), OrderNotice::Nothing);
    assert_eq!(space.shown(RoomOrder::Name), RoomOrder::Name);
    assert!(!offers_usual(Some(&space)));
}

fn order() -> impl Strategy<Value = RoomOrder> {
    prop_oneof![
        Just(RoomOrder::Recent),
        Just(RoomOrder::Name),
        Just(RoomOrder::Space)
    ]
}

/// What happens next in a run.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// The user asks for an order, or for the usual one; the account will
    /// accept it or not.
    Press(Option<RoomOrder>, bool),
    /// The account carries out the oldest change it has not.
    CarryOut,
    /// The account reports for a reason of its own.
    Report,
    /// An answer arrives, not always the oldest.
    HearAnswer(usize),
    /// The oldest report arrives.
    HearReport,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (proptest::option::weighted(0.7, order()), proptest::bool::weighted(0.7))
            .prop_map(|(wanted, accepted)| Step::Press(wanted, accepted)),
        3 => Just(Step::CarryOut),
        1 => Just(Step::Report),
        3 => (0..4_usize).prop_map(Step::HearAnswer),
        3 => Just(Step::HearReport),
    ]
}

/// The account, the interface's state of the space, and what is on its way
/// between them.
struct Run {
    space: SpaceOrder,
    usual: RoomOrder,
    /// What decides over every own value, if anything does.
    decides: Option<RoomOrder>,
    /// The value the account holds.
    own: Option<RoomOrder>,
    asked: VecDeque<(u64, Option<RoomOrder>, bool)>,
    answers: Vec<(u64, bool)>,
    reports: VecDeque<(Option<RoomOrder>, Option<RoomOrder>)>,
    /// The newest change: its ticket, what it asked for, whether it is
    /// accepted.
    newest: Option<(u64, Option<RoomOrder>, bool)>,
    accepted: usize,
    said: usize,
}

impl Run {
    fn applies(&self) -> RoomOrder {
        self.decides.or(self.own).unwrap_or(self.usual)
    }

    fn take(&mut self, step: Step) -> Result<(), TestCaseError> {
        match step {
            Step::Press(wanted, accepted) => {
                let ticket = self.space.press(wanted);
                self.asked.push_back((ticket, wanted, accepted));
                self.newest = Some((ticket, wanted, accepted));
            }
            Step::CarryOut => {
                if let Some((ticket, wanted, accepted)) = self.asked.pop_front() {
                    if accepted {
                        self.own = wanted;
                        self.accepted += usize::from(wanted.is_some());
                        self.reports.push_back((self.own, Some(self.applies())));
                    }
                    self.answers.push((ticket, accepted));
                }
            }
            Step::Report => self.reports.push_back((self.own, Some(self.applies()))),
            Step::HearAnswer(at) => {
                if !self.answers.is_empty() {
                    let (ticket, accepted) = self.answers.remove(at % self.answers.len());
                    let newest = self.newest.is_some_and(|(n, ..)| n == ticket);
                    let notice = self.space.answer(ticket, accepted);
                    prop_assert_eq!(notice == OrderNotice::Refused, newest && !accepted);
                    self.said += usize::from(notice == OrderNotice::Overruled);
                    if newest {
                        self.newest = None;
                    }
                }
            }
            Step::HearReport => {
                if let Some((own, applies)) = self.reports.pop_front() {
                    self.said += usize::from(self.space.report(own, applies));
                }
            }
        }
        // The newest change shows until its answer, whatever else arrives.
        if let Some((_, wanted, _)) = self.newest {
            prop_assert!(self.space.shown(self.usual) == wanted.unwrap_or(self.usual));
            prop_assert!(offers_usual(Some(&self.space)) == wanted.is_some());
        }
        Ok(())
    }
}

proptest! {
    /// SO-3 to SO-8: once everything has arrived the space shows what the
    /// account holds, and what decides over an own value was said at most
    /// once for each accepted change, and never where nothing does.
    #[test]
    fn the_space_ends_at_what_the_account_holds(
        usual in order(),
        decides in proptest::option::weighted(0.4, order()),
        first in proptest::option::of(order()),
        steps in proptest::collection::vec(step(), 0..40),
    ) {
        let mut run = Run {
            space: SpaceOrder::unknown(),
            usual,
            decides,
            own: first,
            asked: VecDeque::new(),
            answers: Vec::new(),
            reports: VecDeque::new(),
            newest: None,
            accepted: 0,
            said: 0,
        };
        run.take(Step::Report)?;
        for step in steps {
            run.take(step)?;
        }
        while !run.asked.is_empty() {
            run.take(Step::CarryOut)?;
        }
        while !run.answers.is_empty() || !run.reports.is_empty() {
            run.take(Step::HearAnswer(1))?;
            run.take(Step::HearReport)?;
        }
        prop_assert!(run.space.own() == run.own);
        prop_assert_eq!(offers_usual(Some(&run.space)), run.own.is_some());
        let shows = if run.own.is_some() { run.applies() } else { usual };
        prop_assert!(run.space.shown(usual) == shows);
        prop_assert!(run.said <= run.accepted);
        prop_assert!(decides.is_some() || run.said == 0);
    }
}
