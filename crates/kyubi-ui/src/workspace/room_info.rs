// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The room info view
//! ([D362](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Room info](../../../../docs/ui-and-keyboard.md#room-info)):
//! a navigation panel of (account, room) that says what the room is, as the
//! panel's own account knows it (D11), with ways on to its members and its
//! search.
//!
//! `room_info::Open` (`space o i`) opens it for the room in focus, where the
//! layout core places a view beside a room (`one_place.rs`, D8, D961), and
//! asks the account's actor to follow the room
//! (`RoomInfoCommand::Open`), which reads its own store alone and sends
//! again what changes, until no room info view and no timeline shows the
//! room: a timeline's header has its topic (`topic.rs`).
//!
//! A view longer than its panel scrolls with the source panel's keys
//! (`source.rs`).
//!
//! The room's address and ID are drawn and copied, and are in no label,
//! accessibility ID or snapshot (D92).

use std::collections::HashMap;

use gpui::{
    Action, AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};
use kyubi_core::encrypted_state::Shown;
use kyubi_core::key_backup::Told;
use kyubi_core::layout::{
    AcctRef, ContextKey, PanelAccounts, PanelFacts, PanelId, PanelRole, SidePlace,
};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::encrypted_state::StateMarks;
use kyubi_matrix::account::members::{Power, Role as MemberRole};
use kyubi_matrix::account::room_info::{History, RoomDetails, RoomInfoCommand, RoomInfoEvent};
use kyubi_matrix::account::room_upgrade::Linked;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::spaces::JoinRule;

use super::badges::Badged as _;
use super::key_tip::Words;
use super::navigator_view::id_text;
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::clipboard;
use crate::scroll::scrolled;
use crate::snapshot::ModelSnap;
use crate::theme::{
    OUTLINE, OnPage as _, RADIUS_CONTROL, fonts, scaled, shape::Depth as _, spaced,
};

/// The view name in accessibility IDs and saved layouts.
pub(super) const ROOM_INFO_VIEW: &str = "room_info";

/// The room info view's actions (D25).
pub mod actions {
    gpui::actions!(
        room_info,
        [
            /// Show what the room in focus is: its topic, its address, who can
            /// join and read it.
            Open,
            /// Go to the room or the space that the focused room info is of.
            GoTo,
            /// Copy the room's address.
            CopyAddress,
            /// Copy the room's ID.
            CopyId,
            /// Save the room's message keys to a file, under a passphrase that
            /// the account's verification panel asks for.
            ExportKeys,
        ]
    );
}

/// A followed room.
enum Followed {
    /// Its account's actor has not answered yet.
    Asked,
    /// The account does not know it.
    Unknown,
    /// What it is.
    Read(Box<RoomDetails>),
}

/// The workspace's room info views.
#[derive(Default)]
pub(super) struct RoomInfoUi {
    /// The interned contexts: context key to (account, room).
    contexts: HashMap<u64, (usize, RoomKey)>,
    /// What each followed (account, room) is.
    rooms: HashMap<(usize, RoomKey), Followed>,
    /// Each open room info view's scroll position, by (panel, account,
    /// room): a panel that goes on to another room starts at the top.
    scrolls: HashMap<(u64, usize, RoomKey), ScrollHandle>,
}

impl RoomInfoUi {
    /// Where the room leads, once it was read (D1266).
    pub(super) fn linked(&self, account: usize, room: RoomKey) -> Option<&Linked> {
        match self.rooms.get(&(account, room))? {
            Followed::Read(details) => Some(&details.linked),
            Followed::Asked | Followed::Unknown => None,
        }
    }

    /// What a context key names, if it is a room info view's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.contexts
            .get(&context)
            .map(|(account, room)| PanelKind::RoomInfo(*account, *room))
    }

    /// The scroll position of room info view `panel` on (`account`, `room`),
    /// once the panel was reconciled.
    pub(super) fn scroll_of(
        &self,
        panel: u64,
        account: usize,
        room: RoomKey,
    ) -> Option<&ScrollHandle> {
        self.scrolls.get(&(panel, account, room))
    }
}

/// Who can join, in a sentence's words.
const fn join_text(rule: JoinRule) -> &'static str {
    match rule {
        JoinRule::Public => "Anyone",
        JoinRule::Invite => "People who are invited",
        JoinRule::Knock => "People who are invited; others can ask",
        JoinRule::Restricted => "Members of certain spaces, and people who are invited",
        JoinRule::KnockRestricted => {
            "Members of certain spaces, and people who are invited; others can ask"
        }
        JoinRule::Private => "Nobody new",
        JoinRule::Other => "Not known",
    }
}

/// Who can read the messages, and from when.
const fn history_text(history: History) -> &'static str {
    match history {
        History::World => "Anyone, without joining",
        History::Shared => "Members, from the beginning",
        History::Invited => "Members, from when they were invited",
        History::Joined => "Members, from when they joined",
        History::Other => "Not known",
    }
}

/// A role and its power level.
pub(super) fn role_text(role: MemberRole, power: Power) -> String {
    let name = match role {
        MemberRole::Creator => "Creator",
        MemberRole::Administrator => "Admin",
        MemberRole::Moderator => "Moderator",
        MemberRole::User => "Member",
    };
    match power {
        Power::Creator => name.to_owned(),
        Power::Level(level) => format!("{name}, power {level}"),
    }
}

/// How many are in the room.
/// What there is to say of the `what` of a room whose state is encrypted, if
/// it isn't simply the encrypted one.
pub(super) fn state_note(what: &str, shown: Shown) -> Option<String> {
    match shown {
        Shown::Nothing | Shown::Plain | Shown::Sealed => None,
        Shown::PlainMarked => Some(format!(
            "The {what} is not encrypted. The homeserver can read it."
        )),
        Shown::SealedDespitePlain => Some(format!(
            "Somebody set a {what} later that is not encrypted. It is not shown."
        )),
        Shown::Locked => Some(format!(
            "The {what} is encrypted, and nobody has sent you its key. \
             Ask a moderator to send it again."
        )),
        Shown::PlainWhileLocked => Some(format!(
            "The {what} is encrypted now, and nobody has sent you its key. \
             This one is from before, and the homeserver can read it."
        )),
    }
}

/// Where the room's keys go from this device. Nothing here says that they are
/// nowhere else: other clients back up what they like.
fn key_backup_text(details: &RoomDetails) -> Option<String> {
    let (says, earlier) = match details.room_keys {
        Told::Unencrypted => return None,
        Told::Unknown => {
            let encrypted = details.encrypted == Some(true);
            return encrypted.then(|| "Not known".to_owned());
        }
        Told::Goes => return Some("This device puts the room's keys there".to_owned()),
        Told::NoBackup { earlier } => ("This device puts no keys in a backup", earlier),
        Told::Stays { earlier } => ("This device keeps the room's keys out of it", earlier),
        Told::Waits { earlier } => (
            "This device keeps the room's keys out of it until your settings can be read",
            earlier,
        ),
    };
    let rest = if earlier {
        "Earlier ones are in it and stay there"
    } else {
        "There may still be some from before or from your other clients"
    };
    Some(format!("{says}. {rest}"))
}

/// The name of where a room's keys go, for the snapshot.
const fn key_backup_name(told: Told) -> Option<&'static str> {
    match told {
        Told::Unencrypted | Told::Unknown => None,
        Told::NoBackup { .. } => Some("no_backup"),
        Told::Goes => Some("goes"),
        Told::Stays { .. } => Some("stays"),
        Told::Waits { .. } => Some("waits"),
    }
}

fn members_text(details: &RoomDetails) -> String {
    if details.invited == 0 {
        details.joined.to_string()
    } else {
        format!("{}, and {} invited", details.joined, details.invited)
    }
}

impl Workspace {
    /// Makes context `key`, a restored panel's, the info of (account,
    /// room), as `adopt_members_context` does for a members view.
    pub(super) fn adopt_room_info_context(&mut self, key: u64, account: usize, room: RoomKey) {
        self.room_info.contexts.insert(key, (account, room));
    }

    /// The context key of (account, room)'s info, interned on first use.
    fn room_info_context(&mut self, account: usize, room: RoomKey) -> ContextKey {
        let interned = self.pick_key(
            self.room_info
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
        self.room_info.contexts.insert(key, (account, room));
        ContextKey::new(key)
    }

    /// `room_info::Open`: opens the info of the room in focus, through the
    /// panel's account.
    pub(super) fn open_room_info(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((account, room)) = self.room_in_focus() else {
            self.status = Some("Refused: go to a room first".into());
            cx.notify();
            return;
        };
        self.show_room_info(account, room, window, cx);
    }

    /// Opens the info of (`account`, `room`) beside the focused panel.
    pub(super) fn show_room_info(
        &mut self,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let from = self.layout.focused_panel();
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let facts = PanelFacts {
            context: self.room_info_context(account, room),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        // The way there from the topic's card.
        self.topics.close(from.raw());
        self.open_beside(from, facts, SidePlace::Beside, window, cx);
    }

    /// Forgets the rooms of account `index`, which left the window.
    pub(super) fn forget_room_info_account(&mut self, index: usize) {
        self.room_info
            .rooms
            .retain(|(account, _), _| *account != index);
        self.room_info
            .scrolls
            .retain(|(_, account, _), _| *account != index);
    }

    /// Has account `index`'s actor, which is another than before, follow the
    /// rooms info views show of it.
    pub(super) fn room_info_again(&self, index: usize) {
        let Some(model) = self.accounts.get(index) else {
            return;
        };
        for (_, room) in self.room_info.rooms.keys().filter(|(of, _)| *of == index) {
            let _sent = model
                .handle
                .command(Command::RoomInfo(RoomInfoCommand::Open { room: *room }));
        }
    }

    /// Follows every room an info view or a timeline shows, and stops
    /// following those none shows any more.
    pub(super) fn reconcile_room_info(&mut self) {
        let open: Vec<(u64, usize, RoomKey)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::RoomInfo(account, room) => Some((p.raw(), account, room)),
                _ => None,
            })
            .collect();
        self.room_info.scrolls.retain(|key, _| open.contains(key));
        let shown: Vec<(usize, RoomKey)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::RoomInfo(account, room) => Some((account, room)),
                PanelKind::Timeline(account, room) if !self.not_joined_yet(account, room) => {
                    Some((account, room))
                }
                _ => None,
            })
            .collect();
        for key in open {
            self.room_info.scrolls.entry(key).or_default();
        }
        let tell = |account: usize, command| {
            if let Some(model) = self.accounts.get(account) {
                // A stopped actor follows nothing any more.
                let _stopped = model.handle.command(Command::RoomInfo(command));
            }
        };
        self.room_info.rooms.retain(|(account, room), _| {
            let kept = shown.contains(&(*account, *room));
            if !kept {
                tell(*account, RoomInfoCommand::Close { room: *room });
            }
            kept
        });
        for (account, room) in shown {
            self.room_info
                .rooms
                .entry((account, room))
                .or_insert_with(|| {
                    tell(account, RoomInfoCommand::Open { room });
                    Followed::Asked
                });
        }
    }

    /// Takes what `account`'s actor sent about a followed room.
    pub(super) fn room_info_event(
        &mut self,
        account: usize,
        event: RoomInfoEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let RoomInfoEvent::Read { room, details } = event;
        if let Some(held) = self.room_info.rooms.get_mut(&(account, room)) {
            let was = std::mem::replace(held, details.map_or(Followed::Unknown, Followed::Read));
            let same = match (&was, &*held) {
                (Followed::Read(was), Followed::Read(now)) => was.topic == now.topic,
                _ => true,
            };
            if !same {
                self.mask_topic((account, room));
            }
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// What (account, room) is, once the actor said.
    pub(super) fn room_details(&self, account: usize, room: RoomKey) -> Option<&RoomDetails> {
        match self.room_info.rooms.get(&(account, room))? {
            Followed::Read(details) => Some(details),
            Followed::Asked | Followed::Unknown => None,
        }
    }

    /// Whether the actor is asked what (account, room) is, answered or not.
    pub(super) fn follows_room(&self, account: usize, room: RoomKey) -> bool {
        self.room_info.rooms.contains_key(&(account, room))
    }

    /// The room that room info view `panel` is of.
    fn info_of(&self, panel: PanelId) -> Option<(usize, RoomKey)> {
        match self.panel_kind(panel) {
            PanelKind::RoomInfo(account, room) => Some((account, room)),
            _ => None,
        }
    }

    /// Whether `room_info::GoTo` has somewhere to go.
    pub(super) fn info_goes_on(&self, panel: PanelId) -> bool {
        self.info_of(panel)
            .is_some_and(|(account, room)| self.membership_of(account, room).is_some())
    }

    /// `room_info::GoTo`: goes to the timeline of the room that the focused
    /// room info view is of, or to the tab of the space.
    pub(super) fn go_to_info(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let Some((account, room)) = self.info_of(panel) else {
            return self.say("Refused: go to a room's info first", cx);
        };
        if !self.info_goes_on(panel) {
            return self.say("Refused: this account no longer has the room", cx);
        }
        self.status = None;
        let space = self.listed_space(account, room) && !self.not_joined_yet(account, room);
        self.go_to_joined(account, room, space, window, cx);
    }

    /// Whether the focused room info view has an address to copy.
    pub(super) fn info_has_address(&self, panel: PanelId) -> bool {
        match self.panel_kind(panel) {
            PanelKind::RoomInfo(account, room) => self
                .room_details(account, room)
                .is_some_and(|d| d.address.is_some()),
            _ => false,
        }
    }

    /// `room_info::ExportKeys`: has the account's verification panel ask for
    /// the passphrase of a file with the room's keys.
    pub(super) fn export_room_keys(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let PanelKind::RoomInfo(account, room) = self.panel_kind(self.layout.focused_panel())
        else {
            self.status = Some("Refused: go to a room's info first".into());
            cx.notify();
            return;
        };
        let details = self.room_details(account, room);
        if details.is_some_and(|d| d.encrypted == Some(false)) {
            self.status = Some("Refused: the room is not encrypted and has no keys".into());
            cx.notify();
            return;
        }
        self.export_keys_of(account, Some(room), window, cx);
    }

    /// `room_info::CopyAddress` and `CopyId`: puts the focused room info
    /// view's address or ID on the clipboard.
    pub(super) fn copy_room_name(&mut self, address: bool, cx: &mut Context<'_, Self>) {
        let PanelKind::RoomInfo(account, room) = self.panel_kind(self.layout.focused_panel())
        else {
            self.status = Some("Refused: go to a room's info first".into());
            cx.notify();
            return;
        };
        let text = self.room_details(account, room).and_then(|d| {
            if address {
                d.address.clone()
            } else {
                Some(d.id.clone())
            }
        });
        self.status = Some(match text {
            Some(text) => StatusLine::copied(
                if address { "Room address" } else { "Room ID" },
                clipboard::copy(&text, self.origin(account).as_ref(), cx),
            ),
            None if address => "Refused: the room has no address".into(),
            None => "Refused: the room is not read yet".into(),
        });
        cx.notify();
    }

    /// A room info view's tab title.
    pub(super) fn room_info_title(&self, reader: Reader, account: usize, room: RoomKey) -> String {
        self.accounts.get(account).map_or_else(
            || "Room info".to_owned(),
            |a| format!("About {} - {}", a.room_name(room), a.name(reader)),
        )
    }

    /// Draws a room info view.
    pub(super) fn render_room_info(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let id = format!("kyubi.panel.{ROOM_INFO_VIEW}.{p}");
        let Some(details) = self.room_details(account, room) else {
            let text = match self.room_info.rooms.get(&(account, room)) {
                Some(Followed::Unknown) => "This account no longer has the room",
                _ => "Reading the room",
            };
            return div()
                .id(SharedString::from(format!("room-info-{p}-state")))
                .role(Role::Status)
                .aria_label(text)
                .accessibility_id(format!("{id}.state"))
                .p(scaled(12.))
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(text)
                .into_any_element();
        };
        let space = self.listed_space(account, room);
        let name = if details.name.is_empty() {
            "A room without a name"
        } else {
            &details.name
        };
        let head = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(12.))
            .child(self.room_face(account, room, details.face, name, 56.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(scaled(2.))
                    .child(
                        div()
                            .id(SharedString::from(format!("room-info-{p}-name")))
                            .role(Role::Heading)
                            .aria_label(name.to_owned())
                            .accessibility_id(format!("{id}.name"))
                            .text_size(scaled(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::emoji::text(name.to_owned())),
                    )
                    .child(div().text_size(scaled(12.)).text_color(t.text_muted).child(
                        match (space, details.direct) {
                            (true, _) => "Space",
                            (false, true) => "Direct chat",
                            (false, false) => "Room",
                        },
                    )),
            );
        let ways = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(scaled(6.))
            // No way to where the user is already.
            .children(self.panels_of(account, room).is_empty().then(|| {
                let label = if space {
                    "Go to the space"
                } else {
                    "Go to the room"
                };
                let (part, go) = ("go", Box::new(actions::GoTo));
                self.info_button((ROOM_INFO_VIEW, p), part, Icon::ChevronRight, label, go)
            }))
            // A space has no messages to speak of.
            .children((!space).then(|| {
                self.info_button(
                    (ROOM_INFO_VIEW, p),
                    "search",
                    Icon::Search,
                    "Search messages",
                    Box::new(super::search::actions::InRoom),
                )
            }))
            .child(self.info_button(
                (ROOM_INFO_VIEW, p),
                "members",
                Icon::Members,
                "Members",
                Box::new(super::members::actions::OpenMembers),
            ))
            .child(self.info_button(
                (ROOM_INFO_VIEW, p),
                "manage",
                Icon::Pencil,
                if space { "Manage space" } else { "Manage room" },
                Box::new(super::manage::actions::Open),
            ))
            .children((!space && details.encrypted == Some(true)).then(|| {
                self.info_button(
                    (ROOM_INFO_VIEW, p),
                    "export_keys",
                    Icon::Save,
                    "Export its message keys",
                    Box::new(actions::ExportKeys),
                )
            }))
            // An invitation has no settings of its own yet (D146).
            .children((!self.not_joined_yet(account, room)).then(|| {
                self.info_button(
                    (ROOM_INFO_VIEW, p),
                    "settings",
                    Icon::Settings,
                    "Settings",
                    Box::new(super::room_settings::actions::OpenSettings { space: false }),
                )
            }))
            .children((!self.not_joined_yet(account, room)).then(|| {
                self.info_button(
                    (ROOM_INFO_VIEW, p),
                    "map",
                    Icon::Globe,
                    "Show in network map",
                    Box::new(super::network_map::actions::ShowRoom::default()),
                )
            }))
            .children(details.linked.new_room.as_ref().map(|_| {
                self.info_button(
                    (ROOM_INFO_VIEW, p),
                    "new_room",
                    Icon::Forward,
                    "Go to the new room",
                    Box::new(super::upgrade::ways::GoToNewRoom),
                )
            }))
            .children(details.linked.old_room.as_ref().map(|_| {
                self.info_button(
                    (ROOM_INFO_VIEW, p),
                    "old_room",
                    Icon::Back,
                    "Go to the older room",
                    Box::new(super::upgrade::ways::GoToOldRoom),
                )
            }));
        let encrypted = match details.encrypted {
            Some(true) => "End-to-end encrypted",
            Some(false) => "Not encrypted",
            None => "Not known",
        };
        let facts = [
            ("members", "Members", Some(members_text(details))),
            (
                "messages",
                "Messages",
                (!space).then(|| encrypted.to_owned()),
            ),
            (
                "state",
                "Name, topic and picture",
                details
                    .sealed
                    .map(|_| "Encrypted too, where nothing else is said".to_owned()),
            ),
            (
                "key_backup",
                "Key backup",
                key_backup_text(details).filter(|_| !space),
            ),
            (
                "join",
                "Who can join",
                Some(join_text(details.join_rule).to_owned()),
            ),
            (
                "history",
                "Who can read earlier messages",
                Some(history_text(details.history).to_owned()),
            ),
            (
                "role",
                "Your role",
                details.own.map(|(role, power)| role_text(role, power)),
            ),
            (
                "version",
                "Room version",
                details.version.clone().map(|version| {
                    if details.linked.replaced {
                        format!("{version}, replaced by another room")
                    } else {
                        version
                    }
                }),
            ),
        ];
        let body = div()
            .id(SharedString::from(format!("room-info-{p}-body")))
            .child(
                div()
                    .on_page(self.page_width)
                    .p(scaled(16.))
                    .flex()
                    .flex_col()
                    .gap(scaled(16.))
                    .child(head)
                    .children(details.topic.as_ref().map(|topic| {
                        let edit = details.may_set_topic.then(|| {
                            self.icon_button(
                                format!("{id}.edit_topic"),
                                Icon::Pencil,
                                "Edit the topic",
                                false,
                                Some(p),
                                Box::new(super::topic::actions::Edit),
                            )
                        });
                        let topic =
                            self.draw_topic((ROOM_INFO_VIEW, p), (account, room), topic, cx);
                        div()
                            .flex()
                            .flex_row()
                            .gap(scaled(8.))
                            .child(div().flex_1().min_w_0().child(topic))
                            .children(edit)
                    }))
                    .children(self.state_notes(&format!("room-info-{p}"), &id, details.sealed))
                    .child(ways)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .children(facts.into_iter().filter_map(|(part, label, value)| {
                                Some(self.info_line((ROOM_INFO_VIEW, p), part, label, value?))
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(scaled(8.))
                            .children(details.address.as_ref().map(|address| {
                                self.info_name(
                                    (ROOM_INFO_VIEW, p),
                                    ("address", "Address", "Copy the address"),
                                    address,
                                    Box::new(actions::CopyAddress),
                                )
                            }))
                            .child(self.info_name(
                                (ROOM_INFO_VIEW, p),
                                ("id", "Room ID", "Copy the room ID"),
                                &details.id,
                                Box::new(actions::CopyId),
                            )),
                    ),
            );
        let body = scrolled(
            format!("room-info-{p}-scroll"),
            div().flex_grow(1.).min_h_0(),
            body,
        );
        let body = match self.room_info.scroll_of(p, account, room) {
            Some(handle) => body.track(handle),
            None => body,
        };
        div()
            .flex()
            .flex_col()
            .flex_grow(1.)
            .min_h_0()
            .child(body)
            .children(
                self.render_link_ask(p, false)
                    .map(|ask| div().flex_none().px(scaled(14.)).child(ask)),
            )
            .into_any_element()
    }

    /// What there is to say of how a room with encrypted state has its name,
    /// topic and picture, in the view `id`.
    fn state_notes(&self, view: &str, id: &str, marks: Option<StateMarks>) -> Vec<AnyElement> {
        let Some(marks) = marks else {
            return Vec::new();
        };
        [
            ("name", marks.name),
            ("topic", marks.topic),
            ("picture", marks.avatar),
        ]
        .into_iter()
        .filter_map(|(what, shown)| {
            let text = state_note(what, shown)?;
            Some(
                div()
                    .id(SharedString::from(format!("{view}-{what}-note")))
                    .role(Role::Note)
                    .aria_label(text.clone())
                    .accessibility_id(format!("{id}.{what}_note"))
                    .text_size(scaled(12.))
                    .line_height(scaled(17.))
                    .text_color(self.tokens.text_muted)
                    .child(text)
                    .into_any_element(),
            )
        })
        .collect()
    }

    /// A way on from panel `p`, a `view`, as a button with its words.
    pub(super) fn info_button(
        &self,
        (view, p): (&str, u64),
        part: &str,
        which: Icon,
        label: &'static str,
        action: Box<dyn Action>,
    ) -> AnyElement {
        let t = &self.tokens;
        div()
            .id(SharedString::from(format!("{view}-{p}-{part}")))
            .role(Role::Button)
            .aria_label(label)
            .key_tipped(self.badge_tip(
                Words::OnButton(label.into()),
                Some(p),
                action.boxed_clone(),
            ))
            .pressable(
                format!("kyubi.panel.{view}.{p}.{part}"),
                crate::a11y::click_handler(Some(p), action),
            )
            .cursor_pointer()
            .h(scaled(30.))
            .px(scaled(12.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .stands_out(false)
            .border_color(t.divider)
            .bg(t.surface_raised)
            .hover(|d| d.border_color(t.border))
            .text_size(scaled(12.5))
            .child(icon(which, 14.).text_color(t.text_muted))
            .child(label)
            .into_any_element()
    }

    /// One thing panel `p`, a `view`, says: what, and the answer beside it.
    pub(super) fn info_line(
        &self,
        at: (&str, u64),
        part: &str,
        label: &'static str,
        value: String,
    ) -> AnyElement {
        self.info_line_of(at, part, (label, &value.clone()), value)
    }

    /// The same with an answer that is drawn as `value`, and of which a
    /// screen reader hears `said`.
    pub(super) fn info_line_of(
        &self,
        (view, p): (&str, u64),
        part: &str,
        (label, said): (&'static str, &str),
        value: impl IntoElement,
    ) -> AnyElement {
        let t = &self.tokens;
        div()
            .id(SharedString::from(format!("{view}-{p}-fact-{part}")))
            .role(Role::Paragraph)
            .aria_label(format!("{label}: {said}"))
            .accessibility_id(format!("kyubi.panel.{view}.{p}.fact.{part}"))
            .py(spaced(7.))
            .flex()
            .flex_row()
            // In a narrow panel the answer goes under what it answers.
            .flex_wrap()
            .gap_x(scaled(12.))
            .border_b(OUTLINE)
            .border_color(t.divider)
            .text_size(scaled(12.5))
            .child(
                div()
                    .flex_none()
                    .w(scaled(200.))
                    .max_w_full()
                    .text_color(t.text_muted)
                    .child(label),
            )
            .child(div().flex_1().min_w(scaled(140.)).child(value))
            .into_any_element()
    }

    /// An identifier panel `p`, a `view`, shows, with its copy button. What
    /// it is, is drawn and in no label (D92).
    pub(super) fn info_name(
        &self,
        (view, p): (&str, u64),
        (part, label, copy): (&str, &'static str, &'static str),
        text: &str,
        action: Box<dyn Action>,
    ) -> AnyElement {
        let t = &self.tokens;
        let room = text.strip_prefix('!');
        let (sigil, rest) = (room.map(|_| "!"), room.unwrap_or(text));
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(label),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .font_family(fonts::code())
                            .text_size(scaled(12.))
                            // A line may break behind a `!`, which would
                            // stand alone above the rest of a long room ID.
                            .children(sigil.map(|sigil| div().flex_none().child(sigil)))
                            .child(
                                div()
                                    .debug_selector(|| format!("{view}-{p}-{part}"))
                                    .flex_1()
                                    .min_w_0()
                                    .child(id_text(rest.to_owned(), &[rest])),
                            ),
                    ),
            )
            .child(self.icon_button(
                format!("kyubi.panel.{view}.{p}.copy_{part}"),
                Icon::Copy,
                copy,
                false,
                Some(p),
                action,
            ))
            .into_any_element()
    }

    /// A room info view's view model.
    pub(super) fn room_info_model(&self, account: usize, room: RoomKey) -> Option<ModelSnap> {
        let model = self.accounts.get(account)?;
        let held = self.room_info.rooms.get(&(account, room));
        let details = self.room_details(account, room);
        Some(ModelSnap::RoomInfo {
            account: account + 1,
            account_label: model.label.clone(),
            room: room.0,
            room_name: model.room_name(room),
            state: match held {
                Some(Followed::Read(_)) => "shown",
                Some(Followed::Unknown) => "unknown",
                Some(Followed::Asked) | None => "loading",
            },
            topic: details
                .and_then(|d| d.topic.as_ref())
                .map(|topic| topic.text.to_string()),
            has_address: details.is_some_and(|d| d.address.is_some()),
            joined: details.map_or(0, |d| d.joined),
            invited: details.map_or(0, |d| d.invited),
            encrypted: details.and_then(|d| d.encrypted),
            join_rule: details.map(|d| d.join_rule.name()),
            history: details.map(|d| d.history.name()),
            role: details.and_then(|d| d.own).map(|(role, _)| role.name()),
            version: details.and_then(|d| d.version.clone()),
            key_backup: details.and_then(|d| key_backup_name(d.room_keys)),
        })
    }
}
