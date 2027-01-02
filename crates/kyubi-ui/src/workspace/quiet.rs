// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Timed mutes, quiet hours and "Does this notify?" in the window
//! (D340 to D342), and how much a room notifies (D500 to D502;
//! [ui-and-keyboard.md, Quiet](../../../../docs/ui-and-keyboard.md#quiet)).
//!
//! The account's actor keeps its mutes and tells them
//! ([`AccountEvent::Mutes`]); the window mirrors them here. Whether one
//! holds, what quiet does to a notification and to the total in the window
//! title, and which reason a message or a room is silent for are
//! `kyubi_core::quiet`'s. This file reads the clock, asks, and carries the
//! answers out. `quiet/dialog.rs` draws the one dialog, which offers the
//! lengths of a mute or the levels or gives an answer, `quiet/levels.rs`
//! asks for a level and sets it, and `quiet/words.rs` puts the core's
//! reasons into words.
//!
//! The window notes the core's decision on every event the notifier is
//! handed ([`Workspace::decided`]), by the account and the event's number
//! in the profile, for as long as the window lives, as the notifier keeps
//! its records. "Does this notify?" gives that decision, even if a setting
//! changed since (D342).
//!
//! A mute ends by the wall clock. A timer looks again when the next one
//! ends and at least once every [`LOOK`], since a timer does not run while
//! the machine sleeps and the clock can be set.
//!
//! [`AccountEvent::Mutes`]: kyubi_matrix::account::actor::AccountEvent::Mutes

use std::collections::HashMap;
use std::time::Duration;

use gpui::{App, AppContext as _, Context, Entity, Task, Window};
use kyubi_core::account_state::sync_phase;
use kyubi_core::gate::SyncPhase;
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::levels::total_marks;
use kyubi_core::notify::{AccountCounts, NotifySettings, SharedEvent, badge_total};
use kyubi_core::quiet::{
    Length, LocalTime, MessageFacts, Mute, Outcome, QuietFacts, QuietHours, RoomCount, Weekday,
    counted_highlights, keep_outcome, mute_for, mute_holds, next_end, room_outlook, why_message,
};
use kyubi_core::taskbar::{RoomUnread, profile_total};
use kyubi_core::thread_rules::RoomBadge;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::levels::LEVEL;
use kyubi_matrix::account::quiet::{
    MessageNotifies, Mutes, QuietCommand, RoomNotifies, Shown, wall_clock,
};
use kyubi_matrix::account::rows::{Membership, RoomKey, RowKey};
use tokio::sync::oneshot::{self, error::RecvError};

use self::dialog::{Choice, Dialog, Run};
pub(super) use self::sign::sign_name;
pub(super) use self::words::level_name;
use super::staged::InPlace as _;
use super::{PanelKind, Workspace, labels, notifier};
use crate::settings_editor::EditorAction;
use crate::snapshot::QuietSnap;
use crate::views::ViewKind;

pub(super) mod dialog;
mod levels;
mod sign;
mod words;

#[cfg(test)]
#[path = "quiet_tests.rs"]
mod quiet_tests;

/// The actions about mutes and about what notifies (D340, D342).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain integers and words"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// How long a mute lasts.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum For {
        /// This many minutes.
        Minutes(u64),
        /// Until the next 08:00 by this computer's clock.
        Morning,
        /// Until it is taken off.
        Always,
    }

    /// Mute the room of the focused panel, or the one selected in the
    /// navigator, on this computer only: no desktop notification, and
    /// nothing in the window title's total. Without `length` it asks how
    /// long.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct Mute {
        /// The account to mute in place of a room, by its position on the
        /// rail from 1.
        #[serde(default)]
        pub account: Option<usize>,
        /// How long; none opens a dialog that asks.
        #[serde(default)]
        pub length: Option<For>,
    }

    /// Take a mute off before it ends.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct Unmute {
        /// The account, by its position on the rail from 1, in place of a
        /// room.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Say whether the selected message notified and why, or whether a new
    /// message in the room would notify now.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct Why {
        /// Ask about the room, also where a message is selected.
        #[serde(default)]
        pub room: bool,
    }

    /// A level a room or a space can be set to.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum LevelArg {
        /// None of its own: what its space, the account or the default says,
        /// whatever another app set for the room.
        Default,
        /// None of its own: what another app set for the room.
        OtherApp,
        /// Every message notifies.
        All,
        /// Mentions and keywords notify, and other messages leave a dot.
        Mentions,
        /// Mentions and keywords notify, and other messages leave no mark.
        Quiet,
        /// Nothing notifies or leaves a mark.
        Mute,
    }

    /// Ask how much the room of the focused panel, or the room or space
    /// selected in the navigator, notifies.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct Levels {
        /// Ask about the space whose tab the navigator shows instead.
        #[serde(default)]
        pub space: bool,
    }

    /// Set how much the room of the focused panel, or the room or space
    /// selected in the navigator, notifies.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct SetLevel {
        /// The level.
        pub level: LevelArg,
        /// Set it for the space whose tab the navigator shows instead.
        #[serde(default)]
        pub space: bool,
    }

    /// What a message to everyone in a room can count as (D506).
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum CountsArg {
        /// Nothing of its own: what its space, the account or the default
        /// says.
        Default,
        /// A mention, as one that names you.
        Mention,
        /// An ordinary message, which the level decides about.
        Message,
    }

    /// Set what a message to everyone (`@room`) counts as in the room of the
    /// focused panel, or the room or space selected in the navigator. One
    /// that also names you or holds a keyword is a mention either way.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = notifications)]
    pub struct SetRoomMentions {
        /// What it counts as; none for the other of the two than now.
        #[serde(default)]
        pub counts: Option<CountsArg>,
        /// Set it for the space whose tab the navigator shows instead.
        #[serde(default)]
        pub space: bool,
    }

    gpui::actions!(
        quiet_dialog,
        [
            /// Go to the dialog's next button.
            SelectNext,
            /// Go to the dialog's previous button.
            SelectPrev,
            /// Do what the dialog's selected button says.
            Confirm,
            /// Close the dialog and change nothing.
            Close,
        ]
    );
}

use actions::For;

/// How long the window goes without looking whether a mute has ended.
const LOOK: Duration = Duration::from_secs(60);

/// Said where the account's actor no longer answers.
const STOPPED: &str = "Refused: the account is not connected";

/// The hour that "until morning" means, 08:00 (D340).
const MORNING: i8 = 8;

/// What the window keeps of mutes and decisions.
#[derive(Default)]
pub(super) struct QuietUi {
    /// Each account's mutes, by its index, as its actor told them last.
    mutes: HashMap<usize, Mutes>,
    /// When the window last looked at them. Until the core's `next_end`
    /// after this time, no mute stops holding (QT-3).
    looked: u64,
    /// Looks again when the next mute ends.
    timer: Option<Task<()>>,
    /// What was decided about each event handed to the notifier, by the
    /// account's index and the profile's numbers of the room and the event.
    outcomes: HashMap<(usize, u64, u64), Outcome>,
    /// The open dialog.
    pub(super) dialog: Option<Entity<Dialog>>,
}

/// What a mute or a question is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Subject {
    /// The account's index.
    account: usize,
    /// The room, or none for the account itself.
    room: Option<RoomKey>,
}

/// A question that waits for its answer.
struct Asked {
    subject: Subject,
    /// What had the keys when it was asked.
    from: Option<gpui::FocusHandle>,
}

/// A clock a test sets: the wall clock's time when the executor's was at
/// its origin, so that the two go on together.
#[cfg(test)]
pub(super) struct TestClock {
    pub(super) wall: u64,
    pub(super) origin: std::time::Instant,
    pub(super) zone: jiff::tz::TimeZone,
}

#[cfg(test)]
impl gpui::Global for TestClock {}

/// Now by the wall clock, in milliseconds since the Unix epoch.
#[cfg_attr(
    not(test),
    expect(unused_variables, reason = "a test's clock is in it")
)]
pub(super) fn now(cx: &App) -> u64 {
    #[cfg(test)]
    if let Some(clock) = cx.try_global::<TestClock>() {
        let passed = cx
            .background_executor()
            .now()
            .saturating_duration_since(clock.origin);
        return clock.wall + u64::try_from(passed.as_millis()).unwrap_or(u64::MAX);
    }
    wall_clock()
}

/// This machine's time zone, for the clock's local time.
#[cfg_attr(not(test), expect(unused_variables, reason = "a test's zone is in it"))]
fn zone(cx: &App) -> jiff::tz::TimeZone {
    #[cfg(test)]
    if let Some(clock) = cx.try_global::<TestClock>() {
        return clock.zone.clone();
    }
    labels::system_zone()
}

/// The day and the minute `ms` is in `zone`; `None` where the zone is not
/// known (D341) or the time is outside jiff's calendar.
fn local_time(ms: u64, zone: &jiff::tz::TimeZone) -> Option<LocalTime> {
    if zone.is_unknown() {
        return None;
    }
    let at = jiff::Timestamp::from_millisecond(i64::try_from(ms).ok()?).ok()?;
    let t = zone.to_datetime(at);
    let minute = u16::try_from(t.hour()).ok()? * 60 + u16::try_from(t.minute()).ok()?;
    let day = match t.weekday() {
        jiff::civil::Weekday::Monday => Weekday::Monday,
        jiff::civil::Weekday::Tuesday => Weekday::Tuesday,
        jiff::civil::Weekday::Wednesday => Weekday::Wednesday,
        jiff::civil::Weekday::Thursday => Weekday::Thursday,
        jiff::civil::Weekday::Friday => Weekday::Friday,
        jiff::civil::Weekday::Saturday => Weekday::Saturday,
        jiff::civil::Weekday::Sunday => Weekday::Sunday,
    };
    Some(LocalTime { day, minute })
}

/// The next 08:00 after `ms` in `zone`, in milliseconds since the epoch:
/// today's before 08:00, else tomorrow's. `None` where the zone is not
/// known, since 08:00 would be some other hour then.
fn next_morning(ms: u64, zone: &jiff::tz::TimeZone) -> Option<u64> {
    if zone.is_unknown() {
        return None;
    }
    let at = jiff::Timestamp::from_millisecond(i64::try_from(ms).ok()?).ok()?;
    let local = zone.to_datetime(at);
    let date = if local.hour() < MORNING {
        local.date()
    } else {
        local.date().tomorrow().ok()?
    };
    let morning = zone.to_timestamp(date.at(MORNING, 0, 0, 0)).ok()?;
    u64::try_from(morning.as_millisecond()).ok()
}

/// How long `mute` lasts, in words.
fn until(mute: Mute, cx: &App) -> String {
    words::until(mute, now(cx), &zone(cx))
}

/// Quiet hours that are off: also those of a room whose settings could not
/// be read, for which the core answers "unknown" whatever they are.
pub(super) const NO_HOURS: QuietHours = QuietHours {
    on: false,
    from: 0,
    to: 0,
    days: [false; 7],
    whole_days: [false; 7],
};

impl Workspace {
    /// The account's mutes, as its actor told them.
    pub(super) fn mutes_told(&mut self, account: usize, mutes: Mutes, cx: &mut Context<'_, Self>) {
        self.quiet.mutes.insert(account, mutes);
        self.look_at_mutes(cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Forgets the mutes and decisions of account `account`, which is
    /// removed.
    pub(super) fn forget_quiet_account(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        self.quiet.mutes.remove(&account);
        self.quiet.outcomes.retain(|at, _| at.0 != account);
        self.look_at_mutes(cx);
    }

    /// Closes the open dialog, if it is about account `account`, and gives
    /// the focus back.
    pub(super) fn close_quiet_of(
        &mut self,
        account: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let open = self.quiet.dialog.as_ref();
        if open.is_some_and(|dialog| dialog.read(cx).account() == account) {
            self.leave_overlay(window, cx);
        }
    }

    /// Looks at the clock for the mutes, and again when the next one ends.
    /// A mute that has ended is dropped, so that it stays ended when the
    /// clock is set back: nobody would see it hold again.
    fn look_at_mutes(&mut self, cx: &mut Context<'_, Self>) {
        let now = now(cx);
        self.quiet.looked = now;
        // The inbox leaves out what is muted (D430).
        self.inbox_is_stale();
        for mutes in self.quiet.mutes.values_mut() {
            mutes.account = mutes.account.filter(|mute| mute_holds(Some(*mute), now));
            mutes.rooms.retain(|room| mute_holds(Some(room.1), now));
        }
        let all: Vec<Mute> = self
            .quiet
            .mutes
            .values()
            .flat_map(|m| m.account.into_iter().chain(m.rooms.iter().map(|r| r.1)))
            .collect();
        self.quiet.timer = next_end(&all, now).map(|end| {
            let wait = Duration::from_millis(end.saturating_sub(now)).min(LOOK);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _gone = this.update(cx, |this, cx| {
                    if self::now(cx) >= end {
                        this.data_revision += 1;
                        cx.notify();
                    }
                    this.look_at_mutes(cx);
                });
            })
        });
    }

    /// The mute set for `subject`, held or ended.
    fn mute_of(&self, subject: Subject) -> Option<Mute> {
        let mutes = self.quiet.mutes.get(&subject.account)?;
        match subject.room {
            None => mutes.account,
            Some(room) => mutes.rooms.iter().find(|r| r.0 == room).map(|r| r.1),
        }
    }

    /// Whether `subject`'s own timed mute held when the window last looked.
    fn is_muted(&self, subject: Subject) -> bool {
        mute_holds(self.mute_of(subject), self.quiet.looked)
    }

    /// Whether the navigator marks room `room` of account `account` as
    /// muted.
    pub(super) fn room_is_muted(&self, account: usize, room: RoomKey) -> bool {
        self.is_muted(Subject {
            account,
            room: Some(room),
        })
    }

    /// Whether account `account`'s own timed mute holds.
    pub(super) fn account_mute_holds(&self, account: usize) -> bool {
        self.is_muted(Subject {
            account,
            room: None,
        })
    }

    /// Whether a timed mute holds for a room, its own or its account's: then
    /// no sum counts it, and its own row and tab keep their marks (D1240).
    pub(super) fn is_hushed(&self, account: usize, room: RoomKey) -> bool {
        self.account_mute_holds(account) || self.room_is_muted(account, room)
    }

    /// Whether anything in a room of account `account` is unread that no sum
    /// leaves out: for the dot on its avatar where there is no number
    /// (D1241).
    pub(super) fn has_unread(&self, account: usize) -> bool {
        self.accounts.get(account).is_some_and(|model| {
            model.rooms.iter().any(|entry| {
                labels::entry_marks(model, entry, self.direct_counts).unread
                    && !self.is_hushed(account, entry.room)
            })
        })
    }

    /// Account `account`'s part of the profile's total: the numbers its
    /// rooms show (D1145) without the muted ones (QT-7), and whether the account
    /// is muted for a while.
    pub(super) fn quiet_counts(&self, account: usize) -> AccountCounts {
        let looked = self.quiet.looked;
        let Some(model) = self.accounts.get(account) else {
            return notifier::account_counts(std::iter::empty(), false);
        };
        let rooms: Vec<RoomCount> = model
            .rooms
            .iter()
            .map(|entry| RoomCount {
                highlights: labels::entry_badge(model, entry, self.direct_counts).count,
                mute: self.mute_of(Subject {
                    account,
                    room: Some(entry.room),
                }),
            })
            .collect();
        notifier::account_counts(
            counted_highlights(&rooms, looked).into_iter(),
            self.account_mute_holds(account),
        )
    }

    /// The number on an account's avatar: [`Self::quiet_counts`], and none
    /// while the account is muted for a while.
    pub(super) fn account_count(&self, account: usize) -> u64 {
        badge_total(&[self.quiet_counts(account)])
    }

    /// Whether the number on an account's avatar has a mention's look: one of
    /// the rooms it counts has (NL-15).
    pub(super) fn account_looks_called(&self, account: usize) -> bool {
        let Some(model) = self.accounts.get(account) else {
            return false;
        };
        let counted: Vec<(u64, RoomBadge)> = model
            .rooms
            .iter()
            .filter(|entry| !self.is_hushed(account, entry.room))
            .map(|entry| {
                let marks = labels::entry_badge(model, entry, self.direct_counts);
                (entry.room.0, marks)
            })
            .collect();
        total_marks(&counted).called
    }

    /// How many unread messages that notify the profile has (D830): the
    /// core's, over every room each account has joined, told apart by the
    /// profile's number for them. An account that is signed out, paused or has
    /// stopped counts nothing: what is read elsewhere would never take its
    /// messages off.
    pub(crate) fn unread_total(&self) -> u64 {
        self.unread_in_all().0
    }

    /// [`Self::unread_total`], and whether any other message is unread in those
    /// rooms (D1243).
    pub(crate) fn unread_in_all(&self) -> (u64, bool) {
        let mut rooms = Vec::new();
        let mut other = false;
        // A room without such a number counts by itself, under one that the
        // profile, which numbers upwards, does not reach.
        let mut alone = u64::MAX;
        for (account, model) in self.accounts.iter().enumerate() {
            let phase = sync_phase(model.state);
            if matches!(phase, SyncPhase::TokenRejected | SyncPhase::Stopped) {
                continue;
            }
            for entry in &model.rooms {
                if entry.space || entry.membership != Membership::Joined {
                    continue;
                }
                let marks = labels::entry_badge(model, entry, self.direct_counts);
                if !marks.unread {
                    continue;
                }
                let muted = self.is_hushed(account, entry.room);
                other |= !muted && marks.count == 0;
                let room = model.handle.shared_room(entry.room).unwrap_or_else(|| {
                    alone -= 1;
                    alone
                });
                rooms.push(RoomUnread {
                    room,
                    count: marks.count,
                    muted,
                });
            }
        }
        (profile_total(&rooms), other)
    }

    /// What may be quiet about room `room` of account `account` now, under
    /// the quiet hours `hours`.
    pub(super) fn quiet_facts(
        &self,
        account: usize,
        room: RoomKey,
        hours: QuietHours,
        cx: &App,
    ) -> QuietFacts {
        let now = now(cx);
        QuietFacts {
            room: self.mute_of(Subject {
                account,
                room: Some(room),
            }),
            account: self.mute_of(Subject {
                account,
                room: None,
            }),
            hours,
            now,
            at: local_time(now, &zone(cx)),
        }
    }

    /// Notes what was decided about event `event` for account `account`.
    /// Of two decisions the core says which stays (QT-11).
    pub(super) fn decided(&mut self, account: usize, event: SharedEvent, outcome: Outcome) {
        let at = (account, event.room, event.id);
        let kept = self.quiet.outcomes.get(&at).copied();
        self.quiet.outcomes.insert(at, keep_outcome(kept, outcome));
    }

    /// What was decided about event `event` for account `account`.
    #[cfg(test)]
    pub(super) fn outcome(&self, account: usize, event: SharedEvent) -> Option<Outcome> {
        let at = (account, event.room, event.id);
        self.quiet.outcomes.get(&at).copied()
    }

    /// What a mute is about: account `account`, from 1, or else the room of
    /// the focused panel, or the one selected in the navigator or the inbox.
    /// None, with the reason in the status line, where there is none.
    fn quiet_subject(&mut self, account: Option<usize>) -> Option<Subject> {
        if let Some(account) = account {
            let index = account.checked_sub(1).filter(|i| {
                self.accounts
                    .get(*i)
                    .is_some_and(|account| !account.removed)
            });
            if index.is_none() {
                self.status = Some("Refused: no such account".into());
            }
            return index.map(|account| Subject {
                account,
                room: None,
            });
        }
        let found = self.quiet_room();
        if found.is_none() {
            let invited = self.layout.focused_panel();
            let invited = self.panel_kind(invited) == PanelKind::View(ViewKind::Notifications)
                && self
                    .inbox_line()
                    .is_some_and(super::inbox::Line::is_invitation);
            self.status = Some(if invited {
                "Refused: you have not joined this room".into()
            } else {
                "Refused: select a room first".into()
            });
        }
        found
    }

    /// The room of the focused panel, or the one selected in the navigator
    /// or the inbox. A space has no messages of its own, so it is none, and
    /// a room the account is only invited to sends it none.
    fn quiet_room(&self) -> Option<Subject> {
        let (account, room) = match self.panel_kind(self.layout.focused_panel()) {
            // A room the account is not in notifies nobody.
            PanelKind::Event(_, _, focus) if self.focused.preview(focus).is_some() => return None,
            PanelKind::Timeline(account, room)
            | PanelKind::Thread(account, room, _)
            | PanelKind::ThreadList(account, room)
            | PanelKind::Event(account, room, _)
            | PanelKind::Members(account, room)
            | PanelKind::Search(account, Some(room))
            | PanelKind::RoomInfo(account, room) => (account, room),
            PanelKind::View(ViewKind::Notifications) => {
                let line = self.inbox_line().filter(|line| !line.is_invitation())?;
                line.place().filter(|at| !self.is_other_ban(*at))?
            }
            PanelKind::View(ViewKind::Navigator) => {
                let row = self.nav_selected().filter(|row| !row.space)?;
                (self.nav.account, row.room)
            }
            _ => return None,
        };
        Some(Subject {
            account,
            room: Some(room),
        })
    }

    /// Whether there is a room to mute, and whether its mute holds: what
    /// the palette offers.
    pub(super) fn quiet_offer(&self) -> (bool, bool) {
        let room = self.quiet_room();
        (
            room.is_some(),
            room.is_some_and(|subject| self.is_muted(subject)),
        )
    }

    /// Whether `@room` counts as a mention in the room the palette's entries
    /// are about.
    pub(super) fn everyone_counts(&self) -> bool {
        self.quiet_room()
            .and_then(|found| Some((found.account, found.room?)))
            .is_none_or(|(account, room)| {
                self.room_mentions(account, room) == RoomMentions::Mention
            })
    }

    /// `notifications::Mute`.
    pub(super) fn mute(
        &mut self,
        action: &actions::Mute,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.status = None;
        let Some(subject) = self.quiet_subject(action.account) else {
            cx.notify();
            return;
        };
        match action.length {
            Some(length) => self.start_mute(subject, length, cx),
            None => self.ask_length(subject, window, cx),
        }
    }

    /// `notifications::Unmute`.
    pub(super) fn unmute(&mut self, action: &actions::Unmute, cx: &mut Context<'_, Self>) {
        self.status = None;
        if let Some(subject) = self.quiet_subject(action.account) {
            if mute_holds(self.mute_of(subject), now(cx)) {
                self.send_mute(subject, None, cx);
            } else {
                self.status = Some("Refused: it is not muted for a while".into());
            }
        }
        cx.notify();
    }

    /// Mutes `subject` for `length`. A length that would not hold even now
    /// is refused, and a mute that is there stays (QT-2).
    fn start_mute(&mut self, subject: Subject, length: For, cx: &mut Context<'_, Self>) {
        let now = now(cx);
        let refused = match length {
            For::Morning => "Refused: this computer's time zone is not known",
            For::Minutes(_) | For::Always => "Refused: a mute needs at least one minute",
        };
        let length = match length {
            For::Minutes(minutes) => Some(Length::Minutes(minutes)),
            For::Morning => next_morning(now, &zone(cx)).map(Length::At),
            For::Always => Some(Length::Always),
        };
        if let Some(mute) = length.and_then(|length| mute_for(length, now)) {
            self.send_mute(subject, Some(mute), cx);
        } else {
            self.status = Some(refused.into());
            cx.notify();
        }
    }

    /// Has the account's actor keep `mute`, or none, for `subject`, and says
    /// in the status line what came of it. The window's mirror follows what
    /// the actor tells.
    fn send_mute(&mut self, subject: Subject, mute: Option<Mute>, cx: &mut Context<'_, Self>) {
        let (done, kept) = oneshot::channel();
        let command = QuietCommand::Mute {
            room: subject.room,
            mute,
            done,
        };
        if !self.ask_actor(subject.account, command) {
            cx.notify();
            return;
        }
        let what = if subject.room.is_some() {
            "Room"
        } else {
            "Account"
        };
        let said = match mute {
            Some(mute) => format!("{what} muted {}", until(mute, cx)),
            None => format!("{what} no longer muted"),
        };
        cx.spawn(async move |this, cx| {
            let kept = kept.await.unwrap_or(false);
            let _gone = this.update(cx, |this, cx| {
                if kept {
                    this.notice = Some(said.into());
                } else {
                    this.status = Some("Refused: the mute could not be kept".into());
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Sends `command` to an account's actor; false, with the reason in the
    /// status line, when it has stopped.
    fn ask_actor(&mut self, account: usize, command: QuietCommand) -> bool {
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|model| model.handle.command(Command::Quiet(command)).is_ok());
        if !sent {
            self.status = Some(STOPPED.into());
        }
        sent
    }

    /// What the actor answered; none, with the reason in the status line,
    /// `unknown` where it answered that it knows nothing of what was asked.
    fn answered<T>(
        &mut self,
        answer: Result<Option<T>, RecvError>,
        unknown: &'static str,
    ) -> Option<T> {
        match answer {
            Ok(Some(answer)) => return Some(answer),
            Ok(None) => self.status = Some(unknown.into()),
            Err(_) => self.status = Some(STOPPED.into()),
        }
        None
    }

    /// Opens the dialog that asks how long to mute `subject` for.
    fn ask_length(&mut self, subject: Subject, window: &mut Window, cx: &mut Context<'_, Self>) {
        let name = match subject.room {
            Some(room) => self
                .accounts
                .get(subject.account)
                .map(|model| model.room_name(room)),
            None => self
                .accounts
                .get(subject.account)
                .map(|model| model.label.clone()),
        }
        .unwrap_or_default();
        let now = now(cx);
        let mut text = Vec::new();
        let mut choices: Vec<Choice> = words::LENGTHS
            .iter()
            .filter(|(_, _, length)| *length != For::Morning || !zone(cx).is_unknown())
            .map(|(id, label, length)| Choice::new(id, *label, Run::Mute(*length)))
            .collect();
        if let Some(mute) = self.mute_of(subject).filter(|m| mute_holds(Some(*m), now)) {
            text.push(format!("It is muted {}.", until(mute, cx)));
            choices.insert(0, Choice::new("unmute", "Take the mute off", Run::Unmute));
        }
        text.push(words::MUTE.to_owned());
        if subject.room.is_none() {
            // What stays, and spares the rooms with a level of their own.
            choices.push(Choice::new(
                "level",
                "Change the account's level…",
                Run::OpenSetting(LEVEL),
            ));
        }
        self.open_dialog(subject, format!("Mute {name}"), text, choices, window, cx);
    }

    /// Opens the dialog with `text` and `choices`, in place of another
    /// overlay that is open.
    fn open_dialog(
        &mut self,
        subject: Subject,
        title: String,
        text: Vec<String>,
        choices: Vec<Choice>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
        }
        self.close_viewer(window, cx);
        self.leave_overlay(window, cx);
        let workspace = cx.entity().downgrade();
        let tokens = self.tokens.clone();
        let dialog = cx.new(|cx| {
            Dialog::new(
                workspace,
                subject,
                (title.into(), text, choices),
                tokens,
                window,
                cx,
            )
        });
        self.quiet.dialog = Some(dialog);
        self.data_revision += 1;
        cx.notify();
    }

    /// Does what the dialog's button says, once the dialog is closed.
    fn run_choice(
        &mut self,
        subject: Subject,
        run: Run,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match run {
            Run::Mute(length) => self.start_mute(subject, length, cx),
            Run::Unmute => self.send_mute(subject, None, cx),
            Run::UnmuteAccount => {
                let account = Subject {
                    room: None,
                    ..subject
                };
                self.send_mute(account, None, cx);
            }
            Run::EndDoNotDisturb => {
                if notifier::do_not_disturb(cx) {
                    self.toggle_do_not_disturb(None, cx);
                }
            }
            Run::Level(level) => {
                if let Some(room) = subject.room {
                    self.write_level(subject.account, room, level, cx);
                }
            }
            Run::RoomMentions => {
                if let Some(room) = subject.room {
                    self.write_room_mentions(subject.account, room, None, cx);
                }
            }
            Run::Levels => {
                if let Some(room) = subject.room {
                    self.ask_level_of(subject.account, room, window, cx);
                }
            }
            Run::OpenSetting(key) => {
                self.open_setting(subject.account, key, window, cx);
            }
            Run::Close => {}
        }
    }

    /// Opens the settings at the one with this key, on the tab of `account`
    /// (D660), which shows what decides for it and changes what it says
    /// itself.
    fn open_setting(
        &mut self,
        account: usize,
        key: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.open_account_settings(Some(account + 1), window, cx) {
            return;
        }
        // Not sent as GPUI actions: those go to what the last frame drew,
        // which was not this editor yet (B500). The search is emptied since
        // an editor open already lists only what its search found.
        for action in [
            EditorAction::ClearSearch,
            EditorAction::Select(key.to_owned()),
        ] {
            self.editor_action(action, window, cx);
        }
    }

    /// `notifications::Why`: asks the account's actor what the push rules
    /// say about the selected message or the room, and opens the dialog with
    /// the core's answer. Nothing is sent to the homeserver.
    pub(super) fn why(
        &mut self,
        action: &actions::Why,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.status = None;
        cx.notify();
        let Some(subject) = self.quiet_subject(None) else {
            return;
        };
        let Some(room) = subject.room else {
            return;
        };
        match self.selected_message().filter(|_| !action.room) {
            Some(message) => self.why_message(subject, room, message, window, cx),
            None => self.why_room(subject, room, window, cx),
        }
    }

    /// The selected message of the focused panel, and which timeline of the
    /// room shows it.
    fn selected_message(&self) -> Option<(Shown, RowKey)> {
        let panel = self.layout.focused_panel();
        match self.panel_kind(panel) {
            PanelKind::Timeline(..) | PanelKind::Thread(..) => {
                let place = self.panel_place(panel.raw()).ok()?;
                Some((
                    place.thread.map_or(Shown::Room, Shown::Thread),
                    place.selected?,
                ))
            }
            PanelKind::Event(_, _, focus) if self.focused.preview(focus).is_none() => {
                Some((Shown::Event(focus), self.focused.chosen_in(focus)?))
            }
            _ => None,
        }
    }

    fn why_message(
        &mut self,
        subject: Subject,
        room: RoomKey,
        (shown, row): (Shown, RowKey),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (done, facts) = oneshot::channel();
        let command = QuietCommand::Message {
            room,
            shown,
            row,
            done,
        };
        if !self.ask_actor(subject.account, command) {
            return;
        }
        let asked = Asked {
            subject,
            from: window.focused(cx),
        };
        cx.spawn_in(window, async move |this, cx| {
            let facts = facts.await;
            let _gone = this.in_place(cx, |this, window, cx| {
                this.answer_message(&asked, facts, window, cx);
            });
        })
        .detach();
    }

    fn answer_message(
        &mut self,
        asked: &Asked,
        facts: Result<Option<MessageNotifies>, RecvError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(facts) = self.answered(facts, "Refused: that is no message the homeserver holds")
        else {
            cx.notify();
            return;
        };
        let why = why_message(&MessageFacts {
            own: facts.own,
            decided: facts
                .event
                .and_then(|event| {
                    let at = (asked.subject.account, event.room, event.id);
                    self.quiet.outcomes.get(&at)
                })
                .copied(),
            rule: facts.rule,
        });
        let lasts = |mute| until(mute, cx);
        let (text, fix) = words::message(why, facts.level, facts.everyone, &lasts);
        let title = "Did this message notify?".to_owned();
        self.open_answer(asked, title, text, fix, window, cx);
    }

    fn why_room(
        &mut self,
        subject: Subject,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (done, facts) = oneshot::channel();
        if !self.ask_actor(subject.account, QuietCommand::Room { room, done }) {
            return;
        }
        let asked = Asked {
            subject,
            from: window.focused(cx),
        };
        cx.spawn_in(window, async move |this, cx| {
            let facts = facts.await;
            let _gone = this.in_place(cx, |this, window, cx| {
                this.answer_room(&asked, room, facts, window, cx);
            });
        })
        .detach();
    }

    fn answer_room(
        &mut self,
        asked: &Asked,
        room: RoomKey,
        facts: Result<Option<RoomNotifies>, RecvError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(facts) = self.answered(facts, "Refused: the account does not know that room")
        else {
            cx.notify();
            return;
        };
        // The window's "do not disturb", as the notifier passes it (NT-17).
        let settings = facts.settings.map(|(settings, _)| NotifySettings {
            do_not_disturb: notifier::do_not_disturb(cx),
            ..settings
        });
        let hours = facts.settings.map_or(NO_HOURS, |(_, hours)| hours);
        let quiet = self.quiet_facts(asked.subject.account, room, hours, cx);
        let outlook = room_outlook(facts.push, settings, &quiet);
        let lasts = |mute| until(mute, cx);
        let (text, fix) = words::room(outlook, facts.level, &lasts);
        let title = "Does this room notify?".to_owned();
        self.open_answer(asked, title, text, fix, window, cx);
    }

    /// Opens the dialog with an answer, and a button for what decided it
    /// where that still stands. An answer that comes when the keys are
    /// somewhere else by now takes them from nowhere: the status line says
    /// it.
    fn open_answer(
        &mut self,
        asked: &Asked,
        title: String,
        text: Vec<String>,
        fix: Option<Run>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if window.focused(cx) != asked.from {
            self.notice = Some(text.join(" ").into());
            cx.notify();
            return;
        }
        let subject = asked.subject;
        let now = now(cx);
        let account = Subject {
            room: None,
            ..subject
        };
        let stands = |fix: &Run| match fix {
            Run::Unmute => mute_holds(self.mute_of(subject), now),
            Run::UnmuteAccount => mute_holds(self.mute_of(account), now),
            Run::EndDoNotDisturb => notifier::do_not_disturb(cx),
            Run::Mute(_)
            | Run::Level(_)
            | Run::RoomMentions
            | Run::Levels
            | Run::OpenSetting(_)
            | Run::Close => true,
        };
        let mut choices = Vec::new();
        if let Some(fix) = fix.filter(stands) {
            let (id, label) = words::fix(&fix);
            choices.push(Choice::new(id, label, fix));
        }
        choices.push(Choice::new("close", "Close", Run::Close));
        self.open_dialog(subject, title, text, choices, window, cx);
    }

    /// Closes the dialog, if it is `dialog`, and gives the focus back.
    fn close_quiet(
        &mut self,
        dialog: gpui::EntityId,
        back: Option<&gpui::FocusHandle>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self
            .quiet
            .dialog
            .as_ref()
            .is_none_or(|open| open.entity_id() != dialog)
        {
            return;
        }
        self.quiet.dialog = None;
        match back {
            // A key can have changed the tab under it (B1350).
            Some(back) if back.is_rendered(window) => window.focus(back, cx),
            _ => self.sync_focus(window, cx),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The mutes that hold and the open dialog, for the snapshot.
    pub(super) fn quiet_snap(&self, cx: &App) -> QuietSnap {
        let looked = self.quiet.looked;
        let all = || self.quiet.mutes.values();
        QuietSnap {
            accounts: all().filter(|m| mute_holds(m.account, looked)).count(),
            rooms: all()
                .flat_map(|m| &m.rooms)
                .filter(|room| mute_holds(Some(room.1), looked))
                .count(),
            dialog: self.quiet.dialog.as_ref().map(|d| d.read(cx).snap()),
        }
    }
}
