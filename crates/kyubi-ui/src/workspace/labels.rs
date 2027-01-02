// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The parts of accessible labels that need more than a row's text or a
//! room's name ([ui-and-keyboard.md,
//! Accessibility](../../../../docs/ui-and-keyboard.md#accessibility)): a
//! timeline row's time, in "sender, time, text", and a room entry's
//! unread count.
//!
//! The time is the event's `origin_server_ts`, shown in this machine's
//! zone as one fixed `YYYY-MM-DD HH:MM`. `system_zone` is the display
//! formatter's read, which `clippy.toml` sanctions, of the OS time zone: nothing it
//! reads leaves the machine, and the profile's `m.tz` is still never
//! filled from it (privacy-and-security.md, Timezone).
//! The sender's server sets the time, so a value outside what a calendar
//! holds leaves the time out of the label instead of failing the row.
//!
//! The marks are the core's room number (HN-2, D1240): of the room list's
//! counts, which hold no replies in threads, and of what the account has heard
//! and not read, threads included, as the room's level shows it (NL-4, D501).

use jiff::civil::{Date, Weekday};
use jiff::{Timestamp, tz::TimeZone};
use kyubi_core::inbox::number::room_number;
use kyubi_core::inbox::unloaded::{Missing, missing};
use kyubi_core::layout::PanelId;
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::levels::{Level, direct_marks, level_marks, notifying, total_marks};
use kyubi_core::membership::offers;
use kyubi_core::message_search::{Day, Narrowing, Stretch};
use kyubi_core::thread_rules::{RoomBadge, UnreadCounts, room_badge, thread_badge};
use kyubi_matrix::account::rows::{Membership, RoomEntry, RoomKey, TimelineRow};
use kyubi_settings::groups::DirectCounts;

use super::nav_style::LatestLine;
use super::navigator::{MarkedRooms, NavRow};
use super::{PanelKind, Workspace};
use crate::accounts::AccountModel;
use crate::snapshot::EntrySnap;

/// The time a row's label reads: its minute in `zone`, or none when
/// `ms` is outside what jiff's calendar holds.
pub(super) fn time_text(ms: u64, zone: &TimeZone) -> Option<String> {
    let at = Timestamp::from_millisecond(i64::try_from(ms).ok()?).ok()?;
    let t = zone.to_datetime(at);
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        t.year(),
        t.month(),
        t.day(),
        t.hour(),
        t.minute()
    ))
}

/// When `day` begins in `zone`, in milliseconds since the Unix epoch: the
/// first moment after where the zone's clocks skip its midnight, 0 for a day
/// before the epoch, and `u64::MAX`, which no message has, for a day after
/// the last that jiff's calendar holds.
fn day_start(day: Day, zone: &TimeZone) -> u64 {
    let date = || {
        let (year, month) = (i16::try_from(day.year).ok()?, i8::try_from(day.month).ok()?);
        Date::new(year, month, i8::try_from(day.day).ok()?).ok()
    };
    date()
        .and_then(|date| date.to_zoned_datetime(zone.clone()).ok())
        .map_or(u64::MAX, |start| {
            u64::try_from(start.timestamp().as_millisecond()).unwrap_or(0)
        })
}

/// The moments of the days a search wants (MS-17), in `zone`.
fn stretch_in(narrowing: &Narrowing, zone: &TimeZone) -> Stretch {
    Stretch {
        from: narrowing.first.map(|day| day_start(day, zone)),
        until: narrowing.end.map(|day| day_start(day, zone)),
    }
}

/// [`stretch_in`] in this machine's zone.
pub(super) fn stretch(narrowing: &Narrowing) -> Stretch {
    stretch_in(narrowing, &system_zone())
}

/// All of a time in `zone`, for where a shorter one is drawn (D702): "Wednesday
/// 2026-12-23 10:19:05 UTC+09:00", or none as [`time_text`] has none.
fn whole_in(ms: u64, zone: &TimeZone) -> Option<String> {
    let at = Timestamp::from_millisecond(i64::try_from(ms).ok()?).ok()?;
    let t = at.to_zoned_datetime(zone.clone());
    let offset = if t.offset().is_zero() {
        String::new()
    } else {
        t.strftime("%:z").to_string()
    };
    let clock = t.strftime("%Y-%m-%d %H:%M:%S");
    Some(format!("{} {clock} UTC{offset}", weekday(t.weekday())))
}

/// The day `ms` lies on in `zone`, as a number that grows by one a day, or
/// none as [`time_text`] has none.
pub(super) fn day_number(ms: u64, zone: &TimeZone) -> Option<i64> {
    let at = Timestamp::from_millisecond(i64::try_from(ms).ok()?).ok()?;
    let day = zone.to_datetime(at).date();
    let first = jiff::civil::date(1970, 1, 1);
    Some(i64::from(day.since(first).ok()?.get_days()))
}

/// This device's clock, in milliseconds since the Unix epoch.
pub(super) fn now() -> u64 {
    u64::try_from(Timestamp::now().as_millisecond()).unwrap_or_default()
}

/// [`whole_in`] this machine's zone.
pub(super) fn whole(ms: u64) -> Option<String> {
    whole_in(ms, &system_zone())
}

/// The head of a timeline row's label, "sender, time, text", or
/// "sender, text" for a row without a time it can show.
pub(super) fn row_head_in(sender: &str, time: Option<u64>, text: &str, zone: &TimeZone) -> String {
    match time.and_then(|ms| time_text(ms, zone)) {
        Some(time) => format!("{sender}, {time}, {text}"),
        None => format!("{sender}, {text}"),
    }
}

/// This machine's zone. The one place kyubi reads the OS time zone (rust.md,
/// Sanctioned sites): what it formats is drawn on this machine and never
/// sent.
#[expect(
    clippy::disallowed_methods,
    reason = "kyubi-ui's display formatter, the sanctioned reader of the OS time zone"
)]
pub(super) fn system_zone() -> TimeZone {
    TimeZone::system()
}

/// [`row_head_in`] in this machine's zone.
pub(crate) fn row_head(sender: &str, time: Option<u64>, text: &str) -> String {
    row_head_in(sender, time, text, &system_zone())
}

/// When somebody read a message, to its minute in this machine's zone, for
/// a tooltip: `YYYY-MM-DD HH:MM`.
pub(crate) fn moment(ms: u64) -> Option<String> {
    time_text(ms, &system_zone())
}

/// When somebody read a message, short: its minute if that was today, else
/// the date before it, in this machine's zone.
pub(super) fn today_or_moment(ms: u64) -> Option<String> {
    let zone = system_zone();
    let full = time_text(ms, &zone)?;
    let (date, minute) = full.split_once(' ')?;
    let today = u64::try_from(Timestamp::now().as_millisecond())
        .ok()
        .and_then(|now| time_text(now, &zone));
    let is_today = today.is_some_and(|now| now.split(' ').next() == Some(date));
    Some(if is_today {
        minute.to_owned()
    } else {
        full.clone()
    })
}

/// The minute a row draws beside its sender, `HH:MM` in this machine's
/// zone: the day is on the rule above it.
pub(super) fn clock(ms: u64) -> Option<String> {
    let full = time_text(ms, &system_zone())?;
    full.split_once(' ').map(|(_, minute)| minute.to_owned())
}

/// When something in a list happened, short: its minute if that was within
/// the last day, else its date, in this machine's zone.
pub(super) fn lately(ms: u64) -> Option<String> {
    const DAY: u64 = 24 * 60 * 60 * 1000;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())?;
    let full = time_text(ms, &system_zone())?;
    let (date, minute) = full.split_once(' ')?;
    Some(
        if now.saturating_sub(ms) < DAY {
            minute
        } else {
            date
        }
        .to_owned(),
    )
}

/// The day a rule between rows names, such as "Wednesday 2026-12-16", in
/// this machine's zone. It never says "today", which a timeline left open
/// past midnight would get wrong.
pub(super) fn day(ms: u64) -> Option<String> {
    let at = Timestamp::from_millisecond(i64::try_from(ms).ok()?).ok()?;
    let t = system_zone().to_datetime(at);
    Some(format!(
        "{} {:04}-{:02}-{:02}",
        weekday(t.weekday()),
        t.year(),
        t.month(),
        t.day()
    ))
}

/// A day's name, as the interface has it.
const fn weekday(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

/// A room with nothing unread.
const NOTHING: RoomBadge = RoomBadge {
    unread: false,
    count: 0,
    mentions: 0,
    called: false,
};

/// How much a room of `model` notifies: as at the default level until the
/// account has reported its levels (D501).
pub(super) fn level_of(model: &AccountModel, room: RoomKey) -> Level {
    model.level(room).unwrap_or(Level::Mentions)
}

/// The marks of an entry of `model`: the core's, over the room list's
/// counts, what the account has heard there and not read, which counts the
/// replies in threads too, and the room's level (D501, D1240). `counts` says
/// how a direct chat's number looks (D1245).
pub(super) fn entry_badge(
    model: &AccountModel,
    entry: &RoomEntry,
    counts: DirectCounts,
) -> RoomBadge {
    let number = room_number(
        model.level(entry.room),
        counted(model, entry),
        model.heard.in_room(entry.room),
    );
    direct_marks(number, entry.direct, counts == DirectCounts::Mention)
}

/// How many of the messages that make the number of `entry` are counted alone,
/// and were not heard (IB-42, D1244).
pub(super) fn missing_in(model: &AccountModel, entry: &RoomEntry) -> Missing {
    missing(
        model.level(entry.room),
        counted(model, entry),
        model.heard.in_room(entry.room),
    )
}

/// What the room list counts as unread in `entry`, and what of it notifies at
/// the room's level (D1145): the homeserver's own count of that rests on its
/// push rules, which know nothing of kyubi's levels. Its mentions are those
/// that `@room` counts as for the account (D506).
fn counted(model: &AccountModel, entry: &RoomEntry) -> RoomBadge {
    room_badge(
        UnreadCounts {
            messages: entry.messages,
            notifications: notifies(model, entry),
            mentions: model.mentions_in(entry),
        },
        &[],
    )
}

/// How many of the messages that the room list counts in `entry` notify at
/// the room's level (NL-6).
pub(super) fn notifies(model: &AccountModel, entry: &RoomEntry) -> u64 {
    notifying(
        level_of(model, entry.room),
        entry.messages,
        entry.silent,
        model.mentions_in(entry),
    )
}

/// [`entry_badge`], and for an invitation that waits for an answer a dot,
/// whatever its level.
pub(super) fn entry_marks(
    model: &AccountModel,
    entry: &RoomEntry,
    counts: DirectCounts,
) -> RoomBadge {
    let badge = entry_badge(model, entry, counts);
    RoomBadge {
        unread: badge.unread || offers(Some(entry.membership)).accept,
        ..badge
    }
}

/// What marks of a room or a space say, for a label and a snapshot.
pub(super) fn marks_text(badge: RoomBadge) -> String {
    let mentions = badge.mentions;
    if badge.count > mentions {
        let mut text = format!("{} unread", badge.count);
        if mentions > 0 {
            text.push_str(", ");
            text.push_str(&super::threads::mentions_text(mentions));
        }
        text
    } else if mentions > 0 {
        super::threads::mentions_text(mentions)
    } else if badge.unread {
        "unread".to_owned()
    } else {
        "nothing unread".to_owned()
    }
}

/// An account's membership of a room, as a snapshot names it.
const fn membership_name(membership: Membership) -> &'static str {
    match membership {
        Membership::Joined => "joined",
        Membership::Invited => "invited",
        Membership::Knocked => "asked",
        Membership::Left => "left",
        Membership::Banned => "banned",
    }
}

/// What an entry says of a room the account is not in: that it is invited,
/// or that it has asked to join.
pub(super) fn membership_mark(entry: &RoomEntry) -> Option<&'static str> {
    let offered = offers(Some(entry.membership));
    if offered.accept {
        Some("Invited")
    } else {
        offered.withdraw.then_some("Asked to join")
    }
}

/// A room entry's label: "name, unread, as account", or "name, Invited, as
/// account" with the [`membership_mark`] of a room it is not in.
pub(super) fn entry_label(
    name: &str,
    badge: RoomBadge,
    mark: Option<&str>,
    account: &str,
) -> String {
    let says = mark.map_or_else(|| marks_text(badge), str::to_owned);
    format!("{name}, {says}, as {account}")
}

impl Workspace {
    /// The marks of a room the navigator lists; nothing unread when the
    /// browsed account has no entry for it.
    pub(super) fn nav_badge(&self, room: RoomKey) -> RoomBadge {
        let model = self.accounts.get(self.nav.account);
        model
            .zip(self.nav_entry(room))
            .map_or(NOTHING, |(model, entry)| {
                entry_badge(model, entry, self.direct_counts)
            })
    }

    /// The marks of a panel's tab (D505): a room's those of its row in the
    /// room list, and a thread's the thread's own, by the level of its room.
    /// What else is open about a room, such as its members, has none: nothing
    /// is read there.
    pub(super) fn panel_marks(&self, panel: PanelId) -> RoomBadge {
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => self.room_marks(account, room),
            PanelKind::Thread(account, room, thread) => {
                let model = self.accounts.get(account);
                let held = self.threads.info(account, room, thread);
                model.zip(held).map_or(NOTHING, |(model, (_, info))| {
                    let badge = thread_badge(info.facts(model.room_mentions(room)));
                    let own = RoomBadge {
                        unread: super::threads::wants_reading(badge),
                        count: badge.count,
                        mentions: badge.mentions,
                        called: false,
                    };
                    let shown = level_marks(level_of(model, room), own);
                    self.as_direct(account, room, shown)
                })
            }
            _ => NOTHING,
        }
    }

    /// What a message to everyone in a room counts as for an account.
    pub(super) fn room_mentions(&self, account: usize, room: RoomKey) -> RoomMentions {
        self.accounts
            .get(account)
            .map_or(RoomMentions::Mention, |model| model.room_mentions(room))
    }

    /// Whether a row counts as a mention of the account that shows it.
    pub(super) fn row_mentions(&self, account: usize, room: RoomKey, row: &TimelineRow) -> bool {
        self.accounts
            .get(account)
            .is_some_and(|model| model.mentioned_in(room, row))
    }

    /// The marks of a room as account `account` lists it.
    fn room_marks(&self, account: usize, room: RoomKey) -> RoomBadge {
        self.accounts.get(account).map_or(NOTHING, |model| {
            let entry = model.rooms.iter().find(|entry| entry.room == room);
            entry.map_or(NOTHING, |entry| {
                entry_marks(model, entry, self.direct_counts)
            })
        })
    }

    /// `marks` of a part of a room, as a direct chat's look (NL-15).
    fn as_direct(&self, account: usize, room: RoomKey, marks: RoomBadge) -> RoomBadge {
        let model = self.accounts.get(account);
        let entry = model.and_then(|model| model.rooms.iter().find(|entry| entry.room == room));
        let direct = entry.is_some_and(|entry| entry.direct);
        direct_marks(marks, direct, self.direct_counts == DirectCounts::Mention)
    }

    /// Whether a number of `count` unread messages of a room, `mentions` among
    /// them, has a mention's look (NL-15).
    pub(super) fn is_called(
        &self,
        (account, room): (usize, RoomKey),
        count: u64,
        mentions: u64,
    ) -> bool {
        let marks = RoomBadge {
            unread: true,
            count,
            mentions,
            called: false,
        };
        self.as_direct(account, room, marks).called
    }

    /// The marks of a collapsed group of tabs together: each room and each
    /// thread once, though it has several tabs, and as itself in each account.
    /// A room's number holds those of its threads (D1240), so a thread whose
    /// room has a tab here too adds no number of its own. What a timed mute
    /// holds for is left out, as of every sum.
    pub(super) fn group_marks(&self, panels: &[PanelId]) -> RoomBadge {
        let kinds: Vec<PanelKind> = panels.iter().map(|p| self.panel_kind(*p)).collect();
        let marks: Vec<(u64, RoomBadge)> = panels
            .iter()
            .zip(&kinds)
            .filter(|(_, kind)| match **kind {
                PanelKind::Timeline(account, room) | PanelKind::Thread(account, room, _) => {
                    !self.is_hushed(account, room)
                }
                _ => true,
            })
            .map(|(panel, kind)| {
                let first = kinds.iter().position(|other| other == kind);
                let own = self.panel_marks(*panel);
                let counted = matches!(kind, PanelKind::Thread(account, room, _)
                    if kinds.contains(&PanelKind::Timeline(*account, *room)));
                let marks = if counted {
                    RoomBadge {
                        unread: own.unread,
                        ..NOTHING
                    }
                } else {
                    own
                };
                (first.unwrap_or_default() as u64, marks)
            })
            .collect();
        total_marks(&marks)
    }

    /// `label` with what `marks` say after it, where they say anything.
    pub(super) fn with_marks(label: String, marks: RoomBadge) -> String {
        if marks.unread {
            format!("{label}, {}", marks_text(marks))
        } else {
            label
        }
    }

    /// The marks of a row of the navigator's tree, and the latest message it
    /// shows. A folded subspace has the marks of the rooms it hides too
    /// (D501), and a subspace shows its own latest message only while that
    /// is unread (D454).
    pub(super) fn row_shows(&self, row: &NavRow) -> (RoomBadge, Option<LatestLine>) {
        if !row.space {
            return (self.nav_badge(row.room), self.nav_latest(row.room));
        }
        let account = self.nav.account;
        let marked = if row.open {
            MarkedRooms::default()
        } else {
            self.marked_rooms(account)
        };
        let shown = self.space_row(account, &marked, row.room, row.open);
        let latest = shown.says.then(|| self.nav_latest(row.room)).flatten();
        (shown.badge, latest)
    }

    /// The snapshot of the navigator's row at `index`.
    pub(super) fn nav_entry_snap(&self, index: usize, row: NavRow) -> EntrySnap {
        let (badge, latest) = self.row_shows(&row);
        EntrySnap {
            account: self.nav.account + 1,
            room: row.room.0,
            name: row.name,
            depth: row.depth,
            space: row.space,
            open: row.open,
            selected: index == self.nav.selection,
            marked: self.entry_is_ticked(row.room),
            unread: badge.unread,
            count: badge.count,
            mentions: badge.mentions,
            muted: self.room_is_muted(self.nav.account, row.room),
            level: self
                .accounts
                .get(self.nav.account)
                .and_then(|model| model.levels.get(&row.room))
                .map(|known| super::quiet::level_name(known.level)),
            sign: self
                .room_sign(self.nav.account, row.room)
                .filter(|_| !row.space)
                .map(super::quiet::sign_name),
            membership: self
                .nav_entry(row.room)
                .map_or("joined", |e| membership_name(e.membership)),
            latest: latest.map(|line| line.said()),
        }
    }
}

/// A log record's time as the log view draws it (D108): `HH:MM:SS.mmm` in
/// this machine's zone, or none when `ms` is outside jiff's calendar.
pub(super) fn log_time(ms: u64) -> Option<String> {
    let at = Timestamp::from_millisecond(i64::try_from(ms).ok()?).ok()?;
    let t = system_zone().to_datetime(at);
    Some(format!(
        "{:02}:{:02}:{:02}.{:03}",
        t.hour(),
        t.minute(),
        t.second(),
        t.millisecond()
    ))
}

#[cfg(test)]
mod tests {
    use jiff::tz::{TimeZone, offset};
    use kyubi_core::levels::{Level, LevelFrom, RoomLevel};
    use kyubi_matrix::account::rows::{RoomEntry, RoomKey};
    use kyubi_matrix::account::search::narrowed;
    use kyubi_settings::groups::DirectCounts;

    use super::super::preset_tests::account_one;
    use super::{
        entry_badge, entry_label, entry_marks, row_head_in, stretch_in, time_text, whole_in,
    };

    /// 2026-12-13 09:05:30.250 UTC.
    const MS: u64 = 1_797_152_730_250;

    #[test]
    fn a_rows_label_reads_its_minute_in_the_zone() {
        assert_eq!(
            row_head_in("Carol", Some(MS), "Hello", &TimeZone::UTC),
            "Carol, 2026-12-13 09:05, Hello"
        );
        // Ten hours east is the same evening; ten hours west, the evening
        // before.
        let east = TimeZone::fixed(offset(10));
        assert_eq!(time_text(MS, &east).as_deref(), Some("2026-12-13 19:05"));
        let west = TimeZone::fixed(offset(-10));
        assert_eq!(time_text(MS, &west).as_deref(), Some("2026-12-12 23:05"));
        assert_eq!(
            time_text(0, &TimeZone::UTC).as_deref(),
            Some("1970-01-01 00:00")
        );
    }

    /// The days a search names are this computer's, from their first moment
    /// to the first of the next, also where its clocks skip midnight.
    #[test]
    fn a_searchs_days_begin_when_the_zones_do() {
        let stretch = |query: &str, zone: &TimeZone| {
            let stretch = stretch_in(&narrowed(query), zone);
            (stretch.from, stretch.until)
        };
        let utc = TimeZone::UTC;
        assert_eq!(stretch("tea", &utc), (None, None));
        let (from, until) = stretch("after:2026-12-12 before:2026-12-14", &utc);
        assert_eq!(from, Some(1_797_120_000_000));
        assert_eq!(until, Some(1_797_120_000_000 + 86_400_000));
        let hour = 3_600_000;
        let west = TimeZone::fixed(offset(-10));
        let east = TimeZone::fixed(offset(10));
        let day = "after:2026-12-12";
        assert_eq!(stretch(day, &west).0, Some(1_797_120_000_000 + 10 * hour));
        assert_eq!(stretch(day, &east).0, Some(1_797_120_000_000 - 10 * hour));
        // Sao Paulo's clocks went from midnight to one on 2015-10-18.
        let skips = TimeZone::posix("<-03>3<-02>,M10.3.0/0,M2.3.0/0").expect("a zone");
        assert_eq!(
            stretch("before:2015-10-18", &skips).1,
            stretch("before:2015-10-18", &TimeZone::fixed(offset(-3))).1
        );
        // Before the epoch, and after the last day there is.
        assert_eq!(stretch("before:1812", &utc).1, Some(0));
        assert_eq!(stretch("after:9999", &utc).0, Some(u64::MAX));
    }

    /// D702: with the day, the second and the offset, a negative and a half
    /// one too.
    #[test]
    fn a_whole_time_leaves_nothing_out() {
        let whole = |zone: &TimeZone| whole_in(MS, zone);
        assert_eq!(
            whole(&TimeZone::UTC).as_deref(),
            Some("Sunday 2026-12-13 09:05:30 UTC")
        );
        assert_eq!(
            whole(&TimeZone::fixed(offset(-10))).as_deref(),
            Some("Saturday 2026-12-12 23:05:30 UTC-10:00")
        );
        let half = jiff::tz::Offset::from_seconds(5 * 3600 + 1800).expect("an offset");
        assert_eq!(
            whole(&TimeZone::fixed(half)).as_deref(),
            Some("Sunday 2026-12-13 14:35:30 UTC+05:30")
        );
        assert_eq!(whole_in(u64::MAX, &TimeZone::UTC), None);
    }

    #[test]
    fn a_time_no_calendar_holds_is_left_out() {
        // Past jiff's year 9999, and past i64.
        for ms in [300_000_000_000_000, u64::MAX] {
            assert_eq!(time_text(ms, &TimeZone::UTC), None);
            assert_eq!(
                row_head_in("Carol", Some(ms), "Hello", &TimeZone::UTC),
                "Carol, Hello"
            );
        }
        assert_eq!(
            row_head_in("Carol", None, "Hello", &TimeZone::UTC),
            "Carol, Hello"
        );
    }

    fn entry(messages: u64, notifications: u64, highlights: u64) -> RoomEntry {
        RoomEntry {
            membership: kyubi_matrix::account::rows::Membership::Joined,
            room: RoomKey(1),
            name: "general".to_owned(),
            direct: false,
            highlights,
            everyone: 0,
            silent: 0,
            messages,
            notifications,
            space: false,
            encrypted: true,
            topic: None,
            face: kyubi_matrix::account::avatars::Face::default(),
            address: "#room:example.org".to_owned(),
            direct_with: Vec::new(),
            latest: None,
        }
    }

    /// NL-4 and D1145: the number is that of the messages that notify at each
    /// level, and the dot stands for anything else unread. Before the account has
    /// reported a level the room is marked as at the default one.
    #[test]
    fn an_entry_is_marked_by_its_level() {
        let mut model = account_one();
        let read = entry(0, 0, 0);
        let busy = entry(7, 3, 1);
        let active = entry(2, 2, 0);
        let cases = [
            (None, [(false, 0), (true, 1), (true, 0)]),
            (Some(Level::All), [(false, 0), (true, 7), (true, 2)]),
            (Some(Level::Mentions), [(false, 0), (true, 1), (true, 0)]),
            (Some(Level::Quiet), [(false, 0), (true, 1), (false, 0)]),
            (Some(Level::Mute), [(false, 0), (false, 0), (false, 0)]),
        ];
        for (level, expected) in cases {
            model.levels = level
                .map(|level| {
                    let from = LevelFrom::Room;
                    (RoomKey(1), RoomLevel { level, from })
                })
                .into_iter()
                .collect();
            let marks = [&read, &busy, &active].map(|entry| {
                let badge = entry_badge(&model, entry, DirectCounts::Mention);
                (badge.unread, badge.count)
            });
            assert_eq!(marks, expected);
        }
        let label = |entry| {
            let badge = entry_badge(&account_one(), entry, DirectCounts::Mention);
            entry_label("general", badge, None, "work")
        };
        assert_eq!(label(&read), "general, nothing unread, as work");
        assert_eq!(label(&busy), "general, 1 mention, as work");
        assert_eq!(label(&active), "general, unread, as work");
        let says = |count, mentions| {
            super::marks_text(super::RoomBadge {
                unread: true,
                count,
                mentions,
                called: false,
            })
        };
        assert_eq!(says(7, 1), "7 unread, 1 mention");
        assert_eq!(says(2, 0), "2 unread");
    }

    /// An invitation has its dot in a total whatever its level.
    #[test]
    fn an_invitation_keeps_its_dot() {
        let mut model = account_one();
        let level = Level::Mute;
        let from = LevelFrom::Outer;
        model.levels.insert(RoomKey(1), RoomLevel { level, from });
        let mut invited = entry(0, 0, 0);
        invited.membership = kyubi_matrix::account::rows::Membership::Invited;
        assert!(!entry_badge(&model, &invited, DirectCounts::Mention).unread);
        let marks = entry_marks(&model, &invited, DirectCounts::Mention);
        assert!(marks.unread && marks.count == 0);
    }
}
