// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the navigator is drawn (`navigator.rs`;
//! [design-language.md, Navigator](../../../../docs/design-language.md#navigator)).

use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Corners, Div, Focusable as _, FontWeight,
    HighlightStyle, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, StyledText,
    TextStyleRefinement, WeakEntity, Window, div, px, size, transparent_black,
};
use gpui_base::input::Input;
use gpui_base::v_virtual_list;
use gpui_component::tooltip::Tooltip;
use kyubi_core::appearance::RowMark;
use kyubi_core::layout::{Axis, NodeView, OpenKind, PanelId, Region, Side};
use kyubi_core::membership::offers;
use kyubi_core::navigator::nth_room;
use kyubi_core::room_tree::{self, Presence};
use kyubi_core::thread_rules::RoomBadge;
use kyubi_core::window_chrome::Stands;
use kyubi_matrix::account::actor::{AccountState, Tab};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::groups::{AccountRail, RoomRows, SelectionStyle, UnreadCounts};

use super::add_account::actions as add_account;
use super::badges::Badged as _;
use super::context_menu::HasMenu as _;
use super::context_menu::actions::Subject;
use super::create_join::actions as create_join;
use super::id_draw;
use super::identity::Element;
use super::key_tip::Words;
use super::keys_mark::wedge;
use super::nav_style::LatestLine;
use super::navigator::{MarkedRooms, NavRow, OpenRoom};
use super::pointing::Shows as _;
use super::rails::OnRail;
use super::tick::{RowTick, TICK_MARGIN, TickPlace, tick_box, whole};
use super::timeline_view::{RoundEdge, account_edge};
use super::{CLEAR_FILTER, PanelKind, Workspace, labels, nav_style};
use crate::a11y::{self, Pressable as _};
use crate::accounts::{self, AccountModel, navigator};
use crate::actions::panel::What;
use crate::assets::{Icon, icon};
use crate::live_region::{self, LiveRegion};
use crate::scroll::{scroll_bar, scrolled};
use crate::theme::shape::{self, Chosen as _};
use crate::theme::{
    BarGround as _, FOCUS, InCorner as _, Mark, OUTLINE, RADIUS_ACCOUNT, RADIUS_CONTROL, fonts,
    row_height, scaled, spaced,
};
use crate::views::ViewKind;
use kyubi_settings::theme::Token;

/// The height of a row of the tree, in design pixels.
fn high() -> f32 {
    row_height(27., 20.)
}
/// The height of a row that shows the room's latest message (D175).
fn preview_row() -> f32 {
    row_height(46., 36.)
}
/// The size of a row's avatar, and of one beside two lines.
const AVATAR: f32 = 19.;
const PREVIEW_AVATAR: f32 = 32.;
/// Whether `row` has a line for a message, in a list whose rows show messages
/// or do not: a space has one line either way (D454).
const fn two_lines(row: &NavRow, previews: bool) -> bool {
    previews && !row.space
}

/// How far a subspace's children stand in from it.
const INDENT: f32 = 14.;
/// The width of the chevron column every row of the tree has, empty for a
/// room, so every avatar of one depth stands at one place (Q345, D105).
const CHEVRON: f32 = 12.;
/// The least width of a mark at the end of a row: a count of one digit, and
/// the column that a dot or the open lock stands in the middle of (D451).
const MARK: f32 = 18.;
/// What stands for an account's label while there is no account.
const NO_ACCOUNT: &str = "no account";
/// The width of the space rail.
const RAIL: f32 = 48.;

/// A tooltip that says `text`.
pub(super) fn tip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let text = text.into();
    move |window, cx| {
        let text = text.clone();
        let tip = Tooltip::element(move |_, _| crate::emoji::text(text.clone())).build(window, cx);
        cx.new(|_| Tip(tip)).into()
    }
}

/// A tooltip, which draws nothing while a context menu or the panel at a link
/// is open: GPUI shows the one that waited when the button was pressed, over
/// the menu, though the menu covers what it is of.
pub(super) struct Tip(pub(super) gpui::AnyView);

impl gpui::Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let over = [super::context_menu::CONTEXT, "link_browsers", "link_copied"];
        let covered = window
            .context_stack()
            .iter()
            .any(|context| over.iter().any(|one| context.contains(one)));
        if covered {
            return gpui::Empty.into_any_element();
        }
        div()
            .debug_selector(|| "tip".to_owned())
            .relative()
            .child(self.0.clone())
            // It may lie over two panels' edge.
            .child(crate::paint::overlay_mark())
            .into_any_element()
    }
}

/// Where each of `ids` stands in `text`, in order and without overlaps:
/// the identifiers a drawn text names (D123). An empty one stands nowhere.
pub(super) fn id_ranges(text: &str, ids: &[&str]) -> Vec<Range<usize>> {
    let mut at: Vec<Range<usize>> = ids
        .iter()
        .filter(|id| !id.is_empty())
        .flat_map(|id| text.match_indices(*id).map(|(i, m)| i..i + m.len()))
        .collect();
    at.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
    // Of two that overlap, the one that starts first, or the longer.
    at.dedup_by(|later, kept| later.start < kept.end);
    at
}

/// `text` as drawn, with each of `ids` in it in the monospace face, so a
/// look-alike identifier shows as one (D123). Text to draw only (D92).
pub(super) fn id_text(text: impl Into<SharedString>, ids: &[&str]) -> StyledText {
    let text = text.into();
    let at = id_ranges(&text, ids);
    id_draw::styled(id_draw::draw_ids(&text, &at), &[])
}

/// `text` as [`id_text`] draws it, on one line cut short with an ellipsis.
/// GPUI looks for the place to cut in the face around the text, so one that
/// is all identifiers (`all_ids`) stands in theirs, which is wider: else the
/// ellipsis is past the edge.
pub(super) fn id_line(text: impl Into<SharedString>, ids: &[&str], all_ids: bool) -> Div {
    div()
        .min_w_0()
        .truncate()
        .when(all_ids, |d| d.font_family(fonts::code()))
        .child(id_text(text, ids))
}

/// `text` as [`id_text`] draws it, laid out to wrap between words only,
/// never inside one of `ids` (D130). `name` names its parts for the tests.
pub(super) fn id_wrap(text: &str, ids: &[&str], name: &str) -> Div {
    let at = id_ranges(text, ids);
    id_draw::wrapped(&id_draw::draw_ids(text, &at), &[], name)
}

impl Workspace {
    /// A tooltip that says `text`, with each of `ids` in it in the monospace
    /// face (D123), escaped as drawn (D124), each user ID in its person's
    /// colour (D706), and then a line naming each character escaped in them
    /// (D130).
    pub(super) fn id_tip<T: Into<SharedString>>(
        &self,
        text: T,
        ids: &[&str],
    ) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static + use<T> {
        let text = text.into();
        self.drawn_tip(id_draw::tip_text(&text, &id_ranges(&text, ids)))
    }

    /// A tooltip that says `drawn`, a text [`id_draw::tip_text`] made, each
    /// person in it in their colour.
    pub(super) fn drawn_tip(
        &self,
        drawn: id_draw::Drawn,
    ) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static + use<> {
        let colours = self.people_colours(&drawn);
        move |window, cx| {
            let (drawn, colours) = (drawn.clone(), colours.clone());
            let tip = Tooltip::element(move |_, _| id_draw::styled(drawn.clone(), &colours))
                .build(window, cx);
            cx.new(|_| Tip(tip)).into()
        }
    }

    /// The colours of the people `drawn` names, where names have them.
    pub(super) fn people_colours(
        &self,
        drawn: &id_draw::Drawn,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let of = |(at, seed): &(Range<usize>, u64)| {
            let colour = self.identity(Element::TimelineNames, *seed)?;
            Some((at.clone(), colour.into()))
        };
        drawn.people.iter().filter_map(of).collect()
    }
}

/// A count as a badge has room for it.
pub(super) fn count_text(count: u64) -> String {
    if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    }
}

/// A count's words on a ground of their own.
pub(super) fn pill(words: String, back: Hsla, ink: Hsla) -> Div {
    div()
        .flex_none()
        .min_w(scaled(MARK))
        .h(scaled(16.))
        .px(scaled(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(shape::Corner::Small(4.))
        .bg(back)
        .text_color(ink)
        .font_family(fonts::code())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(scaled(10.))
        .child(words)
}

/// Whether the rooms of `tab` have come for `account`, however few they
/// are: before its first sync an account has not said which it has, and the
/// list follows the choice of a tab a moment later.
fn tab_has_come(account: &AccountModel, tab: Tab) -> bool {
    account.state != AccountState::Starting && account.tab_rooms_for == Some(tab)
}

/// The corners of the navigator that each of its parts lies at (D941).
struct NavigatorCorners {
    accounts: Corners<bool>,
    spaces: Corners<bool>,
    rooms: Corners<bool>,
}

impl NavigatorCorners {
    /// Shares out the corners in `at`: both on the side of the account rail
    /// are its own, and the space rail and the rooms have one each of the
    /// others.
    fn new(at: Corners<bool>, rail: AccountRail) -> Self {
        let upper = Corners {
            bottom_left: false,
            bottom_right: false,
            ..at
        };
        let lower = Corners {
            top_left: false,
            top_right: false,
            ..at
        };
        let (accounts, rest) = match rail {
            AccountRail::Top => (upper, lower),
            AccountRail::Bottom => (lower, upper),
        };
        Self {
            accounts,
            spaces: Corners {
                top_right: false,
                bottom_right: false,
                ..rest
            },
            rooms: Corners {
                top_left: false,
                bottom_left: false,
                ..rest
            },
        }
    }
}

impl Workspace {
    /// The account the navigator browses: none while there is none to
    /// browse.
    fn browsed(&self) -> Option<&AccountModel> {
        self.accounts.get(self.nav.account).filter(|a| !a.removed)
    }

    /// Draws the navigator, which keeps its parts while there is no
    /// account: an empty strip with its `+`, the rail and the filter.
    pub(super) fn render_navigator(
        &self,
        panel: PanelId,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let rail = self.account_rail();
        let label = self
            .browsed()
            .map_or_else(|| NO_ACCOUNT.to_owned(), |a| a.label.clone());
        let right = NavigatorCorners::new(self.corners_of(panel), rail).rooms;
        div()
            .id(SharedString::from(format!("navigator-{p}")))
            .role(Role::Navigation)
            .aria_label(format!("Navigator, {label}"))
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .when(rail == AccountRail::Top, |d| {
                d.child(self.render_accounts(panel, rail, cx))
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_space_rail(panel, &label, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .relative()
                            .in_corner(right)
                            .bg(self.panel_ground(panel, t.surface))
                            .children(t.grain(self.place_of(panel), right))
                            .map(|d| match self.render_create_join(p, cx) {
                                Some(dialog) => d.child(dialog),
                                None => d
                                    .child(self.render_tree_head(p))
                                    .children(self.render_verify_banner(p))
                                    .children(self.render_nav_filter(p, cx))
                                    .children(self.nav_choice(cx))
                                    .child(self.render_tree(p, &label, cx))
                                    .children(self.render_latest_card(p))
                                    .children(
                                        (!self.room_commands.asks(p))
                                            .then(|| self.render_nav_ticks(p))
                                            .flatten(),
                                    )
                                    .children(self.render_on_screen(p, cx)),
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .px(scaled(8.))
                                    .children(self.render_leaving(p, "navigator"))
                                    .children(self.render_rooms_question(p, "navigator"))
                                    .children(self.render_navigator_report(p)),
                            ),
                    ),
            )
            .when(rail == AccountRail::Bottom, |d| {
                d.child(self.render_accounts(panel, rail, cx))
            })
            .into_any_element()
    }

    /// `ground`, the background or the surface, as `panel` is painted in it,
    /// which something may show through (D884, D1008).
    pub(super) fn panel_ground(&self, panel: PanelId, ground: Hsla) -> Hsla {
        // On the window itself it has the window's ground (D1223).
        let embedded = self
            .layout
            .group_of(panel)
            .is_some_and(|group| self.group_stands(group) == Stands::Embedded);
        let ground = if embedded {
            self.tokens.background
        } else {
            ground
        };
        self.tokens.through(self.place_of(panel), ground)
    }

    /// The accounts along the top, or the bottom (D941), each its avatar: the
    /// browsed one framed and marked, towards the rooms, with a line in its
    /// marker's colour, one that does not sync framed with dashes, a dot on
    /// one with an open panel, a count on one where something notifies, a shield on one
    /// whose encryption needs care.
    fn render_accounts(
        &self,
        panel: PanelId,
        rail: AccountRail,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let p = panel.raw();
        let t = &self.tokens;
        let panels = self.account_panels();
        let live = self.live_accounts();
        let count = live.len();
        let follows = self.nav_style().follow_open_room;
        let chips: Vec<AnyElement> = live
            .into_iter()
            .enumerate()
            .map(|(at, i)| {
                let chip = self.render_account_chip((p, rail), i, (at, count), &panels);
                let title = self.accounts.get(i).map_or("", |a| a.shown_name());
                self.rail_item(chip, OnRail::Account(i), title.to_owned(), cx)
                    .into_any_element()
            })
            .collect();
        div()
            .debug_selector(|| format!("rail-{p}-strip"))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(5.))
            .px(scaled(7.))
            .bar_ground(
                self.panel_ground(panel, t.background),
                NavigatorCorners::new(self.corners_of(panel), rail).accounts,
            )
            .border_color(t.divider)
            .map(|d| match rail {
                AccountRail::Top => d.pt(spaced(6.)).pb(spaced(7.)).border_b(OUTLINE),
                AccountRail::Bottom => d.pt(spaced(7.)).pb(spaced(6.)).border_t(OUTLINE),
            })
            .child(Self::rail_frame(
                div()
                    .id(SharedString::from(format!("rail-{p}")))
                    .role(Role::TabList)
                    .aria_label("Accounts")
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(6.))
                    .children(chips),
                OnRail::Account(0),
                cx,
            ))
            .child(self.icon_button(
                format!("kyubi.panel.navigator.{p}.add_account"),
                Icon::Plus,
                "Add an account",
                false,
                None,
                Box::new(add_account::Add),
            ))
            .child(div().flex_1())
            .child(
                div().menu_of(Subject::OpenRoom { panel: p }).child(
                    self.icon_button(
                        format!("kyubi.panel.navigator.{p}.follow"),
                        Icon::Crosshair,
                        "Always show the open room",
                        follows,
                        None,
                        Box::new(navigator::ToggleFollow),
                    )
                    .aria_toggled(follows.into()),
                ),
            )
            .into_any_element()
    }

    /// One account's avatar in the strip.
    fn render_account_chip(
        &self,
        (p, rail): (u64, AccountRail),
        i: usize,
        (at, of): (usize, usize),
        panels: &[(u64, bool)],
    ) -> Stateful<Div> {
        let t = &self.tokens;
        let chip = div().id(SharedString::from(format!("rail-{p}-{}", i + 1)));
        let Some(a) = self.accounts.get(i) else {
            return chip;
        };
        let selected = i == self.nav.account;
        // The mark under the chosen account and the dot of its open panels
        // take its user ID's colour where their switches are on (D116), and
        // are neutral while the ID is not known (D127).
        let indicator = self.account_colour(Element::AccountRailIndicator, i);
        let open = self.account_colour(Element::AccountRailOpenPanel, i);
        let presence = room_tree::presence(panels, i as u64);
        let syncing = a.state == AccountState::Syncing;
        let marks = self.crypto_marks_label(i);
        let waiting = self.account_count(i);
        let called = self.account_looks_called(i);
        // Anything else unread has the dot of an unread space, where the
        // number would be: the dot of an open tab is on the other corner
        // (D1241).
        let unread = waiting == 0 && self.has_unread(i);
        let waits = if waiting > 0 {
            format!(", {waiting} unread")
        } else if unread {
            ", unread".to_owned()
        } else {
            String::new()
        };
        // An account muted for a while says so beside its state.
        let muted = if self.account_mute_holds(i) {
            ", muted"
        } else {
            ""
        };
        // What the dot at the corner says.
        let opened = match presence {
            Presence::None => "",
            Presence::Background => ", has a tab open that is not on screen",
            Presence::Visible => ", has a tab open on screen",
        };
        let state = accounts::state_name(a.state);
        let label = format!("{}, {state}{waits}{muted}{marks}{opened}", a.label);
        let said = format!("{}, {state}{waits}{muted}{marks}{opened}", a.drawn_name());
        let browse = navigator::BrowseAccount { account: i + 1 };
        let tip = self.badge_tip(
            Words::naming(&said, a.drawn_id().as_slice()),
            Some(p),
            Box::new(navigator::BrowseNthAccount { place: at + 1 }),
        );
        let tip = tip.acting_anywhere(self);
        // The chosen account has no ring: its indicator and its tile mark it
        // (D127). An account that is not syncing has a dashed edge, a layer
        // of its own: GPUI draws an element's border over its children, and
        // the marks on the corners go over it.
        let edge = div()
            .absolute()
            .inset_0()
            .rounded(RADIUS_ACCOUNT)
            .border(scaled(1.5))
            .border_color(t.border)
            .border_dashed()
            .debug_selector(|| format!("rail-{p}-{}-edge", i + 1));
        let underline = div()
            .absolute()
            .map(|d| match rail {
                AccountRail::Top => d.bottom(scaled(-7.5)),
                AccountRail::Bottom => d.top(scaled(-7.5)),
            })
            .left(scaled(6.5))
            .right(scaled(6.5))
            .h(scaled(2.5))
            .rounded(shape::Corner::Small(2.))
            .bg(indicator)
            .debug_selector(|| format!("rail-{p}-{}-indicator", i + 1));
        let shield = div()
            .absolute()
            .bottom(scaled(-2.5))
            .right(scaled(-2.5))
            .p(scaled(1.))
            .rounded_full()
            .bg(t.background)
            .child(icon(Icon::ShieldWarning, 11.).text_color(t.mark(Mark::Careful, t.background)));
        chip.role(Role::Tab)
            .aria_label(label)
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(of)
            .when_some(
                self.frame_keys.rail(p, at + 1),
                gpui::StatefulInteractiveElement::aria_keyshortcuts,
            )
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                a11y::select_handler(Some(p), Box::new(browse.clone())),
            )
            .pressable(
                format!("kyubi.panel.navigator.{p}.account.{}", i + 1),
                a11y::click_handler(None, Box::new(browse)),
            )
            .menu_of(Subject::Account { account: i + 1 })
            .key_tipped(tip)
            .cursor_pointer()
            .relative()
            .flex_none()
            .p(scaled(3.5))
            .rounded(RADIUS_ACCOUNT)
            .debug_selector(|| format!("rail-{p}-{}", i + 1))
            .when(selected, |d| {
                d.bg(t.surface_raised).shows(Token::SurfaceRaised)
            })
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .when(!syncing, |d| d.child(edge))
            .child(
                self.account_face(i, 26.)
                    .when(!syncing, |d| d.opacity(t.fade(0.6)))
                    .debug_selector(|| format!("rail-{p}-{}-avatar", i + 1)),
            )
            // The browsed account is joined to what is under it.
            .when(selected, |d| d.child(underline))
            .children(
                self.nav_style()
                    .open_account_dot
                    .then(|| self.presence_dot(presence, open, (p, i + 1)))
                    .flatten(),
            )
            .when(waiting > 0, |d| {
                let name = format!("rail-{p}-{}-count", i + 1);
                d.child(self.corner_badge(waiting, called, None, name))
            })
            .when(unread, |d| {
                d.child(
                    Self::mark_edge(t.background)
                        .top(scaled(-1.5))
                        .right(scaled(-1.5))
                        .child(
                            self.own_dot(Element::SpaceRailUnread, None)
                                .debug_selector(|| format!("rail-{p}-{}-unread", i + 1)),
                        ),
                )
            })
            .when(!marks.is_empty(), |d| d.child(shield))
    }

    /// The edge of a mark on an avatar's corner: a disc of its own under the
    /// mark, since GPUI lets an element's fill show faintly around its own
    /// border.
    fn mark_edge(colour: Hsla) -> Div {
        div().absolute().p(scaled(1.5)).rounded_full().bg(colour)
    }

    /// The dot on the account at `place` (from 1) of navigator `p` with an
    /// open panel, where the user wants it (D1246): filled while one is on
    /// screen, hollow while they are all behind other tabs. It is square and on
    /// the left, so that it isn't taken for the unread dot on the right.
    fn presence_dot(&self, mark: Presence, colour: Hsla, (p, place): (u64, usize)) -> Option<Div> {
        let back = self.tokens.background;
        let (edge, fill) = match mark {
            Presence::None => return None,
            Presence::Background => (colour, back),
            Presence::Visible => (back, colour),
        };
        Some(
            Self::mark_edge(edge)
                .top(scaled(-1.5))
                .left(scaled(-1.5))
                .rounded(scaled(2.5))
                .debug_selector(|| format!("rail-{p}-{place}-presence-edge"))
                .child(
                    div()
                        .size(scaled(5.))
                        .rounded(scaled(1.))
                        .bg(fill)
                        .debug_selector(|| format!("rail-{p}-{place}-presence")),
                ),
        )
    }

    /// What a count of unread messages is drawn in, as its ground, its text
    /// and the theme's colour that the ground is: the mentions' colours where
    /// one of them is one, and else those of the unread dot in its place, with
    /// the text in the background's colour (D1146). `own` is the identity
    /// colour that the dot would have.
    fn count_colours(&self, mentions: bool, own: Option<Hsla>) -> (Hsla, Hsla, Token) {
        let t = &self.tokens;
        if mentions || self.unread_counts == UnreadCounts::Mention {
            (t.highlight_badge, t.on_accent, Token::HighlightBadge)
        } else {
            let back = own.unwrap_or(t.text_muted);
            (back, t.background, Token::TextMuted)
        }
    }

    /// A count of unread messages in words, with an `@` in front where one
    /// mentions the account and its colour is not to say so alone (D1220).
    pub(super) fn unread_text(&self, count: u64, mentions: bool) -> String {
        let count = count_text(count);
        if mentions && self.without_colour {
            format!("@{count}")
        } else {
            count
        }
    }

    /// A count of what notifies on the top right corner of an avatar, in
    /// [`Self::count_colours`], named `name` for the tests.
    fn corner_badge(&self, count: u64, mentions: bool, own: Option<Hsla>, name: String) -> Div {
        let t = &self.tokens;
        let (back, ink, token) = self.count_colours(mentions, own);
        Self::mark_edge(t.background)
            .top(scaled(-3.5))
            .right(scaled(-4.5))
            .child(
                div()
                    .min_w(scaled(12.))
                    .h(scaled(12.))
                    .px(scaled(3.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(back)
                    .shows(token)
                    .text_color(ink)
                    .font_family(fonts::code())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(scaled(9.))
                    .debug_selector(|| name)
                    .child(self.unread_text(count, mentions)),
            )
    }

    /// A count of unread messages at the end of a row, in
    /// [`Self::count_colours`].
    pub(super) fn unread_pill(&self, count: u64, mentions: bool, own: Option<Hsla>) -> Div {
        let (back, ink, token) = self.count_colours(mentions, own);
        pill(self.unread_text(count, mentions), back, ink).shows(token)
    }

    /// A count of something else, such as running tasks: a quiet one.
    pub(super) fn count_pill(&self, count: u64) -> Div {
        let t = &self.tokens;
        pill(count_text(count), t.unread_badge, t.text).shows(Token::UnreadBadge)
    }

    /// A word at the end of a row, for a room the account is not in.
    pub(super) fn word_pill(&self, word: &'static str) -> Div {
        let t = &self.tokens;
        div()
            .flex_none()
            .h(scaled(16.))
            .px(scaled(5.))
            .flex()
            .items_center()
            .rounded(shape::Corner::Small(4.))
            .bg(t.unread_badge)
            .shows(Token::UnreadBadge)
            .text_color(t.text)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(scaled(10.))
            .child(word)
    }

    pub(super) fn unread_dot(&self) -> Div {
        div()
            .flex_none()
            .size(scaled(7.))
            .rounded_full()
            .bg(self.tokens.text_muted)
    }

    /// The browsed account's spaces down the side: first the rooms outside
    /// any space, then the direct messages, then the avatar of each space the
    /// rail has (D940), in the user's order. A dot says a room in the space
    /// is unread, in the accent where one mentions the account.
    fn render_space_rail(&self, panel: PanelId, label: &str, cx: &Context<'_, Self>) -> AnyElement {
        let p = panel.raw();
        let t = &self.tokens;
        let account = self.nav.account;
        let marked = self.marked_rooms(account);
        // The rail's tabs in the order they are drawn: the pinned two first.
        let of = 2 + self.accounts.get(account).map_or(0, |m| m.strip.len());
        let mut at = 0;
        let pinned = [(Tab::Outside, Icon::Home), (Tab::Direct, Icon::Chat)].map(|(tab, which)| {
            let face = div()
                .size(scaled(26.))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(which, 16.).text_color(if self.nav.tab == tab {
                    t.text
                } else {
                    t.text_muted
                }));
            let title = super::navigator::pinned_title(tab).unwrap_or_default();
            let mark = self.pinned_mark(account, &marked, tab);
            at += 1;
            self.render_space_tab(p, (tab, None), (at, of), title, face, mark)
                .into_any_element()
        });
        let spaces: Vec<AnyElement> = self.accounts.get(account).map_or_else(Vec::new, |m| {
            m.strip
                .iter()
                .enumerate()
                .map(|(at, s)| {
                    let face = self
                        .room_face(account, s.space, s.face, &s.name, 26.)
                        .debug_selector(|| format!("navigator-{p}-space-{at}"));
                    let mark = self.space_row(account, &marked, s.space, false).badge;
                    let tab = (Tab::Space(s.space), Some(s.face.seed));
                    let tab = self.render_space_tab(p, tab, (at + 3, of), &s.name, face, mark);
                    self.rail_item(tab, OnRail::Space(s.space), s.name.clone(), cx)
                        .into_any_element()
                })
                .collect()
        });
        let divided = !spaces.is_empty();
        let frame = div()
            .flex_none()
            .w(scaled(RAIL))
            .h_full()
            .bar_ground(
                self.panel_ground(panel, t.background),
                NavigatorCorners::new(self.corners_of(panel), self.account_rail()).spaces,
            )
            .border_r(OUTLINE)
            .border_color(t.divider);
        let frame = Self::rail_frame(frame, OnRail::Space(RoomKey(0)), cx);
        let tabs = div()
            .id(SharedString::from(format!("navtabs-{p}")))
            .role(Role::TabList)
            .aria_label(format!("Spaces of {label}"))
            .flex()
            .flex_col()
            .py(spaced(6.))
            .gap(scaled(2.))
            .children(pinned)
            .when(divided, |d| {
                d.child(
                    div()
                        .flex_none()
                        .mx(scaled(12.))
                        .my(scaled(4.))
                        .h(px(1.))
                        .bg(t.divider),
                )
            })
            .children(spaces)
            .when(self.browsed().is_some(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .pt(spaced(4.))
                        .flex()
                        .justify_center()
                        .child(self.icon_button(
                            format!("kyubi.panel.navigator.{p}.create_join.open"),
                            Icon::Plus,
                            "Create or join a room or a space",
                            self.creating(),
                            None,
                            Box::new(create_join::OpenCreateJoin),
                        )),
                )
            });
        scrolled(format!("navtabs-{p}-scroll"), frame, tabs).into_any_element()
    }

    /// One tab of the space rail, drawn as `face`, with its unread `mark`.
    /// A space's tab has its colour `seed`: the mark beside a chosen space
    /// is in its colour (D116). A chosen space has no ring (D127).
    fn render_space_tab(
        &self,
        p: u64,
        (tab, seed): (Tab, Option<u64>),
        (at, of): (usize, usize),
        name: &str,
        face: Div,
        mark: RoomBadge,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        let selected = tab == self.nav.tab;
        let ticked = matches!(tab, Tab::Space(space) if self.entry_is_ticked(space));
        let indicator = seed
            .and_then(|seed| self.identity(Element::SpaceRailIndicator, seed))
            .unwrap_or(t.link);
        let key = super::navigator::tab_key(tab);
        let show = navigator::ShowTab { tab: key.clone() };
        let spaces: Vec<Tab> = self.nav_spaces().collect();
        let place = spaces.iter().position(|space| *space == tab);
        let last = place.is_some_and(|at| at + 1 == spaces.len());
        let tip = self.badge_tip_for(Words::say(name.to_owned()), Some(p), {
            let show = show.clone();
            move |_| {
                let mut acts: Vec<Box<dyn gpui::Action>> = vec![Box::new(show.clone())];
                match (tab, place) {
                    (Tab::Outside, _) => acts.push(Box::new(navigator::ShowOutside)),
                    (Tab::Direct, _) => acts.push(Box::new(navigator::ShowDirect)),
                    (Tab::Space(_), Some(at)) => {
                        acts.push(Box::new(navigator::ShowNthSpace { space: at + 1 }));
                    }
                    (Tab::Space(_), None) => {}
                }
                if last {
                    acts.push(Box::new(navigator::ShowLastSpace));
                }
                acts
            }
        });
        let tip = tip.acting_anywhere(self);
        let bar = div()
            .absolute()
            .left_0()
            .top(scaled(8.))
            .bottom(scaled(8.))
            .w(scaled(3.))
            .rounded_r(scaled(2.))
            .bg(indicator)
            .debug_selector(|| format!("navtab-{p}-{key}-indicator"));
        div()
            .id(SharedString::from(format!("navtab-{p}-{key}")))
            .role(Role::Tab)
            .aria_label({
                let mut said = name.to_owned();
                if mark.unread {
                    said.push_str(", ");
                    said.push_str(&labels::marks_text(mark));
                }
                if ticked {
                    said.push_str(", ticked");
                }
                said
            })
            .aria_selected(selected)
            .aria_position_in_set(at)
            .aria_size_of_set(of)
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                a11y::select_handler(Some(p), Box::new(show.clone())),
            )
            .pressable(format!("kyubi.panel.navigator.{p}.tab.{key}"), {
                let mark =
                    matches!(tab, Tab::Space(_)).then(|| navigator::MarkTab { tab: key.clone() });
                let show = a11y::click_handler(None, Box::new(show));
                move |event: &gpui::ClickEvent, window: &mut Window, cx: &mut App| match &mark {
                    Some(mark) if event.modifiers().secondary(cx) => {
                        window.dispatch_action(Box::new(mark.clone()), cx);
                    }
                    _ => show(event, window, cx),
                }
            })
            .menu_of(Subject::Space {
                account: self.nav.account + 1,
                tab: key.clone(),
            })
            .key_tipped(tip)
            .cursor_pointer()
            .relative()
            .flex_none()
            .w_full()
            .h(scaled(36.))
            .flex()
            .items_center()
            .justify_center()
            .child(
                // Without an id of its own GPUI keeps no hover state for it,
                // and a move onto it draws nothing (B431).
                div()
                    // GPUI repaints a hover only of an element with an ID.
                    .id("tile")
                    .p(scaled(2.))
                    .rounded(RADIUS_ACCOUNT)
                    .when(selected, |d| d.bg(t.selection).shows(Token::Selection))
                    .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
                    .debug_selector(|| format!("navtab-{p}-{key}-tile"))
                    .child(face),
            )
            .when(selected, |d| d.child(bar))
            .when(ticked, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom(scaled(1.))
                        .right(scaled(3.))
                        .debug_selector(|| format!("navtab-{p}-{key}-ticked"))
                        .child(tick_box(t, whole(true), false)),
                )
            })
            .when(mark.count > 0, |d| {
                d.child(
                    self.corner_badge(
                        mark.count,
                        mark.called,
                        seed.and_then(|seed| self.identity(Element::SpaceRailUnread, seed)),
                        format!("navtab-{p}-{key}-count"),
                    )
                    .top(scaled(0.))
                    .right(scaled(2.)),
                )
            })
            .when(mark.unread && mark.count == 0, |d| {
                d.child(
                    Self::mark_edge(t.background)
                        .top(scaled(2.))
                        .right(scaled(5.))
                        .child(
                            self.own_dot(Element::SpaceRailUnread, seed)
                                .debug_selector(|| format!("navtab-{p}-{key}-unread")),
                        ),
                )
            })
    }

    /// The dot on an unread space or room (D128, D451): in the colour of its
    /// `seed` where the switch of `element` is on, and the muted grey where
    /// that is off or the tab is no space's. Mentions have a number instead
    /// (D501).
    pub(super) fn own_dot(&self, element: Element, seed: Option<u64>) -> Div {
        let own = seed.and_then(|seed| self.identity(element, seed));
        div()
            .flex_none()
            .size(scaled(7.))
            .rounded_full()
            .bg(own.unwrap_or(self.tokens.text_muted))
    }

    /// The tree's head: the chosen space, with its avatar, and the account
    /// it is seen through, or what the account does instead of syncing.
    /// The space's name and avatar take its colour where their switches are
    /// on (D116).
    fn render_tree_head(&self, p: u64) -> AnyElement {
        let t = &self.tokens;
        let model = self.browsed();
        let chosen = match self.nav.tab {
            Tab::Outside | Tab::Direct => None,
            Tab::Space(k) => model.and_then(|m| m.strip.iter().find(|s| s.space == k)),
        };
        let space = match self.nav.tab {
            Tab::Outside => "Rooms".to_owned(),
            Tab::Direct => "Direct messages".to_owned(),
            Tab::Space(_) => chosen.map_or_else(String::new, |s| s.name.clone()),
        };
        let space_colour =
            chosen.and_then(|s| self.identity(Element::RoomListSpaceName, s.face.seed));
        let avatar = chosen.map(|s| {
            self.room_face(self.nav.account, s.space, s.face, &s.name, 18.)
                .debug_selector(|| format!("navigator-{p}-head-avatar"))
        });
        // Beside the list's two buttons the name of the tab needs the room
        // more than the account's, which the marker above says too.
        let aside_width = if chosen.is_some() { 72. } else { 110. };
        let aside = model.map(|model| {
            let state = accounts::state_name(model.state);
            let syncing = model.state == AccountState::Syncing;
            let text = if syncing {
                model.shown_name().to_owned()
            } else {
                state.to_owned()
            };
            div()
                .id(SharedString::from(format!("nav-sync-{p}")))
                .role(Role::Status)
                .aria_label(format!("{}: {state}", model.label))
                .accessibility_id(format!("kyubi.panel.navigator.{p}.sync"))
                .ml_auto()
                .max_w(scaled(aside_width))
                .truncate()
                .text_size(scaled(11.5))
                .text_color(if syncing { t.text_muted } else { t.warning })
                .child(crate::emoji::text(text))
        });
        div()
            .flex_none()
            .h(scaled(34.))
            .px(scaled(11.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .border_b(OUTLINE)
            .border_color(t.divider)
            .children(avatar)
            .child(
                div()
                    .map(|name| match chosen {
                        Some(_) => name.flex_1().min_w_0().truncate(),
                        None => name.flex_none(),
                    })
                    .text_size(scaled(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when_some(space_colour, gpui::Styled::text_color)
                    .child(space),
            )
            .children(self.render_messages_button(p))
            .children(aside)
            .children(self.render_list_buttons(p))
            .into_any_element()
    }

    /// The button that opens the messages in the shown space itself, while
    /// one is unread: that space has no row to say so (D454).
    fn render_messages_button(&self, p: u64) -> Option<Stateful<Div>> {
        let Tab::Space(space) = self.nav.tab else {
            return None;
        };
        // An unfolded space's row has its own marks alone.
        let none = MarkedRooms::default();
        let own = self.space_row(self.nav.account, &none, space, true).badge;
        let seed = self.nav_entry(space).map(|entry| entry.face.seed);
        own.unread.then(|| {
            self.icon_button(
                format!("kyubi.panel.navigator.{p}.messages"),
                Icon::Chat,
                "Unread messages in this space. Open them",
                false,
                None,
                Box::new(navigator::OpenMessages { space: true }),
            )
            .relative()
            .child(
                div()
                    .absolute()
                    .top(scaled(1.))
                    .right(scaled(1.))
                    .child(self.own_dot(Element::RoomListUnread, seed)),
            )
        })
    }

    /// The buttons that change the order of the list and what its rows show
    /// (D175), once there is an account to list the rooms of.
    fn render_list_buttons(&self, p: u64) -> Option<Div> {
        self.browsed()?;
        let style = self.nav_style();
        let rows = match style.rows {
            RoomRows::Compact => Icon::RowsCompact,
            RoomRows::Preview => Icon::RowsPreview,
        };
        Some(
            div()
                .flex_none()
                .flex()
                .flex_row()
                .mr(scaled(-5.))
                .child(
                    div()
                        .menu_of(Subject::RoomOrder { panel: p })
                        .child(self.icon_button(
                            format!("kyubi.panel.navigator.{p}.sort"),
                            Icon::Sort,
                            self.sort_label(),
                            false,
                            None,
                            Box::new(navigator::NextSort),
                        )),
                )
                .child(self.icon_button(
                    format!("kyubi.panel.navigator.{p}.rows"),
                    rows,
                    nav_style::rows_label(style.rows),
                    false,
                    None,
                    Box::new(navigator::ToggleRows),
                )),
        )
    }

    /// The filter field, with the key that reaches it.
    fn render_nav_filter(&self, p: u64, cx: &App) -> Option<AnyElement> {
        let t = &self.tokens;
        let filter = self.navigator.filter.as_ref()?;
        let focus = filter.input.read(cx).focus_handle(cx);
        Some(
            div()
                .key_context("NavigatorFilter")
                .relative()
                .child(a11y::field_target(
                    format!("kyubi.panel.navigator.{p}.filter"),
                    focus,
                ))
                .child(a11y::field_border(&filter.input, t))
                .flex_none()
                .mx(scaled(8.))
                .mt(scaled(8.))
                .mb(scaled(4.))
                .h(scaled(27.))
                .px(scaled(7.))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(6.))
                .rounded(RADIUS_CONTROL)
                .bg(t.background)
                .text_size(scaled(12.))
                .child(icon(Icon::Search, 13.).text_color(t.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(Input::new(&filter.input)),
                )
                .map(|d| {
                    let clear = self.clear_button(
                        p,
                        format!("kyubi.panel.navigator.{p}.filter.clear"),
                        CLEAR_FILTER,
                        &filter.input,
                        Box::new(navigator::ClearFilter),
                        cx,
                    );
                    // The key that reaches the field gives its place to the
                    // button once something is typed.
                    match clear {
                        Some(clear) => d.child(clear),
                        None => d.children(self.frame_keys.nav_filter(p).map(|k| self.key_cap(&k))),
                    }
                })
                .into_any_element(),
        )
    }

    /// What the arrow keys chose, spoken while they are pressed in the filter
    /// field: with the focus in the tree, its entry is the focused one.
    fn nav_choice(&self, cx: &App) -> Option<LiveRegion> {
        let filter = self.navigator.filter.as_ref()?;
        let rows = self.nav_rows();
        let at = self.nav.selection;
        let name = rows.get(at).map(|row| {
            let badge = labels::marks_text(self.row_shows(row).0);
            format!("{}, {badge}", row.name)
        });
        live_region::selection(
            "kyubi.panel.navigator.selection",
            name.as_deref(),
            at,
            rows.len(),
        )
        .map(|region| region.typing_in(filter.input.read(cx).focus_handle(cx)))
    }

    /// What the focused navigator's filter was asked for and no room here
    /// has: the switcher opens with it typed, since it looks in every
    /// account and space.
    pub(super) fn nav_sought_in_vain(&self, cx: &App) -> Option<String> {
        let focused = self.panel_kind(self.layout.focused_panel());
        if focused != PanelKind::View(ViewKind::Navigator) {
            return None;
        }
        let filter = self.navigator.filter.as_ref()?;
        let sought = filter.input.read(cx).value().trim().to_owned();
        (!sought.is_empty() && self.nav_rows().is_empty()).then_some(sought)
    }

    /// The room tree, of which only the rows on screen are drawn.
    fn render_tree(&self, p: u64, label: &str, cx: &Context<'_, Self>) -> AnyElement {
        let rows = Rc::new(self.nav_rows());
        let count = rows.len();
        let filtered = self
            .navigator
            .filter
            .as_ref()
            .is_some_and(|f| !f.query.is_empty());
        let here = self.room_in_view();
        // The row of each room that a digit opens, its key's badge's (D860).
        let spaces: Vec<bool> = rows.iter().map(|row| row.space).collect();
        let digits: Vec<(usize, usize)> = (1..=9)
            .filter(|_| self.nav_rows_here())
            .filter_map(|room| Some((nth_room(&spaces, room)?, room)))
            .collect();
        // The list is told how high each row is, so it knows where one far
        // away stands (D454).
        let previews = self.nav_style().rows == RoomRows::Preview;
        let heights = rows
            .iter()
            .map(|row| {
                size(
                    px(0.),
                    scaled(if two_lines(row, previews) {
                        preview_row()
                    } else {
                        high()
                    })
                    .to_pixels(self.rem),
                )
            })
            .collect();
        let list = v_virtual_list(
            cx.entity(),
            SharedString::from(format!("tree-{p}-rows")),
            Rc::new(heights),
            move |this: &mut Self, range: Range<usize>, _window, cx| {
                let me = cx.weak_entity();
                // The last call of a frame is for the rows in sight.
                this.navigator.drawn = range.clone();
                range
                    .filter_map(|i| Some((i, rows.get(i)?)))
                    .map(|(i, row)| {
                        let nth = digits.iter().find(|(at, _)| *at == i).map(|(_, n)| *n);
                        this.render_tree_row(p, (i, count), row, nth, here, &me)
                    })
                    .collect::<Vec<_>>()
            },
        )
        .track_scroll(&self.navigator.scroll.0)
        .flex_grow(1.)
        .min_h(px(0.));
        // Nothing is said of accounts while the registry's are being read
        // or a login runs: there may be one in a moment.
        let none = self.live_accounts().is_empty();
        let awaited = self
            .accounts
            .get(self.nav.account)
            .filter(|m| !tab_has_come(m, self.nav.tab))
            .and_then(|m| super::timeline_view::awaited(m.state, "Loading rooms\u{2026}"));
        // Its rooms are in a database that nobody has open (D597).
        let rests = !none && self.rests(self.nav.account);
        let said = match (none, filtered) {
            (true, _) if self.pending_logins > 0 => "",
            (true, _) => "No accounts yet",
            (false, true) => "No room here has that name",
            (false, false) if rests => "This account is paused. Connect it to see its rooms.",
            (false, false) => awaited.unwrap_or("No rooms here"),
        };
        let empty = div()
            .px(scaled(12.))
            .py(spaced(10.))
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(10.))
            .text_size(scaled(12.))
            .text_color(self.tokens.text_muted)
            .child(super::timeline_view::come_late(
                format!("tree-{p}-says-{:?}-{said}", self.nav.tab),
                div().child(said),
            ))
            .when(none && self.pending_logins == 0, |d| {
                d.child(self.text_button(
                    p,
                    format!("kyubi.panel.navigator.{p}.first_account"),
                    "Add an account",
                    true,
                    Box::new(add_account::Add),
                ))
            })
            .when(!none && filtered, |d| {
                d.child(self.text_button(
                    p,
                    format!("kyubi.panel.navigator.{p}.seek_everywhere"),
                    "Look everywhere",
                    false,
                    Box::new(crate::actions::switcher::Open),
                ))
                .child(self.text_button(
                    p,
                    format!("kyubi.panel.navigator.{p}.show_all"),
                    CLEAR_FILTER,
                    false,
                    Box::new(navigator::ClearFilter),
                ))
            })
            .when(rests && !filtered, |d| {
                d.child(self.text_button(
                    p,
                    format!("kyubi.panel.navigator.{p}.connect"),
                    "Connect",
                    true,
                    Box::new(super::account_actions::Resume {
                        account: Some(self.nav.account + 1),
                    }),
                ))
            })
            .when(!none && !rests && !filtered && awaited.is_none(), |d| {
                d.child(self.text_button(
                    p,
                    format!("kyubi.panel.navigator.{p}.first_room"),
                    "Create or join a room",
                    false,
                    Box::new(create_join::OpenCreateJoin),
                ))
            });
        div()
            .id(SharedString::from(format!("tree-{p}")))
            .role(Role::ListBox)
            .aria_label(format!("Rooms of {label}"))
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            // What an empty list says is cut where the window is too low.
            .overflow_hidden()
            .py(spaced(3.))
            .map(|d| {
                if count == 0 {
                    d.child(empty)
                } else {
                    d.child(list).child(scroll_bar(&self.navigator.scroll.0))
                }
            })
            .into_any_element()
    }

    /// Row `i` of the tree's `count`: a room with its avatar, whether it is
    /// encrypted and its badge, or a subspace with its fold and its avatar.
    /// `nth` is a room's place, where a digit opens it, and `here` the room
    /// in view.
    fn render_tree_row(
        &mut self,
        p: u64,
        (i, count): (usize, usize),
        row: &NavRow,
        nth: Option<usize>,
        here: Option<(usize, RoomKey)>,
        me: &WeakEntity<Self>,
    ) -> AnyElement {
        let account = self.nav.account;
        let k = self.timeline_context(account, row.room).raw();
        // A room in several subspaces has an entry under each, so one under
        // a subspace is named by that too.
        let under = row
            .parent
            .map(|parent| self.timeline_context(account, parent).raw());
        let t = &self.tokens;
        let label = self.accounts.get(account).map_or("", |a| a.label.as_str());
        let (badge, latest) = self.row_shows(row);
        let selected = i == self.nav.selection;
        let open_here = here == Some((account, row.room));
        let focused =
            self.panel_kind(self.layout.focused_panel()) == PanelKind::View(ViewKind::Navigator);
        let keys = self.row_mark(focused, selected);
        let space = row.space;
        let room = self.nav_entry(row.room);
        // An invitation asks for an answer, as an unread message does.
        let invited = room.and_then(labels::membership_mark);
        let calls = room.is_some_and(|e| offers(Some(e.membership)).accept);
        let bright = badge.unread || open_here || calls;
        let face = room.map_or_default(|e| e.face);
        let place = under.map_or_else(|| k.to_string(), |s| format!("{k}.under.{s}"));
        // A subspace's name has a switch of its own (D116).
        let as_name = if space {
            Element::RoomListSubspaceName
        } else {
            Element::RoomListName
        };
        let named = room.and(self.identity(as_name, face.seed));
        let style = self.nav_style();
        let tooltip = self.latest_tip(row, latest.is_some(), style.tooltips, me);
        let previews = style.rows == RoomRows::Preview;
        let (height, size) = if two_lines(row, previews) {
            (preview_row(), PREVIEW_AVATAR)
        } else {
            (high(), AVATAR)
        };
        let avatar = self
            .room_face(account, row.room, face, &row.name, size)
            .flex_none()
            .debug_selector(|| format!("navigator-{p}-avatar-{place}"));
        // Every row has the column, a room's empty, so a subspace's avatar
        // stands where a room's of its depth does (Q345, D105).
        let fold = div()
            .flex_none()
            .w(scaled(CHEVRON))
            .flex()
            .justify_center()
            .when(space, |d| {
                let which = if row.open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                };
                d.child(icon(which, CHEVRON).text_color(t.text_muted))
            });
        // The exception is marked: most rooms are encrypted.
        let unencrypted =
            (!space && invited.is_none() && !room.is_some_and(|e| e.encrypted)).then(|| {
                div()
                    .debug_selector(|| format!("navigator-{p}-unencrypted-{place}"))
                    .child(icon(Icon::Unlock, 11.).text_color(t.text_muted))
            });
        // Silent, or with a level of its own (D507).
        let sign = (!space).then(|| self.room_sign(account, row.room));
        let sign = sign.flatten();
        let bell = sign.map(|sign| {
            let select = navigator::Select { entry: k, under };
            self.sign_button((p, &place), (account, row.room), sign, select)
        });
        // A number for what notifies, and a dot for anything else unread
        // (D1145).
        let unread = if badge.count > 0 {
            let own = room.and_then(|_| self.identity(Element::RoomListUnread, face.seed));
            Some(
                self.unread_pill(badge.count, badge.called, own)
                    .debug_selector(|| format!("navigator-{p}-count-{place}")),
            )
        } else {
            badge.unread.then(|| {
                self.own_dot(Element::RoomListUnread, room.map(|_| face.seed))
                    .debug_selector(|| format!("navigator-{p}-unread-{place}"))
            })
        };
        // The marks of all rows stand in one column at the end, each in its
        // middle, so a dot, a count of one digit and the open lock line up
        // from row to row. Where a row has several, each stands in a column
        // of its own, with what is unread last (D451).
        let marks = [bell, unencrypted, unread];
        let in_column = |mark: Div| {
            div()
                .flex_none()
                .min_w(scaled(MARK))
                .flex()
                .justify_center()
                .child(mark)
        };
        let select = navigator::Select { entry: k, under };
        let ticked = self.entry_is_ticked(row.room);
        let any = self.entries_ticked();
        let group: SharedString = format!("entry-{p}-{place}-row").into();
        // A room's box stands in the empty column of the folds. A space has
        // its fold there, so its box comes with the first tick, before it.
        let tick = (!space || any).then(|| {
            self.row_tick(RowTick {
                panel: None,
                place: TickPlace::MIDDLE,
                id: format!("kyubi.panel.navigator.{p}.entry.{place}.tick"),
                group: group.clone(),
                label: row.name.clone().into(),
                on: ticked,
                any,
                tick: Box::new(navigator::MarkEntry { entry: k, under }),
                draw: Box::new(navigator::MarkTo { entry: k, under }),
            })
        });
        let name_size = scaled(if space { 12. } else { 13. });
        let name_colour = named.unwrap_or(if bright && !space {
            t.text
        } else {
            t.text_muted
        });
        let said = latest.as_ref().map(LatestLine::said);
        // A space has its unread message on the line of its name (D454).
        let (beside, latest) = if space {
            (latest, None)
        } else {
            (None, latest)
        };
        let name = match beside {
            Some(line) => {
                let style = TextStyleRefinement {
                    color: Some(name_colour),
                    font_size: Some(name_size.into()),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..TextStyleRefinement::default()
                };
                let message = self.space_message(p, &place, line.said(), select.clone(), me);
                let probe = format!("navigator-{p}-name-{place}");
                LatestLine::behind(&row.name, style, probe, message).flex_1()
            }
            None => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(name_size)
                .text_color(name_colour)
                .when(bright || space, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(crate::emoji::text(row.name.clone())),
        };
        // Under the name, what was written last (D175). A row without a
        // message keeps the name in its middle.
        let under_name = latest.map(|line| {
            let name = format!("navigator-{p}-latest-{place}");
            line.draw(&name)
                .text_size(scaled(11.5))
                .text_color(t.text_muted)
                .debug_selector(|| name)
        });
        let edge = account_edge(
            room.and(self.identity(Element::RoomListIndicator, face.seed))
                .unwrap_or(t.link),
            2.5,
            RoundEdge::ROW,
            || format!("navigator-{p}-edge-{place}"),
        );
        let entry = div()
            .id(SharedString::from(format!("entry-{p}-{place}")))
            .role(Role::ListBoxOption)
            .aria_label({
                let said = Self::label_with_sign(
                    labels::entry_label(&row.name, badge, invited, label),
                    sign,
                );
                if ticked {
                    format!("{said}, ticked").into()
                } else {
                    said
                }
            })
            .when_some(said, gpui::StatefulInteractiveElement::aria_description)
            .aria_selected(selected)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(count)
            .when(space, |d| d.aria_expanded(row.open))
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                a11y::select_handler(Some(p), Box::new(select.clone())),
            )
            .map(|entry| {
                let id = format!("kyubi.panel.navigator.{p}.entry.{place}");
                // Hint mode presses from inside an update of the workspace,
                // so the press waits for its end.
                let (me, pick) = (me.clone(), select.clone());
                let open = move |how: OpenRoom, window: &mut Window, cx: &mut App| {
                    let (me, pick) = (me.clone(), pick.clone());
                    window.defer(cx, move |window, cx| {
                        let _gone = me.update(cx, |ws, cx| ws.press_entry(&pick, how, window, cx));
                    });
                };
                // A click shows the room as a preview, ready to type in, as
                // `i` does (D200), and a second keeps it, as `shift-enter`
                // does (D99), and ends in its composer too. A subspace folds
                // at once.
                let write = open.clone();
                let click = move |event: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    let held = event.modifiers();
                    if held.shift || held.secondary(cx) {
                        let act: Box<dyn gpui::Action> = if held.shift {
                            Box::new(navigator::MarkTo { entry: k, under })
                        } else {
                            Box::new(navigator::MarkEntry { entry: k, under })
                        };
                        window.dispatch_action(act, cx);
                        return;
                    }
                    let how = if event.click_count() > 1 {
                        OpenRoom::WriteTab
                    } else {
                        OpenRoom::Write
                    };
                    write(how, window, cx);
                };
                if space {
                    entry.pressable(id, click)
                } else {
                    // A room opens in a split right of the target, as `v`
                    // does: hint mode's label finished with `shift` (D122).
                    entry.pressable_or_split(id, click, move |window, cx| {
                        let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
                        open(OpenRoom::Keep(beside), window, cx);
                    })
                }
            })
            .menu_of(Subject::Room { entry: k, under })
            .when_some(tooltip, gpui::StatefulInteractiveElement::tooltip)
            // Focus stays on the panel while j and k move the selection, so
            // the selected entry is the active descendant a screen reader
            // announces.
            .when(
                selected,
                gpui::StatefulInteractiveElement::aria_active_descendant,
            )
            .cursor_pointer()
            .group(group)
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(scaled(6.))
            .when(space && any, |d| d.pl(scaled(TICK_MARGIN)))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(7.))
            .rounded(RADIUS_CONTROL)
            .border(FOCUS)
            .border_color(if keys == RowMark::Outline {
                t.focus_ring
            } else {
                transparent_black()
            })
            .map(|d| match (open_here, selected || ticked) {
                (true, _) => d.chosen(t).shows(Token::Selection),
                (false, true) => d.bg(t.hover).shows(Token::Hover),
                (false, false) => d.hover(|d| d.bg(t.hover)),
            })
            .child(fold)
            .child(avatar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(scaled(1.))
                    .child(div().min_w_0().flex().flex_row().items_center().child(name))
                    .children(under_name),
            )
            .children(invited.map(|mark| self.word_pill(mark)))
            .children(marks.into_iter().flatten().map(in_column))
            .children(tick)
            // The other marks of the open room stand in the place of its edge.
            .when(open_here && shape::chosen() == SelectionStyle::Fill, |d| {
                d.child(edge)
            })
            .when_some(nth, |d, room| {
                d.key_badge(self.focused_place(), move |_| {
                    vec![Box::new(navigator::OpenNthRoom { room })]
                })
            })
            .when(keys == RowMark::Wedge, |d| {
                d.child(
                    wedge(t, open_here).debug_selector(|| format!("navigator-{p}-keys-{place}")),
                )
            })
            .map(|d| {
                // A space has no timeline to put anywhere.
                if space {
                    d
                } else {
                    self.draggable(d, What::Entry(k), row.name.clone())
                }
            });
        // A line runs down beside each subspace's children.
        let guides = (0..row.depth).map(|_| {
            div()
                .flex_none()
                .w(scaled(INDENT))
                .h_full()
                .flex()
                .justify_center()
                .child(div().w(px(1.)).h_full().bg(t.divider))
        });
        div()
            .debug_selector(|| format!("navigator-{p}-row-{place}"))
            .w_full()
            .h(scaled(height))
            .px(scaled(5.))
            .flex()
            .flex_row()
            .children(guides)
            .child(entry)
            .into_any_element()
    }

    /// The unread message of a space, `said` behind the space's name. A
    /// press on it opens the space's messages, where one on the rest of the
    /// row folds the space (D454).
    fn space_message(
        &self,
        p: u64,
        place: &str,
        said: String,
        select: navigator::Select,
        me: &WeakEntity<Self>,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        let id = format!("kyubi.panel.navigator.{p}.entry.{place}.messages");
        let probe = format!("navigator-{p}-latest-{place}");
        let me = me.clone();
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label("Open the messages in this space")
            .debug_selector(|| probe)
            .pressable(id, move |_, window, cx| {
                // The row under it folds the space.
                cx.stop_propagation();
                let (me, select) = (me.clone(), select.clone());
                window.defer(cx, move |window, cx| {
                    let _gone = me.update(cx, |ws, cx| {
                        if ws.select_entry(select.entry, select.under, cx) {
                            ws.open_space_messages(false, window, cx);
                        }
                    });
                });
            })
            .text_size(scaled(11.5))
            .text_color(t.text_muted)
            .hover(|d| d.text_color(t.text))
            .child(crate::emoji::text(said))
    }

    /// What is on screen in the centre when it is split: each group's shown
    /// panel, in the order the groups are read in, the focused one marked. A
    /// click focuses it.
    fn render_on_screen(&self, p: u64, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let t = &self.tokens;
        let shown: Vec<PanelId> = self
            .layout
            .reading_order(Region::Centre)
            .into_iter()
            .filter_map(|group| match self.layout.node(group) {
                Some(NodeView::TabGroup { panels, active, .. }) => panels.get(active).copied(),
                _ => None,
            })
            .filter(|panel| self.on_screen(*panel))
            .collect();
        if shown.len() < 2 {
            return None;
        }
        let me = cx.weak_entity();
        let rows = shown
            .into_iter()
            .map(|panel| self.render_shown(p, panel, &me));
        let list = div()
            .id(SharedString::from(format!("onscreen-{p}")))
            .role(Role::Group)
            .aria_label("On screen")
            .px(scaled(5.))
            .pt(spaced(6.))
            .pb(spaced(8.))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(scaled(7.))
                    .pb(spaced(3.))
                    .text_size(scaled(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_muted)
                    .child("On screen"),
            )
            .children(rows);
        let frame = div()
            .flex_none()
            .max_h(scaled(190.))
            .border_t(OUTLINE)
            .border_color(t.divider);
        Some(scrolled(format!("onscreen-{p}-scroll"), frame, list).into_any_element())
    }

    /// One row of "On screen".
    fn render_shown(&self, p: u64, panel: PanelId, me: &WeakEntity<Self>) -> AnyElement {
        let t = &self.tokens;
        let raw = panel.raw();
        let focused = panel == self.layout.focused_panel();
        let avatar = self.panel_account(panel).map(|account| {
            self.account_face(account, 14.)
                .debug_selector(|| format!("onscreen-{p}-{raw}-avatar"))
        });
        let name = self.tab_title(panel);
        let me = me.clone();
        let click = move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            let me = me.clone();
            window.defer(cx, move |window, cx| {
                let _gone = me.update(cx, |ws, cx| ws.press_shown(raw, window, cx));
            });
        };
        let row = div().id(SharedString::from(format!("onscreen-{p}-{raw}")));
        self.draggable(row, What::Panel(raw), name.clone())
            .role(Role::Button)
            .aria_label(self.marked_title(panel))
            .pressable(format!("kyubi.panel.navigator.{p}.shown.{raw}"), click)
            .menu_of(Subject::Panel { panel: raw })
            .cursor_pointer()
            .flex_none()
            .h(scaled(25.))
            .px(scaled(7.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(7.))
            .rounded(RADIUS_CONTROL)
            .when(focused, |d| d.bg(t.selection))
            .when(!focused, |d| d.hover(|d| d.bg(t.hover)))
            .children(avatar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(scaled(12.))
                    .text_color(if focused { t.text } else { t.text_muted })
                    .when(self.gives_way(panel), gpui::Styled::italic)
                    .child(crate::emoji::text(name)),
            )
            .into_any_element()
    }
}
