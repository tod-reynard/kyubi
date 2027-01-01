// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The live-region announcer
//! ([ui-and-keyboard.md, Accessibility](../../../../docs/ui-and-keyboard.md#accessibility);
//! [verification.md §34](../../../../docs/verification.md#34-announcements)).
//!
//! What it writes is two [`LiveRegion`]s (D25): `kyubi.announcer`, polite,
//! for messages, and `kyubi.announcer.failures`, assertive. Each keeps its
//! own text, since a message that comes in the same frame as a failure
//! would otherwise take its place before a screen reader heard of it.
//!
//! What it says, when, and how politely is the core's decision:
//! `kyubi_core::announce::Announcer::step` takes the focused panel's
//! context, an event and a monotonic clock, and answers what to say and in
//! how many milliseconds to step again (AN-1 to AN-8). The workspace steps
//! it on each new message in a timeline, whenever the focus moves, and when
//! the wake time passes. Which rows of a batch of timeline changes are new
//! messages is the core's answer too: `kyubi_core::announce::new_messages`
//! (AN-9), and so are the sends that failed in one, in a room's timeline or
//! a thread's: `kyubi_core::announce::newly_failed` (AN-10). Each account
//! keeps a `kyubi_core::announce::TorWatch`, stepped with every state its
//! actor publishes, which says when it lost its Tor connection (AN-11). The
//! element writes only what the core returns.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eyeball_im::{Vector, VectorDiff};
use gpui::{Context, SharedString, Task};
use kyubi_core::account_state::AccountState;
use kyubi_core::announce::{
    Announcement, Announcer, CarriedRow, Focus, Heard, HeldRow, KeyMove, Politeness, RowDivider,
    RowOrigin, RowShows, SendRow, TorWatch, new_messages, newly_failed, politeness,
};
use kyubi_core::timeline_list::ListDiff;
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::rows::{Divider, RoomKey, RowContent, SendState, TimelineRow};
use kyubi_matrix::account::threads::ThreadEvent;

use super::{PanelKind, Workspace};
use crate::accounts::list_diff;
use crate::live_region::LiveRegion;

/// The announcer's `accessibility_id`.
const ANNOUNCER_ID: &str = "kyubi.announcer";

/// The `accessibility_id` of the region that says failures.
const FAILURES_ID: &str = "kyubi.announcer.failures";

/// The regions' labels while they have said nothing.
const EMPTY_LABEL: &str = "Announcements";
const NO_FAILURE_LABEL: &str = "Failures";

/// What a live region says.
#[derive(Default)]
struct Said {
    text: SharedString,
    /// Turned over by each announcement: see [`LiveRegion::again`].
    again: bool,
}

/// The announcer's state in the workspace.
pub(super) struct AnnouncerUi {
    /// The core's announcer; taken by each step and put back.
    announcer: Option<Announcer>,
    /// The clock's zero.
    started: Instant,
    /// The focus the core last saw.
    focus: Option<Focus>,
    /// What the polite region says now, and the assertive one.
    polite: Said,
    failure: Said,
    /// The last of the two, for the snapshot.
    last: SharedString,
    /// Each account's watch over its Tor connection (AN-11), by its place
    /// in the workspace. An account without one was never connected.
    tor: HashMap<usize, TorWatch>,
    /// The sender names of the messages heard, by account and sender key,
    /// for the text: the name the row itself shows.
    names: HashMap<(u64, u64), String>,
    /// The step the core asked for.
    wake: Option<Task<()>>,
}

impl Default for AnnouncerUi {
    fn default() -> Self {
        Self {
            announcer: Some(Announcer::start()),
            started: Instant::now(),
            focus: None,
            polite: Said::default(),
            failure: Said::default(),
            last: SharedString::default(),
            tor: HashMap::new(),
            names: HashMap::new(),
            wake: None,
        }
    }
}

impl AnnouncerUi {
    /// The text of an announcement, with the sender's name as the row
    /// shows it.
    fn text_of(&self, account: u64, announcement: &Announcement) -> String {
        match announcement {
            Announcement::Messages { count, sender } => {
                let name = sender.and_then(|s| self.names.get(&(account, s)));
                match (count, name) {
                    (1, Some(name)) => format!("New message from {name}"),
                    (n, Some(name)) => format!("{n} new messages from {name}"),
                    (1, None) => "1 new message".to_owned(),
                    (n, None) => format!("{n} new messages"),
                }
            }
            Announcement::SendFailed => "Message not sent".to_owned(),
            Announcement::TorLost => "Tor connection lost".to_owned(),
        }
    }

    /// The text said last, for the snapshot.
    pub(super) fn said(&self) -> Option<String> {
        (!self.last.is_empty()).then(|| self.last.to_string())
    }

    /// What the polite region holds, and the assertive one.
    #[cfg(test)]
    pub(super) fn regions(&self) -> [&str; 2] {
        [&self.polite.text, &self.failure.text]
    }
}

/// The rows a diff carries, in order.
pub(super) fn carried(diff: &VectorDiff<TimelineRow>) -> Vec<&TimelineRow> {
    match diff {
        VectorDiff::Append { values } | VectorDiff::Reset { values } => values.iter().collect(),
        VectorDiff::PushFront { value }
        | VectorDiff::PushBack { value }
        | VectorDiff::Insert { value, .. }
        | VectorDiff::Set { value, .. } => vec![value],
        VectorDiff::Clear
        | VectorDiff::PopFront
        | VectorDiff::PopBack
        | VectorDiff::Remove { .. }
        | VectorDiff::Truncate { .. } => Vec::new(),
    }
}

/// A send state as the core's `RowOrigin`, variant for variant.
fn row_origin(state: SendState) -> RowOrigin {
    match state {
        SendState::Remote => RowOrigin::Remote,
        SendState::Sending => RowOrigin::Sending,
        SendState::Sent => RowOrigin::Sent,
        SendState::Failed(_) => RowOrigin::Failed,
    }
}

/// A row the mirror held as the core's `new_messages` reads it: its key,
/// its send state and, for a virtual row, the divider it is, variant for
/// variant. Which held rows are anchors is the core's decision (AN-9).
fn held_row(row: &TimelineRow) -> HeldRow {
    HeldRow {
        key: row.key.0,
        origin: row_origin(row.send_state),
        divider: match &row.content {
            RowContent::Virtual(Divider::Day(_)) => Some(RowDivider::Day),
            RowContent::Virtual(Divider::ReadMarker) => Some(RowDivider::ReadMarker),
            RowContent::Virtual(Divider::Start) => Some(RowDivider::Start),
            RowContent::Message { .. }
            | RowContent::Undecryptable
            | RowContent::Other
            | RowContent::Typed { .. }
            | RowContent::OtherMessageLike { .. }
            | RowContent::Change(_)
            | RowContent::UnknownMsgType { .. } => None,
        },
    }
}

/// A row a batch carries as the core's `new_messages` reads it: the place
/// of the diff that carries it, its key, what it shows and where it comes
/// from, variant by variant.
fn carried_row(diff: usize, row: &TimelineRow) -> CarriedRow {
    CarriedRow {
        diff,
        key: row.key.0,
        shows: match &row.content {
            RowContent::Message { .. } => RowShows::Message,
            RowContent::Undecryptable => RowShows::Undecryptable,
            RowContent::Other => RowShows::Other,
            RowContent::Virtual(_) => RowShows::Virtual,
            RowContent::Typed { .. } => RowShows::Typed,
            RowContent::OtherMessageLike { .. } => RowShows::OtherMessageLike,
            RowContent::Change(_) => RowShows::OtherState,
            RowContent::UnknownMsgType { .. } => RowShows::UnknownMsgType,
        },
        own: row.own,
        origin: row_origin(row.send_state),
        sender: row.sender.map(|sender| sender.0),
    }
}

/// The new messages of a timeline event, which the announcer hears: the
/// rows the core's `new_messages` names (AN-9), from the rows the account
/// mirror held of the room's timeline before the batch (`timelines`, read
/// before the batch is applied; none where it holds no such timeline), the
/// batch's diffs, every row they carry and the batch's key moves. The
/// shell only converts: which held rows are anchors, where each row lands
/// and whether it was seen before are the core's. History is never among
/// the rows heard.
pub(super) fn added_rows(
    event: &AccountEvent,
    timelines: &HashMap<RoomKey, Vector<TimelineRow>>,
) -> Option<(RoomKey, Vec<TimelineRow>)> {
    let AccountEvent::Timeline {
        room,
        diffs,
        carried: moves,
    } = event
    else {
        return None;
    };
    let held: Vec<HeldRow> = timelines
        .get(room)
        .into_iter()
        .flat_map(Vector::iter)
        .map(held_row)
        .collect();
    let batch: Vec<ListDiff> = diffs.iter().map(list_diff).collect();
    let rows: Vec<(usize, &TimelineRow)> = diffs
        .iter()
        .enumerate()
        .flat_map(|(place, diff)| carried(diff).into_iter().map(move |row| (place, row)))
        .collect();
    let facts: Vec<CarriedRow> = rows
        .iter()
        .map(|(place, row)| carried_row(*place, row))
        .collect();
    let moved: Vec<KeyMove> = moves
        .iter()
        .map(|(from, to)| KeyMove {
            from: from.0,
            to: to.0,
        })
        .collect();
    let heard: Vec<TimelineRow> = new_messages(&held, &batch, &facts, &moved)
        .into_iter()
        .filter_map(|at| rows.get(at).map(|(_, row)| (*row).clone()))
        .collect();
    (!heard.is_empty()).then_some((*room, heard))
}

/// A row as the core's `newly_failed` reads it.
fn send_row(row: &TimelineRow) -> SendRow {
    SendRow {
        key: row.key.0,
        origin: row_origin(row.send_state),
    }
}

/// How many sends failed in one batch of changes to a timeline: the rows
/// the core's `newly_failed` names (AN-10), from the rows the mirror held
/// of it before the batch, none where it held no such timeline, and every
/// row the batch carries, in order.
fn failed_in(held: Option<&Vector<TimelineRow>>, diffs: &[VectorDiff<TimelineRow>]) -> usize {
    let held: Vec<SendRow> = held
        .into_iter()
        .flat_map(Vector::iter)
        .map(send_row)
        .collect();
    let batch: Vec<SendRow> = diffs.iter().flat_map(carried).map(send_row).collect();
    newly_failed(&held, &batch).len()
}

/// The account's number as the core's `Focus` and `Heard` carry it: its
/// place in the workspace, from 1.
fn account_number(account: usize) -> u64 {
    u64::try_from(account).map_or(u64::MAX, |a| a.saturating_add(1))
}

impl Workspace {
    /// The focused panel's context as the core reads it: its account, and
    /// its room when it is a timeline or a thread of one. A failed send and
    /// a lost Tor connection are heard for the account, whatever its panel
    /// shows (B344); a message only where its room is read.
    pub(super) fn announce_focus(&self) -> Option<Focus> {
        match self.panel_kind(self.layout.focused_panel()) {
            PanelKind::Timeline(account, room) | PanelKind::Thread(account, room, _) => {
                Some(Focus {
                    account: account_number(account),
                    room: Some(room.0),
                })
            }
            _ => {
                let account = self.panel_account(self.layout.focused_panel())?;
                Some(Focus {
                    account: account_number(account),
                    room: None,
                })
            }
        }
    }

    /// Steps the core's announcer with `event` and the focus now, says what
    /// it answers, and asks to be stepped again when it says.
    fn step_announcer(&mut self, event: Option<Heard>, cx: &mut Context<'_, Self>) {
        let focus = self.announce_focus();
        let now_ms =
            u64::try_from(self.announcer.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let Some(announcer) = self.announcer.announcer.take() else {
            return;
        };
        let stepped = announcer.step(focus, event, now_ms);
        self.announcer.announcer = Some(stepped.announcer);
        self.announcer.focus = focus;
        if let Some(say) = stepped.say {
            let account = focus.map_or(0, |f| f.account);
            let text: SharedString = self.announcer.text_of(account, &say).into();
            self.announcer.last = text.clone();
            let region = match politeness(say) {
                Politeness::Assertive => &mut self.announcer.failure,
                Politeness::Polite => &mut self.announcer.polite,
            };
            region.text = text;
            region.again = !region.again;
            cx.notify();
        }
        self.announcer.wake = stepped.wake_in_ms.map(|ms| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
                let _stepped = this.update(cx, |this, cx| this.step_announcer(None, cx));
            })
        });
    }

    /// Steps the announcer when the focus moved since its last step.
    pub(super) fn update_announcer(&mut self, cx: &mut Context<'_, Self>) {
        if self.announce_focus() != self.announcer.focus {
            self.step_announcer(None, cx);
        }
    }

    /// The new messages of `room`'s timeline in account `account`, as
    /// [`added_rows`] gave them: the core's announcer hears each.
    pub(super) fn heard_rows(
        &mut self,
        account: usize,
        room: RoomKey,
        added: &[TimelineRow],
        cx: &mut Context<'_, Self>,
    ) {
        let number = account_number(account);
        for row in added {
            // A new message has a sender (AN-9).
            let Some(sender) = row.sender else {
                continue;
            };
            self.announcer.names.insert(
                (number, sender.0),
                crate::accounts::sender_label(row).to_owned(),
            );
            self.step_announcer(
                Some(Heard::Message {
                    account: number,
                    room: room.0,
                    sender: sender.0,
                }),
                cx,
            );
        }
    }

    /// How many sends of the account at `account` failed in `event`, a
    /// change to a room's timeline or to an open thread's (AN-10), read
    /// before the event is applied to the mirror.
    pub(super) fn failed_sends(&self, account: usize, event: &AccountEvent) -> usize {
        match event {
            AccountEvent::Timeline { room, diffs, .. } => failed_in(
                self.accounts
                    .get(account)
                    .and_then(|a| a.timelines.get(room)),
                diffs,
            ),
            AccountEvent::Threads(ThreadEvent::Timeline {
                room,
                thread,
                diffs,
            }) => failed_in(self.threads.rows(account, *room, *thread), diffs),
            _ => 0,
        }
    }

    /// The core's announcer hears each of `failed` failed sends of the
    /// account.
    pub(super) fn heard_failed(
        &mut self,
        account: usize,
        failed: usize,
        cx: &mut Context<'_, Self>,
    ) {
        let account = account_number(account);
        for _ in 0..failed {
            self.step_announcer(Some(Heard::SendFailed { account }), cx);
        }
    }

    /// Steps the account's watch over its Tor connection with a state its
    /// actor published, and the core's announcer when it was lost (AN-11).
    pub(super) fn hear_tor(
        &mut self,
        account: usize,
        state: AccountState,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(policy) = self.accounts.get(account).map(|a| a.policy) else {
            return;
        };
        let watch = self
            .announcer
            .tor
            .get(&account)
            .copied()
            .unwrap_or_else(TorWatch::unconnected);
        let stepped = watch.step(policy, state);
        self.announcer.tor.insert(account, stepped.watch);
        if stepped.lost {
            let account = account_number(account);
            self.step_announcer(Some(Heard::TorLost { account }), cx);
        }
    }

    /// The live region of what may wait, always in the tree so a screen
    /// reader knows it.
    pub(super) fn render_announcer(&self) -> LiveRegion {
        let polite = &self.announcer.polite;
        LiveRegion::new(ANNOUNCER_ID, EMPTY_LABEL, polite.text.clone()).again(polite.again)
    }

    /// The live region of failures, always in the tree too.
    pub(super) fn render_failures(&self) -> LiveRegion {
        let failure = &self.announcer.failure;
        LiveRegion::new(FAILURES_ID, NO_FAILURE_LABEL, failure.text.clone())
            .assertive(true)
            .again(failure.again)
    }
}

#[cfg(test)]
mod tests {
    //! The conversion around the core's `new_messages` (AN-9), end to end:
    //! a timeline event and the mirror's rows in, the rows heard out. The
    //! expected rows are the design's (ui-and-keyboard.md, Live regions: a
    //! new message from someone else in a loaded timeline is announced;
    //! verification.md §34: history never is), placed where matrix-sdk-ui
    //! 0.20.0 puts a new event and the event cache's deduplication.

    use std::collections::HashMap;

    use eyeball_im::{Vector, VectorDiff};
    use kyubi_matrix::account::actor::AccountEvent;
    use kyubi_matrix::account::avatars::Face;
    use kyubi_matrix::account::rows::{
        Divider, RoomKey, RowContent, RowKey, SendFailure, SendState, SentAs, TimelineRow, UserKey,
    };

    use super::added_rows;

    const ROOM: RoomKey = RoomKey(3);

    fn row(key: u64, own: bool, send_state: SendState, content: RowContent) -> TimelineRow {
        TimelineRow {
            key: RowKey(key),
            sender: Some(UserKey(if own { 1 } else { 2 })),
            sender_name: if own { "Me" } else { "Alice" }.to_owned(),
            sender_id: Some(format!("@{}:example.org", if own { "me" } else { "alice" })),
            own,
            send_state,
            content,
            pool: None,
            source: None,
            pooled_html: None,
            fallback: None,
            poll: None,
            thread: None,
            pinned: false,
            time: None,
            face: Face::default(),
            mention: false,
            everyone: false,
            edited: false,
            reply: None,
            reactions: Vec::new(),
            readers: Vec::new(),
        }
    }

    /// A message from Alice, as the server gave it.
    fn message(key: u64) -> TimelineRow {
        row(
            key,
            false,
            SendState::Remote,
            RowContent::Message {
                body: format!("message {key}"),
                sent_as: SentAs::Text,
            },
        )
    }

    /// The account's own message, whose send failed.
    fn failed(key: u64) -> TimelineRow {
        row(
            key,
            true,
            SendState::Failed(SendFailure::Other),
            RowContent::Message {
                body: format!("unsent {key}"),
                sent_as: SentAs::Text,
            },
        )
    }

    /// A virtual row, which carries the server's send state.
    fn divider(key: u64, divider: Divider) -> TimelineRow {
        TimelineRow {
            sender: None,
            sender_name: String::new(),
            sender_id: None,
            ..row(key, false, SendState::Remote, RowContent::Virtual(divider))
        }
    }

    fn timelines(held: &[TimelineRow]) -> HashMap<RoomKey, Vector<TimelineRow>> {
        HashMap::from([(ROOM, held.iter().cloned().collect())])
    }

    /// The keys of the rows heard of `diffs`, with the key moves `carried`,
    /// over the mirror's rows `held`.
    fn heard(
        held: &[TimelineRow],
        diffs: Vec<VectorDiff<TimelineRow>>,
        carried: &[(u64, u64)],
    ) -> Vec<u64> {
        let event = AccountEvent::Timeline {
            room: ROOM,
            diffs,
            carried: carried
                .iter()
                .map(|(from, to)| (RowKey(*from), RowKey(*to)))
                .collect(),
        };
        added_rows(&event, &timelines(held)).map_or_else(Vec::new, |(room, rows)| {
            assert_eq!(room, ROOM);
            rows.iter().map(|row| row.key.0).collect()
        })
    }

    /// P-2: Alice's message arrives while a remote event is shown and the
    /// account's own message is failed. matrix-sdk-ui inserts it ahead of
    /// the echo, behind any date divider or read marker after the event.
    /// Heard.
    #[test]
    fn a_message_ahead_of_a_failed_echo_is_heard() {
        let insert = |index| {
            vec![VectorDiff::Insert {
                index,
                value: message(9),
            }]
        };
        assert_eq!(heard(&[message(1), failed(2)], insert(1), &[]), [9]);
        let with_dividers = [
            message(1),
            divider(3, Divider::Day(0)),
            divider(6, Divider::ReadMarker),
            failed(2),
        ];
        assert_eq!(heard(&with_dividers, insert(1), &[]), [9]);
        assert_eq!(heard(&with_dividers, insert(3), &[]), [9]);
    }

    /// The event cache's deduplication: a sync repeats the held event 5
    /// with a new one, which arrives as 5 removed, then 5 and 9 pushed at
    /// the back. Only 9 is new.
    #[test]
    fn a_known_message_moved_by_deduplication_is_not_heard() {
        let diffs = vec![
            VectorDiff::Remove { index: 1 },
            VectorDiff::PushBack { value: message(5) },
            VectorDiff::PushBack { value: message(9) },
        ];
        assert_eq!(heard(&[message(1), message(5)], diffs, &[]), [9]);
    }

    /// A sync that repeats an older event (9) and the one held event (5):
    /// 5 removed, then 9 and 5 pushed at the back. Both are history.
    #[test]
    fn a_sync_repeating_older_events_is_not_heard() {
        let diffs = vec![
            VectorDiff::Remove { index: 0 },
            VectorDiff::PushBack { value: message(9) },
            VectorDiff::PushBack { value: message(5) },
        ];
        assert_eq!(heard(&[message(5)], diffs, &[]), Vec::<u64>::new());
    }

    /// A key move carries the held event 5 to key 8: the event is still
    /// shown, so a message pushed after it is heard. The move's direction
    /// matters: read the other way round, 8 would stand for no event held.
    #[test]
    fn a_moved_event_still_counts_as_shown() {
        let diffs = || {
            vec![
                VectorDiff::Remove { index: 0 },
                VectorDiff::PushBack { value: message(8) },
                VectorDiff::PushBack { value: message(9) },
            ]
        };
        assert_eq!(heard(&[message(5)], diffs(), &[(5, 8)]), [9]);
        assert_eq!(heard(&[message(5)], diffs(), &[(8, 5)]), Vec::<u64>::new());
    }

    /// The timeline's start row stands for the room's first event: a
    /// message pushed after it alone is heard. A date divider alone is no
    /// event: the view is still loading.
    #[test]
    fn the_start_counts_as_shown_and_a_date_divider_does_not() {
        let push = || vec![VectorDiff::PushBack { value: message(9) }];
        assert_eq!(heard(&[divider(4, Divider::Start)], push(), &[]), [9]);
        assert_eq!(
            heard(&[divider(3, Divider::Day(0))], push(), &[]),
            Vec::<u64>::new()
        );
    }

    /// Q376's corner: a message pushed at the front of a date divider and
    /// a failed echo is where history lands too. Not heard; nor anything
    /// of a timeline the mirror does not hold, or of another event.
    #[test]
    fn nothing_is_heard_without_an_event_shown() {
        let none = Vec::<u64>::new();
        let front = vec![VectorDiff::PushFront { value: message(9) }];
        assert_eq!(
            heard(&[divider(3, Divider::Day(0)), failed(2)], front, &[]),
            none
        );
        let pushed = |room| AccountEvent::Timeline {
            room,
            diffs: vec![VectorDiff::PushBack { value: message(9) }],
            carried: Vec::new(),
        };
        assert!(added_rows(&pushed(ROOM), &HashMap::new()).is_none());
        assert!(added_rows(&pushed(RoomKey(4)), &timelines(&[message(1)])).is_none());
        // The same push into the held room is heard.
        assert!(added_rows(&pushed(ROOM), &timelines(&[message(1)])).is_some());
    }

    /// The account's own message, being sent.
    fn sending(key: u64) -> TimelineRow {
        TimelineRow {
            send_state: SendState::Sending,
            ..failed(key)
        }
    }

    /// How many sends failed in `diffs` over the mirror's rows `held`.
    fn failures(held: &[TimelineRow], diffs: &[VectorDiff<TimelineRow>]) -> usize {
        let held: Vector<TimelineRow> = held.iter().cloned().collect();
        super::failed_in(Some(&held), diffs)
    }

    /// AN-10 end to end: a send whose row turns failed is heard, one drawn
    /// again as failed is not, and neither is one that arrives failed, as a
    /// timeline's first load brings it.
    #[test]
    fn a_send_is_heard_when_it_fails_and_not_again() {
        let set = |index, value| VectorDiff::Set { index, value };
        let held = [message(1), sending(2)];
        assert_eq!(failures(&held, &[set(1, failed(2))]), 1);
        assert_eq!(failures(&[message(1), failed(2)], &[set(1, failed(2))]), 0);
        let load = [VectorDiff::Reset {
            values: [message(1), failed(2)].into_iter().collect(),
        }];
        assert_eq!(super::failed_in(None, &load), 0);
        // Two messages waiting for the same connection fail together.
        let both = [set(0, failed(2)), set(1, failed(3))];
        assert_eq!(failures(&[sending(2), sending(3)], &both), 2);
        // An echo that one batch brings and fails.
        let echo = [
            VectorDiff::PushBack { value: sending(4) },
            set(1, failed(4)),
        ];
        assert_eq!(failures(&[message(1)], &echo), 1);
    }
}
