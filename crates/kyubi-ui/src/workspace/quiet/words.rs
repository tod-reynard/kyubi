// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The words of mutes, of levels and of "Does this notify?" (D340, D342,
//! D500, D502). Which reason
//! applies is the core's; this file has a sentence for each, and the button
//! that leads to what decided, where kyubi can change it.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::levels::{Level, LevelFrom, RoomLevel};
use kyubi_core::notify::Silence;
use kyubi_core::quiet::{Mute, Outlook, PushRule, Quiet, Reason, RoomPush, Why};

use super::actions::{For, LevelArg};
use super::dialog::Run;
use super::levels::LevelFacts;
use crate::workspace::labels;

/// What the dialog says of a mute.
pub(super) const MUTE: &str = "Kyubi shows no notification for it on this computer, not even \
     for a mention. Your homeserver and your other devices are not told.";

/// The lengths the dialog offers: the button's ID, its words and the
/// length.
pub(super) const LENGTHS: [(&str, &str, For); 5] = [
    ("hour", "For 1 hour", For::Minutes(60)),
    ("three_hours", "For 3 hours", For::Minutes(3 * 60)),
    ("eight_hours", "For 8 hours", For::Minutes(8 * 60)),
    ("morning", "Until 08:00", For::Morning),
    ("always", "Until I take it off", For::Always),
];

/// The levels as the dialog offers them: each with its button's ID, its
/// words and what it means.
pub(super) const LEVELS: [(Level, &str, &str, &str); 4] = [
    (
        Level::All,
        "all",
        "All messages",
        "Every message notifies. A number still counts only mentions.",
    ),
    (
        Level::Mentions,
        "mentions",
        "Mentions and keywords",
        "Other messages leave a dot.",
    ),
    (
        Level::Quiet,
        "quiet",
        "Mentions and keywords, no unread dot",
        "Other messages leave no mark.",
    ),
    (
        Level::Mute,
        "mute",
        "Mute",
        "Nothing notifies or leaves a mark, not even a mention.",
    ),
];

/// The checkbox for messages to everyone (D506), and what it means.
pub(super) const ROOM_MENTIONS: (&str, &str) = (
    "@room counts as a mention",
    "Without this, a message to everyone follows the level like any other. One that also names \
     you or has a keyword still counts.",
);

/// A value of `notifications.messages.room_mentions`.
pub(super) const fn room_mentions_name(counts: RoomMentions) -> &'static str {
    match counts {
        RoomMentions::Mention => "mention",
        RoomMentions::Ordinary => "message",
    }
}

/// What a level adds to what it means while another app set it for the room
/// (D1444). The icon in the room list says the same.
pub(super) const IN_ANOTHER_APP: &str = "Set for this room in another app.";

/// What the choice of the default says: which level that is, and what becomes
/// of the one that another app set.
pub(super) fn default_says(default: Level, leaves: bool) -> String {
    let label = level_label(default);
    if leaves {
        format!("{label}. Kyubi then leaves aside what another app set.")
    } else {
        label.to_owned()
    }
}

/// A level as `notifications.messages.level` names it.
pub(in crate::workspace) const fn level_name(level: Level) -> &'static str {
    match level {
        Level::All => "all",
        Level::Mentions => "mentions",
        Level::Quiet => "quiet",
        Level::Mute => "mute",
    }
}

/// A level in words.
pub(super) const fn level_label(level: Level) -> &'static str {
    match level {
        Level::All => LEVELS[0].2,
        Level::Mentions => LEVELS[1].2,
        Level::Quiet => LEVELS[2].2,
        Level::Mute => LEVELS[3].2,
    }
}

impl From<Level> for LevelArg {
    fn from(level: Level) -> Self {
        match level {
            Level::All => Self::All,
            Level::Mentions => Self::Mentions,
            Level::Quiet => Self::Quiet,
            Level::Mute => Self::Mute,
        }
    }
}

impl LevelArg {
    /// The level; none for the default.
    pub(super) const fn level(self) -> Option<Level> {
        match self {
            Self::Default | Self::OtherApp => None,
            Self::All => Some(Level::All),
            Self::Mentions => Some(Level::Mentions),
            Self::Quiet => Some(Level::Quiet),
            Self::Mute => Some(Level::Mute),
        }
    }
}

/// What the dialog of the levels says: where the level comes from.
pub(super) fn level(facts: &LevelFacts) -> Vec<String> {
    let here = if facts.space { "space" } else { "room" };
    let level = level_label(facts.level.level);
    let first = if facts.locked {
        format!("A policy decides here, whatever you choose: {level}.")
    } else if facts.in_file {
        format!("This account's settings file sets the level of this {here}.")
    } else if facts.own.is_some() {
        format!("This {here} has a level of its own.")
    } else if facts.account_muted {
        "This account is muted, and nothing is set here, so this room is silent too.".to_owned()
    } else {
        match facts.level.from {
            LevelFrom::Homeserver => format!(
                "Another app set this room to: {level}. Kyubi follows that until you choose \
                 here."
            ),
            LevelFrom::Direct | LevelFrom::Outer if facts.other.is_some() => {
                let other = facts.other.map_or("", level_label);
                format!("Another app set this room to: {other}. Here the default applies instead.")
            }
            LevelFrom::Direct => {
                "Nothing is set here, so your level for direct messages applies.".to_owned()
            }
            LevelFrom::Room | LevelFrom::Outer => match &facts.set_by {
                Some(scope) => {
                    format!("Nothing is set here, so the level of {scope} applies.")
                }
                None => "Nothing is set here, so the default applies.".to_owned(),
            },
        }
    };
    let mut text = vec![first];
    if facts.space {
        text.push(
            "The level counts for each room that has none of its own and names this space as its \
             main one. A room can be listed here without naming it, and then follows the \
             account: set such a room by itself. Direct messages follow their own setting."
                .to_owned(),
        );
    }
    text
}

/// Which level a room has and where it comes from, for an answer that rests
/// on it (D502).
fn level_says(level: RoomLevel) -> String {
    let label = level_label(level.level);
    match level.from {
        LevelFrom::Room => format!("This room is set to: {label}."),
        LevelFrom::Homeserver => format!("Another app set this room to: {label}."),
        LevelFrom::Direct => format!("Your direct messages are set to: {label}."),
        LevelFrom::Outer => {
            format!("This room has no level of its own, and what it follows is set to: {label}.")
        }
    }
}

/// What an answer that rests on the push rules adds.
const RULES: &str = "These rules are kept on your homeserver, and all your clients follow \
     them. Kyubi cannot change them yet, but other clients can.";

/// How long `mute` lasts, at time `now` in `zone`: "until 08:00", with the
/// day where it is another one.
pub(super) fn until(mute: Mute, now: u64, zone: &TimeZone) -> String {
    let Mute::Until(end) = mute else {
        return "until you take it off".to_owned();
    };
    let day = |ms: u64| {
        let at = Timestamp::from_millisecond(i64::try_from(ms).ok()?).ok()?;
        Some(zone.to_datetime(at).date())
    };
    // `YYYY-MM-DD HH:MM`.
    let Some(text) = labels::time_text(end, zone) else {
        return "until a time far away".to_owned();
    };
    match text.split_once(' ') {
        Some((_, minute)) if day(end) == day(now) => format!("until {minute}"),
        _ => format!("until {text}"),
    }
}

/// The ID and the words of the button that does `fix`.
pub(super) const fn fix(fix: &Run) -> (&'static str, &'static str) {
    match fix {
        Run::Unmute => ("unmute", "Take the mute off"),
        Run::UnmuteAccount => ("unmute_account", "Take the account's mute off"),
        Run::EndDoNotDisturb => ("end_dnd", "Turn do not disturb off"),
        Run::OpenSetting(_) => ("settings", "Open the setting"),
        Run::Levels => ("levels", "Change the level…"),
        Run::Mute(_) | Run::Level(_) | Run::RoomMentions | Run::Close => ("close", "Close"),
    }
}

/// An answer: its paragraphs, and what its button does.
type Answer = (Vec<String>, Option<Run>);

/// Whether a message notified, and why or why not.
pub(super) fn message(
    why: Why,
    level: Option<RoomLevel>,
    everyone: Option<RoomMentions>,
    until: &dyn Fn(Mute) -> String,
) -> Answer {
    let plain = |text: &str| (vec![text.to_owned()], None);
    match why {
        Why::Notified if everyone == Some(RoomMentions::Mention) => (
            vec![
                "Yes. Kyubi showed a notification for it.".to_owned(),
                "It is to everyone in the room (@room), which counts as a mention here. You can \
                 change that beside the level."
                    .to_owned(),
            ],
            Some(Run::Levels),
        ),
        Why::Notified => plain("Yes. Kyubi showed a notification for it."),
        Why::Own => plain("No. This account sent it, and your own messages do not notify."),
        Why::NeverDecided => plain(
            "No. Kyubi did not get it as a new message. That is so for messages from before \
             this window opened and from an account's first sync, and when the notification \
             settings could not be read.",
        ),
        Why::Unknown | Why::Rule(PushRule::Unknown) => plain(
            "Kyubi cannot tell. It could not read the message or the account's notification \
             rules.",
        ),
        Why::Rule(rule @ (PushRule::RoomMuted | PushRule::RoomMentionsOnly)) => {
            let own = match rule {
                PushRule::RoomMuted => "",
                _ if everyone == Some(RoomMentions::Ordinary) => {
                    " The message is to everyone (@room), which counts as an ordinary message \
                     here."
                }
                _ => " The message has no mention or keyword.",
            };
            let level = level.map_or_else(String::new, level_says);
            (vec![format!("No. {level}{own}")], Some(Run::Levels))
        }
        Why::Rule(rule) => (
            vec![format!("No. {}", rule_text(rule)), RULES.to_owned()],
            None,
        ),
        Why::Silent(Reason::Rule(Silence::AlreadyNamed)) => plain(
            "Yes, through another notification: the one shown for it covers this account too.",
        ),
        Why::Silent(reason) => {
            let (text, fix) = silence(reason, Tense::Then, until);
            (vec![format!("No. {text}")], fix)
        }
    }
}

/// Whether a new message in a room would notify, and why not.
pub(super) fn room(
    outlook: Outlook,
    level: Option<RoomLevel>,
    until: &dyn Fn(Mute) -> String,
) -> Answer {
    let says = level.map_or_else(String::new, level_says);
    let rules = |text: &str| (vec![text.to_owned(), RULES.to_owned()], None);
    match outlook {
        Outlook::Every => (
            vec![format!("Yes. Every new message here notifies. {says}")],
            Some(Run::Levels),
        ),
        Outlook::Mentions => (
            vec![format!("Only mentions and keywords notify here. {says}")],
            Some(Run::Levels),
        ),
        Outlook::Silent(reason) => {
            let (text, fix) = silence(reason, Tense::Now, until);
            (vec![format!("No. {text}")], fix)
        }
        Outlook::Off(RoomPush::AllOff) => {
            rules("No. The account's notification rules turn every notification off.")
        }
        Outlook::Off(_) => (vec![format!("No. {says}")], Some(Run::Levels)),
        Outlook::Unknown => (
            vec![
                "Kyubi cannot tell. It could not read the account's notification rules or the \
                 room's settings."
                    .to_owned(),
            ],
            None,
        ),
    }
}

/// Whether an answer is about a message that came or about one to come.
#[derive(Clone, Copy)]
enum Tense {
    Then,
    Now,
}

/// Why kyubi itself is silent, and what changes that.
fn silence(reason: Reason, tense: Tense, until: &dyn Fn(Mute) -> String) -> (String, Option<Run>) {
    let pick = |then: &'static str, now: &'static str| match tense {
        Tense::Then => then,
        Tense::Now => now,
    };
    let is = pick("was", "is");
    let (text, fix) = match reason {
        Reason::Quiet(Quiet::RoomMuted(mute)) => {
            let text = format!("The room {is} muted {}.", until(mute));
            return (text, Some(Run::Unmute));
        }
        Reason::Quiet(Quiet::AccountMuted(mute)) => {
            let text = format!("The account {is} muted {}.", until(mute));
            return (text, Some(Run::UnmuteAccount));
        }
        Reason::Quiet(Quiet::QuietHours) => (
            pick(
                "It came during your quiet hours.",
                "Your quiet hours hold now.",
            ),
            Run::OpenSetting("notifications.quiet.hours"),
        ),
        Reason::OnScreen => (
            "It was on your screen already when it came.",
            Run::OpenSetting("notifications.messages.when_on_screen"),
        ),
        Reason::Rule(Silence::DoNotDisturb) => (
            pick("Do not disturb was on.", "Do not disturb is on."),
            Run::EndDoNotDisturb,
        ),
        Reason::Rule(Silence::Disabled) => (
            pick(
                "Desktop notifications were turned off here.",
                "Desktop notifications are turned off here.",
            ),
            Run::OpenSetting("notifications.messages.enabled"),
        ),
        Reason::Rule(Silence::Thread) => (
            "It is a reply in a thread, and the room's setting for threads leaves it out.",
            Run::OpenSetting("messages.threads.notify"),
        ),
        Reason::Rule(Silence::OwnAccount) => (
            "Another of your accounts here sent it.",
            Run::OpenSetting("notifications.messages.from_own_accounts"),
        ),
        Reason::Rule(Silence::PushRules) => {
            let text = "The account's notification rules leave it out.";
            return (text.to_owned(), None);
        }
        Reason::Rule(Silence::AlreadyNamed) => {
            return ("Its notification was shown already.".to_owned(), None);
        }
    };
    (text.to_owned(), Some(fix))
}

/// What a push rule that says nothing means.
const fn rule_text(rule: PushRule) -> &'static str {
    match rule {
        PushRule::NoRule => "None of the account's notification rules is for such a message.",
        PushRule::AllOff => "The account's notification rules turn every notification off.",
        PushRule::SenderMuted => "The account's notification rules mute its sender.",
        PushRule::Notice => {
            "It is a notice, the kind bots send, and the account's notification rules leave \
             those out."
        }
        PushRule::Edit => "It is an edit, and the account's notification rules leave those out.",
        PushRule::Reaction => {
            "It is a reaction, and the account's notification rules leave those out."
        }
        PushRule::Membership => {
            "It is about somebody joining or leaving, and the account's notification rules \
             leave that out."
        }
        PushRule::Other
        | PushRule::Notifies
        | PushRule::Unknown
        | PushRule::RoomMuted
        | PushRule::RoomMentionsOnly => "One of the account's notification rules leaves it out.",
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;
    use kyubi_core::notify::Silence;
    use kyubi_core::quiet::{Mute, Quiet, Reason};

    use super::super::dialog::Run;
    use super::{Tense, silence, until};

    /// The end is named by its minute, and by its day too where that is not
    /// today's.
    #[test]
    fn the_end_of_a_mute_names_the_day_only_when_it_is_another() {
        let ms = |day: i8, hour: i8| {
            let at = date(2026, 1, day).at(hour, 0, 0, 0);
            let at = TimeZone::UTC.to_timestamp(at).expect("a time");
            u64::try_from(at.as_millisecond()).expect("after 1970")
        };
        let at = |mute| until(mute, ms(5, 7), &TimeZone::UTC);
        assert_eq!(at(Mute::Until(ms(5, 8))), "until 08:00");
        assert_eq!(at(Mute::Until(ms(6, 8))), "until 2026-01-06 08:00");
        assert_eq!(at(Mute::Always), "until you take it off");
        assert_eq!(at(Mute::Until(u64::MAX)), "until a time far away");
    }

    /// Each setting an answer leads to is one there is. The threads module
    /// registers its own, which this crate's tests do not hold.
    #[test]
    fn an_answers_setting_exists() {
        let registry = kyubi_settings::Registry::collect().expect("the registry");
        let mut keys = Vec::new();
        for reason in [
            Reason::Quiet(Quiet::QuietHours),
            Reason::Rule(Silence::Disabled),
            Reason::Rule(Silence::Thread),
            Reason::Rule(Silence::OwnAccount),
            Reason::OnScreen,
        ] {
            let (_, fix) = silence(reason, Tense::Now, &|_| String::new());
            let Some(Run::OpenSetting(key)) = fix else {
                panic!("no setting for {reason:?}");
            };
            let module = key.starts_with("messages.threads.");
            assert!(module || registry.get(key).is_some(), "{key}");
            keys.push(key);
        }
        keys.dedup();
        assert_eq!(keys.len(), 5, "each its own");
    }
}
