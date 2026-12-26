// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How a space browser's header and rows are drawn, and what a press on a
//! row does (`space_browser.rs` holds the browser itself; D263).
//!
//! A row is drawn as the navigator draws one: a chevron on a subspace, the
//! avatar, the name in its colour, and under it in plain words how many are
//! in it and whether the account is. A click does what it does in the
//! navigator: a subspace unfolds in place, and a room opens. A room the
//! account has not joined asks first, as `spaces::Open` does, and says so
//! with a button of its own.

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::*, relative,
};
use kyubi_core::knocking::WayIn;
use kyubi_core::layout::PanelId;
use kyubi_core::space::{JoinAnswer, SelectedChild, join_answer};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::spaces::{JoinRule, Membership, SpaceChild};

use super::identity::Element;
use super::navigator_view::{id_line, id_tip};
use super::questions::module_action;
use super::space_browser::{actions, core_membership, way_of};
use super::{PanelKind, Workspace};
use crate::a11y::{self, Pressable as _};
use crate::accounts::{Reader, Text};
use crate::assets::{Icon, icon};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, shape::Depth as _, spaced};

/// The height of the header, as a timeline's.
const HEADER: f32 = 48.;

/// The width of the chevron's column, empty on a room.
const CHEVRON: f32 = 14.;

/// How much further in a row stands for each subspace above it.
const STEP: f32 = 22.;

/// What a press on a row asks for, by the module action that does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    /// Open the room, or ask to join it first.
    Open,
    /// Unfold the subspace.
    Unfold,
    /// Fold it again.
    Fold,
    /// Ask to join it.
    Join,
}

impl Press {
    const fn action(self) -> &'static str {
        match self {
            Self::Open => "spaces::Open",
            Self::Unfold => "spaces::Expand",
            Self::Fold => "spaces::Collapse",
            Self::Join => "spaces::Join",
        }
    }
}

/// One row to draw: the child, the list it stands in, how deep, and whether
/// it is unfolded, if it is a space.
pub(super) struct BrowserRow<'a> {
    pub(super) child: &'a SpaceChild,
    pub(super) list: Option<u64>,
    pub(super) depth: usize,
    pub(super) open: Option<bool>,
    /// The local accounts that have joined it, as the core's `joined_by`
    /// names them (SH-7).
    pub(super) joined: &'a [usize],
    pub(super) selected: bool,
    /// Whether the keys move the selection, and not a question over the rows.
    pub(super) keyed: bool,
    /// Its place among the rows, and how many there are.
    pub(super) at: (usize, usize),
}

/// How many have joined, in words.
pub(super) fn members_text(members: u64) -> String {
    if members == 1 {
        "1 member".to_owned()
    } else {
        format!("{members} members")
    }
}

/// Whether the account is in the room, in words, or else who may join it.
/// Nothing where the server did not say.
pub(super) const fn standing(membership: Membership, rule: JoinRule) -> &'static str {
    match (membership, rule) {
        (Membership::Joined, _) => "joined",
        (Membership::Invited, _) => "you are invited",
        (Membership::Knocked, _) => "you asked to join",
        (Membership::Banned, _) => "you are banned",
        (Membership::Left | Membership::None, JoinRule::Public) => "anyone can join",
        (Membership::Left | Membership::None, JoinRule::Invite | JoinRule::Private) => {
            "by invitation"
        }
        (Membership::Left | Membership::None, JoinRule::Knock) => "you can ask to join",
        (Membership::Left | Membership::None, JoinRule::Restricted) => {
            "open to members of its spaces"
        }
        (Membership::Left | Membership::None, JoinRule::KnockRestricted) => {
            "open to members of its spaces, others can ask"
        }
        (Membership::Left | Membership::None, JoinRule::Other) => "",
    }
}

/// What the button of a row is called that joins its room, or asks to; none
/// where the account asked already or is banned.
const fn join_word(way: WayIn) -> Option<&'static str> {
    match way {
        WayIn::Ask => Some("Ask to join"),
        WayIn::Join | WayIn::Invitation => Some("Join"),
        WayIn::Open | WayIn::Waiting | WayIn::Barred | WayIn::Closed => None,
    }
}

/// The parts that say something, with a dot between them.
pub(super) fn dotted(parts: &[&str]) -> String {
    let said: Vec<&str> = parts.iter().copied().filter(|p| !p.is_empty()).collect();
    said.join(" · ")
}

impl Workspace {
    /// What stands for `room` in account `account`: its avatar where the
    /// account's lists hold the room, and otherwise its colour alone, since
    /// the avatar of a room the account is not in is not fetched.
    pub(super) fn child_face(&self, account: usize, room: RoomKey) -> Option<Face> {
        let model = self.accounts.get(account)?;
        let space = model.strip.iter().find(|s| s.space == room);
        space.map(|s| s.face).or_else(|| model.room_face(room))
    }

    /// A press on the row of `entry` in list `list` of space browser
    /// `panel`: selects it, and does with it what `press` says. A row the
    /// browser no longer shows does nothing, since the selection would be
    /// another room, which the press did not choose.
    fn press_child(
        &mut self,
        panel: PanelId,
        (entry, list): (u64, Option<u64>),
        press: Press,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.activate_panel(panel.raw(), window, cx);
        if self.layout.focused_panel() == panel
            && matches!(self.panel_kind(panel), PanelKind::SpaceBrowser(_))
            && self.browser_select_entry(entry, list, cx)
            // By name, so that the module's gate holds for it.
            && let Ok(action) = cx.build_action(press.action(), None)
        {
            window.dispatch_action(action, cx);
        }
    }

    /// A space browser's header: the space, the account it is browsed as
    /// where there are several, and buttons that add a room to the space and
    /// leave it.
    pub(super) fn browser_header(
        &self,
        p: u64,
        (account, room): (usize, Option<RoomKey>),
        name: &str,
        cx: &App,
    ) -> AnyElement {
        let t = &self.tokens;
        let face = room.and_then(|room| self.child_face(account, room));
        let model = self.accounts.get(account);
        let label = model.map_or("", |a| a.label.as_str());
        let short = model.map_or_else(String::new, |a| Self::marker_text(Reader::Eye, a));
        let own = model.and_then(crate::accounts::AccountModel::drawn_id);
        let several = self.accounts.len() > 1;
        let button = |id: &str, text, tip, action| {
            let action = module_action(action, cx)?;
            let id = format!("kyubi.panel.space_browser.{p}.{id}");
            Some(self.strip_button(id, text, tip, false, p, action))
        };
        div()
            .flex_none()
            .h(scaled(HEADER))
            .pl(scaled(12.))
            .pr(scaled(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(9.))
            .border_b(OUTLINE)
            .border_color(t.divider)
            .child(
                div()
                    .id(SharedString::from(format!("sbheader-{p}")))
                    .role(Role::Heading)
                    .aria_label(format!("{name}, as {label}"))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(9.))
                    .children(room.zip(face).map(|(room, face)| {
                        self.room_avatar(account, room, face, name, 24., Element::TitleBarAvatar)
                    }))
                    .child(
                        div()
                            .debug_selector(|| format!("sbheader-{p}-name"))
                            .flex_initial()
                            .min_w_0()
                            .max_w(relative(0.6))
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(scaled(14.))
                            .when_some(
                                face.and_then(|f| self.identity(Element::TitleBarName, f.seed)),
                                Styled::text_color,
                            )
                            .child(crate::emoji::text(name.to_owned())),
                    )
                    .when(several, |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("sbheader-{p}-account")))
                                .debug_selector(|| format!("sbheader-{p}-account"))
                                // The ID gives way to the space's name.
                                .flex_1()
                                .min_w(scaled(18.))
                                .overflow_hidden()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(scaled(6.))
                                .tooltip(id_tip(format!("Browsed as {short}"), own.as_slice()))
                                .child(self.account_avatar(account, 18., Element::TitleBarAvatar))
                                .child(
                                    id_line(
                                        short.clone(),
                                        own.as_slice(),
                                        own == Some(short.as_str()),
                                    )
                                    .text_size(scaled(12.))
                                    .text_color(t.text_muted),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .debug_selector(|| format!("sbheader-{p}-buttons"))
                    .flex_none()
                    .flex()
                    .flex_row()
                    .gap(scaled(3.))
                    .children(button(
                        "add_room",
                        "Add a room",
                        "Add one of your rooms",
                        "spaces::AddChild",
                    ))
                    .children(button(
                        "leave_space",
                        "Leave",
                        "Leave this space",
                        "spaces::Leave",
                    )),
            )
            .into_any_element()
    }

    /// One row of space browser `panel`, browsed as `account`. The
    /// accessibility tree's press selects it, as every list's does.
    pub(super) fn browser_row(
        &self,
        panel: PanelId,
        account: usize,
        row: &BrowserRow<'_>,
        k: u64,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let c = row.child;
        let list = row.list;
        let place = list.map_or_else(|| k.to_string(), |list| format!("{k}.{list}"));
        let base = format!("kyubi.panel.space_browser.{p}.entry.{place}");
        let press = |press: Press| {
            let me = cx.weak_entity();
            // Hint mode presses from inside an update of the workspace, so
            // the press waits for its end.
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                let me = me.clone();
                window.defer(cx, move |window, cx| {
                    let _gone = me.update(cx, |ws, cx| {
                        ws.press_child(panel, (k, list), press, window, cx);
                    });
                });
            }
        };
        let click = match row.open {
            Some(false) => Press::Unfold,
            Some(true) => Press::Fold,
            None => Press::Open,
        };
        let joins = join_answer(Some(SelectedChild {
            is_space: c.is_space,
            membership: core_membership(c.membership),
        })) == JoinAnswer::AskJoin;
        let word = join_word(way_of(c)).filter(|_| joins);
        let face = self.child_face(account, c.room).unwrap_or(c.face);
        // Drawn indentation stops deepening past 16 levels.
        let indent = f32::from(u8::try_from(row.depth.min(16)).unwrap_or(16));
        let fold = div()
            .flex_none()
            .w(scaled(CHEVRON))
            .flex()
            .justify_center()
            .children(row.open.map(|open| {
                let which = if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                };
                icon(which, CHEVRON).text_color(t.text_muted)
            }));
        let name = div()
            .min_w_0()
            .truncate()
            .text_size(scaled(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(
                self.identity(Element::RoomListName, face.seed)
                    .unwrap_or(t.text),
            )
            .child(crate::emoji::text(c.name.clone()));
        let join = word
            .and_then(|word| Some((word, module_action(Press::Join.action(), cx)?)))
            .map(|(word, action)| {
                let tip = self.key_tip(super::key_tip::Words::say(word), Some(p), action);
                div()
                    .id(SharedString::from(format!("sbjoin-{p}-{place}")))
                    .role(Role::Button)
                    .aria_label(word)
                    .debug_selector(|| format!("{base}.join"))
                    .tooltip(tip)
                    .pressable(format!("{base}.join"), press(Press::Join))
                    .cursor_pointer()
                    .flex_none()
                    .px(scaled(10.))
                    .py(spaced(3.))
                    .rounded(RADIUS_CONTROL)
                    .border(OUTLINE)
                    .stands_out(false)
                    .border_color(t.border)
                    .text_size(scaled(12.))
                    .hover(|d| d.bg(t.hover))
                    .child(word)
            });
        div()
            .id(SharedString::from(match list {
                None => format!("sbentry-{p}-{k}"),
                Some(list) => format!("sbentry-{p}-{k}-{list}"),
            }))
            .role(Role::ListBoxOption)
            .aria_label(self.browser_row_label(account, row))
            // The keys choose a row only while no question holds them.
            .aria_selected(row.selected && row.keyed)
            .aria_level(row.depth + 1)
            .when_some(row.open, StatefulInteractiveElement::aria_expanded)
            .aria_position_in_set(row.at.0 + 1)
            .aria_size_of_set(row.at.1)
            .when(
                row.selected && row.keyed,
                StatefulInteractiveElement::aria_active_descendant,
            )
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                a11y::select_handler(Some(p), Box::new(actions::Select { entry: k, list })),
            )
            // A row shown in place adds the number its expansion pages
            // under, which does not move when rows above it change.
            .debug_selector(|| base.clone())
            .pressable(base.clone(), press(click))
            .cursor_pointer()
            .flex_none()
            .min_h(scaled(46.))
            .mx(scaled(6.))
            .py(spaced(5.))
            .pr(scaled(8.))
            .pl(scaled(6. + STEP * indent))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(9.))
            .rounded(RADIUS_CONTROL)
            .when(row.selected, |d| d.bg(t.selection))
            .when(!row.selected, |d| d.hover(|d| d.bg(t.hover)))
            .child(fold)
            .child(self.room_avatar(account, c.room, face, &c.name, 28., Element::RoomListAvatar))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(scaled(1.))
                    .child(name)
                    .child(self.browser_row_note(account, row)),
            )
            .children(join)
            .into_any_element()
    }

    /// What a row says under its name: that it is a space, how many are in
    /// it, whether the account is, which other accounts of the user are, and
    /// its topic, all on one line.
    fn browser_row_note(&self, account: usize, row: &BrowserRow<'_>) -> Div {
        let c = row.child;
        let others: Vec<_> = row
            .joined
            .iter()
            .filter(|a| **a != account)
            .filter_map(|a| self.accounts.get(*a))
            .collect();
        let ids: Vec<&str> = others.iter().filter_map(|a| a.drawn_id()).collect();
        let names: Vec<String> = others
            .iter()
            .map(|a| Self::marker_text(Reader::Eye, a))
            .collect();
        let said = dotted(&[
            if c.is_space { "Space" } else { "" },
            &members_text(c.members),
            standing(c.membership, c.join_rule),
            if c.suggested { "suggested" } else { "" },
            if names.is_empty() {
                ""
            } else {
                "also joined by"
            },
        ]);
        let topic = c.topic.as_deref().unwrap_or_default().trim();
        let topic = topic.split_whitespace().collect::<Vec<_>>().join(" ");
        let all_ids = names.iter().all(|name| ids.contains(&name.as_str()));
        div()
            .min_w_0()
            .flex()
            .flex_row()
            .text_size(scaled(11.5))
            .text_color(self.tokens.text_muted)
            .child(div().flex_shrink(1.).min_w_0().truncate().child(said))
            .when(!names.is_empty(), |d| {
                d.child(
                    id_line(names.join(", "), &ids, all_ids)
                        .flex_1()
                        .ml(scaled(4.)),
                )
            })
            .when(!topic.is_empty(), |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(crate::emoji::text(format!(" · {topic}"))),
                )
            })
    }

    /// What a screen reader hears of a row.
    fn browser_row_label(&self, account: usize, row: &BrowserRow<'_>) -> String {
        let c = row.child;
        let label = self.accounts.get(account).map_or("", |a| a.label.as_str());
        let kind = if c.is_space { "space" } else { "room" };
        let state = match standing(c.membership, c.join_rule) {
            "" => String::new(),
            said => format!(", {said}"),
        };
        let joined = Text::new(|reader| {
            let by: Vec<String> = row
                .joined
                .iter()
                .filter_map(|a| self.accounts.get(*a))
                .map(|a| Self::marker_text(reader, a))
                .collect();
            if by.is_empty() {
                String::new()
            } else {
                format!(", joined by {}", by.join(" "))
            }
        });
        let open = match row.open {
            Some(true) => ", expanded",
            Some(false) => ", collapsed",
            None => "",
        };
        format!(
            "{}, {kind}, {}{state}{}{open}, as {label}",
            c.name,
            members_text(c.members),
            joined.label
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{dotted, join_word, members_text, standing};
    use kyubi_core::knocking::WayIn;
    use kyubi_matrix::account::spaces::{JoinRule, Membership};

    #[test]
    fn a_row_says_in_words_what_the_room_is_to_the_account() {
        let line = |members, membership, rule| {
            dotted(&["", &members_text(members), standing(membership, rule)])
        };
        assert_eq!(
            line(1, Membership::Joined, JoinRule::Invite),
            "1 member · joined"
        );
        assert_eq!(
            line(7, Membership::None, JoinRule::Public),
            "7 members · anyone can join"
        );
        assert_eq!(line(0, Membership::Left, JoinRule::Other), "0 members");
    }

    #[test]
    fn the_button_says_whether_it_joins_or_asks() {
        assert_eq!(join_word(WayIn::Ask), Some("Ask to join"));
        assert_eq!(join_word(WayIn::Join), Some("Join"));
        assert_eq!(join_word(WayIn::Invitation), Some("Join"));
        for none in [WayIn::Waiting, WayIn::Barred, WayIn::Open, WayIn::Closed] {
            assert_eq!(join_word(none), None);
        }
    }
}
