// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The addresses of a room or a space
//! ([D1265](../../../../docs/architecture.md#decision-records)).
//!
//! They are in two places: the directory of the account's homeserver, which
//! says where an address of that server leads, and the room's event
//! `m.room.canonical_alias`, which says which of them the room shows. What
//! has to be done to both for what the user wants is the core's answer
//! ([`kyubi_core::addresses::step`]), asked anew before every try: here the
//! two are read, and its parts are carried out in their order.

use std::collections::{HashMap, HashSet};

use kyubi_core::addresses::{self, Held, Stands, Step, Wanted};
use matrix_sdk::ruma::api::client::alias::{create_alias, delete_alias, get_alias};
use matrix_sdk::ruma::api::client::room::aliases;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::{OwnedRoomAliasId, RoomAliasId};
use matrix_sdk::{Client, Room};
use serde_json::{Map, Value};

use super::moderation::{Failure, Sent, Stop, Tries, once, patiently, state, unread, write_state};

/// An address the room has, or is to get.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    /// It, as `#tea:example.org`.
    pub text: String,
    /// Whether it is of the account's homeserver.
    pub own: bool,
    /// Whether that homeserver says that it leads to the room.
    pub here: bool,
    /// Whether the room's event names it as the main one.
    pub main: bool,
    /// Whether the room's event lists it among the others.
    pub listed: bool,
}

impl std::fmt::Debug for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Address")
            .field("own", &self.own)
            .field("here", &self.here)
            .field("main", &self.main)
            .field("listed", &self.listed)
            .finish_non_exhaustive()
    }
}

/// The addresses a room has, each once: the main one, unless it is listed
/// too, those its event lists in their order, and those only the account's
/// homeserver knows.
#[derive(Clone, PartialEq, Eq)]
pub struct Addresses {
    /// The account's homeserver, whose addresses it can make.
    pub server: String,
    /// The addresses.
    pub all: Vec<Address>,
}

impl std::fmt::Debug for Addresses {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(&self.all).finish()
    }
}

/// What the user wants of some addresses, in the order they said so. The
/// others stay as they are.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AddressesEdit(Vec<(String, Stands)>);

impl std::fmt::Debug for AddressesEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let stands = self.0.iter().map(|(_, stands)| stands);
        f.debug_list().entries(stands).finish()
    }
}

impl AddressesEdit {
    /// How many addresses it is about.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether it changes nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What is wanted of the address `text`, if it is among them.
    #[must_use]
    pub fn of(&self, text: &str) -> Option<Stands> {
        let mut wanted = self.0.iter();
        wanted.find_map(|(of, stands)| (of == text).then_some(*stands))
    }

    /// Wants the address `text` to be `stands`.
    pub fn want(&mut self, text: &str, stands: Stands) {
        self.forget(text);
        self.0.push((text.to_owned(), stands));
    }

    /// Wants nothing of the address `text` any more.
    pub fn forget(&mut self, text: &str) {
        self.0.retain(|(of, _)| of != text);
    }

    /// Takes the change of the address `text` back: what is wanted of it, or
    /// else the new main address, which alone changes one that nothing is
    /// wanted of.
    pub fn revert(&mut self, text: &str) {
        if self.of(text).is_some() {
            self.forget(text);
        } else {
            self.0.retain(|(_, stands)| *stands != Stands::Main);
        }
    }

    /// Drops every wish without which the addresses would end the same.
    pub fn settle(&mut self, held: &Addresses) {
        let end = held.edited(self);
        let mut at = 0;
        while at < self.0.len() {
            let mut fewer = self.clone();
            fewer.0.remove(at);
            if held.edited(&fewer) == end {
                *self = fewer;
            } else {
                at += 1;
            }
        }
    }
}

/// An address as an edit leaves it.
#[derive(Clone, PartialEq, Eq)]
pub struct Edited {
    /// It, as `#tea:example.org`.
    pub text: String,
    /// What it is then.
    pub stands: Stands,
    /// What it is now; `None` for one the room does not have yet.
    pub was: Option<Stands>,
    /// Whether it leads to the room, as far as the account's homeserver can
    /// say: `None` of another server's.
    pub leads: Option<bool>,
    /// Whether the account's homeserver is to make it lead to the room.
    pub made: bool,
    /// Whether it can be in no list and still lead to the room: only the
    /// account's homeserver can be told so, where it knows the address or is
    /// to.
    pub can_be_unlisted: bool,
}

/// Why typed text is no new address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressFault {
    /// There is nothing.
    Empty,
    /// No address may have such a character, or it is too long.
    Form,
    /// The room has it already.
    There,
}

impl Edited {
    /// Whether the edit changes it.
    #[must_use]
    pub fn is_changed(&self) -> bool {
        self.made || self.was != Some(self.stands)
    }
}

impl Address {
    /// What it is now.
    #[must_use]
    pub const fn now(&self) -> Stands {
        if self.main {
            Stands::Main
        } else if self.listed {
            Stands::Listed
        } else {
            Stands::Unlisted
        }
    }
}

/// Whether `text` is an address of `server`.
fn is_of(text: &str, server: &str) -> bool {
    text.split_once(':').is_some_and(|(_, of)| of == server)
}

/// The numbers of addresses for the core, one for each text. A room can name
/// thousands.
#[derive(Default)]
struct Numbers {
    texts: Vec<String>,
    of: HashMap<String, u64>,
}

impl Numbers {
    fn of(&mut self, text: &str) -> u64 {
        if let Some(number) = self.of.get(text) {
            return *number;
        }
        let number = self.texts.len() as u64;
        self.texts.push(text.to_owned());
        self.of.insert(text.to_owned(), number);
        number
    }

    fn text(&self, number: u64) -> Option<&String> {
        self.texts.get(usize::try_from(number).ok()?)
    }

    fn texts(&self, numbers: &[u64]) -> Vec<String> {
        let texts = numbers.iter().filter_map(|number| self.text(*number));
        texts.cloned().collect()
    }
}

/// What the core's [`step`](addresses::step) says, in addresses.
enum Next {
    Ask(Vec<String>),
    Do(Plan),
}

struct Plan {
    create: Vec<String>,
    event: Option<(Option<String>, Vec<String>)>,
    free: Vec<String>,
}

impl Addresses {
    /// The facts for the core, with the numbers they go by.
    fn facts(&self, edit: &AddressesEdit) -> (Numbers, Vec<Held>, Vec<Wanted>) {
        let mut numbers = Numbers::default();
        let held = self.all.iter().map(|address| Held {
            address: numbers.of(&address.text),
            here: address.here,
            main: address.main,
            listed: address.listed,
        });
        let held = held.collect();
        let wanted = edit.0.iter().map(|(text, stands)| Wanted {
            address: numbers.of(text),
            own: is_of(text, &self.server),
            stands: *stands,
        });
        let wanted = wanted.collect();
        (numbers, held, wanted)
    }

    fn next(&self, edit: &AddressesEdit, agreed: &[String]) -> Next {
        let (mut numbers, held, wanted) = self.facts(edit);
        let agreed: Vec<u64> = agreed.iter().map(|text| numbers.of(text)).collect();
        match addresses::step(&held, &wanted, &agreed) {
            Step::Ask(free) => Next::Ask(numbers.texts(&free)),
            Step::Do(plan) => Next::Do(Plan {
                create: numbers.texts(&plan.create),
                event: plan.event.map(|event| {
                    let main = event.main.and_then(|main| numbers.text(main).cloned());
                    (main, numbers.texts(&event.others))
                }),
                free: numbers.texts(&plan.free),
            }),
        }
    }

    /// Every address the room has or is to get with `edit`, and what each is
    /// then. What the room has comes first, in its order.
    #[must_use]
    pub fn edited(&self, edit: &AddressesEdit) -> Vec<Edited> {
        // To draw what is wanted nothing has to be agreed to.
        let all: Vec<String> = edit.0.iter().map(|(text, _)| text.clone()).collect();
        let now = || {
            let main = self.all.iter().find(|address| address.main);
            let listed = self.all.iter().filter(|address| address.listed);
            let listed = listed.map(|address| address.text.clone()).collect();
            (main.map(|address| address.text.clone()), listed)
        };
        let (create, event) = match self.next(edit, &all) {
            Next::Do(plan) => (plan.create, plan.event),
            Next::Ask(_) => (Vec::new(), None),
        };
        let (main, others): (_, Vec<String>) = event.unwrap_or_else(now);
        let others: HashSet<String> = others.into_iter().collect();
        let held = self.all.iter().map(|address| {
            let leads = address.own.then_some(address.here);
            (&address.text, Some(address.now()), leads)
        });
        let new = edit.0.iter().filter(|(text, _)| !self.has(text));
        let new = new.map(|(text, _)| (text, None, is_of(text, &self.server).then_some(false)));
        held.chain(new)
            .map(|(text, was, leads)| {
                let made = create.contains(text);
                let can_be_unlisted = leads == Some(true) || was.is_none() && leads.is_some();
                let stands = if main.as_ref() == Some(text) {
                    Stands::Main
                } else if others.contains(text) {
                    Stands::Listed
                } else if edit.of(text) == Some(Stands::Gone) || !can_be_unlisted {
                    Stands::Gone
                } else {
                    Stands::Unlisted
                };
                Edited {
                    text: text.clone(),
                    stands,
                    was,
                    leads,
                    made,
                    can_be_unlisted,
                }
            })
            // To want nothing of an address the room does not have is no change.
            .filter(|one| one.was.is_some() || one.stands != Stands::Gone)
            .collect()
    }

    fn has(&self, text: &str) -> bool {
        self.all.iter().any(|address| address.text == text)
    }

    /// The address that `typed` names: a whole one, or a name on the
    /// account's homeserver.
    ///
    /// # Errors
    ///
    /// Why it is none that could be added.
    pub fn typed(&self, typed: &str, edit: &AddressesEdit) -> Result<String, AddressFault> {
        let typed = typed.trim();
        let name = typed.strip_prefix('#').unwrap_or(typed);
        if name.is_empty() || name.starts_with(':') {
            return Err(AddressFault::Empty);
        }
        let text = if name.contains(':') {
            format!("#{name}")
        } else {
            format!("#{name}:{}", self.server)
        };
        let odd = |c: char| c.is_whitespace() || c.is_control() || c == '#';
        if name.contains(odd) || RoomAliasId::parse(&text).is_err() {
            return Err(AddressFault::Form);
        }
        let wanted = edit.of(&text);
        if wanted.is_some_and(|stands| stands != Stands::Gone)
            || wanted.is_none() && self.has(&text)
        {
            return Err(AddressFault::There);
        }
        Ok(text)
    }

    /// What an address that the user adds is to be, as the core says.
    #[must_use]
    pub fn when_added(&self, edit: &AddressesEdit) -> Stands {
        let (_, held, wanted) = self.facts(edit);
        addresses::stands_when_added(&held, &wanted)
    }
}

/// The addresses of `room`, with the content of its event.
pub(super) async fn read(
    client: &Client,
    room: &Room,
    stop: &mut Stop,
) -> Result<(Addresses, Map<String, Value>), Failure> {
    let kind = StateEventType::RoomCanonicalAlias;
    let content = state(client, room, kind, "", stop).await?;
    let content = content.unwrap_or_default();
    let request = aliases::v3::Request::new(room.room_id().to_owned());
    let here = patiently(stop, || {
        let request = client.send(request.clone()).with_request_config(once());
        async move { request.await.map_err(Into::into) }
    });
    let here = here.await.map_err(unread)?.aliases;
    let server = room.own_user_id().server_name().to_string();
    // What is no address names nothing, and stays where the event has it only
    // until the event is written again.
    let text = |value: &Value| {
        let text = value.as_str()?;
        RoomAliasId::parse(text).ok().map(|_| text.to_owned())
    };
    let main = content.get("alias").and_then(text);
    let listed = content.get("alt_aliases").and_then(Value::as_array);
    let listed: Vec<String> = listed.into_iter().flatten().filter_map(text).collect();
    let here: Vec<String> = here.iter().map(ToString::to_string).collect();
    let mut all: Vec<Address> = Vec::new();
    let first = main.iter().filter(|main| !listed.contains(main));
    for text in first.chain(&listed).chain(&here) {
        if all.iter().any(|address| address.text == *text) {
            continue;
        }
        all.push(Address {
            own: is_of(text, &server),
            here: here.contains(text),
            main: main.as_ref() == Some(text),
            listed: listed.contains(text),
            text: text.clone(),
        });
    }
    Ok((Addresses { server, all }, content))
}

/// Why the homeserver did not take a change of the addresses.
#[derive(Clone, PartialEq, Eq)]
pub enum AddressRefusal {
    /// This address leads to another room, or is kept for something else.
    Taken(String),
    /// This address of another homeserver leads to another room or to none.
    Elsewhere(String),
    /// The room's event was refused: an address in it does not lead here.
    Event,
    /// A part is done, and the rest is not, for this reason.
    Partly(Failure),
}

impl AddressRefusal {
    /// The refusal as a written-out word, for the log outline.
    pub(super) const fn name(&self) -> &'static str {
        match self {
            Self::Taken(_) => "address_taken",
            Self::Elsewhere(_) => "address_elsewhere",
            Self::Event => "address_event",
            Self::Partly(_) => "address_partly",
        }
    }
}

/// Why a change of the addresses was not made, or not all of it.
pub(super) enum Unmade {
    /// The user is asked first, whether these are to be freed.
    Asks(Vec<String>),
    Refused(AddressRefusal),
    Failed(Failure),
}

impl From<Failure> for Unmade {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

fn parsed(text: &str) -> Result<OwnedRoomAliasId, Unmade> {
    RoomAliasId::parse(text).map_err(|_odd| Failure::Refused.into())
}

/// Whether the address `text` leads to `room`; `None` if it leads nowhere.
async fn leads(
    client: &Client,
    room: &Room,
    text: &str,
    stop: &mut Stop,
) -> Result<Option<bool>, Unmade> {
    let request = get_alias::v3::Request::new(parsed(text)?);
    let answer = patiently(stop, || {
        let request = client.send(request.clone()).with_request_config(once());
        async move {
            match request.await {
                Ok(answer) => Ok(Some(answer.room_id)),
                Err(error) if is(error.client_api_error_kind(), &ErrorKind::NotFound) => Ok(None),
                Err(error) => Err(error.into()),
            }
        }
    });
    let answer = answer.await.map_err(unread)?;
    Ok(answer.map(|leads| leads == room.room_id()))
}

fn is(kind: Option<&ErrorKind>, which: &ErrorKind) -> bool {
    kind.is_some_and(|kind| kind.errcode() == which.errcode())
}

/// How often the room's event is written in one try. It is written again only
/// where somebody else changed it back before the rest was done.
const WRITES: u32 = 3;

/// Changes the addresses of `room` as `edit` says, or with `dry` only looks
/// whether that could be done. `agreed` are the addresses that the user has
/// agreed to free.
///
/// What is held is read again, and the rest judged by it, before the event is
/// written after addresses were made, and before each address is freed: what
/// somebody else did meanwhile stays, and no address is freed that the room
/// names. After a pause nothing more is sent either until both were read
/// ([`Tries::act`]).
pub(super) async fn change(
    client: &Client,
    room: &Room,
    edit: &AddressesEdit,
    agreed: &[String],
    dry: bool,
    tries: &mut Tries,
) -> Result<Sent<()>, Unmade> {
    // What was done in this try, which the directory may not say yet.
    let (mut made, mut freed) = (Vec::new(), Vec::new());
    let mut writes = 0;
    loop {
        let (held, content) = read(client, room, &mut tries.stop).await?;
        if made.is_empty() && freed.is_empty() && writes == 0 {
            others_lead_here(client, room, (&held, edit), tries).await?;
        }
        let plan = match held.next(edit, agreed) {
            Next::Do(plan) => plan,
            Next::Ask(free) => {
                // Who is asked can also have the rest.
                if dry && let Next::Do(plan) = held.next(edit, &free) {
                    none_taken(client, room, &plan.create, tries).await?;
                }
                return Err(Unmade::Asks(free));
            }
        };
        if dry {
            none_taken(client, room, &plan.create, tries).await?;
            return Ok(Sent::Got(()));
        }
        let create = plan.create.iter().filter(|text| !made.contains(*text));
        let create: Vec<String> = create.cloned().collect();
        let free = plan.free.iter().filter(|text| !freed.contains(*text));
        let free: Vec<String> = free.cloned().collect();
        if !create.is_empty() {
            for text in create {
                if matches!(make(client, room, &text, tries).await?, Sent::Paused) {
                    return Ok(Sent::Paused);
                }
                made.push(text);
            }
            if plan.event.is_none() && free.is_empty() {
                return Ok(Sent::Got(()));
            }
        } else if let Some(event) = plan.event {
            if writes == WRITES {
                return Err(Failure::Unclear.into());
            }
            if matches!(name(room, content, event, tries).await?, Sent::Paused) {
                return Ok(Sent::Paused);
            }
            writes += 1;
            if free.is_empty() {
                return Ok(Sent::Got(()));
            }
        } else if let Some((text, rest)) = free.split_first() {
            if matches!(free_one(client, text, tries).await?, Sent::Paused) {
                return Ok(Sent::Paused);
            }
            if rest.is_empty() {
                return Ok(Sent::Got(()));
            }
            freed.push(text.clone());
        } else {
            return Ok(Sent::Got(()));
        }
    }
}

/// Whether the addresses of other homeservers that are new to the room lead
/// to it: only who is on them can make them do so.
async fn others_lead_here(
    client: &Client,
    room: &Room,
    (held, edit): (&Addresses, &AddressesEdit),
    tries: &mut Tries,
) -> Result<(), Unmade> {
    for (text, stands) in &edit.0 {
        let shown = matches!(stands, Stands::Main | Stands::Listed);
        if shown
            && !is_of(text, &held.server)
            && !held.has(text)
            && leads(client, room, text, &mut tries.stop).await? != Some(true)
        {
            return Err(Unmade::Refused(AddressRefusal::Elsewhere(text.clone())));
        }
    }
    Ok(())
}

/// Looks whether one of `create` leads to another room, before anything is
/// done, so that none of them is made for nothing.
async fn none_taken(
    client: &Client,
    room: &Room,
    create: &[String],
    tries: &mut Tries,
) -> Result<(), Unmade> {
    for text in create {
        if leads(client, room, text, &mut tries.stop).await? == Some(false) {
            return Err(Unmade::Refused(AddressRefusal::Taken(text.clone())));
        }
    }
    Ok(())
}

/// Makes the address `text` lead to `room`.
async fn make(
    client: &Client,
    room: &Room,
    text: &str,
    tries: &mut Tries,
) -> Result<Sent<()>, Unmade> {
    let request = create_alias::v3::Request::new(parsed(text)?, room.room_id().to_owned());
    let mut taken = false;
    let request = client.send(request).with_request_config(once());
    let sent = tries.act(async {
        let Err(error) = request.await else {
            return Ok(());
        };
        let error = matrix_sdk::Error::from(error);
        let conflict = error
            .as_client_api_error()
            .is_some_and(|error| error.status_code.as_u16() == 409);
        taken = conflict || is(error.client_api_error_kind(), &ErrorKind::Exclusive);
        Err(error)
    });
    let sent = sent.await;
    // It may have been made by a request whose answer was lost.
    if taken && leads(client, room, text, &mut tries.stop).await? != Some(true) {
        return Err(Unmade::Refused(AddressRefusal::Taken(text.to_owned())));
    }
    if !taken && matches!(sent?, Sent::Paused) {
        return Ok(Sent::Paused);
    }
    tries.done();
    Ok(Sent::Got(()))
}

/// Writes the room's event with these addresses, on top of its `content`.
async fn name(
    room: &Room,
    mut content: Map<String, Value>,
    (main, others): (Option<String>, Vec<String>),
    tries: &mut Tries,
) -> Result<Sent<()>, Unmade> {
    match main {
        Some(main) => content.insert("alias".to_owned(), main.into()),
        None => content.remove("alias"),
    };
    if others.is_empty() {
        content.remove("alt_aliases");
    } else {
        content.insert("alt_aliases".to_owned(), others.into());
    }
    let kind = StateEventType::RoomCanonicalAlias;
    match write_state(room, kind, &content, None, tries).await {
        Ok(Sent::Got(())) => {
            tries.done();
            Ok(Sent::Got(()))
        }
        Ok(Sent::Paused) => Ok(Sent::Paused),
        Err(Failure::Refused) => Err(Unmade::Refused(AddressRefusal::Event)),
        Err(failure) => Err(failure.into()),
    }
}

/// Frees the address `text`, which the user agreed to.
async fn free_one(client: &Client, text: &str, tries: &mut Tries) -> Result<Sent<()>, Unmade> {
    let request = client.send(delete_alias::v3::Request::new(parsed(text)?));
    let request = request.with_request_config(once());
    let sent = tries.act(async {
        match request.await {
            Ok(_) => Ok(()),
            // Somebody else did it meanwhile.
            Err(error) if is(error.client_api_error_kind(), &ErrorKind::NotFound) => Ok(()),
            Err(error) => Err(error.into()),
        }
    });
    if matches!(sent.await?, Sent::Paused) {
        return Ok(Sent::Paused);
    }
    tries.done();
    Ok(Sent::Got(()))
}

#[cfg(test)]
mod tests {
    use super::{Address, AddressFault, Addresses, AddressesEdit, Stands};

    fn address(text: &str, here: bool, main: bool, listed: bool) -> Address {
        Address {
            text: text.to_owned(),
            own: text.ends_with(":a.example"),
            here,
            main,
            listed,
        }
    }

    fn held() -> Addresses {
        Addresses {
            server: "a.example".to_owned(),
            all: vec![
                address("#tea:a.example", true, true, false),
                address("#tea:b.example", false, false, true),
                address("#old:a.example", true, false, false),
            ],
        }
    }

    fn stands(edit: &AddressesEdit) -> Vec<(String, Stands)> {
        let edited = held().edited(edit).into_iter();
        edited.map(|one| (one.text, one.stands)).collect()
    }

    /// What is drawn is what would be done: a new main address leaves the
    /// old one listed, and one of another server that is in no list is gone.
    #[test]
    fn an_edit_is_drawn_as_it_would_be_done() {
        let mut edit = AddressesEdit::default();
        edit.want("#old:a.example", Stands::Main);
        edit.want("#tea:b.example", Stands::Unlisted);
        edit.want("#new:a.example", Stands::Listed);
        let all = [
            ("#tea:a.example", Stands::Listed),
            ("#tea:b.example", Stands::Gone),
            ("#old:a.example", Stands::Main),
            ("#new:a.example", Stands::Listed),
        ];
        let all = all.map(|(text, stands)| (text.to_owned(), stands));
        assert_eq!(stands(&edit), all);
        edit.want("#tea:a.example", Stands::Gone);
        assert_eq!(stands(&edit)[0].1, Stands::Gone);
        edit.settle(&held());
        assert_eq!(edit.len(), 4);
    }

    /// Going back to what there is leaves no change, also where the main
    /// address was changed twice; another one's change goes with the new main
    /// address that made it.
    #[test]
    fn what_changes_nothing_is_dropped() {
        let mut edit = AddressesEdit::default();
        edit.want("#tea:a.example", Stands::Main);
        edit.want("#gone:a.example", Stands::Gone);
        edit.settle(&held());
        assert!(edit.is_empty());
        edit.want("#old:a.example", Stands::Main);
        edit.settle(&held());
        assert_eq!(edit.len(), 1);
        edit.want("#tea:a.example", Stands::Main);
        edit.settle(&held());
        assert_eq!(stands(&edit)[0].1, Stands::Main);
        assert_ne!(stands(&edit)[2].1, Stands::Main);
        edit = AddressesEdit::default();
        edit.want("#old:a.example", Stands::Main);
        edit.revert("#tea:a.example");
        assert!(edit.is_empty());
    }

    /// The room names an address of the account's homeserver that does not
    /// lead to it: it says so, and listing it again makes it.
    #[test]
    fn an_address_that_leads_nowhere_can_be_made() {
        let mut held = held();
        held.all
            .push(address("#lost:a.example", false, false, true));
        let mut edit = AddressesEdit::default();
        let lost = held.edited(&edit).pop().expect("four addresses");
        assert_eq!((lost.leads, lost.is_changed()), (Some(false), false));
        assert!(!lost.can_be_unlisted);
        edit.want("#lost:a.example", Stands::Listed);
        edit.settle(&held);
        assert_eq!(edit.len(), 1);
        let lost = held.edited(&edit).pop().expect("four addresses");
        assert!(lost.made && lost.is_changed());
    }

    #[test]
    fn a_name_is_an_address_of_the_own_server() {
        let (held, mut edit) = (held(), AddressesEdit::default());
        let typed = |text: &str, edit: &AddressesEdit| held.typed(text, edit);
        assert_eq!(
            typed(" green-tea ", &edit),
            Ok("#green-tea:a.example".into())
        );
        assert_eq!(typed("#green", &edit), Ok("#green:a.example".into()));
        assert_eq!(typed("x:b.example", &edit), Ok("#x:b.example".into()));
        for (text, fault) in [
            ("", AddressFault::Empty),
            ("#", AddressFault::Empty),
            (":a.example", AddressFault::Empty),
            ("green tea", AddressFault::Form),
            ("a#b", AddressFault::Form),
            ("x:not a server", AddressFault::Form),
            ("tea", AddressFault::There),
        ] {
            assert_eq!(typed(text, &edit), Err(fault), "{text}");
        }
        edit.want("#tea:a.example", Stands::Gone);
        assert_eq!(typed("tea", &edit), Ok("#tea:a.example".into()));
        assert_eq!(held.when_added(&edit), Stands::Main);
        edit.want("#new:a.example", Stands::Listed);
        assert_eq!(typed("new", &edit), Err(AddressFault::There));
    }

    /// Addresses name homeservers and may name people.
    #[test]
    fn no_address_is_in_a_debug_text() {
        let mut edit = AddressesEdit::default();
        edit.want("#tea:a.example", Stands::Gone);
        let text = format!("{:?} {edit:?}", held());
        assert!(!text.contains("tea") && !text.contains("example"), "{text}");
    }
}
