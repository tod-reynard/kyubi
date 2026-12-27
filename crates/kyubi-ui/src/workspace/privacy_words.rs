// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the privacy dashboard says of a finding
//! ([D590](../../../../docs/architecture.md#decision-records)): what is
//! exposed, what follows from it, and who can see it. The finding itself is
//! the core's.

use kyubi_core::address_facts::NetworkKind;
use kyubi_core::privacy_audit::{DeviceName, Finding, Severity, Shared};

/// A finding in words.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Said {
    /// What is exposed, in a few words.
    pub(super) title: String,
    /// What follows from it, and what to do about it.
    pub(super) body: String,
    /// Who can see it, to stand after "Visible to"; none where that depends.
    pub(super) seen_by: Option<&'static str>,
}

/// What the words need that a finding does not say itself.
pub(super) struct About<'a> {
    /// What to call an account, by its place among the profile's.
    pub(super) name: &'a dyn Fn(usize) -> String,
    /// The name of the device that a device finding is about, where it may
    /// be shown.
    pub(super) device: Option<&'a str>,
    /// What the device's name gives away.
    pub(super) device_name: DeviceName,
    /// When the device was last seen, as a date.
    pub(super) seen: Option<String>,
    /// How many of the bound addresses are phone numbers.
    pub(super) phones: usize,
    /// The title of the setting that a finding is about.
    pub(super) setting: &'a str,
    /// In how many of the rooms that set it the value can be taken away.
    pub(super) resettable: usize,
}

/// `count` with the right one of two words.
pub(super) fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// How many accounts a list names before it only counts them.
const NAMED: usize = 3;

/// The accounts in one phrase, as "Kit, Aya and 2 more".
fn names(accounts: &[usize], about: &About<'_>) -> String {
    let shown = accounts.iter().take(NAMED);
    let mut said: Vec<String> = shown.map(|account| (about.name)(*account)).collect();
    if accounts.len() > NAMED {
        said.push(format!("{} more", accounts.len() - NAMED));
    }
    match said.split_last() {
        None => String::new(),
        Some((only, [])) => only.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

/// What a severity is called.
pub(super) const fn severity_name(severity: Severity) -> &'static str {
    match severity {
        Severity::High => "High",
        Severity::Medium => "Medium",
        Severity::Info => "Info",
    }
}

/// What a kind of network is called (D981). It says what is known, and never
/// that an address is somebody's home but where the user said so.
pub(super) const fn network_name(kind: NetworkKind) -> &'static str {
    match kind {
        NetworkKind::Home => "Home network",
        NetworkKind::Vpn => "VPN network",
        NetworkKind::Hosting => "Hosting network",
        NetworkKind::Other => "No known VPN or hosting network",
        NetworkKind::NotPublic => "Not a public address",
        NetworkKind::Unknown => "Unknown network",
    }
}

/// Says a finding.
pub(super) fn said(finding: &Finding, about: &About<'_>) -> Said {
    match finding {
        Finding::Common {
            what,
            accounts,
            elsewhere,
        } => common(*what, accounts, *elsewhere, about),
        Finding::SharedRooms { accounts, rooms } => Said {
            title: format!(
                "{} with more than one of your accounts",
                counted(*rooms, "room", "rooms")
            ),
            body: format!(
                "{} are in the same rooms. When they answer, read or type at the same moments, \
                 others can guess that they belong together.",
                names(accounts, about)
            ),
            seen_by: Some("everybody in those rooms"),
        },
        Finding::RoomsElsewhere { account, rooms } => Said {
            title: format!(
                "{} shared with another profile",
                counted(*rooms, "room", "rooms")
            ),
            body: format!(
                "{} is in the same rooms as an account of another profile. Profiles are meant \
                 to keep accounts apart: leave those rooms with one of the two.",
                (about.name)(*account)
            ),
            seen_by: Some("everybody in those rooms"),
        },
        Finding::KeyPool { accounts } => Said {
            title: "Accounts read with each other's keys".to_owned(),
            body: format!(
                "The key pool is on for {}: a message that one of them can't decrypt is shown \
                 with the key of another. The keys stay on this computer, and Kyubi asks before \
                 you answer such a message.",
                names(accounts, about)
            ),
            seen_by: Some("nobody, until you answer such a message"),
        },
        Finding::Device {
            account,
            name,
            stale,
            unsigned,
            ..
        } => device(*account, [*name, *stale, *unsigned], about),
        Finding::TimeZone { account } => Said {
            title: "The profile gives a time zone".to_owned(),
            body: format!(
                "{} publishes the name of a time zone, which narrows down where you live. \
                 Kyubi never sets one, so another app did.",
                (about.name)(*account)
            ),
            seen_by: Some("everybody who looks at the profile"),
        },
        Finding::Bound { account, count } => bound(*account, *count, about),
        Finding::PlainChats { account, count } => Said {
            title: counted(
                index(*count),
                "direct chat without encryption",
                "direct chats without encryption",
            ),
            body: format!(
                "The homeservers of both sides can read what {} writes there. Encryption can be \
                 turned on in the room's settings, and never off again.",
                (about.name)(*account)
            ),
            seen_by: Some("the homeservers in those chats"),
        },
        Finding::Pictures {
            account,
            places,
            others,
        } => pictures(*account, *places, *others, about),
        Finding::HomeNetwork { account, marked } => Said {
            title: if *marked {
                "Seen from your home network".to_owned()
            } else {
                "Seen outside a known VPN".to_owned()
            },
            body: format!(
                "The homeserver of {} last saw it{} from {}",
                (about.name)(*account),
                about
                    .seen
                    .as_ref()
                    .map_or_else(String::new, |day| format!(" on {day}")),
                if *marked {
                    "a network that you marked as your home network. Neighbours who use the same \
                     provider count too. Give the account Tor or a proxy, and check again."
                } else {
                    "a network that is not known to sell a VPN or hosting, though you expect a \
                     VPN for this account. The VPN may have been off, or it is too small or new \
                     for Kyubi's list."
                }
            ),
            seen_by: Some("the homeserver"),
        },
        Finding::Relaxed {
            accounts,
            room_accounts,
            in_rooms,
            ..
        } => relaxed(accounts, room_accounts, index(*in_rooms), about),
        Finding::NoPassphrase => Said {
            title: "Kyubi has no passphrase of its own".to_owned(),
            body: "The keys of your accounts are in the system's keyring, where other programs \
                   you run may be able to read them. A passphrase keeps them closed until you \
                   type it when Kyubi starts."
                .to_owned(),
            seen_by: Some("other programs you run"),
        },
    }
}

/// A count of the core's as a `usize`.
fn index(count: u32) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

fn common(what: Shared, accounts: &[usize], elsewhere: u32, about: &About<'_>) -> Said {
    let ours = names(accounts, about);
    let one = accounts.len() == 1;
    let theirs = match elsewhere {
        1 => "an account of another profile".to_owned(),
        n => format!("{n} accounts of other profiles"),
    };
    let who = match (elsewhere, one) {
        (0, _) => ours,
        (_, true) => format!("{ours} and {theirs}"),
        (_, false) => format!("{ours}, and {theirs},"),
    };
    let one = one && elsewhere == 0;
    let (title, body, seen_by) = match what {
        Shared::Address => (
            "One address",
            format!(
                "{who} {} from the same address, which ties them together for whoever sees \
                 several of their homeservers. Tor or a proxy of its own gives an account \
                 another address.",
                if one { "comes" } else { "come" }
            ),
            "the homeservers",
        ),
        Shared::Name => (
            "One display name",
            format!(
                "{who} {} the same display name, which anybody can search for.",
                if one { "has" } else { "have" }
            ),
            "everybody who looks at the profiles",
        ),
        Shared::Server => (
            "One homeserver",
            format!(
                "{who} {} on the same homeserver. It sees them connect, pause and answer at the \
                 same times, whatever route they take.",
                if one { "is" } else { "are" }
            ),
            "the homeserver",
        ),
    };
    if elsewhere == 0 {
        return Said {
            title: format!(
                "{title} for {}",
                counted(accounts.len(), "account", "accounts")
            ),
            body,
            seen_by: Some(seen_by),
        };
    }
    Said {
        title: format!("{title} across profiles"),
        body: format!("{body} Profiles are meant to stay apart."),
        seen_by: Some(seen_by),
    }
}

fn device(account: usize, [name, stale, unsigned]: [bool; 3], about: &About<'_>) -> Said {
    let who = (about.name)(account);
    let called = about.device.map_or_else(
        || "A device".to_owned(),
        |name| format!("\u{201c}{name}\u{201d}"),
    );
    let mut body = vec![format!("{called} of {who}.")];
    if name {
        body.push(
            match about.device_name {
                DeviceName::Reveals => {
                    "Its public name holds your user name, or the name of this computer or of \
                     your homeserver."
                }
                DeviceName::Software => "Its public name says which app or system it runs.",
                DeviceName::Other | DeviceName::Unnamed => {
                    "It has a public name, which tells your devices apart for others too."
                }
            }
            .to_owned(),
        );
    }
    if stale {
        body.push(match &about.seen {
            Some(day) => format!("It was last seen on {day}. Sign it out if you don't use it."),
            None => "It was not seen for 90 days. Sign it out if you don't use it.".to_owned(),
        });
    }
    if unsigned {
        body.push(
            "Your account has not signed it: verify it if it is yours, and sign it out if you \
             don't know it."
                .to_owned(),
        );
    }
    let title = match (name, stale, unsigned) {
        (_, true, true) => "An old device that you never verified",
        (_, false, true) => "A device that you never verified",
        (_, true, false) => "A device that was not seen for 90 days",
        (_, false, false) => match about.device_name {
            DeviceName::Reveals => "A device's name says who you are",
            DeviceName::Software => "A device's name says what you use",
            DeviceName::Other | DeviceName::Unnamed => "A device has a public name",
        },
    };
    Said {
        title: title.to_owned(),
        body: body.join(" "),
        seen_by: Some("people on the same homeserver, and often on others"),
    }
}

fn bound(account: usize, count: u32, about: &About<'_>) -> Said {
    let count = index(count);
    let phones = about.phones.min(count);
    let emails = count - phones;
    let email = counted(emails, "email address", "email addresses");
    let phone = counted(phones, "phone number", "phone numbers");
    let title = match (emails, phones) {
        (_, 0) => email,
        (0, _) => phone,
        _ => format!("{email} and {phone}"),
    };
    Said {
        title: format!("{title} bound to an account"),
        body: format!(
            "The homeserver of {} keeps them, often to reset the password. They say who you \
             are to whoever runs it or breaks into it.",
            (about.name)(account)
        ),
        seen_by: Some("the homeserver"),
    }
}

fn pictures(account: usize, places: u32, others: u32, about: &About<'_>) -> Said {
    let who = (about.name)(account);
    let (places, others) = (index(places), index(others));
    let title = if places > 0 {
        format!(
            "{} where you were",
            counted(places, "picture of yours says", "pictures of yours say")
        )
    } else {
        format!(
            "{} data of the camera or an app",
            counted(
                others,
                "picture of yours carries",
                "pictures of yours carry"
            )
        )
    };
    let more = if places > 0 && others > 0 {
        format!(
            " {} other data, such as the camera's model.",
            counted(others, "more carries", "more carry")
        )
    } else {
        String::new()
    };
    Said {
        title,
        body: format!(
            "{who} sent them, and the files hold more than the picture.{more} Only pictures \
             that Kyubi looked at since it started are counted."
        ),
        seen_by: Some("everybody in the rooms they were sent to"),
    }
}

fn relaxed(accounts: &[usize], rooms_of: &[usize], in_rooms: usize, about: &About<'_>) -> Said {
    let setting = about.setting;
    let rooms = counted(in_rooms, "room or space", "rooms or spaces");
    let title = if accounts.is_empty() {
        format!("{setting}: less safe in {rooms}")
    } else {
        format!("{setting}: less safe than the default")
    };
    let mut body = Vec::new();
    if !accounts.is_empty() {
        body.push(format!("Changed for {}.", names(accounts, about)));
    }
    if in_rooms > 0 {
        body.push(format!(
            "{rooms} of {} {} a less safe value of {} own.",
            names(rooms_of, about),
            if in_rooms == 1 { "sets" } else { "set" },
            if in_rooms == 1 { "its" } else { "their" },
        ));
        if about.resettable < in_rooms {
            body.push(format!(
                "In {} it stands in a text file or depends on a condition, and can only be \
                 changed there.",
                in_rooms - about.resettable
            ));
        }
    }
    Said {
        title,
        body: body.join(" "),
        seen_by: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What an account shares with one of another profile alone is said of
    /// both: "comes from the same address" says of nobody else as whose.
    #[test]
    fn an_account_is_named_beside_whom_it_shares_with() {
        let name = |account: usize| ["Ada", "Ben"][account].to_owned();
        let about = About {
            name: &name,
            device: None,
            device_name: DeviceName::Unnamed,
            seen: None,
            phones: 0,
            setting: "",
            resettable: 0,
        };
        let starts = |accounts: &[usize], elsewhere, start: &str| {
            let said = common(Shared::Address, accounts, elsewhere, &about).body;
            assert!(said.starts_with(start), "{said}");
        };
        starts(&[0, 1], 0, "Ada and Ben come from the same address");
        starts(
            &[0],
            1,
            "Ada and an account of another profile come from the same address",
        );
        starts(
            &[0, 1],
            2,
            "Ada and Ben, and 2 accounts of other profiles, come from",
        );
    }
}
