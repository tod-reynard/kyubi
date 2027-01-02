// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The requests to join that the window's accounts may answer
//! ([D742](../../../../docs/architecture.md#decision-records)).
//!
//! Each account's actor tells of a room's list whenever it changed
//! ([`RoomRequests`]). The window keeps the lists for the views that show
//! them, and one of the core's `Watch` for each room of the profile, which
//! says when the user is notified: once, until they have looked. The
//! notification names nobody and no room.
//!
//! For the inbox's tab of all requests (`inbox_requests.rs`):
//!
//! - [`Workspace::requests`] gives the lists, each room once however many of
//!   the profile's accounts are in it;
//! - [`Workspace::answer_requests`] lets people in, turns them down or bans
//!   them, by the one path for acts on people (D470);
//! - [`Workspace::open_requests`] opens a room's members at "Asking to
//!   join";
//! - [`Workspace::looked_at_requests`] is to be called while the view is
//!   seen, when it opens and when a list changes.

use std::collections::{BTreeMap, HashMap, VecDeque};

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::account_state::AccountState;
use kyubi_core::inbox::{Answers, Settle, settles, who_answers};
use kyubi_core::knocking::Watch;
use kyubi_core::levels::Level;
use kyubi_core::moderation::Act;
use kyubi_core::quiet::quiet_reason;
use kyubi_matrix::account::members::Membership;
use kyubi_matrix::account::requests::{Request, RoomRequests};
use kyubi_matrix::account::rows::{RoomKey, UserKey};

use super::Workspace;
use super::acting::{Target, Wanted, counted};
use super::labels::level_of;
use super::members::actions::OpenRequests;
use super::notifier::do_not_disturb;
use super::status::StatusLine;
use crate::a11y::{self, Pressable as _};
use crate::notify;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced};

/// What the window keeps of requests to join.
#[derive(Default)]
pub(super) struct RequestsUi {
    /// The lists that name somebody, by the account's index and the room.
    lists: HashMap<(usize, RoomKey), RoomRequests>,
    /// The profile's number for each room an account told of, kept when its
    /// list is empty: the user may look at a list with nobody left on it.
    rooms: HashMap<(usize, RoomKey), u64>,
    /// What the user was told of in each room, by the profile's number for
    /// it.
    watches: HashMap<u64, Watch>,
    /// The requests answered last, the oldest first: the profile's numbers
    /// of the room and the person, and when they asked. A list that the
    /// homeserver made before the answer may still name them.
    answered: VecDeque<(u64, u64, u64)>,
    /// From when a press that lets somebody in is counted, as the core keeps
    /// it (IB-34).
    from: Option<u64>,
    /// Whether rows of people who ask have moved since the last frame.
    moved: bool,
}

/// How many answered requests are remembered.
const ANSWERED: usize = 200;

impl RequestsUi {
    /// Forgets the removed account `account`. What the user was told of
    /// stays: another account of the profile may be in the room.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.forget_lists(account);
        self.rooms.retain(|(a, _), _| *a != account);
    }

    /// Forgets the lists of `account`, whose new actor reads them again: it
    /// tells of a list that has nobody on it only where it told of another
    /// before.
    pub(super) fn forget_lists(&mut self, account: usize) {
        self.lists.retain(|(a, _), _| *a != account);
    }
}

/// One room's requests in a snapshot: nobody by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestsSnap {
    /// The account that may answer, by its position on the rail from 1.
    pub account: usize,
    /// The room's interned key.
    pub room: u64,
    /// Who is listed, by their interned keys, the newest first.
    pub people: Vec<u64>,
    /// How many ask.
    pub total: usize,
}

impl Workspace {
    /// The lists of requests that wait for an answer, each room once: from
    /// the one of the profile's accounts that the core names, the one that
    /// may do the most (IB-33). The order is that of the accounts and the
    /// rooms' keys.
    pub(super) fn requests(&self) -> Vec<(usize, &RoomRequests)> {
        let mut rooms: BTreeMap<u64, BTreeMap<usize, &RoomRequests>> = BTreeMap::new();
        for ((account, _), list) in &self.requests.lists {
            rooms.entry(list.shared).or_default().insert(*account, list);
        }
        let mut lists: Vec<_> = rooms
            .into_values()
            .filter_map(|of| {
                let may: Vec<Answers> = of
                    .iter()
                    .map(|(account, list)| Answers {
                        lets_in: list.people.iter().any(|asks| asks.lets_in),
                        turns_down: list.people.iter().any(|asks| asks.turns_down),
                        bans: list.people.iter().any(|asks| asks.bans),
                        off: self.account_is_off(*account),
                    })
                    .collect();
                of.into_iter().nth(who_answers(&may)?)
            })
            .collect();
        lists.sort_by_key(|(account, list)| (*account, list.room.0));
        lists
    }

    /// Whether nothing goes out as `account` until the user has started it,
    /// resumed it or signed it in again.
    fn account_is_off(&self, account: usize) -> bool {
        self.accounts.get(account).is_none_or(|model| {
            matches!(
                model.state,
                AccountState::Locked
                    | AccountState::Paused
                    | AccountState::Unsupported
                    | AccountState::SoftLoggedOut
                    | AccountState::SignedOut
                    | AccountState::Stopped
            )
        })
    }

    /// Tells the core of a turn that bears on whether the next press that
    /// lets somebody in is taken (IB-34), and says whether this one is.
    fn settle(&mut self, turn: Settle, cx: &Context<'_, Self>) -> bool {
        let now = self.page_turns.clock(cx.background_executor().now());
        let (from, taken) = settles(self.requests.from, turn, now);
        self.requests.from = from;
        taken
    }

    /// The rows of people who ask have changed their places, whatever the
    /// reason. It counts from the frame that draws them so.
    pub(super) fn askers_moved(&mut self) {
        self.requests.moved = true;
    }

    /// Tells the core that rows have moved, once they are drawn.
    pub(super) fn settle_moved(&mut self, cx: &Context<'_, Self>) {
        if std::mem::take(&mut self.requests.moved) {
            self.settle(Settle::Moved, cx);
        }
    }

    /// The user moved the selection to somebody by hand.
    pub(super) fn asker_chosen(&mut self, cx: &Context<'_, Self>) {
        self.settle_moved(cx);
        self.settle(Settle::Chosen, cx);
    }

    /// Whether a press that lets somebody in is taken. Every such press is
    /// told, taken or not.
    pub(super) fn takes_answer(&mut self, cx: &Context<'_, Self>) -> bool {
        self.settle_moved(cx);
        self.settle(Settle::Pressed, cx)
    }

    /// How many people ask to join `room` whom `account` may answer.
    pub(super) fn requests_waiting(&self, account: usize, room: RoomKey) -> usize {
        self.requests
            .lists
            .get(&(account, room))
            .map_or(0, |list| list.total)
    }

    /// An account told of a room's list.
    pub(super) fn requests_told(
        &mut self,
        account: usize,
        mut told: RoomRequests,
        cx: &mut Context<'_, Self>,
    ) {
        let (room, shared) = (told.room, told.shared);
        let answered = &self.requests.answered;
        let listed = told.people.len();
        told.people
            .retain(|asks| !answered.contains(&(shared, asks.shared, asks.at)));
        told.total = told.total.saturating_sub(listed - told.people.len());
        // A setting that could not be read drops the notification; the
        // count stays.
        let muted = self
            .accounts
            .get(account)
            .is_none_or(|model| level_of(model, room) == Level::Mute);
        let quiet = told.notices.is_none_or(|notices| {
            !notices.settings.enabled
                || !notices.wanted
                || muted
                || do_not_disturb(cx)
                || quiet_reason(&self.quiet_facts(account, room, notices.hours, cx)).is_some()
        });
        let rings = self
            .requests
            .watches
            .entry(shared)
            .or_insert_with(Watch::new)
            .heard(&told.told, quiet, told.start);
        self.requests.rooms.insert((account, room), shared);
        if told.total == 0 {
            self.requests.lists.remove(&(account, room));
        } else {
            self.requests.lists.insert((account, room), told);
        }
        if rings {
            let place = (self.window.as_u64(), self.profile_number);
            let (tag, id) = self
                .notifier
                .post_requests(place, (account, room), shared, cx);
            notify::route(tag, self.window, &cx.entity(), id, cx);
        }
        self.inbox_is_stale();
        self.data_revision += 1;
        cx.notify();
    }

    /// Takes those of `people` who were let in, turned down or banned off
    /// every account's list of their room. The actor reads a list again a
    /// while later (KN-14), and tells of it then.
    pub(super) fn requests_answered(&mut self, account: usize, people: &[(RoomKey, UserKey)]) {
        for (room, user) in people {
            let Some(list) = self.requests.lists.get(&(account, *room)) else {
                continue;
            };
            let shared = list.shared;
            let Some(who) = list.people.iter().find(|r| r.person.user == *user) else {
                continue;
            };
            let answered = (shared, who.shared, who.at);
            let who = who.shared;
            self.requests.moved = true;
            if self.requests.answered.len() >= ANSWERED {
                self.requests.answered.pop_front();
            }
            self.requests.answered.push_back(answered);
            for list in self.requests.lists.values_mut() {
                if list.shared == shared {
                    let listed = list.people.len();
                    list.people.retain(|request| request.shared != who);
                    let gone = listed - list.people.len();
                    list.total = list.total.saturating_sub(gone);
                }
            }
        }
        self.requests.lists.retain(|_, list| list.total > 0);
        self.inbox_is_stale();
    }

    /// The request of `user` to join a room of an account.
    pub(super) fn request_of(
        &self,
        (account, room): (usize, RoomKey),
        user: UserKey,
    ) -> Option<&Request> {
        let list = self.requests.lists.get(&(account, room))?;
        list.people.iter().find(|r| r.person.user == user)
    }

    /// The user has the lists of all rooms before them.
    pub(super) fn looked_at_requests(&mut self) {
        let mut seen: HashMap<u64, Vec<u64>> = HashMap::new();
        for list in self.requests.lists.values() {
            seen.entry(list.shared).or_default().extend(&list.told);
        }
        for (room, watch) in &mut self.requests.watches {
            watch.looked(seen.get(room).map_or(&[], Vec::as_slice));
        }
    }

    /// The user has the list of `room` before them, in the members view.
    fn looked_at_room_requests(&mut self, account: usize, room: RoomKey) {
        let at = (account, room);
        let told = self.requests.lists.get(&at).map(|list| &*list.told);
        let shared = self.requests.rooms.get(&at);
        if let Some(watch) = shared.and_then(|room| self.requests.watches.get_mut(room)) {
            watch.looked(told.unwrap_or_default());
        }
    }

    /// Notes, in a frame that is drawn, that the user sees the requests the
    /// focused members view lists, or all of them in the inbox.
    pub(super) fn note_requests_seen(&mut self, window: &Window) {
        let panel = self.layout.focused_panel();
        if self.requests.watches.is_empty() || !window.is_window_active() {
            return;
        }
        if self.inbox_lists_requests() {
            self.looked_at_requests();
        }
        if self.shown_membership(panel) == Some(Membership::Asking)
            && let Some((account, room)) = self.members_of(panel)
        {
            self.looked_at_room_requests(account, room);
        }
    }

    /// Lets in, turns down or bans, as `act` says (`Act::Invite`,
    /// `Act::Remove` or `Act::Ban`), those of `people` who ask to join a
    /// room of `account`. Each is a room and a person there.
    pub(super) fn answer_requests(
        &mut self,
        account: usize,
        act: Act,
        people: &[(RoomKey, UserKey)],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let targets: Vec<Target> = people
            .iter()
            .filter_map(|(room, user)| {
                let request = self.request_of((account, *room), *user)?;
                let name = request.person.display_name().map(str::to_owned);
                Some(Target {
                    room: *room,
                    user: *user,
                    id: request
                        .person
                        .id
                        .clone()
                        .or_else(|| name.is_none().then(|| request.person.name.clone())),
                    name,
                })
            })
            .collect();
        if targets.is_empty() {
            self.refuse(
                StatusLine::refused("Refused: this request does not wait any more"),
                cx,
            );
            return;
        }
        let wanted = Wanted {
            account,
            act,
            targets,
            reason: String::new(),
            answers: true,
            pattern: false,
            yes: false,
            choose: false,
            dry: false,
            delete: None,
            joined: None,
            typed: None,
        };
        self.act_on_people(wanted, window, cx);
    }

    /// Whether `user` asks to join `room`, by the lists of requests and of
    /// members that `account` gave.
    pub(super) fn asks_to_join(&self, account: usize, room: RoomKey, user: UserKey) -> bool {
        let listed = self.requests.lists.get(&(account, room));
        listed.is_some_and(|list| list.people.iter().any(|r| r.person.user == user))
            || self
                .member_list(account, room)
                .iter()
                .any(|m| m.user == user && m.membership == Membership::Asking)
    }

    /// Opens the members of `room` at "Asking to join".
    pub(super) fn open_requests(
        &mut self,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.open_members_of(account, room, window, cx);
        self.show_membership(super::members::actions::List::Asking, cx);
    }

    /// `members::OpenRequests`: for the room shown or selected.
    pub(super) fn open_shown_requests(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((account, room)) = self.room_acted_on() else {
            return self.refuse("Refused: choose a room first", cx);
        };
        if self.not_joined_yet(account, room) {
            return self.refuse("Refused: the account is not in this room yet", cx);
        }
        self.open_requests(account, room, window, cx);
    }

    /// A button that says how many ask to join `room`, and opens their list;
    /// `None` where nobody does whom `account` may answer.
    pub(super) fn requests_button(
        &self,
        p: u64,
        id: String,
        account: usize,
        room: RoomKey,
    ) -> Option<AnyElement> {
        let waiting = self.requests_waiting(account, room);
        if waiting == 0 {
            return None;
        }
        let t = &self.tokens;
        let label = format!("{} asking to join", counted(waiting, "person", "people"));
        Some(
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::Button)
                .aria_label(label.clone())
                .pressable(id, a11y::click_handler(Some(p), Box::new(OpenRequests)))
                .tooltip(self.id_tip(label, &[]))
                .cursor_pointer()
                .flex_none()
                .px(scaled(7.))
                .py(spaced(2.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.accent)
                .bg(t.surface_raised)
                .hover(|d| d.bg(t.hover))
                .text_size(scaled(11.5))
                .child(format!("{waiting} asking"))
                .into_any_element(),
        )
    }

    /// The lists, for the snapshot.
    pub(super) fn requests_snap(&self) -> Vec<RequestsSnap> {
        self.requests()
            .into_iter()
            .map(|(account, list)| RequestsSnap {
                account: account + 1,
                room: list.room.0,
                people: list.people.iter().map(|r| r.person.user.0).collect(),
                total: list.total,
            })
            .collect()
    }
}
