// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `/invite`, `/kick`, `/ban`, `/unban`, `/op` and `/deop`
//! ([D461](../../../../docs/architecture.md#decision-records)).
//!
//! A command only names people and rooms: here its words become the list of
//! `acting.rs`, which asks the core about each person in each room, shows
//! the question and has the requests sent. Nothing is sent from this file
//! but reads of who is in a room, for a pattern, and of who came into it, for
//! `--joined` ([D1262](../../../../docs/architecture.md#decision-records)).
//!
//! The draft stays in the composer until the list is handed over, so a
//! command that names nobody can be put right.
//!
//! A user ID is text to draw only and is in no label, snapshot or log
//! (D92).

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Window};
use kyubi_core::command::matches_pattern;
use kyubi_core::moderation::{Act, Refusal};
use kyubi_core::sweep::Range;
use kyubi_feature_api::command_line::{Named, Parsed};
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::deleting::Who;
use kyubi_matrix::account::members::{Candidate, Member, MembersCommand};
use kyubi_matrix::account::mentions::{DraftText, MentionTo};
use kyubi_matrix::account::moderation::{ModerationCommand, Rights, Stopper, stopper};
use kyubi_matrix::account::newcomers::Search;
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::account::steer::Stop;
use tokio::sync::oneshot;

use super::Workspace;
use super::acting::{ROLES, Target, Wanted, counted};
use super::cleaning;
use super::command_table::{DELETE, DRY_RUN, IN, JOINED, LEVEL, REASON, YES};
use super::completion::person_name;
use super::link_opener::LINK_WAITS;
use super::members::member_name;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::typed_in::TypedIn;

/// A command about people.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PeopleCommand {
    Invite,
    /// Removes them from the room.
    Kick,
    Ban,
    Unban,
    /// Gives them a role.
    Op,
    /// Takes their role away again.
    Deop,
}

/// What the window keeps of commands about people.
#[derive(Default)]
pub(super) struct PeopleCommandsUi {
    /// Numbers the commands: only the last one acts.
    last: u64,
    /// Commands whose people are still read, for the idle signal.
    pending: usize,
    /// The last command's reading of who came into a room.
    reading: Option<Reading>,
}

/// How often a reading looks whether its command still stands.
const WATCHES: Duration = Duration::from_millis(250);

/// A reading of who came into a room. It ends once this is dropped: with the
/// next command, with the one that asked for it, and with the window.
struct Reading(Stopper);

impl Drop for Reading {
    fn drop(&mut self) {
        self.0.stop();
    }
}

impl PeopleCommandsUi {
    pub(super) const fn pending(&self) -> usize {
        self.pending
    }

    /// A command begins to read whom it names, and only the last one acts.
    pub(super) fn begin(&mut self) -> u64 {
        self.reading = None;
        self.last += 1;
        self.pending += 1;
        self.last
    }

    /// Command `turn` has read whom it names. Whether it still is the last.
    pub(super) const fn end(&mut self, turn: u64) -> bool {
        self.pending = self.pending.saturating_sub(1);
        self.last == turn
    }
}

/// Whom a word of the command names.
enum Whom {
    /// Whom a mention names.
    Mention(UserKey),
    /// A whole user ID.
    Id(String),
    /// The members this matches.
    Pattern(String),
}

/// Somebody a command names, as the question draws them.
#[derive(Clone)]
struct Known {
    user: UserKey,
    name: Option<String>,
    id: String,
}

impl Known {
    fn of(person: &Candidate) -> Self {
        Self {
            user: person.user,
            name: person_name(person),
            id: person.user_id.clone(),
        }
    }
}

/// The level `--level` gives: a role's name or a number.
fn level(text: &str) -> Option<i64> {
    let word = text.trim();
    let role = ROLES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(word));
    role.map(|(_, level)| *level).or_else(|| word.parse().ok())
}

/// Sends what `make` builds to the account and waits for the answer.
pub(super) async fn ask<T>(
    handle: &Arc<dyn AccountHandle>,
    make: impl FnOnce(oneshot::Sender<T>) -> Command,
) -> Option<T> {
    let (done, answer) = oneshot::channel();
    handle.command(make(done)).ok()?;
    answer.await.ok()
}

async fn rights_in(handle: &Arc<dyn AccountHandle>, room: RoomKey) -> Option<Rights> {
    let make = |done| Command::Moderation(ModerationCommand::Rights { room, done });
    ask(handle, make).await.flatten()
}

/// Everyone the account knows of in `room`, whatever their membership;
/// `None` where they could not be read.
pub(super) async fn everybody_in(
    handle: &Arc<dyn AccountHandle>,
    room: RoomKey,
) -> Option<Vec<Member>> {
    let make = |done| Command::Members(MembersCommand::Everybody { room, done });
    ask(handle, make).await.flatten()
}

/// Whether a pattern that `member` matches means them: never the account
/// itself, nor those for whom the core has nothing to do, such as whoever is
/// banned already. Whom the account may not act on is listed, with why.
fn meant(member: &Member, room: RoomKey, act: Act, rights: Option<&Rights>) -> bool {
    let nothing_to_do = |refusal| {
        matches!(
            refusal,
            Refusal::Yourself
                | Refusal::NotThere
                | Refusal::AlreadyIn
                | Refusal::IsBanned
                | Refusal::AlreadyBanned
                | Refusal::NotBanned
                | Refusal::Unchanged
        )
    };
    let refused = rights.and_then(|rights| rights.refuses(room, member, act));
    !member.own && !refused.is_some_and(nothing_to_do)
}

/// What the account's store has of the people `mentioned`, from the room
/// `here` and then from `rooms`, until each is found.
async fn known(
    handle: &Arc<dyn AccountHandle>,
    mut mentioned: Vec<UserKey>,
    here: RoomKey,
    rooms: &[RoomKey],
) -> Vec<Known> {
    let mut found = Vec::new();
    for room in std::iter::once(here).chain(rooms.iter().copied()) {
        if mentioned.is_empty() {
            break;
        }
        let full = false;
        let make = |done| Command::Members(MembersCommand::Mentionable { room, full, done });
        let listed = ask(handle, make).await.flatten().unwrap_or_default();
        for person in listed.people.iter().chain(&listed.banned) {
            if mentioned.contains(&person.user) {
                mentioned.retain(|user| *user != person.user);
                found.push(Known::of(person));
            }
        }
    }
    found
}

/// The people `whom` names in each of `rooms`, each person once in a room,
/// or why there is no such list. `here` is the room of the composer, whose
/// menu the mentions came from.
async fn people(
    handle: &Arc<dyn AccountHandle>,
    act: Act,
    here: RoomKey,
    rooms: &[RoomKey],
    whom: Vec<Whom>,
) -> Result<Vec<Target>, String> {
    const GONE: &str = "the account is not connected";
    let mut named: Vec<Known> = Vec::new();
    let mut patterns: Vec<(String, bool)> = Vec::new();
    // The question names everybody by their user ID, so a mention of
    // somebody the store no longer lists is not acted on.
    let mentioned = whom.iter().filter_map(|whom| match whom {
        Whom::Mention(user) => Some(*user),
        _ => None,
    });
    let mentioned = known(handle, mentioned.collect(), here, rooms).await;
    for whom in whom {
        match whom {
            Whom::Mention(user) => {
                let person = mentioned.iter().find(|known| known.user == user);
                named.push(person.cloned().ok_or(
                    "one of those people is not in the room any more; write their whole user ID",
                )?);
            }
            Whom::Id(id) => {
                let make = |done| {
                    let id = id.clone();
                    Command::Moderation(ModerationCommand::Person { id, done })
                };
                let user = ask(handle, make).await.ok_or(GONE)?;
                named.push(Known {
                    user: user.ok_or("one of those is no user ID")?,
                    name: None,
                    id,
                });
            }
            Whom::Pattern(pattern) => patterns.push((pattern, false)),
        }
    }
    let mut targets: Vec<Target> = Vec::new();
    for room in rooms {
        let mut people = named.clone();
        if !patterns.is_empty() {
            let rights = rights_in(handle, *room).await;
            let members = everybody_in(handle, *room)
                .await
                .ok_or("the members of a room could not be read")?;
            for member in &members {
                let mut matched = false;
                for (pattern, found) in &mut patterns {
                    if matches_pattern(pattern.as_bytes(), member.user_id.as_bytes())
                        && meant(member, *room, act, rights.as_ref())
                    {
                        *found = true;
                        matched = true;
                    }
                }
                if matched {
                    people.push(Known {
                        user: member.user,
                        name: member_name(member),
                        id: member.user_id.clone(),
                    });
                }
            }
        }
        for person in people {
            if !targets
                .iter()
                .any(|t| (t.room, t.user) == (*room, person.user))
            {
                targets.push(Target {
                    room: *room,
                    user: person.user,
                    name: person.name,
                    id: Some(person.id),
                });
            }
        }
    }
    if patterns.iter().any(|(_, found)| !found) {
        return Err(if patterns.len() == 1 {
            "that pattern matches nobody it could be done to".to_owned()
        } else {
            "one of those patterns matches nobody it could be done to".to_owned()
        });
    }
    Ok(targets)
}

/// What the question says of `unclear` people of whom it is not known whether
/// they joined in the time the command gave.
pub(super) fn left_out(unclear: usize) -> Option<String> {
    (unclear > 0).then(|| {
        let many = counted(unclear, "other member", "other members");
        format!(
            "Of {many} the homeserver does not say whether they joined in that time. They are \
             left out."
        )
    })
}

/// Who came into `rooms` in the span `range`, of those `whom` names or of
/// everybody, and what the question says of those it can't tell. Kyubi reads
/// it from the rooms' member events (D1262).
async fn newcomers(
    handle: &Arc<dyn AccountHandle>,
    act: Act,
    rooms: Vec<RoomKey>,
    (whom, range): (Vec<Whom>, Range),
    stop: Stop,
) -> Result<(Vec<Target>, usize), String> {
    const GONE: &str = "the account is not connected";
    let mut who = Vec::new();
    for whom in whom {
        who.push(match whom {
            Whom::Mention(user) => Who::User(user),
            Whom::Id(id) => {
                let make = |done| Command::Moderation(ModerationCommand::Person { id, done });
                let user = ask(handle, make).await.ok_or(GONE)?;
                Who::User(user.ok_or("one of those is no user ID")?)
            }
            Whom::Pattern(pattern) => Who::Pattern(pattern),
        });
    }
    let search = Search {
        rooms,
        range,
        act,
        who,
    };
    let make = |done| Command::Moderation(ModerationCommand::FindArrivals { search, stop, done });
    let arrived = ask(handle, make).await.flatten().ok_or(GONE)?;
    if !arrived.missed.is_empty() {
        return Err("who joined a room could not be read".to_owned());
    }
    if arrived.people.is_empty() {
        return Err(left_out(arrived.unclear).map_or_else(
            || "nobody it could be done to joined in that time".to_owned(),
            |unclear| format!("nobody is known to have joined in that time. {unclear}"),
        ));
    }
    let people = arrived.people.into_iter().map(|person| Target {
        room: person.room,
        user: person.user,
        name: person.name,
        id: Some(person.id),
    });
    Ok((people.collect(), arrived.unclear))
}

/// The level of everyone in `rooms`, which `/deop` gives.
async fn everyones(handle: &Arc<dyn AccountHandle>, rooms: &[RoomKey]) -> Result<i64, String> {
    let mut level = None;
    for room in rooms {
        let rights = rights_in(handle, *room).await;
        let here = rights
            .ok_or("the power levels of a room could not be read")?
            .users_default;
        if level.is_some_and(|level| level != here) {
            return Err(
                "everyone's power level is not the same in those rooms; name one with /op --level"
                    .to_owned(),
            );
        }
        level = Some(here);
    }
    Ok(level.unwrap_or_default())
}

impl Workspace {
    /// The rooms `--in` names, or `here`, and whether one of them stands for
    /// the rooms in a space. Without `spaces` a space is itself alone. An
    /// address the account has no room of gives `None`.
    pub(super) fn rooms_given(
        &self,
        account: usize,
        here: RoomKey,
        given: &Parsed,
        spaces: bool,
    ) -> Option<(Vec<RoomKey>, bool)> {
        let (mut rooms, mut spread) = (Vec::new(), false);
        for named in given.named_by(IN) {
            let room = match named {
                Named::Mention(MentionTo::Room(room)) => room,
                Named::Id(address) => self.room_at(account, &address)?,
                Named::Mention(_) | Named::Pattern(_) => return None,
            };
            rooms.push(room);
            let space = self.accounts.get(account).is_some_and(|model| {
                Self::timeline_entry(model, room).is_some_and(|entry| entry.space)
            });
            if spaces && space {
                spread = true;
                rooms.extend(self.space_rooms(account, room));
            }
        }
        if rooms.is_empty() {
            rooms.push(here);
        }
        let mut seen = std::collections::HashSet::new();
        rooms.retain(|room| seen.insert(room.0));
        Some((rooms, spread))
    }

    /// Carries out a command about people, typed as `body` behind /`name` in
    /// the focused panel, which is bound to (`account`, `room`).
    #[expect(
        clippy::too_many_arguments,
        reason = "the command, the panel's (account, room) and gpui's two"
    )]
    pub(super) fn run_people_command(
        &mut self,
        command: PeopleCommand,
        name: &str,
        account: usize,
        room: RoomKey,
        given: &Parsed,
        body: &DraftText,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let name = name.to_owned();
        if self.question_waits(self.layout.focused_panel().raw()) {
            return self.refuse(LINK_WAITS, cx);
        }
        let Some(typed) = self.typed_in(body, window, cx) else {
            return;
        };
        let act = match command {
            PeopleCommand::Invite => Some(Act::Invite),
            PeopleCommand::Kick => Some(Act::Remove),
            PeopleCommand::Ban => Some(Act::Ban),
            PeopleCommand::Unban => Some(Act::Unban),
            PeopleCommand::Op => {
                let Some(level) = given.text(LEVEL).map_or(Some(50), level) else {
                    return self.refuse(
                        format!("Refused: /{name}: --level is admin, moderator or a number"),
                        cx,
                    );
                };
                Some(Act::SetLevel(level))
            }
            // What everyone has, which the rooms say.
            PeopleCommand::Deop => None,
        };
        let Some((rooms, spread)) = self.rooms_given(account, room, given, true) else {
            return self.refuse(
                format!("Refused: /{name}: this account is in no room of one of those addresses"),
                cx,
            );
        };
        let Some(handle) = self
            .accounts
            .get(account)
            .filter(|model| !model.removed)
            .map(|model| Arc::clone(&model.handle))
        else {
            return self.refuse("Refused: the account is not connected", cx);
        };
        let whom: Vec<Whom> = given
            .named
            .iter()
            .filter_map(|named| match named {
                Named::Mention(MentionTo::User(user)) => Some(Whom::Mention(*user)),
                Named::Mention(_) => None,
                Named::Id(id) => Some(Whom::Id(id.clone())),
                Named::Pattern(pattern) => Some(Whom::Pattern(pattern.clone())),
            })
            .collect();
        // Text behind the people of an invitation is its reason, and one
        // person is invited without a question. So what starts as a name
        // does is taken for one that is not whole.
        if command == PeopleCommand::Invite
            && given.text(REASON).is_none()
            && given.rest.text.trim_start().starts_with(['@', '#', '!'])
        {
            return self.refuse(
                "Refused: /invite: the text behind the people is the reason, and this one starts \
                 as a person or a room does. Name a room behind --in, and put such a reason \
                 behind --reason",
                cx,
            );
        }
        let joined = given.text(JOINED).map(|past| cleaning::past(past.trim()));
        let joined = match joined.transpose() {
            Ok(joined) => joined,
            Err(why) => return self.refuse(format!("Refused: /{name}: --joined {why}"), cx),
        };
        if joined.is_none() && whom.is_empty() {
            return self.refuse(
                format!("Refused: /{name}: name somebody: @ lists the people here"),
                cx,
            );
        }
        // A name or a pattern that is not whole would be the reason, and the
        // command would take everybody who joined.
        if joined.is_some() && !given.rest.text.trim().is_empty() {
            return self.refuse(
                format!(
                    "Refused: /{name}: with --joined a reason goes behind --reason, and people \
                     are picked from the menu or written as whole user IDs"
                ),
                cx,
            );
        }
        let delete = given.text(DELETE).map(str::trim);
        if let Some(Err(why)) = delete.map(cleaning::past) {
            return self.refuse(format!("Refused: /{name}: --delete {why}"), cx);
        }
        let pattern =
            spread || joined.is_some() || whom.iter().any(|whom| matches!(whom, Whom::Pattern(_)));
        let reason = given.text(REASON).unwrap_or(given.rest.text.as_str());
        let mut wanted = Wanted {
            account,
            act: act.unwrap_or(Act::SetLevel(0)),
            targets: Vec::new(),
            reason: reason.trim().to_owned(),
            answers: false,
            pattern,
            yes: given.has(YES),
            choose: false,
            dry: given.has(DRY_RUN),
            delete: delete.map(str::to_owned),
            joined: None,
            typed: None,
        };
        let turn = self.people_commands.begin();
        let reads = joined.is_some();
        let joined = joined.map(|range| {
            self.watch_reading(turn, typed.clone(), window, cx);
            let (stopper, stop) = stopper();
            self.people_commands.reading = Some(Reading(stopper));
            (range, stop)
        });
        self.status = Some(if joined.is_some() {
            "Reading who joined. Change or clear the command to stop".into()
        } else {
            "Reading who that is…".into()
        });
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let found = async {
                if act.is_none() {
                    wanted.act = Act::SetLevel(everyones(&handle, &rooms).await?);
                }
                if let Some((range, stop)) = joined {
                    let whom = (whom, range);
                    let (targets, unclear) =
                        newcomers(&handle, wanted.act, rooms, whom, stop).await?;
                    wanted.targets = targets;
                    wanted.joined = Some(unclear);
                    // Whom it leaves out is said before anything is done.
                    wanted.yes &= unclear == 0;
                } else {
                    wanted.targets = people(&handle, wanted.act, room, &rooms, whom).await?;
                }
                Ok::<Wanted, String>(wanted)
            }
            .await;
            let _updated = this.in_place(cx, |this, window, cx| {
                if !this.people_commands.end(turn) {
                    return;
                }
                this.status = None;
                this.data_revision += 1;
                cx.notify();
                let stopped = reads && this.people_commands.reading.take().is_none();
                match found {
                    _ if stopped => this.went_on(&name, cx),
                    // The question opens where the command was typed, and
                    // takes the keys only from its composer (D11).
                    Ok(_) if !this.goes_on(&typed, window, cx) => this.went_on(&name, cx),
                    Ok(mut wanted) => {
                        wanted.typed = Some(typed);
                        this.act_on_people(wanted, window, cx);
                    }
                    Err(why) => {
                        this.status = Some(StatusLine::refused(format!("Refused: /{name}: {why}")));
                    }
                }
            });
        })
        .detach();
    }

    /// Ends the reading of who joined once the composer no longer holds the
    /// command `turn`, typed there as `typed`: what it found would be thrown
    /// away.
    fn watch_reading(
        &self,
        turn: u64,
        typed: TypedIn,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(WATCHES).await;
                let goes = this.update_in(cx, |this, window, cx| {
                    let reads =
                        this.people_commands.last == turn && this.people_commands.reading.is_some();
                    if reads && !this.holds(&typed, window, cx) {
                        this.people_commands.reading = None;
                        return false;
                    }
                    reads
                });
                if !goes.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_a_role_or_a_number() {
        assert_eq!(level("admin"), Some(100));
        assert_eq!(level("Moderator"), Some(50));
        assert_eq!(level("75"), Some(75));
        assert_eq!(level("-1"), Some(-1));
        assert_eq!(level("lots"), None);
        assert_eq!(level(""), None);
    }
}
