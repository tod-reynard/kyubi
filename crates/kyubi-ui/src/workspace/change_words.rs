// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a change of the room says (D1030, D1031): the line it is in a
//! timeline, the line of a run of them, and the lines of its difference.
//!
//! Each text is made twice at once, by the same words: as it is drawn, with
//! user IDs and addresses in it, and as a label or a snapshot says it, with
//! none (D92). What differs and who is named in a run are the core's
//! (`kyubi_core::changes`); this module puts its answers in words.

use kyubi_core::changes::{Deed as Counted, told};
use kyubi_matrix::account::changes::{Change, Deed, Deleter, Difference, Levels, Swap, Was, What};
use kyubi_matrix::account::members::{Power, Role as MemberRole};
use kyubi_matrix::account::rows::{Person, TimelineRow};

use super::acting::role_words;
use super::id_draw::Drawn;
use super::manage::{level_text, who_has};
use super::people::{Naming, joint, label_of, plain_name};
use crate::change_kinds::did;

/// How many people of one deed a run's line names before it counts the
/// rest.
const NAMED: usize = 2;

/// The most characters a line quotes of a name or a topic.
const QUOTED: usize = 80;

/// The most characters a difference draws of one value; the event's source
/// has it whole.
const VALUE: usize = 600;

/// What a label says in place of an identifier.
const HIDDEN: &str = "an identifier";

/// A text as drawn and as a label says it.
#[derive(Default)]
pub(super) struct Said {
    drawn: Naming,
    /// Without a Matrix identifier.
    pub(super) label: String,
}

impl Said {
    fn say(&mut self, words: &str) -> &mut Self {
        self.drawn.say(words);
        self.label.push_str(words);
        self
    }

    fn name(&mut self, person: &Person) -> &mut Self {
        self.drawn.name(person);
        self.label.push_str(&label_of(person));
        self
    }

    /// An identifier, which `label` stands for in a label.
    fn id(&mut self, id: &str, label: &str) -> &mut Self {
        self.drawn.id(id);
        self.label.push_str(label);
        self
    }

    /// Words of somebody's, quoted, on one line and cut where they are long.
    fn quote(&mut self, text: &str) -> &mut Self {
        let text = plain_name(text);
        let mut cut: String = text.chars().take(QUOTED).collect();
        if cut.len() < text.len() {
            cut.push('\u{2026}');
        }
        self.say(&format!("\u{201c}{cut}\u{201d}"))
    }

    /// The reason somebody gave, in full.
    fn reason(&mut self, reason: Option<&str>) -> &mut Self {
        if let Some(reason) = reason {
            self.say(&format!(": \u{201c}{}\u{201d}", plain_name(reason)));
        }
        self
    }

    /// The text to draw.
    pub(super) fn drawn(&self) -> Drawn {
        self.drawn.drawn()
    }
}

/// Who sent the event of `row`.
fn sender(row: &TimelineRow) -> Option<Person> {
    Some(Person {
        user: row.sender?,
        name: row.sender_name.clone(),
        id: row.sender_id.clone(),
        face: row.face,
    })
}

/// "a message" or "3 messages".
fn counted(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("a {one}")
    } else {
        format!("{n} {many}")
    }
}

/// The line of `change`, which `row` holds.
pub(super) fn line(row: &TimelineRow, change: &Change) -> Said {
    let mut said = Said::default();
    let by = sender(row);
    let by = by.as_ref();
    let actor = |said: &mut Said| match by {
        Some(by) => {
            said.name(by).say(" ");
        }
        None => {
            said.say("Somebody ");
        }
    };
    match &change.what {
        What::Member { who, deed, reason } => {
            member(&mut said, by, who, *deed);
            if let Some(reason) = reason {
                said.say(": ").quote(reason);
            }
        }
        What::Profile { who, name, picture } => profile(&mut said, who, name.as_ref(), *picture),
        What::Value(swap) => {
            actor(&mut said);
            value(&mut said, &change.event_type, swap);
        }
        What::Picture(set) => {
            actor(&mut said);
            said.say(if *set {
                "changed the picture"
            } else {
                "removed the picture"
            });
        }
        What::Levels(levels) => {
            actor(&mut said);
            roles(&mut said, levels);
        }
        What::Pins(Some((pinned, unpinned))) if pinned + unpinned > 0 => {
            actor(&mut said);
            came_and_went(
                &mut said,
                ("pinned", *pinned),
                ("unpinned", *unpinned),
                ("message", "messages"),
            );
        }
        What::Servers(Some((banned, unbanned))) if banned + unbanned > 0 => {
            actor(&mut said);
            came_and_went(
                &mut said,
                ("banned", *banned),
                ("unbanned", *unbanned),
                ("server", "servers"),
            );
        }
        What::Link(set) => {
            actor(&mut said);
            said.say(match (&*change.event_type, set) {
                ("m.space.child", true) => "put a room in the space",
                ("m.space.child", false) => "took a room out of the space",
                (_, true) => "put the room in a space",
                (_, false) => "took the room out of a space",
            });
        }
        What::Mail(Some(to)) => {
            actor(&mut said);
            said.say("invited ")
                .id(&plain_name(to), "somebody")
                .say(" by email");
        }
        What::Mail(None) => {
            actor(&mut said);
            said.say("took back an invitation by email");
        }
        What::Message { by, reason } => {
            match by {
                Deleter::Other(by) => {
                    said.name(by).say(" deleted this message");
                }
                Deleter::Author | Deleter::Unsaid | Deleter::Awaited => {
                    said.say("Message deleted");
                }
                Deleter::Refused => {
                    said.say("Message not deleted");
                }
            }
            said.reason(reason.as_deref());
        }
        What::Deleted => {
            actor(&mut said);
            said.say(&did(&change.event_type))
                .say("; what it said was deleted");
        }
        What::Locked => {
            actor(&mut said);
            said.say(&did(&change.event_type))
                .say("; it is encrypted, and can\u{2019}t be read here");
        }
        What::Pins(_) | What::Servers(_) | What::Other => {
            actor(&mut said);
            said.say(&did(&change.event_type));
        }
    }
    said
}

/// The line of `change` among those of an opened run, where no sender's name
/// stands over a deleted message.
pub(super) fn line_in_run(row: &TimelineRow, change: &Change) -> Said {
    let What::Message { by, reason } = &change.what else {
        return line(row, change);
    };
    let mut said = Said::default();
    let author = sender(row);
    let of = |said: &mut Said| {
        if let Some(author) = &author {
            said.say(" of ").name(author);
        }
    };
    match (by, &author) {
        (Deleter::Author, Some(author)) => {
            said.name(author).say(" ").say(DELETED);
        }
        (Deleter::Other(by), _) => {
            said.name(by).say(" ").say(DELETED);
            of(&mut said);
        }
        (Deleter::Refused, _) => {
            said.say("A message");
            of(&mut said);
            said.say(" was not deleted");
        }
        (Deleter::Author | Deleter::Unsaid | Deleter::Awaited, _) => {
            said.say("A message");
            of(&mut said);
            said.say(" was deleted");
        }
    }
    said.reason(reason.as_deref());
    said
}

fn came_and_went(
    said: &mut Said,
    (came, new): (&str, usize),
    (went, gone): (&str, usize),
    (one, many): (&str, &str),
) {
    let part = |verb: &str, n: usize| format!("{verb} {}", counted(n, one, many));
    said.say(&match (new, gone) {
        (new, 0) => part(came, new),
        (0, gone) => part(went, gone),
        (new, gone) => format!("{} and {}", part(came, new), part(went, gone)),
    });
}

/// What happened to `who`, and by whom where somebody else did it.
fn member(said: &mut Said, by: Option<&Person>, who: &Person, deed: Deed) {
    // What others do to somebody is told of them; somebody's own doing, and
    // what no sender is known of, of the person alone.
    let (before, after) = match deed {
        Deed::Invited => ("invited ", ""),
        Deed::Uninvited => ("took back the invitation of ", ""),
        Deed::Removed => ("removed ", ""),
        Deed::Banned => ("banned ", ""),
        Deed::Unbanned => ("unbanned ", ""),
        Deed::LetIn => ("let ", " in"),
        Deed::TurnedAway => ("turned ", " away"),
        Deed::Joined
        | Deed::Left
        | Deed::Declined
        | Deed::Knocked
        | Deed::Unknocked
        | Deed::Unclear => ("", ""),
    };
    if let Some(by) = by
        && !before.is_empty()
    {
        said.name(by).say(" ").say(before).name(who).say(after);
    } else {
        said.name(who).say(" ").say(member_deed(deed, false));
    }
}

/// What one person or `many` did or had done to them.
const fn member_deed(deed: Deed, many: bool) -> &'static str {
    match (deed, many) {
        (Deed::Joined, _) => "joined",
        (Deed::Left, _) => "left",
        (Deed::Invited, false) => "was invited",
        (Deed::Invited, true) => "were invited",
        (Deed::Declined, _) => "declined an invitation",
        (Deed::Uninvited, false) => "is no longer invited",
        (Deed::Uninvited, true) => "are no longer invited",
        (Deed::Removed, false) => "was removed",
        (Deed::Removed, true) => "were removed",
        (Deed::Banned, false) => "was banned",
        (Deed::Banned, true) => "were banned",
        (Deed::Unbanned, false) => "was unbanned",
        (Deed::Unbanned, true) => "were unbanned",
        (Deed::Knocked, _) => "asked to join",
        (Deed::Unknocked, false) => "no longer asks to join",
        (Deed::Unknocked, true) => "no longer ask to join",
        (Deed::LetIn, false) => "was let in",
        (Deed::LetIn, true) => "were let in",
        (Deed::TurnedAway, false) => "was turned away",
        (Deed::TurnedAway, true) => "were turned away",
        (Deed::Unclear, _) => "changed nothing of their membership",
    }
}

fn profile(said: &mut Said, who: &Person, name: Option<&Swap>, picture: Option<bool>) {
    match name {
        Some(Swap {
            before: Was::Set(old),
            after: Some(new),
        }) => {
            said.quote(old).say(" is now called ").quote(new);
        }
        Some(Swap {
            after: Some(new), ..
        }) => {
            said.name(who).say(" took the name ").quote(new);
        }
        Some(Swap {
            before: Was::Set(old),
            after: None,
        }) => {
            said.quote(old).say(" removed their name");
        }
        Some(Swap { after: None, .. }) => {
            said.name(who).say(" removed their name");
        }
        None => {
            said.name(who);
        }
    }
    said.say(match (name.is_some(), picture) {
        (true, Some(true)) => " and has a new picture",
        (true, Some(false)) => " and removed their picture",
        (true, None) => "",
        (false, Some(true)) => " changed their picture",
        (false, Some(false)) => " removed their picture",
        (false, None) => " changed nothing of their profile",
    });
}

/// What a value of the room is called, and one such value in words; `None`
/// for a value in the words of whoever set it.
fn value_words(event_type: &str, value: &str) -> Option<String> {
    let words = match (event_type, value) {
        ("m.room.join_rules", "public") => "anyone",
        ("m.room.join_rules", "invite") => "people who are invited",
        ("m.room.join_rules", "knock") => "people who are invited or ask",
        ("m.room.join_rules", "restricted") => "members of chosen rooms",
        ("m.room.join_rules", "knock_restricted") => "members of chosen rooms, or people who ask",
        ("m.room.join_rules", "private") => "nobody new",
        ("m.room.history_visibility", "world_readable") => "anyone, without joining",
        ("m.room.history_visibility", "shared") => "members, from the beginning",
        ("m.room.history_visibility", "invited") => "members, from when they were invited",
        ("m.room.history_visibility", "joined") => "members, from when they joined",
        ("m.room.guest_access", "can_join") => "yes",
        ("m.room.guest_access", "forbidden") => "no",
        ("m.room.join_rules" | "m.room.history_visibility" | "m.room.guest_access", other) => {
            return Some(plain_name(other));
        }
        _ => return None,
    };
    Some(words.to_owned())
}

/// What is said after the sender's name of a change of one value.
fn value(said: &mut Said, event_type: &str, swap: &Swap) {
    let noun = match event_type {
        "m.room.name" => "the name",
        "m.room.topic" => "the topic",
        "m.room.canonical_alias" => "the main address",
        "m.room.join_rules" => "who can join",
        "m.room.history_visibility" => "who can read earlier messages",
        "m.room.guest_access" => "whether guests can join",
        _ => "",
    };
    // The value is as it was: something beside it changed, or nothing.
    let same = matches!((&swap.before, &swap.after), (Was::Set(old), Some(new)) if old == new)
        || matches!((&swap.before, &swap.after), (Was::Unset, None));
    if same || noun.is_empty() {
        said.say(&did(event_type));
        return;
    }
    let put = |said: &mut Said, value: &str| {
        if event_type == "m.room.canonical_alias" {
            said.id(&plain_name(value), "an address");
        } else if let Some(words) = value_words(event_type, value) {
            said.say(&words);
        } else {
            said.quote(value);
        }
    };
    match (&swap.before, &swap.after) {
        (before, None) => {
            said.say("removed ").say(noun);
            if let Was::Set(old) = before {
                said.say(", which was ");
                put(said, old);
            }
        }
        // A topic is long: the difference has the old one.
        (Was::Set(old), Some(new)) if event_type != "m.room.topic" => {
            said.say("changed ").say(noun).say(" from ");
            put(said, old);
            said.say(" to ");
            put(said, new);
        }
        (Was::Unset, Some(new)) => {
            said.say("set ").say(noun).say(" to ");
            put(said, new);
        }
        (_, Some(new)) => {
            said.say("changed ").say(noun).say(" to ");
            put(said, new);
        }
    }
}

/// What a power level is called.
fn role(level: i64, everyone: i64) -> String {
    role_words(MemberRole::User, Power::Level(level), everyone).short
}

fn roles(said: &mut Said, levels: &Levels) {
    let actions = levels.actions.len();
    match (levels.said, &*levels.people) {
        (false, _) => {
            said.say(&did("m.room.power_levels"));
            return;
        }
        (true, [one]) => {
            said.say("changed the role of ").name(&one.of);
            if let (Some(before), Some(after)) = (one.before, one.after) {
                said.say(&format!(
                    " from {} to {}",
                    role(before, levels.everyone.0),
                    role(after, levels.everyone.1)
                ));
            }
        }
        (true, []) if actions == 0 => {
            said.say(&did("m.room.power_levels"));
            return;
        }
        (true, []) => {
            if let [one] = &*levels.actions {
                said.say(&format!("changed a permission: {}", level_text(&one.of)));
                let everyone = levels.everyone;
                if let (Some(before), Some(after)) = (one.before, one.after) {
                    said.say(&format!(
                        ", from {} to {}",
                        lower(&who_has(before, everyone.0)),
                        lower(&who_has(after, everyone.1))
                    ));
                }
            } else {
                said.say(&format!("changed {actions} permissions"));
            }
            return;
        }
        (true, people) => {
            said.say(&format!("changed the roles of {} people", people.len()));
        }
    }
    if actions > 0 {
        said.say(" and ")
            .say(&counted(actions, "permission", "permissions"));
    }
}

/// `text` for the middle of a sentence.
fn lower(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or_default(|first| first.to_lowercase().chain(chars).collect())
}

/// What a run's line says of who deleted a message.
const DELETED: &str = "deleted a message";

/// What a run's line says of a message nobody is known to have deleted.
const GONE: &str = "a message was deleted";

/// Whom a run's line says a change of.
enum Whom<'a> {
    /// Its sender.
    Sender,
    /// The person it is about.
    About(&'a Person),
    /// Nobody: who did it is not known.
    Nobody,
}

/// What a change is in a run's line: said of one person, of several, and of
/// whom.
fn in_a_run(change: &Change) -> (String, String, Whom<'_>) {
    match &change.what {
        What::Member { who, deed, .. } => (
            member_deed(*deed, false).to_owned(),
            member_deed(*deed, true).to_owned(),
            Whom::About(who),
        ),
        What::Message { by, .. } => {
            let (did, whom) = match by {
                Deleter::Author => (DELETED, Whom::Sender),
                Deleter::Other(by) => (DELETED, Whom::About(by)),
                Deleter::Unsaid | Deleter::Awaited => (GONE, Whom::Nobody),
                // It has a line of its own (CG-15).
                Deleter::Refused => ("has a message that was not deleted", Whom::Sender),
            };
            (did.to_owned(), did.to_owned(), whom)
        }
        What::Profile { who, name, .. } => {
            let (one, many) = if name.is_some() {
                ("changed their name", "changed their names")
            } else {
                ("changed their picture", "changed their pictures")
            };
            (one.to_owned(), many.to_owned(), Whom::About(who))
        }
        _ => {
            let did = did(&change.event_type);
            (did.clone(), did, Whom::Sender)
        }
    }
}

/// The one line of a run of changes, oldest first: "Ann, Ben and 3 others
/// joined · Cem left". The core says who is named and who counted.
pub(super) fn run_line<'r>(
    changes: impl IntoIterator<Item = (&'r TimelineRow, &'r Change)>,
) -> Said {
    let mut words: Vec<(String, String)> = Vec::new();
    let mut people: Vec<Person> = Vec::new();
    let deeds: Vec<Counted> = changes
        .into_iter()
        .map(|(row, change)| {
            let (one, many, about) = in_a_run(change);
            let deed = words
                .iter()
                .position(|known| known.0 == one)
                .unwrap_or_else(|| {
                    words.push((one, many));
                    words.len() - 1
                });
            let who = match about {
                Whom::Sender => sender(row),
                Whom::About(who) => Some(who.clone()),
                Whom::Nobody => None,
            };
            let who = who.map(|who| {
                let user = who.user.0;
                if !people.iter().any(|known| known.user.0 == user) {
                    people.push(who);
                }
                user
            });
            Counted {
                deed: u64::try_from(deed).unwrap_or(u64::MAX),
                who,
            }
        })
        .collect();
    let mut said = Said::default();
    let mut last: Option<Vec<u64>> = None;
    // What the people named last did.
    let mut did: Vec<String> = Vec::new();
    for one in told(&deeds, NAMED) {
        let text = usize::try_from(one.deed).ok().and_then(|at| words.get(at));
        let gone = text.is_some_and(|(deed, _)| deed == GONE);
        let same = one.others == 0 && last.as_ref() == Some(&one.named);
        if !same {
            said.say(&in_a_row(&did));
            did.clear();
            if !said.label.is_empty() {
                said.say(" \u{b7} ");
            }
            let parts = one.named.len() + usize::from(one.others > 0);
            for (at, user) in one.named.iter().enumerate() {
                said.say(joint(at, parts));
                if let Some(who) = people.iter().find(|who| who.user.0 == *user) {
                    said.name(who);
                }
            }
            if one.others > 0 {
                let others = if one.others == 1 { "other" } else { "others" };
                said.say(&format!(" and {} {others}", one.others));
            }
            if parts == 0 && !gone {
                said.say("Somebody");
            }
            if parts > 0 || !gone {
                said.say(" ");
            }
        }
        let many = one.named.len() + one.others;
        if let Some((single, several)) = text {
            let deed = if many > 1 { several } else { single };
            did.push(if gone {
                gone_messages(one.times, said.label.is_empty() && did.is_empty())
            } else if deed == DELETED && one.times > 1 {
                format!("deleted {} messages", one.times)
            } else if one.times > many.max(1) {
                format!("{deed} ({} times)", one.times)
            } else {
                deed.clone()
            });
        }
        last = (one.others == 0).then_some(one.named);
    }
    said.say(&in_a_row(&did));
    said
}

/// That `n` messages were deleted, by nobody knows whom, and whether the
/// line begins with it.
fn gone_messages(n: usize, first: bool) -> String {
    match (n, first) {
        (1, true) => "A message was deleted".to_owned(),
        (1, false) => GONE.to_owned(),
        (n, _) => format!("{n} messages were deleted"),
    }
}

/// What the same people did, one thing after another: "created the room,
/// joined, changed the name, the topic and who can join".
fn in_a_row(did: &[String]) -> String {
    const CHANGED: &str = "changed ";
    let mut out = String::new();
    for (at, deed) in did.iter().enumerate() {
        let what = deed.strip_prefix(CHANGED);
        let goes_on = at > 0 && did[at - 1].starts_with(CHANGED);
        match what {
            Some(what) if goes_on => {
                let ends = did
                    .get(at + 1)
                    .is_none_or(|next| !next.starts_with(CHANGED));
                out.push_str(if ends { " and " } else { ", " });
                out.push_str(what);
            }
            _ => {
                out.push_str(if at > 0 { ", " } else { "" });
                out.push_str(deed);
            }
        }
    }
    out
}

/// One line of a difference.
pub(super) struct Differs {
    /// What it is a value of.
    pub(super) of: Said,
    /// What it was; `None` where it was not there, or nobody said.
    pub(super) before: Option<Said>,
    /// What it is now; `None` where it is gone.
    pub(super) after: Option<Said>,
}

/// Who has a permission that asks for `level`, and the number, said once.
fn holders(level: i64, everyone: i64) -> String {
    let who = who_has(level, everyone);
    let number = level.to_string();
    if who.ends_with(&format!(" {number}")) {
        who
    } else {
        format!("{who} ({number})")
    }
}

/// The parts of `m.room.power_levels` that [`Levels`] holds in words.
const IN_WORDS: [&str; 10] = [
    "ban",
    "events",
    "events_default",
    "invite",
    "kick",
    "notifications",
    "redact",
    "state_default",
    "users",
    "users_default",
];

/// The lines of a change's difference: roles and permissions in words, and
/// every other value by where it stands in the content.
pub(super) fn differs(change: &Change, difference: &Difference) -> Vec<Differs> {
    let words = |text: String| {
        let mut said = Said::default();
        said.say(&text);
        said
    };
    let mut out = Vec::new();
    let levels = match &change.what {
        What::Levels(levels) => Some(levels),
        _ => None,
    };
    if let Some(levels) = levels {
        let (was, is) = levels.everyone;
        for person in &levels.people {
            let mut of = Said::default();
            of.name(&person.of);
            let exact = |level: i64, everyone| {
                words(role_words(MemberRole::User, Power::Level(level), everyone).exact)
            };
            out.push(Differs {
                of,
                before: person.before.map(|level| exact(level, was)),
                after: person.after.map(|level| exact(level, is)),
            });
        }
        for action in &levels.actions {
            let who = |level: Option<i64>, everyone| {
                words(level.map_or_else(
                    || "the default".to_owned(),
                    |level| holders(level, everyone),
                ))
            };
            out.push(Differs {
                of: words(level_text(&action.of)),
                before: levels.said.then(|| who(action.before, was)),
                after: Some(who(action.after, is)),
            });
        }
    }
    let servers = &*change.event_type == "m.room.server_acl";
    out.extend(
        difference
            .lines
            .iter()
            .filter(|line| {
                let first = line.path.first().map(|key| &**key);
                levels.is_none() || first.is_none_or(|key| !IN_WORDS.contains(&key))
            })
            .map(|line| {
                let mut of = Said::default();
                for (at, key) in line.path.iter().enumerate() {
                    if at > 0 {
                        of.say(" \u{203a} ");
                    }
                    exact(&mut of, key, false);
                }
                let value = |text: &std::sync::Arc<str>| {
                    let mut said = Said::default();
                    exact(&mut said, text, servers);
                    said
                };
                Differs {
                    of,
                    before: line.before.as_ref().map(value),
                    after: line.after.as_ref().map(value),
                }
            }),
    );
    out
}

/// Whether `text` may hold a Matrix identifier or an address of media.
fn holds_id(text: &str) -> bool {
    text.contains("mxc:")
        || text
            .find(['@', '!', '$', '#'])
            .is_some_and(|at| text.get(at + 1..).is_some_and(|rest| !rest.is_empty()))
}

/// Says `text` of an event as it is: its invisible characters that would
/// reorder the line are written out, a long one is cut, and a label leaves
/// out one that may hold an identifier or is a server's.
fn exact(said: &mut Said, text: &str, server: bool) {
    let mut shown = String::new();
    for (at, c) in text.chars().enumerate() {
        if at == VALUE {
            let all = text.chars().count();
            shown.push_str("\u{2026} (");
            shown.push_str(&all.to_string());
            shown.push_str(" characters; the source has them all)");
            break;
        }
        match c {
            '\u{200E}'
            | '\u{200F}'
            | '\u{061C}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{2028}'
            | '\u{2029}' => {
                shown.extend(c.escape_unicode());
            }
            c if c.is_control() => shown.push(' '),
            c => shown.push(c),
        }
    }
    said.drawn.say(&shown);
    if server && text.starts_with('"') {
        said.label.push_str("a server");
    } else if holds_id(text) {
        said.label.push_str(HIDDEN);
    } else {
        said.label.push_str(&shown);
    }
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::changes::{DELETION, LevelSwap};
    use kyubi_matrix::account::room_admin::LevelName;
    use kyubi_matrix::account::rows::{RowContent, UserKey};
    use serde_json::json;

    use super::super::people::tests::person;
    use super::super::view_tests::{change, message_row};
    use super::*;

    fn who(user: u64, name: &str) -> Person {
        person(user, Some(name), &format!("@{name}:example.org"))
    }

    /// A row of `event_type` that Ann sent, and the change it holds.
    fn sent(event_type: &str, what: What) -> (TimelineRow, Change) {
        let row = TimelineRow {
            sender: Some(UserKey(1)),
            sender_name: "Ann".to_owned(),
            sender_id: Some("@ann:example.org".to_owned()),
            content: change(event_type, what),
            ..message_row(1, false)
        };
        let RowContent::Change(change) = &row.content else {
            panic!("a change");
        };
        let change = Change::clone(change);
        (row, change)
    }

    fn said(event_type: &str, what: What) -> String {
        let (row, change) = sent(event_type, what);
        line(&row, &change).label
    }

    fn swap(before: Option<&str>, after: Option<&str>) -> What {
        What::Value(Swap {
            before: before.map_or(Was::Unset, |text| Was::Set(text.into())),
            after: after.map(Into::into),
        })
    }

    #[test]
    fn a_value_goes_from_old_to_new() {
        let unsaid = What::Value(Swap {
            before: Was::NotSaid,
            after: Some("Cup".into()),
        });
        for (event_type, what, expected) in [
            (
                "m.room.name",
                swap(Some("Tea"), Some("Cup")),
                "Ann changed the name from \u{201c}Tea\u{201d} to \u{201c}Cup\u{201d}",
            ),
            (
                "m.room.name",
                swap(None, Some("Cup")),
                "Ann set the name to \u{201c}Cup\u{201d}",
            ),
            (
                "m.room.name",
                swap(Some("Tea"), None),
                "Ann removed the name, which was \u{201c}Tea\u{201d}",
            ),
            (
                "m.room.name",
                unsaid,
                "Ann changed the name to \u{201c}Cup\u{201d}",
            ),
            (
                "m.room.name",
                swap(Some("Tea"), Some("Tea")),
                "Ann changed the name",
            ),
            (
                "m.room.join_rules",
                swap(Some("invite"), Some("public")),
                "Ann changed who can join from people who are invited to anyone",
            ),
            (
                "m.room.canonical_alias",
                swap(Some("#tea:example.org"), Some("#cup:example.org")),
                "Ann changed the main address from an address to an address",
            ),
            (
                "com.example.lamp",
                What::Other,
                "Ann changed com.example.lamp",
            ),
            (
                "m.room.topic",
                What::Deleted,
                "Ann changed the topic; what it said was deleted",
            ),
            (
                "m.room.name",
                What::Locked,
                "Ann changed the name; it is encrypted, and can\u{2019}t be read here",
            ),
            (
                "m.room.pinned_events",
                What::Pins(Some((2, 1))),
                "Ann pinned 2 messages and unpinned a message",
            ),
        ] {
            assert_eq!(said(event_type, what), expected);
        }
    }

    /// A message by Ann that `by` deleted, with a reason, and whether the
    /// account wrote it.
    fn deleted(by: Deleter<Person>, own: bool, reason: Option<&str>) -> (TimelineRow, Change) {
        let what = What::Message {
            by,
            reason: reason.map(Into::into),
        };
        let (row, change) = sent(DELETION, what);
        (TimelineRow { own, ..row }, change)
    }

    /// D1033: a deleted message says who deleted it where that was somebody
    /// else, and names nobody where the homeserver does not.
    #[test]
    fn a_deleted_message_says_who_deleted_it() {
        let ben = || Deleter::Other(who(2, "Ben"));
        let long = "off topic ".repeat(30);
        let long = long.trim();
        for (by, own, reason, alone, in_run) in [
            (
                Deleter::Author,
                true,
                None,
                "Message deleted",
                "Ann deleted a message",
            ),
            (
                Deleter::Author,
                false,
                Some("typo"),
                "Message deleted: \u{201c}typo\u{201d}",
                "Ann deleted a message: \u{201c}typo\u{201d}",
            ),
            (
                ben(),
                true,
                Some("off topic"),
                "Ben deleted this message: \u{201c}off topic\u{201d}",
                "Ben deleted a message of Ann: \u{201c}off topic\u{201d}",
            ),
            (
                ben(),
                false,
                None,
                "Ben deleted this message",
                "Ben deleted a message of Ann",
            ),
            (
                Deleter::Unsaid,
                true,
                None,
                "Message deleted",
                "A message of Ann was deleted",
            ),
            (
                Deleter::Awaited,
                false,
                None,
                "Message deleted",
                "A message of Ann was deleted",
            ),
            (
                Deleter::Refused,
                true,
                None,
                "Message not deleted",
                "A message of Ann was not deleted",
            ),
        ] {
            let (row, change) = deleted(by, own, reason);
            assert_eq!(line(&row, &change).label, alone);
            assert_eq!(line_in_run(&row, &change).label, in_run);
        }
        // The reason is there in full.
        let (row, change) = deleted(ben(), true, Some(long));
        assert!(line(&row, &change).label.contains(long));
    }

    /// Many deletions in a row are counted, and those that nobody signs
    /// name nobody.
    #[test]
    fn a_run_of_deleted_messages_is_counted() {
        let run = |of: Vec<Deleter<Person>>| {
            let rows: Vec<_> = of.into_iter().map(|by| deleted(by, false, None)).collect();
            run_line(rows.iter().map(|(row, change)| (row, change))).label
        };
        let ben = || Deleter::Other(who(2, "Ben"));
        for (of, expected) in [
            (
                (0..12).map(|_| Deleter::Author).collect(),
                "Ann deleted 12 messages",
            ),
            (
                vec![ben(), Deleter::Author, ben()],
                "Ben and Ann deleted 3 messages",
            ),
            (
                vec![Deleter::Unsaid, Deleter::Awaited],
                "2 messages were deleted",
            ),
            (
                vec![Deleter::Unsaid, ben()],
                "A message was deleted \u{b7} Ben deleted a message",
            ),
            (
                vec![ben(), Deleter::Awaited],
                "Ben deleted a message \u{b7} a message was deleted",
            ),
        ] {
            assert_eq!(run(of), expected);
        }
    }

    #[test]
    fn a_membership_says_who_did_it() {
        let member = |deed, reason: Option<&str>| {
            said(
                "m.room.member",
                What::Member {
                    who: who(2, "Ben"),
                    deed,
                    reason: reason.map(Into::into),
                },
            )
        };
        assert_eq!(member(Deed::Joined, None), "Ben joined");
        assert_eq!(member(Deed::Invited, None), "Ann invited Ben");
        assert_eq!(
            member(Deed::Removed, Some("spam\u{202E}")),
            "Ann removed Ben: \u{201c}spam\u{201d}"
        );
        assert_eq!(member(Deed::LetIn, None), "Ann let Ben in");
    }

    fn levels(said: bool, people: Vec<LevelSwap<Person>>, invite: Option<(i64, i64)>) -> What {
        What::Levels(Levels {
            said,
            people,
            actions: invite
                .map(|(before, after)| LevelSwap {
                    of: LevelName::Invite,
                    before: Some(before),
                    after: Some(after),
                })
                .into_iter()
                .collect(),
            everyone: (0, 0),
        })
    }

    fn raised(user: u64, name: &str) -> LevelSwap<Person> {
        LevelSwap {
            of: who(user, name),
            before: Some(0),
            after: Some(50),
        }
    }

    #[test]
    fn roles_and_permissions_have_words() {
        let kind = "m.room.power_levels";
        for (what, expected) in [
            (
                levels(true, vec![raised(2, "Ben")], None),
                "Ann changed the role of Ben from Member to Moderator",
            ),
            (
                levels(
                    true,
                    vec![raised(2, "Ben"), raised(3, "Cem")],
                    Some((0, 50)),
                ),
                "Ann changed the roles of 2 people and a permission",
            ),
            (
                levels(true, Vec::new(), Some((0, 50))),
                "Ann changed a permission: Invite people, from everyone to moderators",
            ),
            (
                levels(false, vec![raised(2, "Ben")], None),
                "Ann changed roles or permissions",
            ),
        ] {
            assert_eq!(said(kind, what), expected);
        }
    }

    /// A run names two people of one deed and counts the rest, says how
    /// often one did the same, and names one only once for all they did.
    #[test]
    fn a_run_is_told_in_one_line() {
        let run = |changes: &[(&str, What)]| {
            let sent: Vec<_> = changes
                .iter()
                .map(|(event_type, what)| sent(event_type, what.clone()))
                .collect();
            run_line(sent.iter().map(|(row, change)| (row, change))).label
        };
        let member = |user, name, deed| {
            let who = who(user, name);
            let reason = None;
            ("m.room.member", What::Member { who, deed, reason })
        };
        let joined = |user, name| member(user, name, Deed::Joined);
        assert_eq!(
            run(&[
                joined(2, "Ben"),
                joined(3, "Cem"),
                joined(4, "Dan"),
                joined(5, "Eve"),
                member(3, "Cem", Deed::Left),
            ]),
            "Ben, Cem and 2 others joined \u{b7} Cem left"
        );
        assert_eq!(
            run(&[
                joined(2, "Ben"),
                member(2, "Ben", Deed::Left),
                joined(2, "Ben"),
            ]),
            "Ben joined (2 times), left"
        );
        assert_eq!(
            run(&[
                ("m.room.name", What::Other),
                ("m.room.topic", What::Other),
                ("m.room.topic", What::Other),
            ]),
            "Ann changed the name and the topic (2 times)"
        );
        assert_eq!(
            run(&[
                ("m.room.create", What::Other),
                ("m.room.name", What::Other),
                ("m.room.topic", What::Other),
                ("m.room.avatar", What::Other),
                ("m.room.encryption", What::Other),
            ]),
            "Ann created the room, changed the name, the topic and the picture, turned on encryption"
        );
    }

    /// The lines of a difference draw what there is, and say no identifier.
    #[test]
    fn a_difference_hides_identifiers_from_labels() {
        let json = json!({
            "content": {"users": {"@ben:example.org": 50}, "x": {"@ben:example.org": "a\u{202E}b"}},
            "unsigned": {"prev_content": {"users": {}}},
        });
        let difference = Difference::read(&json.to_string()).expect("an event");
        let (_, change) = sent(
            "m.room.power_levels",
            levels(true, vec![raised(2, "Ben")], None),
        );
        let lines = differs(&change, &difference);
        let text = |said: &Option<Said>| {
            said.as_ref()
                .map(|said| (said.drawn().text.clone(), said.label.clone()))
        };
        let both = |text: &str| Some((text.to_owned(), text.to_owned()));
        let [role, other] = &*lines else {
            panic!("two lines: {}", lines.len());
        };
        assert_eq!(role.of.label, "Ben");
        assert_eq!(text(&role.before), both("Member, power level 0"));
        assert_eq!(text(&role.after), both("Moderator, power level 50"));
        assert_eq!(
            other.of.drawn().text.as_ref() as &str,
            "x \u{203a} @ben:example.org"
        );
        assert_eq!(other.of.label, "x \u{203a} an identifier");
        assert_eq!(text(&other.before), None);
        assert_eq!(text(&other.after), both("\"a\\u{202e}b\""));
    }

    /// Who has a permission names its number once.
    #[test]
    fn a_permission_s_level_is_said_once() {
        assert_eq!(holders(0, 0), "Everyone (0)");
        assert_eq!(holders(50, 0), "Moderators (50)");
        assert_eq!(holders(75, 0), "Power level 75");
    }

    #[test]
    fn a_long_value_is_cut_and_says_so() {
        let mut said = Said::default();
        exact(&mut said, &"a".repeat(VALUE + 1), false);
        assert!(
            said.label
                .ends_with("(601 characters; the source has them all)")
        );
        let mut said = Said::default();
        exact(&mut said, &"a".repeat(VALUE), false);
        assert_eq!(said.label.len(), VALUE);
    }
}
