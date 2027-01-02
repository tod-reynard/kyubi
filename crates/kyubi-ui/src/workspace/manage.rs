// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Manage view: what a room or a space is set to, which everyone in it
//! sees ([D471, D472](../../../../docs/architecture.md#decision-records)).
//!
//! `manage::Open` (`space o e`) opens it for the room in focus, through the
//! panel's account; `manage::OpenSpace` for the space the navigator shows.
//! The account's actor follows the room while a Manage view shows it
//! (`ModerationCommand::Follow`), so an edit of another administrator is
//! seen here as it arrives. Kyubi's own settings of a room are private and
//! are not here.
//!
//! The view is a list of lines, one for each thing that can be set, in
//! sections. `j` and `k` select a line, `h` and `l` choose the previous or
//! next value, `enter` edits or toggles it, `x` takes an entry off the
//! server list, keeps a server out or takes an address or the picture away,
//! `p` chooses a picture, and `u` takes the line's change back.
//! By mouse each value is a control of its own.
//!
//! A change waits, marked where it was made, until `manage::Save`
//! (`secondary-s`) hands all of them to the account. The actor first says
//! what each would do, sending nothing: a refusal is written at the foot,
//! and what the core asks about first is asked in one question. Only then
//! are they sent, each on top of what the homeserver holds at that moment.
//! What was not done stays as a change. `manage::Discard` drops them all.
//!
//! Which server a list lets in is the core's answer
//! (`Servers::lets_in`, `Servers::edited`), for the list as edited so far.
//!
//! Server names and addresses are identifiers: they are drawn, and are in no label,
//! snapshot, accessibility ID or log (D92).

use std::cell::Cell;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement, Role, ScrollHandle,
    Subscription, Window,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState, TextareaState};
use kyubi_core::addresses::Stands;
use kyubi_core::layout::{AcctRef, ContextKey, PanelAccounts, PanelFacts, PanelRole};
use kyubi_core::membership::JoinRule;
use kyubi_core::moderation::server_acl::EntryFault;
use kyubi_core::moderation::{EditRefusal, History, LevelRefusal, Warning};
use kyubi_core::navigator::Step;
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::moderation::{Failure, ModerationCommand, ModerationEvent, Stopper};
use kyubi_matrix::account::read_only::HeldBack;
use kyubi_matrix::account::room_addresses::{AddressFault, AddressRefusal, AddressesEdit, Edited};
use kyubi_matrix::account::room_admin::{
    EditAnswer, EditKind, LevelChange, LevelName, Levels, Question, RoomAdmin, RoomChange,
    RoomEdit, Servers, ServersEdit, entry_of, fault_of,
};
use kyubi_matrix::account::rows::{RoomKey, may_hold_spoiler};

use super::acting::{ROLES, counted};
use super::create_join::ENCRYPTED_STATE;
use super::manage_picture::{PictureChange, value as picture_value};
use super::moderation_history::HistoryPage;
use super::people::listed;
use super::room_commands::SPOILER_TOO_LONG;
use super::several::Side;
use super::status::StatusLine;
use super::tasks::job::{Job, Ready, next_answers};
use super::tasks::{About, What, failed_item};
use super::upgrade::{self, Upgrading};
use super::{PanelKind, Workspace, move_in};
use crate::accounts::Reader;
use crate::edit_source::topic_draft;
use crate::features::account_switch;
use crate::snapshot::{ManageLineSnap, ModelSnap};

/// The view name in accessibility IDs and saved windows, and its key
/// context.
pub(super) const MANAGE_VIEW: &str = "manage";

/// The Manage view's actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers and a path"
    )]

    gpui::actions!(
        manage,
        [
            /// Open what the room in focus is set to: its name, who can
            /// join and read it, its permissions and its servers.
            Open,
            /// Open what the space the navigator shows is set to.
            OpenSpace,
            /// Select the next line.
            SelectNext,
            /// Select the previous line.
            SelectPrev,
            /// Select the first line of the next section.
            NextSection,
            /// Select the first line of the previous section.
            PrevSection,
            /// Choose the next value of the selected line.
            NextValue,
            /// Choose the previous value of the selected line.
            PrevValue,
            /// Edit the selected line: go into its field, or turn it on or
            /// off.
            Edit,
            /// Go back from a field to the lines.
            LeaveField,
            /// Give the selected permission the power level typed.
            SetNumber,
            /// Keep out the server typed, or every server the pattern typed
            /// matches.
            ShutOut,
            /// Let in the server typed, or every server the pattern typed
            /// matches.
            LetIn,
            /// Take the selected entry off the server list, or put it back;
            /// keep the selected server out, or let it in again; take the
            /// selected address or picture away.
            TakeOff,
            /// Give the room the address typed.
            AddAddress,
            /// Take the change of the selected line back.
            Revert,
            /// Save every change made here.
            Save,
            /// Drop every change made here.
            Discard,
            /// Save although the question warns of it.
            Confirm,
            /// Close the question and go on editing; while the changes go
            /// out, stop the rest.
            Cancel,
            /// Read the room again.
            Refresh,
            /// Send the room's encrypted name, topic and other settings
            /// again, for people who have no key to them.
            ResendState,
        ]
    );

    /// Select a line of the focused Manage view by its place, from 0.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = manage)]
    pub struct Select {
        /// The line's place.
        pub line: usize,
    }

    /// Choose a value of a line of the focused Manage view: what a click on
    /// it does.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = manage)]
    pub struct Choose {
        /// The line's place, from 0.
        pub line: usize,
        /// The value's place among the line's, from 0. Of an address, the
        /// place after the last takes it away or keeps it again.
        pub value: usize,
    }

    /// Choose a picture for the room or space of the focused Manage view:
    /// the platform's file dialog asks for it, or `path` names it (how
    /// `kyubi-ctl` chooses one). It waits there until the changes are saved.
    #[derive(
        Clone, PartialEq, Eq, Debug, Default, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = manage)]
    pub struct SetPicture {
        /// The file; none asks the platform's file dialog.
        #[serde(default)]
        pub path: Option<String>,
    }
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(
        |this, _: &actions::Open, w, cx| match this.ticked_to_set() {
            Some((account, rooms)) => match rooms.as_slice() {
                [] => this.refuse("Refused: you are in none of the selected rooms", cx),
                [room] => this.open_manage(account, *room, w, cx),
                _ => this.open_several(account, rooms, Side::Everyone, w, cx),
            },
            None => match this.room_acted_on() {
                Some((account, room)) => this.open_manage(account, room, w, cx),
                None => this.refuse("Refused: go to a room first", cx),
            },
        },
    ))
    .on_action(
        cx.listener(|this, _: &actions::OpenSpace, w, cx| match this.nav.tab {
            Tab::Space(space) => this.open_manage(this.nav.account, space, w, cx),
            _ => this.refuse("Refused: choose a space in the navigator", cx),
        }),
    )
    .on_action(cx.listener(|this, _: &actions::SelectNext, _, cx| {
        this.step_line(Step::Next, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::SelectPrev, _, cx| {
        this.step_line(Step::Prev, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::NextSection, _, cx| {
        this.step_section(true, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::PrevSection, _, cx| {
        this.step_section(false, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::Select, _, cx| {
        if !this.select_deed(a.line, cx) {
            this.select_line(a.line, cx);
        }
    }))
    .on_action(cx.listener(|this, a: &actions::Choose, w, cx| {
        this.select_line(a.line, cx);
        this.choose_value(a.value, w, cx);
    }))
    .on_action(cx.listener(|this, a: &actions::SetPicture, w, cx| {
        this.set_picture(a.path.clone(), w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::NextValue, w, cx| {
        this.step_value(Step::Next, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::PrevValue, w, cx| {
        this.step_value(Step::Prev, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Edit, w, cx| {
        this.edit_line(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::LeaveField, w, cx| {
        this.leave_manage_field(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::SetNumber, w, cx| {
        this.set_number(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::ShutOut, w, cx| {
        this.add_entry(Half::Deny, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::LetIn, w, cx| {
        this.add_entry(Half::Allow, w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::TakeOff, _, cx| {
        this.take_off(cx);
    }))
    .on_action(cx.listener(|this, _: &actions::AddAddress, w, cx| {
        this.add_address(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Revert, w, cx| {
        this.revert_line(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Save, w, cx| {
        this.save_manage(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Discard, w, cx| {
        this.discard_manage(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Confirm, w, cx| {
        this.confirm_manage(w, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Cancel, w, cx| {
        this.cancel_manage(w, cx);
    }))
    .on_action(cx.listener(
        |this, _: &actions::ResendState, w, cx| match this.managed() {
            Some((_, account, room)) if this.manage_offers(cx).resend => {
                this.resend_state((account, room), None, w, cx);
            }
            _ => this.refuse("Refused: this room's name and topic are not encrypted", cx),
        },
    ))
    .on_action(cx.listener(|this, _: &actions::Refresh, _, cx| {
        if this.refresh_history(cx) {
            return;
        }
        if let Some((_, account, room)) = this.managed() {
            this.follow_manage(account, room);
            cx.notify();
        }
    }))
}

/// Which half of a server access list an entry is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Half {
    Allow,
    Deny,
}

/// The view's sections, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Section {
    Overview,
    Access,
    Addresses,
    Permissions,
    Servers,
}

impl Section {
    pub(super) const fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Access => "Access",
            Self::Addresses => "Addresses",
            Self::Permissions => "Permissions",
            Self::Servers => "Servers",
        }
    }
}

/// One thing the view sets, a line of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Line {
    Picture,
    Name,
    Topic,
    Encrypt,
    /// Encryption of the name, the topic and the rest of the state.
    EncryptState,
    /// The version, with the upgrade to a newer one.
    Version,
    Join,
    History,
    Listed,
    /// The field for a new address.
    NewAddress,
    /// An address, also one that an edit takes away.
    Address(String),
    Level(LevelName),
    /// The field for a new entry of the server access list.
    NewEntry,
    /// A server with members in the room, by its place in the actor's list.
    Server(usize),
    /// An entry of the list, also one that an edit takes off it.
    Entry(Half, String),
    /// Whether servers named by an IP address are let in.
    IpLiterals,
    /// Whether the rooms of the space get the changes of the list too.
    Rooms,
}

impl Line {
    pub(super) const fn section(&self) -> Section {
        match self {
            Self::Picture
            | Self::Name
            | Self::Topic
            | Self::Encrypt
            | Self::EncryptState
            | Self::Version => Section::Overview,
            Self::Join | Self::History | Self::Listed => Section::Access,
            Self::NewAddress | Self::Address(_) => Section::Addresses,
            Self::Level(_) => Section::Permissions,
            Self::NewEntry | Self::Server(_) | Self::Entry(..) | Self::IpLiterals | Self::Rooms => {
                Section::Servers
            }
        }
    }

    /// What an edit of it is.
    pub(super) const fn kind(&self) -> EditKind {
        match self {
            Self::Picture => EditKind::Picture,
            Self::Name => EditKind::Name,
            Self::Topic => EditKind::Topic,
            Self::Encrypt => EditKind::Encrypt,
            Self::EncryptState => EditKind::EncryptState,
            Self::Version => EditKind::Upgrade,
            Self::Join => EditKind::Join,
            Self::History => EditKind::History,
            Self::Listed => EditKind::Listed,
            Self::NewAddress | Self::Address(_) => EditKind::Addresses,
            Self::Level(_) => EditKind::Levels,
            Self::NewEntry | Self::Server(_) | Self::Entry(..) | Self::IpLiterals | Self::Rooms => {
                EditKind::Servers
            }
        }
    }

    /// Its name in accessibility IDs and snapshots, which holds nothing
    /// another person wrote: an address, a server, an entry and a permission
    /// kyubi has no words for go by their place `at`.
    pub(super) fn id(&self, at: usize) -> String {
        match self {
            Self::Picture => "picture".to_owned(),
            Self::Name => "name".to_owned(),
            Self::Topic => "topic".to_owned(),
            Self::Encrypt => "encrypt".to_owned(),
            Self::EncryptState => "encrypt_state".to_owned(),
            Self::Version => "version".to_owned(),
            Self::Join => "join".to_owned(),
            Self::History => "history".to_owned(),
            Self::Listed => "listed".to_owned(),
            Self::NewAddress => "new_address".to_owned(),
            Self::Address(_) => format!("address.{at}"),
            Self::Level(name) => match level_id(name) {
                Some(id) => format!("level.{id}"),
                None => format!("level.{at}"),
            },
            Self::NewEntry => "new_entry".to_owned(),
            Self::Server(_) => format!("server.{at}"),
            Self::Entry(..) => format!("entry.{at}"),
            Self::IpLiterals => "ip_literals".to_owned(),
            Self::Rooms => "space_rooms".to_owned(),
        }
    }
}

/// The event types with words of their own: the type, its part of an ID,
/// what it lets someone do, and whether a space has it too.
const EVENTS: [(&str, &str, &str, bool); 13] = [
    ("m.reaction", "react", "React to messages", false),
    ("m.room.pinned_events", "pin", "Pin messages", false),
    ("m.call.member", "call", "Start and join calls", false),
    (
        "m.space.child",
        "space_rooms",
        "Add and remove rooms of the space",
        true,
    ),
    ("m.room.name", "name", "Change the name", true),
    ("m.room.topic", "topic", "Change the topic", true),
    ("m.room.avatar", "avatar", "Change the picture", true),
    (
        "m.room.canonical_alias",
        "address",
        "Change the addresses",
        true,
    ),
    ("m.room.join_rules", "join", "Change who can join", true),
    (
        "m.room.history_visibility",
        "history",
        "Change who can read earlier messages",
        true,
    ),
    (
        "m.room.server_acl",
        "servers",
        "Change which servers take part",
        true,
    ),
    (
        "m.room.power_levels",
        "levels",
        "Change permissions and roles",
        true,
    ),
    (
        "m.room.tombstone",
        "upgrade",
        "Upgrade to a new version",
        true,
    ),
];

/// Those with words of their own that are listed only where the room gives
/// them a level: the type, its part of an ID, and what it lets someone do.
const RARER: [(&str, &str, &str); 7] = [
    ("m.room.encryption", "encryption", "Turn on encryption"),
    (
        "m.room.guest_access",
        "guests",
        "Change whether guests can join",
    ),
    ("m.sticker", "sticker", "Send stickers"),
    ("org.matrix.msc3381.poll.start", "poll", "Start polls"),
    ("org.matrix.msc3381.poll.response", "vote", "Vote in polls"),
    ("org.matrix.msc3381.poll.end", "poll_end", "End polls"),
    (
        "im.vector.modular.widgets",
        "widgets",
        "Add and remove widgets",
    ),
];

/// The words for an event type: its part of an ID, and what it lets
/// someone do.
fn event_words(kind: &str) -> Option<(&'static str, &'static str)> {
    EVENTS
        .iter()
        .map(|(event, id, text, _)| (*event, *id, *text))
        .chain(RARER)
        .find(|(event, ..)| *event == kind)
        .map(|(_, id, text)| (id, text))
}

pub(super) fn level_id(name: &LevelName) -> Option<&'static str> {
    Some(match name {
        LevelName::UsersDefault => "everyone",
        LevelName::EventsDefault => "send",
        LevelName::StateDefault => "settings",
        LevelName::Invite => "invite",
        LevelName::Kick => "remove",
        LevelName::Ban => "ban",
        LevelName::Redact => "delete",
        LevelName::NotifyRoom => "notify",
        LevelName::Event(kind) => event_words(kind)?.0,
    })
}

/// What a permission lets someone do; for one kyubi has no words for, the
/// event's type, which the room's administrators wrote.
pub(super) fn level_text(name: &LevelName) -> String {
    match name {
        LevelName::UsersDefault => "Power level of everyone",
        LevelName::EventsDefault => "Send messages",
        LevelName::StateDefault => "Change any other setting",
        LevelName::Invite => "Invite people",
        LevelName::Kick => "Remove people",
        LevelName::Ban => "Ban people",
        LevelName::Redact => "Delete other people's messages",
        LevelName::NotifyRoom => "Notify everyone with @room",
        LevelName::Event(kind) => {
            return event_words(kind).map_or_else(|| kind.clone(), |(_, text)| text.to_owned());
        }
    }
    .to_owned()
}

/// Whether a permission is one kyubi has words for.
pub(super) fn level_known(name: &LevelName) -> bool {
    level_id(name).is_some()
}

/// The permissions shown, in order: about messages, about people, about the
/// room, those kyubi has no words for, and last what everyone starts with.
pub(super) fn level_names(space: bool, levels: &Levels) -> Vec<LevelName> {
    let event = |kind: &str| LevelName::Event(kind.to_owned());
    let mut names = Vec::new();
    if !space {
        names.extend([LevelName::EventsDefault, event("m.reaction")]);
        names.extend([LevelName::NotifyRoom, LevelName::Redact]);
        names.extend([event("m.room.pinned_events"), event("m.call.member")]);
    }
    names.extend([LevelName::Invite, LevelName::Kick, LevelName::Ban]);
    names.extend(
        EVENTS
            .iter()
            .skip(3)
            .filter(|(kind, ..)| space || *kind != "m.space.child")
            .map(|(kind, ..)| event(kind)),
    );
    names.push(LevelName::StateDefault);
    names.extend(
        levels
            .events
            .keys()
            .filter(|kind| !EVENTS.iter().any(|(known, ..)| known == kind))
            .map(|kind| LevelName::Event(kind.clone())),
    );
    names.push(LevelName::UsersDefault);
    names
}

/// Who has a power level, in words: the role of that level, or the number.
pub(super) fn who_has(level: i64, everyone: i64) -> String {
    if level <= everyone {
        return "Everyone".to_owned();
    }
    ROLES.iter().find(|(_, of)| *of == level).map_or_else(
        || format!("Power level {level}"),
        |(name, _)| format!("{name}s"),
    )
}

pub(super) const fn join_text(rule: JoinRule) -> &'static str {
    match rule {
        JoinRule::Public => "Anyone",
        JoinRule::Invite => "People who are invited",
        JoinRule::Knock => "People who are invited; others can ask",
        JoinRule::Restricted => "Members of its spaces, and people who are invited",
        JoinRule::KnockRestricted => {
            "Members of its spaces, and people who are invited; others can ask"
        }
        JoinRule::Private => "Nobody new",
        JoinRule::Other => "A rule Kyubi does not know",
    }
}

/// [`join_text`] with the rooms whose members a rule lets in by name, as the
/// user is to see before agreeing to it; `unknown` counts those the account
/// has no name for.
pub(super) fn let_in_text(rule: JoinRule, rooms: &[String], unknown: usize) -> String {
    let more = match rule {
        JoinRule::Restricted => "",
        JoinRule::KnockRestricted => "; others can ask",
        _ => return join_text(rule).to_owned(),
    };
    let mut named: Vec<String> = rooms.iter().take(LET_IN).cloned().collect();
    let others = rooms.len().saturating_sub(LET_IN);
    if others > 0 {
        named.push(counted(others, "more room", "more rooms"));
    }
    if unknown > 0 {
        named.push(counted(
            unknown,
            "room you are not in",
            "rooms you are not in",
        ));
    }
    if named.is_empty() {
        return join_text(rule).to_owned();
    }
    format!(
        "Members of {}, and people who are invited{more}",
        listed(&named)
    )
}

/// How many of the rooms a join rule lets in are named.
const LET_IN: usize = 4;

pub(super) const fn history_text(history: History) -> &'static str {
    match history {
        History::World => "Anyone, without joining",
        History::Shared => "Members, from the beginning",
        History::Invited => "Members, from when they were invited",
        History::Joined => "Members, from when they joined",
        History::Other => "A setting Kyubi does not know",
    }
}

pub(super) const HISTORIES: [History; 4] = [
    History::Shared,
    History::Invited,
    History::Joined,
    History::World,
];

/// How a server with members in the room stands with the list as edited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Standing {
    /// Whether the list shuts it out.
    pub(super) out: bool,
    /// Whether it is out only for the entry that is its name, so that one
    /// step lets it in again.
    pub(super) by_name: bool,
    /// Whether the list the room has shuts it out.
    was: bool,
}

/// How many addresses, entries of one half, and servers are lines at once.
/// More are found by typing a part of the name.
const SHOWN: usize = 60;

/// The changes that wait to be saved, beside what the fields hold.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Draft {
    pub(super) picture: Option<PictureChange>,
    pub(super) encrypt: bool,
    /// The name, the topic and the rest of the state, and the messages with
    /// them where they are not encrypted yet.
    pub(super) encrypt_state: bool,
    pub(super) join: Option<JoinRule>,
    pub(super) history: Option<History>,
    pub(super) listed: Option<bool>,
    pub(super) addresses: AddressesEdit,
    pub(super) levels: BTreeMap<LevelName, i64>,
    pub(super) servers: ServersEdit,
    /// Whether the rooms of the space get the server list's change too.
    pub(super) rooms: bool,
}

/// How far a save has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// The account is asked what each change would do.
    Checking,
    /// The user is asked first.
    Asked,
    /// The changes go out.
    Saving,
}

impl Stage {
    const fn name(self) -> &'static str {
        match self {
            Self::Checking => "checking",
            Self::Asked => "asked",
            Self::Saving => "saving",
        }
    }
}

/// A save under way.
pub(super) struct Saving {
    run: u64,
    pub(super) stage: Stage,
    /// The changes, each with its answer. A change of another room is one
    /// of the space's rooms.
    pub(super) changes: Vec<(RoomChange, Option<EditAnswer>)>,
    /// Ends a run that only asks what the changes would do.
    stopper: Option<Stopper>,
    /// The background task a save goes on as (`tasks.rs`).
    task: Option<u64>,
}

impl Saving {
    /// Stops a run that only asks what the changes would do: once nobody
    /// waits for it, the homeserver is asked no more. A save goes on.
    fn drop_check(&self) {
        if let Some(stopper) = &self.stopper {
            stopper.stop();
        }
    }

    /// What the user is asked, each question once.
    pub(super) fn questions(&self) -> impl Iterator<Item = (RoomKey, &Question)> {
        self.changes
            .iter()
            .filter_map(|(change, answer)| match answer {
                Some(EditAnswer::Asks(question)) => Some((change.room, question)),
                _ => None,
            })
    }

    /// The address the homeserver did not take.
    fn refused_address(&self) -> Option<&String> {
        self.changes.iter().find_map(|(_, answer)| match answer {
            Some(EditAnswer::Address(
                AddressRefusal::Taken(text) | AddressRefusal::Elsewhere(text),
            )) => Some(text),
            _ => None,
        })
    }

    /// Whether it asks before the state of a room is encrypted.
    pub(super) fn asks_for_state(&self) -> bool {
        self.changes.iter().any(|(change, answer)| {
            change.edit == RoomEdit::EncryptState && matches!(answer, Some(EditAnswer::Asks(_)))
        })
    }

    /// What it asks beside that.
    pub(super) fn other_questions(&self) -> impl Iterator<Item = (RoomKey, &Question)> {
        self.changes
            .iter()
            .filter_map(|(change, answer)| match answer {
                Some(EditAnswer::Asks(question)) if change.edit != RoomEdit::EncryptState => {
                    Some((change.room, question))
                }
                _ => None,
            })
    }
}

/// One Manage panel's own state.
pub(super) struct PanelState {
    /// The (account, room) it is of; a panel that goes on to another room
    /// starts afresh.
    at: (usize, RoomKey),
    /// The lines as they are drawn; made again when the room, the changes
    /// or the typed part of a server's name change.
    lines: Vec<Line>,
    /// The addresses as edited, made again with the lines: a room can name
    /// thousands.
    addresses: HashMap<String, Edited>,
    /// Whether they could not be read.
    addresses_unread: bool,
    /// How the shown servers stand, by their place in the actor's list.
    standing: HashMap<usize, Standing>,
    /// How many addresses are not among the lines, and how many entries and
    /// servers.
    pub(super) unlisted: Unlisted,
    pub(super) selected: usize,
    /// Whether the selection went there as the start of its section, whose
    /// heading is then brought to the top.
    pub(super) led: bool,
    pub(super) scroll: ScrollHandle,
    pub(super) name: Entity<InputState>,
    pub(super) topic: Entity<TextareaState>,
    pub(super) address: Entity<InputState>,
    pub(super) entry: Entity<InputState>,
    pub(super) number: Entity<InputState>,
    /// The permission whose number is being typed.
    pub(super) numbering: Option<LevelName>,
    /// Whether the room was read since the fields and the lines were made.
    stale: bool,
    /// What the name and the topic fields held once they were filled, which
    /// is not always what the room has: a field takes no line break.
    filled: Option<(String, String)>,
    /// Whether the topic's field gives all of its formatting again.
    pub(super) topic_whole: bool,
    /// Whether the keys go to the topic's field once the room was read.
    writes_topic: bool,
    pub(super) draft: Draft,
    /// The picture the account is cleaning, by its number.
    pub(super) cleaning: Option<u64>,
    /// What was saved and not heard back from the room yet: shown as it was
    /// saved, and no change any more.
    saved: Vec<EditKind>,
    pub(super) saving: Option<Saving>,
    /// The upgrade that is asked about or under way (`upgrade.rs`).
    pub(super) upgrading: Option<Upgrading>,
    /// What moderators did, while that is shown in place of the lines
    /// (`moderation_history.rs`).
    pub(super) history: Option<HistoryPage>,
    /// Why the last save did not do everything.
    pub(super) problems: Vec<String>,
    /// The panel's number, for what listens to the fields: another panel
    /// takes the state over when a preview is opened again (D960).
    panel: Rc<Cell<u64>>,
    _changes: [Subscription; 4],
}

/// A followed room as last read; `None` until the actor said.
type Read = Option<Result<Box<RoomAdmin>, Failure>>;

/// The workspace's Manage views.
#[derive(Default)]
pub(super) struct ManageUi {
    /// The interned contexts: context key to (account, room).
    contexts: HashMap<u64, (usize, RoomKey)>,
    /// The followed rooms.
    rooms: HashMap<(usize, RoomKey), Read>,
    /// Each Manage panel's state, by `PanelId`.
    panels: HashMap<u64, PanelState>,
    /// The state of previews that made way for another with changes not
    /// saved, by the room: the next Manage view of it goes on with them
    /// (D960).
    aside: HashMap<(usize, RoomKey), PanelState>,
    /// Counts saves, and never starts again.
    runs: u64,
    /// Saves whose answers are not all in and pictures being cleaned, for
    /// the idle signal.
    pending: usize,
}

/// Who waits for a picture that was cleaned.
pub(super) enum Wants<'a> {
    /// This panel.
    Panel(u64),
    /// Changes set aside, for when their room is managed again.
    Aside(&'a mut PanelState),
    /// Nobody: another file was chosen since, or the changes are dropped.
    Nobody,
}

impl PanelState {
    /// Takes a cleaned picture among the changes set aside, or says why there
    /// is none.
    pub(super) fn take_picture(&mut self, picture: Result<PictureChange, String>) {
        match picture {
            Ok(picture) => {
                self.draft.picture = Some(picture);
                self.saved.retain(|saved| *saved != EditKind::Picture);
            }
            Err(why) => self.problems.push(why),
        }
    }

    /// The address `text` as edited so far, if the room has it or is to.
    pub(super) fn address(&self, text: &str) -> Option<&Edited> {
        self.addresses.get(text)
    }

    /// Selects the line of the address `text`, which a problem is about.
    fn show_address(&mut self, text: Option<&str>) {
        let about = |line: &Line| matches!(line, Line::Address(of) if Some(of.as_str()) == text);
        if let Some(line) = self.lines.iter().position(about) {
            self.selected = line;
            self.led = false;
        }
    }

    /// Whether a save or an upgrade is asked about or under way.
    pub(super) const fn is_busy(&self) -> bool {
        self.saving.is_some() || self.upgrading.is_some()
    }

    fn drop_check(&self) {
        if let Some(saving) = &self.saving {
            saving.drop_check();
        }
        if let Some(upgrading) = &self.upgrading {
            upgrading.drop_check();
        }
        if let Some(history) = &self.history {
            history.stop();
        }
    }

    /// Every change of `saving` has its answer: notes those of this room
    /// that it has now.
    fn note_saved(&mut self, saving: &mut Saving) {
        for (change, answer) in &mut saving.changes {
            let answer = answer.get_or_insert(EditAnswer::Failed(Failure::Unclear));
            let same = matches!(answer, EditAnswer::Refused(EditRefusal::Unchanged));
            let done = matches!(answer, EditAnswer::Done | EditAnswer::StateLeft(_));
            if change.room == self.at.1 && (done || same) {
                self.saved.push(change.edit.kind());
            }
        }
    }

    /// Whether something was changed and not saved, or is about to be.
    fn is_changed(&self, cx: &App) -> bool {
        self.draft != Draft::default()
            || self.cleaning.is_some()
            || self.filled.as_ref().is_some_and(|(name, topic)| {
                *self.name.read(cx).value() != *name || *self.topic.read(cx).value() != *topic
            })
    }

    /// The account and the room it is of.
    pub(super) const fn at(&self) -> (usize, RoomKey) {
        self.at
    }

    /// The room it is of.
    pub(super) const fn room(&self) -> RoomKey {
        self.at.1
    }
}

impl ManageUi {
    /// What a context key names, if it is a Manage view's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.contexts
            .get(&context)
            .map(|(account, room)| PanelKind::Manage(*account, *room))
    }

    pub(super) const fn pending(&self) -> usize {
        self.pending
    }

    /// Forgets every panel's state, for a newly loaded workspace whose
    /// panel numbers mean other panels.
    pub(super) fn forget_panels(&mut self) {
        for (_, state) in self.panels.drain() {
            state.drop_check();
        }
    }

    /// Whether panel `panel` has changes that are not saved.
    pub(super) fn is_changed(&self, panel: u64, cx: &App) -> bool {
        self.panels.get(&panel).is_some_and(|s| s.is_changed(cx))
    }

    /// Keeps the changes made in panel `panel`, a preview that made way for
    /// another panel. A question before a save goes with the panel. A save
    /// goes on, and the state hears what of it was done.
    pub(super) fn set_aside(&mut self, panel: u64) {
        if let Some(mut state) = self.panels.remove(&panel) {
            state.drop_check();
            state.saving.take_if(|s| s.stage != Stage::Saving);
            // An upgrade under way goes on as its task.
            state.upgrading = None;
            state.history = None;
            self.aside.insert(state.at, state);
        }
    }

    /// Panel `panel` has a picture cleaned for the room `at`: its number.
    /// `None` where it shows another room by now.
    pub(super) fn cleans_picture(&mut self, panel: u64, at: (usize, RoomKey)) -> Option<u64> {
        let state = self.panels.get_mut(&panel).filter(|state| state.at == at)?;
        self.runs += 1;
        self.pending += 1;
        state.cleaning = Some(self.runs);
        state.problems.clear();
        state.cleaning
    }

    /// Picture `asked` is cleaned, or could not be: who still wants it.
    pub(super) fn picture_came(&mut self, asked: u64) -> Wants<'_> {
        self.pending = self.pending.saturating_sub(1);
        let wants = |state: &mut PanelState| state.cleaning.take_if(|now| *now == asked).is_some();
        let mut panels = self.panels.iter_mut();
        if let Some(panel) = panels.find_map(|(panel, state)| wants(state).then_some(*panel)) {
            return Wants::Panel(panel);
        }
        match self
            .aside
            .values_mut()
            .find_map(|state| wants(state).then_some(state))
        {
            Some(state) => Wants::Aside(state),
            None => Wants::Nobody,
        }
    }

    /// The save that is run `run`, in a panel or set aside.
    fn saving_of(&mut self, run: u64) -> Option<&mut Saving> {
        let states = self.panels.values_mut().chain(self.aside.values_mut());
        states
            .filter_map(|state| state.saving.as_mut())
            .find(|saving| saving.run == run)
    }

    /// The panel whose save is run `run`.
    fn panel_of(&self, run: u64) -> Option<u64> {
        let mut panels = self.panels.iter();
        let (panel, _) =
            panels.find(|(_, state)| state.saving.as_ref().is_some_and(|s| s.run == run))?;
        Some(*panel)
    }

    /// Run `run` is over: what it did is no change any more in the state
    /// set aside that asked for it.
    fn saved_aside(&mut self, run: u64) {
        for state in self.aside.values_mut() {
            if let Some(mut saving) = state.saving.take_if(|s| s.run == run) {
                state.note_saved(&mut saving);
            }
        }
    }

    /// Whether changes are set aside in (`account`, `room`).
    #[cfg(test)]
    pub(super) fn waits_in(&self, account: usize, room: RoomKey) -> bool {
        self.aside.contains_key(&(account, room))
    }

    /// Drops the changes set aside in `account`'s rooms.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.aside.retain(|(of, _), _| *of != account);
    }

    pub(super) fn panel(&self, panel: u64) -> Option<&PanelState> {
        self.panels.get(&panel)
    }

    pub(super) fn panel_mut(&mut self, panel: u64) -> Option<&mut PanelState> {
        self.panels.get_mut(&panel)
    }

    pub(super) fn panels_mut(&mut self) -> impl Iterator<Item = (u64, &mut PanelState)> {
        self.panels.iter_mut().map(|(panel, state)| (*panel, state))
    }

    /// The number of something new that the account is asked for, which the
    /// idle signal waits for until [`Self::end_run`].
    pub(super) const fn begin_run(&mut self) -> u64 {
        self.runs += 1;
        self.hold_idle();
        self.runs
    }

    pub(super) const fn hold_idle(&mut self) {
        self.pending += 1;
    }

    pub(super) const fn end_run(&mut self) {
        self.pending = self.pending.saturating_sub(1);
    }

    /// Whether panel `panel` asks before a save.
    pub(super) fn asking(&self, panel: u64) -> bool {
        self.panels
            .get(&panel)
            .and_then(|s| s.saving.as_ref())
            .is_some_and(|s| s.stage == Stage::Asked)
            || self.upgrade_asks(panel)
    }

    /// Whether a panel holds what the user typed for `room`.
    pub(super) fn holds(&self, account: usize, room: RoomKey) -> bool {
        self.rooms.contains_key(&(account, room))
    }

    /// What panel `panel` has just begun to save or to ask about.
    fn begun(&mut self, panel: u64) -> Option<&mut Saving> {
        self.panels.get_mut(&panel)?.saving.as_mut()
    }

    /// The background task that panel `panel`'s save goes on as.
    pub(super) fn task(&self, panel: u64) -> Option<u64> {
        let saving = self.panels.get(&panel)?.saving.as_ref()?;
        saving.task.filter(|_| saving.stage == Stage::Saving)
    }

    /// Whether panel `panel` holds a question or a save under way, which a
    /// jump would drop.
    pub(super) fn busy(&self, panel: u64) -> bool {
        self.panels.get(&panel).is_some_and(PanelState::is_busy)
    }

    /// What the views say at their foot of changes that were not made.
    #[cfg(test)]
    pub(super) fn said(&self) -> String {
        let states = self.panels.values();
        let said: Vec<_> = states.flat_map(|state| state.problems.clone()).collect();
        said.join(" ")
    }

    /// The panels this keeps state for, for the workspace walk's check.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("ManageUi.panels", self.panels.keys().copied().collect())]
    }
}

/// What a change is about, at the start of a sentence.
const fn setting_name(kind: EditKind) -> &'static str {
    match kind {
        EditKind::Name => "The name",
        EditKind::Topic => "The topic",
        EditKind::Picture => "The picture",
        EditKind::Encrypt => "Encryption",
        EditKind::EncryptState => "Encryption of the name and topic",
        EditKind::Join => "Who can join",
        EditKind::History => "Who can read earlier messages",
        EditKind::Listed => "The public list",
        EditKind::Addresses => "The addresses",
        EditKind::Levels => "Permissions",
        EditKind::Servers => "The server list",
        EditKind::Upgrade => "The version",
    }
}

/// Why something was not changed, for a line at the foot of the view.
fn answer_text(kind: EditKind, answer: &EditAnswer, admin: &RoomAdmin) -> Option<String> {
    let everyone = admin.levels.users_default;
    let what = setting_name(kind);
    let why = match answer {
        EditAnswer::Ready | EditAnswer::Asks(_) | EditAnswer::Done => return None,
        EditAnswer::Refused(refusal) => return refusal_text(*refusal, everyone, what),
        EditAnswer::LevelRefused(name, LevelRefusal::HeldAbove) => {
            return Some(format!(
                "\u{201c}{}\u{201d} takes more power than you have, so you cannot change it.",
                level_text(name)
            ));
        }
        EditAnswer::LevelRefused(name, LevelRefusal::AboveOwn) => {
            return Some(format!(
                "\u{201c}{}\u{201d} cannot take more power than you have.",
                level_text(name)
            ));
        }
        EditAnswer::Entry(_, fault) => return Some(fault_text(*fault).to_owned()),
        EditAnswer::ShutsOutOwn => {
            return Some(
                "This list would shut out your own server, and you with it. Nobody on your \
                 server could undo that, so Kyubi does not save it."
                    .to_owned(),
            );
        }
        EditAnswer::NoSpace => {
            return Some("The room is in no space whose members could be let in.".to_owned());
        }
        EditAnswer::StateLeft(outcome) => return Some(super::resend_state::left_text(outcome)),
        EditAnswer::SpoilerTooLong => {
            return Some(format!("{what} is not saved: {SPOILER_TOO_LONG}."));
        }
        EditAnswer::Picture(why) => return Some(format!("{what} is not saved: {why}.")),
        EditAnswer::Address(refusal) => return Some(address_text(refusal)),
        // Nothing was changed, and what is to be done stands in the room.
        EditAnswer::Failed(Failure::HeldBack(why)) if kind == EditKind::EncryptState => {
            return Some(format!(
                "{what} is not turned on: {why}.{}",
                settle_first(*why, admin)
            ));
        }
        EditAnswer::Failed(failure) => failure,
    };
    Some(format!("{what} may not be saved: {why}."))
}

/// Why the addresses are not saved. The line of the address it is about is
/// selected, since its name is for nobody who only listens (D92).
fn address_text(refusal: &AddressRefusal) -> String {
    match refusal {
        AddressRefusal::Taken(_) => {
            "The selected address is not saved: it leads to another room already, or your \
             homeserver keeps it for something else."
        }
        AddressRefusal::Elsewhere(_) => {
            "The selected address is not saved: it does not lead to this room. Somebody on its \
             homeserver has to make it lead here first."
        }
        AddressRefusal::Event => {
            "Your homeserver does not take the addresses: one of them may lead to this room no \
             longer. Take that one away and save again."
        }
        AddressRefusal::Partly(failure) => {
            return format!("The addresses are changed only in part: {failure}.");
        }
    }
    .to_owned()
}

/// Why what was typed is no new address.
const fn address_fault(fault: AddressFault) -> &'static str {
    match fault {
        AddressFault::Empty => "Type an address first.",
        AddressFault::Form => {
            "No room has an address like that. Write a name such as tea-house, or the whole \
             address with its server."
        }
        AddressFault::There => "The room has this address already.",
    }
}

/// What to do about somebody's identity before a room's state is encrypted
/// (D1144). A room that encrypts nothing says nothing of identities.
const fn settle_first(why: HeldBack, admin: &RoomAdmin) -> &'static str {
    match why {
        HeldBack::IdentityBroken | HeldBack::VerificationLapsed if admin.now.encrypted => {
            " Settle that first, in the bar over the room's composer, and save again."
        }
        HeldBack::IdentityBroken | HeldBack::VerificationLapsed => {
            " Encrypt the messages alone first: the room then says whose it is and how to settle \
             it."
        }
        _ => "",
    }
}

fn refusal_text(refusal: EditRefusal, everyone: i64, what: &str) -> Option<String> {
    match refusal {
        EditRefusal::NotInRoom => Some("You are not in this room.".to_owned()),
        EditRefusal::Level(level) => Some(format!(
            "{what} can only be changed by {}.",
            who_has(level, everyone).to_lowercase()
        )),
        // Somebody else made the same change meanwhile.
        EditRefusal::Unchanged => None,
    }
}

/// Why an entry can be in no server access list.
pub(super) const fn fault_text(fault: EntryFault) -> &'static str {
    match fault {
        EntryFault::Empty => "Type a server's name first.",
        EntryFault::Port => "Leave the port out: a server list goes by names only.",
        EntryFault::Character => {
            "No server has a name like that. Write a name such as example.org, or a pattern \
             such as *.example.org."
        }
    }
}

/// What a warning of a setting says.
pub(super) const fn warning_text(warning: Warning) -> &'static str {
    match warning {
        Warning::CannotUndo => "Encryption cannot be turned off again.",
        Warning::AnyoneJoins => "Anyone will be able to join.",
        Warning::AnyoneReads => {
            "Anyone will be able to read the messages without joining, and nobody will see who \
             does."
        }
    }
}

/// Puts `entry` into one half of a list's edit, or takes it out: `held` is
/// what the room has in that half.
fn put(held: &[String], add: &mut Vec<String>, remove: &mut Vec<String>, entry: &str, on: bool) {
    let there = held.iter().any(|e| e == entry);
    add.retain(|e| e != entry);
    remove.retain(|e| e != entry);
    match (on, there) {
        (true, false) => add.push(entry.to_owned()),
        (false, true) => remove.push(entry.to_owned()),
        _ => {}
    }
}

impl Workspace {
    /// Makes context `key`, a restored panel's, the Manage view of
    /// (account, room), as `adopt_members_context` does for a members view.
    pub(super) fn adopt_manage_context(&mut self, key: u64, account: usize, room: RoomKey) {
        self.manage.contexts.insert(key, (account, room));
    }

    fn manage_context(&mut self, account: usize, room: RoomKey) -> ContextKey {
        let interned = self.pick_key(
            self.manage
                .contexts
                .iter()
                .filter(|(_, v)| **v == (account, room))
                .map(|(key, _)| *key),
        );
        if let Some(key) = interned {
            return ContextKey::new(key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.manage.contexts.insert(key, (account, room));
        ContextKey::new(key)
    }

    /// Opens the Manage view of (account, room) where the layout core's
    /// open rules place it.
    pub(super) fn open_manage(
        &mut self,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let facts = PanelFacts {
            context: self.manage_context(account, room),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        // In the place of the room looked at, as the settings do; the first
        // change keeps it open.
        self.open_in_preview(facts, window, cx);
        self.reconcile_manage(window, cx);
    }

    /// Has the account read the room and follow it.
    pub(super) fn follow_manage(&self, account: usize, room: RoomKey) {
        if let Some(model) = self.accounts.get(account) {
            // A stopped actor follows nothing any more.
            let _stopped = model
                .handle
                .command(Command::Moderation(ModerationCommand::Follow { room }));
        }
    }

    /// Has account `account`'s actor, which is another than before, follow
    /// the rooms Manage panels show of it.
    pub(super) fn manage_again(&self, account: usize) {
        for (_, room) in self.manage.rooms.keys().filter(|(of, _)| *of == account) {
            self.follow_manage(account, *room);
        }
    }

    /// Makes the state of every Manage panel that has none, follows the
    /// rooms they show, and forgets closed panels and rooms no panel shows.
    pub(super) fn reconcile_manage(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let open: Vec<(u64, (usize, RoomKey))> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Manage(account, room) => Some((p.raw(), (account, room))),
                _ => None,
            })
            .collect();
        self.manage.panels.retain(|raw, state| {
            let keeps = open.contains(&(*raw, state.at));
            if !keeps {
                state.drop_check();
            }
            keeps
        });
        let gone: Vec<(usize, RoomKey)> = self
            .manage
            .rooms
            .keys()
            .filter(|at| !open.iter().any(|(_, shown)| shown == *at))
            .copied()
            .collect();
        for (account, room) in gone {
            self.manage.rooms.remove(&(account, room));
            if let Some(model) = self.accounts.get(account) {
                let _stopped = model
                    .handle
                    .command(Command::Moderation(ModerationCommand::Unfollow { room }));
            }
        }
        for (panel, at) in open {
            if let Entry::Vacant(room) = self.manage.rooms.entry(at) {
                room.insert(None);
                self.follow_manage(at.0, at.1);
            }
            if let Entry::Vacant(state) = self.manage.panels.entry(panel) {
                state.insert(match self.manage.aside.remove(&at) {
                    Some(state) => state.brought_to(panel, cx),
                    None => new_panel(panel, at, window, cx),
                });
            }
            let stale = self.manage.panels.get_mut(&panel);
            if stale.is_some_and(|state| std::mem::take(&mut state.stale)) {
                self.fill_manage(panel, window, cx);
            }
        }
    }

    /// Takes what `account`'s actor sent about a followed room.
    pub(super) fn manage_event(
        &mut self,
        account: usize,
        event: ModerationEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let event = match event {
            ModerationEvent::Room(event) => event,
            ModerationEvent::StateResent { room, outcome } => {
                self.state_not_resent((account, room), &outcome, cx);
                return;
            }
        };
        let at = (account, event.room);
        let Some(held) = self.manage.rooms.get_mut(&at) else {
            return;
        };
        let mut outcome = event.outcome;
        let mut masked = false;
        // A list that could not be read this time is shown as it last was,
        // and the changes to it wait; a save reads it again itself.
        if let (Some(Ok(was)), Ok(now)) = (held.take(), &mut outcome) {
            if now.servers.is_err() {
                now.servers = was.servers;
            }
            if now.present.is_err() {
                now.present = was.present;
            }
            if now.addresses.is_err() {
                now.addresses = was.addresses;
            }
            // The same topic keeps what was made of it to draw it.
            if now.topic == was.topic {
                now.topic = was.topic;
            } else {
                masked = true;
            }
        }
        *held = Some(outcome);
        if masked {
            self.mask_topic(at);
        }
        for state in self.manage.panels.values_mut().filter(|s| s.at == at) {
            state.stale = true;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Fills panel `panel`'s fields with what the room has, where the user
    /// has not changed them, and drops the changes the room has already.
    fn fill_manage(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(state) = self.manage.panels.get_mut(&panel) else {
            return;
        };
        let Some(Some(Ok(admin))) = self.manage.rooms.get(&state.at) else {
            return;
        };
        let mut name = admin.name.clone().unwrap_or_default();
        // Who may not write it is shown the topic itself.
        let topic = admin.topic.as_ref();
        let topic = topic.filter(|_| admin.refuses(state.at.1, EditKind::Topic).is_none());
        let (mut topic, whole) = topic.map_or((String::new(), true), |topic| {
            let html = topic.html.as_deref();
            let hides = html.is_some_and(may_hold_spoiler);
            topic_draft(&topic.typed, html, hides, &topic.text)
        });
        let (was_name, was_topic) = state.filled.clone().unwrap_or_default();
        let first = state.filled.is_none();
        if first
            || state.saved.contains(&EditKind::Name)
            || *state.name.read(cx).value() == was_name
        {
            let field = state.name.clone();
            field.update(cx, |field, cx| field.set_value(name, window, cx));
            name = state.name.read(cx).value().to_string();
        }
        if first
            || state.saved.contains(&EditKind::Topic)
            || *state.topic.read(cx).value() == was_topic
        {
            let field = state.topic.clone();
            field.update(cx, |field, cx| field.set_value(topic, window, cx));
            topic = state.topic.read(cx).value().to_string();
        }
        state.topic_whole = whole;
        state.filled = Some((name, topic));
        let draft = &mut state.draft;
        for kind in state.saved.drain(..) {
            match kind {
                EditKind::Picture => draft.picture = None,
                EditKind::Encrypt => draft.encrypt = false,
                EditKind::EncryptState => {
                    draft.encrypt = false;
                    draft.encrypt_state = false;
                }
                EditKind::Join => draft.join = None,
                EditKind::History => draft.history = None,
                EditKind::Listed => draft.listed = None,
                EditKind::Addresses => draft.addresses = AddressesEdit::default(),
                EditKind::Levels => draft.levels.clear(),
                EditKind::Servers => {
                    draft.servers = ServersEdit::default();
                    draft.rooms = false;
                }
                EditKind::Name | EditKind::Topic | EditKind::Upgrade => {}
            }
        }
        settle(draft, admin);
        self.relist(panel, cx);
        if self.layout.focused_panel().raw() == panel {
            self.write_topic_now(window, cx);
        } else if let Some(state) = self.manage.panels.get_mut(&panel) {
            // The user went elsewhere: the keys are not moved later.
            state.writes_topic = false;
        }
    }

    /// Puts the keys in the topic's field of the focused Manage view, at once
    /// or once the room was read.
    pub(super) fn write_topic(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, ..)) = self.managed() else {
            return;
        };
        if let Some(state) = self.manage.panels.get_mut(&panel) {
            state.close_history();
            state.writes_topic = true;
            if !state.lines.is_empty() {
                self.write_topic_now(window, cx);
            }
        }
    }

    /// [`Self::write_topic`], where it was asked for and nothing has taken
    /// the keys since.
    fn write_topic_now(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let held = self.holds_the_keys();
        let Some((panel, ..)) = self.managed() else {
            return;
        };
        let Some(state) = self.manage.panels.get_mut(&panel) else {
            return;
        };
        if !std::mem::take(&mut state.writes_topic) || held {
            return;
        }
        if let Some(line) = state.lines.iter().position(|line| *line == Line::Topic) {
            state.selected = line;
            self.edit_line(window, cx);
        }
    }

    /// Makes panel `panel`'s lines again, with how each server among them
    /// stands. The selection stays on its line where that is still there.
    fn relist(&mut self, panel: u64, cx: &App) {
        let Some(state) = self.manage.panels.get_mut(&panel) else {
            return;
        };
        let Some(Some(Ok(admin))) = self.manage.rooms.get(&state.at) else {
            return;
        };
        let typed = state.entry.read(cx).value().to_lowercase();
        let part = typed.trim().trim_matches('*').trim_start_matches('.');
        let offered = self
            .accounts
            .get(state.at.0)
            .is_some_and(|model| account_switch(ENCRYPTED_STATE, &model.acct.to_string(), cx));
        let address = state.address.read(cx).value().to_lowercase();
        let address = address.trim().trim_start_matches('#');
        let may_add = admin.refuses(state.at.1, EditKind::Addresses).is_none();
        let edited = admin.addresses.as_ref().ok();
        let edited = edited.map(|held| held.edited(&state.draft.addresses));
        let shows = Shows {
            part,
            address,
            edited: edited.as_deref(),
            may_add,
            offered,
        };
        let (lines, unlisted) = lines(admin, &state.draft, &shows);
        let on = state.lines.get(state.selected);
        state.selected = on
            .and_then(|on| lines.iter().position(|line| line == on))
            .unwrap_or(state.selected)
            .min(lines.len().saturating_sub(1));
        state.standing = standings(admin, &state.draft, &lines);
        state.addresses_unread = edited.is_none();
        let edited = edited.into_iter().flatten();
        state.addresses = edited.map(|one| (one.text.clone(), one)).collect();
        state.lines = lines;
        state.unlisted = unlisted;
    }

    /// The focused Manage view: its panel, account and room.
    pub(super) fn managed(&self) -> Option<(u64, usize, RoomKey)> {
        let panel = self.layout.focused_panel();
        match self.panel_kind(panel) {
            PanelKind::Manage(account, room) => Some((panel.raw(), account, room)),
            _ => None,
        }
    }

    /// What (account, room) is set to, once the actor said.
    pub(super) fn admin_of(&self, account: usize, room: RoomKey) -> Option<&RoomAdmin> {
        match self.manage.rooms.get(&(account, room))? {
            Some(Ok(admin)) => Some(admin),
            _ => None,
        }
    }

    /// Whether (account, room) could not be read.
    pub(super) fn admin_failed(&self, account: usize, room: RoomKey) -> Option<Failure> {
        match self.manage.rooms.get(&(account, room))? {
            Some(Err(failure)) => Some(*failure),
            _ => None,
        }
    }

    /// The lines of Manage panel `panel`, once the room was read.
    pub(super) fn manage_lines(&self, panel: u64) -> &[Line] {
        self.manage
            .panels
            .get(&panel)
            .map_or(&[], |state| state.lines.as_slice())
    }

    fn step_line(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        if self.step_deed(step, cx) {
            return;
        }
        let Some((panel, ..)) = self.managed() else {
            return;
        };
        let count = self.manage_lines(panel).len();
        if let Some(state) = self.manage.panels.get(&panel)
            && let Some(to) = move_in(Some(state.selected), count, step)
        {
            self.select_line(to, cx);
        }
    }

    /// Selects the first line of the next section, or of the one before.
    fn step_section(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let Some((panel, ..)) = self.managed() else {
            return;
        };
        let lines = self.manage_lines(panel).to_vec();
        let at = self.manage.panels.get(&panel).map_or(0, |s| s.selected);
        let starts: Vec<usize> = (0..lines.len())
            .filter(|i| {
                let here = lines.get(*i).map(Line::section);
                *i == 0
                    || i.checked_sub(1)
                        .and_then(|b| lines.get(b))
                        .map(Line::section)
                        != here
            })
            .collect();
        let to = if forward {
            starts.iter().find(|start| **start > at)
        } else {
            starts.iter().rev().find(|start| **start < at)
        };
        if let Some(to) = to.copied() {
            self.select_line(to, cx);
            if let Some(state) = self.manage.panels.get_mut(&panel) {
                state.led = true;
            }
        }
    }

    pub(super) fn select_line(&mut self, line: usize, cx: &mut Context<'_, Self>) {
        let Some((panel, ..)) = self.managed() else {
            self.refuse("Refused: go to a room's Manage view first", cx);
            return;
        };
        if line >= self.manage_lines(panel).len() {
            self.refuse("Refused: the view has no such line", cx);
            return;
        }
        if let Some(state) = self.manage.panels.get_mut(&panel) {
            if state.selected != line {
                state.numbering = None;
            }
            state.selected = line;
            state.led = false;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The selected line of the focused Manage view, if this account may
    /// edit it and no save is under way; the status line says otherwise.
    pub(super) fn editable_line(&mut self, cx: &mut Context<'_, Self>) -> Option<(u64, Line)> {
        let (panel, account, room) = self.managed()?;
        let state = self.manage.panels.get(&panel)?;
        let line = self.manage_lines(panel).get(state.selected)?.clone();
        if let Some(why) = state.holds_up() {
            self.refuse(why, cx);
            return None;
        }
        let admin = self.admin_of(account, room)?;
        if let Some(refusal) = admin.refuses(room, line.kind()) {
            let everyone = admin.levels.users_default;
            let text = refusal_text(refusal, everyone, "This").unwrap_or_default();
            self.status = Some(StatusLine::refused(format!("Refused: {text}")));
            cx.notify();
            return None;
        }
        Some((panel, line))
    }

    /// Changes panel `panel`'s draft, which makes what was saved of that
    /// kind a change again.
    pub(super) fn change(
        &mut self,
        panel: u64,
        kind: EditKind,
        cx: &mut Context<'_, Self>,
        f: impl FnOnce(&mut Draft, &RoomAdmin),
    ) {
        let Some(state) = self.manage.panels.get_mut(&panel) else {
            return;
        };
        let Some(Some(Ok(admin))) = self.manage.rooms.get(&state.at) else {
            return;
        };
        f(&mut state.draft, admin);
        settle(&mut state.draft, admin);
        state.saved.retain(|saved| *saved != kind);
        state.problems.clear();
        self.relist(panel, cx);
        self.keep_changed(panel, cx);
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Makes panel `panel` an ordinary tab once something is changed in it:
    /// the next room looked at would take a preview's place, and the changes
    /// with it.
    fn keep_changed(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        if self.manage_count(panel, cx) > 0 {
            self.keep_used(panel, cx);
        }
    }

    /// `manage::Choose` on the selected line.
    fn choose_value(&mut self, value: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, line)) = self.editable_line(cx) else {
            return;
        };
        match line {
            Line::Address(_) if value >= self.manage_values(panel, &line).len() => {
                self.take_off(cx);
            }
            Line::Join | Line::History | Line::Level(_) | Line::Address(_) => {
                self.set_value(panel, &line, value, cx);
            }
            Line::Picture if value > 0 => self.take_picture_off(panel, cx),
            _ => self.edit_line(window, cx),
        }
    }

    /// `manage::NextValue` and `PrevValue`.
    fn step_value(&mut self, step: Step, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, line)) = self.editable_line(cx) else {
            return;
        };
        let values = self.manage_values(panel, &line);
        if values.is_empty() {
            self.edit_line(window, cx);
            return;
        }
        let at = values.iter().position(|(_, on)| *on);
        if let Some(to) = move_in(at, values.len(), step) {
            self.set_value(panel, &line, to, cx);
        }
    }

    /// The values to choose from on a line, each with whether it is chosen;
    /// none for a line that is a field or a box.
    pub(super) fn manage_values(&self, panel: u64, line: &Line) -> Vec<(String, bool)> {
        let Some(state) = self.manage.panels.get(&panel) else {
            return Vec::new();
        };
        let Some(admin) = self.admin_of(state.at.0, state.at.1) else {
            return Vec::new();
        };
        match line {
            Line::Join => {
                let now = state.draft.join.unwrap_or(admin.now.join);
                let model = self.accounts.get(state.at.0);
                let named: Vec<String> = admin
                    .let_in
                    .iter()
                    .filter_map(|room| Some(Self::timeline_entry(model?, *room)?.name.clone()))
                    .collect();
                let unknown = admin.let_in.len() - named.len();
                join_rules(admin)
                    .into_iter()
                    .map(|rule| {
                        let text = let_in_text(rule, &named, unknown);
                        (text, rule == now)
                    })
                    .collect()
            }
            Line::History => {
                let now = state.draft.history.unwrap_or(admin.now.history);
                histories(admin)
                    .into_iter()
                    .map(|history| (history_text(history).to_owned(), history == now))
                    .collect()
            }
            Line::Level(name) => {
                let now = level_now(admin, &state.draft, name);
                level_values(admin, &state.draft, name)
                    .into_iter()
                    .map(|(text, level)| (text, level == now))
                    .collect()
            }
            Line::Address(text) => {
                let Some(now) = state.address(text) else {
                    return Vec::new();
                };
                address_values(now)
                    .iter()
                    .map(|(text, stands)| ((*text).to_owned(), *stands == now.stands))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    fn set_value(&mut self, panel: u64, line: &Line, value: usize, cx: &mut Context<'_, Self>) {
        let kind = line.kind();
        self.change(panel, kind, cx, |draft, admin| match line {
            Line::Join => draft.join = join_rules(admin).get(value).copied(),
            Line::History => draft.history = histories(admin).get(value).copied(),
            Line::Level(name) => {
                if let Some((_, level)) = level_values(admin, draft, name).get(value) {
                    draft.levels.insert(name.clone(), *level);
                }
            }
            Line::Address(text) => {
                let now = address_now(admin, draft, text);
                let values = now.as_ref().map(address_values);
                if let Some((_, stands)) = values.and_then(|all| all.get(value).copied()) {
                    draft.addresses.want(text, stands);
                }
            }
            _ => {}
        });
    }

    /// `manage::Edit`: goes into the selected line's field, or turns it on
    /// or off.
    fn edit_line(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some((panel, ..)) = self.managed()
            && let Some(state) = self.manage.panel(panel)
            && state.lines.get(state.selected) == Some(&Line::Version)
        {
            self.ask_upgrade(window, cx);
            return;
        }
        let Some((panel, line)) = self.editable_line(cx) else {
            return;
        };
        let kind = line.kind();
        let Some(state) = self.manage.panels.get_mut(&panel) else {
            return;
        };
        let handle = match &line {
            Line::Picture => {
                self.choose_picture(None, window, cx);
                return;
            }
            Line::Name => state.name.read(cx).focus_handle(cx),
            Line::Topic => state.topic.read(cx).focus_handle(cx),
            Line::NewAddress if state.addresses_unread => {
                self.refuse("Refused: the room's addresses could not be read", cx);
                return;
            }
            Line::NewAddress => state.address.read(cx).focus_handle(cx),
            Line::NewEntry => state.entry.read(cx).focus_handle(cx),
            Line::Level(name) => {
                state.numbering = Some(name.clone());
                let field = state.number.clone();
                let draft = state.draft.clone();
                let at = state.at;
                let now = self
                    .admin_of(at.0, at.1)
                    .map_or(0, |admin| level_now(admin, &draft, name));
                field.update(cx, |field, cx| {
                    field.set_value(now.to_string(), window, cx);
                    // What is typed takes the number's place.
                    field.select_all(window, cx);
                });
                field.read(cx).focus_handle(cx)
            }
            Line::Join | Line::History | Line::Address(_) => {
                self.step_value(Step::Next, window, cx);
                return;
            }
            Line::Encrypt => {
                self.change(panel, kind, cx, |draft, _| {
                    draft.encrypt = !draft.encrypt;
                    // The state is never encrypted without the messages.
                    draft.encrypt_state &= draft.encrypt;
                });
                return;
            }
            Line::EncryptState => {
                self.change(panel, kind, cx, |draft, admin| {
                    draft.encrypt_state = !draft.encrypt_state;
                    draft.encrypt |= draft.encrypt_state && !admin.now.encrypted;
                });
                return;
            }
            Line::Listed => {
                self.change(panel, kind, cx, |draft, admin| {
                    let now = draft.listed.or(admin.listed).unwrap_or(false);
                    draft.listed = Some(!now);
                });
                return;
            }
            Line::IpLiterals => {
                self.change(panel, kind, cx, |draft, admin| {
                    let now = edited(admin, draft).ip_literals;
                    draft.servers.ip_literals = Some(!now);
                });
                return;
            }
            Line::Rooms => {
                self.change(panel, kind, cx, |draft, _| draft.rooms = !draft.rooms);
                return;
            }
            Line::Server(_) | Line::Entry(..) => {
                self.take_off(cx);
                return;
            }
            // Above: bringing the others along takes no level.
            Line::Version => return,
        };
        window.focus(&handle, cx);
        self.data_revision += 1;
        cx.notify();
    }

    fn leave_manage_field(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some((panel, ..)) = self.managed()
            && let Some(state) = self.manage.panels.get_mut(&panel)
        {
            state.numbering = None;
        }
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `manage::SetNumber`.
    fn set_number(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, ..)) = self.managed() else {
            return;
        };
        let Some(state) = self.manage.panels.get(&panel) else {
            return;
        };
        let typed = state.number.read(cx).value().trim().parse::<i64>();
        let Some(name) = state.numbering.clone() else {
            return;
        };
        let Ok(level) = typed else {
            self.refuse("Refused: a power level is a whole number, such as 50", cx);
            return;
        };
        self.change(panel, EditKind::Levels, cx, |draft, _| {
            draft.levels.insert(name, level);
        });
        self.leave_manage_field(window, cx);
    }

    /// `manage::ShutOut` and `LetIn`: takes what the entry field holds into
    /// one half of the list.
    fn add_entry(&mut self, half: Half, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, account, room)) = self.managed() else {
            return;
        };
        let line = self
            .manage_lines(panel)
            .iter()
            .position(|line| *line == Line::NewEntry);
        if let Some(line) = line {
            self.select_line(line, cx);
            // The lists under the field are to be seen as they change.
            if let Some(state) = self.manage.panels.get_mut(&panel) {
                state.led = true;
            }
        }
        if self.editable_line(cx).is_none() {
            return;
        }
        let Some(field) = self.manage.panels.get(&panel).map(|s| s.entry.clone()) else {
            return;
        };
        let typed = field.read(cx).value().trim().to_lowercase();
        if let Some(fault) = fault_of(&typed) {
            self.manage_refusal(format!("Refused: {}", fault_text(fault)), cx);
            return;
        }
        let list = self
            .manage
            .panels
            .get(&panel)
            .zip(self.admin_of(account, room))
            .map(|(state, admin)| edited(admin, &state.draft));
        let Some(list) = list else {
            return;
        };
        let denied = list.deny.contains(&typed);
        let there = match half {
            Half::Allow => !denied && list.allow.contains(&typed),
            Half::Deny => denied,
        };
        if there {
            self.refuse("Refused: the list has this entry already", cx);
            return;
        }
        self.change(panel, EditKind::Servers, cx, |draft, admin| {
            if half == Half::Allow && denied {
                // What shuts out wins over what lets in, so the entry that
                // shuts it out goes.
                entry(admin, draft, Half::Deny, &typed, false);
            } else {
                entry(admin, draft, half, &typed, true);
            }
        });
        field.update(cx, |field, cx| field.set_value("", window, cx));
        self.relist(panel, cx);
    }

    /// `manage::AddAddress`: takes what the field for a new address holds
    /// among the changes. What it is to be, the core says: the main one of a
    /// room that has none, and otherwise one of its list.
    fn add_address(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, account, room)) = self.managed() else {
            return;
        };
        let lines = self.manage_lines(panel);
        if let Some(line) = lines.iter().position(|line| *line == Line::NewAddress) {
            self.select_line(line, cx);
        }
        if self.editable_line(cx).is_none() {
            return;
        }
        let state = self.manage.panels.get(&panel);
        let Some((state, admin)) = state.zip(self.admin_of(account, room)) else {
            return;
        };
        let Ok(held) = &admin.addresses else {
            self.refuse("Refused: the room's addresses could not be read", cx);
            return;
        };
        let field = state.address.clone();
        let edit = &state.draft.addresses;
        let text = match held.typed(&field.read(cx).value(), edit) {
            Ok(text) => text,
            Err(fault) => {
                self.manage_refusal(format!("Refused: {}", address_fault(fault)), cx);
                return;
            }
        };
        // One that was to go stays what it is.
        let was = held.all.iter().find(|address| address.text == text);
        let stands = was.is_none().then(|| held.when_added(edit));
        self.change(panel, EditKind::Addresses, cx, |draft, _| match stands {
            Some(stands) => draft.addresses.want(&text, stands),
            None => draft.addresses.forget(&text),
        });
        field.update(cx, |field, cx| field.set_value("", window, cx));
        self.relist(panel, cx);
    }

    /// `manage::TakeOff`: takes the selected entry off the list; keeps the
    /// selected server out, or takes off the entry that names it; takes the
    /// picture or the address away, or keeps the address again.
    fn take_off(&mut self, cx: &mut Context<'_, Self>) {
        let Some((panel, line)) = self.editable_line(cx) else {
            return;
        };
        match line {
            Line::Picture => self.take_picture_off(panel, cx),
            Line::Address(text) => {
                self.change(panel, EditKind::Addresses, cx, |draft, admin| {
                    let now = address_now(admin, draft, &text);
                    let kept = now.filter(|now| now.stands != Stands::Gone);
                    if kept.is_some_and(|now| now.was.is_some()) {
                        draft.addresses.want(&text, Stands::Gone);
                    } else {
                        draft.addresses.forget(&text);
                    }
                });
            }
            Line::Entry(half, text) => {
                let off = self
                    .manage
                    .panels
                    .get(&panel)
                    .is_some_and(|state| taken_off(&state.draft, half, &text));
                self.change(panel, EditKind::Servers, cx, |draft, admin| {
                    entry(admin, draft, half, &text, off);
                });
            }
            Line::Server(at) => {
                let Some((name, own, standing)) = self.server_now(panel, at) else {
                    return;
                };
                if own {
                    self.refuse("Refused: this is your own server", cx);
                } else if standing.out && !standing.by_name {
                    self.refuse(
                        "Refused: another entry of the list keeps this server out; change that one",
                        cx,
                    );
                } else {
                    self.change(panel, EditKind::Servers, cx, |draft, admin| {
                        entry(admin, draft, Half::Deny, &name, !standing.out);
                    });
                }
            }
            _ => self.refuse(
                "Refused: the selected line is no address, server, entry or picture",
                cx,
            ),
        }
    }

    /// Server `at` of the room's members: the entry that names it, whether it
    /// is the account's own, and how it stands with the list as edited.
    pub(super) fn server_now(&self, panel: u64, at: usize) -> Option<(String, bool, Standing)> {
        let state = self.manage.panels.get(&panel)?;
        let admin = self.admin_of(state.at.0, state.at.1)?;
        let server = admin.present.as_ref().ok()?.get(at)?;
        let standing = state.standing.get(&at).copied().unwrap_or_default();
        Some((entry_of(&server.name).to_lowercase(), server.own, standing))
    }

    /// `manage::Revert`: the selected line is as the room has it again.
    fn revert_line(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, line)) = self.editable_line(cx) else {
            return;
        };
        if !self.line_changed(panel, &line, cx) {
            self.refuse("Refused: this line was not changed", cx);
            return;
        }
        if let Some(state) = self.manage.panels.get(&panel)
            && let Some((name, topic)) = state.filled.clone()
        {
            let (field, area) = (state.name.clone(), state.topic.clone());
            match line {
                Line::Name => field.update(cx, |field, cx| field.set_value(name, window, cx)),
                Line::Topic => area.update(cx, |area, cx| area.set_value(topic, window, cx)),
                _ => {}
            }
        }
        let server = match line {
            Line::Server(at) => self.server_now(panel, at).map(|(name, ..)| name),
            _ => None,
        };
        self.change(panel, line.kind(), cx, |draft, admin| match &line {
            Line::Picture => draft.picture = None,
            Line::Encrypt => {
                draft.encrypt = false;
                draft.encrypt_state &= admin.now.encrypted;
            }
            Line::EncryptState => draft.encrypt_state = false,
            Line::Join => draft.join = None,
            Line::History => draft.history = None,
            Line::Listed => draft.listed = None,
            Line::Address(text) => draft.addresses.revert(text),
            Line::Level(name) => {
                draft.levels.remove(name);
            }
            Line::IpLiterals => draft.servers.ip_literals = None,
            Line::Rooms => draft.rooms = false,
            Line::Entry(half, text) => {
                let there = held(admin, *half).iter().any(|e| e == text);
                entry(admin, draft, *half, text, there);
            }
            Line::Server(_) => {
                if let Some(name) = &server {
                    let there = held(admin, Half::Deny).iter().any(|e| e == name);
                    entry(admin, draft, Half::Deny, name, there);
                }
            }
            Line::Name | Line::Topic | Line::Version | Line::NewAddress | Line::NewEntry => {}
        });
    }

    /// How an answer to change `at` of the save of `place` leaves its step
    /// of the background task, and why where it was not saved.
    fn setting_step(
        &self,
        place: (usize, RoomKey),
        answer: &EditAnswer,
        kind: EditKind,
    ) -> (Item, Option<String>) {
        let item = match answer {
            // Somebody else made the same change meanwhile.
            EditAnswer::Done | EditAnswer::Refused(EditRefusal::Unchanged) => {
                return (Item::Done, None);
            }
            // The room changed since the user agreed: saving again asks this.
            EditAnswer::Ready | EditAnswer::Asks(_) => {
                return (Item::Failed, Some("It has a question for you".to_owned()));
            }
            EditAnswer::Failed(failure) => failed_item(*failure),
            EditAnswer::Address(AddressRefusal::Partly(Failure::Unclear)) => Item::Unclear,
            EditAnswer::Address(AddressRefusal::Partly(_)) => Item::Failed,
            _ => Item::Refused,
        };
        let why = match self.manage.rooms.get(&place) {
            Some(Some(Ok(admin))) => answer_text(kind, answer, admin),
            _ => None,
        };
        (item, why)
    }

    /// The changes panel `panel` holds, those of a space's rooms last.
    pub(super) fn manage_changes(&self, panel: u64, cx: &App) -> Vec<RoomChange> {
        let Some(state) = self.manage.panels.get(&panel) else {
            return Vec::new();
        };
        let (account, room) = state.at;
        let Some(admin) = self.admin_of(account, room) else {
            return Vec::new();
        };
        let draft = &state.draft;
        let name = state.name.read(cx).value().trim().to_owned();
        let topic = state.topic.read(cx).value().trim().to_owned();
        let mut edits = Vec::new();
        let (was_name, was_topic) = state.filled.clone().unwrap_or_default();
        if draft.encrypt_state {
            // Before a new name, which then leaves encrypted.
            edits.push(RoomEdit::EncryptState);
        }
        if name != was_name.trim() {
            edits.push(RoomEdit::Name(name));
        }
        if topic != was_topic.trim() {
            edits.push(RoomEdit::Topic(topic));
        }
        edits.extend(
            draft
                .picture
                .as_ref()
                .map(|change| RoomEdit::Picture(change.picture())),
        );
        if draft.encrypt && !draft.encrypt_state {
            edits.push(RoomEdit::Encrypt);
        }
        // The rooms the choice named, and no others.
        edits.extend(
            draft
                .join
                .map(|join| RoomEdit::Join(join, admin.let_in.clone())),
        );
        edits.extend(draft.history.map(RoomEdit::History));
        if !draft.addresses.is_empty() {
            edits.push(RoomEdit::Addresses(draft.addresses.clone()));
        }
        // After the addresses, by which the list names the room.
        edits.extend(draft.listed.map(RoomEdit::Listed));
        if !draft.levels.is_empty() {
            let levels = draft.levels.iter().map(|(name, level)| LevelChange {
                name: name.clone(),
                level: Some(*level),
            });
            edits.push(RoomEdit::Levels(levels.collect()));
        }
        let mut changes: Vec<RoomChange> = Vec::new();
        if draft.servers != ServersEdit::default() {
            edits.push(RoomEdit::Servers(draft.servers.clone()));
            if draft.rooms {
                changes.extend(self.space_rooms(account, room).into_iter().map(|room| {
                    RoomChange {
                        room,
                        edit: RoomEdit::Servers(draft.servers.clone()),
                        agreed: None,
                    }
                }));
            }
        }
        let own = edits
            .into_iter()
            .filter(|edit| !state.saved.contains(&edit.kind()))
            .map(|edit| RoomChange {
                room,
                edit,
                agreed: None,
            });
        changes.splice(0..0, own.collect::<Vec<_>>());
        if state.saved.contains(&EditKind::Servers) {
            changes.retain(|change| change.edit.kind() != EditKind::Servers);
        }
        changes
    }

    /// How many things panel `panel` would change in its own room, each
    /// address, permission and entry counted.
    pub(super) fn manage_count(&self, panel: u64, cx: &App) -> usize {
        let Some(state) = self.manage.panels.get(&panel) else {
            return 0;
        };
        self.manage_changes(panel, cx)
            .iter()
            .filter(|change| change.room == state.at.1)
            .map(|change| match &change.edit {
                RoomEdit::Levels(levels) => levels.len(),
                RoomEdit::Addresses(edit) => edit.len(),
                RoomEdit::Servers(edit) => {
                    edit.allow_add.len()
                        + edit.allow_remove.len()
                        + edit.deny_add.len()
                        + edit.deny_remove.len()
                        + usize::from(edit.ip_literals.is_some())
                }
                _ => 1,
            })
            .sum()
    }

    /// `manage::Save`: has the account say what each change would do, and
    /// goes on from there.
    fn save_manage(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, ..)) = self.managed() else {
            self.refuse("Refused: go to a room's Manage view first", cx);
            return;
        };
        if let Some(why) = self.manage.panel(panel).and_then(PanelState::holds_up) {
            self.refuse(why, cx);
            return;
        }
        if self
            .manage
            .panel(panel)
            .is_some_and(|s| s.cleaning.is_some())
        {
            self.refuse("Refused: the picture is not ready yet", cx);
            return;
        }
        let changes = self.manage_changes(panel, cx);
        if changes.is_empty() {
            self.refuse("Refused: nothing was changed", cx);
            return;
        }
        self.leave_manage_field(window, cx);
        self.run_manage(panel, changes, true, window, cx);
    }

    /// `manage::Confirm`: sends what was asked about, with the questions as
    /// they were shown.
    fn confirm_manage(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, ..)) = self.managed() else {
            return;
        };
        if self.manage.upgrade_asks(panel) {
            self.confirm_upgrade(panel, window, cx);
            return;
        }
        if !self.manage.asking(panel) {
            self.refuse("Refused: no question is waiting", cx);
            return;
        }
        self.send_manage(panel, window, cx);
    }

    /// Sends the changes that would go through, each with the question the
    /// user was shown.
    fn send_manage(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(saving) = self
            .manage
            .panels
            .get_mut(&panel)
            .and_then(|s| s.saving.take())
        else {
            return;
        };
        let changes = saving
            .changes
            .into_iter()
            .filter_map(|(change, answer)| match answer {
                Some(EditAnswer::Ready) => Some(change),
                Some(EditAnswer::Asks(question)) => Some(RoomChange {
                    agreed: Some(question),
                    ..change
                }),
                _ => None,
            })
            .collect();
        self.run_manage(panel, changes, false, window, cx);
    }

    /// `manage::Cancel`.
    fn cancel_manage(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, ..)) = self.managed() else {
            return;
        };
        let Some(state) = self.manage.panels.get_mut(&panel) else {
            return;
        };
        match state.saving.as_ref().map(|s| s.stage) {
            Some(Stage::Saving) => {
                if let Some(task) = self.manage.task(panel) {
                    self.end_task(task, cx);
                }
            }
            Some(Stage::Checking | Stage::Asked) => {
                state.drop_check();
                state.saving = None;
            }
            None => self.cancel_upgrade(panel, cx),
        }
        self.data_revision += 1;
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// `manage::Discard`.
    fn discard_manage(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, ..)) = self.managed() else {
            return;
        };
        let Some(state) = self.manage.panels.get_mut(&panel) else {
            return;
        };
        if let Some(why) = state.holds_up() {
            self.refuse(why, cx);
            return;
        }
        state.draft = Draft::default();
        state.cleaning = None;
        state.saved.clear();
        state.problems.clear();
        state.numbering = None;
        state.filled = None;
        self.fill_manage(panel, window, cx);
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Hands `changes` to the account: with `dry` to say what each would
    /// do, and otherwise to make them.
    fn run_manage(
        &mut self,
        panel: u64,
        changes: Vec<RoomChange>,
        dry: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.manage.runs += 1;
        let run = self.manage.runs;
        let Some(state) = self.manage.panels.get_mut(&panel) else {
            return;
        };
        let (account, room) = state.at;
        let (ready, stop) = Ready::new();
        let kinds: Vec<EditKind> = changes.iter().map(|change| change.edit.kind()).collect();
        let steps = changes
            .iter()
            .zip(&kinds)
            .map(|(change, kind)| About::Setting(change.room, setting_name(*kind).into()))
            .collect();
        let (answers, mut come) = tokio::sync::mpsc::unbounded_channel();
        let command = Command::Moderation(ModerationCommand::Edit {
            changes: changes.clone(),
            dry,
            stop,
            answers,
        });
        state.problems.clear();
        state.saving = Some(Saving {
            run,
            stage: if dry { Stage::Checking } else { Stage::Saving },
            changes: changes.into_iter().map(|change| (change, None)).collect(),
            stopper: None,
            task: None,
        });
        self.data_revision += 1;
        cx.notify();
        let sent = self
            .accounts
            .get(account)
            .filter(|m| !m.removed)
            .is_some_and(|m| m.handle.command(command).is_ok());
        if !sent {
            if let Some(state) = self.manage.panels.get_mut(&panel) {
                state.saving = None;
            }
            self.refuse("Refused: the account is not connected", cx);
            return;
        }
        self.manage.pending += 1;
        if dry {
            if let Some(saving) = self.manage.begun(panel) {
                saving.stopper = Some(ready.for_a_check());
            }
            cx.spawn_in(window, async move |this, cx| {
                while let Some(new) = next_answers(None, &mut come, cx).await {
                    let _updated = this.update(cx, |this, cx| {
                        this.manage_answers(run, new, cx);
                    });
                }
                let _updated = this.update_in(cx, |this, window, cx| {
                    this.manage.pending = this.manage.pending.saturating_sub(1);
                    // A preview opened again has another number by now (D960).
                    if let Some(panel) = this.manage.panel_of(run) {
                        this.manage_checked(panel, window, cx);
                    }
                    this.data_revision += 1;
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        self.drop_ended_settings(account, room, cx);
        let job = Job {
            account: Some(account),
            what: What::Settings(room),
            steps,
            ready,
        };
        let task = self.run_job(job, cx, async move |doing, this, cx| {
            let mut undone = 0_usize;
            while let Some(new) = doing.answers(&mut come, cx).await {
                undone += new.iter().filter(|(_, a)| *a != EditAnswer::Done).count();
                let _updated = this.update(cx, |this, cx| {
                    for (at, answer) in &new {
                        if let Some(kind) = kinds.get(*at) {
                            let step = this.setting_step((account, room), answer, *kind);
                            doing.heard(this, *at, step, cx);
                        }
                    }
                    this.manage_answers(run, new, cx);
                });
            }
            let _updated = this.update(cx, |this, cx| {
                doing.over(this, cx);
                this.manage.pending = this.manage.pending.saturating_sub(1);
                // A preview opened again has another number by now (D960).
                if let Some(panel) = this.manage.panel_of(run) {
                    this.manage_saved(panel, cx);
                } else {
                    this.manage.saved_aside(run);
                    // The panel is gone: the status bar says how it ended.
                    if undone == 0 {
                        this.notice = Some("The room's settings are saved".into());
                    } else {
                        this.status = Some(StatusLine::failed(
                            "Not every change of the room's settings was saved",
                        ));
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        });
        if let Some(saving) = self.manage.begun(panel) {
            saving.task = Some(task);
        }
    }

    /// Takes the answers `new` to run `run`.
    fn manage_answers(
        &mut self,
        run: u64,
        new: Vec<(usize, EditAnswer)>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(saving) = self.manage.saving_of(run) {
            for (at, answer) in new {
                if let Some((_, slot)) = saving.changes.get_mut(at) {
                    *slot = Some(answer);
                }
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The account said what each change would do: they are sent, asked
    /// about first, or the reasons against them are shown.
    fn manage_checked(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(state) = self.manage.panels.get_mut(&panel) else {
            return;
        };
        let Some(Some(Ok(admin))) = self.manage.rooms.get(&state.at) else {
            state.saving = None;
            return;
        };
        let Some(saving) = state.saving.as_mut() else {
            return;
        };
        let room = state.at.1;
        let unread = EditAnswer::Failed(Failure::Unreadable);
        // The room itself has to take every change. A room of the space that
        // cannot be changed is left out, and the end says how many.
        let problems: Vec<String> = saving
            .changes
            .iter()
            .filter(|(change, _)| change.room == room)
            .filter_map(|(change, answer)| {
                answer_text(
                    change.edit.kind(),
                    answer.as_ref().unwrap_or(&unread),
                    admin,
                )
            })
            .collect();
        if !problems.is_empty() {
            let about = saving.refused_address().cloned();
            state.saving = None;
            state.problems = problems;
            state.show_address(about.as_deref());
            return;
        }
        if saving.questions().next().is_some() {
            saving.stage = Stage::Asked;
            if self.layout.focused_panel().raw() == panel {
                self.sync_focus(window, cx);
            }
            return;
        }
        self.send_manage(panel, window, cx);
    }

    /// Every change has its answer: what was done is no change any more,
    /// and the rest says why not.
    fn manage_saved(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        let Some(state) = self.manage.panels.get_mut(&panel) else {
            return;
        };
        let Some(mut saving) = state.saving.take() else {
            return;
        };
        let room = state.at.1;
        state.note_saved(&mut saving);
        let Some(Some(Ok(admin))) = self.manage.rooms.get(&state.at) else {
            return;
        };
        if saving.questions().next().is_some() {
            // The room changed since the user was asked, so it says more
            // now: ask again.
            saving.stopper = None;
            saving.stage = Stage::Asked;
            state.saving = Some(saving);
            return;
        }
        let own = |change: &RoomChange| change.room == room;
        state.problems = saving
            .changes
            .iter()
            .filter(|(change, _)| own(change))
            .filter_map(|(change, answer)| answer_text(change.edit.kind(), answer.as_ref()?, admin))
            .collect();
        let about = saving.refused_address().cloned();
        state.show_address(about.as_deref());
        let (mut done, mut missed) = (0_usize, 0_usize);
        for (_, answer) in saving.changes.iter().filter(|(change, _)| !own(change)) {
            match answer {
                Some(EditAnswer::Done | EditAnswer::Refused(EditRefusal::Unchanged)) => done += 1,
                _ => missed += 1,
            }
        }
        if missed > 0 {
            state.problems.push(format!(
                "{} the server list; {} kept the old one.",
                counted(done, "room of the space took", "rooms of the space took"),
                counted(missed, "room", "rooms"),
            ));
        }
        if state.problems.is_empty() {
            self.notice = Some("The room's settings are saved".into());
        }
        cx.notify();
    }

    /// What the palette offers in the focused Manage view.
    pub(super) fn manage_offers(&self, cx: &App) -> Offers {
        let Some((panel, account, room)) = self.managed() else {
            return Offers::default();
        };
        let (Some(state), Some(admin)) =
            (self.manage.panels.get(&panel), self.admin_of(account, room))
        else {
            return Offers::default();
        };
        // The lines are not shown.
        if state.history.is_some() {
            return Offers::default();
        }
        let line = state
            .lines
            .get(state.selected)
            .filter(|line| admin.refuses(room, line.kind()).is_none())
            .filter(|_| !state.is_busy());
        let takes = |line: &Line| match line {
            Line::Entry(..) | Line::Address(_) => true,
            Line::Picture => admin.picture || state.draft.picture.is_some(),
            Line::Server(at) => self
                .server_now(panel, *at)
                .is_some_and(|(_, own, now)| !own && (now.by_name || !now.out)),
            _ => false,
        };
        Offers {
            save: !state.is_busy() && self.manage_count(panel, cx) > 0,
            revert: line.is_some_and(|line| self.line_changed(panel, line, cx)),
            take_off: line.is_some_and(takes),
            picture: !state.is_busy() && admin.refuses(room, EditKind::Picture).is_none(),
            resend: admin.state_encrypted && !state.is_busy(),
            upgrade: !state.is_busy() && upgrade::offered(admin).is_ok(),
        }
    }

    /// A Manage view's tab title.
    pub(super) fn manage_title(&self, reader: Reader, account: usize, room: RoomKey) -> String {
        self.accounts.get(account).map_or_else(
            || "Manage".to_owned(),
            |a| {
                let name = Self::timeline_entry(a, room).map_or("", |e| e.name.as_str());
                format!("Manage {name} - {}", a.name(reader))
            },
        )
    }

    /// A Manage view's view model.
    pub(super) fn manage_model(
        &self,
        panel: u64,
        account: usize,
        room: RoomKey,
        cx: &App,
    ) -> Option<ModelSnap> {
        let model = self.accounts.get(account)?;
        let admin = self.admin_of(account, room);
        let state = self.manage.panels.get(&panel);
        let entry = Self::timeline_entry(model, room);
        let lines = self
            .manage_lines(panel)
            .iter()
            .enumerate()
            .map(|(at, line)| {
                let value = self.line_value(panel, line, cx);
                ManageLineSnap {
                    line: line.id(at),
                    value,
                    changed: self.line_changed(panel, line, cx),
                    locked: admin.is_some_and(|a| match line {
                        Line::Version => upgrade::offered(a).is_err(),
                        _ => a.refuses(room, line.kind()).is_some(),
                    }),
                }
            })
            .collect();
        Some(ModelSnap::Manage {
            account: account + 1,
            account_label: model.label.clone(),
            room: room.0,
            room_name: entry.map_or_else(String::new, |e| e.name.clone()),
            state: match (admin, self.admin_failed(account, room)) {
                (Some(_), _) => "shown",
                (None, Some(_)) => "failed",
                (None, None) => "loading",
            },
            space: admin.is_some_and(|a| a.space),
            lines,
            selected: state.map_or(0, |s| s.selected),
            changes: self.manage_count(panel, cx),
            saving: state
                .and_then(|s| s.saving.as_ref())
                .map(|s| s.stage.name())
                .or_else(|| Some(state?.upgrading.as_ref()?.stage_name())),
            questions: state
                .and_then(|s| s.saving.as_ref())
                .filter(|s| s.stage == Stage::Asked)
                .map_or_default(|s| s.questions().map(|(_, q)| q.name()).collect()),
            problems: state.map_or(0, |s| s.problems.len()),
            history: state
                .and_then(|s| s.history.as_ref())
                .map(HistoryPage::snap),
        })
    }

    /// A line's value for a snapshot: what is chosen, without anything
    /// another person wrote.
    fn line_value(&self, panel: u64, line: &Line, cx: &App) -> String {
        let Some(state) = self.manage.panels.get(&panel) else {
            return String::new();
        };
        let Some(admin) = self.admin_of(state.at.0, state.at.1) else {
            return String::new();
        };
        let draft = &state.draft;
        let on = |on: bool| if on { "on" } else { "off" }.to_owned();
        match line {
            Line::Picture => picture_value(draft.picture.as_ref(), admin.picture).to_owned(),
            Line::Name => format!("{} chars", state.name.read(cx).value().chars().count()),
            Line::Topic => format!("{} chars", state.topic.read(cx).value().chars().count()),
            Line::NewAddress => {
                format!("{} chars", state.address.read(cx).value().chars().count())
            }
            Line::NewEntry => format!("{} chars", state.entry.read(cx).value().chars().count()),
            Line::Address(text) => state
                .address(text)
                .map_or("gone", |now| match now.stands {
                    Stands::Main => "main",
                    Stands::Listed => "listed",
                    Stands::Unlisted => "unlisted",
                    Stands::Gone => "gone",
                })
                .to_owned(),
            Line::Encrypt => on(admin.now.encrypted || state.draft.encrypt),
            Line::EncryptState => on(admin.state_encrypted || state.draft.encrypt_state),
            Line::Version => upgrade::version_text(&admin.version),
            Line::Listed => state
                .draft
                .listed
                .or(admin.listed)
                .map_or_else(|| "unknown".to_owned(), on),
            Line::IpLiterals => on(edited(admin, &state.draft).ip_literals),
            Line::Rooms => on(state.draft.rooms),
            Line::Level(name) => level_now(admin, &state.draft, name).to_string(),
            Line::Join => join_text(draft.join.unwrap_or(admin.now.join)).to_owned(),
            Line::History => self
                .manage_values(panel, line)
                .into_iter()
                .find(|(_, on)| *on)
                .map_or_default(|(text, _)| text),
            Line::Server(at) => {
                let out = state.standing.get(at).is_some_and(|s| s.out);
                if out { "shut_out" } else { "let_in" }.to_owned()
            }
            Line::Entry(half, text) => {
                let half_name = if *half == Half::Allow {
                    "allow"
                } else {
                    "deny"
                };
                if taken_off(draft, *half, text) {
                    format!("{half_name}, taken off")
                } else {
                    half_name.to_owned()
                }
            }
        }
    }

    /// Whether a line holds a change that waits to be saved.
    pub(super) fn line_changed(&self, panel: u64, line: &Line, cx: &App) -> bool {
        let Some(state) = self.manage.panels.get(&panel) else {
            return false;
        };
        if self.admin_of(state.at.0, state.at.1).is_none() || state.saved.contains(&line.kind()) {
            return false;
        }
        let draft = &state.draft;
        match line {
            Line::Picture => draft.picture.is_some(),
            Line::Name => state
                .filled
                .as_ref()
                .is_some_and(|(name, _)| state.name.read(cx).value().trim() != name.trim()),
            Line::Topic => state
                .filled
                .as_ref()
                .is_some_and(|(_, topic)| state.topic.read(cx).value().trim() != topic.trim()),
            Line::Encrypt => draft.encrypt,
            Line::EncryptState => draft.encrypt_state,
            Line::Join => draft.join.is_some(),
            Line::History => draft.history.is_some(),
            Line::Listed => draft.listed.is_some(),
            Line::Address(text) => state.address(text).is_some_and(Edited::is_changed),
            Line::Level(name) => draft.levels.contains_key(name),
            Line::IpLiterals => draft.servers.ip_literals.is_some(),
            Line::Entry(half, text) => {
                let edit = &draft.servers;
                taken_off(draft, *half, text)
                    || match half {
                        Half::Allow => edit.allow_add.contains(text),
                        Half::Deny => edit.deny_add.contains(text),
                    }
            }
            Line::Server(at) => state.standing.get(at).is_some_and(|s| s.out != s.was),
            Line::Version | Line::NewAddress | Line::NewEntry | Line::Rooms => false,
        }
    }

    /// Shows a refusal in the status line.
    fn manage_refusal(&mut self, text: String, cx: &mut Context<'_, Self>) {
        self.status = Some(StatusLine::refused(text));
        cx.notify();
    }
}

/// What there is to do in a Manage view beside selecting.
#[derive(Clone, Copy, Default)]
pub(super) struct Offers {
    /// Something was changed and could be saved or dropped.
    pub(super) save: bool,
    /// The selected line was changed.
    pub(super) revert: bool,
    /// The selected line is an address, an entry, a server or a picture
    /// `TakeOff` works on.
    pub(super) take_off: bool,
    /// The account may give the room a picture.
    pub(super) picture: bool,
    /// The room has an encrypted name, topic and so on to send again.
    pub(super) resend: bool,
    /// The room can be upgraded, or the others brought along into the one
    /// that replaced it.
    pub(super) upgrade: bool,
}

/// The list as edited so far.
pub(super) fn edited(admin: &RoomAdmin, draft: &Draft) -> Servers {
    let held = admin.servers.as_ref().ok().and_then(Option::as_ref);
    Servers::edited(held, &draft.servers)
}

/// The list an edit starts from. A room without one has the list that lets
/// every server in.
fn base(admin: &RoomAdmin) -> Servers {
    edited(admin, &Draft::default())
}

/// The entries the room has in one half of its list.
fn held(admin: &RoomAdmin, half: Half) -> Vec<String> {
    let list = base(admin);
    match half {
        Half::Allow => list.allow,
        Half::Deny => list.deny,
    }
}

/// Whether the edit takes the entry `text` off its half of the list.
pub(super) fn taken_off(draft: &Draft, half: Half, text: &str) -> bool {
    let removed = match half {
        Half::Allow => &draft.servers.allow_remove,
        Half::Deny => &draft.servers.deny_remove,
    };
    removed.iter().any(|entry| entry == text)
}

/// Puts `text` into one half of the list as edited, or takes it out.
fn entry(admin: &RoomAdmin, draft: &mut Draft, half: Half, text: &str, on: bool) {
    let held = held(admin, half);
    let edit = &mut draft.servers;
    let (add, remove) = match half {
        Half::Allow => (&mut edit.allow_add, &mut edit.allow_remove),
        Half::Deny => (&mut edit.deny_add, &mut edit.deny_remove),
    };
    put(&held, add, remove, text, on);
}

/// How the servers among `lines` stand with the list as edited.
fn standings(admin: &RoomAdmin, draft: &Draft, lines: &[Line]) -> HashMap<usize, Standing> {
    let Ok(present) = &admin.present else {
        return HashMap::new();
    };
    let shown: Vec<(usize, &str)> = lines
        .iter()
        .filter_map(|line| match line {
            Line::Server(at) => Some((*at, present.get(*at)?.name.as_str())),
            _ => None,
        })
        .collect();
    let names = || shown.iter().map(|(_, name)| *name);
    let list = edited(admin, draft);
    // An entry without a wildcard is about the one server it names, so all
    // of them can be taken off at once to see what the others say.
    let mut others = list.clone();
    let own: Vec<String> = names().map(|name| entry_of(name).to_lowercase()).collect();
    others.deny.retain(|entry| !own.contains(entry));
    let was = base(admin).lets_in(names());
    let now = list.lets_in(names());
    let without = others.lets_in(names());
    shown
        .iter()
        .zip(was.into_iter().zip(now.into_iter().zip(without)))
        .map(|((at, _), (was, (now, without)))| {
            let standing = Standing {
                out: !now,
                by_name: !now && without,
                was: !was,
            };
            (*at, standing)
        })
        .collect()
}

/// The address `text` as edited so far, if the room has it or is to.
fn address_now(admin: &RoomAdmin, draft: &Draft, text: &str) -> Option<Edited> {
    let held = admin.addresses.as_ref().ok()?;
    let edited = held.edited(&draft.addresses).into_iter();
    edited.into_iter().find(|address| address.text == text)
}

/// What an address can be, in words.
fn address_values(address: &Edited) -> &'static [(&'static str, Stands)] {
    const ALL: [(&str, Stands); 3] = [
        ("Main", Stands::Main),
        ("Listed", Stands::Listed),
        ("Not listed", Stands::Unlisted),
    ];
    let (listed, unlisted) = (ALL.first_chunk::<2>(), ALL.as_slice());
    listed
        .filter(|_| !address.can_be_unlisted)
        .map_or(unlisted, |two| two)
}

/// The level a permission has, as edited.
pub(super) fn level_now(admin: &RoomAdmin, draft: &Draft, name: &LevelName) -> i64 {
    draft
        .levels
        .get(name)
        .copied()
        .unwrap_or_else(|| admin.levels.of(name))
}

/// The levels to choose from for a permission, in words, and the one it has
/// where that has no name.
fn level_values(admin: &RoomAdmin, draft: &Draft, name: &LevelName) -> Vec<(String, i64)> {
    let everyone = level_now(admin, draft, &LevelName::UsersDefault);
    let now = level_now(admin, draft, name);
    if *name == LevelName::UsersDefault {
        // What everyone has is a number and no role.
        return Vec::new();
    }
    let mut values = vec![("Everyone".to_owned(), everyone)];
    values.extend(
        ROLES
            .iter()
            .rev()
            .filter(|(_, level)| *level > everyone)
            .map(|(name, level)| (format!("{name}s"), *level)),
    );
    if !values.iter().any(|(_, level)| *level == now) {
        values.push((now.to_string(), now));
    }
    values
}

/// The join rules offered: those of the room's version, and the one it has.
/// Letting a space's members in needs a space.
fn join_rules(admin: &RoomAdmin) -> Vec<JoinRule> {
    let mut rules: Vec<JoinRule> = admin
        .joins
        .iter()
        .copied()
        .filter(|rule| {
            !matches!(rule, JoinRule::Restricted | JoinRule::KnockRestricted)
                || !admin.let_in.is_empty()
        })
        .collect();
    if !rules.contains(&admin.now.join) {
        rules.push(admin.now.join);
    }
    rules
}

fn histories(admin: &RoomAdmin) -> Vec<History> {
    let mut all = HISTORIES.to_vec();
    if !all.contains(&admin.now.history) {
        all.push(admin.now.history);
    }
    all
}

/// Drops the changes that change nothing.
fn settle(draft: &mut Draft, admin: &RoomAdmin) {
    draft
        .picture
        .take_if(|change| *change == PictureChange::Off && !admin.picture);
    draft.encrypt &= !admin.now.encrypted;
    draft.encrypt_state &= !admin.state_encrypted;
    draft.join = draft.join.filter(|join| *join != admin.now.join);
    draft.history = draft
        .history
        .filter(|history| *history != admin.now.history);
    draft.listed = draft.listed.filter(|listed| Some(*listed) != admin.listed);
    draft
        .levels
        .retain(|name, level| admin.levels.of(name) != *level);
    if let Ok(held) = &admin.addresses {
        draft.addresses.settle(held);
    }
    if admin.servers.is_err() {
        // Nothing says what the list holds, so nothing says what changes it.
        return;
    }
    let held = base(admin);
    let edit = &mut draft.servers;
    edit.allow_add.retain(|e| !held.allow.contains(e));
    edit.allow_remove.retain(|e| held.allow.contains(e));
    edit.deny_add.retain(|e| !held.deny.contains(e));
    edit.deny_remove.retain(|e| held.deny.contains(e));
    edit.ip_literals = edit.ip_literals.filter(|ip| *ip != held.ip_literals);
}

/// What decides which lines there are, beside the room and its changes.
struct Shows<'a> {
    /// The part of a server's name typed so far.
    part: &'a str,
    /// The part of an address typed so far.
    address: &'a str,
    /// The addresses as edited, if they could be read.
    edited: Option<&'a [Edited]>,
    /// Whether the account may give the room an address.
    may_add: bool,
    /// Whether the account may turn encryption on for the name and the topic
    /// too; where it is on it has its line in any case.
    offered: bool,
}

/// How many things are not among the lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Unlisted {
    pub(super) addresses: usize,
    /// Entries of the server list, and servers.
    pub(super) servers: usize,
}

/// Puts those of `of` whose name has `part` in it among `lines`, or all of a
/// short list; how many more there are than are shown.
fn show(lines: &mut Vec<Line>, mut of: Vec<(Line, &str)>, part: &str) -> usize {
    if of.len() > SHOWN {
        of.retain(|(_, name)| name.to_lowercase().contains(part));
    }
    let more = of.len().saturating_sub(SHOWN);
    lines.extend(of.into_iter().take(SHOWN).map(|(line, _)| line));
    more
}

/// The view's lines, in order, and how many entries and servers are left
/// out. Of a list longer than [`SHOWN`], only those whose name has `part`
/// in it are lines; a shorter one stays whole, so that nothing moves under
/// the pointer as a name is typed.
fn lines(admin: &RoomAdmin, draft: &Draft, shows: &Shows<'_>) -> (Vec<Line>, Unlisted) {
    let mut lines = vec![Line::Picture, Line::Name, Line::Topic];
    if !admin.space {
        // A space has no messages to encrypt.
        lines.push(Line::Encrypt);
        if shows.offered || admin.state_encrypted {
            lines.push(Line::EncryptState);
        }
    }
    lines.extend([Line::Version, Line::Join, Line::History]);
    lines.extend(admin.listed.map(|_| Line::Listed));
    let mut unlisted = Unlisted::default();
    if let Some(edited) = shows.edited {
        // The field also finds one of many.
        if shows.may_add || edited.len() > SHOWN {
            lines.push(Line::NewAddress);
        }
        // What was just added is on top, where it is seen, and then the main
        // one.
        let (new, mut old): (Vec<_>, Vec<_>) = edited.iter().partition(|one| one.was.is_none());
        old.sort_by_key(|one| one.was != Some(Stands::Main));
        if edited.len() > SHOWN {
            // A change is never out of sight.
            old.retain(|one| one.is_changed() || one.text.to_lowercase().contains(shows.address));
            old.sort_by_key(|one| !one.is_changed());
        }
        let all = new.into_iter().rev().chain(old);
        let all = all.map(|one| (Line::Address(one.text.clone()), one.text.as_str()));
        unlisted.addresses = show(&mut lines, all.collect(), "");
    } else {
        // Its line says that they could not be read.
        lines.push(Line::NewAddress);
    }
    lines.extend(
        level_names(admin.space, &admin.levels)
            .into_iter()
            .map(Line::Level),
    );
    if admin.servers.is_err() {
        return (lines, unlisted);
    }
    let mut show = |of: Vec<(Line, &str)>| {
        unlisted.servers += show(&mut lines, of, shows.part);
    };
    show(vec![(Line::NewEntry, "")]);
    let list = base(admin);
    for (half, held, added) in [
        (Half::Deny, list.deny, &draft.servers.deny_add),
        (Half::Allow, list.allow, &draft.servers.allow_add),
    ] {
        // What was just added is on top, where it is seen.
        let entries = added.iter().rev().chain(&held);
        show(
            entries
                .map(|entry| (Line::Entry(half, entry.clone()), entry.as_str()))
                .collect(),
        );
    }
    show(vec![(Line::IpLiterals, "")]);
    if admin.space {
        show(vec![(Line::Rooms, "")]);
    }
    if let Ok(present) = &admin.present {
        show(
            present
                .iter()
                .enumerate()
                .map(|(at, server)| (Line::Server(at), server.name.as_str()))
                .collect(),
        );
    }
    (lines, unlisted)
}

/// Says to assistive technology what the fields of panel `panel` are: the
/// one-line ones, and the topic's.
fn describe_fields(
    panel: u64,
    [name, address, entry, number]: [&Entity<InputState>; 4],
    topic: &Entity<TextareaState>,
    cx: &mut App,
) {
    let of = |role: Role, label: &'static str, part: &str| {
        let id = format!("kyubi.panel.{MANAGE_VIEW}.{panel}.{part}.field");
        InputAccessibility::new(Some(role))
            .with_label(Some(label.into()))
            .with_accessibility_id(Some(id.into()))
            .with_value_exposed(false)
    };
    for (field, label, part) in [
        (name, "Name", "name"),
        (address, "New address", "new_address"),
        (entry, "Server or pattern", "new_entry"),
        (number, "Power level", "number"),
    ] {
        field.update(cx, |state, _| {
            state.set_accessibility(of(Role::TextInput, label, part));
        });
    }
    topic.update(cx, |state, _| {
        state.set_accessibility(of(Role::MultilineTextInput, "Topic", "topic"));
    });
}

impl PanelState {
    /// The state, for panel `panel` to go on with (D960). The room is read
    /// again, since nobody followed it meanwhile.
    fn brought_to(mut self, panel: u64, cx: &mut App) -> Self {
        self.panel.set(panel);
        self.stale = true;
        let fields = [&self.name, &self.address, &self.entry, &self.number];
        describe_fields(panel, fields, &self.topic, cx);
        self
    }
}

/// The state of a Manage panel that was just opened.
fn new_panel(
    panel: u64,
    at: (usize, RoomKey),
    window: &mut Window,
    cx: &mut Context<'_, Workspace>,
) -> PanelState {
    let mut field = |placeholder: &'static str| {
        cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
    };
    let name = field("No name");
    let address = field("tea-house");
    let entry = field("example.org or *.example.org");
    let number = field("50");
    let topic = cx.new(|cx| {
        TextareaState::new(window, cx)
            .auto_grow(1, 6)
            .placeholder("What is it about?")
    });
    let fields = [&name, &address, &entry, &number];
    describe_fields(panel, fields, &topic, cx);
    let shown_in = Rc::new(Cell::new(panel));
    let listener = Rc::clone(&shown_in);
    let changed = move |this: &mut Workspace, kind: EditKind, cx: &mut Context<'_, Workspace>| {
        let panel = listener.get();
        if let Some(state) = this.manage.panels.get_mut(&panel) {
            let filled = state.filled.as_ref();
            let same = match kind {
                EditKind::Name => {
                    filled.is_some_and(|(name, _)| *state.name.read(cx).value() == *name)
                }
                _ => filled.is_some_and(|(_, topic)| *state.topic.read(cx).value() == *topic),
            };
            if !same {
                state.saved.retain(|saved| *saved != kind);
                state.problems.clear();
                this.keep_changed(panel, cx);
            }
        }
        this.data_revision += 1;
        cx.notify();
    };
    let changed = Rc::new(changed);
    let renamed = Rc::clone(&changed);
    let on_name = cx.subscribe(&name, move |this, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            renamed(this, EditKind::Name, cx);
        }
    });
    let on_topic = cx.subscribe(&topic, move |this, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            changed(this, EditKind::Topic, cx);
        }
    });
    // The part of a name typed so far narrows a long list.
    let [on_address, on_entry] = [&address, &entry].map(|field| {
        let listener = Rc::clone(&shown_in);
        cx.subscribe(field, move |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.relist(listener.get(), cx);
                this.data_revision += 1;
                cx.notify();
            }
        })
    });
    PanelState {
        at,
        lines: Vec::new(),
        addresses: HashMap::new(),
        addresses_unread: false,
        standing: HashMap::new(),
        unlisted: Unlisted::default(),
        selected: 0,
        led: false,
        scroll: ScrollHandle::new(),
        name,
        topic,
        address,
        entry,
        number,
        numbering: None,
        stale: true,
        filled: None,
        topic_whole: true,
        writes_topic: false,
        draft: Draft::default(),
        cleaning: None,
        saved: Vec::new(),
        saving: None,
        history: None,
        upgrading: None,
        problems: Vec::new(),
        panel: shown_in,
        _changes: [on_name, on_topic, on_address, on_entry],
    }
}
