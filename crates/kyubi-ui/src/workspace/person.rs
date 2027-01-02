// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The person view
//! ([D440 to D443](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Person](../../../../docs/ui-and-keyboard.md#person)):
//! a navigation panel of (account, room, user) that says who somebody is, as
//! the panel's own account knows them (D11): their picture and their
//! profile, whether they are verified, their devices and which of them can
//! read what the account sends. The rooms and the spaces they share are those
//! of every account of the profile (`shared_rooms.rs`, D442), each with the
//! person's role in it: the view belongs to no single room (D443). A device can
//! be blocked, for one account or for all that could reach it
//! (`device_blocks.rs`, D444).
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
use kyubi_core::device_trust::DeviceTrust;
use kyubi_core::layout::{
    AcctRef, Axis, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole, Side,
    SidePlace,
};
use kyubi_core::navigator::{Step, move_selection};
use kyubi_core::person::{BlockAct, Cause, DeviceReads, Trust, Unsent, next_account};
use kyubi_core::room_sidebar::SidebarList;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::device_blocks::act_name;
use kyubi_matrix::account::members::{ChatError, MembersCommand, Membership, Power, chat_reply};
use kyubi_matrix::account::person::{
    Asked, CutText, DeviceOf, PersonCommand, PersonDetails, PersonEvent, PersonIn, ProfileFields,
    Verified,
};
use kyubi_matrix::account::reach::OwnAsked;
use kyubi_matrix::account::rows::{RoomKey, UserKey};

use super::badges::Badged as _;
use super::device_blocks::{BlockAnswer, BlockAsk};
use super::identity::Element;
use super::key_tip::Words;
use super::labels::time_text;
use super::link_opener::Agreed;
use super::navigator_view::id_text;
use super::people::plain_name;
use super::previews::Shown;
use super::questions::Answer;
use super::shared_rooms::Shared;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{PanelKind, Workspace, device_mark};
use crate::a11y::Pressable as _;
use crate::accounts::{Reader, Text, UNNAMED_PERSON};
use crate::assets::Icon;
use crate::clipboard;
use crate::picture::{Cut, pictured_later};
use crate::scroll::scrolled;
use crate::snapshot::{ChatAskSnap, ModelSnap, PersonDeviceSnap, PersonRoomSnap};
use crate::theme::{Mark, OUTLINE, OnPage as _, RADIUS_CONTROL, fonts, mark_icon, scaled, spaced};
use crate::views::ViewKind;

/// Why a device of the user's own is not blocked.
const OWN_DEVICE: &str = "Refused: this is a device of your own, which you can sign out instead";

/// The view name in accessibility IDs and saved layouts.
pub(super) const PERSON_VIEW: &str = "person";

/// The side of the picture, in design pixels.
const PICTURE: f32 = 168.;
/// The height of the banner, in design pixels.
const BANNER: f32 = 150.;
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

    /// Open a room or a space you share with the person. With no arguments,
    /// the selected one, as the account its outlined badge names.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = person)]
    pub struct OpenRoom {
        /// The room's number, as the snapshot gives it.
        #[serde(default)]
        pub room: Option<u64>,
        /// The position of the account to open it as, from 1; the one its
        /// outlined badge names when absent.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Block a device of the person, so that it gets no key to what you send
    /// any more, or lift its block. It asks first. With no arguments, the
    /// selected device.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = person)]
    pub struct BlockDevice {
        /// The device's number, as the snapshot gives it.
        #[serde(default)]
        pub device: Option<u64>,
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
            /// Show every room and space you share, or only the first ones.
            ToggleRooms,
            /// Select the next room or space you share with the person.
            SelectNextRoom,
            /// Select the previous room or space you share with the person.
            SelectPreviousRoom,
            /// Have the selected room open as the next of your accounts that
            /// are in it.
            NextAccount,
            /// Open the direct chat with the person, asking first where
            /// there is none.
            Message,
            /// Create the direct chat the person view asks about.
            StartChat,
            /// Do not create the direct chat the person view asks about.
            CancelChat,
            /// Ask the person to verify each other.
            Verify,
            /// Select the person's next device.
            SelectNextDevice,
            /// Select the person's previous device.
            SelectPreviousDevice,
            /// Block all devices of the person, those they add later too, so
            /// that none gets a key to what you send any more, or lift the
            /// block of them all. It asks first.
            BlockPerson,
            /// Block what the person view asks about, a device or all of them,
            /// or lift the block, for the view's own account.
            BlockHere,
            /// The same for every account of yours it could be done for.
            BlockForAll,
            /// Do the reverse for your other accounts alone.
            BlockForOthers,
            /// Leave what the person view asks about as it is.
            CancelBlock,
        ]
    );
}

/// The question before a direct chat with somebody there is none with.
const CHAT_ASK: &str = "This account has no direct chat with this person. Start one? It creates \
                        a room and invites them.";
/// What the status line says while a direct chat is being created.
const CHAT_STARTING: &str = "Refused: a direct chat is being started from this panel";
/// What it says where the focused panel is no person view.
const NOT_HERE: &str = "Refused: go to a person's profile first";
/// Why an answer that the question does not have is none.
const NO_SUCH_ANSWER: &str = "Refused: the question has no such answer";
/// What it says before the account answered.
const NOT_READ: &str = "Refused: the person is not read yet";

/// What the devices' heading says of a person who is blocked: not that all
/// their devices are, where the user let one in again (D1301).
fn blocked_note(details: &PersonDetails) -> &'static str {
    let blocked = |device: &DeviceOf| device.facts.trust == Trust::Blocked;
    if details.devices.iter().all(blocked) {
        BLOCKED_NOTE
    } else {
        "You block this person with the devices they add later too, but not each of these"
    }
}

/// What it says while none is let in.
const BLOCKED_NOTE: &str = "You block all devices of this person, those they add later too";

/// A followed person.
pub(super) enum Followed {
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
    /// The room or space the keys are on, by the window's number for it.
    selected: Option<u64>,
    /// The account the user chose for a room, by the room's number.
    chosen: HashMap<u64, usize>,
    /// The device the keys are on instead, by the window's number for it.
    device: Option<u64>,
    chat: Chat,
    /// The question about a device, while it waits.
    block: Option<BlockAsk>,
    /// The question about all devices of the person, in its place.
    block_all: Option<BlockAct>,
}

/// Whom a view shows: the account's index, and the person.
pub(super) type Whom = (usize, PersonIn);

/// The workspace's person views.
#[derive(Default)]
pub(super) struct PersonUi {
    /// The interned contexts: context key to person.
    contexts: HashMap<u64, Whom>,
    /// What each followed person is.
    pub(super) people: HashMap<Whom, Followed>,
    /// Whom the user opened since the last frame: the actor is told so, and
    /// told of any other view that it came back.
    pub(super) opened: HashSet<Whom>,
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
        DeviceReads::Blocked => "Blocked: it gets no key to what you send",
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

/// Whether a device can read, as the view says it: a block is said even where
/// nothing is sent to anybody just now.
const fn shown_reads(device: &DeviceOf) -> DeviceReads {
    match device.facts.trust {
        Trust::Blocked => DeviceReads::Blocked,
        _ => device.reads,
    }
}

/// What a line says of a device beside its name, for a person who is the
/// account's own user where `own`: who vouches for it (D1300), and whether it
/// reads what is sent. What the second says of the first is not said twice.
fn device_words(device: &DeviceOf, own: bool) -> Vec<&'static str> {
    let reads = shown_reads(device);
    let said = matches!(
        (device.trust, reads),
        (DeviceTrust::Blocked, DeviceReads::Blocked)
            | (DeviceTrust::NotSigned, DeviceReads::NotSigned)
    );
    let trust = (!said).then(|| device_mark::words(device.trust, own));
    let reads = if device.this {
        "This is where you are"
    } else {
        reads_text(reads)
    };
    trust.into_iter().chain([reads]).collect()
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

/// What the view says of somebody who is not a joined member of `room`, the
/// room it was opened from; nothing of anybody else (D443).
fn membership_text(membership: Option<Membership>, room: &str) -> Option<String> {
    match membership? {
        Membership::Joined => None,
        Membership::Invited => Some(format!("Invited to {room}")),
        Membership::Asking => Some(format!("Asking to join {room}")),
        Membership::Left => Some(format!("Not in {room} any more")),
        Membership::Banned => Some(format!("Banned from {room}")),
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
pub(super) fn one_line(cut: &CutText) -> String {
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
    /// person it shows, the member selected in it, who asks to join in the
    /// inbox's selected row, the sender of the invitation it shows, or the
    /// sender of the message selected in it.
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
            let (account, room) = self
                .members_of(id)
                .ok_or("Refused: select a member first")?;
            let user = self
                .selected_member(id.raw())
                .map(|m| m.user)
                .ok_or("Refused: select a member first")?;
            Ok((account, PersonIn { room, user }))
        } else if self.shows_history(id) {
            self.person_in_history(id.raw())
                .ok_or("Refused: select an entry first")
        } else if self.panel_kind(id) == PanelKind::View(ViewKind::Notifications) {
            let ((account, room), user) = self
                .asker_in_inbox()
                .ok_or("Refused: the selected row is of nobody who asks to join")?;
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

    /// Whom the focused panel shows, or has selected.
    pub(super) fn person_shown_or_chosen(&self) -> Result<Whom, &'static str> {
        self.person_at(None, None)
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
        let from = panel
            .and_then(|raw| self.panel_numbered(raw))
            .unwrap_or_else(|| self.layout.focused_panel());
        self.show_person(whom, from, right, window, cx);
    }

    /// Opens the view of `whom` from panel `from`, beside it with `right`: the
    /// user asked for it.
    pub(super) fn show_person(
        &mut self,
        whom: Whom,
        from: PanelId,
        right: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Ok(raw) = u32::try_from(whom.0 + 1) else {
            return;
        };
        let facts = PanelFacts {
            context: self.person_context(whom),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        // An invitation's page may have the person followed with no view.
        let viewed = self.person.views.keys().any(|(_, shown)| *shown == whom);
        let opened = if right {
            let kind = OpenKind::Beside(Axis::Horizontal, Side::After);
            self.edited(window, cx, |l| l.open(from, facts, kind))
                .is_some()
        } else {
            self.open_beside(from, facts, SidePlace::Beside, window, cx)
        };
        if !opened {
            return;
        }
        match self.person.people.get(&whom) {
            None => {
                self.person.opened.insert(whom);
            }
            // A view that came back with the layout asked nothing; one the
            // user opens asks now, read or not.
            Some(Followed::Asked(Cause::Restored)) => {
                self.ask_person(whom, Cause::Opened, cx);
                self.person
                    .people
                    .insert(whom, Followed::Asked(Cause::Opened));
            }
            Some(Followed::Read(details)) if !viewed || details.profile_asked == Asked::No => {
                self.ask_person(whom, Cause::Opened, cx);
                self.others_take_turns(whom, Cause::Opened, cx);
            }
            // The account may know them by now.
            Some(Followed::Unknown) => self.follow_person(whom, Cause::Opened, cx),
            Some(Followed::Asked(_) | Followed::Read(_)) => {}
        }
    }

    /// Sends `command` to `account`'s actor; `false` where it has stopped.
    pub(super) fn tell_person(&self, account: usize, command: PersonCommand) -> bool {
        self.accounts
            .get(account)
            .is_some_and(|m| m.handle.command(Command::Person(command)).is_ok())
    }

    /// Has the view's own account ask, at once: the user just pressed a key or
    /// a button for it. The others' turns keep their distance from it (D332).
    fn ask_person(&mut self, whom: Whom, cause: Cause, cx: &mut Context<'_, Self>) -> bool {
        let (account, person) = whom;
        self.note_turn(account, cx);
        self.tell_person(account, PersonCommand::Ask { person, cause })
    }

    /// Has the account follow `whom`, from the start.
    fn follow_person(&mut self, whom: Whom, cause: Cause, cx: &mut Context<'_, Self>) {
        let (account, person) = whom;
        if cause != Cause::Restored {
            self.note_turn(account, cx);
        }
        // A stopped actor answers nothing, and the view goes on waiting.
        let _stopped = self.tell_person(account, PersonCommand::Open { person, cause });
        self.person.people.insert(whom, Followed::Asked(cause));
    }

    /// Forgets the people account `index` showed, which left the window, with
    /// their profiles and devices, and what it knew of those other accounts
    /// show.
    pub(super) fn forget_person_account(&mut self, index: usize) {
        self.person.people.retain(|whom, _| whom.0 != index);
        self.person.opened.retain(|whom| whom.0 != index);
        self.person.views.retain(|(_, whom), _| whom.0 != index);
        self.forget_looks_of(index);
        self.forget_blocks_of(index);
    }

    /// Has account `index`'s actor, which is another than before, follow the
    /// people shown of it and those it is looked through for. It reads its
    /// own store and asks the homeserver for nothing.
    pub(super) fn people_again(&self, index: usize) {
        for (account, person) in self.person.people.keys().filter(|whom| whom.0 == index) {
            let open = PersonCommand::Open {
                person: *person,
                cause: Cause::Restored,
            };
            let _sent = self.tell_person(*account, open);
        }
        for who in self.looked_at_through(index) {
            let _sent = self.tell_person(index, PersonCommand::Look { who });
        }
    }

    /// Follows everybody a person view shows and everybody whose invitation
    /// a page shows, and stops following those none shows any more. For a
    /// page nothing is asked of a homeserver (D282).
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
        // An invitation's page says what the accounts share with its sender.
        let shown: HashSet<Whom> = open
            .iter()
            .map(|(_, whom)| *whom)
            .chain(self.invitation_senders())
            .collect();
        self.person.views.retain(|key, _| open.contains(key));
        for key in &open {
            self.person.views.entry(*key).or_default();
        }
        let gone: Vec<Whom> = self
            .person
            .people
            .keys()
            .filter(|whom| !shown.contains(*whom))
            .copied()
            .collect();
        for whom in gone {
            self.person.people.remove(&whom);
            // A stopped actor follows nobody any more.
            let _stopped = self.tell_person(whom.0, PersonCommand::Close { person: whom.1 });
        }
        for whom in shown {
            if self.person.people.contains_key(&whom) {
                continue;
            }
            let cause = if self.person.opened.contains(&whom) {
                Cause::Opened
            } else {
                Cause::Restored
            };
            self.follow_person(whom, cause, cx);
        }
        self.person.opened.clear();
        self.reconcile_looks();
        self.reconcile_blocks();
        self.reconcile_clock(cx);
    }

    /// Draws the window each minute while a view shows somebody's time, and
    /// never otherwise.
    fn reconcile_clock(&mut self, cx: &mut Context<'_, Self>) {
        let mut viewed = self.person.views.keys().map(|(_, whom)| *whom);
        let ticks = viewed.any(|whom| match self.person.people.get(&whom) {
            Some(Followed::Read(details)) => details
                .profile
                .as_ref()
                .is_some_and(|p| p.time_zone.is_some()),
            Some(Followed::Asked(_) | Followed::Unknown) | None => false,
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
        let (person, details) = match event {
            PersonEvent::Read { person, details } => (person, details),
            PersonEvent::Looked { who, seen } => {
                self.person_looked(account, who, seen);
                return cx.notify();
            }
            PersonEvent::Block { of, id, said } => {
                return self.block_said(account, (of, id, said), cx);
            }
        };
        let whom = (account, person);
        let Some(held) = self.person.people.get_mut(&whom) else {
            return;
        };
        if let Some(details) = &details {
            self.blocks.number(details);
        }
        let asked = details.as_ref().map(|details| details.devices_asked);
        let before = std::mem::replace(held, details.map_or(Followed::Unknown, Followed::Read));
        self.reconcile_looks();
        self.share(whom);
        // Only now is it known who the other accounts are asked about, and
        // which devices have no name.
        if matches!(before, Followed::Asked(Cause::Opened)) {
            self.others_take_turns(whom, Cause::Opened, cx);
        }
        let ran = matches!(&before, Followed::Read(d) if d.devices_asked == Asked::Running);
        if ran && self.keys_answered(whom, asked) {
            self.others_take_turns(whom, Cause::KeysAsked, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// What the account knows of `whom`, once its actor said.
    pub(super) fn person_details(&self, whom: Whom) -> Option<&PersonDetails> {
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
        } else if details.profile_asked == Asked::No {
            // "Load the profile", in a view that came back with the layout:
            // what opening it would have done.
            (Cause::Opened, Asked::No)
        } else {
            (Cause::Refreshed, details.profile_asked)
        };
        if running == Asked::Running {
            self.say("Refused: the homeserver has not answered yet", cx);
        } else if self.ask_person(whom, cause, cx) {
            if devices {
                self.await_keys(whom);
            } else {
                self.others_take_turns(whom, cause, cx);
            }
            self.status = None;
            cx.notify();
        } else {
            self.say("Refused: the account is not connected", cx);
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

    /// The rooms and then the spaces person view `key` draws, in order, and
    /// how many of them are rooms.
    fn drawn_shared(&self, key: (u64, Whom)) -> (Vec<&Shared>, usize) {
        let Some(with) = self.shared_with(key.1) else {
            return (Vec::new(), 0);
        };
        let all = self.person.views.get(&key).is_some_and(|view| view.rooms);
        let most = if all { usize::MAX } else { FIRST };
        let rooms = with.rooms.iter().take(most);
        let drawn: Vec<&Shared> = rooms.chain(with.spaces.iter().take(most)).collect();
        (drawn, with.rooms.len().min(most))
    }

    /// The selected room or space among those drawn.
    fn selected_mutual(&self, key: (u64, Whom)) -> Option<usize> {
        let selected = self.person.views.get(&key)?.selected?;
        let (drawn, _) = self.drawn_shared(key);
        drawn.iter().position(|shared| shared.number == selected)
    }

    /// The account `shared` opens as from person view `key`.
    fn mutual_opens_as(&self, key: (u64, Whom), shared: &Shared) -> usize {
        let view = self.person.views.get(&key);
        shared.opens_as(view.and_then(|v| v.chosen.get(&shared.number).copied()))
    }

    /// `person::SelectNextRoom` and `SelectPreviousRoom`.
    pub(super) fn step_mutual(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let Some((panel, whom, _)) = self.chosen_person(cx) else {
            return;
        };
        let key = (panel, whom);
        let (drawn, _) = self.drawn_shared(key);
        let at = self
            .selected_mutual(key)
            .and_then(|at| u32::try_from(at).ok());
        let next = u32::try_from(drawn.len())
            .ok()
            .and_then(|len| move_selection(at, len, step))
            .and_then(|at| drawn.get(usize::try_from(at).ok()?))
            .map(|shared| shared.number);
        let Some(next) = next else {
            return self.say("Refused: no room is listed", cx);
        };
        if let Some(view) = self.person.views.get_mut(&key) {
            view.selected = Some(next);
            view.device = None;
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// The devices person view `key` draws, each with the window's number for
    /// it.
    fn drawn_devices(&self, key: (u64, Whom)) -> Vec<(u64, &DeviceOf)> {
        let Some(details) = self.person_details(key.1) else {
            return Vec::new();
        };
        let all = self.person.views.get(&key).is_some_and(|view| view.devices);
        let most = if all { usize::MAX } else { FIRST };
        let drawn = details.devices.iter().take(most);
        drawn
            .map(|device| (self.blocks.number_of(details, device), device))
            .collect()
    }

    /// The selected device's place among those drawn.
    fn selected_device(&self, key: (u64, Whom)) -> Option<usize> {
        let selected = self.person.views.get(&key)?.device?;
        let mut drawn = self.drawn_devices(key).into_iter();
        drawn.position(|(number, _)| number == selected)
    }

    /// `person::SelectNextDevice` and `SelectPreviousDevice`.
    pub(super) fn step_device(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let Some((panel, whom, _)) = self.chosen_person(cx) else {
            return;
        };
        let key = (panel, whom);
        let drawn = self.drawn_devices(key);
        let at = self
            .selected_device(key)
            .and_then(|at| u32::try_from(at).ok());
        let next = u32::try_from(drawn.len())
            .ok()
            .and_then(|len| move_selection(at, len, step))
            .and_then(|at| drawn.get(usize::try_from(at).ok()?))
            .map(|(number, _)| *number);
        let Some(next) = next else {
            return self.say("Refused: no device is listed", cx);
        };
        self.select_device(key, next);
        self.status = None;
        cx.notify();
    }

    /// Puts the keys on device `number` of view `key`, and on no room.
    fn select_device(&mut self, key: (u64, Whom), number: u64) {
        if let Some(view) = self.person.views.get_mut(&key) {
            view.device = Some(number);
            view.selected = None;
            self.data_revision += 1;
        }
    }

    /// `person::BlockDevice`: asks whether to block the device numbered
    /// `device`, or the selected one, or to lift its block.
    pub(super) fn ask_to_block(&mut self, device: Option<u64>, cx: &mut Context<'_, Self>) {
        let Some((panel, whom, details)) = self.chosen_person(cx) else {
            return;
        };
        let key = (panel, whom);
        // A question of another kind keeps the keys. One about a device gives
        // way to this one.
        if self.person_chat_asking(panel) || self.report_snap(panel, cx).is_some() {
            return self.say(super::link_opener::LINK_WAITS, cx);
        }
        let device = device.or_else(|| self.person.views.get(&key)?.device);
        let found = device.and_then(|number| {
            let mut devices = details.devices.iter();
            let device = devices.find(|d| self.blocks.number_of(&details, d) == number)?;
            Some((number, device))
        });
        let Some((number, device)) = found else {
            return self.say("Refused: no device selected", cx);
        };
        let Some(ask) = self.block_ask(whom, &details, device) else {
            return self.say(OWN_DEVICE, cx);
        };
        self.select_device(key, number);
        if let Some(view) = self.person.views.get_mut(&key) {
            view.block = Some(ask);
            view.block_all = None;
        }
        self.status = None;
        cx.notify();
    }

    /// `person::BlockPerson`: asks whether to block all devices of the
    /// person, or to lift the block of them all.
    pub(super) fn ask_to_block_all(&mut self, cx: &mut Context<'_, Self>) {
        let Some((panel, whom, details)) = self.chosen_person(cx) else {
            return;
        };
        if self.person_chat_asking(panel) || self.report_snap(panel, cx).is_some() {
            return self.say(super::link_opener::LINK_WAITS, cx);
        }
        let Some(act) = self.block_all_act(&details) else {
            return self.say(
                if details.own || details.blocked.is_some() {
                    OWN_DEVICE
                } else {
                    "Refused: whether this person is blocked is not known"
                },
                cx,
            );
        };
        if let Some(view) = self.person.views.get_mut(&(panel, whom)) {
            view.block = None;
            view.block_all = Some(act);
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Answers the question about all devices of view `key`'s person. What
    /// was asked is done only while it is still what the button does.
    fn answer_block_all(&mut self, whom: Whom, act: BlockAct, cx: &mut Context<'_, Self>) {
        let now = self
            .person_details(whom)
            .and_then(|details| self.block_all_act(details));
        if now == Some(act) {
            self.status = None;
            self.block_all(whom, act, cx);
            self.data_revision += 1;
            cx.notify();
        } else {
            self.say("Refused: this has changed since you were asked", cx);
        }
    }

    /// Answers the focused view's question about a device.
    pub(super) fn answer_block(&mut self, answer: BlockAnswer, cx: &mut Context<'_, Self>) {
        let key = self.focused_person();
        let all = key.and_then(|key| {
            let view = self.person.views.get_mut(&key)?;
            let act = view.block_all?;
            if answer == BlockAnswer::Here {
                view.block_all = None;
            }
            Some((key.1, act))
        });
        if let Some((whom, act)) = all {
            return match answer {
                BlockAnswer::Here => self.answer_block_all(whom, act, cx),
                _ => self.say(NO_SUCH_ANSWER, cx),
            };
        }
        let ask = key.and_then(|key| {
            let ask = self.person.views.get_mut(&key)?.block.take()?;
            Some((key, ask))
        });
        let Some((key, ask)) = ask else {
            return self.say("Refused: this panel asks about no device", cx);
        };
        let (_, (account, _)) = key;
        if self.block_is_on_own(&ask, answer) {
            return self.say(OWN_DEVICE, cx);
        }
        if self.block_offers(account, &ask, answer) {
            self.block_answered(account, &ask, answer, cx);
            return;
        }
        if let Some(view) = self.person.views.get_mut(&key) {
            view.block = Some(ask);
        }
        self.say(NO_SUCH_ANSWER, cx);
    }

    /// `person::CancelBlock`: drops the focused view's question about a
    /// device.
    pub(super) fn cancel_block(&mut self, cx: &mut Context<'_, Self>) {
        if self
            .person_view()
            .is_some_and(|view| view.block.take().is_some() | view.block_all.take().is_some())
        {
            self.status = None;
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Whether person view `panel` asks about a device, or about all of them.
    pub(super) fn person_block_asking(&self, panel: u64) -> bool {
        let mut views = self.person.views.iter();
        views
            .any(|((p, _), view)| *p == panel && (view.block.is_some() || view.block_all.is_some()))
    }

    /// `person::NextAccount`: has the selected room open as the next of the
    /// accounts in it.
    pub(super) fn next_mutual_account(&mut self, cx: &mut Context<'_, Self>) {
        let Some((panel, whom, _)) = self.chosen_person(cx) else {
            return;
        };
        let key = (panel, whom);
        let next = self.selected_mutual(key).and_then(|at| {
            let (drawn, _) = self.drawn_shared(key);
            let shared = drawn.get(at)?;
            let now = self.mutual_opens_as(key, shared);
            let next = next_account(&shared.accounts(), now).filter(|next| *next != now);
            Some((shared.number, next))
        });
        match next {
            None => self.say("Refused: select a room first", cx),
            Some((_, None)) => self.say("Refused: no other account of yours is in it", cx),
            Some((number, Some(next))) => {
                if let Some(view) = self.person.views.get_mut(&key) {
                    view.chosen.insert(number, next);
                }
                self.status = None;
                self.data_revision += 1;
                cx.notify();
            }
        }
    }

    /// `person::OpenRoom`: opens a room or a space the person shares with an
    /// account of the profile, as the account at position `account`, or as
    /// the one its outlined badge names.
    pub(super) fn open_mutual(
        &mut self,
        (room, account): (Option<u64>, Option<usize>),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((panel, whom, _)) = self.chosen_person(cx) else {
            return;
        };
        let key = (panel, whom);
        let shared = match room {
            Some(room) => self.shared_with(whom).and_then(|with| {
                let mut all = with.rooms.iter().chain(&with.spaces);
                all.find(|shared| shared.number == room)
            }),
            None => self
                .selected_mutual(key)
                .and_then(|at| self.drawn_shared(key).0.get(at).copied()),
        };
        let Some(shared) = shared else {
            return self.say("Refused: select a room first", cx);
        };
        let account = match account {
            Some(place) => place.checked_sub(1),
            None => Some(self.mutual_opens_as(key, shared)),
        };
        let to = account.and_then(|account| {
            let seen = shared.seen_by(account)?;
            Some((account, seen.room, seen.space))
        });
        match to {
            Some(to) => self.open_shared(to, window, cx),
            None => self.say("Refused: that account is not in the room", cx),
        }
    }

    /// What `person::OpenRoom` would open is there.
    pub(super) fn mutual_selected(&self) -> bool {
        self.focused_person()
            .is_some_and(|key| self.selected_mutual(key).is_some())
    }

    /// `person::NextAccount` would change something.
    pub(super) fn mutual_has_others(&self) -> bool {
        self.focused_person().is_some_and(|key| {
            let (drawn, _) = self.drawn_shared(key);
            self.selected_mutual(key)
                .and_then(|at| drawn.get(at))
                .is_some_and(|shared| shared.ways.len() > 1)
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
        if self.person_block_asking(panel) {
            return self.say(super::link_opener::LINK_WAITS, cx);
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
            return self.say("Refused: the account is not connected", cx);
        }
        cx.notify();
        let at = self.panel_at(self.layout.focused_panel());
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                if create && this.shows(at) {
                    this.set_chat(key, Chat::None);
                }
                // A question about a device that opened meanwhile keeps the
                // keys and the view.
                let asked = this.person_block_asking(panel);
                if asked && !create {
                    this.status = Some(super::link_opener::LINK_WAITS.into());
                }
                let here = !asked && this.shows(at) && this.focused_person() == Some(key);
                match outcome {
                    Ok(Ok(room)) if here => {
                        this.status = None;
                        this.show_room_later(account, room, window, cx);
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
                    Err(_gone) => {
                        this.status = Some("Refused: the account is not connected".into());
                    }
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
                && view.block.is_none()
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
        self.ask_to_verify(account, person.user, None, window, cx);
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
            many_rooms: self.many_shared(key.1),
            rooms: !self.drawn_shared(key).0.is_empty(),
            devices: !details.devices.is_empty(),
            blocks: self.selected_device(key).is_some_and(|at| {
                let device = self.drawn_devices(key).get(at).map(|(_, device)| *device);
                device.is_some_and(|device| self.block_act(details, device).is_some())
            }),
            blocks_all: self.block_all_act(details).is_some(),
            asks_all: self.block_offered(key, BlockAnswer::All),
            asks_others: self.block_offered(key, BlockAnswer::Others),
        }
    }

    /// Whether view `key` asks about a device, with the answer `answer`.
    fn block_offered(&self, key: (u64, Whom), answer: BlockAnswer) -> bool {
        let ask = self.person.views.get(&key).and_then(|v| v.block.as_ref());
        ask.is_some_and(|ask| self.block_offers(key.1.0, ask, answer))
    }

    /// Whether more rooms or spaces are shared than are drawn at first.
    fn many_shared(&self, whom: Whom) -> bool {
        self.shared_with(whom)
            .is_some_and(|with| with.rooms.len() > FIRST || with.spaces.len() > FIRST)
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
        let column = || div().w_full().on_page(self.page_width).px(scaled(16.));
        let view = self.person.views.get(&key);
        let top = div()
            .w_full()
            .children(self.person_banner(p, whom, details))
            .child(
                column()
                    .pt(spaced(16.))
                    .flex()
                    .flex_col()
                    .gap(scaled(16.))
                    .child(self.person_head(p, whom, details))
                    .children(self.person_profile(p, details))
                    .child(self.person_ways(p, (account, person.room), details, cx))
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
                    .child(self.devices_head(p, whom, details)),
            );
        // The devices and the question about one stand after `top`, what
        // follows them after those, and the rooms last, each a child of the
        // body, so that the one the keys are on can be brought into view.
        let (devices, mut follow) = self.device_lines(key, details);
        let after = devices.len() + 1;
        let mut children: Vec<Div> = devices
            .into_iter()
            .map(|line| column().child(line))
            .collect();
        children.push(
            column()
                .flex()
                .flex_col()
                .gap(scaled(16.))
                .child(self.devices_foot(p, details, view.is_some_and(|v| v.devices)))
                .children(self.person_others(p, details, view.is_some_and(|v| v.fields)))
                .children(self.mutual_head(p, whom, details, cx)),
        );
        let selected = self.selected_mutual(key);
        let (drawn, rooms) = self.drawn_shared(key);
        let name = details.name.as_deref().map(plain_name);
        let line = |(at, shared): (usize, &Shared)| {
            let place = if at < rooms {
                (at, rooms)
            } else {
                (at - rooms, drawn.len() - rooms)
            };
            let number = shared.number;
            column().child(self.shared_line(
                (PERSON_VIEW, p),
                shared,
                name.as_deref(),
                place,
                (
                    selected == Some(at),
                    self.mutual_opens_as(key, shared),
                    whom.0,
                ),
                |account| {
                    Box::new(actions::OpenRoom {
                        room: Some(number),
                        account,
                    })
                },
            ))
        };
        let mut lines: Vec<Div> = drawn.iter().copied().enumerate().map(line).collect();
        let spaces = self.shared_with(whom).map_or(0, |with| with.spaces.len());
        if spaces > 0 {
            let head = self.person_heading(p, "spaces", "Spaces you share", Some(spaces));
            lines.insert(rooms, column().pt(spaced(16.)).child(head));
        }
        // The spaces stand after their heading.
        if let Some(at) = selected {
            follow = Some(after + if at < rooms { at + 1 } else { at + 2 });
        }
        children.append(&mut lines);
        let body = div()
            .id(SharedString::from(format!("person-{p}-body")))
            .pb(spaced(16.))
            .child(top)
            .children(children)
            .children(self.many_shared(whom).then(|| {
                let all = view.is_some_and(|v| v.rooms);
                column().pt(spaced(8.)).flex().child(self.info_button(
                    (PERSON_VIEW, p),
                    "all_rooms",
                    if all {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    match (all, spaces > FIRST) {
                        (true, _) => "Show fewer rooms",
                        (false, false) => "Show all rooms",
                        (false, true) => "Show all rooms and spaces",
                    },
                    Box::new(actions::ToggleRooms),
                ))
            }));
        let body = scrolled(
            format!("person-{p}-scroll"),
            div().flex_grow(1.).min_h_0(),
            body,
        )
        .follow(follow);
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
        self.person_status(p, part, text.clone()).child(text)
    }

    /// The same without its words, of which a screen reader hears `label`.
    fn person_status(&self, p: u64, part: &str, label: SharedString) -> gpui::Stateful<Div> {
        div()
            .id(SharedString::from(format!("person-{p}-{part}")))
            .role(Role::Status)
            .aria_label(label)
            .accessibility_id(format!("kyubi.panel.{PERSON_VIEW}.{p}.{part}"))
            .text_size(scaled(12.))
            .text_color(self.tokens.text_muted)
    }

    /// The heading of a part, with how many it lists.
    fn person_heading(&self, p: u64, part: &str, text: &'static str, count: Option<usize>) -> Div {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .pb(spaced(4.))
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
                .on_page(self.page_width)
                .px(scaled(16.))
                .pt(spaced(12.))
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
            Shown::Loading | Shown::TooLarge | Shown::Updated => None,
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
            _ => self.sender_face(
                account,
                person.room,
                details.face,
                name.as_deref().unwrap_or(&details.user_id),
                PICTURE,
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
                .key_tipped(self.badge_tip(
                    Words::say(words),
                    Some(p),
                    Box::new(actions::ViewPicture),
                ))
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
            Asked::No => Some("The profile is not loaded yet"),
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
                        .border(OUTLINE)
                        .border_color(t.divider)
                        .bg(t.surface_raised)
                        .child(crate::emoji::text(bio))
                }))
        })
    }

    /// The ways on from the view.
    fn person_ways(
        &self,
        p: u64,
        (account, room): (usize, RoomKey),
        details: &PersonDetails,
        cx: &App,
    ) -> Div {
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
        let shares = !details.own
            && details.membership == Some(Membership::Joined)
            && self.has_keys_to_share(account, room);
        let row = row.when(shares, |d| {
            d.child(self.info_button(
                at,
                "share_history",
                Icon::Key,
                "Share older messages",
                Box::new(super::share_history::actions::Open),
            ))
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
        .child(self.info_button(
            at,
            "map",
            Icon::Globe,
            "Show in network map",
            Box::new(super::network_map::actions::ShowPerson),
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
        let membership = membership_text(details.membership, &room);
        let time = Self::person_time(details);
        let through = self
            .accounts
            .get(account)
            .filter(|_| self.several_accounts())
            .map(|model| {
                let ids: Vec<&str> = model.drawn_id().into_iter().collect();
                let drawn = id_text(model.name(Reader::Eye).to_owned(), &ids);
                let said = model.name(Reader::Tree);
                self.info_line_of(
                    (PERSON_VIEW, p),
                    "account",
                    ("Trust and actions through", said),
                    drawn,
                )
            });
        div()
            .flex()
            .flex_col()
            .child(self.info_line(
                (PERSON_VIEW, p),
                "verification",
                "Verification",
                verified_text(details.verified, details.own, details.name.as_deref()),
            ))
            .children(through)
            .children(
                membership
                    .map(|text| self.info_line((PERSON_VIEW, p), "membership", "Membership", text)),
            )
            .children(time.map(|time| self.info_line((PERSON_VIEW, p), "time", "Their time", time)))
    }

    /// The time it is for the person, where their profile says where they
    /// keep it.
    fn person_time(details: &PersonDetails) -> Option<String> {
        let zone = details.profile.as_ref()?.time_zone.as_ref()?;
        their_time(&zone.text, Timestamp::now(), &super::labels::system_zone())
    }

    /// The heading over the devices, and what is being done about them.
    fn devices_head(&self, p: u64, whom: Whom, details: &PersonDetails) -> Div {
        let note = match details.devices_asked {
            Asked::Running => Some("Asking for the devices"),
            Asked::Failed | Asked::Missing => Some("The homeserver did not say which devices"),
            _ if details.devices.is_empty() => Some("This account knows of no device"),
            _ if !details.devices_followed => {
                Some("You share no encrypted room, so this list may be out of date")
            }
            Asked::No | Asked::Answered => None,
        };
        let names = self.names_note(whom, details).map(|(text, account)| {
            let ids: Vec<&str> = self
                .accounts
                .get(account)
                .and_then(|model| model.drawn_id())
                .into_iter()
                .collect();
            let Text { drawn, label } = text;
            self.person_status(p, "device_names", label.into())
                .py(spaced(4.))
                .child(id_text(drawn, &ids))
        });
        div()
            .flex()
            .flex_col()
            .child(self.person_heading(p, "devices", "Devices", Some(details.devices.len())))
            .children(note.map(|note| self.person_note(p, "devices_state", note).py(spaced(4.))))
            .children((details.blocked == Some(true)).then(|| {
                self.person_note(p, "blocked", blocked_note(details))
                    .py(spaced(4.))
            }))
            .children(names)
    }

    /// The devices view `key` draws, the question about one of them after it,
    /// and which child of the view's body the keys are on: these stand after
    /// its first one.
    fn device_lines(
        &self,
        key: (u64, Whom),
        details: &PersonDetails,
    ) -> (Vec<AnyElement>, Option<usize>) {
        let (p, whom) = key;
        let selected = self.selected_device(key);
        let ask = self.person.views.get(&key).and_then(|v| v.block.as_ref());
        let mut lines = Vec::new();
        let mut follow = None;
        let mut asked = false;
        for (at, (number, device)) in self.drawn_devices(key).into_iter().enumerate() {
            let on = selected == Some(at);
            lines.push(self.device_line(p, whom, details, (at, number, device), on));
            if on {
                follow = Some(lines.len());
            }
            if let Some(ask) = ask.filter(|ask| ask.is_about(details, device)) {
                lines.push(self.draw_block_ask(p, whom, details, ask));
                follow = Some(lines.len());
                asked = true;
            }
        }
        // Of a device that is not drawn, or not listed any more.
        if let Some(ask) = ask.filter(|_| !asked) {
            lines.push(self.draw_block_ask(p, whom, details, ask));
            follow = Some(lines.len());
        }
        if let Some(act) = self.person.views.get(&key).and_then(|v| v.block_all) {
            lines.push(self.draw_block_all(p, whom, details, act));
            follow = Some(lines.len());
        }
        (lines, follow)
    }

    /// The buttons under the devices.
    fn devices_foot(&self, p: u64, details: &PersonDetails, all: bool) -> Div {
        div()
            .pt(spaced(8.))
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
            }))
            .children(self.block_all_act(details).map(|act| {
                self.info_button(
                    (PERSON_VIEW, p),
                    "block_person",
                    Icon::ShieldWarning,
                    match act {
                        BlockAct::Set => "Block all devices",
                        BlockAct::Lift => "Unblock all devices",
                    },
                    Box::new(actions::BlockPerson),
                )
            }))
    }

    /// One device: its name, its ID, who vouches for it, whether it reads what
    /// the account sends and which accounts block it, and the button that blocks it. The ID is
    /// drawn, and in no label (D92).
    fn device_line(
        &self,
        p: u64,
        whom: Whom,
        details: &PersonDetails,
        (at, number, device): (usize, u64, &DeviceOf),
        selected: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let name = self.device_name(whom, device).map(|(name, _)| name);
        let name = name.unwrap_or_else(|| "Device without a name".to_owned());
        let name = if device.this {
            format!("{name} (this device)")
        } else {
            name
        };
        let name_of_button = name.clone();
        let words = device_words(device, details.own);
        let notes = self.block_notes(whom, details, device);
        let mut said = vec![format!("{name}: {}", words.join(". "))];
        said.extend(notes.iter().map(|(note, _)| note.label.clone()));
        let (mark, ink): (Icon, Mark) = device_mark::mark(device.trust);
        div()
            .id(SharedString::from(format!("person-{p}-device-{at}")))
            .debug_selector(|| format!("person-{p}-device-{number}"))
            .role(Role::Paragraph)
            .aria_label(said.join(". "))
            .accessibility_id(format!("kyubi.panel.{PERSON_VIEW}.{p}.device.{at}"))
            // The keys stay on the panel; a screen reader hears the device.
            .when(selected, StatefulInteractiveElement::aria_active_descendant)
            .when(selected, |d| d.bg(t.selection))
            .px(scaled(6.))
            .py(spaced(7.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .border_b(OUTLINE)
            .border_color(t.divider)
            .child(
                div()
                    .flex_none()
                    .debug_selector(|| device_mark::selector(at, (mark, ink)))
                    .child(if selected {
                        mark_icon(t, mark, 15., ink, &[t.selection])
                    } else {
                        mark_icon(t, mark, 15., ink, &t.grounds())
                    }),
            )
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
                            .children(words)
                            .child(
                                div()
                                    .font_family(fonts::code())
                                    .child(id_text(device.id.clone(), &[&device.id])),
                            ),
                    )
                    .children(notes.into_iter().map(|(note, accounts)| {
                        div()
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(id_text(note.drawn, &self.drawn_ids(accounts)))
                    })),
            )
            .children(
                self.block_act(details, device)
                    .map(|act| self.block_button(p, (at, number), &name_of_button, act)),
            )
            .into_any_element()
    }

    /// The button that blocks a device called `name`, or lifts its block.
    fn block_button(
        &self,
        p: u64,
        (at, number): (usize, u64),
        name: &str,
        act: BlockAct,
    ) -> AnyElement {
        let t = &self.tokens;
        let (words, tip) = match act {
            BlockAct::Set => ("Block", "Block this device"),
            BlockAct::Lift => ("Unblock", "Lift the block of this device"),
        };
        let action = actions::BlockDevice {
            device: Some(number),
        };
        // The key works on the selected device, wherever the button is.
        let tip = self.key_tip(
            Words::say(tip),
            Some(p),
            Box::new(actions::BlockDevice::default()),
        );
        div()
            .id(SharedString::from(format!("person-{p}-block-{number}")))
            .debug_selector(|| format!("person-{p}-block-{number}"))
            .role(Role::Button)
            .aria_label(format!("{words} {name}"))
            .tooltip(tip)
            .pressable(
                format!("kyubi.panel.{PERSON_VIEW}.{p}.device.{at}.block"),
                crate::a11y::click_handler(Some(p), Box::new(action)),
            )
            .cursor_pointer()
            .flex_none()
            .px(scaled(8.))
            .py(spaced(3.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .hover(|d| d.border_color(t.border))
            .text_size(scaled(12.))
            .text_color(t.text_muted)
            .child(words)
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
                                .font_family(fonts::code())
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

    /// The heading over the shared rooms, and how far asking for them got;
    /// none for the account's own user.
    fn mutual_head(&self, p: u64, whom: Whom, details: &PersonDetails, cx: &App) -> Option<Div> {
        if details.own {
            return None;
        }
        let note = self.rooms_note(whom, details, cx);
        let count = self.shared_with(whom).map_or(0, |with| with.rooms.len());
        Some(
            div()
                .child(self.person_heading(p, "rooms", "Rooms you share", Some(count)))
                .children(note.map(|note| self.person_note(p, "rooms_state", note).py(spaced(4.)))),
        )
    }

    /// A shared room or space of person view `key`, for a snapshot.
    fn shared_snap(&self, key: (u64, Whom), shared: &Shared, name: Option<&str>) -> PersonRoomSnap {
        let role = shared.role();
        PersonRoomSnap {
            room: shared.number,
            name: shared.name(),
            account: self.mutual_opens_as(key, shared) + 1,
            accounts: shared.accounts().iter().map(|at| at + 1).collect(),
            nick: shared.nick(name),
            role: role.map(|there| there.role.name()),
            power: role.and_then(|there| match there.power {
                Power::Creator => None,
                Power::Level(level) => Some(level),
            }),
        }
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
        let name = details.and_then(|d| d.name.as_deref()).map(plain_name);
        let list = |shared: &[Shared]| -> Vec<PersonRoomSnap> {
            let snap = |shared| self.shared_snap(key, shared, name.as_deref());
            shared.iter().map(snap).collect()
        };
        let with = self.shared_with(whom);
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
                    .map(|device| {
                        let (blocking, block_failed) = self.block_parts(d, device);
                        PersonDeviceSnap {
                            device: self.blocks.number_of(d, device),
                            name: self.device_name(whom, device).map(|(name, _)| name),
                            trust: device_mark::name(device.trust),
                            reads: reads_name(shown_reads(device)),
                            this: device.this,
                            button: self.block_act(d, device).map(act_name),
                            blocked_by: self.blockers(whom, d, device),
                            blocking,
                            block_failed,
                        }
                    })
                    .collect()
            }),
            blocked: details.and_then(|d| d.blocked),
            block_button: details.and_then(|d| self.block_all_act(d)).map(act_name),
            devices_followed: details.is_some_and(|d| d.devices_followed),
            devices_asked: details.map(|d| d.devices_asked.name()),
            names_through: details
                .and_then(|d| self.names_through(whom, d))
                .map(|account| account + 1),
            rooms: with.map_or_else(Vec::new, |with| list(&with.rooms)),
            spaces: with.map_or_else(Vec::new, |with| list(&with.spaces)),
            rooms_asked: details.map(|d| d.mutual_asked.name()),
            rooms_note: details
                .filter(|d| !d.own)
                .and_then(|d| self.rooms_note(whom, d, cx)),
            selected: self
                .selected_mutual(key)
                .and_then(|at| self.drawn_shared(key).0.get(at).map(|s| s.number)),
            chat: self.person_chat_ask((panel.raw(), (account, person)), |own| ChatAskSnap {
                member: person.user.0,
                text: self.with_own_text(CHAT_ASK, account, own, None).label,
            }),
            report: self.report_snap(panel.raw(), cx),
            device: self
                .selected_device(key)
                .and_then(|at| self.drawn_devices(key).get(at).map(|(number, _)| *number)),
            block: details
                .zip(view.and_then(|v| v.block.as_ref()))
                .map(|(details, ask)| self.block_ask_snap(whom, details, ask))
                .or_else(|| {
                    let (details, act) = details.zip(view.and_then(|v| v.block_all))?;
                    Some(crate::snapshot::BlockAskSnap {
                        device: None,
                        act: act_name(act),
                        all: vec![account + 1],
                        others: Vec::new(),
                        text: self.block_all_words(whom, details, act).label,
                    })
                }),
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
    /// A device is listed.
    pub devices: bool,
    /// The selected device has a button that blocks it or lifts its block.
    pub blocks: bool,
    /// All their devices can be blocked, or the block of them all lifted.
    pub blocks_all: bool,
    /// The question about a device has an answer for all accounts.
    pub asks_all: bool,
    /// It has one for the others alone.
    pub asks_others: bool,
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
