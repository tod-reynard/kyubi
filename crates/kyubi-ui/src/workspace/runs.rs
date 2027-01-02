// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Successive messages of one person under one name (D264): which rows of a
//! panel's list have their sender's avatar, name and user ID, and which go
//! on where the same person's message above them stopped. And which messages
//! are marked as late, which have the date beside their time, and which
//! rules between days are drawn (D701).
//!
//! The core decides (`kyubi_core::message_heads`,
//! `kyubi_core::message_times`). This module gives it what each row shows
//! and keeps what it answered last for each list, since a row that gains or
//! loses its head or its rule changes its height, and a list keeps the
//! heights it measured.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::ListState;
use jiff::tz::TimeZone;
use kyubi_core::message_heads::{Message, Row, row_heads};
use kyubi_core::message_times::{self as times, Moment, RowTime, What, row_times};
use kyubi_matrix::account::rows::{Divider, RowContent, RowKey, RowThread, TimelineRow};

use super::id_words::id_halves;
use super::labels;

/// How a row stands in its list: among its sender's messages, and by its
/// time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Run {
    /// Whether it has its sender's avatar, name and user ID.
    pub(super) head: bool,
    /// Whether the next row drawn goes on under the same head.
    pub(super) goes_on: bool,
    /// Whether it is a message that is marked as late.
    pub(super) late: bool,
    /// Whether it is a message with the date beside its time.
    pub(super) dated: bool,
    /// Whether it is a rule between days that is drawn.
    pub(super) rule: bool,
}

impl Run {
    /// A row on its own.
    pub(super) const ALONE: Self = Self {
        head: true,
        goes_on: false,
        late: false,
        dated: false,
        rule: true,
    };
}

/// A time with its day in `zone`, where a calendar holds it.
fn moment(ms: u64, zone: &TimeZone) -> Option<Moment> {
    labels::day_number(ms, zone).map(|day| Moment { at: ms, day })
}

/// How the times of `rows` are drawn, where `drawn` says whether the panel
/// would draw anything for the row at a place and `reached` when a row's
/// message came in, where that is known and counts, by this device's clock
/// `now` and in `zone`.
fn times_of(
    rows: &[&TimelineRow],
    drawn: &[bool],
    reached: impl Fn(RowKey) -> Option<u64>,
    now: u64,
    zone: &TimeZone,
) -> Vec<RowTime> {
    // A sender whose ID is not known is taken to have a server of their own.
    let mut servers: HashMap<Result<&str, Option<u64>>, u64> = HashMap::new();
    let rows: Vec<times::Row> = rows
        .iter()
        .zip(drawn)
        .map(|(row, drawn)| times::Row {
            drawn: *drawn,
            what: match row.content {
                RowContent::Virtual(Divider::Day(at)) => {
                    moment(at, zone).map_or(What::Other, |at| What::Day(at.day))
                }
                RowContent::Virtual(_) => What::Other,
                _ => {
                    let id = row
                        .sender_id
                        .as_deref()
                        .or_else(|| row.named_by_id().then_some(row.sender_name.as_str()));
                    let server = id
                        .and_then(|id| id_halves(id).1.strip_prefix(':'))
                        .ok_or(row.sender.map(|sender| sender.0));
                    let next = u64::try_from(servers.len()).unwrap_or(u64::MAX);
                    What::Message(times::Message {
                        server: *servers.entry(server).or_insert(next),
                        sent: row.time.and_then(|at| moment(at, zone)),
                        reached: reached(row.key).and_then(|at| moment(at, zone)),
                    })
                }
            },
        })
        .collect();
    row_times(&rows, now)
}

/// What a row shows that ends a run above it or below it: whether it shows
/// a quote or is a thread's reply among the room's messages (`opens`), and
/// whether it shows a line about a thread (`closes`). Read from what the row
/// shows, whatever kind of message it is: a deleted or undecryptable root
/// has its thread's line too.
fn opens_closes(row: &TimelineRow) -> (bool, bool) {
    match row.thread {
        Some(RowThread::Reply { .. }) => (true, true),
        Some(RowThread::Root(_)) => (row.reply.is_some(), true),
        None => (row.reply.is_some(), false),
    }
}

/// How each row of a list stands in it, where `drawn` says whether the panel
/// draws anything for the row at a place, a rule between days as if it
/// needed one, `alone` whether the deleted message at a place stands by
/// itself, under its sender's name (D1033), `reached` when a row's message
/// came in ([`super::arrived::Arrived::reached`]), and `line` names the row
/// that the line "New messages" stands over, which ends a run above it.
pub(super) fn runs<'r>(
    rows: impl IntoIterator<Item = &'r TimelineRow>,
    line: Option<u64>,
    drawn: impl Fn(usize, &TimelineRow) -> bool,
    alone: impl Fn(usize) -> bool,
    reached: impl Fn(RowKey) -> Option<u64>,
) -> Vec<Run> {
    runs_at(
        rows,
        line,
        drawn,
        (alone, reached),
        labels::now(),
        &labels::system_zone(),
    )
}

/// [`runs`] by this device's clock `now` and in `zone`.
fn runs_at<'r>(
    rows: impl IntoIterator<Item = &'r TimelineRow>,
    line: Option<u64>,
    drawn: impl Fn(usize, &TimelineRow) -> bool,
    (alone, reached): (impl Fn(usize) -> bool, impl Fn(RowKey) -> Option<u64>),
    now: u64,
    zone: &TimeZone,
) -> Vec<Run> {
    let rows: Vec<&TimelineRow> = rows.into_iter().collect();
    let drawn: Vec<bool> = rows
        .iter()
        .enumerate()
        .map(|(at, r)| drawn(at, r))
        .collect();
    let times = times_of(&rows, &drawn, reached, now, zone);
    // A look is the name, the user ID and the avatar as they are drawn. A
    // change of the room is nobody's message (D1030): what follows it says
    // who wrote it.
    let mut looks = HashMap::new();
    let rows: Vec<Row> = rows
        .into_iter()
        .zip(drawn)
        .zip(&times)
        .enumerate()
        .map(|(at, ((row, drawn), time))| {
            let next = u64::try_from(looks.len()).unwrap_or(u64::MAX);
            let (opens, closes) = opens_closes(row);
            let day = matches!(row.content, RowContent::Virtual(Divider::Day(_)));
            Row {
                drawn: drawn && (time.rule || !day),
                message: row
                    .sender
                    .filter(|_| match &row.content {
                        RowContent::Virtual(_) => false,
                        RowContent::Change(change) => change.is_deleted_message() && alone(at),
                        _ => true,
                    })
                    .map(|sender| Message {
                        sender: sender.0,
                        look: *looks
                            .entry((
                                row.sender_name.as_str(),
                                row.sender_id.as_deref(),
                                row.face.avatar.map(|avatar| avatar.0),
                                row.face.seed,
                            ))
                            .or_insert(next),
                        sent_at: row.time,
                        // A late message has its time in sight.
                        opens: opens || time.late || line == Some(row.key.0),
                        closes,
                    }),
            }
        })
        .collect();
    let heads = row_heads(&rows);
    let mut below = false;
    let mut runs: Vec<Run> = rows
        .iter()
        .zip(heads)
        .zip(times)
        .rev()
        .map(|((row, head), time)| {
            let run = Run {
                head,
                goes_on: row.drawn && below,
                late: time.late,
                dated: time.dated,
                rule: time.rule,
            };
            if row.drawn {
                below = !head;
            }
            run
        })
        .collect();
    runs.reverse();
    runs
}

/// The runs a list's rows were last drawn by, by the rows' keys.
#[derive(Default)]
pub(super) struct LastRuns(RefCell<Vec<(u64, Run)>>);

impl LastRuns {
    /// Whether the row `key` was last drawn as a message that arrived late.
    pub(super) fn late(&self, key: RowKey) -> bool {
        let last = self.0.borrow();
        last.iter().any(|(row, run)| *row == key.0 && run.late)
    }

    /// Has `list` measure again each row that stands otherwise in `runs`
    /// than when it was last drawn. A row that was not there then has no
    /// height yet.
    pub(super) fn settle<'r>(
        &self,
        list: &ListState,
        rows: impl IntoIterator<Item = &'r TimelineRow>,
        runs: &[Run],
    ) {
        let now: Vec<(u64, Run)> = rows
            .into_iter()
            .map(|row| row.key.0)
            .zip(runs.iter().copied())
            .collect();
        let mut last = self.0.borrow_mut();
        if *last == now {
            return;
        }
        let before: HashMap<u64, Run> = last.drain(..).collect();
        for (at, (key, run)) in now.iter().enumerate() {
            if before.get(key).is_some_and(|then| then != run) {
                list.remeasure_items(at..at + 1);
            }
        }
        *last = now;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kyubi_matrix::account::avatars::AvatarKey;
    use kyubi_matrix::account::changes::{Change, Deleter, What};
    use kyubi_matrix::account::rows::{
        Divider, ReplyPreview, RootSummary, RowKey, SentAs, UserKey,
    };
    use kyubi_matrix::account::threads::ThreadKey;
    use proptest::prelude::*;

    use super::*;
    use crate::workspace::view_tests::message_row;

    /// A message by person 1, `minute` minutes in.
    fn said(minute: u64) -> TimelineRow {
        TimelineRow {
            sender: Some(UserKey(1)),
            time: Some(minute * 60_000),
            ..message_row(minute, false)
        }
    }

    fn inline() -> RowThread {
        RowThread::Reply {
            thread: ThreadKey(7),
        }
    }

    fn rooted() -> RowThread {
        RowThread::Root(Arc::new(RootSummary {
            thread: ThreadKey(7),
            replies: 1,
            latest: None,
            info: None,
        }))
    }

    fn preview() -> Arc<ReplyPreview> {
        Arc::new(ReplyPreview::default())
    }

    /// Whether each of `rows` has a head, where all of them are drawn.
    fn heads(rows: &[TimelineRow]) -> Vec<bool> {
        runs(rows, None, |_, _| true, |_| true, |_| None)
            .iter()
            .map(|run| run.head)
            .collect()
    }

    /// The two facts of every case of a quote and a place in a thread, also
    /// of a message that was deleted or could not be decrypted, whose thread
    /// the SDK can know all the same.
    #[test]
    fn a_quote_opens_and_a_thread_s_line_closes() {
        for content in [
            RowContent::Undecryptable,
            RowContent::Message {
                body: "words".to_owned(),
                sent_as: SentAs::Text,
            },
        ] {
            for (quote, thread, facts) in [
                (false, None, (false, false)),
                (true, None, (true, false)),
                (false, Some(rooted()), (false, true)),
                (true, Some(rooted()), (true, true)),
                (false, Some(inline()), (true, true)),
                (true, Some(inline()), (true, true)),
            ] {
                let row = TimelineRow {
                    content: content.clone(),
                    reply: quote.then(preview),
                    thread: thread.clone(),
                    ..said(1)
                };
                assert_eq!(opens_closes(&row), facts, "{quote} {thread:?}");
            }
        }
    }

    /// A person is named again after another person, after a change of name,
    /// ID or avatar, and where the sender or the time is not known.
    #[test]
    fn whoever_looks_otherwise_is_named() {
        let changed: [fn(&mut TimelineRow); 6] = [
            |row| row.sender = Some(UserKey(2)),
            |row| row.sender_name = "Dave".to_owned(),
            |row| row.sender_id = Some("@carol:example.org".to_owned()),
            |row| row.face.avatar = Some(AvatarKey(3)),
            |row| row.sender = None,
            |row| row.time = None,
        ];
        assert_eq!(heads(&[said(1), said(2), said(3)]), [true, false, false]);
        for (case, change) in changed.into_iter().enumerate() {
            let mut other = said(2);
            change(&mut other);
            assert_eq!(heads(&[said(1), other, said(3)]), [true; 3], "case {case}");
        }
    }

    /// A row nothing is drawn for stands between no two messages, and the
    /// row above it is told that the next one goes on.
    #[test]
    fn an_undrawn_row_parts_nobody() {
        let mut between = said(2);
        between.sender = Some(UserKey(2));
        let rows = [said(1), between, said(3), said(9)];
        let runs = runs(
            &rows,
            None,
            |_, row| row.key != RowKey(2),
            |_| true,
            |_| None,
        );
        let run = |head, goes_on| Run {
            head,
            goes_on,
            rule: false,
            ..Run::ALONE
        };
        assert_eq!(runs[0], run(true, true));
        assert_eq!(runs[2], run(false, false));
        assert_eq!(runs[3], run(true, false));
    }

    /// D701, over rows as the shell gives them: a message a day late has its
    /// date, its mark and a head, and the rules of its day and of the one
    /// after it are not drawn; one late on the same day has the mark alone;
    /// and a homeserver whose clock is ahead makes nobody late in a list of
    /// three.
    #[test]
    fn a_late_message_is_told_apart() {
        const HOUR: u64 = 60 * 60 * 1000;
        const DAY: u64 = 24 * HOUR;
        let now = 100 * DAY;
        let said = |key: u64, at: u64, id: &str| TimelineRow {
            sender: Some(UserKey(id.len() as u64)),
            sender_name: "Mika".to_owned(),
            sender_id: Some(id.to_owned()),
            time: Some(at),
            ..message_row(key, false)
        };
        let day = |key: u64, at: u64| {
            let mut row = message_row(key, false);
            row.content = RowContent::Virtual(Divider::Day(at));
            row
        };
        let told = |rows: &[TimelineRow]| -> Vec<Run> {
            runs_at(
                rows,
                None,
                |_, _| true,
                (|_| true, |_| None),
                now,
                &TimeZone::UTC,
            )
        };
        let noon = 50 * DAY + 12 * HOUR;
        let answers = told(&[
            day(1, noon),
            said(2, noon, "@a:one.example"),
            day(3, noon - DAY),
            said(4, noon - DAY, "@a:one.example"),
            day(5, noon),
            said(6, noon + 1, "@bb:two.example"),
            said(7, noon - HOUR, "@bb:two.example"),
        ]);
        let of = |f: fn(&Run) -> bool| -> Vec<u64> {
            let told = answers.iter().zip(1..).filter(|(run, _)| f(run));
            told.map(|(_, key)| key).collect()
        };
        assert_eq!(of(|run| run.late), [4, 7]);
        assert_eq!(of(|run| run.dated), [4]);
        assert_eq!(of(|run| run.rule), [1]);
        assert!(answers[3].head && answers[6].head);

        let ahead = |third: &str| {
            let rows = [
                said(1, noon + HOUR, "@a:one.example"),
                said(2, noon, "@bb:two.example"),
                said(3, noon + 1, third),
            ];
            told(&rows).iter().map(|run| run.late).collect::<Vec<_>>()
        };
        assert_eq!(ahead("@ccc:three.example"), [false; 3]);
        // Of two, nobody can say whose clock is wrong.
        assert_eq!(ahead("@ccc:two.example"), [false, true, true]);
    }

    /// A change of the room, whoever made it, is nobody's message: what
    /// follows it says who wrote it, unless the change is hidden (D1030).
    #[test]
    fn a_change_of_the_room_parts_a_person_s_messages() {
        let mut change = said(2);
        change.content = RowContent::Change(Arc::new(Change {
            event_type: Arc::from("m.room.topic"),
            known: true,
            what: What::Other,
            guarded: false,
        }));
        let rows = [said(1), change, said(3)];
        assert_eq!(heads(&rows), [true; 3]);
        let hidden = runs(&rows, None, |at, _| at != 1, |_| true, |_| None);
        assert!(!hidden[2].head);
    }

    /// A deleted message that stands by itself is its sender's as it was
    /// before; in a run of changes it is nobody's (D1033).
    #[test]
    fn a_deleted_message_stays_under_its_sender_s_name() {
        let mut deleted = said(2);
        deleted.content = RowContent::Change(Arc::new(Change {
            event_type: Arc::from("m.room.redaction"),
            known: true,
            what: What::Message {
                by: Deleter::Author,
                reason: None,
            },
            guarded: false,
        }));
        let rows = [said(1), deleted, said(3)];
        assert_eq!(heads(&rows), [true, false, false]);
        let folded = runs(&rows, None, |_, _| true, |_| false, |_| None);
        assert!(folded.iter().all(|run| run.head));
    }

    /// Five minutes, as D264 has them.
    const FIVE_MINUTES: u64 = 5 * 60 * 1_000;

    /// Any row of a list, and whether the panel draws it: a day's rule, or a
    /// message by one of two people, one of whom has changed their name,
    /// sent around the ends of five minutes, with or without a quote and a
    /// place in a thread.
    fn any_row() -> impl Strategy<Value = (TimelineRow, bool)> {
        let sent = prop::sample::select(vec![
            None,
            Some(0),
            Some(1),
            Some(FIVE_MINUTES),
            Some(FIVE_MINUTES + 1),
            Some(2 * FIVE_MINUTES),
            Some(u64::MAX),
        ]);
        let who = prop::sample::select(vec![
            None,
            Some((1, "Ann")),
            Some((1, "Ann")),
            Some((1, "Anna")),
            Some((2, "Ann")),
        ]);
        let thread = prop::sample::select(vec![None, None, None, Some(true), Some(false)]);
        let often = prop::bool::weighted;
        (who, sent, often(0.2), thread, often(0.1), often(0.8)).prop_map(
            |(who, time, quote, thread, rule, drawn)| {
                let mut row = message_row(1, false);
                row.sender = who.map(|(key, _)| UserKey(key));
                row.sender_name = who.map_or("", |(_, name)| name).to_owned();
                row.time = time;
                row.reply = quote.then(preview);
                row.thread = thread.map(|root| if root { rooted() } else { inline() });
                if rule {
                    row.content = RowContent::Virtual(Divider::Day(0));
                }
                (row, drawn)
            },
        )
    }

    /// Whether message `at` goes without a head, read off D264's sentences
    /// one by one.
    fn goes_on(rows: &[(TimelineRow, bool)], at: usize) -> bool {
        let message = |row: &TimelineRow| !matches!(row.content, RowContent::Virtual(_));
        let (row, drawn) = &rows[at];
        let Some((above, _)) = rows[..at].iter().rfind(|(_, drawn)| *drawn) else {
            return false;
        };
        let near = match (above.time, row.time) {
            (Some(one), Some(other)) => one.abs_diff(other) <= FIVE_MINUTES,
            _ => false,
        };
        *drawn
            && message(row)
            && message(above)
            && row.sender.is_some()
            && row.sender == above.sender
            && row.sender_name == above.sender_name
            && near
            && row.reply.is_none()
            && !matches!(row.thread, Some(RowThread::Reply { .. }))
            && above.thread.is_none()
    }

    proptest! {
        /// The second check of `kyubi_core::message_heads` (component 94,
        /// MH-1 to MH-6; D77), by the shell's implementer, neither Verus
        /// role: every list of rows as the shell gives them, against D264
        /// read sentence by sentence; and for whoever reads upwards from a
        /// message without a head, the first head names its sender. A
        /// message that is marked as late has a head, and a rule that D701
        /// takes out parts nobody.
        #[test]
        fn heads_are_as_the_design_says(rows in prop::collection::vec(any_row(), 0..12)) {
            let answers = runs(rows.iter().map(|(row, _)| row), None, |at, _| rows[at].1, |_| true, |_| None);
            prop_assert_eq!(answers.len(), rows.len());
            let rows: Vec<(TimelineRow, bool)> = rows
                .into_iter()
                .zip(&answers)
                .map(|((row, drawn), run)| {
                    let rule = matches!(row.content, RowContent::Virtual(_));
                    (row, drawn && (run.rule || !rule))
                })
                .collect();
            for (at, run) in answers.iter().enumerate() {
                prop_assert_eq!(run.head, run.late || !goes_on(&rows, at), "row {}", at);
                let next = (at + 1..rows.len()).find(|next| rows[*next].1);
                let below = next.is_some_and(|next| !answers[next].head);
                prop_assert_eq!(run.goes_on, rows[at].1 && below, "under row {}", at);
                if !run.head {
                    let head = (0..at).rfind(|up| rows[*up].1 && answers[*up].head);
                    let head = &rows[head.expect("a head above it")].0;
                    prop_assert_eq!(head.sender, rows[at].0.sender);
                    prop_assert_eq!(&head.sender_name, &rows[at].0.sender_name);
                }
            }
        }
    }
}
