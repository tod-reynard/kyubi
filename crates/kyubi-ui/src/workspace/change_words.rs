// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a change of the room says (D1030, D1031): the line it is in a
//! timeline, the line of a run of them, and the lines of its difference.
//!
//! What a line names, a person, a pinned message, a room or a space, is kept
//! with its place in the text and its link, for its colour and the press on it
//! (D1406 to D1408). What a room is called comes from the caller, who knows the
//! rooms of the panel's account.
//!
//! Each text is made twice at once, by the same words: as it is drawn, with
//! user IDs and addresses in it, and as a label or a snapshot says it, with
//! none (D92). What differs and who is named in a run are the core's
//! (`kyubi_core::changes`); this module puts its answers in words.

use std::ops::Range;
use std::sync::Arc;

use kyubi_core::changes::{Deed as Counted, told};
use kyubi_core::event_lines::{LinkDeed, Named as Kind};
use kyubi_core::ids::{MatrixUri, UserId};
use kyubi_matrix::account::changes::{
    CameWent, Change, Deed, Deleter, Difference, Entry, Levels, Listed, PinNamed, RoomNamed, Swap,
    Was, What,
};
use kyubi_matrix::account::members::{Power, Role as MemberRole};
use kyubi_matrix::account::rows::{Person, RoomKey, TimelineRow};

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

/// What the panel's account calls a room.
#[derive(Clone)]
pub(super) struct Called {
    /// Its name, on one line; never empty.
    pub(super) name: String,
    /// Whether it is a space, where the account knows that.
    pub(super) space: Option<bool>,
}

/// What the panel's account calls a room that a change names; `None` for one
/// it knows nothing of. It asks nobody.
pub(super) type Rooms<'a> = &'a dyn Fn(RoomKey) -> Option<Called>;

/// Something a line names that a press opens (D1408).
#[derive(Clone)]
pub(super) struct Named {
    /// Where it stands in the text given to [`Naming`].
    range: Range<usize>,
    /// What it is.
    pub(super) kind: Kind,
    /// The link to it.
    pub(super) href: Arc<str>,
    /// The seed of its colour; none for a message.
    pub(super) seed: Option<u64>,
    /// The room, where it is one or a space.
    pub(super) room: Option<RoomNamed>,
}

/// A text as drawn and as a label says it.
#[derive(Default)]
pub(super) struct Said {
    drawn: Naming,
    /// Without a Matrix identifier.
    pub(super) label: String,
    /// What it names, in order.
    named: Vec<Named>,
}

impl Said {
    fn say(&mut self, words: &str) -> &mut Self {
        self.drawn.say(words);
        self.label.push_str(words);
        self
    }

    /// Says what `say` does, as the person's name.
    fn of_person(&mut self, person: &Person, say: impl FnOnce(&mut Self)) -> &mut Self {
        let from = self.drawn.len();
        say(self);
        if let Ok(user) = UserId::parse(person.user_id()) {
            self.named.push(Named {
                range: from..self.drawn.len(),
                kind: Kind::Person,
                href: MatrixUri::of_user(&user).format_matrix_to().into(),
                seed: Some(person.face.seed),
                room: None,
            });
        }
        self
    }

    fn name(&mut self, person: &Person) -> &mut Self {
        self.of_person(person, |said| {
            said.drawn.name(person);
            said.label.push_str(&label_of(person));
        })
    }

    /// Names a message by `words`.
    fn message(&mut self, pin: &PinNamed, words: &str) -> &mut Self {
        let from = self.drawn.len();
        self.say(words);
        if let Some(href) = &pin.href {
            self.named.push(Named {
                range: from..self.drawn.len(),
                kind: Kind::Message,
                href: Arc::clone(href),
                seed: None,
                room: None,
            });
        }
        self
    }

    /// Names `room` by what `called` has, or by `unknown`. A space is one that
    /// is known to be or, where nothing is known, one that `space` says is.
    fn room(
        &mut self,
        room: &RoomNamed,
        called: Option<&Called>,
        (unknown, space): (&str, bool),
    ) -> &mut Self {
        let from = self.drawn.len();
        self.say(called.map_or(unknown, |called| &called.name));
        let space = called.and_then(|called| called.space).unwrap_or(space);
        self.named.push(Named {
            range: from..self.drawn.len(),
            kind: if space { Kind::Space } else { Kind::Room },
            href: Arc::clone(&room.href),
            seed: Some(room.seed),
            room: Some(room.clone()),
        });
        self
    }

    /// Goes on with `other`.
    fn join(&mut self, other: Self) -> &mut Self {
        let by = self.drawn.len();
        self.drawn.join(other.drawn);
        self.label.push_str(&other.label);
        self.named
            .extend(other.named.into_iter().map(|named| Named {
                range: named.range.start + by..named.range.end + by,
                ..named
            }));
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

    /// What it names, in order.
    pub(super) fn named(&self) -> &[Named] {
        &self.named
    }

    /// The words that name `named`, which is one of its own.
    pub(super) fn words(&self, named: &Named) -> &str {
        let text = self.drawn.text();
        text.get(named.range.clone()).unwrap_or_default()
    }

    /// Where each thing it names stands in `drawn`, its [`Self::drawn`].
    pub(super) fn places(&self, drawn: &Drawn) -> Vec<Range<usize>> {
        let places = self.named.iter();
        places
            .map(|named| drawn.moved_range(&named.range))
            .collect()
    }
}

/// How many of `n` things a list names, and how many it counts: as the core
/// says of the people of a run.
fn named_of(n: usize) -> (usize, usize) {
    let things: Vec<Counted> = (0..n)
        .map(|at| Counted {
            deed: 0,
            who: Some(u64::try_from(at).unwrap_or(u64::MAX)),
        })
        .collect();
    let told = told(&things, NAMED);
    told.first()
        .map_or((0, 0), |told| (told.named.len(), told.others))
}

/// Says "a, b and 3 others" of `things`, each as `say` does.
fn list<T>(said: &mut Said, things: &[T], say: impl Fn(&mut Said, &T)) {
    let (named, others) = named_of(things.len());
    let parts = named + usize::from(others > 0);
    for (at, thing) in things.iter().take(named).enumerate() {
        said.say(joint(at, parts));
        say(said, thing);
    }
    if others > 0 {
        said.say(&and_others(others));
    }
}

/// " and 3 others".
fn and_others(n: usize) -> String {
    let others = if n == 1 { "other" } else { "others" };
    format!(" and {n} {others}")
}

/// Says which rooms or spaces `these` are: "the room Tea", "the spaces Tea and
/// Cup", "an unknown space". `space` says what those are that nothing is known
/// of.
fn places(said: &mut Said, these: &[RoomNamed], space: bool, rooms: Rooms<'_>) {
    let known: Vec<(&RoomNamed, Option<Called>)> =
        these.iter().map(|one| (one, rooms(one.room))).collect();
    let is_space = |called: &Option<Called>| {
        let known = called.as_ref().and_then(|called| called.space);
        known.unwrap_or(space)
    };
    let spaces = known.iter().filter(|(_, called)| is_space(called)).count();
    let all_known = known.iter().all(|(_, called)| called.is_some());
    // No one word is right for rooms and spaces together.
    if all_known {
        said.say(match (spaces, known.len()) {
            (1, 1) => "the space ",
            (spaces, all) if spaces == all => "the spaces ",
            (0, 1) => "the room ",
            (0, _) => "the rooms ",
            _ => "",
        });
    }
    list(said, &known, |said, (room, called)| {
        let unknown = if space {
            "an unknown space"
        } else {
            "an unknown room"
        };
        said.room(room, called.as_ref(), (unknown, space));
    });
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

/// The line of `change`, which `row` holds, with what `rooms` calls the rooms
/// it names.
pub(super) fn line(row: &TimelineRow, change: &Change, rooms: Rooms<'_>) -> Said {
    line_by(sender(row).as_ref(), change, rooms)
}

/// That `by` deleted `messages` messages of `of`, where that is known.
pub(super) fn deletions(
    by: &Person,
    of: Option<&Person>,
    messages: usize,
    reason: Option<&str>,
) -> Said {
    let mut said = Said::default();
    said.name(by)
        .say(" deleted ")
        .say(&counted(messages, "message", "messages"));
    match of {
        Some(of) => said.say(" of ").name(of),
        None => said.say(" (author not known)"),
    };
    said.reason(reason);
    said
}

/// The line of `change`, which `by` made, as [`line`] has it.
pub(super) fn line_by(by: Option<&Person>, change: &Change, rooms: Rooms<'_>) -> Said {
    let mut said = Said::default();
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
            value(&mut said, &change.event_type, swap, &|_, _, _| false);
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
        What::Access {
            rule,
            rooms: of,
            differ,
        } => {
            actor(&mut said);
            access(&mut said, rule, of, differ.as_ref(), rooms);
        }
        What::Addresses { main, others } => {
            actor(&mut said);
            addresses(&mut said, main, others.as_ref());
        }
        What::Pins(Some((pinned, unpinned))) if pinned.len() + unpinned.len() > 0 => {
            actor(&mut said);
            pins(&mut said, pinned, unpinned);
        }
        What::Servers(Some((banned, unbanned))) if banned.len() + unbanned.len() > 0 => {
            actor(&mut said);
            let word = |n| {
                if n == 1 {
                    "the server "
                } else {
                    "the servers "
                }
            };
            came_and_went(
                &mut said,
                ("banned ", banned),
                ("unbanned ", unbanned),
                |said, servers| {
                    said.say(word(servers.len()));
                    list(said, servers, |said, server| {
                        said.id(&plain_name(server), "a server");
                    });
                },
            );
        }
        What::Link { room, deed } => {
            actor(&mut said);
            said.join(link(&change.event_type, *deed, room.as_slice(), rooms));
        }
        What::Created { from, space } => {
            actor(&mut said);
            said.say(if *space {
                "created the space"
            } else {
                "created the room"
            });
            if let Some(from) = from {
                said.say(", which goes on from ");
                places(&mut said, std::slice::from_ref(from), *space, rooms);
            }
        }
        What::Replaced(Some(by)) => {
            actor(&mut said);
            let called = rooms(by.room);
            said.say("replaced the room with ")
                .room(by, called.as_ref(), ("a new one", false));
        }
        What::Encryption { already: true } => {
            actor(&mut said);
            said.say("changed how the room is encrypted");
        }
        What::Rule {
            about,
            entry,
            reason,
        } => {
            actor(&mut said);
            said.join(rule(&change.event_type, *entry, &[about]));
            if let Some(reason) = reason {
                said.say(": ").quote(reason);
            }
        }
        What::Titled { title, entry } => {
            actor(&mut said);
            titled(&mut said, &change.event_type, title.as_deref(), *entry);
        }
        What::Call(entry) => {
            actor(&mut said);
            said.say(call(*entry));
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
        What::Pins(_)
        | What::Servers(_)
        | What::Replaced(None)
        | What::Encryption { already: false }
        | What::Other => {
            actor(&mut said);
            said.say(&did(&change.event_type));
        }
    }
    said
}

/// The line of `change` among those of an opened run, where no sender's name
/// stands over a deleted message.
pub(super) fn line_in_run(row: &TimelineRow, change: &Change, rooms: Rooms<'_>) -> Said {
    let What::Message { by, reason } = &change.what else {
        return line(row, change, rooms);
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

/// Says what came and what went of a list: `came` or `went`, and then the
/// things as `say` does.
fn came_and_went<T>(
    said: &mut Said,
    (came, new): (&str, &[T]),
    (went, gone): (&str, &[T]),
    say: impl Fn(&mut Said, &[T]),
) {
    if !new.is_empty() {
        said.say(came);
        say(said, new);
    }
    if !gone.is_empty() {
        said.say(if new.is_empty() { "" } else { " and " })
            .say(went);
        say(said, gone);
    }
}

/// Says which messages were pinned and unpinned. One is a link; of several the
/// difference has each.
fn pins(said: &mut Said, pinned: &[PinNamed], unpinned: &[PinNamed]) {
    came_and_went(
        said,
        ("pinned ", pinned),
        ("unpinned ", unpinned),
        |said, pins| {
            let words = counted(pins.len(), "message", "messages");
            match pins {
                [one] => said.message(one, &words),
                _ => said.say(&words),
            };
        },
    );
}

/// What somebody did with the link between a space and the rooms `these`, or
/// between the room and the spaces `these`.
fn link(event_type: &str, deed: LinkDeed, these: &[RoomNamed], rooms: Rooms<'_>) -> Said {
    let child = event_type == "m.space.child";
    let (before, after) = match (child, deed) {
        (true, LinkDeed::Added) => ("added ", " to the space"),
        (true, LinkDeed::Removed) => ("took ", " out of the space"),
        (true, LinkDeed::Suggested) => ("recommended ", " in the space"),
        (true, LinkDeed::NotSuggested) => ("no longer recommends ", " in the space"),
        (true, LinkDeed::Moved) => ("moved ", " in the order of the space"),
        (true, LinkDeed::Changed | LinkDeed::MadeMain | LinkDeed::NotMain) => {
            ("changed how ", " can be reached from the space")
        }
        (true, LinkDeed::StillNone) => ("left ", " out of the space, as before"),
        (false, LinkDeed::Added) => ("put the room in ", ""),
        (false, LinkDeed::Removed) => ("took the room out of ", ""),
        (false, LinkDeed::MadeMain) => ("made ", " the main space of the room"),
        (false, LinkDeed::NotMain) => ("no longer calls ", " the main space of the room"),
        (
            false,
            LinkDeed::Changed | LinkDeed::Suggested | LinkDeed::NotSuggested | LinkDeed::Moved,
        ) => ("changed how the room is linked to ", ""),
        (false, LinkDeed::StillNone) => ("left the room out of ", ", as before"),
    };
    let mut said = Said::default();
    said.say(before);
    if these.is_empty() {
        said.say(if child { "a room" } else { "a space" });
    } else {
        places(&mut said, these, !child, rooms);
    }
    said.say(after);
    said
}

/// What somebody did with the entries of a ban list that are about `these`.
fn rule(event_type: &str, entry: Entry, these: &[&Listed]) -> Said {
    let (before, after) = match entry {
        Entry::Added => ("put ", " on the ban list"),
        Entry::Changed => ("changed the entry of ", " on the ban list"),
        Entry::Removed => ("took ", " off the ban list"),
    };
    let what = match event_type {
        "m.policy.rule.server" => "a server",
        "m.policy.rule.room" => "a room",
        _ => "people",
    };
    let mut said = Said::default();
    said.say(before);
    list(&mut said, these, |said, about| match about {
        Listed::Person(who) => {
            said.name(who);
        }
        Listed::Pattern(pattern) => {
            let pattern = plain_name(pattern);
            let many = pattern.contains(['*', '?']);
            said.say(match (what, many) {
                ("a server", false) => "the server ",
                ("a server", true) => "servers like ",
                ("a room", false) => "the room ",
                ("a room", true) => "rooms like ",
                (_, _) => "people like ",
            });
            said.id(&pattern, "a pattern");
        }
        Listed::Unsaid => {
            said.say(what);
        }
    });
    said.say(after);
    said
}

/// What somebody did with a widget, a bridge or a pack of pictures.
fn titled(said: &mut Said, event_type: &str, title: Option<&str>, entry: Entry) {
    let noun = match event_type {
        "m.bridge" | "uk.half-shot.bridge" => "bridge",
        "m.room.image_pack" | "im.ponies.room_emotes" => "pack of emoji and stickers",
        _ => "widget",
    };
    said.say(match entry {
        Entry::Added => "added ",
        Entry::Changed => "changed ",
        Entry::Removed => "removed ",
    });
    match title {
        Some(title) => said.say("the ").say(noun).say(" ").quote(title),
        None => said.say("a ").say(noun),
    };
}

/// What somebody did in a call.
const fn call(entry: Entry) -> &'static str {
    match entry {
        Entry::Added => "joined the call",
        Entry::Changed => "changed their part in the call",
        Entry::Removed => "left the call",
    }
}

/// Says who can join now, with the rooms whose members can.
fn access(
    said: &mut Said,
    swap: &Swap,
    of: &[RoomNamed],
    differ: Option<&(Vec<RoomNamed>, Vec<RoomNamed>)>,
    rooms: Rooms<'_>,
) {
    const JOIN_RULES: &str = "m.room.join_rules";
    let same = matches!((&swap.before, &swap.after), (Was::Set(old), Some(new)) if old == new);
    if same
        && let Some((came, went)) = differ
        && came.len() + went.len() > 0
    {
        came_and_went(
            said,
            ("let members of ", came),
            ("no longer lets members of ", went),
            |said, these| {
                places(said, these, false, rooms);
                said.say(" join");
            },
        );
        return;
    }
    value(said, JOIN_RULES, swap, &|said, rule, now| {
        let asks = match rule {
            "restricted" => "",
            "knock_restricted" => ", or people who ask",
            _ => return false,
        };
        if !now || of.is_empty() {
            return false;
        }
        said.say("members of ");
        places(said, of, false, rooms);
        said.say(asks);
        true
    });
}

/// Says which addresses came and went, the main one first.
fn addresses(said: &mut Said, main: &Swap, others: Option<&CameWent<Arc<str>>>) {
    const ADDRESSES: &str = "m.room.canonical_alias";
    let stays = match (&main.before, &main.after) {
        (Was::Set(old), Some(new)) => old == new,
        (Was::Unset, None) => true,
        _ => false,
    };
    let others = others.filter(|(came, went)| came.len() + went.len() > 0);
    if !stays || others.is_none() {
        value(said, ADDRESSES, main, &|_, _, _| false);
    }
    if let Some((came, went)) = others {
        said.say(if stays { "" } else { "; " });
        came_and_went(
            said,
            ("added ", came),
            ("removed ", went),
            |said, addresses| {
                said.say(if addresses.len() == 1 {
                    "the address "
                } else {
                    "the addresses "
                });
                list(said, addresses, |said, address| {
                    said.id(&plain_name(address), "an address");
                });
            },
        );
    }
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
            said.of_person(who, |said| {
                said.quote(old);
            })
            .say(" is now called ")
            .of_person(who, |said| {
                said.quote(new);
            });
        }
        Some(Swap {
            after: Some(new), ..
        }) => {
            said.name(who)
                .say(" took the name ")
                .of_person(who, |said| {
                    said.quote(new);
                });
        }
        Some(Swap {
            before: Was::Set(old),
            after: None,
        }) => {
            said.of_person(who, |said| {
                said.quote(old);
            })
            .say(" removed their name");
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

/// Says one value in its own way, where it has one: the value, and whether it
/// is the one now. Answers whether it did.
type OwnWay<'a> = &'a dyn Fn(&mut Said, &str, bool) -> bool;

/// What is said after the sender's name of a change of one value.
fn value(said: &mut Said, event_type: &str, swap: &Swap, own_way: OwnWay<'_>) {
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
    let put = |said: &mut Said, value: &str, now: bool| {
        if own_way(said, value, now) {
            // Said.
        } else if event_type == "m.room.canonical_alias" {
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
                put(said, old, false);
            }
        }
        // A topic is long: the difference has the old one.
        (Was::Set(old), Some(new)) if event_type != "m.room.topic" => {
            said.say("changed ").say(noun).say(" from ");
            put(said, old, false);
            said.say(" to ");
            put(said, new, true);
        }
        (Was::Unset, Some(new)) => {
            said.say("set ").say(noun).say(" to ");
            put(said, new, true);
        }
        (_, Some(new)) => {
            said.say("changed ").say(noun).say(" to ");
            put(said, new, true);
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
            said.say("changed the roles of ");
            list(said, people, |said, person| {
                said.name(&person.of);
            });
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
    let sender = |did: String| (did.clone(), did, Whom::Sender);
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
        What::Created { space: true, .. } => sender("created the space".to_owned()),
        What::Encryption { already: true } => {
            sender("changed how the room is encrypted".to_owned())
        }
        What::Call(entry) => sender(call(*entry).to_owned()),
        // What these are about is said with them, and tells one deed from
        // another beside the type.
        What::Link { deed, .. } => sender(format!("{} {deed:?}", change.event_type)),
        What::Rule { entry, .. } => sender(format!("{} {entry:?}", change.event_type)),
        What::Pins(Some((came, went))) if came.len() + went.len() > 0 => {
            sender(format!("{} pins", change.event_type))
        }
        _ => sender(did(&change.event_type)),
    }
}

/// What the changes `these` of one deed did, all together, where a run's line
/// names what they are about: "added the rooms Tea and Cup to the space".
fn about_all(these: &[&Change], rooms: Rooms<'_>) -> Option<Said> {
    let first = these.first()?;
    match &first.what {
        What::Link { deed, .. } => {
            let mut of: Vec<RoomNamed> = Vec::new();
            for change in these {
                if let What::Link {
                    room: Some(room), ..
                } = &change.what
                    && !of.iter().any(|known| known.id == room.id)
                {
                    of.push(room.clone());
                }
            }
            Some(link(&first.event_type, *deed, &of, rooms))
        }
        What::Rule { entry, .. } => {
            let mut of: Vec<&Listed> = Vec::new();
            for change in these {
                if let What::Rule { about, .. } = &change.what
                    && !of.contains(&about)
                {
                    of.push(about);
                }
            }
            Some(rule(&first.event_type, *entry, &of))
        }
        What::Pins(Some((came, went))) if came.len() + went.len() > 0 => {
            let (mut came, mut went) = (Vec::new(), Vec::new());
            for change in these {
                if let What::Pins(Some((new, gone))) = &change.what {
                    came.extend(new.iter().cloned());
                    went.extend(gone.iter().cloned());
                }
            }
            let mut said = Said::default();
            pins(&mut said, &came, &went);
            Some(said)
        }
        _ => None,
    }
}

/// The one line of a run of changes, oldest first: "Ann, Ben and 3 others
/// joined · Cem left". The core says who is named and who counted.
pub(super) fn run_line<'r>(
    changes: impl IntoIterator<Item = (&'r TimelineRow, &'r Change)>,
    rooms: Rooms<'_>,
) -> Said {
    let mut words: Vec<(String, String, Vec<&Change>)> = Vec::new();
    let mut people: Vec<Person> = Vec::new();
    let deeds: Vec<Counted> = changes
        .into_iter()
        .map(|(row, change)| {
            let (one, many, about) = in_a_run(change);
            let deed = words
                .iter()
                .position(|known| known.0 == one)
                .unwrap_or_else(|| {
                    words.push((one, many, Vec::new()));
                    words.len() - 1
                });
            if let Some((_, _, these)) = words.get_mut(deed) {
                these.push(change);
            }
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
    let mut did: Vec<Said> = Vec::new();
    for one in told(&deeds, NAMED) {
        let text = usize::try_from(one.deed).ok().and_then(|at| words.get(at));
        let gone = text.is_some_and(|(deed, ..)| deed == GONE);
        let same = one.others == 0 && last.as_ref() == Some(&one.named);
        if !same {
            said.join(in_a_row(std::mem::take(&mut did)));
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
                said.say(&and_others(one.others));
            }
            if parts == 0 && !gone {
                said.say("Somebody");
            }
            if parts > 0 || !gone {
                said.say(" ");
            }
        }
        let many = one.named.len() + one.others;
        if let Some((single, several, these)) = text {
            let deed = if many > 1 { several } else { single };
            did.push(about_all(these, rooms).unwrap_or_else(|| {
                let words = if gone {
                    gone_messages(one.times, said.label.is_empty() && did.is_empty())
                } else if deed == DELETED && one.times > 1 {
                    format!("deleted {} messages", one.times)
                } else if one.times > many.max(1) {
                    format!("{deed} ({} times)", one.times)
                } else {
                    deed.clone()
                };
                let mut said = Said::default();
                said.say(&words);
                said
            }));
        }
        last = (one.others == 0).then_some(one.named);
    }
    said.join(in_a_row(did));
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
fn in_a_row(did: Vec<Said>) -> Said {
    const CHANGED: &str = "changed ";
    // Only what names nothing goes on from the one before it.
    let changed: Vec<Option<String>> = did
        .iter()
        .map(|deed| {
            let what = deed.label.strip_prefix(CHANGED)?;
            deed.named.is_empty().then(|| what.to_owned())
        })
        .collect();
    let is = |at: usize| changed.get(at).is_some_and(Option::is_some);
    let mut out = Said::default();
    for (at, deed) in did.into_iter().enumerate() {
        match changed.get(at) {
            Some(Some(what)) if at > 0 && is(at - 1) => {
                out.say(if is(at + 1) { ", " } else { " and " }).say(what);
            }
            _ => {
                out.say(if at > 0 { ", " } else { "" }).join(deed);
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
/// every other value by where it stands in the content. What the change names
/// is a link there too, and a room has its name beside its ID.
pub(super) fn differs(change: &Change, difference: &Difference, rooms: Rooms<'_>) -> Vec<Differs> {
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
    let named = names_in(&change.what, rooms);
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
                let value = |text: &Arc<str>| {
                    let mut said = Said::default();
                    exact(&mut said, text, servers);
                    linked(&mut said, &named);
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

/// Something a change names as its content has it: by its ID.
struct InContent {
    id: Arc<str>,
    /// What it is, without its place.
    named: Named,
    /// What the account calls it, where it is a room or a space.
    called: Option<String>,
}

/// What the content of a change names, each once.
fn names_in(what: &What, rooms: Rooms<'_>) -> Vec<InContent> {
    let mut all: Vec<InContent> = Vec::new();
    let mut put = |said: Said, id: &Arc<str>, called: Option<String>| {
        if let Some(named) = said.named.into_iter().next()
            && !all.iter().any(|known| known.id == *id)
        {
            let id = Arc::clone(id);
            all.push(InContent { id, named, called });
        }
    };
    let mut room = |room: &RoomNamed, space: bool| {
        let called = rooms(room.room);
        let mut said = Said::default();
        said.room(room, called.as_ref(), ("", space));
        put(said, &room.id, called.map(|called| called.name));
    };
    match what {
        What::Access { rooms, differ, .. } => {
            let (came, went) = differ.as_ref().map_or((&[][..], &[][..]), |d| (&d.0, &d.1));
            for one in rooms.iter().chain(came).chain(went) {
                room(one, false);
            }
        }
        What::Created {
            from: Some(one),
            space,
        } => room(one, *space),
        What::Replaced(Some(one)) => room(one, false),
        What::Pins(Some((came, went))) => {
            for pin in came.iter().chain(went) {
                let mut said = Said::default();
                said.message(pin, "");
                put(said, &pin.id, None);
            }
        }
        What::Rule {
            about: Listed::Person(who),
            ..
        } => {
            let mut said = Said::default();
            said.name(who);
            put(said, &Arc::from(who.user_id()), None);
        }
        _ => {}
    }
    all
}

/// Makes each ID of `names` that stands in `said` a link, and says what the
/// room is called that one stands for.
fn linked(said: &mut Said, names: &[InContent]) {
    let mut found: Vec<(Range<usize>, &InContent)> = names
        .iter()
        .filter_map(|name| {
            // In quotes, so that no ID is found in the middle of a longer one.
            let at = said.drawn.text().find(&format!("\"{}\"", name.id))? + 1;
            Some((at..at + name.id.len(), name))
        })
        .collect();
    found.sort_by_key(|(range, _)| range.start);
    for (range, name) in &found {
        said.named.push(Named {
            range: range.clone(),
            ..name.named.clone()
        });
    }
    for called in found.iter().filter_map(|(_, name)| name.called.as_ref()) {
        said.say(&format!(" ({called})"));
    }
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

    /// An account that knows no room.
    fn nobody(_: RoomKey) -> Option<Called> {
        None
    }

    /// One that is in the room Tea, by key 1, and the space House, by key 2.
    fn rooms(room: RoomKey) -> Option<Called> {
        let (name, space) = match room.0 {
            1 => ("Tea", false),
            2 => ("House", true),
            _ => return None,
        };
        let name = name.to_owned();
        let space = Some(space);
        Some(Called { name, space })
    }

    fn room(key: u64) -> RoomNamed {
        RoomNamed {
            room: RoomKey(key),
            id: format!("!r{key}:example.org").into(),
            href: format!("https://matrix.to/#/!r{key}%3Aexample.org").into(),
            seed: key,
        }
    }

    fn pin(key: u64) -> PinNamed {
        PinNamed {
            id: format!("$p{key}").into(),
            href: Some(format!("https://matrix.to/#/!r1%3Aexample.org/%24p{key}").into()),
        }
    }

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
        line(&row, &change, &rooms).label
    }

    fn swapped(before: Option<&str>, after: Option<&str>) -> Swap {
        Swap {
            before: before.map_or(Was::Unset, |text| Was::Set(text.into())),
            after: after.map(Into::into),
        }
    }

    fn swap(before: Option<&str>, after: Option<&str>) -> What {
        What::Value(swapped(before, after))
    }

    /// Who can join, with the rooms of these keys, and those that came and
    /// went.
    fn access(
        before: Option<&str>,
        after: Option<&str>,
        of: &[u64],
        differ: Option<(&[u64], &[u64])>,
    ) -> What {
        let all = |keys: &[u64]| keys.iter().copied().map(room).collect();
        What::Access {
            rule: swapped(before, after),
            rooms: all(of),
            differ: differ.map(|(came, went)| (all(came), all(went))),
        }
    }

    fn link_to(key: u64, deed: LinkDeed) -> What {
        let room = Some(room(key));
        What::Link { room, deed }
    }

    /// D1406: a line says which room, space, server, address or entry it is
    /// about, and what became of it.
    #[test]
    #[expect(clippy::too_many_lines, reason = "a table of every kind")]
    fn a_line_names_what_it_is_about() {
        let (child, parent) = ("m.space.child", "m.space.parent");
        let texts = |texts: &[&str]| -> Vec<Arc<str>> {
            texts.iter().map(|text| Arc::from(*text)).collect()
        };
        let listed = |about, entry| What::Rule {
            about,
            entry,
            reason: Some("spam".into()),
        };
        let titled = |title: Option<&str>, entry| What::Titled {
            title: title.map(Into::into),
            entry,
        };
        let restricted = Some("restricted");
        for (event_type, what, expected) in [
            (
                child,
                link_to(1, LinkDeed::Added),
                "added the room Tea to the space",
            ),
            (
                child,
                link_to(2, LinkDeed::Removed),
                "took the space House out of the space",
            ),
            (
                child,
                link_to(9, LinkDeed::Added),
                "added an unknown room to the space",
            ),
            (
                child,
                link_to(1, LinkDeed::Suggested),
                "recommended the room Tea in the space",
            ),
            (
                child,
                link_to(1, LinkDeed::NotSuggested),
                "no longer recommends the room Tea in the space",
            ),
            (
                child,
                link_to(1, LinkDeed::Moved),
                "moved the room Tea in the order of the space",
            ),
            (
                child,
                link_to(1, LinkDeed::Changed),
                "changed how the room Tea can be reached from the space",
            ),
            (
                parent,
                link_to(2, LinkDeed::Added),
                "put the room in the space House",
            ),
            (
                parent,
                link_to(9, LinkDeed::Added),
                "put the room in an unknown space",
            ),
            (
                parent,
                link_to(2, LinkDeed::Removed),
                "took the room out of the space House",
            ),
            (
                parent,
                link_to(2, LinkDeed::MadeMain),
                "made the space House the main space of the room",
            ),
            (
                parent,
                What::Link {
                    room: None,
                    deed: LinkDeed::Added,
                },
                "put the room in a space",
            ),
            (
                "m.room.join_rules",
                access(Some("invite"), restricted, &[1, 2], Some((&[1, 2], &[]))),
                "changed who can join from people who are invited to members of Tea and House",
            ),
            (
                "m.room.join_rules",
                access(restricted, restricted, &[1], Some((&[1], &[9]))),
                "let members of the room Tea join and no longer lets members of an unknown \
                 room join",
            ),
            (
                "m.room.join_rules",
                access(None, Some("knock_restricted"), &[2], None),
                "set who can join to members of the space House, or people who ask",
            ),
            (
                "m.room.canonical_alias",
                What::Addresses {
                    main: swapped(Some("#a:example.org"), Some("#a:example.org")),
                    others: Some((texts(&["#b:example.org"]), texts(&["#c:x", "#d:x"]))),
                },
                "added the address an address and removed the addresses an address and an address",
            ),
            (
                "m.room.server_acl",
                What::Servers(Some((texts(&["a.example"]), Vec::new()))),
                "banned the server a server",
            ),
            (
                "m.room.pinned_events",
                What::Pins(Some((vec![pin(1)], Vec::new()))),
                "pinned a message",
            ),
            (
                "m.room.create",
                What::Created {
                    from: Some(room(1)),
                    space: false,
                },
                "created the room, which goes on from the room Tea",
            ),
            (
                "m.room.create",
                What::Created {
                    from: None,
                    space: true,
                },
                "created the space",
            ),
            (
                "m.room.tombstone",
                What::Replaced(Some(room(1))),
                "replaced the room with Tea",
            ),
            (
                "m.room.tombstone",
                What::Replaced(Some(room(9))),
                "replaced the room with a new one",
            ),
            (
                "m.room.tombstone",
                What::Replaced(None),
                "replaced the room with a new one",
            ),
            (
                "m.room.encryption",
                What::Encryption { already: false },
                "turned on encryption",
            ),
            (
                "m.room.encryption",
                What::Encryption { already: true },
                "changed how the room is encrypted",
            ),
            (
                "m.policy.rule.user",
                listed(Listed::Person(who(2, "Ben")), Entry::Added),
                "put Ben on the ban list: \u{201c}spam\u{201d}",
            ),
            (
                "m.policy.rule.server",
                listed(Listed::Pattern("*.example".into()), Entry::Removed),
                "took servers like a pattern off the ban list: \u{201c}spam\u{201d}",
            ),
            (
                "im.vector.modular.widgets",
                titled(Some("Board"), Entry::Added),
                "added the widget \u{201c}Board\u{201d}",
            ),
            (
                "im.ponies.room_emotes",
                titled(None, Entry::Removed),
                "removed a pack of emoji and stickers",
            ),
            (
                "org.matrix.msc3401.call.member",
                What::Call(Entry::Added),
                "joined the call",
            ),
        ] {
            assert_eq!(said(event_type, what), format!("Ann {expected}"));
        }
    }

    /// Everything a line names is a link that stands where its name does, and
    /// is drawn in its own colour.
    #[test]
    fn what_a_line_names_is_a_link_where_it_stands() {
        let (row, change) = sent("m.space.parent", link_to(2, LinkDeed::Added));
        let named = |said: &Said| -> Vec<(String, Kind, String)> {
            let drawn = said.drawn();
            said.named()
                .iter()
                .zip(said.places(&drawn))
                .map(|(named, at)| {
                    let text = drawn.text.get(at).expect("in the text").to_owned();
                    (text, named.kind, named.href.to_string())
                })
                .collect()
        };
        let ann = "https://matrix.to/#/@ann:example.org";
        let of = |text: &str, kind, href: &str| (text.to_owned(), kind, href.to_owned());
        assert_eq!(
            named(&line(&row, &change, &rooms)),
            [
                of("Ann", Kind::Person, ann),
                of("House", Kind::Space, &room(2).href)
            ]
        );
        assert_eq!(
            named(&line(&row, &change, &nobody)),
            [
                of("Ann", Kind::Person, ann),
                of("an unknown space", Kind::Space, &room(2).href)
            ]
        );
        // A user ID with an escape in it moves what stands after it.
        let what = levels(true, vec![raised(2, "Ben"), raised(3, "Cem")], None);
        let (mut row, change) = sent("m.room.power_levels", what);
        (row.sender_name, row.sender_id) = ("@\u{e9}:example.org".to_owned(), None);
        let texts: Vec<String> = named(&line(&row, &change, &rooms))
            .into_iter()
            .map(|(text, ..)| text)
            .collect();
        assert_eq!(texts[texts.len() - 2..], ["Ben", "Cem"]);
        // A run's line names them too, each thing once.
        let sent: Vec<_> = [1, 2, 7, 9, 1]
            .map(|key| sent("m.space.child", link_to(key, LinkDeed::Added)))
            .into();
        let run = run_line(sent.iter().map(|(row, change)| (row, change)), &rooms);
        assert_eq!(run.label, "Ann added Tea, House and 2 others to the space");
        assert_eq!(
            named(&run),
            [
                of("Ann", Kind::Person, ann),
                of("Tea", Kind::Room, &room(1).href),
                of("House", Kind::Space, &room(2).href)
            ]
        );
    }

    /// The difference draws an ID as it is, as a link, with the room's name.
    #[test]
    fn a_difference_names_the_rooms_of_its_ids() {
        let allow = |id: &str| json!({"type": "m.room_membership", "room_id": id});
        let json = json!({
            "content": {"join_rule": "restricted", "allow": [allow("!r1:example.org")]},
            "unsigned": {"prev_content": {"join_rule": "restricted"}},
        });
        let difference = Difference::read(&json.to_string()).expect("an event");
        let (_, change) = sent(
            "m.room.join_rules",
            access(
                Some("restricted"),
                Some("restricted"),
                &[1],
                Some((&[1], &[])),
            ),
        );
        let lines = differs(&change, &difference, &rooms);
        let after = lines[0].after.as_ref().expect("a value");
        let drawn = after.drawn();
        assert!(drawn.text.ends_with("(Tea)"), "{}", drawn.text);
        let [at] = &*after.places(&drawn) else {
            panic!("one link");
        };
        assert_eq!(drawn.text.get(at.clone()), Some("!r1:example.org"));
        assert!(!after.label.contains("example.org"));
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
                access(Some("invite"), Some("public"), &[], None),
                "Ann changed who can join from people who are invited to anyone",
            ),
            (
                "m.room.canonical_alias",
                What::Addresses {
                    main: swapped(Some("#tea:example.org"), Some("#cup:example.org")),
                    others: None,
                },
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
                What::Pins(Some((vec![pin(1), pin(2)], vec![pin(3)]))),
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
            assert_eq!(line(&row, &change, &nobody).label, alone);
            assert_eq!(line_in_run(&row, &change, &nobody).label, in_run);
        }
        // The reason is there in full.
        let (row, change) = deleted(ben(), true, Some(long));
        assert!(line(&row, &change, &nobody).label.contains(long));
    }

    /// Many deletions in a row are counted, and those that nobody signs
    /// name nobody.
    #[test]
    fn a_run_of_deleted_messages_is_counted() {
        let run = |of: Vec<Deleter<Person>>| {
            let rows: Vec<_> = of.into_iter().map(|by| deleted(by, false, None)).collect();
            run_line(rows.iter().map(|(row, change)| (row, change)), &nobody).label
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
                "Ann changed the roles of Ben and Cem and a permission",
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
            run_line(sent.iter().map(|(row, change)| (row, change)), &rooms).label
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
        let lines = differs(&change, &difference, &nobody);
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
