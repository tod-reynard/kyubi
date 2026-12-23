// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person view
//! ([D440, D441](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Person](../../../../docs/ui-and-keyboard.md#person)):
//! a navigation panel of (account, room, user) that says who somebody is, as
//! the panel's own account knows them (D11): their picture and their
//! profile, whether they are verified, their devices and which of them can
//! read what the account sends, and the rooms both are in.
//!
//! `person::Open` (`u` on a message or a member, a click on a name or an
//! avatar) opens it where the layout core's open rules place it, and
//! `person::OpenRight` (`shift-u`) in a split of its own at the right.
//! Either has the account's actor follow the person
//! (`PersonCommand::Open`), which sends again what changes, until no person
//! view shows them. What the actor asks the homeserver for is the core's
//! answer to why it is asked (`kyubi_core::person::person_asks`): a view
//! that comes back with a saved layout asks nothing.
//!
//! The user ID and the device IDs are drawn and copied, and are in no
//! label, accessibility ID or snapshot (D92). The view names neither the
//! person nor the account when it asks another panel to do something: the
//! direct chat, the verification and the report go through the same
//! commands as a member list's.

use std::collections::{HashMap, HashSet};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, ScrollHandle, SharedString, StatefulInteractiveElement, Styled as _,
    Task, Window, div,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use kyubi_core::layout::{
    AcctRef, Axis, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole, Side,
};
use kyubi_core::navigator::{Step, move_selection};
use kyubi_core::person::{Cause, DeviceReads, Unsent};
use kyubi_core::room_sidebar::SidebarList;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::members::{ChatError, MembersCommand, Membership, chat_reply};
use kyubi_matrix::account::person::{
    Asked, CutText, DeviceOf, MutualRoom, PersonCommand, PersonDetails, PersonEvent, PersonIn,
    ProfileFields, Verified,
};
use kyubi_matrix::account::reach::OwnAsked;
use kyubi_matrix::account::rows::{RoomKey, UserKey};

use super::identity::Element;
use super::key_tip::Words;
use super::labels::time_text;
use super::link_opener::Agreed;
use super::navigator_view::id_text;
use super::people::plain_name;
use super::previews::Shown;
use super::questions::Answer;
use super::room_info::role_text;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::accounts::{Reader, UNNAMED_PERSON};
use crate::assets::{Icon, MONO, icon};
use crate::clipboard;
use crate::picture::{Cut, pictured_later};
use crate::scroll::scrolled;
use crate::snapshot::{ChatAskSnap, ModelSnap, PersonDeviceSnap, PersonRoomSnap};
use crate::theme::{RADIUS_CONTROL, scaled};

/// The view name in accessibility IDs and saved layouts.
pub(super) const PERSON_VIEW: &str = "person";

/// The side of the picture, in design pixels.
const PICTURE: f32 = 168.;
/// The height of the banner, in design pixels.
const BANNER: f32 = 150.;
/// How wide what the view says may be, in design pixels.
const WIDTH: f32 = 640.;
/// How many devices and how many rooms are drawn until all are asked for.
const FIRST: usize = 12;

/// The person view's actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    use gpui::{Action, actions};
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Show who somebody is: their picture, their profile, their devices and
    /// the rooms you share. With no arguments, the sender of the selected
    /// message or the selected member.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = person)]
    pub struct Open {
        /// The ID of a panel that shows them, as the snapshot gives it; the
        /// focused panel when absent. A click names the panel it was in.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The person's key, as the snapshot gives it.
        #[serde(default)]
        pub user: Option<u64>,
    }

    /// As `person::Open`, in a split of its own at the right.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = person)]
    pub struct OpenRight {
        /// The ID of a panel that shows them, as the snapshot gives it; the
        /// focused panel when absent.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The person's key, as the snapshot gives it.
        #[serde(default)]
        pub user: Option<u64>,
    }

    /// Open a room you share with the person. With no arguments, the
    /// selected one.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = person)]
    pub struct OpenRoom {
        /// The room's key, as the snapshot gives it.
        #[serde(default)]
        pub room: Option<u64>,
    }

    actions!(
        person,
        [
            /// Ask the homeserver for the person's profile, and for the
            /// rooms you share, again.
            Refresh,
            /// Copy the person's user ID.
            CopyId,
            /// Show the person's picture in the media viewer, or load it
            /// where it was held back.
            ViewPicture,
            /// Load the person's banner where it was held back or did not
            /// load.
            LoadBanner,
            /// Ask the homeserver which devices the person has.
            CheckDevices,
            /// Show or hide the profile fields kyubi does not know.
            ToggleFields,
            /// Show every device, or only the first ones.
            ToggleDevices,
            /// Show every room you share, or only the first ones.
            ToggleRooms,
            /// Select the next room you share with the person.
            SelectNextRoom,
            /// Select the previous room you share with the person.
            SelectPreviousRoom,
            /// Open the direct chat with the person, asking first where
            /// there is none.
            Message,
            /// Create the direct chat the person view asks about.
            StartChat,
            /// Do not create the direct chat the person view asks about.
            CancelChat,
            /// Ask the person to verify each other.
            Verify,
        ]
    );
}

/// The question before a direct chat with somebody there is none with.
const CHAT_ASK: &str = "This account has no direct chat with this person. Start one? It creates \
                        a room and invites them.";
/// What the status line says while a direct chat is being created.
const CHAT_STARTING: &str = "Refused: a direct chat is being started from this panel";
/// What it says where the focused panel is no person view.
const NOT_HERE: &str = "Refused: the focused panel shows no person";
/// What it says before the account answered.
const NOT_READ: &str = "Refused: the person is not read yet";

/// A followed person.
enum Followed {
    /// Their account's actor has not answered yet. It was told why the view
    /// is there: the user opened it, or it came back with the layout.
    Asked(Cause),
    /// The account does not know them, or not the room.
    Unknown,
    /// What it knows.
    Read(Box<PersonDetails>),
}

/// Whether a view asks about, or waits for, a new direct chat.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Chat {
    #[default]
    None,
    /// Whether to start one, with what there is to ask of an account of
    /// the user's own (D821).
    Asking(Option<OwnAsked>),
    Starting,
}

/// One open person view: a panel that goes on to another person starts anew.
#[derive(Default)]
struct View {
    scroll: ScrollHandle,
    /// Whether the fields kyubi does not know are shown.
    fields: bool,
    /// Whether every device is shown.
    devices: bool,
    /// Whether every room is shown.
    rooms: bool,
    /// The room the keys are on.
    selected: Option<RoomKey>,
    chat: Chat,
}

/// Whom a view shows: the account's index, and the person.
type Whom = (usize, PersonIn);

/// The workspace's person views.
#[derive(Default)]
pub(super) struct PersonUi {
    /// The interned contexts: context key to person.
    contexts: HashMap<u64, Whom>,
    /// What each followed person is.
    people: HashMap<Whom, Followed>,
    /// Whom the user opened since the last frame: the actor is told so, and
    /// told of any other view that it came back.
    opened: HashSet<Whom>,
    /// The state of each open view, by its panel and whom it shows.
    views: HashMap<(u64, Whom), View>,
    /// Draws the window each minute while a view shows somebody's time.
    clock: Option<Task<()>>,
}

impl PersonUi {
    /// What a context key names, if it is a person view's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.contexts
            .get(&context)
            .map(|(account, person)| PanelKind::Person(*account, *person))
    }

    /// Whether anything of anybody is held.
    #[cfg(test)]
    pub(super) fn shows_anybody(&self) -> bool {
        !(self.people.is_empty() && self.opened.is_empty() && self.views.is_empty())
    }

    /// The scroll position of person view `panel` on `person`, once the
    /// panel was reconciled.
    pub(super) fn scroll_of(
        &self,
        panel: u64,
        account: usize,
        person: PersonIn,
    ) -> Option<&ScrollHandle> {
        self.views
            .get(&(panel, (account, person)))
            .map(|view| &view.scroll)
    }
}

/// Whether a device can read what the account sends, in words.
const fn reads_text(reads: DeviceReads) -> &'static str {
    match reads {
        DeviceReads::Reads => "Reads what you send",
        DeviceReads::OnRequest => "Gets the keys when it asks for them",
        DeviceReads::NotSigned => "Cannot read: its owner has not confirmed it",
        DeviceReads::NotVerified => "Cannot read: you have not verified it",
        DeviceReads::Blocked => "Cannot read: blocked on this device",
        DeviceReads::IdentityChanged => "Cannot read until you verify each other again",
        DeviceReads::NothingSent(Unsent::NoOwnIdentity) => {
            "Nothing is sent until your account has set up verification"
        }
        DeviceReads::NothingSent(Unsent::OwnUnverified) => {
            "Nothing is sent until you verify this device"
        }
        DeviceReads::NothingSent(Unsent::OwnerChanged) => {
            "Nothing is sent until you verify each other again"
        }
    }
}

/// The same for a snapshot.
const fn reads_name(reads: DeviceReads) -> &'static str {
    match reads {
        DeviceReads::Reads => "reads",
        DeviceReads::OnRequest => "on_request",
        DeviceReads::NotSigned => "not_signed",
        DeviceReads::NotVerified => "not_verified",
        DeviceReads::Blocked => "blocked",
        DeviceReads::IdentityChanged => "identity_changed",
        DeviceReads::NothingSent(Unsent::NoOwnIdentity) => "no_own_identity",
        DeviceReads::NothingSent(Unsent::OwnUnverified) => "own_unverified",
        DeviceReads::NothingSent(Unsent::OwnerChanged) => "owner_changed",
    }
}

/// What the view says of the verification of a person called `name`, or of
/// the account's own user.
fn verified_text(verified: Verified, own: bool, name: Option<&str>) -> String {
    let name = name.unwrap_or("This person");
    match (verified, own) {
        (Verified::Yes, true) => "Verified on this device".to_owned(),
        (Verified::Yes, false) => format!("{name} is verified by this account"),
        (Verified::No, true) => "This device has not verified your account".to_owned(),
        (Verified::No, false) => format!("{name} is not verified by this account"),
        (Verified::Changed, true) => "Was verified, and has to be verified again".to_owned(),
        (Verified::Changed, false) => {
            format!("{name} was verified, and has a new identity since: verify again")
        }
        (Verified::Unknown, true) => "Verification is not set up, or not known here".to_owned(),
        (Verified::Unknown, false) => {
            format!("{name} has not set up verification, or it is not known here")
        }
    }
}

/// What the view says of somebody who is not a joined member.
const fn membership_text(membership: Option<Membership>) -> &'static str {
    match membership {
        Some(Membership::Joined) => "Member",
        Some(Membership::Invited) => "Invited",
        Some(Membership::Asking) => "Asking to join",
        Some(Membership::Left) => "Not in the room any more",
        Some(Membership::Banned) => "Banned",
        None => "Not known",
    }
}

/// `cut` as it is shown: a mark at its end says that more was left out.
fn shown_text(cut: &CutText) -> String {
    if cut.cut {
        format!("{}…", cut.text)
    } else {
        cut.text.clone()
    }
}

/// The same on one line, for what stands in a line of its own.
fn one_line(cut: &CutText) -> String {
    plain_name(&shown_text(cut))
}

/// The time it is at `now` in the zone the profile names, "14:05", with the
/// day where it is another than in `here`; none for a zone nobody knows.
fn their_time(name: &str, now: Timestamp, here: &TimeZone) -> Option<String> {
    let zone = TimeZone::get(name).ok()?;
    let now = u64::try_from(now.as_millisecond()).ok()?;
    let theirs = time_text(now, &zone)?;
    let ours = time_text(now, here)?;
    let (day, clock) = theirs.split_once(' ')?;
    Some(if ours.starts_with(day) {
        clock.to_owned()
    } else {
        format!("{clock}, {day}")
    })
}

/// The line of a status, its emoji before its text.
fn status_line(profile: &ProfileFields) -> Option<String> {
    let parts: Vec<String> = [&profile.status_emoji, &profile.status]
        .into_iter()
        .flatten()
        .map(one_line)
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

impl Workspace {
    /// Makes context `key`, a restored panel's, the view of `person` through
    /// `account`, as `adopt_members_context` does for a members view.
    pub(super) fn adopt_person_context(&mut self, key: u64, account: usize, person: PersonIn) {
        self.person.contexts.insert(key, (account, person));
    }

    /// The context key of the view of `whom`, interned on first use.
    fn person_context(&mut self, whom: Whom) -> ContextKey {
        let interned = self.pick_key(
            self.person
                .contexts
                .iter()
                .filter(|(_, v)| **v == whom)
                .map(|(key, _)| *key),
        );
        if let Some(key) = interned {
            return ContextKey::new(key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.person.contexts.insert(key, whom);
        ContextKey::new(key)
    }

    /// Whom `user` names in panel `panel`, or whom the panel is on: the
    /// person it shows, the member selected in it, the sender of the
    /// invitation it shows, or the sender of the message selected in it.
    fn person_at(&self, panel: Option<u64>, user: Option<u64>) -> Result<Whom, &'static str> {
        let id = match panel {
            Some(raw) => self.panel_numbered(raw).ok_or("Refused: no such panel")?,
            None => self.layout.focused_panel(),
        };
        if let Some(user) = user {
            let (account, room) = self
                .panel_room(id)
                .ok_or("Refused: the panel shows no room")?;
            let user = UserKey(user);
            return Ok((account, PersonIn { room, user }));
        }
        let listed = matches!(self.panel_kind(id), PanelKind::Members(..))
            || self.active_list(id.raw()) == Some(SidebarList::Members);
        if let PanelKind::Person(account, person) = self.panel_kind(id) {
            Ok((account, person))
        } else if listed {
            let (account, room) = self.members_of(id).ok_or("Refused: no member selected")?;
            let user = self
                .selected_member(id.raw())
                .map(|m| m.user)
                .ok_or("Refused: no member selected")?;
            Ok((account, PersonIn { room, user }))
        } else if let PanelKind::Timeline(account, room) = self.panel_kind(id)
            && self.not_joined_yet(account, room)
        {
            // An invitation's page has no messages, and is on its sender.
            let sender = self.membership.invitation((account, room));
            let user = sender
                .ok_or("Refused: the panel names nobody")?
                .inviter
                .user;
            Ok((account, PersonIn { room, user }))
        } else {
            let (_, account, room, row) = self.find_message(Some(id.raw()), None)?;
            let user = row.sender.ok_or("Refused: the message has no sender")?;
            Ok((account, PersonIn { room, user }))
        }
    }

    /// Whether `person::Open` would open somebody now.
    pub(super) fn person_in_focus(&self) -> bool {
        self.person_at(None, None).is_ok()
    }

    /// `person::Open` and, with `right`, `OpenRight`.
    pub(super) fn open_person(
        &mut self,
        (panel, user): (Option<u64>, Option<u64>),
        right: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let whom = match self.person_at(panel, user) {
            Ok(whom) => whom,
            Err(why) => return self.say(why, cx),
        };
        let Ok(raw) = u32::try_from(whom.0 + 1) else {
            return;
        };
        let from = panel
            .and_then(|raw| self.panel_numbered(raw))
            .unwrap_or_else(|| self.layout.focused_panel());
        let facts = PanelFacts {
            context: self.person_context(whom),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        let kind = if right {
            OpenKind::Beside(Axis::Horizontal, Side::After)
        } else {
            OpenKind::Target
        };
        if self
            .edited(window, cx, |l| l.open(from, facts, kind))
            .is_none()
        {
            return;
        }
        match self.person.people.get(&whom) {
            None => {
                self.person.opened.insert(whom);
            }
            // A view that came back with the layout asked nothing; one the
            // user opens asks now, read or not.
            Some(Followed::Asked(Cause::Restored)) => {
                self.ask_person(whom, Cause::Opened);
                self.person
                    .people
                    .insert(whom, Followed::Asked(Cause::Opened));
            }
            Some(Followed::Read(details)) if details.profile_asked == Asked::No => {
                self.ask_person(whom, Cause::Opened);
            }
            // The account may know them by now.
            Some(Followed::Unknown) => self.follow_person(whom, Cause::Opened),
            Some(Followed::Asked(_) | Followed::Read(_)) => {}
        }
    }

    /// Sends `command` to `account`'s actor; `false` where it has stopped.
    fn tell_person(&self, account: usize, command: PersonCommand) -> bool {
        self.accounts
            .get(account)
            .is_some_and(|m| m.handle.command(Command::Person(command)).is_ok())
    }

    fn ask_person(&self, (account, person): Whom, cause: Cause) -> bool {
        self.tell_person(account, PersonCommand::Ask { person, cause })
    }

    /// Has the account follow `whom`, from the start.
    fn follow_person(&mut self, whom: Whom, cause: Cause) {
        let (account, person) = whom;
        // A stopped actor answers nothing, and the view goes on waiting.
        let _stopped = self.tell_person(account, PersonCommand::Open { person, cause });
        self.person.people.insert(whom, Followed::Asked(cause));
    }

    /// Forgets the people account `index` showed, which left the window, with
    /// their profiles and devices.
    pub(super) fn forget_person_account(&mut self, index: usize) {
        self.person.people.retain(|whom, _| whom.0 != index);
        self.person.opened.retain(|whom| whom.0 != index);
        self.person.views.retain(|(_, whom), _| whom.0 != index);
    }

    /// Has account `index`'s actor, which is another than before, follow the
    /// people shown of it. It reads its own store and asks the homeserver
    /// for nothing.
    pub(super) fn people_again(&self, index: usize) {
        for (account, person) in self.person.people.keys().filter(|whom| whom.0 == index) {
            let open = PersonCommand::Open {
                person: *person,
                cause: Cause::Restored,
            };
            let _sent = self.tell_person(*account, open);
        }
    }

    /// Follows everybody a person view shows, and stops following those none
    /// shows any more.
    pub(super) fn reconcile_people(&mut self, cx: &mut Context<'_, Self>) {
        let open: Vec<(u64, Whom)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Person(account, person) => Some((p.raw(), (account, person))),
                _ => None,
            })
            .collect();
        self.person.views.retain(|key, _| open.contains(key));
        for key in &open {
            self.person.views.entry(*key).or_default();
        }
        let gone: Vec<Whom> = self
            .person
            .people
            .keys()
            .filter(|whom| !open.iter().any(|(_, shown)| shown == *whom))
            .copied()
            .collect();
        for whom in gone {
            self.person.people.remove(&whom);
            // A stopped actor follows nobody any more.
            let _stopped = self.tell_person(whom.0, PersonCommand::Close { person: whom.1 });
        }
        for (_, whom) in &open {
            if self.person.people.contains_key(whom) {
                continue;
            }
            let cause = if self.person.opened.contains(whom) {
                Cause::Opened
            } else {
                Cause::Restored
            };
            self.follow_person(*whom, cause);
        }
        self.person.opened.clear();
        self.reconcile_clock(cx);
    }

    /// Draws the window each minute while a view shows somebody's time, and
    /// never otherwise.
    fn reconcile_clock(&mut self, cx: &mut Context<'_, Self>) {
        let ticks = self.person.people.values().any(|held| match held {
            Followed::Read(details) => details
                .profile
                .as_ref()
                .is_some_and(|p| p.time_zone.is_some()),
            Followed::Asked(_) | Followed::Unknown => false,
        });
        if !ticks {
            self.person.clock = None;
        } else if self.person.clock.is_none() {
            self.person.clock = Some(cx.spawn(async move |this, cx| {
                loop {
                    let into = Timestamp::now().as_second().rem_euclid(60);
                    let left = u64::try_from(60 - into).unwrap_or(60);
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(left))
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    /// Takes what `account`'s actor sent about a followed person.
    pub(super) fn person_event(
        &mut self,
        account: usize,
        event: PersonEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let PersonEvent::Read { person, details } = event;
        if let Some(held) = self.person.people.get_mut(&(account, person)) {
            *held = details.map_or(Followed::Unknown, Followed::Read);
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// What the account knows of `whom`, once its actor said.
    fn person_details(&self, whom: Whom) -> Option<&PersonDetails> {
        match self.person.people.get(&whom)? {
            Followed::Read(details) => Some(details),
            Followed::Asked(_) | Followed::Unknown => None,
        }
    }

    /// The name of `whom`, for a title or a label: none where they have none
    /// but their user ID.
    pub(super) fn person_name(&self, account: usize, person: PersonIn) -> Option<String> {
        let details = self.person_details((account, person))?;
        details.name.as_deref().map(plain_name)
    }

    /// Their avatar as a tab shows it, once the account said what it is.
    pub(super) fn person_face(
        &self,
        account: usize,
        person: PersonIn,
    ) -> Option<kyubi_matrix::account::avatars::Face> {
        self.person_details((account, person)).map(|d| d.face)
    }

    /// The focused person view: its panel and whom it shows.
    fn focused_person(&self) -> Option<(u64, Whom)> {
        let panel = self.layout.focused_panel();
        match self.panel_kind(panel) {
            PanelKind::Person(account, person) => Some((panel.raw(), (account, person))),
            _ => None,
        }
    }

    /// The focused person view with what is known of the person, or none,
    /// with the reason in the status line.
    fn chosen_person(&mut self, cx: &mut Context<'_, Self>) -> Option<(u64, Whom, PersonDetails)> {
        let Some((panel, whom)) = self.focused_person() else {
            self.say(NOT_HERE, cx);
            return None;
        };
        let Some(details) = self.person_details(whom).cloned() else {
            self.say(NOT_READ, cx);
            return None;
        };
        Some((panel, whom, details))
    }

    /// The state of the focused person view.
    fn person_view(&mut self) -> Option<&mut View> {
        let key = self.focused_person()?;
        self.person.views.get_mut(&key)
    }

    /// `person::Refresh` and `CheckDevices`: asks the homeserver again.
    pub(super) fn refresh_person(&mut self, devices: bool, cx: &mut Context<'_, Self>) {
        let Some((_, whom, details)) = self.chosen_person(cx) else {
            return;
        };
        let (cause, running) = if devices {
            if !details.devices_askable {
                self.say(
                    "Refused: this account keeps their list of devices up to date",
                    cx,
                );
                return;
            }
            (Cause::KeysAsked, details.devices_asked)
        } else {
            (Cause::Refreshed, details.profile_asked)
        };
        if running == Asked::Running {
            self.say("Refused: the homeserver has not answered yet", cx);
        } else if self.ask_person(whom, cause) {
            self.status = None;
            cx.notify();
        } else {
            self.say("Refused: the account has stopped", cx);
        }
    }

    /// `person::CopyId`: puts the person's user ID on the clipboard.
    pub(super) fn copy_person_id(&mut self, cx: &mut Context<'_, Self>) {
        if let Some((_, (account, _), details)) = self.chosen_person(cx) {
            let copied = clipboard::copy(&details.user_id, self.origin(account).as_ref(), cx);
            self.status = Some(StatusLine::copied("User ID", copied));
            cx.notify();
        }
    }

    /// `person::ViewPicture`: shows the picture in the media viewer, or
    /// loads it where it was held back or did not load.
    pub(super) fn view_person_picture(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, (account, person), details)) = self.chosen_person(cx) else {
            return;
        };
        let loads = details
            .picture
            .is_some_and(|picture| self.previews.insist((account, person.room, picture)));
        if loads {
            // The banner is their wish too: both are the profile's pictures.
            if let Some(banner) = details.banner {
                self.previews.insist((account, person.room, banner));
            }
            self.status = None;
            self.data_revision += 1;
            cx.notify();
        } else if let Some(whole) = details.whole {
            self.open_picture(panel, (account, person.room), whole, window, cx);
        } else {
            self.say("Refused: the person has no picture", cx);
        }
    }

    /// `person::LoadBanner`: loads the banner where it was held back or did
    /// not load.
    pub(super) fn load_person_banner(&mut self, cx: &mut Context<'_, Self>) {
        let Some((_, (account, person), details)) = self.chosen_person(cx) else {
            return;
        };
        let loads = details
            .banner
            .is_some_and(|banner| self.previews.insist((account, person.room, banner)));
        if loads {
            self.status = None;
            self.data_revision += 1;
            cx.notify();
        } else {
            self.say("Refused: no banner waits to be loaded", cx);
        }
    }

    /// The picture of the person panel `panel` shows, for the media viewer.
    pub(super) fn person_picture(&self, panel: PanelId) -> Option<(Whom, &PersonDetails)> {
        let PanelKind::Person(account, person) = self.panel_kind(panel) else {
            return None;
        };
        let whom = (account, person);
        Some((whom, self.person_details(whom)?))
    }

    /// `person::ToggleFields`, `ToggleDevices` and `ToggleRooms`.
    pub(super) fn toggle_person(&mut self, part: Part, cx: &mut Context<'_, Self>) {
        let Some(view) = self.person_view() else {
            return self.say(NOT_HERE, cx);
        };
        let open = match part {
            Part::Fields => &mut view.fields,
            Part::Devices => &mut view.devices,
            Part::Rooms => &mut view.rooms,
        };
        *open = !*open;
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// The rooms person view `panel` draws, in order.
    fn drawn_rooms<'a>(&self, key: (u64, Whom), details: &'a PersonDetails) -> &'a [MutualRoom] {
        let all = self.person.views.get(&key).is_some_and(|view| view.rooms);
        let most = if all { usize::MAX } else { FIRST };
        details.mutual.get(..most).unwrap_or(&details.mutual)
    }

    /// The selected room among those drawn.
    fn selected_mutual(&self, key: (u64, Whom), details: &PersonDetails) -> Option<usize> {
        let selected = self.person.views.get(&key)?.selected?;
        self.drawn_rooms(key, details)
            .iter()
            .position(|r| r.room == selected)
    }

    /// `person::SelectNextRoom` and `SelectPreviousRoom`.
    pub(super) fn step_mutual(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let Some((panel, whom, details)) = self.chosen_person(cx) else {
            return;
        };
        let key = (panel, whom);
        let drawn = self.drawn_rooms(key, &details);
        let at = self
            .selected_mutual(key, &details)
            .and_then(|at| u32::try_from(at).ok());
        let next = u32::try_from(drawn.len())
            .ok()
            .and_then(|len| move_selection(at, len, step))
            .and_then(|at| drawn.get(usize::try_from(at).ok()?))
            .map(|room| room.room);
        let Some(next) = next else {
            return self.say("Refused: no room is listed", cx);
        };
        if let Some(view) = self.person.views.get_mut(&key) {
            view.selected = Some(next);
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// `person::OpenRoom`: opens a room both are in, through the panel's
    /// account.
    pub(super) fn open_mutual(
        &mut self,
        room: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((panel, whom, details)) = self.chosen_person(cx) else {
            return;
        };
        let room = match room {
            Some(room) => details.mutual.iter().map(|r| r.room).find(|r| r.0 == room),
            None => self
                .selected_mutual((panel, whom), &details)
                .and_then(|at| details.mutual.get(at))
                .map(|r| r.room),
        };
        match room {
            Some(room) => self.open_room(whom.0, room, OpenKind::Target, window, cx),
            None => self.say("Refused: no room selected", cx),
        }
    }

    /// What `person::OpenRoom` would open is there.
    pub(super) fn mutual_selected(&self) -> bool {
        self.focused_person().is_some_and(|key| {
            self.person_details(key.1)
                .is_some_and(|details| self.selected_mutual(key, details).is_some())
        })
    }

    /// Whether person view `panel` asks about a new direct chat.
    pub(super) fn person_chat_asking(&self, panel: u64) -> bool {
        self.person
            .views
            .iter()
            .any(|((p, _), view)| *p == panel && matches!(view.chat, Chat::Asking(_)))
    }

    /// What `show` makes of the question view `key` asks about a new direct
    /// chat, given what it says of an account of the user's own.
    fn person_chat_ask<T>(
        &self,
        key: (u64, Whom),
        show: impl FnOnce(Option<OwnAsked>) -> T,
    ) -> Option<T> {
        match self.person.views.get(&key)?.chat {
            Chat::Asking(own) => Some(show(own)),
            Chat::None | Chat::Starting => None,
        }
    }

    /// `person::Message`: opens the direct chat the account has with the
    /// person, or asks before one is created.
    pub(super) fn message_person(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, whom, details)) = self.chosen_person(cx) else {
            return;
        };
        if details.own {
            return self.say("Refused: that is this account", cx);
        }
        match self.person.views.get(&(panel, whom)).map(|v| v.chat) {
            Some(Chat::Asking(_)) => return self.say(super::link_opener::LINK_WAITS, cx),
            Some(Chat::Starting) => return self.say(CHAT_STARTING, cx),
            Some(Chat::None) | None => {}
        }
        self.chat_with((panel, whom), Agreed::No, window, cx);
    }

    /// `person::StartChat`: answers the focused view's question yes.
    pub(super) fn start_person_chat(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let asked = self
            .focused_person()
            .filter(|key| self.person_chat_asking(key.0));
        let Some(key) = asked else {
            return self.say("Refused: no direct chat is offered here", cx);
        };
        let own = match self.person.views.get(&key).map(|v| v.chat) {
            Some(Chat::Asking(own)) => own,
            Some(Chat::None | Chat::Starting) | None => None,
        };
        self.set_chat(key, Chat::Starting);
        self.status = Some("Starting the direct chat".into());
        self.chat_with(key, Agreed::To(own), window, cx);
    }

    /// `person::CancelChat`: drops the focused view's question.
    pub(super) fn cancel_person_chat(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(key) = self.focused_person()
            && self.person_chat_asking(key.0)
        {
            self.set_chat(key, Chat::None);
            self.status = None;
            cx.notify();
        }
    }

    fn set_chat(&mut self, key: (u64, Whom), chat: Chat) {
        if let Some(view) = self.person.views.get_mut(&key) {
            view.chat = chat;
            self.data_revision += 1;
        }
    }

    /// Asks the account for its direct chat with the person of view `key`,
    /// and with `agreed` to make one: the user said yes, also about an
    /// account of their own where that was asked. The room it names opens while the
    /// view still has the focus: an answer that comes late takes nobody away
    /// from what they went on to.
    fn chat_with(
        &mut self,
        key: (u64, Whom),
        agreed: Agreed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (panel, (account, person)) = key;
        let member = person.user;
        let (done, answer) = chat_reply();
        let create = agreed != Agreed::No;
        let command = match agreed {
            Agreed::To(own) => MembersCommand::StartChat { member, own, done },
            Agreed::No => MembersCommand::OpenChat { member, done },
        };
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|m| m.handle.command(Command::Members(command)).is_ok());
        if !sent {
            self.set_chat(key, Chat::None);
            return self.say("Refused: the account has stopped", cx);
        }
        cx.notify();
        let at = self.panel_at(self.layout.focused_panel());
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                if create && this.shows(at) {
                    this.set_chat(key, Chat::None);
                }
                let here = this.shows(at) && this.focused_person() == Some(key);
                match outcome {
                    Ok(Ok(room)) if here => {
                        this.status = None;
                        this.open_room(account, room, OpenKind::Target, window, cx);
                    }
                    Ok(Ok(_)) if create => {
                        this.status = Some("The direct chat was started".into());
                    }
                    Ok(Err(ChatError::NoChat(own))) if here && (!create || own.is_some()) => {
                        // A report that opened meanwhile keeps the keys.
                        if this.report_snap(panel, cx).is_some() {
                            this.status = Some(super::link_opener::LINK_WAITS.into());
                        } else {
                            this.set_chat(key, Chat::Asking(own));
                            this.status = None;
                        }
                    }
                    Ok(Err(ChatError::NoChat(_))) if create => {
                        this.status = Some("No direct chat was started".into());
                    }
                    Ok(Ok(_) | Err(ChatError::NoChat(_))) => {}
                    Ok(Err(e)) => this.status = Some(format!("Refused: {e}").into()),
                    Err(_gone) => this.status = Some("Refused: the account has stopped".into()),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether person view `panel` may open the report dialog: on somebody
    /// else, while it asks nothing itself.
    pub(super) fn person_reportable(&self, panel: u64) -> bool {
        self.person.views.iter().any(|((p, whom), view)| {
            *p == panel
                && !matches!(view.chat, Chat::Asking(_))
                && self.person_details(*whom).is_some_and(|d| !d.own)
        })
    }

    /// `person::Verify`: asks the person to verify each other, and opens the
    /// account's verification panel, where the flow appears.
    pub(super) fn verify_person(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((_, (account, person), details)) = self.chosen_person(cx) else {
            return;
        };
        if details.own {
            return self.say("Refused: that is this account", cx);
        }
        self.ask_to_verify(account, person.user, window, cx);
    }

    /// What the focused person view offers, for the palette.
    pub(super) fn person_offers(&self) -> PersonOffers {
        let Some((key, details)) = self
            .focused_person()
            .and_then(|key| Some((key, self.person_details(key.1)?)))
        else {
            return PersonOffers::default();
        };
        PersonOffers {
            other: !details.own,
            picture: details.whole.is_some(),
            banner: details.banner.is_some_and(|banner| {
                let (_, (account, person)) = key;
                self.previews.waits((account, person.room, banner))
            }),
            devices_askable: details.devices_askable,
            fields: details
                .profile
                .as_ref()
                .is_some_and(|p| !p.others.is_empty()),
            many_devices: details.devices.len() > FIRST,
            many_rooms: details.mutual.len() > FIRST,
            rooms: !self.drawn_rooms(key, details).is_empty(),
        }
    }

    /// A person view's tab title.
    pub(super) fn person_title(&self, reader: Reader, account: usize, person: PersonIn) -> String {
        let name = self.person_name(account, person);
        let name = name.as_deref().unwrap_or("a person");
        self.accounts.get(account).map_or_else(
            || "Profile".to_owned(),
            // Not only a dash: the account's ID would read as the person's.
            |a| format!("Profile of {name} - {}", a.name(reader)),
        )
    }

    /// Draws a person view.
    pub(super) fn render_person(
        &self,
        panel: PanelId,
        account: usize,
        person: PersonIn,
        cx: &App,
    ) -> AnyElement {
        let p = panel.raw();
        let whom = (account, person);
        let key = (p, whom);
        let Some(details) = self.person_details(whom) else {
            let text = match self.person.people.get(&whom) {
                Some(Followed::Unknown) => "This account does not know this person here any more",
                _ => "Reading the profile",
            };
            return self
                .person_note(p, "state", text)
                .p(scaled(12.))
                .into_any_element();
        };
        let column = || div().w_full().max_w(scaled(WIDTH)).px(scaled(16.));
        let view = self.person.views.get(&key);
        let top = div()
            .w_full()
            .children(self.person_banner(p, whom, details))
            .child(
                column()
                    .pt(scaled(16.))
                    .flex()
                    .flex_col()
                    .gap(scaled(16.))
                    .child(self.person_head(p, whom, details))
                    .children(self.person_profile(p, details))
                    .child(self.person_ways(p, account, details, cx))
                    .children(self.person_chat_ask(key, |own| {
                        self.ask(
                            p,
                            &format!("kyubi.panel.{PERSON_VIEW}.{p}.chat"),
                            self.with_own_text(CHAT_ASK, account, own, Some(&details.user_id)),
                            vec![
                                Answer::strong(
                                    "start",
                                    "Start the chat".to_owned(),
                                    actions::StartChat,
                                ),
                                Answer::cancel(actions::CancelChat),
                            ],
                            &own.map_or_default(|_| self.own_ids(account, Some(&details.user_id))),
                        )
                    }))
                    .child(self.person_facts(p, whom, details))
                    .child(self.person_devices(p, details, view.is_some_and(|v| v.devices)))
                    .children(self.person_others(p, details, view.is_some_and(|v| v.fields)))
                    .children(self.mutual_head(p, details)),
            );
        let selected = self.selected_mutual(key, details);
        let drawn = self.drawn_rooms(key, details);
        let rooms = drawn.iter().enumerate().map(|(at, room)| {
            column().child(self.mutual_line(
                p,
                account,
                room,
                (at, drawn.len()),
                selected == Some(at),
            ))
        });
        let body = div()
            .id(SharedString::from(format!("person-{p}-body")))
            .pb(scaled(16.))
            .child(top)
            .children(rooms)
            .children((details.mutual.len() > FIRST).then(|| {
                let all = view.is_some_and(|v| v.rooms);
                column().pt(scaled(8.)).flex().child(self.info_button(
                    (PERSON_VIEW, p),
                    "all_rooms",
                    if all {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    if all {
                        "Show fewer rooms"
                    } else {
                        "Show all rooms"
                    },
                    Box::new(actions::ToggleRooms),
                ))
            }));
        let body = scrolled(
            format!("person-{p}-scroll"),
            div().flex_grow(1.).min_h_0(),
            body,
        )
        // The rooms stand after the one child of all the rest.
        .follow(selected.map(|at| at + 1));
        let body = match self.person.scroll_of(p, account, person) {
            Some(handle) => body.track(handle),
            None => body,
        };
        let room = self
            .accounts
            .get(account)
            .map_or_else(String::new, |a| a.room_name(person.room));
        div()
            .flex()
            .flex_col()
            .flex_grow(1.)
            .min_h_0()
            .child(body)
            .children(self.render_report(p, &room))
            .into_any_element()
    }

    /// A line that says how far something is.
    fn person_note(
        &self,
        p: u64,
        part: &str,
        text: impl Into<SharedString>,
    ) -> gpui::Stateful<Div> {
        let text = text.into();
        div()
            .id(SharedString::from(format!("person-{p}-{part}")))
            .role(Role::Status)
            .aria_label(text.clone())
            .accessibility_id(format!("kyubi.panel.{PERSON_VIEW}.{p}.{part}"))
            .text_size(scaled(12.))
            .text_color(self.tokens.text_muted)
            .child(text)
    }

    /// The heading of a part, with how many it lists.
    fn person_heading(&self, p: u64, part: &str, text: &'static str, count: Option<usize>) -> Div {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .pb(scaled(4.))
            .text_size(scaled(13.))
            .child(
                div()
                    .id(SharedString::from(format!("person-{p}-{part}")))
                    .role(Role::Heading)
                    .aria_label(match count {
                        Some(count) => format!("{text}, {count}"),
                        None => text.to_owned(),
                    })
                    .accessibility_id(format!("kyubi.panel.{PERSON_VIEW}.{p}.{part}"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text),
            )
            .children(count.map(|count| {
                div()
                    .text_color(self.tokens.text_muted)
                    .child(count.to_string())
            }))
    }

    /// The banner, over the whole width; a button that loads it where it was
    /// held back or did not load, and nothing while it is on its way.
    fn person_banner(
        &self,
        p: u64,
        (account, person): Whom,
        details: &PersonDetails,
    ) -> Option<Div> {
        let place = (account, person.room, details.banner?);
        let button = |words: &'static str| {
            div()
                .w_full()
                .max_w(scaled(WIDTH))
                .px(scaled(16.))
                .pt(scaled(12.))
                .flex()
                .child(
                    div()
                        .debug_selector(|| format!("person-{p}-load-banner"))
                        .child(self.info_button(
                            (PERSON_VIEW, p),
                            "banner",
                            Icon::Refresh,
                            words,
                            Box::new(actions::LoadBanner),
                        )),
                )
        };
        match self.previews.draw(place, self.frames) {
            Shown::Held => Some(button("Show the banner")),
            Shown::Failed => Some(button("The banner could not be loaded. Try again")),
            Shown::Picture(picture) => Some(
                div()
                    .debug_selector(|| format!("person-{p}-banner"))
                    .w_full()
                    .h(scaled(BANNER))
                    .child(pictured_later(picture, Cut::Square).size_full()),
            ),
            Shown::Loading | Shown::TooLarge => None,
        }
    }

    /// The picture beside the name and the user ID.
    fn person_head(&self, p: u64, (account, person): Whom, details: &PersonDetails) -> Div {
        let t = &self.tokens;
        let id = format!("kyubi.panel.{PERSON_VIEW}.{p}");
        let name = details.name.as_deref().map(plain_name);
        let label = name.clone().unwrap_or_else(|| UNNAMED_PERSON.to_owned());
        let shown = details.picture.map(|picture| {
            self.previews
                .draw((account, person.room, picture), self.frames)
        });
        let held = match &shown {
            Some(Shown::Held) => Some("Show the picture"),
            Some(Shown::Failed) => Some("The picture could not be loaded. Try again"),
            _ => None,
        };
        let face = match shown {
            Some(Shown::Picture(picture)) => div()
                .size(scaled(PICTURE))
                .child(pictured_later(picture, Cut::Round).size_full()),
            // The small one, or the initials, until the large one is here.
            _ => self.person_avatar(
                account,
                person.room,
                details.face,
                name.as_deref().unwrap_or(&details.user_id),
                PICTURE,
                Some(Element::TimelineAvatars),
            ),
        };
        let words = held.unwrap_or("Open the picture");
        let picture = div()
            .id(SharedString::from(format!("person-{p}-picture")))
            .debug_selector(|| format!("person-{p}-picture"))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(scaled(6.))
            .child(face);
        let picture = if details.whole.is_some() {
            picture
                .role(Role::Button)
                .aria_label(words)
                .cursor_pointer()
                .tooltip(self.key_tip(Words::say(words), Some(p), Box::new(actions::ViewPicture)))
                .pressable(
                    format!("{id}.picture"),
                    crate::a11y::click_handler(Some(p), Box::new(actions::ViewPicture)),
                )
                .children(held.map(|words| {
                    div()
                        .max_w(scaled(PICTURE))
                        .text_center()
                        .text_size(scaled(12.))
                        .text_color(t.text_muted)
                        .child(words)
                }))
                .into_any_element()
        } else {
            picture.into_any_element()
        };
        let colour = self
            .identity(Element::TimelineNames, details.face.seed)
            .unwrap_or(t.text);
        let profile = details.profile.as_deref();
        // The profile's own name, where the room shows another.
        let elsewhere = profile
            .and_then(|profile| profile.name.as_ref())
            .map(one_line)
            .filter(|own| name.as_ref().is_some_and(|name| name != own));
        let small = |part: &str, label: String, text: String| {
            div()
                .id(SharedString::from(format!("person-{p}-{part}")))
                .role(Role::Paragraph)
                .aria_label(label)
                .accessibility_id(format!("{id}.{part}"))
                .text_size(scaled(12.5))
                .text_color(t.text_muted)
                .child(crate::emoji::text(text))
        };
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(18.))
            .child(picture)
            .child(
                div()
                    .flex_1()
                    .min_w(scaled(220.))
                    .flex()
                    .flex_col()
                    .gap(scaled(4.))
                    .child(
                        div()
                            .id(SharedString::from(format!("person-{p}-name")))
                            .role(Role::Heading)
                            .aria_label(label)
                            .accessibility_id(format!("{id}.name"))
                            .text_size(scaled(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colour)
                            .child(match name {
                                Some(name) => crate::emoji::text(name).into_any_element(),
                                None => super::id_draw::name_or_id(&details.user_id, true)
                                    .into_any_element(),
                            }),
                    )
                    .children(elsewhere.map(|own| {
                        let text = format!("{own} in their profile");
                        small("profile_name", text.clone(), text)
                    }))
                    .children(profile.and_then(|p| p.pronouns.as_ref()).map(|pronouns| {
                        let text = one_line(pronouns);
                        small("pronouns", format!("Pronouns: {text}"), text)
                    }))
                    .child(self.info_name(
                        (PERSON_VIEW, p),
                        ("id", "User ID", "Copy the user ID"),
                        &details.user_id,
                        Box::new(actions::CopyId),
                    )),
            )
    }

    /// What the person says of themselves, or how far asking for it got.
    fn person_profile(&self, p: u64, details: &PersonDetails) -> Option<Div> {
        let t = &self.tokens;
        let id = format!("kyubi.panel.{PERSON_VIEW}.{p}");
        let note = match details.profile_asked {
            Asked::No => Some("The profile has not been asked for"),
            Asked::Running if details.profile.is_none() => Some("Loading the profile"),
            Asked::Missing => Some("Your homeserver gives no profile for this person"),
            Asked::Failed => Some("The profile could not be loaded"),
            Asked::Running | Asked::Answered => None,
        };
        let said = |part: &str, name: &str, text: String| {
            div()
                .id(SharedString::from(format!("person-{p}-{part}")))
                .role(Role::Paragraph)
                .aria_label(format!("{name}: {text}"))
                .accessibility_id(format!("{id}.{part}"))
                .text_size(scaled(13.))
                .line_height(scaled(19.))
        };
        let status = details.profile.as_deref().and_then(status_line);
        let bio = details
            .profile
            .as_deref()
            .and_then(|profile| profile.bio.as_ref())
            .map(shown_text);
        (note.is_some() || status.is_some() || bio.is_some()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(scaled(10.))
                .children(note.map(|note| self.person_note(p, "profile", note)))
                .children(status.map(|status| {
                    said("status", "Status", status.clone()).child(crate::emoji::text(status))
                }))
                .children(bio.map(|bio| {
                    said("bio", "About", bio.clone())
                        .p(scaled(12.))
                        .rounded(RADIUS_CONTROL)
                        .border_1()
                        .border_color(t.divider)
                        .bg(t.surface_raised)
                        .child(crate::emoji::text(bio))
                }))
        })
    }

    /// The ways on from the view.
    fn person_ways(&self, p: u64, account: usize, details: &PersonDetails, cx: &App) -> Div {
        let at = (PERSON_VIEW, p);
        let row = div().flex().flex_row().flex_wrap().gap(scaled(6.));
        let row = row.when(!details.own, |d| {
            d.child(self.info_button(
                at,
                "message",
                Icon::Chat,
                "Message",
                Box::new(actions::Message),
            ))
            .when(details.verified != Verified::Yes, |d| {
                d.child(self.info_button(
                    at,
                    "verify",
                    Icon::ShieldCheck,
                    "Verify",
                    Box::new(actions::Verify),
                ))
            })
        });
        let label = if details.profile_asked == Asked::No {
            "Load the profile"
        } else {
            "Refresh"
        };
        row.child(self.info_button(
            at,
            "refresh",
            Icon::Refresh,
            label,
            Box::new(actions::Refresh),
        ))
        .children(
            (!details.own)
                .then(|| self.person_report(account, cx))
                .flatten()
                .map(|report| self.info_button(at, "report", Icon::Report, "Report", report)),
        )
    }

    /// What the account knows of the person, a line each.
    fn person_facts(&self, p: u64, (account, person): Whom, details: &PersonDetails) -> Div {
        let room = self
            .accounts
            .get(account)
            .map_or_else(String::new, |a| a.room_name(person.room));
        let role = match details.role {
            Some((role, power)) => role_text(role, power),
            None => membership_text(details.membership).to_owned(),
        };
        let time = Self::person_time(details);
        div()
            .flex()
            .flex_col()
            .child(self.info_line(
                (PERSON_VIEW, p),
                "verification",
                "Verification",
                verified_text(details.verified, details.own, details.name.as_deref()),
            ))
            .child(self.info_line((PERSON_VIEW, p), "role", "Role", role))
            .child(self.info_line((PERSON_VIEW, p), "room", "In the room", room))
            .children(time.map(|time| self.info_line((PERSON_VIEW, p), "time", "Their time", time)))
    }

    /// The time it is for the person, where their profile says where they
    /// keep it.
    fn person_time(details: &PersonDetails) -> Option<String> {
        let zone = details.profile.as_ref()?.time_zone.as_ref()?;
        their_time(&zone.text, Timestamp::now(), &super::labels::system_zone())
    }

    /// The devices the account knows of.
    fn person_devices(&self, p: u64, details: &PersonDetails, all: bool) -> Div {
        let note = match details.devices_asked {
            Asked::Running => Some("Asking for the devices"),
            Asked::Failed | Asked::Missing => Some("The homeserver did not say which devices"),
            _ if details.devices.is_empty() => Some("This account knows of no device"),
            _ if !details.devices_followed => {
                Some("You share no encrypted room, so this list may be out of date")
            }
            Asked::No | Asked::Answered => None,
        };
        let most = if all { usize::MAX } else { FIRST };
        let drawn = details.devices.get(..most).unwrap_or(&details.devices);
        div()
            .flex()
            .flex_col()
            .child(self.person_heading(p, "devices", "Devices", Some(details.devices.len())))
            .children(note.map(|note| self.person_note(p, "devices_state", note).py(scaled(4.))))
            .children(
                drawn
                    .iter()
                    .enumerate()
                    .map(|(at, device)| self.device_line(p, at, device)),
            )
            .child(
                div()
                    .pt(scaled(8.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(6.))
                    .children((details.devices.len() > FIRST).then(|| {
                        self.info_button(
                            (PERSON_VIEW, p),
                            "all_devices",
                            if all {
                                Icon::ChevronDown
                            } else {
                                Icon::ChevronRight
                            },
                            if all {
                                "Show fewer devices"
                            } else {
                                "Show all devices"
                            },
                            Box::new(actions::ToggleDevices),
                        )
                    }))
                    .children(details.devices_askable.then(|| {
                        self.info_button(
                            (PERSON_VIEW, p),
                            "check_devices",
                            Icon::Key,
                            "Ask for the devices",
                            Box::new(actions::CheckDevices),
                        )
                    })),
            )
    }

    /// One device: its name, its ID, and whether it reads what the account
    /// sends. The ID is drawn, and in no label (D92).
    fn device_line(&self, p: u64, at: usize, device: &DeviceOf) -> AnyElement {
        let t = &self.tokens;
        let name = device.name.as_ref().map(one_line);
        let name = name.unwrap_or_else(|| "Device without a name".to_owned());
        let name = if device.this {
            format!("{name} (this device)")
        } else {
            name
        };
        let words = if device.this {
            "This is where you are"
        } else {
            reads_text(device.reads)
        };
        let good =
            device.this || matches!(device.reads, DeviceReads::Reads | DeviceReads::OnRequest);
        let (mark, ink) = if good {
            (Icon::Lock, t.success)
        } else {
            (Icon::ShieldWarning, t.warning)
        };
        div()
            .id(SharedString::from(format!("person-{p}-device-{at}")))
            .role(Role::Paragraph)
            .aria_label(format!("{name}: {words}"))
            .accessibility_id(format!("kyubi.panel.{PERSON_VIEW}.{p}.device.{at}"))
            .py(scaled(7.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .border_b_1()
            .border_color(t.divider)
            .child(icon(mark, 15.).text_color(ink))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(scaled(12.5))
                            .child(crate::emoji::text(name)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_x(scaled(10.))
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(words)
                            .child(
                                div()
                                    .font_family(MONO)
                                    .child(id_text(device.id.clone(), &[&device.id])),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The profile's fields kyubi does not know, folded behind one line.
    fn person_others(&self, p: u64, details: &PersonDetails, open: bool) -> Option<Div> {
        let t = &self.tokens;
        let others = &details.profile.as_deref()?.others;
        if others.is_empty() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(scaled(6.))
                .child(div().flex().child(self.info_button(
                    (PERSON_VIEW, p),
                    "fields",
                    if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    if open {
                        "Hide the other fields"
                    } else {
                        "Show the other fields"
                    },
                    Box::new(actions::ToggleFields),
                )))
                .children(
                    open.then_some(others)
                        .into_iter()
                        .flatten()
                        .enumerate()
                        .map(|(at, field)| {
                            // Which field it is, is drawn: a label may not carry
                            // what an app wrote there (D92).
                            div()
                                .id(SharedString::from(format!("person-{p}-field-{at}")))
                                .role(Role::Paragraph)
                                .aria_label("A profile field Kyubi does not know")
                                .accessibility_id(format!(
                                    "kyubi.panel.{PERSON_VIEW}.{p}.field.{at}"
                                ))
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap_x(scaled(10.))
                                .font_family(MONO)
                                .text_size(scaled(11.5))
                                .child(div().text_color(t.text_muted).child(one_line(&field.name)))
                                .child(
                                    div()
                                        .min_w_0()
                                        .child(crate::emoji::text(one_line(&field.value))),
                                )
                        }),
                ),
        )
    }

    /// The heading over the rooms both are in; none for the account's own
    /// user.
    fn mutual_head(&self, p: u64, details: &PersonDetails) -> Option<Div> {
        if details.own {
            return None;
        }
        let note = match details.mutual_asked {
            Asked::Running => Some("Asking for rooms this device has not read"),
            Asked::Failed => Some("The homeserver did not say which others there are"),
            _ if details.mutual.is_empty() => Some("No room that this account knows of"),
            // A restored view shows what the store has read so far (D441).
            Asked::No => Some("Those this device has read; there may be more"),
            _ => None,
        };
        Some(
            div()
                .child(self.person_heading(
                    p,
                    "rooms",
                    "Rooms you are both in",
                    Some(details.mutual.len()),
                ))
                .children(note.map(|note| self.person_note(p, "rooms_state", note).py(scaled(4.)))),
        )
    }

    /// One room both are in.
    fn mutual_line(
        &self,
        p: u64,
        account: usize,
        room: &MutualRoom,
        (at, of): (usize, usize),
        selected: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let name = if room.name.is_empty() {
            "A room without a name".to_owned()
        } else {
            plain_name(&room.name)
        };
        let open = actions::OpenRoom {
            room: Some(room.room.0),
        };
        div()
            .id(SharedString::from(format!(
                "person-{p}-room-{}",
                room.room.0
            )))
            .debug_selector(|| format!("person-{p}-room-{}", room.room.0))
            .role(Role::ListItem)
            .aria_label(name.clone())
            // The keys stay on the panel; a screen reader hears the room.
            .when(selected, StatefulInteractiveElement::aria_active_descendant)
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(of)
            .pressable(
                format!("kyubi.panel.{PERSON_VIEW}.{p}.room.{}", room.room.0),
                crate::a11y::click_handler(Some(p), Box::new(open)),
            )
            .cursor_pointer()
            .px(scaled(6.))
            .py(scaled(5.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .rounded(RADIUS_CONTROL)
            .when(selected, |d| d.bg(t.selection))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .child(self.room_avatar(
                account,
                room.room,
                room.face,
                &name,
                24.,
                Element::RoomListAvatar,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(scaled(12.5))
                    .child(crate::emoji::text(name)),
            )
            .into_any_element()
    }

    /// A person view's view model.
    pub(super) fn person_model(&self, panel: PanelId, cx: &App) -> Option<ModelSnap> {
        let PanelKind::Person(account, person) = self.panel_kind(panel) else {
            return None;
        };
        let model = self.accounts.get(account)?;
        let whom = (account, person);
        let key = (panel.raw(), whom);
        let held = self.person.people.get(&whom);
        let details = self.person_details(whom);
        let profile = details.and_then(|d| d.profile.as_deref());
        let view = self.person.views.get(&key);
        Some(ModelSnap::Person {
            account: account + 1,
            account_label: model.label.clone(),
            room: person.room.0,
            room_name: model.room_name(person.room),
            user: person.user.0,
            state: match held {
                Some(Followed::Read(_)) => "shown",
                Some(Followed::Unknown) => "unknown",
                Some(Followed::Asked(_)) | None => "loading",
            },
            own: details.is_some_and(|d| d.own),
            display_name: details.and_then(|d| d.name.clone()),
            picture: details
                .and_then(|d| d.picture)
                .map(|picture| self.previews.peek((account, person.room, picture))),
            banner: details
                .and_then(|d| d.banner)
                .map(|banner| self.previews.peek((account, person.room, banner))),
            verified: details.map(|d| d.verified.name()),
            membership: details.and_then(|d| d.membership).map(Membership::name),
            role: details.and_then(|d| d.role).map(|(role, _)| role.name()),
            profile: details.map(|d| d.profile_asked.name()),
            profile_name: profile.and_then(|f| f.name.as_ref()).map(shown_text),
            status: profile.and_then(status_line),
            pronouns: profile.and_then(|f| f.pronouns.as_ref()).map(shown_text),
            bio: profile.and_then(|f| f.bio.as_ref()).map(shown_text),
            time: details.and_then(Self::person_time),
            other_fields: profile.map_or(0, |f| f.others.len()),
            fields_open: view.is_some_and(|v| v.fields),
            devices: details.map_or_else(Vec::new, |d| {
                d.devices
                    .iter()
                    .map(|device| PersonDeviceSnap {
                        name: device.name.as_ref().map(shown_text),
                        reads: reads_name(device.reads),
                        this: device.this,
                    })
                    .collect()
            }),
            devices_followed: details.is_some_and(|d| d.devices_followed),
            devices_asked: details.map(|d| d.devices_asked.name()),
            rooms: details.map_or_else(Vec::new, |d| {
                d.mutual
                    .iter()
                    .map(|room| PersonRoomSnap {
                        room: room.room.0,
                        name: room.name.clone(),
                    })
                    .collect()
            }),
            rooms_asked: details.map(|d| d.mutual_asked.name()),
            selected: details
                .and_then(|d| Some((d, self.selected_mutual(key, d)?)))
                .and_then(|(d, at)| d.mutual.get(at))
                .map(|room| room.room.0),
            chat: self.person_chat_ask((panel.raw(), (account, person)), |own| ChatAskSnap {
                member: person.user.0,
                text: self.with_own_text(CHAT_ASK, account, own, None).label,
            }),
            report: self.report_snap(panel.raw(), cx),
        })
    }
}

/// A part of a person view that opens and closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// The profile fields kyubi does not know.
    Fields,
    /// The devices after the first ones.
    Devices,
    /// The rooms after the first ones.
    Rooms,
}

/// What the focused person view offers.
#[derive(Clone, Copy, Debug, Default)]
#[expect(clippy::struct_excessive_bools, reason = "one for each offer")]
pub(super) struct PersonOffers {
    /// The person is not the account's own user.
    pub other: bool,
    /// They have a picture.
    pub picture: bool,
    /// Their banner was held back or did not load.
    pub banner: bool,
    /// Asking for the devices would ask something.
    pub devices_askable: bool,
    /// Their profile has fields kyubi does not know.
    pub fields: bool,
    /// They have more devices than are drawn at first.
    pub many_devices: bool,
    /// There are more rooms than are drawn at first.
    pub many_rooms: bool,
    /// A room is listed.
    pub rooms: bool,
}

#[cfg(test)]
impl PersonUi {
    /// The panels this keeps state for, for the workspace walk's check that
    /// each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![(
            "PersonUi.views",
            self.views.keys().map(|(panel, _)| *panel).collect(),
        )]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Somebody's time is said with the day where that is another one, and
    /// not at all for a zone nobody knows.
    #[test]
    fn a_time_names_the_day_where_it_differs() {
        let now = Timestamp::from_second(1_782_000_000).expect("a time");
        let clock = |zone, here: &TimeZone| their_time(zone, now, here);
        assert_eq!(clock("UTC", &TimeZone::UTC).as_deref(), Some("00:00"));
        assert_eq!(
            clock("Asia/Tokyo", &TimeZone::UTC).as_deref(),
            Some("09:00")
        );
        let west = TimeZone::fixed(jiff::tz::offset(-5));
        assert_eq!(
            clock("UTC", &west).as_deref(),
            Some("00:00, 2026-06-21"),
            "the day before there"
        );
        for unknown in ["", "Nowhere/None", "../../etc/passwd"] {
            assert_eq!(clock(unknown, &TimeZone::UTC), None, "{unknown:?}");
        }
    }

    /// A text that was cut says so, and one that stands in a line of its own
    /// forges no other line.
    #[test]
    fn a_cut_text_says_so() {
        let cut = |text: &str, cut| CutText {
            text: text.to_owned(),
            cut,
        };
        assert_eq!(shown_text(&cut("Hello", true)), "Hello…");
        assert_eq!(one_line(&cut("a\nb", false)), "a b");
    }
}
