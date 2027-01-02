// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A library's warning or error that says the same thing again (D774).
//!
//! A library logs each failure where it happens: a message that can't be
//! decrypted, at every look at it. The first such record is written at once.
//! The ones after it that say the same, of the same account and room, are
//! held back and written as one more record with their number, in `repeated`,
//! and the `seconds` they took. `kyubi_core::log_repeat` decides when
//! (component 147): after ten seconds first, and at ever longer intervals
//! while it goes on.
//!
//! kyubi's own events are never held back: each says something that happened
//! once.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kyubi_core::log_repeat::{Due, Said, due, heard};
use kyubi_ui::logs::{FieldValue, LogRing, Record};

/// How many different records are followed at a time. One more is written as
/// if it were the first, so nothing is lost.
const MOST: usize = 512;

/// The SDK's name for a room in a span or a record.
pub(super) const ROOM_FIELD: &str = "room_id";

/// What makes two records the same.
type Key = blake3::Hash;

/// One record that is followed.
struct Followed {
    said: Said,
    /// The first that was held back since something was written, and when it
    /// came.
    first: Option<(Box<Record>, u64)>,
    /// When the last one came.
    last: u64,
}

#[derive(Default)]
struct State {
    followed: HashMap<Key, Followed>,
    ending: bool,
}

/// The records that are followed. Cheap to clone; all clones are one.
#[derive(Clone)]
pub(crate) struct Repeats {
    state: Arc<(Mutex<State>, Condvar)>,
    ring: LogRing,
    started: Instant,
}

/// The thread that says what was held back once it is due, for the end of
/// the process. It sleeps while nothing is held back.
pub(crate) struct Saying {
    repeats: Repeats,
    thread: Option<JoinHandle<()>>,
}

impl Repeats {
    pub(crate) fn new(ring: LogRing) -> Self {
        Self {
            state: Arc::default(),
            ring,
            started: Instant::now(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Milliseconds since the start of this run.
    fn now(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Writes `record`, or holds it back as one that came before.
    pub(super) fn push(&self, record: Record) {
        self.push_at(record, None);
    }

    /// [`Repeats::push`] at the time `at`, or now.
    fn push_at(&self, record: Record, at: Option<u64>) {
        let key = key_of(&record);
        let mut state = self.lock();
        // Read under the lock, so that no record comes before one that was
        // followed before it.
        let now = at.unwrap_or_else(|| self.now());
        if state.followed.len() >= MOST && !state.followed.contains_key(&key) {
            state
                .followed
                .retain(|_, followed| !matches!(due(followed.said, now), Due::Forget));
            if state.followed.len() >= MOST {
                drop(state);
                self.ring.push(record);
                return;
            }
        }
        let known = state.followed.remove(&key);
        let (said, write) = heard(known.as_ref().map(|followed| followed.said), now);
        let mut first = known.and_then(|followed| followed.first);
        let written = if write {
            Some(record)
        } else {
            if first.is_none() {
                first = Some((Box::new(record), now));
            }
            None
        };
        let wake = first.is_some() && said.held == 1;
        state.followed.insert(
            key,
            Followed {
                said,
                first,
                last: now,
            },
        );
        drop(state);
        if wake {
            self.state.1.notify_all();
        }
        if let Some(record) = written {
            self.ring.push(record);
        }
    }

    /// Writes the numbers that are due at `now`, or with `all` every one that
    /// is held back.
    fn say(&self, now: u64, all: bool) {
        let mut counts = Vec::new();
        self.lock().followed.retain(|_, followed| {
            let at = if all {
                now.max(followed.said.until)
            } else {
                now
            };
            match due(followed.said, at) {
                Due::Wait => true,
                Due::Forget => false,
                Due::Say(count, said) => {
                    followed.said = said;
                    if let Some((record, since)) = followed.first.take() {
                        counts.push(counted(*record, count, followed.last.saturating_sub(since)));
                    }
                    true
                }
            }
        });
        for record in counts {
            self.ring.push(record);
        }
    }

    /// Starts the thread that says what is due.
    ///
    /// # Errors
    ///
    /// When the system starts no thread.
    pub(crate) fn start(&self) -> std::io::Result<Saying> {
        let repeats = self.clone();
        let thread = std::thread::Builder::new()
            .name("kyubi-log-repeats".to_owned())
            .spawn(move || repeats.serve())?;
        Ok(Saying {
            repeats: self.clone(),
            thread: Some(thread),
        })
    }

    fn serve(&self) {
        let mut state = self.lock();
        while !state.ending {
            let next = state
                .followed
                .values()
                .filter(|followed| followed.said.held > 0)
                .map(|followed| followed.said.until)
                .min();
            let now = self.now();
            state = match next {
                None => self
                    .state
                    .1
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner),
                Some(until) if until > now => {
                    self.state
                        .1
                        .wait_timeout(state, Duration::from_millis(until - now))
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                Some(_) => {
                    drop(state);
                    self.say(now, false);
                    self.lock()
                }
            };
        }
    }
}

impl Saying {
    /// Says what is still held back. Called before the log files end.
    pub(crate) fn end(&mut self) {
        self.repeats.lock().ending = true;
        self.repeats.state.1.notify_all();
        if let Some(thread) = self.thread.take() {
            let _panicked = thread.join();
        }
        self.repeats.say(self.repeats.now(), true);
    }
}

/// `record`, said to have come `count` times over `ms`.
fn counted(mut record: Record, count: u64, ms: u64) -> Record {
    record.time_ms = super::now_ms();
    record
        .fields
        .push(("repeated".to_owned(), FieldValue::Uint(count)));
    record
        .fields
        .push(("seconds".to_owned(), FieldValue::Uint(ms / 1000)));
    record
}

/// What makes `record` the same as another: its level, its module, its own
/// fields, its account and its room. The spans say more, such as which message
/// it was about, which is what differs within a burst; so do the numbers that
/// [`counts`] leaves out.
fn key_of(record: &Record) -> Key {
    let mut hasher = blake3::Hasher::new();
    let mut add = |part: &str| {
        // With its length, so that two parts can't be read as another two.
        hasher.update(&part.len().to_le_bytes());
        hasher.update(part.as_bytes());
    };
    add(record.level);
    add(&record.target);
    add(&record.name);
    add(record.account().unwrap_or_default());
    let room = record.spans.iter().rev().find(|(n, _)| n == ROOM_FIELD);
    for (name, value) in record.fields.iter().chain(room) {
        add(name);
        match counts(name) {
            Counts::Whole => add(&value.to_json().to_string()),
            Counts::WithoutNumbers => add(&without_numbers(&value.to_json().to_string())),
            Counts::Nothing => {}
        }
    }
    hasher.finalize()
}

/// How much of a field's value tells one record from another.
enum Counts {
    Whole,
    /// Without the numbers in brackets.
    WithoutNumbers,
    Nothing,
}

/// What of the field `name` counts. Two fields of matrix-sdk 0.21.0 hold a
/// number that is another one each time the same thing happens: the place of
/// a message in its timeline (matrix-sdk-ui, `state_transaction.rs`), and the
/// place of a message in an Olm session (matrix-sdk-crypto, `olm/account.rs`,
/// `MissingMessageKey(3)`). The first record still shows it.
fn counts(name: &str) -> Counts {
    match name {
        "event_index" => Counts::Nothing,
        "errors_by_olm_session" => Counts::WithoutNumbers,
        _ => Counts::Whole,
    }
}

/// `text` without each number that stands alone in brackets.
fn without_numbers(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    for (at, part) in text.split('(').enumerate() {
        if at > 0 {
            kept.push('(');
        }
        let rest = part.trim_start_matches(|c: char| c.is_ascii_digit());
        kept.push_str(if rest.starts_with(')') { rest } else { part });
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(text: &str, room: &str) -> Record {
        Record {
            seq: 0,
            time_ms: 0,
            level: "warn",
            target: "matrix_sdk_crypto::machine".to_owned(),
            name: super::super::UNNAMED.to_owned(),
            spans: vec![
                (ROOM_FIELD.to_owned(), FieldValue::text(room)),
                ("event_id".to_owned(), FieldValue::text(text)),
            ],
            fields: vec![("message".to_owned(), FieldValue::text(text))],
        }
    }

    fn numbers(ring: &LogRing) -> Vec<(Option<u64>, Option<u64>)> {
        let of = |record: &Record, name: &str| {
            record.fields.iter().find_map(|(n, value)| match value {
                FieldValue::Uint(number) if n == name => Some(*number),
                _ => None,
            })
        };
        ring.since(0)
            .iter()
            .map(|r| (of(r, "repeated"), of(r, "seconds")))
            .collect()
    }

    /// D774: a burst is its first record and one with the number of the
    /// others, for each room of its own.
    #[test]
    fn a_burst_is_written_once_and_counted() {
        let ring = LogRing::default();
        let repeats = Repeats::new(ring.clone());
        for at in 0..58 {
            repeats.push_at(record("no key", "one"), Some(at * 100));
        }
        repeats.push_at(record("no key", "two"), Some(5_800));
        repeats.push_at(record("another", "one"), Some(5_800));
        repeats.say(9_999, false);
        assert_eq!(numbers(&ring), [(None, None); 3]);
        repeats.say(10_000, false);
        repeats.say(20_000, false);
        assert_eq!(
            numbers(&ring)[3..],
            [(Some(57), Some(5))],
            "no number for what came once"
        );
    }

    /// B1827: a number that differs each time makes no new record, and another
    /// session or another error does.
    #[test]
    fn a_number_that_differs_is_no_other_record() {
        let of = |name: &str, value: FieldValue| {
            let mut record = record("text", "one");
            record.fields.push((name.to_owned(), value));
            key_of(&record)
        };
        let place = |at| of("event_index", FieldValue::Uint(at));
        assert_eq!(place(216), place(218));
        let errors = |text: &str| of("errors_by_olm_session", FieldValue::text(text));
        let first = errors("[(<device::a1>, MissingMessageKey(2))]");
        assert_eq!(first, errors("[(<device::a1>, MissingMessageKey(10))]"));
        for other in [
            "[(<device::b2>, MissingMessageKey(2))]",
            "[(<device::a1>, InvalidMAC(MacError))]",
            "[(<device::a1>, MissingMessageKey(2)), (<device::b2>, MissingMessageKey(2))]",
        ] {
            assert_ne!(first, errors(other), "{other}");
        }
        assert_ne!(
            of("rooms", FieldValue::Uint(1)),
            of("rooms", FieldValue::Uint(2)),
            "any other number counts"
        );
    }

    /// D774: what goes on for long is said at ever longer intervals, and what
    /// stayed away for an hour after them is new again, though nothing asked
    /// for it meanwhile.
    #[test]
    fn what_goes_on_is_said_less_and_less() {
        let ring = LogRing::default();
        let repeats = Repeats::new(ring.clone());
        let minute = 60_000;
        for at in 0..120 {
            repeats.say(at * minute, false);
            repeats.push_at(record("no key", "one"), Some(at * minute));
        }
        let said = ring.since(0).len();
        assert!((5..=9).contains(&said), "{said} records in two hours");
        repeats.say(180 * minute, false);
        let before = ring.since(0).len();
        let counted: u64 = numbers(&ring).iter().map(|(n, _)| n.unwrap_or(1)).sum();
        assert_eq!(counted, 120, "none is lost");
        repeats.push_at(record("no key", "one"), Some(300 * minute));
        assert_eq!(ring.since(0).len(), before + 1);
        repeats.push_at(record("no key", "one"), Some(301 * minute));
        repeats.say(302 * minute, false);
        assert_eq!(
            numbers(&ring).get(before..),
            Some([(None, None); 2].as_slice()),
            "its window starts again at ten seconds"
        );
    }

    /// More different records than are followed are all written.
    #[test]
    fn too_many_to_follow_are_written() {
        let ring = LogRing::default();
        let repeats = Repeats::new(ring.clone());
        for at in 0..=MOST {
            repeats.push_at(record(&at.to_string(), "one"), Some(0));
        }
        repeats.push_at(record(&MOST.to_string(), "one"), Some(0));
        assert_eq!(ring.since(0).len(), MOST + 2);
        assert_eq!(repeats.lock().followed.len(), MOST);
    }

    /// The thread says a number by itself, and the end says what is left.
    #[test]
    fn the_end_says_what_is_held_back() {
        let ring = LogRing::default();
        let repeats = Repeats::new(ring.clone());
        let mut saying = repeats.start().expect("a thread");
        for _ in 0..3 {
            repeats.push(record("no key", "one"));
        }
        assert_eq!(numbers(&ring), [(None, None)]);
        saying.end();
        assert_eq!(numbers(&ring), [(None, None), (Some(2), Some(0))]);
    }
}
