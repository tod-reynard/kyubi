// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a person view takes from the other accounts of its profile
//! ([D442, D443](../../../../docs/architecture.md#decision-records);
//! [verification.md §111](../../../../docs/verification.md#111-person-panel),
//! PV-18 to PV-29): the rooms and spaces any of them shares with the person,
//! each once with a badge for each account in it, and the names of the
//! person's devices.
//!
//! The workspace holds the accounts of one profile and no other's (D240), so
//! no account of another profile can be looked through here. Each account that
//! is looked through reads its own store (`PersonCommand::Look`), and asks its
//! homeserver only for something the user did: such an act makes one turn for
//! each of them in the workspace's queue (`page_turns.rs`, D332), and when a
//! turn comes the core says what the account asks
//! (`kyubi_core::person::look_asks`, in its actor). A turn that a later act, a
//! closed view or an account that left has overtaken asks nothing.
//!
//! The devices' names are asked for once it is known which devices there are:
//! for the button that asks for the devices, that is when the panel's account
//! was answered.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement, Styled as _, Window, div,
};
use kyubi_core::account_state::AccountState;
use kyubi_core::person::{self, Cause, In, Local, OthersAsk, Through};
use kyubi_matrix::account::person::{
    Asked, DeviceOf, PersonCommand, PersonDetails, PersonRef, RoleThere, Seen, SeenRoom, Turn,
};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::spaces::SpaceRef;
use kyubi_settings::groups::{OthersAskAboutPeople, People};
use kyubi_settings::store::Context as SettingsContext;

use super::Workspace;
use super::acting::role_words;
use super::key_tip::Words;
use super::people::plain_name;
use super::person::{Followed, Whom, one_line};
use super::switcher::{Destination, How};
use super::timeline_list::Ask;
use crate::a11y::Pressable as _;
use crate::accounts::{Reader, Text};
use crate::settings::SettingsGlobal;
use crate::theme::{MARK, RADIUS_CONTROL, scaled, spaced};

/// The side of an account's badge, in design pixels.
const BADGE: f32 = 18.;
/// How many badges stand in a line; the others are counted.
pub(super) const BADGES: usize = 5;
/// What a room is called that has no name.
const UNNAMED_ROOM: &str = "A room without a name";
/// What is said where only the view's own account was asked.
const STRANGER: &str = "This account knew of no room it shares with them when you opened this, so \
                        your other accounts were not asked. Refresh asks them too";
/// What is said where the profile's setting has the others ask only on a
/// refresh (D1204).
const UNASKED: &str = "For your other accounts, this lists the rooms this computer knows of. \
                       Refresh asks their homeservers too";
/// The same where the setting has them never ask.
const NEVER_ASKED: &str =
    "For your other accounts, this lists the rooms this computer knows of. They ask nothing";

/// A room or a space the person shares with accounts of the profile.
pub(super) struct Shared {
    /// The window's number for it, the same through every account.
    pub number: u64,
    /// The account it opens as, unless the user picks another.
    pub opens: usize,
    /// The accounts in it, rising, each with what it sees of the room.
    pub ways: Vec<(usize, SeenRoom)>,
}

impl Shared {
    /// The accounts in it.
    pub(super) fn accounts(&self) -> Vec<usize> {
        self.ways.iter().map(|(account, _)| *account).collect()
    }

    /// The account it opens as when the user chose `chosen` (PV-29).
    pub(super) fn opens_as(&self, chosen: Option<usize>) -> usize {
        person::opens_as(&self.accounts(), self.opens, chosen)
    }

    /// What `account` sees of it.
    pub(super) fn seen_by(&self, account: usize) -> Option<&SeenRoom> {
        let way = self.ways.iter().find(|(of, _)| *of == account);
        way.map(|(_, seen)| seen)
    }

    /// Its name, as the account sees it that it opens as.
    pub(super) fn name(&self) -> String {
        match self.seen_by(self.opens) {
            Some(seen) if !seen.name.is_empty() => plain_name(&seen.name),
            _ => UNNAMED_ROOM.to_owned(),
        }
    }

    /// The person's role in it: one state of the room, which the first account
    /// that has it says.
    pub(super) fn role(&self) -> Option<RoleThere> {
        let said = self.seen_by(self.opens).and_then(|seen| seen.role);
        said.or_else(|| self.ways.iter().find_map(|(_, seen)| seen.role))
    }

    /// The name the person has in it, where that is another than `name`.
    pub(super) fn nick(&self, name: Option<&str>) -> Option<String> {
        let said = self.seen_by(self.opens).and_then(|seen| seen.nick.as_ref());
        said.or_else(|| self.ways.iter().find_map(|(_, seen)| seen.nick.as_ref()))
            .map(one_line)
            .filter(|nick| Some(nick.as_str()) != name)
    }
}

/// The rooms and spaces a person shares with the profile's accounts, each by
/// name.
#[derive(Default)]
pub(super) struct SharedWith {
    /// The rooms.
    pub rooms: Vec<Shared>,
    /// The spaces.
    pub spaces: Vec<Shared>,
    /// The account the devices' names came through.
    names: Option<usize>,
    /// Which accounts are in which rooms, as the core is told of it.
    pub entries: Vec<In>,
}

/// One act of the user, for which other accounts take turns.
#[derive(Default)]
pub(super) struct Act {
    /// The accounts whose turn has not come.
    waiting: RefCell<BTreeSet<usize>>,
    /// Those that could take none.
    failed: RefCell<BTreeSet<usize>>,
}

impl Act {
    /// `account`'s turn has come, or it takes none.
    pub(super) fn ends(&self, account: usize, failed: bool) {
        self.waiting.borrow_mut().remove(&account);
        if failed {
            self.failed.borrow_mut().insert(account);
        }
    }
}

/// The latest acts for one followed person. A later one takes the place of an
/// earlier one, whose turns then ask nothing.
#[derive(Default)]
struct Acts {
    /// Opening or refreshing.
    asked: Option<Rc<Act>>,
    /// The names of the devices, once those were answered.
    keys: Option<Rc<Act>>,
    /// Whether the user asked for the devices and the panel's account has not
    /// been answered.
    awaits_keys: bool,
    /// Whether the user opened the view of somebody the panel's account has
    /// not met, so that the others were not asked (PV-39). It stands until
    /// the user refreshes, whatever room the account learns of meanwhile.
    unmet: bool,
}

/// What the person views take from other accounts.
#[derive(Default)]
pub(super) struct ThroughUi {
    /// What each account looked through knows of a person, once it said.
    looks: HashMap<(usize, PersonRef), Option<Box<Seen>>>,
    /// What came of it for each followed person.
    shared: HashMap<Whom, SharedWith>,
    acts: HashMap<Whom, Acts>,
    /// What `shared` was put together with, for each account of the window.
    standing: Vec<Standing>,
    /// The window's numbers for rooms.
    numbers: HashMap<SpaceRef, u64>,
}

/// What of an account changes whom a view looks through: it left, it is
/// syncing, and its user is known.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Standing {
    gone: bool,
    online: bool,
    known: bool,
}

impl ThroughUi {
    /// Forgets account `index`, which left the window, with all it gave.
    fn forget_account(&mut self, index: usize) {
        self.looks.retain(|(account, _), _| *account != index);
        self.shared.retain(|whom, _| whom.0 != index);
        self.acts.retain(|whom, _| whom.0 != index);
    }

    /// Whether anything of anybody is held.
    #[cfg(test)]
    pub(super) fn holds_anything(&self) -> bool {
        !(self.looks.is_empty() && self.shared.is_empty() && self.acts.is_empty())
    }

    fn number(&mut self, room: &SpaceRef) -> u64 {
        if let Some(number) = self.numbers.get(room) {
            return *number;
        }
        let number = u64::try_from(self.numbers.len()).unwrap_or(u64::MAX) + 1;
        self.numbers.insert(room.clone(), number);
        number
    }

    /// What `account` knows of a person, once it said.
    pub(super) fn seen(&self, account: usize, who: &PersonRef) -> Option<&Seen> {
        self.looks.get(&(account, who.clone()))?.as_deref()
    }
}

/// Whether the view's own account has met the person: it is them, or it knows
/// of a room they share.
fn met(details: &PersonDetails) -> bool {
    details.own || details.rooms.iter().any(|room| room.person)
}

/// Whether a device the account lists has no name there.
fn unnamed(details: &PersonDetails) -> bool {
    details.devices.iter().any(|device| device.name.is_none())
}

impl Workspace {
    /// The accounts of the profile, as the core is told of them.
    pub(super) fn locals(&self, who: &PersonRef) -> Vec<Local> {
        self.accounts
            .iter()
            .enumerate()
            .map(|(at, model)| {
                let user = model.drawn_id();
                let seen = self.through.seen(at, who);
                Local {
                    gone: model.removed,
                    online: model.state == AccountState::Syncing,
                    // The actor knows its own user where the window does not
                    // yet.
                    itself: user.is_some_and(|user| who.is(user)) || seen.is_some_and(|s| s.own),
                    same_server: user.is_some_and(|user| who.same_server(user)),
                    follows: seen.is_some_and(|s| s.follows),
                }
            })
            .collect()
    }

    /// Which accounts `whom`'s view looks through now.
    fn looked_through(&self, whom: Whom, details: &PersonDetails) -> Through {
        person::looked_through(whom.0, unnamed(details), &self.locals(&details.who))
    }

    /// Has every account that a followed person is looked at through read its
    /// store, and those that need not any more stop.
    pub(super) fn reconcile_looks(&mut self) {
        let mut wanted: Vec<(usize, PersonRef)> = Vec::new();
        for (whom, held) in &self.person.people {
            let Followed::Read(details) = held else {
                continue;
            };
            let locals = self.locals(&details.who);
            // Whoever could give a name is looked through before one is
            // missing, so that it is known who follows the person.
            let through = person::looked_through(whom.0, true, &locals);
            for account in through.rooms.into_iter().chain(through.names) {
                let look = (account, details.who.clone());
                if !wanted.contains(&look) {
                    wanted.push(look);
                }
            }
        }
        let gone: Vec<(usize, PersonRef)> = self
            .through
            .looks
            .keys()
            .filter(|look| !wanted.contains(look))
            .cloned()
            .collect();
        let mut changed = !gone.is_empty();
        for (account, who) in gone {
            self.through.looks.remove(&(account, who.clone()));
            // A stopped actor looks at nobody any more.
            let _stopped = self.tell_person(account, PersonCommand::EndLook { who });
        }
        for look in wanted {
            if !self.through.looks.contains_key(&look) {
                let (account, who) = look.clone();
                // A stopped actor answers nothing: its store is not listed.
                let _stopped = self.tell_person(account, PersonCommand::Look { who });
                self.through.looks.insert(look, None);
                changed = true;
            }
        }
        let people = &self.person.people;
        self.through
            .acts
            .retain(|whom, _| people.contains_key(whom));
        self.through
            .shared
            .retain(|whom, _| people.contains_key(whom));
        if people.is_empty() {
            self.through.numbers.clear();
            self.through.standing.clear();
            return;
        }
        let standing: Vec<Standing> = self
            .accounts
            .iter()
            .map(|model| Standing {
                gone: model.removed,
                online: model.state == AccountState::Syncing,
                known: model.drawn_id().is_some(),
            })
            .collect();
        if standing != self.through.standing {
            self.through.standing = standing;
            changed = true;
        }
        if changed {
            self.share_all();
        }
    }

    /// Takes what `account` knows of a person another account's view shows.
    pub(super) fn person_looked(&mut self, account: usize, who: PersonRef, seen: Box<Seen>) {
        if let Some(held) = self.through.looks.get_mut(&(account, who)) {
            *held = Some(seen);
            self.share_all();
        }
    }

    /// Forgets account `index`, which left the window, with all it gave, and
    /// puts the rest together again.
    pub(super) fn forget_looks_of(&mut self, index: usize) {
        self.through.forget_account(index);
        self.share_all();
    }

    /// The user asked for `whom`'s devices.
    pub(super) fn await_keys(&mut self, whom: Whom) {
        self.through.acts.entry(whom).or_default().awaits_keys = true;
    }

    /// The account's request for `whom`'s devices ended as `asked`: whether
    /// their names are to be asked for, once for each time the user asked.
    pub(super) fn keys_answered(&mut self, whom: Whom, asked: Option<Asked>) -> bool {
        if asked == Some(Asked::Running) {
            return false;
        }
        let acts = self.through.acts.get_mut(&whom);
        let awaited = acts.is_some_and(|acts| std::mem::take(&mut acts.awaits_keys));
        awaited && asked == Some(Asked::Answered)
    }

    /// Whether the user opened `whom`'s view before their own account had met
    /// them (PV-39).
    fn opened_unmet(&self, whom: Whom) -> bool {
        self.through.acts.get(&whom).is_some_and(|acts| acts.unmet)
    }

    /// What the view of `whom` says of the rooms shared with them: that the
    /// other accounts were not asked, or [`Self::shared_note`]. How asking
    /// through the view's own account went comes first.
    pub(super) fn rooms_note(
        &self,
        whom: Whom,
        details: &PersonDetails,
        cx: &App,
    ) -> Option<String> {
        let asking = matches!(details.mutual_asked, Asked::Running | Asked::Failed);
        let others = !self.looked_through(whom, details).rooms.is_empty();
        let acts = self.through.acts.get(&whom);
        let asked = acts.is_some_and(|acts| acts.asked.is_some());
        if asking || asked || !others {
            return self.shared_note(whom, details);
        }
        // By the setting as it is now, which says what "Refresh" would do.
        match self.others_ask(cx) {
            OthersAsk::Never => Some(NEVER_ASKED.to_owned()),
            OthersAsk::OnRefresh => Some(UNASKED.to_owned()),
            OthersAsk::Always if self.opened_unmet(whom) => Some(STRANGER.to_owned()),
            OthersAsk::Always => self.shared_note(whom, details),
        }
    }

    /// Puts together again what the accounts share with every followed person.
    fn share_all(&mut self) {
        let people: Vec<Whom> = self.person.people.keys().copied().collect();
        for whom in people {
            self.share(whom);
        }
    }

    /// Puts together again what the accounts share with `whom`.
    pub(super) fn share(&mut self, whom: Whom) {
        let Some(Followed::Read(details)) = self.person.people.get(&whom) else {
            self.through.shared.remove(&whom);
            return;
        };
        let locals = self.locals(&details.who);
        let through = person::looked_through(whom.0, unnamed(details), &locals);
        let mut lists = vec![(whom.0, Arc::clone(&details.rooms))];
        for account in &through.rooms {
            if let Some(seen) = self.through.seen(*account, &details.who) {
                lists.push((*account, Arc::clone(&seen.rooms)));
            }
        }
        // Names that came stay when their account goes offline.
        let gives = |account: &usize| {
            let seen = self.through.seen(*account, &details.who);
            seen.is_some_and(|seen| !seen.names.called.is_empty())
                && locals.get(*account).is_some_and(|local| !local.gone)
        };
        let before = self.through.shared.get(&whom).and_then(|with| with.names);
        let names = through.names.filter(gives).or(before.filter(gives));

        let mut entries = Vec::new();
        let mut rooms: HashMap<(u64, usize), &SeenRoom> = HashMap::new();
        for (account, list) in &lists {
            for seen in list.iter() {
                let number = self.through.number(&seen.handle);
                entries.push(In {
                    room: number,
                    account: *account,
                    person: seen.person,
                });
                rooms.insert((number, *account), seen);
            }
        }
        let mut with = SharedWith {
            names,
            ..SharedWith::default()
        };
        for shared in person::shared_rooms(whom.0, &locals, &entries) {
            let ways: Vec<(usize, SeenRoom)> = shared
                .accounts
                .iter()
                .filter_map(|account| {
                    let seen = rooms.get(&(shared.room, *account))?;
                    Some((*account, (*seen).clone()))
                })
                .collect();
            let space = ways.iter().any(|(_, seen)| seen.space);
            let list = if space {
                &mut with.spaces
            } else {
                &mut with.rooms
            };
            list.push(Shared {
                number: shared.room,
                opens: shared.opens,
                ways,
            });
        }
        for list in [&mut with.rooms, &mut with.spaces] {
            list.sort_by_cached_key(|shared| (shared.name().to_lowercase(), shared.number));
        }
        with.entries = entries;
        self.through.shared.insert(whom, with);
        self.data_revision += 1;
    }

    /// What `whom` shares with the profile's accounts, once their own account
    /// said who they are.
    pub(super) fn shared_with(&self, whom: Whom) -> Option<&SharedWith> {
        self.through.shared.get(&whom)
    }

    /// When the profile's other accounts ask about a person, as its setting
    /// says now (D1204).
    fn others_ask(&self, cx: &App) -> OthersAsk {
        let profile = self.window_profile();
        let set = cx.try_global::<SettingsGlobal>().map(|settings| {
            let stack = settings.0.stack(&SettingsContext::Window { profile });
            stack.and_then(|stack| stack.group::<People>())
        });
        let set = match set {
            None => OthersAskAboutPeople::default(),
            Some(Ok(people)) => people.other_accounts,
            // What can't be read may have been "never".
            Some(Err(_)) => OthersAskAboutPeople::Never,
        };
        match set {
            OthersAskAboutPeople::Never => OthersAsk::Never,
            OthersAskAboutPeople::OnRefresh => OthersAsk::OnRefresh,
            OthersAskAboutPeople::Always => OthersAsk::Always,
        }
    }

    /// The user opened `whom`'s view or refreshed it, or the devices they asked
    /// for have come (`Cause::KeysAsked`): each account looked through now
    /// takes one turn, or for the devices the one the names come through, where
    /// the core has them ask (`others_asked`).
    pub(super) fn others_take_turns(
        &mut self,
        whom: Whom,
        cause: Cause,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(Followed::Read(details)) = self.person.people.get(&whom) else {
            return;
        };
        // Whoever wrote the link can bring the person into a room of the
        // reader's after the click, so what the view opened with stands.
        let late = cause == Cause::KeysAsked && self.opened_unmet(whom);
        let met = met(details) && !late;
        let others = self.others_ask(cx);
        if !person::others_asked(cause, met, others) {
            // Turns that an earlier act began go on, as far as the setting
            // lets them: the user asked for those.
            if cause == Cause::Opened && !met {
                self.through.acts.entry(whom).or_default().unmet = true;
            }
            cx.notify();
            return;
        }
        let through = self.looked_through(whom, details);
        let mut turns = match cause {
            Cause::Opened | Cause::Refreshed => through.rooms,
            Cause::KeysAsked => Vec::new(),
            Cause::Restored => return,
        };
        // The person's own account may give names and lists no rooms.
        if let Some(names) = through.names.filter(|names| !turns.contains(names)) {
            turns.push(names);
        }
        let act = Rc::new(Act::default());
        *act.waiting.borrow_mut() = turns.iter().copied().collect();
        let asks = turns
            .into_iter()
            .map(|account| Ask::Person {
                account,
                whom,
                cause,
                act: Rc::downgrade(&act),
            })
            .collect();
        let acts = self.through.acts.entry(whom).or_default();
        if cause == Cause::KeysAsked {
            acts.keys = Some(act);
        } else {
            // The names are due once the devices come, whatever was asked for
            // since.
            *acts = Acts {
                asked: Some(act),
                keys: None,
                awaits_keys: acts.awaits_keys,
                unmet: false,
            };
        }
        self.ask_in_turn(asks, cx);
        // One that can take none has ended its wait already.
        cx.notify();
    }

    /// `account`'s turn to ask about `whom` has come. How the view looks
    /// through it is read now, all of it at once.
    pub(super) fn person_turn(
        &mut self,
        account: usize,
        whom: Whom,
        cause: Cause,
        cx: &mut Context<'_, Self>,
    ) {
        // Whatever comes of it, the view says no more that it is waited for.
        self.data_revision += 1;
        cx.notify();
        // The setting may be another since the user's act. Whether the person
        // was met was judged then.
        if !person::others_asked(cause, true, self.others_ask(cx)) {
            return;
        }
        let Some(Followed::Read(details)) = self.person.people.get(&whom) else {
            return;
        };
        let locals = self.locals(&details.who);
        let through = person::looked_through(whom.0, unnamed(details), &locals);
        let turn = Turn {
            online: locals.get(account).is_some_and(|local| local.online),
            rooms: through.rooms.contains(&account),
            names: through.names == Some(account),
        };
        // It is not looked through any more, as an account that left.
        if !turn.rooms && !turn.names {
            return;
        }
        let who = details.who.clone();
        // A stopped actor asks nothing.
        let _stopped = self.tell_person(account, PersonCommand::LookAsk { who, cause, turn });
    }

    /// Whom account `index` is looked through for.
    pub(super) fn looked_at_through(&self, index: usize) -> Vec<PersonRef> {
        let looks = self.through.looks.keys();
        let through = looks.filter(|(account, _)| *account == index);
        through.map(|(_, who)| who.clone()).collect()
    }

    /// Whether the profile has more than one account, so that it says which
    /// one something is about.
    pub(super) fn several_accounts(&self) -> bool {
        self.live_accounts().len() > 1
    }

    /// Whether the user had anybody asked for the rooms shared with `whom`.
    pub(super) fn shared_asked(&self, whom: Whom, details: &PersonDetails) -> bool {
        let acts = self.through.acts.get(&whom);
        details.mutual_asked != Asked::No || acts.is_some_and(|acts| acts.asked.is_some())
    }

    /// Why there may be more shared rooms than those listed, over all the
    /// accounts looked through, in words: one is asking, one could not ask,
    /// or one has not said what its store has.
    pub(super) fn shared_may_miss(&self, whom: Whom, details: &PersonDetails) -> Option<String> {
        let through = self.looked_through(whom, details);
        let seen: Vec<&Seen> = through
            .rooms
            .iter()
            .filter_map(|account| self.through.seen(*account, &details.who))
            .collect();
        let act = self
            .through
            .acts
            .get(&whom)
            .and_then(|acts| acts.asked.as_ref());
        let says = |asked: Asked| {
            details.mutual_asked == asked || seen.iter().any(|seen| seen.rooms_asked == asked)
        };
        let waits = act.is_some_and(|act| !act.waiting.borrow().is_empty());
        let stuck = act.is_some_and(|act| !act.failed.borrow().is_empty());
        let offline = through
            .rooms
            .iter()
            .filter_map(|account| self.accounts.get(*account))
            .filter(|model| model.state != AccountState::Syncing)
            .count();
        // A paused account does not run, and says nothing of its store.
        let unread = through.rooms.len() - seen.len();
        let of_yours = |count: usize, one: &str, many: &str| {
            if count == 1 {
                format!("One of your accounts {one}")
            } else {
                format!("{count} of your accounts {many}")
            }
        };
        if waits || says(Asked::Running) {
            Some("Asking for rooms this device has not read".to_owned())
        } else if stuck || says(Asked::Failed) {
            Some(if through.rooms.is_empty() {
                "The homeserver did not say which others there are".to_owned()
            } else {
                "Not every homeserver said which others there are".to_owned()
            })
        } else if offline > 0 && act.is_some() {
            let whose = of_yours(offline, "is", "are");
            Some(format!("{whose} offline, so there may be more"))
        } else if unread > 0 {
            let whose = of_yours(unread, "has", "have");
            Some(format!("{whose} not been read, so there may be more"))
        } else {
            None
        }
    }

    /// How far asking for the shared rooms got, or that there is none, in
    /// words; none where there is nothing to say.
    pub(super) fn shared_note(&self, whom: Whom, details: &PersonDetails) -> Option<String> {
        if let Some(why) = self.shared_may_miss(whom, details) {
            return Some(why);
        }
        let none = self
            .shared_with(whom)
            .is_none_or(|with| with.rooms.is_empty() && with.spaces.is_empty());
        let text = if none {
            if self.looked_through(whom, details).rooms.is_empty() {
                "No room that this account knows of"
            } else {
                "No room that your accounts know of"
            }
        } else if details.mutual_asked == Asked::No {
            // A restored view shows what the stores have read so far (D441).
            "Those this device has read; there may be more"
        } else {
            return None;
        };
        Some(text.to_owned())
    }

    /// The name of a device of `whom`: the one the view's account has, or else
    /// the one another account was given, which says so.
    pub(super) fn device_name(&self, whom: Whom, device: &DeviceOf) -> Option<(String, bool)> {
        if let Some(name) = &device.name {
            return Some((one_line(name), false));
        }
        let Followed::Read(details) = self.person.people.get(&whom)? else {
            return None;
        };
        let account = self.shared_with(whom)?.names?;
        let seen = self.through.seen(account, &details.who)?;
        seen.names
            .called
            .get(&device.id)
            .map(|name| (one_line(name), true))
    }

    /// The account the names of `whom`'s devices came through, where one of
    /// them did.
    pub(super) fn names_through(&self, whom: Whom, details: &PersonDetails) -> Option<usize> {
        let through = self.shared_with(whom)?.names?;
        let any = details.devices.iter().any(|device| {
            self.device_name(whom, device)
                .is_some_and(|(_, other)| other)
        });
        any.then_some(through)
    }

    /// What is being done about devices without a name, in words, and the
    /// account they name.
    pub(super) fn names_note(&self, whom: Whom, details: &PersonDetails) -> Option<(Text, usize)> {
        if !unnamed(details) {
            return None;
        }
        if let Some(account) = self.names_through(whom, details) {
            let model = self.accounts.get(account)?;
            let text =
                Text::new(|reader| format!("Names of devices through {}", model.name(reader)));
            return Some((text, account));
        }
        let account = self.looked_through(whom, details).names?;
        let model = self.accounts.get(account)?;
        let seen = self.through.seen(account, &details.who)?;
        let says = match seen.names_asked {
            Asked::Running => "Asking for the names of the devices through",
            Asked::Failed | Asked::Missing => "No names of devices came through",
            Asked::No | Asked::Answered => return None,
        };
        let text = Text::new(|reader| format!("{says} {}", model.name(reader)));
        Some((text, account))
    }

    /// Opens `shared` as `account`: a room as a click on it in the navigator
    /// does, a space in the navigator, or in a browser of its own where it
    /// stands under another.
    pub(super) fn open_shared(
        &mut self,
        (account, room, space): (usize, RoomKey, bool),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !space {
            return self.show_room(account, room, window, cx);
        }
        let tab = self
            .accounts
            .get(account)
            .is_some_and(|model| model.strip.iter().any(|s| s.space == room));
        if tab {
            self.go_to(Destination::Space(account, room), How::Here, window, cx);
        } else {
            let from = self.layout.focused_panel();
            // A refusal is in the status line.
            let _refused = self.open_browser(from, account, room, window, cx);
        }
    }

    /// One shared room or space of panel `p`, a `view`, whose person is called
    /// `name`: its picture, its name, the person's name and role in it, and a
    /// badge for each account in it where the profile has several. `at` is its
    /// place in its list and how long that is. A press opens it as `as_account`
    /// and one on a badge as that account, by the action `open` gives. The
    /// picture is asked for only where the view's own account `own` is in the
    /// room; where it is not, one that is here already is drawn, since the
    /// other accounts ask only at their turns (D442).
    pub(super) fn shared_line(
        &self,
        (view, p): (&str, u64),
        shared: &Shared,
        name: Option<&str>,
        (at, of): (usize, usize),
        (selected, as_account, own): (bool, usize, usize),
        open: impl Fn(Option<usize>) -> Box<dyn Action>,
    ) -> AnyElement {
        let t = &self.tokens;
        let number = shared.number;
        let title = shared.name();
        let Some(seen) = shared.seen_by(as_account) else {
            return div().into_any_element();
        };
        let id = format!("kyubi.panel.{view}.{p}.room.{number}");
        let several = self.several_accounts();
        let role = shared
            .role()
            .map(|there| role_words(there.role, there.power, there.everyone));
        let picture = match shared.seen_by(own) {
            Some(seen) => self.room_face(own, seen.room, seen.face, &title, 24.),
            None => self.held_room_face(as_account, seen.face, &title, 24.),
        };
        let nick = shared.nick(name).map(|nick| format!("as {nick}"));
        // A screen reader is told in words what the badges and the role's
        // colour say.
        let mut said = vec![title.clone()];
        said.extend(nick.clone());
        said.extend(role.as_ref().map(|role| role.exact.clone()));
        if several {
            let accounts: Vec<&str> = shared
                .ways
                .iter()
                .filter_map(|(account, _)| self.accounts.get(*account))
                .map(|model| model.name(Reader::Tree))
                .collect();
            said.push(format!("with {}", accounts.join(" and ")));
            if let Some(model) = self.accounts.get(as_account) {
                said.push(format!("opens as {}", model.name(Reader::Tree)));
            }
        }
        div()
            .id(SharedString::from(format!("{view}-{p}-room-{number}")))
            .debug_selector(|| format!("{view}-{p}-room-{number}"))
            .role(Role::ListItem)
            .aria_label(said.join(", "))
            // The keys stay on the panel; a screen reader hears the room.
            .when(selected, StatefulInteractiveElement::aria_active_descendant)
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(of)
            .pressable(id.clone(), crate::a11y::click_handler(Some(p), open(None)))
            .cursor_pointer()
            .px(scaled(6.))
            .py(spaced(5.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .rounded(RADIUS_CONTROL)
            .when(selected, |d| d.bg(t.selection))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .child(picture)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(scaled(12.5))
                            .child(crate::emoji::text(title)),
                    )
                    .children(nick.map(|nick| {
                        div()
                            .truncate()
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(crate::emoji::text(nick))
                    })),
            )
            .children(role.map(|role| {
                div()
                    .id(SharedString::from(format!("{view}-{p}-role-{number}")))
                    .debug_selector(|| format!("{view}-{p}-role-{number}"))
                    .flex_none()
                    .text_size(scaled(11.5))
                    .when(role.leads, |d| {
                        d.text_color(t.text).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!role.leads, |d| d.text_color(t.text_muted))
                    .tooltip(self.key_tip_for(Words::say(role.exact), Some(p), |_| Vec::new()))
                    .child(role.short)
            }))
            .children(several.then(|| {
                let mark = format!("{view}-{p}-room-{number}");
                self.account_badges((p, mark), &id, &shared.accounts(), as_account, |account| {
                    open(Some(account))
                })
            }))
            .into_any_element()
    }

    /// The badges of `accounts`, each of which has or knows what a row of
    /// panel `p` is about and opens it as that account, by the action `open`
    /// gives for its position. The one a press on the row takes, `as_account`,
    /// is outlined. `id` is the row's accessibility ID, and `mark` begins the
    /// badges' element IDs.
    pub(super) fn account_badges(
        &self,
        (p, mark): (u64, String),
        id: &str,
        accounts: &[usize],
        as_account: usize,
        open: impl Fn(usize) -> Box<dyn Action>,
    ) -> gpui::Div {
        let t = &self.tokens;
        let more = accounts.len().saturating_sub(BADGES);
        // The account it opens as is never among those only counted.
        let mut drawn: Vec<usize> = accounts.iter().copied().take(BADGES).collect();
        if !drawn.contains(&as_account)
            && let Some(last) = drawn.last_mut()
        {
            *last = as_account;
        }
        div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(3.))
            .children(drawn.into_iter().filter_map(|account| {
                let model = self.accounts.get(account)?;
                let words = Text::new(|reader| format!("Open as {}", model.name(reader)));
                let ids: Vec<&str> = model.drawn_id().into_iter().collect();
                let mark = format!("{mark}-as-{}", account + 1);
                let action = open(account + 1);
                let press = crate::a11y::click_handler(Some(p), action.boxed_clone());
                Some(
                    div()
                        .id(SharedString::from(mark.clone()))
                        .debug_selector(|| mark)
                        .role(Role::Button)
                        .aria_label(words.label)
                        .tooltip(self.key_tip(
                            Words::naming(&words.drawn, &ids),
                            Some(p),
                            action.boxed_clone(),
                        ))
                        .pressable(
                            format!("{id}.as.{}", account + 1),
                            move |event, window, cx| {
                                // The room under it opens as another account.
                                cx.stop_propagation();
                                press(event, window, cx);
                            },
                        )
                        .cursor_pointer()
                        .p(scaled(1.))
                        .rounded(crate::theme::shape::Corner::Small(6.))
                        .border(MARK)
                        .border_color(if account == as_account {
                            t.border
                        } else {
                            gpui::transparent_black()
                        })
                        .hover(|d| d.border_color(t.text_muted))
                        // One that is not here yet is not asked for: the row
                        // may stand for what the user looked for (D892).
                        .child(self.held_account_face(account, BADGE)),
                )
            }))
            .children((more > 0).then(|| {
                div()
                    .text_size(scaled(11.))
                    .text_color(t.text_muted)
                    .child(format!("+{more}"))
            }))
    }
}
