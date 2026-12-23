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
//! The unread count is the core's room badge (TH-6, TH-7) over the room
//! list's counts, without threads: the room list does not count threads
//! in the first release (the owner's decision of 2026-12-06,
//! features-and-mscs.md, Threads).

use jiff::civil::Weekday;
use jiff::{Timestamp, tz::TimeZone};
use kyubi_core::membership::offers;
use kyubi_core::thread_rules::{RoomBadge, UnreadCounts, room_badge};
use kyubi_matrix::account::rows::{Membership, RoomEntry, RoomKey};

use super::Workspace;
use super::navigator::NavRow;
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
    let weekday = match t.weekday() {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    };
    Some(format!(
        "{weekday} {:04}-{:02}-{:02}",
        t.year(),
        t.month(),
        t.day()
    ))
}

/// A room entry's badge: the core's, over the room list's counts.
pub(super) fn entry_badge(entry: &RoomEntry) -> RoomBadge {
    room_badge(
        UnreadCounts {
            messages: entry.messages,
            notifications: entry.notifications,
            mentions: entry.highlights,
        },
        &[],
    )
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

/// Whether an entry calls for attention: something unread, or an invitation
/// that waits for an answer.
pub(super) fn entry_calls(entry: &RoomEntry) -> bool {
    entry_badge(entry).unread || offers(Some(entry.membership)).accept
}

/// [`entry_calls`], and whether the room mentions the account.
pub(super) fn entry_marks(entry: &RoomEntry) -> (bool, bool) {
    (entry_calls(entry), entry_badge(entry).mentions > 0)
}

/// A room entry's label: "name, unread, as account", or "name, Invited, as
/// account" with the [`membership_mark`] of a room it is not in.
pub(super) fn entry_label(
    name: &str,
    badge: RoomBadge,
    mark: Option<&str>,
    account: &str,
) -> String {
    let says = mark.map_or_else(|| super::threads::room_badge_text(badge), str::to_owned);
    format!("{name}, {says}, as {account}")
}

impl Workspace {
    /// The badge of a room the navigator lists; nothing unread when the
    /// browsed account has no entry for it.
    pub(super) fn nav_badge(&self, room: RoomKey) -> RoomBadge {
        self.nav_entry(room).map_or(
            RoomBadge {
                unread: false,
                count: 0,
                mentions: 0,
            },
            entry_badge,
        )
    }

    /// The snapshot of the navigator's row at `index`.
    pub(super) fn nav_entry_snap(&self, index: usize, row: NavRow) -> EntrySnap {
        let badge = self.nav_badge(row.room);
        EntrySnap {
            account: self.nav.account + 1,
            room: row.room.0,
            name: row.name,
            depth: row.depth,
            space: row.space,
            open: row.open,
            selected: index == self.nav.selection,
            unread: badge.unread,
            count: badge.count,
            mentions: badge.mentions,
            muted: self.room_is_muted(self.nav.account, row.room),
            membership: self
                .nav_entry(row.room)
                .map_or("joined", |e| membership_name(e.membership)),
            latest: self.nav_latest(row.room),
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
    use kyubi_matrix::account::rows::{RoomEntry, RoomKey};

    use super::{entry_badge, entry_label, row_head_in, time_text};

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

    #[test]
    fn a_room_entrys_label_carries_the_core_badge() {
        let quiet = entry_badge(&entry(0, 0, 0));
        assert!(!quiet.unread);
        assert_eq!((quiet.count, quiet.mentions), (0, 0));
        assert_eq!(
            entry_label("general", quiet, None, "work"),
            "general, nothing unread, as work"
        );
        let busy = entry_badge(&entry(7, 3, 1));
        // TH-6: the count is the larger of notifications and mentions.
        assert!(busy.unread);
        assert_eq!((busy.count, busy.mentions), (3, 1));
        assert_eq!(
            entry_label("general", busy, None, "work"),
            "general, 3 unread, 1 mention, as work"
        );
        // TH-7: an unread message that does not notify still marks the
        // room unread.
        let read_only = entry_badge(&entry(2, 0, 0));
        assert!(read_only.unread);
        assert_eq!((read_only.count, read_only.mentions), (0, 0));
    }
}
