// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::broadcast_queue`, which says when a
//! room's send queue takes a message of a broadcast and what the send comes
//! to (component 91 of verification.md, BQ-1 to BQ-8; D77), kept here because
//! the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by an agent that wrote neither the spec nor the proof and read
//! neither, nor the shell that calls the functions, from D231, D232 and the
//! prose of section 91, which each test quotes. The tables hold each function
//! to the prose over every small input. The random runs send a message
//! through a simulated queue, made after "What the library does" in section
//! 91, with a caller made after "When the shell asks", and judge by what the
//! room holds in the end. Tested here, verified in `kyubi-core`.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};

use kyubi_core::broadcast_queue::{
    Admission, End, Failure, Heard, Refusal, Settled, Step, Taken, Unsent, Waiting, admit, hear,
    look,
};
use proptest::prelude::*;
use proptest::test_runner::{RngSeed, TestRunner};

const BOTH: [bool; 2] = [false, true];

fn settle(unsent: Unsent, taken: Taken, running: bool) -> Settled {
    unsent.settle(taken, running)
}

/// Why a message was not sent, in this test's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    /// It failed itself.
    ItFailed,
    /// Another message failed.
    AnotherFailed,
    /// The queue is stopped.
    QueueStopped,
    /// The queue can no longer be heard.
    Unheard,
    /// Its time is over.
    TimeOver,
}

/// How a send ended, in this test's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    Sent,
    Cancelled,
    Failed(Why),
    StillQueued,
}

/// What a report or a look came to, in this test's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Says {
    Wait,
    Ended(Ended),
    /// To be taken out, with the reason `settle` gives once it is out.
    TakeOut(Why),
}

fn ended(end: &End) -> Ended {
    match end {
        End::Sent => Ended::Sent,
        End::Cancelled => Ended::Cancelled,
        End::StillQueued => Ended::StillQueued,
        End::Failed(removed) => Ended::Failed(match removed.why() {
            Failure::NotSent => Why::ItFailed,
            Failure::HeldUp => Why::AnotherFailed,
            Failure::Stopped => Why::QueueStopped,
            Failure::Lost => Why::Unheard,
            Failure::NoAnswer => Why::TimeOver,
        }),
    }
}

#[expect(
    clippy::panic,
    reason = "a helper of the tests, where a wrong end is a failure"
)]
fn says(step: Step) -> Says {
    match step {
        Step::Wait => Says::Wait,
        Step::Ended(end) => Says::Ended(ended(&end)),
        Step::TakeOut(unsent) => match ended(&settle(unsent, Taken::Out, true).end) {
            Ended::Failed(why) => Says::TakeOut(why),
            other => panic!("a message that was taken out is told as {other:?}"),
        },
    }
}

/// Every queue of up to four messages, each the broadcast's own or not and
/// failed for good or not.
fn queues() -> Vec<Vec<(bool, bool)>> {
    let mut all = vec![Vec::new()];
    let mut last = all.clone();
    for _ in 0..4 {
        let mut longer = Vec::new();
        for queue in &last {
            for own in BOTH {
                for failed in BOTH {
                    let mut queue = queue.clone();
                    queue.push((own, failed));
                    longer.push(queue);
                }
            }
        }
        all.extend(longer.iter().cloned());
        last = longer;
    }
    assert_eq!(all.len(), 1 + 4 + 16 + 64 + 256);
    all
}

fn waiting(queue: &[(bool, bool)]) -> Vec<Waiting> {
    queue
        .iter()
        .map(|&(own, failed)| Waiting { own, failed })
        .collect()
}

/// Every report there is. The `match` has no wildcard, so a report that is
/// added to the core has to be added here.
fn reports() -> Vec<Heard> {
    let after = |last: Option<&Heard>| {
        let failed = |own, enabled| Heard::Failed { own, enabled };
        Some(match last {
            None => Heard::Sent { own: false },
            Some(Heard::Sent { own: false }) => Heard::Sent { own: true },
            Some(Heard::Sent { own: true }) => Heard::Cancelled { own: false },
            Some(Heard::Cancelled { own: false }) => Heard::Cancelled { own: true },
            Some(Heard::Cancelled { own: true }) => failed(false, false),
            Some(Heard::Failed {
                own: false,
                enabled: false,
            }) => failed(false, true),
            Some(Heard::Failed {
                own: false,
                enabled: true,
            }) => failed(true, false),
            Some(Heard::Failed {
                own: true,
                enabled: false,
            }) => failed(true, true),
            Some(Heard::Failed {
                own: true,
                enabled: true,
            }) => Heard::Other,
            Some(Heard::Other) => Heard::Lost,
            Some(Heard::Lost) => Heard::Elapsed,
            Some(Heard::Elapsed) => Heard::Stopping,
            Some(Heard::Stopping) => return None,
        })
    };
    let mut all: Vec<Heard> = Vec::new();
    while let Some(next) = after(all.last()) {
        all.push(next);
    }
    assert_eq!(all.len(), 12);
    all
}

/// "A queue that holds a message that failed for good refuses (`HeldUp`),
/// whether it runs or not and also when the user asks again [...]. Any other
/// queue takes the message while it runs. A stopped one is started exactly
/// when the user asks for the send again, and refuses (`Stopped`) otherwise"
/// (BQ-1).
#[test]
fn a_queue_takes_a_message_unless_it_is_held_up_or_stopped() {
    #[derive(Debug, PartialEq)]
    enum Answer {
        Take,
        StartAndTake,
        HeldUp,
        Stopped,
    }
    for queue in queues() {
        let held_up = queue.contains(&(true, true)) || queue.contains(&(false, true));
        for enabled in BOTH {
            for again in BOTH {
                let expected = match (held_up, enabled, again) {
                    (true, _, _) => Answer::HeldUp,
                    (false, true, _) => Answer::Take,
                    (false, false, true) => Answer::StartAndTake,
                    (false, false, false) => Answer::Stopped,
                };
                let answer = match admit(&waiting(&queue), enabled, again) {
                    Admission::Take => Answer::Take,
                    Admission::StartAndTake => Answer::StartAndTake,
                    Admission::Refused(Refusal::HeldUp) => Answer::HeldUp,
                    Admission::Refused(Refusal::Stopped) => Answer::Stopped,
                };
                assert_eq!(
                    answer, expected,
                    "(own, failed) {queue:?}, enabled {enabled}, again {again}"
                );
            }
        }
    }
}

/// What a report is to come to: "The send ends as sent or cancelled exactly
/// when the report says so of this message. The message is to be taken out
/// exactly when it failed, when another message failed, when the queue can no
/// longer be heard, and when its time is over, each with its own reason. When
/// its account stops, and only then, the send ends as one that may still go
/// [...]. For everything else the wait goes on" (BQ-2).
fn heard_as(heard: Heard) -> Says {
    match heard {
        Heard::Sent { own: true } => Says::Ended(Ended::Sent),
        Heard::Cancelled { own: true } => Says::Ended(Ended::Cancelled),
        Heard::Failed { own: true, .. } => Says::TakeOut(Why::ItFailed),
        Heard::Failed { own: false, .. } => Says::TakeOut(Why::AnotherFailed),
        Heard::Lost => Says::TakeOut(Why::Unheard),
        Heard::Elapsed => Says::TakeOut(Why::TimeOver),
        Heard::Stopping => Says::Ended(Ended::StillQueued),
        Heard::Sent { own: false } | Heard::Cancelled { own: false } | Heard::Other => Says::Wait,
    }
}

/// A report in words, for a failed assertion.
fn report_says(heard: Heard) -> String {
    match heard {
        Heard::Sent { own } => format!("sent, own {own}"),
        Heard::Cancelled { own } => format!("cancelled, own {own}"),
        Heard::Failed { own, enabled } => format!("failed, own {own}, enabled {enabled}"),
        Heard::Other => "another report".to_owned(),
        Heard::Lost => "lost".to_owned(),
        Heard::Elapsed => "elapsed".to_owned(),
        Heard::Stopping => "stopping".to_owned(),
    }
}

#[test]
fn a_report_ends_the_wait_only_when_it_concerns_the_message() {
    for heard in reports() {
        let (expected, words) = (heard_as(heard), report_says(heard));
        assert_eq!(says(hear(heard)), expected, "{words}");
    }
}

/// What a look is to come to: "While reports wait to be read the wait goes
/// on, whatever the queue holds. With none waiting, a message the queue no
/// longer holds was sent. One it holds is to be taken out because it failed
/// for good, else because another one did, else because the queue is stopped;
/// otherwise the wait goes on" (BQ-3).
fn seen_as(queue: &[(bool, bool)], enabled: bool, pending: bool) -> Says {
    let (own, others): (Vec<_>, Vec<_>) = queue.iter().partition(|(own, _)| *own);
    let any_failed = |messages: &[(bool, bool)]| messages.iter().any(|(_, failed)| *failed);
    if pending {
        Says::Wait
    } else if own.is_empty() {
        Says::Ended(Ended::Sent)
    } else if any_failed(&own) {
        Says::TakeOut(Why::ItFailed)
    } else if any_failed(&others) {
        Says::TakeOut(Why::AnotherFailed)
    } else if enabled {
        Says::Wait
    } else {
        Says::TakeOut(Why::QueueStopped)
    }
}

#[test]
fn a_look_tells_what_became_of_the_message() {
    for queue in queues() {
        for enabled in BOTH {
            for pending in BOTH {
                assert_eq!(
                    says(look(&waiting(&queue), enabled, pending)),
                    seen_as(&queue, enabled, pending),
                    "(own, failed) {queue:?}, enabled {enabled}, pending {pending}"
                );
            }
        }
    }
}

/// "The message failed, for the reason it was to be taken out for, exactly
/// when it was taken out; it was sent exactly when it was no longer there;
/// and it may still go exactly when the store refused" (BQ-4). "The queue is
/// started again exactly when the message itself failed, the queue was found
/// stopped as that was heard, the message was taken out, and its account is
/// still running then" (BQ-5), and "a failure that `look` finds never starts
/// the queue again" (Readings chosen).
#[test]
fn a_message_is_settled_by_the_queues_answer() {
    let mut settled = 0;
    let mut restarted = 0;
    // `make` gives the step again for each answer, as an `Unsent` is used up.
    let mut check = |make: &dyn Fn() -> Step, why: Why, stopped_by_it: bool, words: &str| {
        for running in BOTH {
            for (taken, expected, out) in [
                (Taken::Out, Ended::Failed(why), true),
                (Taken::Gone, Ended::Sent, false),
                (Taken::Refused, Ended::StillQueued, false),
            ] {
                let Step::TakeOut(unsent) = make() else {
                    panic!("not to be taken out: {words}");
                };
                let Settled { end, restart } = settle(unsent, taken, running);
                assert_eq!(ended(&end), expected, "{words}, running {running}");
                assert_eq!(
                    restart,
                    stopped_by_it && out && running,
                    "restart: {words}, {expected:?}, running {running}"
                );
                settled += 1;
                restarted += u32::from(restart);
            }
        }
    };
    for heard in reports() {
        if let Says::TakeOut(why) = heard_as(heard) {
            let stopped_by_it = matches!(
                heard,
                Heard::Failed {
                    own: true,
                    enabled: false
                }
            );
            let make = || hear(heard);
            check(&make, why, stopped_by_it, &report_says(heard));
        }
    }
    for queue in queues() {
        for enabled in BOTH {
            if let Says::TakeOut(why) = seen_as(&queue, enabled, false) {
                let make = || look(&waiting(&queue), enabled, false);
                let words = format!("(own, failed) {queue:?}, enabled {enabled}");
                check(&make, why, false, &words);
            }
        }
    }
    assert!(settled > 1000, "only {settled} were settled");
    assert_eq!(restarted, 1, "one report, one answer, a running account");
}

/// What may happen beside the send, between any two of its steps.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// Nothing more until the send's next step.
    Pause,
    /// The queue takes its first message to the homeserver.
    Begin,
    /// The homeserver takes the message that is on its way.
    Succeed,
    /// It fails with an error that stops the queue: a recoverable one, or one
    /// for good that the store refuses to mark.
    FailAndStop,
    /// It fails for good, is marked, and holds up what is behind it.
    FailForGood,
    /// The oldest report that is held back comes out.
    Publish,
    /// Reports that say nothing of any failure, all at once.
    Chatter(u8),
    /// The user writes an ordinary message.
    WriteAnother,
    /// The user drops the first ordinary message that failed for good.
    DropFailed,
    /// The user sends it again.
    RetryFailed,
    /// D320's timer, or the user, switches the queue on.
    SwitchOn,
    /// The user drops the broadcast's message in the room's timeline.
    CancelOwn,
    /// The store refuses to give messages back from now on, or does again.
    StoreRefuses(bool),
    /// The wait is over.
    TimeOver,
    /// The queue can no longer be heard.
    Lose,
    /// The account is told to stop.
    Stop,
    /// The actor of an account that was told to stop switches its queue off.
    SwitchOff,
}

/// Reports a receiver may fall behind by: fewer than the 32 of matrix-sdk, so
/// that short runs lose some.
const HELD: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Report {
    Sent(u32),
    Cancelled(u32),
    Failed(u32),
    Other,
}

enum Received {
    Nothing,
    Lagged,
    Report(Report),
}

#[derive(Clone, Copy)]
struct Message {
    id: u32,
    failed: bool,
    /// Taken back while its request was on its way: dropped if the request
    /// fails, redacted if the homeserver takes it.
    redact: bool,
}

/// A room's send queue, its homeserver, its user and its account.
struct World {
    queue: Vec<Message>,
    enabled: bool,
    /// The first message's request is on its way.
    on_way: bool,
    /// What has happened and is not reported yet.
    unreported: VecDeque<Report>,
    /// The receiver of the send under way.
    channel: VecDeque<Report>,
    lagged: bool,
    store_refuses: bool,
    time_over: bool,
    lost: bool,
    /// The account was told to stop.
    stopping: bool,
    next_id: u32,
    /// The broadcast's message of the try under way.
    own: Option<u32>,
    /// Whose failure stopped the queue, while it is stopped by one.
    stopped_by: Option<u32>,
    /// Every message whose failure ever stopped the queue.
    stoppers: Vec<u32>,
    /// What the homeserver took, and whether that is redacted.
    room: Vec<(u32, bool)>,
    cancelled_by_user: Vec<u32>,
}

impl World {
    fn new(others: &[bool], enabled: bool) -> Self {
        let mut world = Self {
            queue: Vec::new(),
            enabled,
            on_way: false,
            unreported: VecDeque::new(),
            channel: VecDeque::new(),
            lagged: false,
            store_refuses: false,
            time_over: false,
            lost: false,
            stopping: false,
            next_id: 0,
            own: None,
            stopped_by: None,
            stoppers: Vec::new(),
            room: Vec::new(),
            cancelled_by_user: Vec::new(),
        };
        for &failed in others {
            world.push();
            if let Some(last) = world.queue.last_mut() {
                last.failed = failed;
            }
        }
        world
    }

    fn push(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.queue.push(Message {
            id,
            failed: false,
            redact: false,
        });
        self.unreported.push_back(Report::Other);
        id
    }

    fn holds(&self, id: u32) -> bool {
        self.queue.iter().any(|message| message.id == id)
    }

    /// Whether the room has the message and keeps it.
    fn keeps(&self, id: u32) -> bool {
        self.room.contains(&(id, false))
    }

    /// The first message, no longer on its way, if it was.
    fn arrived(&mut self) -> Option<&mut Message> {
        if std::mem::take(&mut self.on_way) {
            self.queue.first_mut()
        } else {
            None
        }
    }

    fn publish(&mut self) {
        if let Some(report) = self.unreported.pop_front() {
            self.channel.push_back(report);
            if self.channel.len() > HELD {
                self.channel.pop_front();
                self.lagged = true;
            }
        }
    }

    fn receive(&mut self) -> Received {
        if std::mem::take(&mut self.lagged) {
            Received::Lagged
        } else {
            self.channel
                .pop_front()
                .map_or(Received::Nothing, Received::Report)
        }
    }

    /// `SendHandle::abort`, whoever calls it.
    fn abort(&mut self, id: u32) -> Taken {
        let Some(at) = self.queue.iter().position(|message| message.id == id) else {
            return Taken::Gone;
        };
        if self.store_refuses {
            return Taken::Refused;
        }
        if at == 0 && self.on_way {
            self.queue[at].redact = true;
        } else {
            self.queue.remove(at);
        }
        self.unreported.push_back(Report::Cancelled(id));
        Taken::Out
    }

    fn act(&mut self, act: Act) {
        let own = self.own;
        let failed_other = |message: &Message| message.failed && Some(message.id) != own;
        match act {
            Act::Pause => {}
            Act::Begin => {
                if !self.on_way {
                    self.queue.retain(|message| !message.redact);
                    self.on_way =
                        self.enabled && self.queue.first().is_some_and(|first| !first.failed);
                }
            }
            Act::Succeed => {
                if let Some(&mut Message { id, redact, .. }) = self.arrived() {
                    self.queue.remove(0);
                    self.room.push((id, redact));
                    self.unreported.push_back(Report::Sent(id));
                }
            }
            Act::FailAndStop => {
                if let Some(&mut Message { id, .. }) = self.arrived() {
                    self.enabled = false;
                    self.stopped_by = Some(id);
                    self.stoppers.push(id);
                    self.unreported.push_back(Report::Failed(id));
                }
            }
            Act::FailForGood => {
                if let Some(first) = self.arrived() {
                    first.failed = true;
                    let id = first.id;
                    self.unreported.push_back(Report::Failed(id));
                }
            }
            Act::Publish => self.publish(),
            Act::Chatter(reports) => {
                for _ in 0..reports {
                    self.unreported.push_back(Report::Other);
                }
                while !self.unreported.is_empty() {
                    self.publish();
                }
            }
            Act::WriteAnother => {
                self.push();
            }
            Act::DropFailed => {
                let first = self.queue.iter().find(|message| failed_other(message));
                if let Some(&Message { id, .. }) = first {
                    self.abort(id);
                }
            }
            Act::RetryFailed => {
                if let Some(message) = self.queue.iter_mut().find(|message| failed_other(message)) {
                    message.failed = false;
                }
            }
            Act::SwitchOn => {
                if !self.stopping {
                    self.enabled = true;
                    self.stopped_by = None;
                }
            }
            Act::CancelOwn => {
                if let Some(id) = own
                    && matches!(self.abort(id), Taken::Out)
                {
                    self.cancelled_by_user.push(id);
                }
            }
            Act::StoreRefuses(refuses) => self.store_refuses = refuses,
            Act::TimeOver => self.time_over = true,
            Act::Lose => self.lost = true,
            Act::Stop => self.stopping = true,
            Act::SwitchOff => {
                if self.stopping {
                    self.enabled = false;
                    self.stopped_by = None;
                }
            }
        }
    }

    /// The send starts the queue: "no queue is started after the stop".
    fn start(&mut self) {
        assert!(!self.stopping, "a queue was started after the stop");
        self.enabled = true;
        self.stopped_by = None;
    }

    /// The account's next start, where everything that still can go goes.
    fn send_the_rest(&mut self) {
        self.act(Act::Succeed);
        self.enabled = true;
        for message in &mut self.queue {
            message.failed = false;
        }
        while !self.queue.is_empty() {
            self.act(Act::Begin);
            self.act(Act::Succeed);
        }
    }
}

/// What a try of the broadcast came to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Told {
    /// The account had stopped before the message was queued.
    NotBegun,
    Refused,
    Ended(Ended),
}

/// How often each thing happened over all runs, so that a rule nothing
/// reached is not taken for one that held.
#[derive(Default)]
struct Seen(RefCell<BTreeMap<&'static str, u32>>);

impl Seen {
    fn note(&self, what: &'static str) {
        *self.0.borrow_mut().entry(what).or_default() += 1;
    }
}

/// One try: the caller of "When the shell asks", step by step, with the
/// script's next acts between any two of its steps. Its time is over when the
/// script is.
fn attempt(world: &mut World, again: bool, script: &[Act], seen: &Seen) -> Told {
    let mut script = script.iter();
    let mut time_passes = |world: &mut World| {
        loop {
            match script.next() {
                Some(Act::Pause) => break,
                Some(act) => world.act(*act),
                None => {
                    world.time_over = true;
                    break;
                }
            }
        }
    };
    let list = |world: &World, own: Option<u32>| -> Vec<Waiting> {
        let waits = |message: &Message| Waiting {
            own: Some(message.id) == own,
            failed: message.failed,
        };
        world.queue.iter().map(waits).collect()
    };
    world.own = None;
    world.time_over = false;
    world.lost = false;

    // 1. The library reads the queue and subscribes after it.
    let waits = list(world, None);
    time_passes(world);
    world.channel.clear();
    world.lagged = false;
    let enabled = world.enabled;
    time_passes(world);
    if world.stopping {
        return Told::NotBegun;
    }
    match admit(&waits, enabled, again) {
        Admission::Take => {}
        Admission::StartAndTake => {
            assert!(again, "only the user's retry starts a stopped queue");
            seen.note("started for a retry");
            world.start();
        }
        Admission::Refused(Refusal::HeldUp) => {
            seen.note("refused, held up");
            return Told::Refused;
        }
        Admission::Refused(Refusal::Stopped) => {
            seen.note("refused, stopped");
            return Told::Refused;
        }
    }
    let own = world.push();
    world.own = Some(own);

    // 4. It owes a look once the message is queued.
    let mut owes_a_look = true;
    // Whether the message's own failure, and nothing else, had stopped the
    // queue when that failure was heard.
    let mut stopped_by_it = false;
    let unsent = loop {
        time_passes(world);
        let over = world.stopping || world.lost || world.time_over;
        // 6. The stop is heard before any report that is still held.
        let step = if world.stopping {
            hear(Heard::Stopping)
        } else if world.lost {
            hear(Heard::Lost)
        } else if world.time_over {
            hear(Heard::Elapsed)
        } else {
            match world.receive() {
                // 2.
                Received::Report(report) => {
                    time_passes(world);
                    let enabled = world.enabled;
                    if world.stopping {
                        hear(Heard::Stopping)
                    } else {
                        stopped_by_it = report == Report::Failed(own)
                            && !enabled
                            && world.stopped_by == Some(own);
                        hear(match report {
                            Report::Sent(id) => Heard::Sent { own: id == own },
                            Report::Cancelled(id) => Heard::Cancelled { own: id == own },
                            Report::Failed(id) => Heard::Failed {
                                own: id == own,
                                enabled,
                            },
                            Report::Other => Heard::Other,
                        })
                    }
                }
                // 3.
                Received::Lagged => {
                    seen.note("reports missed");
                    owes_a_look = true;
                    continue;
                }
                Received::Nothing if owes_a_look => {
                    let waits = list(world, Some(own));
                    time_passes(world);
                    let enabled = world.enabled;
                    time_passes(world);
                    let pending = world.lagged || !world.channel.is_empty();
                    if world.stopping {
                        hear(Heard::Stopping)
                    } else {
                        if pending {
                            seen.note("a report came during a look");
                        }
                        owes_a_look = pending;
                        let step = look(&waits, enabled, pending);
                        if matches!(step, Step::Ended(End::Sent)) {
                            // "What was reported is heard before the queue is
                            // looked at" (Readings chosen).
                            assert!(
                                !world.channel.contains(&Report::Cancelled(own)),
                                "told as sent, with a report waiting that it was cancelled"
                            );
                            seen.note("sent, says a look");
                        }
                        step
                    }
                }
                Received::Nothing => continue,
            }
        };
        match step {
            // "It has an end once its time is over, the queue is lost or its
            // account stops" (BQ-6).
            Step::Wait => assert!(!over, "the wait goes on past its end"),
            Step::Ended(end) => {
                let end = ended(&end);
                assert!(
                    !matches!(end, Ended::Failed(_)),
                    "failed before it was taken out"
                );
                if end == Ended::StillQueued {
                    // "A send that ends by the stop leaves its message in the
                    // queue": there, unless it went or the user dropped it.
                    assert!(world.stopping, "only the stop ends a send like this");
                    assert!(
                        world.holds(own)
                            || world.keeps(own)
                            || world.cancelled_by_user.contains(&own),
                        "the stop took the message out"
                    );
                    seen.note("ended by the stop");
                }
                return Told::Ended(end);
            }
            Step::TakeOut(unsent) => break unsent,
        }
    };

    // 5. The queue goes on beside each of these steps, but not between the
    // last look at the account and the start.
    time_passes(world);
    let was_on_way = world.on_way && world.queue.first().is_some_and(|first| first.id == own);
    let taken = world.abort(own);
    let out = matches!(taken, Taken::Out);
    match taken {
        Taken::Out if was_on_way => seen.note("taken out on its way"),
        Taken::Out => seen.note("taken out"),
        Taken::Gone => seen.note("gone when it was to be taken out"),
        Taken::Refused => seen.note("the store refused"),
    }
    time_passes(world);
    let Settled { end, restart } = settle(unsent, taken, !world.stopping);
    if restart {
        // "Only the broadcast's own message stopped it" (D231).
        assert!(
            world.stoppers.contains(&own),
            "started a queue that the message had not stopped"
        );
        seen.note("started again");
        world.start();
    }
    if stopped_by_it && out {
        if world.stopping {
            seen.note("stopped before it was started again");
        } else {
            // "The queue would hold back the user's next ordinary one" (D231).
            assert!(world.enabled, "the message left its queue stopped");
        }
    }
    Told::Ended(ended(&end))
}

/// A whole broadcast to one room: "tries repeated where the end says the
/// message failed", then the account's next start.
fn broadcast(others: &[bool], enabled: bool, scripts: &[Vec<Act>], seen: &Seen) {
    let mut world = World::new(others, enabled);
    let mut tries = Vec::new();
    for (at, script) in scripts.iter().enumerate() {
        let told = attempt(&mut world, at > 0, script, seen);
        if let (Some(own), Told::Ended(end)) = (world.own, told) {
            // Already as it is told, not only in the end.
            assert!(
                end != Ended::Sent || world.keeps(own) || world.cancelled_by_user.contains(&own),
                "told as sent before the room had it"
            );
            tries.push((own, end));
        }
        match told {
            Told::Refused => {}
            Told::Ended(Ended::Failed(why)) => {
                seen.note(match why {
                    Why::ItFailed => "failed itself",
                    Why::AnotherFailed => "another failed",
                    Why::QueueStopped => "the queue was stopped",
                    Why::Unheard => "the queue was not heard",
                    Why::TimeOver => "its time was over",
                });
                // Out of the queue, unless its request is on its way or it
                // waits to be dropped.
                let mut left = world.queue.iter();
                assert!(
                    left.all(|message| message.redact || Some(message.id) != world.own),
                    "told as failed, and still queued"
                );
            }
            Told::NotBegun | Told::Ended(_) => break,
        }
    }
    world.send_the_rest();

    for (own, end) in &tries {
        let kept = world.keeps(*own);
        let cancelled = world.cancelled_by_user.contains(own);
        match end {
            // "A message said to be sent is with the homeserver" (BQ-7), but
            // for "one that somebody else took out in that moment, or whose
            // cancelling was among the missed reports" (Readings chosen).
            Ended::Sent => {
                assert!(kept || cancelled, "told as sent, and the room lacks it");
                seen.note(if kept {
                    "sent"
                } else {
                    "told as sent, dropped by the user"
                });
            }
            // "One said to have failed, or to be cancelled, is [...] in the
            // room at most to be redacted" (BQ-7).
            Ended::Failed(why) => {
                assert!(!kept, "told as failed ({why:?}), and the room keeps it");
                if world.room.contains(&(*own, true)) {
                    seen.note("failed, taken by the homeserver and redacted");
                }
            }
            Ended::Cancelled => {
                assert!(!kept, "told as cancelled, and the room keeps it");
                assert!(cancelled, "told as cancelled, and nobody did");
                seen.note("cancelled");
            }
            // "The message stays in the queue for the next start" (section 91).
            Ended::StillQueued => {
                assert!(kept || cancelled, "may still go, and never did");
                seen.note("still queued, sent later");
            }
        }
    }
    let kept = tries.iter().filter(|(own, _)| world.keeps(*own)).count();
    assert!(kept <= 1, "the room keeps the message {kept} times");
    if kept == 1 && tries.len() > 1 {
        seen.note("sent after a try that failed");
    }
}

/// The acts of the runs, each as often as its weight says. A run is drawn as
/// places in this list, which is much faster than a strategy for each act.
fn acts() -> Vec<Act> {
    let weighted = [
        (Act::Pause, 64),
        (Act::Begin, 24),
        (Act::Succeed, 14),
        (Act::FailAndStop, 8),
        (Act::FailForGood, 5),
        (Act::Publish, 24),
        (Act::Chatter(1), 1),
        (Act::Chatter(4), 1),
        (Act::Chatter(5), 1),
        (Act::WriteAnother, 3),
        (Act::DropFailed, 3),
        (Act::RetryFailed, 2),
        (Act::SwitchOn, 4),
        (Act::CancelOwn, 1),
        (Act::StoreRefuses(true), 1),
        (Act::StoreRefuses(false), 1),
        (Act::TimeOver, 1),
        (Act::Lose, 1),
        (Act::Stop, 2),
        (Act::SwitchOff, 3),
    ];
    weighted
        .iter()
        .flat_map(|&(act, weight)| std::iter::repeat_n(act, weight))
        .collect()
}

/// "The room keeps the message at most once, and has it when the user was
/// told so", "no queue is started after the stop" and "a send that ends by
/// the stop leaves its message in the queue" (Property tests in the shell),
/// over a queue that fails, stops, loses reports, holds some back, takes a
/// message out while its request is on its way and refuses to give messages
/// back. The seed is fixed, so every run is the same.
#[test]
fn a_room_keeps_a_broadcasts_message_once_and_the_user_is_told_so() {
    let mut config = ProptestConfig::with_cases(20_000);
    config.rng_seed = RngSeed::Fixed(91);
    config.failure_persistence = None;
    let acts = acts();
    let script = proptest::collection::vec(0..acts.len(), 0..80)
        .prop_map(move |places| places.iter().map(|at| acts[*at]).collect::<Vec<Act>>());
    let runs = (
        proptest::collection::vec(proptest::bool::weighted(0.2), 0..3),
        proptest::bool::weighted(0.8),
        proptest::collection::vec(script, 1..5),
    );
    let seen = Seen::default();
    let result = TestRunner::new(config).run(&runs, |(others, enabled, scripts)| {
        broadcast(&others, enabled, &scripts, &seen);
        Ok(())
    });
    if let Err(error) = result {
        panic!("{error}");
    }
    let seen = seen.0.borrow();
    for what in [
        "a report came during a look",
        "another failed",
        "cancelled",
        "ended by the stop",
        "failed itself",
        "failed, taken by the homeserver and redacted",
        "gone when it was to be taken out",
        "its time was over",
        "refused, held up",
        "refused, stopped",
        "reports missed",
        "sent",
        "sent after a try that failed",
        "sent, says a look",
        "started again",
        "started for a retry",
        "still queued, sent later",
        "stopped before it was started again",
        "taken out",
        "taken out on its way",
        "the queue was not heard",
        "the queue was stopped",
        "the store refused",
        "told as sent, dropped by the user",
    ] {
        let times = seen.get(what).copied().unwrap_or(0);
        assert!(times >= 5, "{what}: {times} times in all runs");
    }
}
