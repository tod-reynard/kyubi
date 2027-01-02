// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The desktop notification of an invitation (verification.md, component 206;
//! [D1248](../../../docs/architecture.md#decision-records)).
//!
//! Anybody can invite an account, and whoever does chooses their own name and
//! the room's. So the user says whose invitations notify, the notification names
//! nobody unless its content level shows senders, and several in a row make one
//! notification that is posted twice at most. The inbox lists every invitation,
//! whatever this decides.
//!
//! - [`invite_notice`]: what is posted for an invitation that came.
use vstd::prelude::*;

use crate::notify::ContentLevel;

verus! {

/// Whose invitations notify: `notifications.messages.invites`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Inviters {
    /// Everybody's.
    All,
    /// Those of people that the account has a direct chat with.
    Known,
    /// Nobody's.
    None,
}

/// An invitation that came while the account is connected, and what holds for
/// it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Invited {
    /// Whether the account is joined to a direct chat with whoever invites it.
    pub known: bool,
    /// Whether another account of the profile invites it, and
    /// `notifications.messages.from_own_accounts` is off.
    pub own: bool,
    /// Whose invitations notify.
    pub inviters: Inviters,
    /// `notifications.messages.enabled`.
    pub enabled: bool,
    /// Whether the account is muted, by its level or for a while, or the room.
    pub muted: bool,
    /// Whether the quiet hours hold.
    pub quiet_hours: bool,
    /// Whether the account is in do-not-disturb.
    pub do_not_disturb: bool,
    /// `notifications.details.content`.
    pub content: ContentLevel,
    /// `notifications.details.show_room`.
    pub show_room: bool,
}

/// The invitations that came in a row to one account.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// When the last of them came that would have notified, in milliseconds.
    pub last: u64,
    /// Whether the notification says that they are several.
    pub several: bool,
}

/// Why nothing is posted for an invitation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// The user doesn't want to be told of it.
    Inviter,
    /// Another account of the profile sent it.
    OwnAccount,
    /// `notifications.messages.enabled` is off.
    Disabled,
    /// The account or the room is muted.
    Muted,
    /// The quiet hours hold.
    QuietHours,
    /// The account is in do-not-disturb.
    DoNotDisturb,
    /// The notification that is there says that several came.
    Several,
}

/// What is posted for an invitation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// Nothing, and why.
    Silent(Kept),
    /// A notification of this one alone.
    One {
        /// Whether it names who invites.
        sender: bool,
        /// Whether it names the room.
        room: bool,
    },
    /// In place of the last one, that several came. It names nobody.
    Several,
}

/// For how long after an invitation the next one is in a row with it.
pub const ROW_MS: u64 = 60_000;

/// IN-1. Why an invitation is kept silent, whatever came before it: the first
/// reason that holds, or none.
pub closed spec fn spec_kept(of: Invited) -> Option<Kept> {
    if !of.enabled {
        Some(Kept::Disabled)
    } else if of.inviters is None || of.inviters is Known && !of.known {
        Some(Kept::Inviter)
    } else if of.own {
        Some(Kept::OwnAccount)
    } else if of.muted {
        Some(Kept::Muted)
    } else if of.quiet_hours {
        Some(Kept::QuietHours)
    } else if of.do_not_disturb {
        Some(Kept::DoNotDisturb)
    } else {
        None
    }
}

/// IN-3. Whether an invitation at `now` is in a row with those before. A clock
/// that was set back ends no row.
pub closed spec fn spec_in_row(row: Option<Row>, now: u64) -> bool {
    row matches Some(row) && now < row.last + ROW_MS
}

/// IN-1 to IN-3. What is posted, and the row afterwards.
pub closed spec fn spec_invite_notice(of: Invited, row: Option<Row>, now: u64) -> (
    Notice,
    Option<Row>,
) {
    match spec_kept(of) {
        Some(why) => (Notice::Silent(why), row),
        None => if !spec_in_row(row, now) {
            let names = !(of.content is Generic);
            (
                Notice::One { sender: names, room: names && of.show_room },
                Some(Row { last: now, several: false }),
            )
        } else {
            let after = Some(Row { last: now, several: true });
            (
                if row->0.several {
                    Notice::Silent(Kept::Several)
                } else {
                    Notice::Several
                },
                after,
            )
        },
    }
}

/// Decides what is posted for an invitation that came to an account at `now`.
/// `row` is what this answered last for the account, with `None` at first.
///
/// - IN-1: nothing where the user wants none of this person's, of their own
///   accounts', or of any, or where notifications are off, the account or the room is muted, the quiet
///   hours hold or it is in do-not-disturb. Such an invitation is in no row.
/// - IN-2: a notification names who invites only where its content level shows
///   senders, and the room only where rooms are named as well. One of several
///   names nobody.
/// - IN-3: an invitation within a minute of the last is in a row with it. The
///   second of a row replaces the notification by one that says that several
///   came, and those after it post nothing.
///
/// The function has no precondition and never panics.
pub fn invite_notice(of: Invited, row: Option<Row>, now: u64) -> (answer: (Notice, Option<Row>))
    ensures
        answer == spec_invite_notice(of, row, now),
        // IN-1, in literal terms.
        !(answer.0 is Silent) ==> of.enabled && !of.own && !of.muted && !of.quiet_hours
            && !of.do_not_disturb && (of.inviters is All || of.inviters is Known && of.known),
        of.enabled && !of.own && !of.muted && !of.quiet_hours && !of.do_not_disturb && (
        of.inviters is All || of.inviters is Known && of.known) ==> !(answer.0 is Silent)
            || answer.0 == (Notice::Silent(Kept::Several)),
        answer.0 is Silent && answer.0 != Notice::Silent(Kept::Several) ==> answer.1 == row,
        // IN-2.
        answer.0 matches Notice::One { sender, room } ==> {
            &&& sender <==> !(of.content is Generic)
            &&& room <==> sender && of.show_room
        },
        // IN-3.
        answer.0 is One ==> row is None || now - row->0.last >= 60_000,
        answer.0 is Several ==> row is Some && !row->0.several && now - row->0.last < 60_000,
{
    if !of.enabled {
        return (Notice::Silent(Kept::Disabled), row);
    }
    let wanted = match of.inviters {
        Inviters::All => true,
        Inviters::Known => of.known,
        Inviters::None => false,
    };
    if !wanted {
        return (Notice::Silent(Kept::Inviter), row);
    }
    if of.own {
        return (Notice::Silent(Kept::OwnAccount), row);
    }
    if of.muted {
        return (Notice::Silent(Kept::Muted), row);
    }
    if of.quiet_hours {
        return (Notice::Silent(Kept::QuietHours), row);
    }
    if of.do_not_disturb {
        return (Notice::Silent(Kept::DoNotDisturb), row);
    }
    let (in_row, several) = match row {
        Some(held) => (now < held.last || now - held.last < ROW_MS, held.several),
        None => (false, false),
    };
    if !in_row {
        let names = !matches!(of.content, ContentLevel::Generic);
        return (
            Notice::One { sender: names, room: names && of.show_room },
            Some(Row { last: now, several: false }),
        );
    }
    let after = Some(Row { last: now, several: true });
    if several {
        (Notice::Silent(Kept::Several), after)
    } else {
        (Notice::Several, after)
    }
}

/// The notifications posted for a run of invitations, each with its time, and
/// the row after them.
pub closed spec fn spec_posted(run: Seq<(Invited, u64)>, row: Option<Row>) -> (nat, Option<Row>)
    decreases run.len(),
{
    if run.len() == 0 {
        (0, row)
    } else {
        let before = spec_posted(run.drop_last(), row);
        let (notice, after) = spec_invite_notice(run.last().0, before.1, run.last().1);
        (
            before.0 + if notice is Silent {
                0nat
            } else {
                1nat
            },
            after,
        )
    }
}

/// IN-3. However many come, each within a minute of the one before, at most two
/// notifications are posted for them.
pub proof fn lemma_in3_a_row_posts_two(run: Seq<(Invited, u64)>)
    requires
        forall|i: int, j: int|
            0 <= i < j < run.len() ==> #[trigger] run[i].1 <= #[trigger] run[j].1,
        forall|i: int| 0 < i < run.len() ==> #[trigger] run[i].1 < run[i - 1].1 + 60_000,
        // Each would notify by itself.
        forall|i: int| 0 <= i < run.len() ==> spec_kept(#[trigger] run[i].0) is None,
    ensures
        spec_posted(run, None).0 <= 2,
        run.len() > 0 ==> spec_posted(run, None).1 == Some(
            Row { last: run.last().1, several: run.len() > 1 },
        ),
        run.len() == 1 ==> spec_posted(run, None).0 == 1,
    decreases run.len(),
{
    if run.len() > 0 {
        let less = run.drop_last();
        lemma_in3_a_row_posts_two(less);
        if run.len() > 1 {
            assert(less.last() == run[run.len() - 2]);
            assert(run.last() == run[run.len() - 1]);
        }
        if run.len() == 2 {
            assert(less.len() == 1);
        }
    }
}

/// IN-1 to IN-3 in values: somebody the account knows invites it at 0, and it is
/// told with their name; again at 59 seconds, and it is told that several came;
/// at 118 seconds nothing; and at 178 seconds again with the name. Somebody it
/// doesn't know is told of only at `All`.
pub proof fn lemma_in_values()
    ensures
        ({
            let of = Invited {
                known: true,
                own: false,
                inviters: Inviters::Known,
                enabled: true,
                muted: false,
                quiet_hours: false,
                do_not_disturb: false,
                content: ContentLevel::Sender,
                show_room: false,
            };
            let stranger = Invited { known: false, ..of };
            let named = Notice::One { sender: true, room: false };
            let row = |last: u64, several: bool| Some(Row { last, several });
            &&& spec_invite_notice(of, None, 0) == (named, row(0, false))
            &&& spec_invite_notice(of, row(0, false), 59_000) == (
                Notice::Several,
                row(59_000, true),
            )
            &&& spec_invite_notice(of, row(59_000, true), 118_000) == (
                Notice::Silent(Kept::Several),
                row(118_000, true),
            )
            &&& spec_invite_notice(of, row(118_000, true), 178_000) == (named, row(178_000, false))
            &&& spec_invite_notice(stranger, None, 0) == (
                Notice::Silent(Kept::Inviter),
                None::<Row>,
            )
            &&& spec_invite_notice(
                Invited { inviters: Inviters::All, content: ContentLevel::Generic, ..stranger },
                None,
                0,
            ).0 == Notice::One { sender: false, room: false }
        }),
{
}

} // verus!
