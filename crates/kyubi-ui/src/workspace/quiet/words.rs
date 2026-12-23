// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The words of mutes and of "Does this notify?" (D340, D342). Which reason
//! applies is the core's; this file has a sentence for each, and the button
//! that leads to what decided, where kyubi can change it.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use kyubi_core::notify::Silence;
use kyubi_core::quiet::{Mute, Outlook, PushRule, Quiet, Reason, RoomPush, Why};

use super::actions::For;
use super::dialog::Run;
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
        Run::Mute(_) | Run::Close => ("close", "Close"),
    }
}

/// An answer: its paragraphs, and what its button does.
type Answer = (Vec<String>, Option<Run>);

/// Whether a message notified, and why or why not.
pub(super) fn message(why: Why, until: &dyn Fn(Mute) -> String) -> Answer {
    let plain = |text: &str| (vec![text.to_owned()], None);
    match why {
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
pub(super) fn room(outlook: Outlook, until: &dyn Fn(Mute) -> String) -> Answer {
    let rules = |text: &str| (vec![text.to_owned(), RULES.to_owned()], None);
    match outlook {
        Outlook::Every => (
            vec!["Yes. Every new message here notifies.".to_owned()],
            None,
        ),
        Outlook::Mentions => rules(
            "Only mentions and keywords notify here. The account's notification rules leave \
             other messages out.",
        ),
        Outlook::Silent(reason) => {
            let (text, fix) = silence(reason, Tense::Now, until);
            (vec![format!("No. {text}")], fix)
        }
        Outlook::Off(RoomPush::AllOff) => {
            rules("No. The account's notification rules turn every notification off.")
        }
        Outlook::Off(_) => rules("No. The account's notification rules mute this room."),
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
            Run::OpenSetting("notifications.quiet_hours"),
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
            Run::OpenSetting("notifications.enabled"),
        ),
        Reason::Rule(Silence::Muted) => (
            pick(
                "The account was muted in its settings.",
                "The account is muted in its settings.",
            ),
            Run::OpenSetting("notifications.muted"),
        ),
        Reason::Rule(Silence::Thread) => (
            "It is a reply in a thread, and the room's setting for threads leaves it out.",
            Run::OpenSetting("threads.notify"),
        ),
        Reason::Rule(Silence::OwnAccount) => (
            "Another of your accounts here sent it.",
            Run::OpenSetting("notifications.from_own_accounts"),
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
        PushRule::RoomMuted => "The account's notification rules mute this room.",
        PushRule::RoomMentionsOnly => {
            "The account's notification rules let only mentions and keywords notify in this \
             room, and the message has neither."
        }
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
        PushRule::Other | PushRule::Notifies | PushRule::Unknown => {
            "One of the account's notification rules leaves it out."
        }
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
            Reason::Rule(Silence::Muted),
            Reason::Rule(Silence::Thread),
            Reason::Rule(Silence::OwnAccount),
        ] {
            let (_, fix) = silence(reason, Tense::Now, &|_| String::new());
            let Some(Run::OpenSetting(key)) = fix else {
                panic!("no setting for {reason:?}");
            };
            let module = key.starts_with("threads.");
            assert!(module || registry.get(key).is_some(), "{key}");
            keys.push(key);
        }
        keys.dedup();
        assert_eq!(keys.len(), 5, "each its own");
    }
}
