// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The parts of accessible labels that need more than a row's text or a
//! room's name ([ui-and-keyboard.md,
//! Accessibility](../../../../docs/ui-and-keyboard.md#accessibility)): a
//! timeline row's time, in "sender, time, text", and a room entry's
//! unread count.
//!
//! The time is the event's `origin_server_ts`, shown in this machine's
//! zone as one fixed `YYYY-MM-DD HH:MM`. [`row_head`] is the display
//! formatter `clippy.toml` sanctions to read the OS time zone: nothing it
//! reads leaves the machine, and the profile's `m.tz` is still never
//! filled from it (privacy-and-security.md, Timezone).
//! The sender's server sets the time, so a value outside what a calendar
//! holds leaves the time out of the label instead of failing the row.
//!
//! The unread count is the core's room badge (TH-6, TH-7) over the room
//! list's counts, without threads: the room list does not count threads
//! in the first release (the owner's decision of 2026-12-06,
//! features-and-mscs.md, Threads).

use jiff::{Timestamp, tz::TimeZone};
use kyubi_core::thread_rules::{RoomBadge, UnreadCounts, room_badge};
use kyubi_matrix::account::rows::RoomEntry;

use super::Workspace;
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

/// [`row_head_in`] in this machine's zone. The one place kyubi reads the
/// OS time zone (rust.md, Sanctioned sites): the label is drawn on this
/// machine and never sent.
#[expect(
    clippy::disallowed_methods,
    reason = "kyubi-ui's display formatter, the sanctioned reader of the OS time zone"
)]
pub(super) fn row_head(sender: &str, time: Option<u64>, text: &str) -> String {
    row_head_in(sender, time, text, &TimeZone::system())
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

/// A room entry's label: "name, unread, as account".
pub(super) fn entry_label(name: &str, badge: RoomBadge, account: &str) -> String {
    format!(
        "{name}, {}, as {account}",
        super::threads::room_badge_text(badge)
    )
}

impl Workspace {
    /// The browsed tab's room entry at `index`, in `nav_rooms`' order.
    fn nav_entry(&self, index: usize) -> Option<&RoomEntry> {
        self.accounts
            .get(self.nav.account)
            .filter(|m| m.tab_rooms_for == Some(self.nav.tab))
            .and_then(|m| m.tab_rooms.get(index))
    }

    /// The badge of the browsed tab's room entry at `index`; nothing
    /// unread when there is none.
    fn nav_badge(&self, index: usize) -> RoomBadge {
        self.nav_entry(index).map_or(
            RoomBadge {
                unread: false,
                count: 0,
                mentions: 0,
            },
            entry_badge,
        )
    }

    /// The label of the navigator's room entry at `index`.
    pub(super) fn nav_entry_label(&self, index: usize, name: &str, account: &str) -> String {
        entry_label(name, self.nav_badge(index), account)
    }

    /// The snapshot of the navigator's room entry at `index`.
    pub(super) fn nav_entry_snap(&self, index: usize, room: u64, name: String) -> EntrySnap {
        let badge = self.nav_badge(index);
        EntrySnap {
            account: self.nav.account + 1,
            room,
            name,
            selected: index == self.nav.selection,
            unread: badge.unread,
            count: badge.count,
            mentions: badge.mentions,
        }
    }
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
            room: RoomKey(1),
            name: "general".to_owned(),
            direct: false,
            highlights,
            messages,
            notifications,
        }
    }

    #[test]
    fn a_room_entrys_label_carries_the_core_badge() {
        let quiet = entry_badge(&entry(0, 0, 0));
        assert!(!quiet.unread);
        assert_eq!((quiet.count, quiet.mentions), (0, 0));
        assert_eq!(
            entry_label("general", quiet, "work"),
            "general, nothing unread, as work"
        );
        let busy = entry_badge(&entry(7, 3, 1));
        // TH-6: the count is the larger of notifications and mentions.
        assert!(busy.unread);
        assert_eq!((busy.count, busy.mentions), (3, 1));
        assert_eq!(
            entry_label("general", busy, "work"),
            "general, 3 unread, 1 mentions, as work"
        );
        // TH-7: an unread message that does not notify still marks the
        // room unread.
        let read_only = entry_badge(&entry(2, 0, 0));
        assert!(read_only.unread);
        assert_eq!((read_only.count, read_only.mentions), (0, 0));
    }
}
