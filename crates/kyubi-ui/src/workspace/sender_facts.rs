// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What this device knows of the sender of an invitation, for the
//! invitation's page
//! ([D282](../../../../docs/architecture.md#decision-records)): whether the
//! account has verified them, the rooms and the spaces the profile's accounts
//! share with them, and whether the invitation says that the room is
//! encrypted.
//!
//! It states facts and gives no verdict, and says where a fact is only what
//! this device has met. Nothing here asks a server for anything: the accounts
//! read it all from their stores. What they share with the sender is what a
//! person view of the sender lists (`shared_rooms.rs`, D442), for which the
//! page has the sender followed as a view that came back with its window
//! does.

use gpui::{
    AnyElement, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, div,
};
use kyubi_core::membership::{JoinRule, Met, common};
use kyubi_matrix::account::membership::{Invitation, shown_name};
use kyubi_matrix::account::person::Verified;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use super::identity::Element;
use super::key_tip::Words;
use super::membership::CommonSnap;
use super::people::label_of;
use super::shared_rooms::{BADGES, Shared};
use crate::accounts::{Reader, Text};
use crate::assets::{Icon, icon};
use crate::theme::{Mark, OUTLINE, RADIUS_CONTROL, mark_icon, scaled, spaced};

/// What is said where they know of nothing in common.
const NONE_KNOWN: &str = "This device knows of no room or space you share with them";
/// The same while there may be some that are not known yet.
const NONE_YET: &str = "No room or space you share with them is known so far";
/// The side of an account's badge, in design pixels.
const BADGE: f32 = 16.;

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

/// The facts of `read` that are one line each. `none` says that nothing in
/// common is known, where that is so.
pub(super) fn facts(read: &Invitation, none: Option<String>) -> Vec<Fact> {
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
    if read.state_encrypted {
        let what = if read.space { "space" } else { "room" };
        add(
            "encrypted_name",
            Icon::Lock,
            Tone::Plain,
            format!(
                "This {what}'s name and topic are encrypted, and an invitation cannot show them. \
                 What stands here may be an older name, or the people in it"
            ),
        );
    }
    if let Some(none) = none {
        add("common", Icon::Info, Tone::Plain, none);
    }
    all
}

/// What the profile's accounts share with the sender of an invitation, as far
/// as their stores know.
pub(super) struct Common<'a> {
    pub(super) rooms: Listed<'a>,
    pub(super) spaces: Listed<'a>,
    /// What is said below them of how much is known; of nobody in common, in
    /// their place.
    pub(super) note: Option<String>,
}

impl Common<'_> {
    const fn is_empty(&self) -> bool {
        self.rooms.all == 0 && self.spaces.all == 0
    }
}

/// The shared rooms, or the shared spaces, that a page lists.
pub(super) struct Listed<'a> {
    /// How many there are, listed or not (JL-10).
    pub(super) all: usize,
    /// Those listed, in the core's order (JL-9).
    pub(super) shown: Vec<&'a Shared>,
}

impl<'a> Listed<'a> {
    fn of(shared: &'a [Shared]) -> Self {
        let met: Vec<Met> = shared
            .iter()
            .map(|room| Met {
                here: true,
                rule: rule_of(room),
            })
            .collect();
        let common = common(&met);
        Self {
            all: common.all,
            shown: common
                .shown
                .into_iter()
                .filter_map(|at| shared.get(at))
                .collect(),
        }
    }

    pub(super) fn snap(&self) -> CommonSnap {
        let position = |shared: &Shared| shared.accounts().iter().map(|at| at + 1).collect();
        CommonSnap {
            all: self.all,
            listed: self
                .shown
                .iter()
                .map(|shared| (shared.number, position(shared)))
                .collect(),
        }
    }
}

/// Who can join `shared`: one state of the room, taken from the account whose
/// name for it is drawn.
pub(super) fn rule_of(shared: &Shared) -> JoinRule {
    let seen = shared.seen_by(shared.opens);
    seen.map_or(JoinRule::Other, |seen| seen.rule)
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
        known.push("This account knows of no room in common".to_owned());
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
    /// What the accounts share with whoever sent the invitation to `at`, once
    /// the invited account said who that is.
    pub(super) fn common_with_sender(&self, at: (usize, RoomKey)) -> Option<Common<'_>> {
        let whom = self.sender_of(at)?;
        let details = self.person_details(whom)?;
        let with = self.shared_with(whom)?;
        let mut common = Common {
            rooms: Listed::of(&with.rooms),
            spaces: Listed::of(&with.spaces),
            note: None,
        };
        common.note = if !common.is_empty() {
            self.shared_note(whom, details)
        } else if let Some(why) = self.shared_may_miss(whom, details) {
            Some(format!("{NONE_YET}. {why}"))
        } else if self.shared_asked(whom, details) {
            Some(NONE_KNOWN.to_owned())
        } else {
            let servers = if self.several_accounts() {
                "your servers"
            } else {
                "your server"
            };
            Some(format!(
                "{NONE_KNOWN}. Opening their profile asks {servers}"
            ))
        };
        Some(common)
    }

    /// The facts, as the page of panel `p` shows them for the invitation to
    /// `at`.
    pub(super) fn sender_facts(
        &self,
        p: u64,
        at: (usize, RoomKey),
        read: &Invitation,
    ) -> AnyElement {
        let t = &self.tokens;
        let common = self.common_with_sender(at);
        let empty = common.as_ref().is_some_and(Common::is_empty);
        let note = common.as_ref().and_then(|common| common.note.clone());
        let (none, note) = if empty { (note, None) } else { (None, note) };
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
            .children(facts(read, none).into_iter().map(|fact| self.fact(p, fact)))
            .children(common.into_iter().flat_map(|common| {
                [
                    self.in_common(p, at.0, "room", &common.rooms),
                    self.in_common(p, at.0, "space", &common.spaces),
                ]
                .into_iter()
                .flatten()
            }))
            .children(note.map(|note| {
                div()
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(note)
            }))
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
        common: &Listed<'_>,
    ) -> Option<AnyElement> {
        if common.all == 0 {
            return None;
        }
        let t = &self.tokens;
        let many = if kind == "space" { "spaces" } else { "rooms" };
        let heading = counted(common.all, kind, many);
        let id = format!("kyubi.panel.timeline.{p}.invitation.{many}");
        let of = common.shown.len();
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
                                .shown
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

    /// One shared room, or space, marked where anybody can join it, with the
    /// badges of the accounts in it where the profile has several. Its picture
    /// is asked for only where the invited `account` is in it (D442).
    fn common_room(
        &self,
        p: u64,
        account: usize,
        shared: &Shared,
        (at, of): (usize, usize),
    ) -> AnyElement {
        const OPEN: &str = "Anyone can join";
        let t = &self.tokens;
        let number = shared.number;
        let name = shown_name(&shared.name()).unwrap_or_default();
        let public = rule_of(shared) == JoinRule::Public;
        let element = Element::RoomListAvatar;
        let picture = if let Some(seen) = shared.seen_by(account) {
            self.room_avatar(account, seen.room, seen.face, &name, 20., element)
        } else {
            let face = shared.seen_by(shared.opens).map(|seen| seen.face);
            self.held_room_avatar(shared.opens, face.unwrap_or_default(), &name, 20., element)
        };
        let accounts = shared.accounts();
        let badges = self
            .several_accounts()
            .then(|| self.accounts_in(p, number, &accounts));
        let mut said = vec![name.clone()];
        said.extend(public.then(|| OPEN.to_owned()));
        if badges.is_some() {
            said.push(self.names_in(&accounts, Reader::Tree));
        }
        let id = format!("kyubi.panel.timeline.{p}.invitation.common.{number}");
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector(|| format!("invitation-{p}-common-{number}"))
            .role(Role::ListItem)
            .aria_label(said.join(", "))
            .accessibility_id(id)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(of)
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(picture)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(crate::emoji::text(name)),
            )
            .children(public.then(|| {
                div()
                    .flex_none()
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(OPEN)
            }))
            .children(badges)
            .into_any_element()
    }

    /// "with Work and Home", of `accounts`.
    fn names_in(&self, accounts: &[usize], reader: Reader) -> String {
        let models = accounts.iter().filter_map(|at| self.accounts.get(*at));
        let names: Vec<&str> = models.map(|model| model.name(reader)).collect();
        format!("with {}", names.join(" and "))
    }

    /// The badges of the `accounts` in shared room `number`, which name them
    /// under the mouse.
    fn accounts_in(&self, p: u64, number: u64, accounts: &[usize]) -> AnyElement {
        let t = &self.tokens;
        let more = accounts.len().saturating_sub(BADGES);
        let models = accounts.iter().filter_map(|at| self.accounts.get(*at));
        let ids: Vec<&str> = models.filter_map(|model| model.drawn_id()).collect();
        let words = Text::new(|reader| self.names_in(accounts, reader));
        let mark = format!("invitation-{p}-accounts-{number}");
        div()
            .id(SharedString::from(mark.clone()))
            .debug_selector(|| mark)
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(3.))
            .tooltip(self.key_tip_for(Words::naming(&words.drawn, &ids), Some(p), |_| Vec::new()))
            .children(
                accounts
                    .iter()
                    .take(BADGES)
                    .map(|at| self.held_account_avatar(*at, BADGE, Element::TabAccountAvatar)),
            )
            .children((more > 0).then(|| {
                div()
                    .text_size(scaled(11.))
                    .text_color(t.text_muted)
                    .child(format!("+{more}"))
            }))
            .into_any_element()
    }
}
