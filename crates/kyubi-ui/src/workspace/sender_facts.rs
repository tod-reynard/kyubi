// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What this device knows of the sender of an invitation, for the
//! invitation's page
//! ([D282](../../../../docs/architecture.md#decision-records)): whether the
//! account has verified them, the rooms and the spaces it shares with them,
//! and whether the invitation says that the room is encrypted.
//!
//! It states facts and gives no verdict, and says where a fact is only what
//! this device has met. Nothing here asks a server for anything: the account
//! read it all from its store (`kyubi_matrix::account::membership`).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, div,
};
use kyubi_matrix::account::membership::{CommonRoom, InCommon, Invitation};
use kyubi_matrix::account::person::Verified;

use super::Workspace;
use super::identity::Element;
use super::people::{label_of, plain_name};
use crate::assets::{Icon, icon};
use crate::theme::{Mark, OUTLINE, RADIUS_CONTROL, mark_icon, scaled, spaced};

/// What is said beside those it knows of.
const MAY_BE_MORE: &str = "Those this device knows of. There may be more.";

/// "3 rooms in common", for `all` of a kind.
fn counted(all: usize, one: &str, many: &str) -> String {
    match all {
        1 => format!("1 {one} in common"),
        n => format!("{n} {many} in common"),
    }
}

/// How a fact is coloured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tone {
    Good,
    Warning,
    Plain,
}

/// One fact in words, with its name in accessibility IDs and its icon.
pub(super) struct Fact {
    pub(super) name: &'static str,
    pub(super) words: String,
    pub(super) tone: Tone,
    icon: Icon,
}

/// The facts of `read` that are one line each.
pub(super) fn facts(read: &Invitation) -> Vec<Fact> {
    let mut all = Vec::new();
    let mut add = |name, icon, tone, words| {
        all.push(Fact {
            name,
            words,
            tone,
            icon,
        });
    };
    let who = label_of(&read.inviter);
    match read.verified {
        Verified::Yes => add(
            "verified",
            Icon::ShieldCheck,
            Tone::Good,
            format!("This account has verified {who}"),
        ),
        Verified::Changed => add(
            "verified",
            Icon::ShieldWarning,
            Tone::Warning,
            format!("This account had verified {who}, whose identity has changed since"),
        ),
        // That holds for nearly everyone, and says little.
        Verified::No | Verified::Unknown => {}
    }
    // A space holds no messages to encrypt.
    if read.encrypted && !read.space {
        add(
            "encryption",
            Icon::Lock,
            Tone::Good,
            "The invitation says that this room is encrypted".to_owned(),
        );
    } else if !read.space {
        add(
            "encryption",
            Icon::Info,
            Tone::Plain,
            "The invitation does not say whether this room is encrypted".to_owned(),
        );
    }
    if none_known(read) {
        add(
            "common",
            Icon::Info,
            Tone::Plain,
            "This device knows of no room or space you share with them. Opening their profile asks your server".to_owned(),
        );
    }
    all
}

/// What the device knows of the sender on one line, for a list of
/// invitations: the verification, what is shared, and the encryption where
/// the invitation says so. That it is to a space comes first.
pub(super) fn known_in_short(read: &Invitation) -> String {
    let mut known = Vec::new();
    if read.space {
        known.push("To a space".to_owned());
    }
    match read.verified {
        Verified::Yes => known.push("Verified".to_owned()),
        Verified::Changed => known.push("Verified before, and their identity changed".to_owned()),
        Verified::No | Verified::Unknown => {}
    }
    if read.rooms.all > 0 {
        known.push(counted(read.rooms.all, "room", "rooms"));
    }
    if read.spaces.all > 0 {
        known.push(counted(read.spaces.all, "space", "spaces"));
    }
    if none_known(read) {
        known.push("No room in common known here".to_owned());
    }
    if read.encrypted && !read.space {
        known.push("Encrypted".to_owned());
    }
    known.join(" · ")
}

/// Whether the device knows of nothing the account shares with the sender.
const fn none_known(read: &Invitation) -> bool {
    read.rooms.all == 0 && read.spaces.all == 0
}

impl Workspace {
    /// The facts, as the page of panel `p` shows them for its `account`.
    pub(super) fn sender_facts(&self, p: u64, account: usize, read: &Invitation) -> AnyElement {
        let t = &self.tokens;
        div()
            .debug_selector(|| format!("invitation-{p}-facts"))
            .w_full()
            .px(scaled(12.))
            .py(spaced(10.))
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .text_size(scaled(12.5))
            .children(facts(read).into_iter().map(|fact| self.fact(p, fact)))
            .children(self.in_common(p, account, "room", &read.rooms))
            .children(self.in_common(p, account, "space", &read.spaces))
            .when(!none_known(read), |d| {
                d.child(
                    div()
                        .text_size(scaled(11.5))
                        .text_color(t.text_muted)
                        .child(MAY_BE_MORE),
                )
            })
            .into_any_element()
    }

    /// One fact in words, after its icon.
    fn fact(&self, p: u64, fact: Fact) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.panel.timeline.{p}.invitation.{}", fact.name);
        let fact_icon = match fact.tone {
            Tone::Good => mark_icon(t, fact.icon, 14., Mark::Safe, &t.grounds()),
            Tone::Warning => mark_icon(t, fact.icon, 14., Mark::Careful, &t.grounds()),
            Tone::Plain => icon(fact.icon, 14.)
                .text_color(t.text_muted)
                .into_any_element(),
        };
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Note)
            .aria_label(fact.words.clone())
            .accessibility_id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(fact_icon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(t.text)
                    .child(crate::emoji::text(fact.words)),
            )
            .into_any_element()
    }

    /// The shared rooms, or the shared spaces, under how many there are;
    /// none where there is none.
    fn in_common(
        &self,
        p: u64,
        account: usize,
        kind: &'static str,
        common: &InCommon,
    ) -> Option<AnyElement> {
        if common.all == 0 {
            return None;
        }
        let t = &self.tokens;
        let many = if kind == "space" { "spaces" } else { "rooms" };
        let heading = counted(common.all, kind, many);
        let id = format!("kyubi.panel.timeline.{p}.invitation.{many}");
        let of = common.listed.len();
        let left_out = common.all.saturating_sub(of);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(scaled(5.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(heading.clone()),
                )
                .child(
                    div()
                        .id(SharedString::from(id.clone()))
                        .role(Role::List)
                        .aria_label(heading)
                        .accessibility_id(id)
                        .flex()
                        .flex_col()
                        .gap(scaled(5.))
                        .children(
                            common
                                .listed
                                .iter()
                                .enumerate()
                                .map(|(at, room)| self.common_room(p, account, room, (at, of))),
                        ),
                )
                .children((left_out > 0).then(|| {
                    div()
                        .text_color(t.text_muted)
                        .child(format!("and {left_out} more"))
                }))
                .into_any_element(),
        )
    }

    /// One shared room, or space, marked where anybody can join it.
    fn common_room(
        &self,
        p: u64,
        account: usize,
        room: &CommonRoom,
        (at, of): (usize, usize),
    ) -> AnyElement {
        const OPEN: &str = "Anyone can join";
        let t = &self.tokens;
        let name = Some(plain_name(&room.name))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "A room without a name".to_owned());
        let label = if room.public {
            format!("{name}, {OPEN}")
        } else {
            name.clone()
        };
        let id = format!("kyubi.panel.timeline.{p}.invitation.common.{}", room.room.0);
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector(|| format!("invitation-{p}-common-{}", room.room.0))
            .role(Role::ListItem)
            .aria_label(label)
            .accessibility_id(id)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(of)
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(self.room_avatar(
                account,
                room.room,
                room.face,
                &name,
                20.,
                Element::RoomListAvatar,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(crate::emoji::text(name)),
            )
            .when(room.public, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_size(scaled(11.5))
                        .text_color(t.text_muted)
                        .child(OPEN),
                )
            })
            .into_any_element()
    }
}
