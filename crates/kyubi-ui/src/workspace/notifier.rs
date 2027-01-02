// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window's notifier
//! ([D62](../../../../docs/architecture.md#decision-records);
//! [verification.md §10](../../../../docs/verification.md#10-notification-decision)).
//!
//! A window holds one profile's accounts, and their actors report the facts
//! of each event their push rules flag (`AccountEvent::Notification`). For
//! each, the notifier converts the facts into `kyubi_core::notify`'s
//! `EventFacts`, with the account as the layout interns it, and asks
//! `kyubi_core::quiet`'s `decide_with_quiet` (D340, D341) with the settings the actor resolved for the
//! event's (account, room) and the records of the notifications shown so
//! far. What that would show of a message the user can see already is held
//! back (`sight.rs`, D508). It posts a `Show`, replaces the earlier notification of the event
//! on a `Merge` (one tag an event, which is a room's and an ID's), keeps the returned record, and posts
//! nothing otherwise. It builds nothing of the text itself: the title and
//! the body are the core's `posted_text` over the notification and the
//! names the window has for each account it names, and which of an
//! account's names the title takes is the core's too (NT-15, NT-25).
//!
//! Activating a notification dispatches `notifications::Open` to this
//! window (`crate::notify`), which opens the message the notification is of
//! through its account (`landing.rs`, D435); `space o n` opens the latest
//! the same way.
//!
//! Records are kept for the window's life: GPUI reports no dismissal or
//! expiry (read in `gpui_platform_windows` 0.3.0's `system_notifications.rs`,
//! 2026-12-21: only `Activated` is handled), so none is dropped (TODO.md,
//! desktop notifications).
//!
//! "Do not disturb" (`notifications::DoNotDisturb`, `space n d`) is the
//! session toggle of `notifications.messages.enabled` that configuration.md
//! describes: while it is set the setting reads off for every context, so
//! the core answers `Silent(Disabled)`. One with `minutes` is timed:
//! whether it still holds is the core's `dnd_holds` (NT-17), asked by the
//! toggle, the snapshot, the notifier, which passes the answer as the
//! core's `do_not_disturb`, and [`end_if_over`], which ends the session
//! toggle once it no longer holds. That is asked every [`DND_TICK`] by a
//! process-wide task and, before it resolves anything, by the loop that
//! serves the actors' room-scope lookups, so an event that arrives after
//! the end is read with the toggle ended. Each window's status line says
//! when a timed one has ended. Its times are milliseconds on GPUI's
//! executor clock, which never runs backwards and which tests move. The core's `badge_total`
//! over the workspace's accounts is what the profile switcher and the rail
//! show; the window's title and the taskbar have the total of
//! `crate::taskbar`.
//!
//! What it posts goes out through `crate::notify::post`, which an
//! automation session withholds from the operating system and counts.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher as _, RandomState};
use std::time::{Duration, Instant};

use gpui::{App, Context, Global, SharedString, Subscription, SystemNotification, Task, Window};
use kyubi_core::invite_notice::Row;
use kyubi_core::layout::AcctRef;
use kyubi_core::notify::{AccountCounts, DoNotDisturb, dnd_holds};
use kyubi_core::notify::{
    AccountNames, EventFacts, SharedEvent, Shown, TitleReader, handed_over, posted_text,
};
use kyubi_core::quiet::on_screen::unless_seen;
use kyubi_core::quiet::{Outcome, QuietAnswer, QuietFacts, Reason, decide_with_quiet};
use kyubi_matrix::account::notify::NotifyFacts;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use super::landing::{Target, Way};
use super::sight::Sight;
use crate::accounts::AccountModel;
use crate::notify;
use crate::settings::SettingsGlobal;

/// What stands for a room's requests to join among its events' numbers,
/// which count up from one.
const REQUESTS: u64 = u64::MAX;

/// What stands for an account's invitations in the same way.
const INVITES: u64 = u64::MAX - 1;

/// What a notification of requests to join says.
const ASKED: &str = "Someone asks to join a room";

/// What the window's notifier keeps.
#[derive(Default)]
pub(super) struct Notifier {
    /// The records of the notifications shown, which the core reads as
    /// `already`.
    shown: Vec<Shown>,
    /// The window's number for each event it has posted a notification of,
    /// by the event's room and ID: what its tag and `opens` go by, so that
    /// two rooms' events with one ID never share a notification (NT-4).
    numbers: HashMap<(u64, u64), u64>,
    /// The message each posted notification is of, by its number, in the
    /// account it opens in.
    opens: HashMap<u64, Target>,
    /// What each posted notification says beside its accounts, by its number:
    /// a hash of the sender, the text and the room, so that no message is kept
    /// here.
    said: HashMap<u64, u64>,
    /// What these are hashed with.
    hashes: RandomState,
    /// The numbers of the notifications that open a room's requests to join
    /// and not its messages (D742).
    requests: HashSet<u64>,
    /// The numbers of those that open the invitations (D1248).
    of_invites: HashSet<u64>,
    /// The invitations that came in a row to each account.
    pub(super) invites: HashMap<usize, Row>,
    /// The tags of the notifications of messages that may still be on the
    /// desktop, by their numbers.
    standing: HashMap<u64, SharedString>,
    /// The latest posted notification's number.
    latest: Option<u64>,
    /// The latest posted notification's title and body, for the snapshot.
    latest_text: Option<(String, String)>,
    /// Whether `notifications.messages.enabled` read off for an account here the last
    /// time the settings were looked at.
    pub(super) muted: bool,
}

/// The names the window has for `account`, for a notification's title.
fn names_of(account: &AccountModel) -> AccountNames {
    AccountNames {
        drawn: account.drawn_id().map(str::to_owned),
        label: Some(account.label.clone()),
    }
}

/// The account index of a layout account.
fn index_of(account: AcctRef) -> Option<usize> {
    usize::try_from(account.raw()).ok()?.checked_sub(1)
}

impl Notifier {
    /// Asks the core about an event account `account`'s push rules flagged
    /// and posts what it answers, under a tag that names `window` and the
    /// event's number; `names` gives an account's names by its index. The
    /// desktop is given the title for the desktop, and
    /// [`Self::latest_text`], which snapshots carry, the one for a snapshot
    /// (NT-25). `quiet` is what the window knows of mutes and quiet hours, and
    /// `sight` whether the message is on screen already (D508).
    /// Returns the tag and the number of what it posted, or why it posted
    /// nothing; none only for an account or a room the layout has no number
    /// for.
    pub(super) fn post(
        &mut self,
        (window, profile): (u64, u32),
        account: usize,
        facts: &NotifyFacts,
        (quiet, sight): (&QuietFacts, Sight),
        names: &dyn Fn(usize) -> AccountNames,
        cx: &mut App,
    ) -> Option<Result<(SharedString, u64), Reason>> {
        let raw = u32::try_from(account.checked_add(1)?).ok()?;
        // A notification cannot mask a spoiler, so a message whose
        // formatted body may hold one never puts its body in one.
        let body = super::rich_rows::spoiler_free(facts.html.as_deref(), &facts.body);
        // Whoever runs the room chose its name, and the sender theirs.
        let room_name = super::people::plain_name(&facts.room_name);
        let mut sender_name = super::people::plain_name(&facts.sender_name);
        // A mention of everyone is told apart from one of the user (D506).
        if facts.everyone && facts.push_highlight && !sender_name.is_empty() {
            sender_name.push_str(" to everyone");
        }
        let event = EventFacts {
            account: AcctRef::new(raw),
            room: facts.room.0,
            event: facts.event,
            sender: facts.sender,
            encrypted: facts.encrypted,
            push_notify: facts.push_notify,
            push_highlight: facts.push_highlight,
            thread: facts.thread,
            sender_name: &sender_name,
            body: &body,
            room_name: &room_name,
        };
        // Whether "do not disturb" holds now is the core's `dnd_holds`
        // (NT-17); the actor has no clock of it and passed `false`.
        let mut settings = facts.settings;
        settings.do_not_disturb = do_not_disturb(cx);
        let answer = decide_with_quiet(&event, settings, &facts.own, &self.shown, quiet);
        let answer = unless_seen(answer, sight.seen, sight.anyway);
        let merges = matches!(answer, QuietAnswer::Merge(_));
        let notification = match answer {
            QuietAnswer::Silent(reason) => return Some(Err(reason)),
            QuietAnswer::Show(n) | QuietAnswer::Merge(n) => n,
        };
        let opens = index_of(notification.opens.account)?;
        // The names the window has for each account named, in order: which
        // of them the title shows, and the title and the body, are the
        // core's (NT-15, NT-25).
        let named: Vec<AccountNames> = notification
            .accounts
            .iter()
            .map(|named| {
                index_of(named.account).map_or(
                    AccountNames {
                        drawn: None,
                        label: None,
                    },
                    names,
                )
            })
            .collect();
        let posted = posted_text(&notification, &named, TitleReader::Desktop);
        let noted = posted_text(&notification, &named, TitleReader::Snapshot);
        self.latest_text = Some((noted.title, noted.body));
        let says =
            self.hashes
                .hash_one((notification.sender, notification.text, notification.room));
        self.shown.push(notification.record);
        let number = self.number(facts.event);
        self.opens.insert(
            number,
            Target {
                account: opens,
                room: RoomKey(notification.opens.room),
                event: facts.event,
                root: facts.root,
                deleted: false,
            },
        );
        self.latest = Some(number);
        // The icon flashes for each message once, whichever account is told
        // of it first (D831).
        crate::taskbar::notified(!merges, cx);
        let tag = notify::tag(window, profile, number);
        // The first account's notification of this event stays the only one
        // where a second would stand beside it (bug B269), and where a second
        // would say the same: the desktop shows one that takes another's place
        // as if it were new (bug B1432, NT-31).
        let same = self.said.get(&number) == Some(&says);
        if !handed_over(merges, notify::REPLACES, same) {
            return Some(Ok((tag, number)));
        }
        self.said.insert(number, says);
        self.standing.insert(number, tag.clone());
        notify::post(
            SystemNotification {
                tag: tag.clone(),
                title: posted.title.into(),
                body: notify::body_text(posted.body),
                actions: Vec::new(),
            },
            cx,
        );
        Some(Ok((tag, number)))
    }

    /// The window's number for `event`: the one it has, or the next.
    fn number(&mut self, event: SharedEvent) -> u64 {
        let next = u64::try_from(self.numbers.len())
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        *self.numbers.entry((event.room, event.id)).or_insert(next)
    }

    /// The numbers of the notifications that may still be on the desktop and
    /// are of a message that `is` names.
    pub(super) fn of_messages(&self, is: impl Fn(SharedEvent) -> bool) -> Vec<u64> {
        let of = |number: &&u64| self.opens.get(number).is_some_and(|open| is(open.event));
        self.standing.keys().filter(of).copied().collect()
    }

    /// Takes these notifications off the desktop.
    pub(super) fn dismiss(&mut self, numbers: &[u64], cx: &App) {
        for number in numbers {
            if let Some(tag) = self.standing.remove(number) {
                notify::dismiss(&tag, cx);
            }
        }
    }

    /// The notifications of messages that may still be on the desktop.
    #[cfg(test)]
    pub(super) fn standing(&self) -> usize {
        self.standing.len()
    }

    /// Posts that somebody asks to join the room `opens` names: nobody and
    /// no room by name (D742). One for a room takes the place of the last,
    /// and `shared` is the profile's number for the room.
    pub(super) fn post_requests(
        &mut self,
        (window, profile): (u64, u32),
        opens: (usize, RoomKey),
        shared: u64,
        cx: &mut App,
    ) -> (SharedString, u64) {
        let event = SharedEvent {
            room: shared,
            id: REQUESTS,
        };
        let said = (ASKED.to_owned(), String::new());
        let posted = self.post_of(event, (window, profile), opens, said, cx);
        self.requests.insert(posted.1);
        posted
    }

    /// Posts that `opens`'s account was invited to a room, with the title and
    /// the body `said` (D1248). One takes the place of the account's last.
    pub(super) fn post_invites(
        &mut self,
        place: (u64, u32),
        opens: (usize, RoomKey),
        said: (String, String),
        cx: &mut App,
    ) -> (SharedString, u64) {
        let event = SharedEvent {
            room: u64::try_from(opens.0).unwrap_or(u64::MAX),
            id: INVITES,
        };
        let posted = self.post_of(event, place, opens, said, cx);
        self.of_invites.insert(posted.1);
        posted
    }

    /// What a snapshot says of the notification just posted, where that names
    /// somebody by their user ID.
    pub(super) fn said_without_names(&mut self, said: &str) {
        if let Some((title, _)) = &mut self.latest_text {
            said.clone_into(title);
        }
    }

    /// Posts what is about no single message, in place of the last one that
    /// `event` stands for.
    fn post_of(
        &mut self,
        event: SharedEvent,
        (window, profile): (u64, u32),
        opens: (usize, RoomKey),
        (title, body): (String, String),
        cx: &mut App,
    ) -> (SharedString, u64) {
        let number = self.number(event);
        let (account, room) = opens;
        let target = Target {
            account,
            room,
            event,
            root: None,
            deleted: false,
        };
        self.opens.insert(number, target);
        self.latest = Some(number);
        self.latest_text = Some((title.clone(), body.clone()));
        crate::taskbar::notified(true, cx);
        let tag = notify::tag(window, profile, number);
        notify::post(
            SystemNotification {
                tag: tag.clone(),
                title: title.into(),
                body: body.into(),
                actions: Vec::new(),
            },
            cx,
        );
        (tag, number)
    }

    /// Whether notification `id`, or the latest, is of requests to join.
    fn is_of_requests(&self, id: Option<u64>) -> bool {
        id.or(self.latest)
            .is_some_and(|id| self.requests.contains(&id))
    }

    /// Whether notification `id`, or the latest, is of invitations.
    fn is_of_invites(&self, id: Option<u64>) -> bool {
        id.or(self.latest)
            .is_some_and(|id| self.of_invites.contains(&id))
    }

    /// The latest posted notification's title and body.
    pub(super) fn latest_text(&self) -> Option<(String, String)> {
        self.latest_text.clone()
    }

    /// The latest posted notification's number.
    #[cfg(test)]
    pub(super) const fn latest_id(&self) -> Option<u64> {
        self.latest
    }

    /// The message notification `id` opens, or the latest's.
    pub(super) fn opens(&self, id: Option<u64>) -> Option<Target> {
        id.or(self.latest)
            .and_then(|id| self.opens.get(&id).copied())
    }
}

/// The setting "do not disturb" toggles for the session.
const ENABLED: &str = "notifications.messages.enabled";

/// How often the process asks the core whether a timed "do not disturb"
/// still holds, so it ends at most this long after its last minute.
pub(crate) const DND_TICK: Duration = Duration::from_secs(10);

/// The "do not disturb" this process set with the session toggle, and the
/// clock it is timed by. Process-wide, as the session layer is.
#[derive(Default)]
pub(crate) struct DndState {
    /// What `notifications::DoNotDisturb` set; none when it set nothing
    /// or ended it.
    set: Option<DoNotDisturb>,
    /// The clock's origin: a time is the milliseconds since it.
    origin: Option<Instant>,
    /// The task that ends a timed one.
    timer: Option<Task<()>>,
    /// How many timed ones have ended by themselves, and the minutes of
    /// the latest: each window's status line says so once.
    ended: (u64, u64),
}

impl Global for DndState {}

/// Now, in milliseconds since the clock's origin; 0 before it has one.
fn clock_now(cx: &App) -> u64 {
    let now = cx.background_executor().now();
    cx.try_global::<DndState>()
        .and_then(|s| s.origin)
        .map_or(0, |origin| millis(now.saturating_duration_since(origin)))
}

/// Now, in milliseconds since the clock's origin, which it sets on first
/// use.
fn clock_start(cx: &mut App) -> u64 {
    let now = cx.background_executor().now();
    let origin = *cx.default_global::<DndState>().origin.get_or_insert(now);
    millis(now.saturating_duration_since(origin))
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// The "do not disturb" in force, as the core reads it: none while the
/// session toggle is unset; while it is set, what the action set, or one
/// without an end where the toggle was set some other way.
fn current(cx: &App) -> DoNotDisturb {
    let toggled = cx
        .try_global::<SettingsGlobal>()
        .is_some_and(|s| s.0.session_toggle(ENABLED).is_some());
    if !toggled {
        return DoNotDisturb::Off;
    }
    cx.try_global::<DndState>()
        .and_then(|s| s.set)
        .unwrap_or(DoNotDisturb::UntilExit)
}

/// Whether "do not disturb" holds now: the core's `dnd_holds` (NT-17)
/// over the one in force.
pub(super) fn do_not_disturb(cx: &App) -> bool {
    dnd_holds(current(cx), clock_now(cx))
}

/// Ends the session toggle of a timed "do not disturb" that no longer
/// holds (NT-17). Returns whether no timed one is left to watch.
pub fn end_if_over(cx: &mut App) -> bool {
    let set = cx.try_global::<DndState>().and_then(|s| s.set);
    let Some(DoNotDisturb::Timed { minutes, .. }) = set else {
        return true;
    };
    if do_not_disturb(cx) {
        return false;
    }
    if cx.has_global::<SettingsGlobal>() {
        cx.global_mut::<SettingsGlobal>().0.clear_session(ENABLED);
    }
    let state = cx.default_global::<DndState>();
    state.set = None;
    state.ended = (state.ended.0.wrapping_add(1), minutes);
    cx.refresh_windows();
    true
}

/// How many timed "do not disturb"s have ended by themselves, and the
/// minutes of the latest.
fn ended(cx: &App) -> (u64, u64) {
    cx.try_global::<DndState>().map_or((0, 0), |s| s.ended)
}

/// Puts the end of a timed "do not disturb" in the window's status line,
/// once for each that ends after the window opened.
pub(super) fn observe_dnd_end(cx: &mut Context<'_, Workspace>) -> Subscription {
    let mut seen = ended(cx).0;
    cx.observe_global::<DndState>(move |ws, cx| {
        let (count, minutes) = ended(cx);
        if count == seen {
            return;
        }
        seen = count;
        ws.notice = Some(format!("Do not disturb: ended after {minutes} min").into());
        ws.data_revision += 1;
        cx.notify();
    })
}

/// Drops the task that ends a timed "do not disturb", for a test of what
/// happens between its end and the task's next tick: GPUI's test clock
/// runs a timer that comes due while it advances.
#[cfg(test)]
pub(super) fn stop_dnd_timer(cx: &mut App) {
    cx.default_global::<DndState>().timer = None;
}

/// Starts the task that ends a timed "do not disturb", replacing any
/// earlier one. It runs only while one is timed, so a test's
/// `run_until_parked` moves the clock to its end.
fn watch_timed(cx: &mut App) {
    let task = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(DND_TICK).await;
            if cx.update(end_if_over) {
                break;
            }
        }
    });
    cx.default_global::<DndState>().timer = Some(task);
}

/// One account's counts for `badge_total`, from its rooms' highlights:
/// the core's `account_counts` (NT-18), which holds their sum at the
/// largest count rather than wrapping.
pub(super) fn account_counts(rooms: impl Iterator<Item = u64>, muted: bool) -> AccountCounts {
    let rooms: Vec<u64> = rooms.collect();
    kyubi_core::notify::account_counts(&rooms, muted)
}

impl Workspace {
    /// Asks the core about an event account `account`'s push rules flagged,
    /// and posts what it answers.
    pub(super) fn notified(
        &mut self,
        account: usize,
        facts: &NotifyFacts,
        cx: &mut Context<'_, Self>,
    ) {
        self.note_arrived(account, facts);
        self.post_notification(account, facts, cx);
    }

    /// Asks the core about an event alone, and posts what it answers.
    pub(super) fn post_notification(
        &mut self,
        account: usize,
        facts: &NotifyFacts,
        cx: &mut Context<'_, Self>,
    ) {
        let accounts = &self.accounts;
        let names = |index: usize| {
            accounts.get(index).map_or(
                AccountNames {
                    drawn: None,
                    label: None,
                },
                names_of,
            )
        };
        let quiet = self.quiet_facts(account, facts.room, facts.hours, cx);
        let sight = self.sight_of(account, facts, cx);
        let place = (self.window.as_u64(), self.profile_number);
        let posted = self
            .notifier
            .post(place, account, facts, (&quiet, sight), &names, cx);
        let outcome = match posted {
            Some(Ok((tag, id))) => {
                notify::route(tag, self.window, &cx.entity(), id, cx);
                Outcome::Shown
            }
            Some(Err(reason)) => Outcome::Silent(reason),
            None => return,
        };
        self.decided(account, facts.event, outcome);
    }

    /// `notifications::Open`: opens the message notification `id` is of, or
    /// the latest's, in its room, through the account it names first (D435).
    pub(crate) fn open_notified(
        &mut self,
        id: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(target) = self.notifier.opens(id) else {
            self.status = Some("Refused: no notification to open".into());
            cx.notify();
            return;
        };
        if self.notifier.is_of_requests(id) {
            self.open_requests(target.account, target.room, window, cx);
            return;
        }
        if self.notifier.is_of_invites(id) {
            self.open_invites(window, cx);
            return;
        }
        self.for_a_notification(|this| {
            this.show_room(target.account, target.room, window, cx);
            // What the panel says of being put out is not one of its rows.
            if this.put_out_of(target.account, target.room).is_none() {
                this.land_on(target, Way::Go, window, cx);
            }
        });
        self.data_revision += 1;
        cx.notify();
    }

    /// `notifications::DoNotDisturb`: without `minutes`, sets the session
    /// toggle that turns `notifications.messages.enabled` off until kyubi exits, or
    /// ends it; with them, sets it for that many minutes from now, ended
    /// by the process's timer once the core's `dnd_holds` says it no
    /// longer holds (NT-17). It says which in the status line.
    pub(super) fn toggle_do_not_disturb(
        &mut self,
        minutes: Option<u64>,
        cx: &mut Context<'_, Self>,
    ) {
        if !cx.has_global::<SettingsGlobal>() {
            self.status = Some("Refused: settings are not loaded".into());
            cx.notify();
            return;
        }
        let now = clock_start(cx);
        let wanted = match minutes {
            None if do_not_disturb(cx) => DoNotDisturb::Off,
            None => DoNotDisturb::UntilExit,
            Some(minutes) => DoNotDisturb::Timed {
                set_at: now,
                minutes,
            },
        };
        // A timed one that would not hold even now has no length (NT-17).
        if matches!(wanted, DoNotDisturb::Timed { .. }) && !dnd_holds(wanted, now) {
            self.status = Some("Refused: a do not disturb needs at least one minute".into());
            cx.notify();
            return;
        }
        let settings = &mut cx.global_mut::<SettingsGlobal>().0;
        let set = if wanted == DoNotDisturb::Off {
            settings.clear_session(ENABLED);
            Ok(())
        } else {
            settings.set_session(ENABLED, serde_json::Value::Bool(false))
        };
        match set {
            Ok(()) => {
                let state = cx.default_global::<DndState>();
                state.set = (wanted != DoNotDisturb::Off).then_some(wanted);
                state.timer = None;
                match (wanted, minutes) {
                    (DoNotDisturb::Off, _) => {
                        self.notice = Some("Do not disturb: off".into());
                    }
                    (_, Some(minutes)) => {
                        self.notice =
                            Some(format!("Do not disturb: on for {minutes} minutes").into());
                        watch_timed(cx);
                        self.notifications_settings_changed(cx);
                    }
                    (_, None) => {
                        self.notice = Some("Do not disturb: on until Kyubi exits".into());
                        self.notifications_settings_changed(cx);
                    }
                }
            }
            Err(_) => {
                self.status = Some("Refused: a policy keeps notifications on".into());
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// After a settings write: where `notifications.messages.enabled` now reads off
    /// for the profile of an account here and did not before, kyubi's toast
    /// history is cleared (D62). The history is the whole application's, so
    /// a profile that has them off already clears nothing of the others'.
    pub(super) fn notifications_settings_changed(&mut self, cx: &Context<'_, Self>) {
        let off = self.notifications_off(cx);
        if off && !std::mem::replace(&mut self.notifier.muted, off) {
            notify::clear_history_if_delivered(cx);
        }
        self.notifier.muted = off;
    }

    /// Whether `notifications.messages.enabled` reads off for the profile of an
    /// account here.
    pub(super) fn notifications_off(&self, cx: &Context<'_, Self>) -> bool {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return false;
        };
        self.accounts.iter().any(|account| {
            settings
                .0
                .stack(&kyubi_settings::store::Context::Window {
                    profile: &account.profile,
                })
                .and_then(|stack| stack.group::<kyubi_settings::groups::Notifications>())
                .is_ok_and(|group| !group.enabled)
        })
    }
}

#[cfg(test)]
mod tests {
    //! The notifier against GPUI's recording platform: what the core
    //! answers is what is posted, and nothing else (NT-1 to NT-9).

    use gpui::TestAppContext;
    use kyubi_core::notify::{
        AccountNames, ContentLevel, NotifySettings, SharedEvent, ThreadReply,
    };
    use kyubi_core::quiet::QuietFacts;
    use kyubi_core::thread_rules::{Subscription, ThreadNotify};
    use kyubi_matrix::account::notify::NotifyFacts;
    use kyubi_matrix::account::rows::RoomKey;

    use super::super::quiet::NO_HOURS;
    use super::super::sight::UNSEEN;
    use super::{Notifier, account_counts};

    /// The profile's total is over unmuted accounts, and an account's rooms
    /// add up without wrapping (NT-5).
    #[test]
    fn a_profile_shows_the_unmuted_highlights() {
        let one = account_counts([2, 0, 3].into_iter(), false);
        let muted = account_counts([7].into_iter(), true);
        let full = account_counts([u64::MAX, 1].into_iter(), false);
        assert_eq!(one.highlights, 5);
        assert_eq!(full.highlights, u64::MAX);
        assert_eq!(kyubi_core::notify::badge_total(&[one, muted]), 5);
    }

    const SENDER_NAME: &str = "a sender's name";
    const BODY: &str = "the message text";
    /// The users of the profile's local accounts.
    const OWN: [u64; 2] = [900, 901];

    fn settings(content: ContentLevel) -> NotifySettings {
        NotifySettings {
            enabled: true,
            content,
            images: false,
            show_account: true,
            from_own_accounts: false,
            // These tests are of the rules before NT-21 and NT-22, which
            // are the two with their settings off.
            encrypted_text: false,
            show_room: false,
            do_not_disturb: false,
        }
    }

    /// Event `event` from user 500 in room 10, which the push rules notify
    /// for.
    fn facts(event: u64, content: ContentLevel) -> NotifyFacts {
        NotifyFacts {
            room: RoomKey(10),
            event: SharedEvent {
                room: 40,
                id: event,
            },
            at: 0,
            root: None,
            in_thread: None,
            read: false,
            sender: 500,
            encrypted: false,
            push_notify: true,
            loud: false,
            push_highlight: false,
            everyone: false,
            thread: None,
            sender_name: SENDER_NAME.to_owned(),
            sender_named: true,
            room_name: String::new(),
            body: BODY.to_owned(),
            html: None,
            settings: settings(content),
            own: OWN.to_vec(),
            hours: NO_HOURS,
        }
    }

    /// No mute and no quiet hours.
    const LOUD: QuietFacts = QuietFacts {
        room: None,
        account: None,
        hours: NO_HOURS,
        now: 0,
        at: None,
    };

    /// The names of two accounts whose user IDs are not known.
    fn names(index: usize) -> AccountNames {
        AccountNames {
            drawn: None,
            label: (index < 2).then(|| format!("Account {}", index + 1)),
        }
    }

    /// One account's notification is titled with its user ID, and stays as it
    /// is when another account receives the event and would say the same
    /// (B1432). So no single record says both IDs are one person's (D96).
    /// What the snapshot gives never has an ID.
    #[gpui::test]
    fn a_shared_notification_does_not_tie_two_user_ids(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        let names = |index: usize| AccountNames {
            drawn: Some(format!("@user{index}:hs.invalid")),
            label: Some(format!("Account {}", index + 1)),
        };
        for account in [0, 1] {
            cx.update(|cx| {
                let facts = facts(7, ContentLevel::Generic);
                let _posted = notifier.post((1, 0), account, &facts, (&LOUD, UNSEEN), &names, cx);
            });
            let delivered = cx.delivered_system_notifications();
            assert_eq!(delivered.len(), 1);
            assert_eq!(delivered[0].title.as_ref(), "@user0:hs.invalid");
            let (noted, _) = notifier.latest_text().expect("one was posted");
            assert!(!noted.contains('@'), "{noted}");
        }
        assert_eq!(cx.shown_system_notifications().len(), 1, "it pops up once");
    }

    fn post(cx: &mut TestAppContext, notifier: &mut Notifier, account: usize, facts: &NotifyFacts) {
        cx.update(|cx| {
            let _posted = notifier.post((1, 0), account, facts, (&LOUD, UNSEEN), &names, cx);
        });
    }

    /// The delivery of a session a person starts, as `notify::init` sets
    /// it, against GPUI's recording platform.
    fn identity(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::notify::set_delivery(crate::notify::Delivery::System, cx);
            cx.set_app_identity(crate::notify::APP_ID, crate::notify::APP_NAME);
        });
    }

    /// An automation session's notifier decides and keeps its records, but
    /// posts nothing and sets no identity; the snapshot's counts say what
    /// was withheld. A process that never chose a delivery posts nothing
    /// either.
    #[gpui::test]
    fn an_automation_session_posts_nothing(cx: &mut TestAppContext) {
        let mut notifier = Notifier::default();
        post(cx, &mut notifier, 0, &facts(21, ContentLevel::Full));
        assert_eq!(cx.shown_system_notifications().len(), 0);
        cx.update(|cx| crate::notify::init(cx, crate::notify::Delivery::Withheld));
        post(cx, &mut notifier, 0, &facts(22, ContentLevel::Full));
        post(cx, &mut notifier, 1, &facts(22, ContentLevel::Full));
        assert_eq!(cx.shown_system_notifications().len(), 0);
        assert_eq!(cx.delivered_system_notifications().len(), 0);
        let counts = cx.update(|cx| crate::notify::counts(cx));
        // The second account's says the same as the first's.
        assert_eq!(counts, (crate::notify::Delivery::Withheld, 0, 1));
        // The records are kept: the latest still opens its room.
        let latest = notifier.opens(None).expect("the latest opens");
        assert_eq!((latest.account, latest.room), (0, RoomKey(10)));
        assert_eq!(
            latest.event,
            SharedEvent { room: 40, id: 22 },
            "its message"
        );
        let first = notifier.opens(Some(1)).expect("the first opens");
        assert_eq!(first.event, SharedEvent { room: 40, id: 21 });
    }

    /// An own-account sender, a thread reply the room's
    /// `messages.threads.notify` does not let through, and notifications turned off
    /// post nothing; an ordinary message posts once.
    #[gpui::test]
    fn nothing_is_posted_without_a_show(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        let mut own = facts(2, ContentLevel::Full);
        own.sender = OWN[1];
        let mut reply = facts(3, ContentLevel::Full);
        reply.thread = Some(ThreadReply {
            mode: ThreadNotify::Subscribed,
            subscription: Subscription::Unsubscribed,
        });
        let mut off = facts(4, ContentLevel::Full);
        off.settings.enabled = false;
        let mut quiet = facts(5, ContentLevel::Full);
        quiet.push_notify = false;
        for silent in [&own, &reply, &off, &quiet] {
            post(cx, &mut notifier, 0, silent);
        }
        assert_eq!(cx.shown_system_notifications().len(), 0);
        post(cx, &mut notifier, 0, &facts(6, ContentLevel::Generic));
        assert_eq!(cx.shown_system_notifications().len(), 1);
    }

    /// One event two accounts receive posts once, then replaces that
    /// notification with one that names both accounts, cut to what both
    /// contexts allow. On Linux, where GPUI cannot replace one, nothing is
    /// posted beside the first (B269).
    #[gpui::test]
    fn an_event_two_accounts_receive_shows_once_and_names_both(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        post(cx, &mut notifier, 0, &facts(7, ContentLevel::Full));
        post(cx, &mut notifier, 1, &facts(7, ContentLevel::Sender));
        // The same account again adds nothing.
        post(cx, &mut notifier, 1, &facts(7, ContentLevel::Sender));
        let shown = cx.shown_system_notifications();
        let delivered = cx.delivered_system_notifications();
        assert_eq!(delivered.len(), 1, "one notification for the event");
        if crate::notify::REPLACES {
            assert_eq!(shown.len(), 2, "a show, then the merge");
            let merged = &delivered[0];
            assert_eq!(merged.title.as_ref(), "Account 1, Account 2");
            assert_eq!(
                merged.body.as_ref(),
                format!("{SENDER_NAME}: New message"),
                "the merge shows no more than the sender level allows"
            );
        } else {
            assert_eq!(shown.len(), 1, "the first stays the only one");
        }
        let (title, _) = notifier.latest_text().expect("one was decided");
        assert_eq!(title, "Account 1, Account 2", "the snapshot names both");
        let opens = notifier.opens(None).expect("it opens");
        assert_eq!((opens.account, opens.room), (0, RoomKey(10)));
    }

    /// Bug B63: an event of another room with the same ID, which a server
    /// can send, gets a notification of its own. The first keeps its text
    /// and still opens its own room.
    #[gpui::test]
    fn one_event_id_in_two_rooms_shows_two_notifications(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        let first = facts(7, ContentLevel::Full);
        let mut forged = facts(7, ContentLevel::Full);
        forged.room = RoomKey(66);
        forged.event.room = 41;
        "another room's text".clone_into(&mut forged.body);
        let mut opened = Vec::new();
        for (account, facts) in [(0, &first), (1, &forged)] {
            let posted =
                cx.update(|cx| notifier.post((1, 0), account, facts, (&LOUD, UNSEEN), &names, cx));
            let posted = posted.and_then(Result::ok);
            let opens = notifier.opens(posted.map(|(_, id)| id));
            opened.push(opens.map(|to| (to.account, to.room)));
        }
        assert_eq!(
            opened,
            [Some((0, RoomKey(10))), Some((1, RoomKey(66)))],
            "each opens its own room"
        );
        let mut delivered: Vec<(String, String)> = cx
            .delivered_system_notifications()
            .iter()
            .map(|n| (n.title.to_string(), n.body.to_string()))
            .collect();
        delivered.sort();
        assert_eq!(
            delivered,
            [
                ("Account 1".to_owned(), format!("{SENDER_NAME}: {BODY}")),
                (
                    "Account 2".to_owned(),
                    format!("{SENDER_NAME}: another room's text")
                ),
            ]
        );
    }

    /// With `notifications.details.show_encrypted_text` off, an encrypted room's
    /// notification carries no message text at any level, and `generic`
    /// names no sender.
    #[gpui::test]
    fn an_encrypted_room_carries_no_text_with_its_setting_off(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        for (event, level) in [
            (11, ContentLevel::Generic),
            (12, ContentLevel::Sender),
            (13, ContentLevel::Full),
        ] {
            let mut encrypted = facts(event, level);
            encrypted.encrypted = true;
            post(cx, &mut notifier, 0, &encrypted);
        }
        let bodies: Vec<String> = cx
            .shown_system_notifications()
            .iter()
            .map(|n| n.body.to_string())
            .collect();
        assert_eq!(
            bodies,
            [
                "New message".to_owned(),
                format!("{SENDER_NAME}: New message"),
                format!("{SENDER_NAME}: New message"),
            ]
        );
        assert!(bodies.iter().all(|b| !b.contains(BODY)));
        // Outside an encrypted room, `full` shows the text.
        post(cx, &mut notifier, 0, &facts(14, ContentLevel::Full));
        let last = cx.shown_system_notifications().pop().expect("posted");
        assert_eq!(last.body.as_ref(), format!("{SENDER_NAME}: {BODY}"));
    }

    /// With the setting on, an encrypted room's text is shown at `full` and
    /// at no lower level.
    #[gpui::test]
    fn an_encrypted_room_carries_its_text_at_full_with_its_setting_on(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        for (event, level, body) in [
            (41, ContentLevel::Generic, "New message".to_owned()),
            (
                42,
                ContentLevel::Sender,
                format!("{SENDER_NAME}: New message"),
            ),
            (43, ContentLevel::Full, format!("{SENDER_NAME}: {BODY}")),
        ] {
            let mut encrypted = facts(event, level);
            encrypted.encrypted = true;
            encrypted.settings.encrypted_text = true;
            post(cx, &mut notifier, 0, &encrypted);
            let last = cx.shown_system_notifications().pop().expect("posted");
            assert_eq!(last.body.as_ref(), body);
        }
    }

    /// The title names the room where `notifications.details.show_room` is on and the
    /// room has a name, on one line and in one direction whatever the name
    /// holds, and says nothing of it otherwise.
    #[gpui::test]
    fn a_notification_names_its_room_where_the_setting_is_on(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        for (event, on, name, title) in [
            (51, true, "Garden", "Account 1: Garden"),
            (52, false, "Garden", "Account 1"),
            (53, true, "", "Account 1"),
            (54, true, "Gar\u{202E}\nden", "Account 1: Gar den"),
            (55, true, "\u{202E}\n", "Account 1"),
        ] {
            let mut named = facts(event, ContentLevel::Generic);
            named.settings.show_room = on;
            name.clone_into(&mut named.room_name);
            post(cx, &mut notifier, 0, &named);
            let last = cx.shown_system_notifications().pop().expect("posted");
            assert_eq!(last.title.as_ref(), title);
            assert_eq!(last.body.as_ref(), "New message");
        }
    }

    /// A sender's name adds no line and turns nothing around, and a message
    /// whose text is not known says that it is one (B502, B503).
    #[gpui::test]
    fn a_strange_name_and_an_unknown_text_leave_a_plain_notification(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        for (event, name, text, body) in [
            (61, "Ca\u{202E}\nrol", "hello", "Ca rol: hello"),
            (62, "Carol", "", "Carol: New message"),
        ] {
            let mut strange = facts(event, ContentLevel::Full);
            name.clone_into(&mut strange.sender_name);
            text.clone_into(&mut strange.body);
            post(cx, &mut notifier, 0, &strange);
            let last = cx.shown_system_notifications().pop().expect("posted");
            assert_eq!(last.body.as_ref(), body);
        }
    }

    /// A message whose formatted body holds a spoiler never puts its text
    /// in a notification: `full` shows the placeholder in its place.
    #[gpui::test]
    fn a_spoiler_never_reaches_a_notification(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        for (event, level) in [
            (31, ContentLevel::Generic),
            (32, ContentLevel::Sender),
            (33, ContentLevel::Full),
        ] {
            let mut spoiler = facts(event, level);
            spoiler.html = Some(format!("<span data-mx-spoiler>{BODY}</span>"));
            post(cx, &mut notifier, 0, &spoiler);
        }
        let bodies: Vec<String> = cx
            .shown_system_notifications()
            .iter()
            .map(|n| n.body.to_string())
            .collect();
        assert_eq!(
            bodies,
            [
                "New message".to_owned(),
                format!("{SENDER_NAME}: New message"),
                format!("{SENDER_NAME}: Message with a spoiler"),
            ]
        );
        assert!(bodies.iter().all(|b| !b.contains(BODY)));
    }
}
