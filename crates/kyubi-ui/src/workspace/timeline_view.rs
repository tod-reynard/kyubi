// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How a timeline panel looks
//! ([design-language.md, Timeline](../../../../docs/design-language.md#timeline)):
//! its header, its rows, its composer, and the members beside them when
//! their sidebar is open (`members.rs`). The thread and event panels draw
//! their messages with the same [`Workspace::row_frame`].
//!
//! What the panel lists, what each row is and what may be selected are
//! decided elsewhere (`row_actions.rs`, `timeline_list.rs` and the core);
//! this file only draws the answers.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, Context, Div, ExternalPaths, FocusHandle, Focusable as _, FontWeight,
    HighlightStyle, Hsla, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, StyledText, Window,
    container_query, div, list, px, relative,
};
use gpui_base::ElementExt as _;
use gpui_base::input::{Textarea, TextareaState};
use kyubi_core::layout::{NodeView, PanelId};
use kyubi_core::renderer::UnsupportedEvents;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::AccountState;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{
    Divider, FileKind, Reaction, ReplyPreview, RoomEntry, RoomKey, RowContent, RowKey, RowPool,
    SendState, TimelineRow, UserKey,
};

use super::context_menu::HasMenu as _;
use super::context_menu::actions::Subject;
use super::head_line::{self, HeadText};
use super::id_draw;
use super::id_words::id_halves;
use super::identity::Element;
use super::key_tip::Words;
use super::navigator_view::{id_tip, id_wrap};
use super::row_actions::PointedAt;
use super::row_readers::{self, Group};
use super::{
    DrawnRows, Workspace, labels, row_actions, row_notes, send_as, thread_rows, trust_mark,
    who_reacted,
};
use crate::a11y::{self, Pressable as _};
use crate::accounts::{self, AccountModel, Reader, Text, composer};
use crate::actions;
use crate::actions::panel::What;
use crate::assets::{Icon, MONO, icon};
use crate::emoji::{REACTION_LINE, REACTION_PAD, REACTION_TEXT};
use crate::module_rows;
use crate::scroll::list_scroll_bar;
use crate::theme::{RADIUS_CONTROL, TEXT, scaled};
use row_notes::MARK_GAP;

/// How tall a message not drawn yet is taken to be, for the scroll bar.
pub(super) const ROW_ABOUT: f32 = 44.;

/// The height of a panel's header.
pub(super) const HEADER: f32 = 41.;
/// The least width a sender's display name gives way to, in design pixels
/// (D125).
const NAME_LEAST: f32 = 40.;
/// The room a composer keeps for its text before its buttons give way.
const COMPOSER_TEXT: f32 = 120.;
/// The gap between a sender's display name and their user ID, in design
/// pixels.
const SENDER_GAP: f32 = 6.;
/// How strong a composer's hint is, beside other muted text.
const HINT: f32 = 0.75;
/// The line height of a row's body, as a multiple of its text size.
const BODY_LINE: f32 = 1.48;
/// The gap between a row's head and what stands below it, in design
/// pixels.
const ROW_GAP: f32 = 3.;
/// The size of a sender's avatar beside their message, in design pixels:
/// the head's line, the gap below it and one line of the body, so the
/// avatar spans the two lines every message has, its top on the head's
/// and its bottom on the first body line's.
pub(super) const SENDER_AVATAR: f32 = head_line::LINE + ROW_GAP + TEXT * BODY_LINE;
/// The width below which a selected message's buttons are icons alone.
/// The row's marks beside them included.
const ROW_BUTTONS: gpui::Rems = scaled(500.);
/// The action that opens a room's thread list, which the threads module
/// registers.
const OPEN_THREADS: &str = "threads::OpenList";
/// The action that opens the selected message's thread, the threads
/// module's.
const OPEN_THREAD: &str = "threads::Open";
/// The threads module's ID.
pub(super) const THREADS: &str = "threads";

/// A composer's hint, and where in it the account's user ID and the room
/// it sends to stand.
pub(super) struct HintParts {
    /// The hint.
    pub(super) text: String,
    /// The user ID's bytes in it.
    pub(super) user: std::ops::Range<usize>,
    /// The room's address, or the people of a direct room, where the room
    /// is known.
    pub(super) room: Option<std::ops::Range<usize>>,
    /// Each identifier's bytes in it, in order, drawn in the monospace face
    /// (D123): the user ID, unless the account is named by its label while
    /// its ID is not known, and the room's address or each person's ID.
    pub(super) ids: Vec<std::ops::Range<usize>>,
}

/// A part of a row's sender line (D123), in the order
/// [`sender_parts`] gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SenderPart<'a> {
    /// The sender's display name, in the text face and their colour.
    Name(&'a str),
    /// A user ID, in the monospace face: after the display name and muted,
    /// or `alone` in the name's place for a sender who set none.
    Id {
        /// The user ID.
        id: &'a str,
        /// Whether it stands for a name the sender did not set.
        alone: bool,
    },
}

impl SenderPart<'_> {
    /// Which text of a row's head the part is, by its face and size.
    pub(super) const fn head_text(self) -> HeadText {
        match self {
            Self::Name(_) => HeadText::Name,
            Self::Id { alone: false, .. } => HeadText::Id,
            Self::Id { alone: true, .. } => HeadText::IdAlone,
        }
    }

    /// The face the part is drawn in: `None` for the theme's text face.
    /// Every user ID is drawn in the monospace face, so a look-alike ID
    /// shows as one (D123).
    pub(super) const fn family(self) -> Option<&'static str> {
        match self {
            Self::Name(_) => None,
            Self::Id { .. } => Some(MONO),
        }
    }
}

/// A part of a sender line as the line keeps it once built, owning its
/// text.
enum SenderText {
    /// The display name.
    Name(String),
    /// A user ID, `alone` in the name's place.
    Id { id: String, alone: bool },
}

/// What a row's sender line draws: the display name and then the user ID,
/// or the user ID alone for a sender who set no display name (D123). Text
/// to draw only (D92): labels take [`accounts::sender_label`].
pub(super) fn sender_parts(r: &TimelineRow) -> Vec<SenderPart<'_>> {
    match (&r.sender_id, r.named_by_id()) {
        (_, true) => vec![SenderPart::Id {
            id: &r.sender_name,
            alone: true,
        }],
        (Some(id), false) => vec![
            SenderPart::Name(&r.sender_name),
            SenderPart::Id { id, alone: false },
        ],
        (None, false) => vec![SenderPart::Name(&r.sender_name)],
    }
}

/// One row as its panel draws it: what [`Workspace::row_frame`] needs
/// beside the row itself.
pub(super) struct RowFrame<'a> {
    /// The panel's view, in the row's `accessibility_id`.
    pub(super) view: &'static str,
    /// What the row's element ID starts with, before the row's key.
    pub(super) id: String,
    pub(super) role: Role,
    pub(super) panel: u64,
    /// The account the panel is bound to, by its index, and the room.
    pub(super) place: (usize, RoomKey),
    pub(super) row: &'a TimelineRow,
    /// Its place among the rows drawn, from 0, and how many are drawn.
    pub(super) at: Option<(usize, usize)>,
    pub(super) selected: bool,
    /// Whether the panel's list holds the keys, so that a selected row is
    /// drawn as one ([`Workspace::selection_shown`]). The accessibility tree
    /// says which row is selected either way, as the navigator's does.
    pub(super) shown: bool,
    /// What a screen reader says.
    pub(super) label: String,
    /// The people who have read up to it (D185); none in a panel that
    /// draws no readers, whose rows keep no column for them.
    pub(super) readers: Option<Group<'a>>,
    /// The absolute action that selects the row.
    pub(super) select: Box<dyn Action>,
}

/// Dispatches actions in order, as [`a11y::click_handler`] does one.
pub(super) fn click_all(
    panel: u64,
    all: Vec<Box<dyn Action>>,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        cx.stop_propagation();
        window.dispatch_action(Box::new(actions::ActivatePanel { panel }), cx);
        for action in &all {
            window.dispatch_action(action.boxed_clone(), cx);
        }
    }
}

/// `part` of a message's head as what a click opens its sender's profile
/// from (D440). It is no hint target of its own, which would put two more
/// labels on every message: `u` and the message's menu do the same.
pub(super) fn opens_person(
    part: Stateful<Div>,
    panel: u64,
    user: Option<UserKey>,
) -> Stateful<Div> {
    let Some(user) = user else {
        return part;
    };
    let open = super::person::actions::Open {
        panel: Some(panel),
        user: Some(user.0),
    };
    part.cursor_pointer()
        .on_click(move |_, window: &mut Window, cx: &mut App| {
            // The click is the name's, and not the row's too.
            cx.stop_propagation();
            window.dispatch_action(Box::new(open.clone()), cx);
        })
}

impl Workspace {
    /// A timeline panel: its header naming the room and the sending
    /// account, its rows through the panel's list, its composer, and the
    /// room's members at the right while their sidebar is open.
    pub(super) fn render_timeline(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let p = panel.raw();
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        let room_name = model.room_name(room);
        if self.not_joined_yet(account, room) {
            return div()
                .flex()
                .flex_col()
                .size_full()
                .child(self.render_timeline_header(panel, account, room, model, &room_name))
                .child(self.render_invitation(p, account, room))
                .into_any_element();
        }
        // What draws the rows the core timeline does not: a module's
        // renderer or the generic fallback, as the core chooses for the
        // room's resolutions (features-and-mscs.md, Renderer registry).
        let modules = row_actions::modules_or_none(cx);
        let setting = self.features.unsupported_events(
            account,
            room,
            LookupFor::Room,
            &model.acct.to_string(),
            cx,
        );
        // The list holds one item for each row of the mirror, drawn or not
        // (verification.md §36, reading 1), and draws each by its place.
        // The rows' places among those drawn, for the feed's set positions,
        // are counted once a frame.
        let positions = Rc::new(self.drawn_positions(account, room, &modules, setting));
        let rows = self.lists.list(p).cloned().map(|state| {
            list(
                state,
                cx.processor(move |this: &mut Self, ix: usize, _window, cx| {
                    let drawn = DrawnRows {
                        modules: &modules,
                        setting,
                        positions: &positions,
                    };
                    let row = this.render_timeline_row(panel, account, room, ix, &drawn, cx);
                    // The list's latest layout is the source of the rows
                    // on screen (verification.md §36, reading 38).
                    this.lists.drawn_row(p, ix, row)
                }),
            )
            // The feed's column gives the list the height left over
            // (the gpui skill's `list` example).
            .flex_1()
            .w_full()
        });
        let sidebar = self
            .members_shown(p)
            .then(|| self.render_member_sidebar(panel, account, room, cx));
        let dropped = SharedString::from(format!("drop-files-{p}"));
        div()
            .flex()
            .flex_col()
            .size_full()
            // A file let go anywhere on the timeline is attached, as
            // `composer::Attach` does it (`pasted.rs`).
            .relative()
            .group(dropped.clone())
            .on_drop(cx.listener(move |this, files: &ExternalPaths, window, cx| {
                this.activate_panel(p, window, cx);
                if this.refuse_read_only(panel, cx) {
                    return;
                }
                this.attach_paths(panel, files.paths(), window, cx);
            }))
            .child(self.render_timeline_header(panel, account, room, model, &room_name))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            // A press here takes the keys back from the
                            // member sidebar.
                            .capture_any_mouse_down(cx.listener(move |this, _, _, _| {
                                this.activate_sidebar(p, false);
                            }))
                            .children(self.render_pinned(p, &room_name))
                            .child(
                                div()
                                    .id(SharedString::from(format!("rows-{p}")))
                                    .debug_selector(|| format!("rows-{p}"))
                                    // A feed: rows are added and removed at
                                    // either end as history loads (WAI-ARIA
                                    // 1.2, feed).
                                    .role(Role::Feed)
                                    .aria_label(format!("Messages in {room_name}"))
                                    .relative()
                                    .flex()
                                    .flex_col()
                                    .flex_grow(1.)
                                    .min_h_0()
                                    .children(rows)
                                    .children(
                                        self.lists
                                            .list(p)
                                            .map(|l| list_scroll_bar(l, px(ROW_ABOUT))),
                                    )
                                    // A selection stays in its list (D207).
                                    .contain_text_selection("text"),
                            )
                            .child(
                                // The dialogs, which the composer waits for.
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_none()
                                    .px(scaled(14.))
                                    .children(self.render_confirms(p, model))
                                    .children(self.render_link_ask(p))
                                    .children(self.render_leaving(p, "timeline"))
                                    .children(self.render_rooms_question(p, "timeline"))
                                    .children(self.render_acting(p, "timeline", cx))
                                    .children(self.render_failed_invites(p, account, room))
                                    .children(self.render_report(p, &room_name))
                                    .children(self.render_invite(p, &room_name))
                                    .children(self.render_poll_dialog(p))
                                    .children(self.render_message_text(p))
                                    .children(self.render_who_reacted(p, account, room))
                                    .children(self.render_review(p, model, cx))
                                    .children(self.render_paste_ask("timeline", panel)),
                            )
                            .child(self.render_typing(p, account, room))
                            .children(self.render_emoji_picker(p))
                            .children(if self.reads_only(panel) {
                                Some(self.render_read_only("timeline", p, account))
                            } else {
                                self.composers
                                    .get(&p)
                                    .map(|state| self.render_composer(p, account, room, state, cx))
                            }),
                    )
                    .children(sidebar),
            )
            .child(self.render_drop_hint(dropped))
            .into_any_element()
    }

    /// What lies over a timeline while a file is dragged across it.
    fn render_drop_hint(&self, group: SharedString) -> Div {
        let t = &self.tokens;
        div()
            .absolute()
            .inset_0()
            .invisible()
            .group_drag_over::<ExternalPaths>(group, gpui::Styled::visible)
            .flex()
            .items_center()
            .justify_center()
            .border_2()
            .border_color(t.accent)
            .bg(t.surface.opacity(0.85))
            .text_size(scaled(14.))
            .child("Drop a file to attach it")
    }

    /// The room as the account's lists hold it.
    pub(super) fn timeline_entry(model: &AccountModel, room: RoomKey) -> Option<&RoomEntry> {
        model
            .rooms
            .iter()
            .chain(model.tab_rooms.iter())
            .find(|e| e.room == room)
    }

    /// A timeline panel's header: the room's avatar, its name and its
    /// topic, whether it is encrypted, and the panel's buttons. The account
    /// it is seen through is its colour down the left edge (D38); its name
    /// is in the label and its user ID in the tooltip and the composer.
    ///
    /// Where the panel has no tab, the header stands in for it: the name is
    /// slanted while the panel is a preview, a double click or the button
    /// keeps it (D99), and dragging it moves the panel (D100).
    fn render_timeline_header(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        model: &AccountModel,
        room_name: &str,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let alone = self.alone(panel);
        let preview = self.layout.is_preview(panel);
        let entry = Self::timeline_entry(model, room);
        let topic = entry.and_then(|e| e.topic.as_deref()).map(|topic| {
            // One line: a topic's own line breaks would grow the header.
            topic.split_whitespace().collect::<Vec<_>>().join(" ")
        });
        let face = entry.map_or_default(|e| e.face);
        let tooltip = match entry {
            Some(entry) => format!(
                "{room_name} \u{b7} {} \u{b7} as {}",
                entry.address,
                model.drawn_name()
            ),
            None => format!("{room_name} \u{b7} as {}", model.drawn_name()),
        };
        // The room's address and the account's user ID, in the monospace
        // face (D123).
        let header_ids: Vec<&str> = entry
            .map(|e| e.address.as_str())
            .into_iter()
            .chain(model.drawn_id())
            .collect();
        let state = accounts::state_name(model.state);
        let syncing = model.state == AccountState::Syncing;
        let button = |name: &str, which, label, on, action| {
            self.icon_button(
                format!("kyubi.panel.timeline.{p}.{name}"),
                which,
                label,
                on,
                Some(p),
                action,
            )
        };
        let shown = self.members_shown(p);
        // Of a room the account is not in, its members and threads are not
        // to be had, and the invitation says nothing of its encryption.
        let joined = !self.not_joined_yet(account, room);
        let dock = self
            .layout
            .group_of(panel)
            .and_then(|group| self.dock_of(group));
        let keep = actions::panel::KeepOpen { panel: Some(p) };
        // The buttons are no part of it: a press that slips a little on one
        // is still a click.
        let grip = div()
            .id(SharedString::from(format!("timeline-grip-{p}")))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(9.));
        let grip = if alone {
            let keep = keep.clone();
            self.draggable(grip, What::Panel(p), room_name.to_owned())
                .on_click(move |event, window, cx| {
                    if event.click_count() > 1 {
                        window.dispatch_action(Box::new(keep.clone()), cx);
                    }
                })
        } else {
            grip
        };
        let keep = (alone && preview)
            .then(|| button("keep", Icon::Pin, "Keep open", false, Box::new(keep)));
        let heading = div()
            .id(SharedString::from(format!("timeline-header-{p}")))
            .role(Role::Heading)
            .aria_label(format!(
                "{room_name}, as {}{}{}",
                model.label,
                self.crypto_marks_label(account),
                if preview { ", preview" } else { "" }
            ))
            .tooltip(id_tip(tooltip, &header_ids))
            .flex_shrink(1.)
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(9.))
            .child(
                self.room_avatar(account, room, face, room_name, 24., Element::TitleBarAvatar)
                    .debug_selector(|| format!("timeline-header-{p}-avatar")),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(scaled(14.))
                    .when(preview, gpui::Styled::italic)
                    .when_some(
                        entry.and(self.identity(Element::TitleBarName, face.seed)),
                        gpui::Styled::text_color,
                    )
                    .child(crate::emoji::text(room_name.to_owned())),
            )
            .children(self.crypto_marks(account, format!("timeline-header-{p}-crypto")));
        // One line high: a topic with no room for a few words wraps out of
        // sight instead of showing as dots.
        let topic = div()
            .flex_1()
            .min_w_0()
            .h(scaled(18.))
            .flex()
            .flex_row()
            .flex_wrap()
            .overflow_hidden()
            .text_size(scaled(12.))
            .line_height(scaled(18.))
            .text_color(t.text_muted)
            .child(div().h_full().w(px(1.)))
            .children(topic.map(|topic| {
                div()
                    .flex_1()
                    .min_w(scaled(90.))
                    .truncate()
                    .child(crate::emoji::text(topic))
            }));
        div()
            .relative()
            .flex_none()
            .h(scaled(HEADER))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(9.))
            .pl(scaled(12.))
            .pr(scaled(8.))
            .border_b_1()
            .border_color(t.divider)
            .child(
                // The room's colour where its switch is on (D116), and
                // neutral otherwise (D140).
                account_edge(
                    entry
                        .and(self.identity(Element::TitleBarAccent, face.seed))
                        .unwrap_or(t.text_muted),
                    4.,
                )
                .debug_selector(|| format!("timeline-header-{p}-accent")),
            )
            .child(
                grip.menu_of(Subject::Panel { panel: p })
                    .child(heading)
                    .child(topic),
            )
            .child(
                // Always in the accessibility tree, drawn only when there
                // is something to say.
                div()
                    .id(SharedString::from(format!("sync-{p}")))
                    .role(Role::Status)
                    .aria_label(format!("{}: {state}", model.label))
                    .accessibility_id(format!("kyubi.panel.timeline.{p}.sync"))
                    .flex_none()
                    .text_size(scaled(11.5))
                    .text_color(t.warning)
                    .when(!syncing, |d| d.child(state)),
            )
            .children(
                entry
                    .filter(|_| joined)
                    .map(|e| self.encryption_badge(p, e.encrypted)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .gap(scaled(3.))
                    .children(keep)
                    .children(joined.then(|| self.threads_button(p, account)).flatten())
                    .children(joined.then(|| {
                        button(
                            "search",
                            Icon::Search,
                            "Search messages",
                            false,
                            Box::new(super::search::actions::InRoom),
                        )
                    }))
                    .child(button(
                        "info",
                        Icon::Info,
                        "Room info",
                        false,
                        Box::new(super::room_info::actions::Open),
                    ))
                    .children(joined.then(|| {
                        button(
                            "members",
                            Icon::Members,
                            "Members",
                            shown,
                            Box::new(super::members::actions::ToggleMembers),
                        )
                        .aria_toggled(shown.into())
                    }))
                    .children(dock.map(|dock| self.hide_dock_button(dock, p)))
                    // A dock is not split or closed as a group is (D160).
                    .when(dock.is_none(), |d| {
                        d.child(button(
                            "split_right",
                            Icon::SplitRight,
                            "Split right",
                            false,
                            Box::new(actions::SplitRight),
                        ))
                        .child(button(
                            "split_down",
                            Icon::SplitDown,
                            "Split down",
                            false,
                            Box::new(actions::SplitDown),
                        ))
                    })
                    // With a tab bar, the tab has it.
                    .when(alone && dock.is_none(), |d| {
                        d.child(button(
                            "close",
                            Icon::Close,
                            "Close",
                            false,
                            Box::new(actions::panel::Close { panel: p }),
                        ))
                    }),
            )
            .into_any_element()
    }

    /// Whether `panel` is its group's only one, so that no tab is drawn.
    fn alone(&self, panel: PanelId) -> bool {
        let group = self.layout.group_of(panel);
        matches!(
            group.and_then(|g| self.layout.node(g)),
            Some(NodeView::TabGroup { panels, .. }) if panels.len() == 1
        )
    }

    /// The button that opens the room's thread list, where the threads
    /// module is active for the account.
    fn threads_button(&self, p: u64, account: usize) -> Option<Stateful<Div>> {
        (self.features.account_active(account, THREADS) == Some(true)).then(|| {
            let t = &self.tokens;
            div()
                .id(SharedString::from(format!("timeline-threads-{p}")))
                .role(Role::Button)
                .aria_label("Threads")
                .tooltip(self.key_tip_for(Words::say("Threads"), Some(p), |cx| {
                    cx.build_action(OPEN_THREADS, None).into_iter().collect()
                }))
                .pressable(
                    format!("kyubi.panel.timeline.{p}.threads"),
                    move |_, window, cx| {
                        window.dispatch_action(Box::new(actions::ActivatePanel { panel: p }), cx);
                        if let Ok(open) = cx.build_action(OPEN_THREADS, None) {
                            window.dispatch_action(open, cx);
                        }
                    },
                )
                .cursor_pointer()
                .flex_none()
                .size(scaled(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(RADIUS_CONTROL)
                .hover(|d| d.bg(t.hover))
                .child(icon(Icon::Thread, 15.).text_color(t.text_muted))
        })
    }

    /// What an empty composer says: whether the message will be encrypted,
    /// as which user it goes out, and to where: in a direct room the other
    /// people's user IDs (D104), elsewhere the room's main alias or else its
    /// room ID. Display names may be shared, and these are not. Text to
    /// draw only (D92): the input's label names both without it.
    #[cfg(test)]
    pub(super) fn composer_hint(model: &AccountModel, room: RoomKey) -> String {
        Self::composer_hint_parts(model, room).text
    }

    /// The composer's hint, with where its user ID and its room stand in
    /// it, for their identity colours (D116).
    pub(super) fn composer_hint_parts(model: &AccountModel, room: RoomKey) -> HintParts {
        let entry = Self::timeline_entry(model, room);
        let how = entry.map_or("", |entry| {
            if entry.encrypted {
                "encrypted "
            } else {
                "unencrypted "
            }
        });
        let to = entry.map(|entry| {
            if entry.direct && !entry.direct_with.is_empty() {
                people(&entry.direct_with)
            } else {
                let address = entry.address.clone();
                let whole = std::iter::once(0..address.len()).collect();
                (address, whole)
            }
        });
        let mut text = format!("Send {how}as ");
        let from = text.len();
        text.push_str(model.drawn_name());
        let user = from..text.len();
        let mut ids = Vec::new();
        if model.drawn_id().is_some() {
            ids.push(user.clone());
        }
        let room = to.map(|(to, within)| {
            text.push_str(" to ");
            let from = text.len();
            text.push_str(&to);
            ids.extend(within.into_iter().map(|r| r.start + from..r.end + from));
            from..text.len()
        });
        HintParts {
            text,
            user,
            room,
            ids,
        }
    }

    /// A composer's input, with its hint drawn over it while it is empty:
    /// smaller and fainter than any other text, so it is never taken for a
    /// draft, and on a second line in a narrow panel, where the input's own
    /// placeholder would cut off the room; it wraps between words only,
    /// never inside an identifier (D130). The hint has no role, so it is
    /// not in the accessibility tree. `id` is the input's
    /// `accessibility_id`, which hint mode names its target by (D122), and
    /// the tests name the hint's identifiers after (`{id}-hint-id-{n}`).
    pub(super) fn hinted_input(
        &self,
        model: &AccountModel,
        (account, room, id): (usize, RoomKey, String),
        state: &gpui::Entity<TextareaState>,
        cx: &App,
    ) -> Div {
        let empty = state.read(cx).value().is_empty();
        let focus = state.read(cx).focus_handle(cx);
        let hint = format!("{id}-hint");
        div()
            .relative()
            .child(self.mention_pills(Textarea::new(state), account, room, state, cx))
            .child(a11y::field_target(id, focus))
            .when(empty, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .text_size(scaled(12.))
                        .line_height(scaled(14.))
                        .text_color(self.tokens.faint(self.tokens.text_muted, HINT))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .max_h(scaled(28.))
                                .overflow_hidden()
                                .child(self.composer_hint_text(model, room, &hint)),
                        ),
                )
            })
    }

    /// The composer's hint as drawn: the user ID and the room in their
    /// identity colours, as faint as the rest, where their switches are on
    /// (D116; both off by default, so the hint keeps its dim grey),
    /// wrapped between words only (D130). `name` names its parts for the
    /// tests.
    fn composer_hint_text(&self, model: &AccountModel, room: RoomKey, name: &str) -> Div {
        let parts = Self::composer_hint_parts(model, room);
        let user = model
            .drawn_id()
            .map(kyubi_matrix::account::avatars::seed)
            .and_then(|seed| self.identity(Element::ComposerUserId, seed));
        let to = Self::timeline_entry(model, room)
            .and_then(|entry| self.identity(Element::ComposerRoomAlias, entry.face.seed));
        // D124: the identifiers are drawn as the core escapes them, and the
        // colours move with the text they cover.
        let drawn = id_draw::draw_ids(&parts.text, &parts.ids);
        let colours = [(Some(parts.user), user), (parts.room, to)]
            .into_iter()
            .filter_map(|(range, colour)| {
                let style = HighlightStyle {
                    color: Some(self.tokens.faint(colour?, HINT)),
                    ..HighlightStyle::default()
                };
                Some((drawn.moved_range(&range?), style))
            })
            .collect::<Vec<_>>();
        id_draw::wrapped(&drawn, &colours, name)
    }

    /// Whether the room is encrypted, in words and a lock. A room whose
    /// state is not known counts as not (`RoomEntry::encrypted`).
    fn encryption_badge(&self, p: u64, encrypted: bool) -> AnyElement {
        let t = &self.tokens;
        let (text, colour, which) = if encrypted {
            ("Encrypted", t.success, Icon::Lock)
        } else {
            ("Not encrypted", t.warning, Icon::Unlock)
        };
        div()
            .id(SharedString::from(format!("encrypted-{p}")))
            .role(Role::Status)
            .aria_label(text)
            .accessibility_id(format!("kyubi.panel.timeline.{p}.encryption"))
            .flex_none()
            .h(scaled(21.))
            .px(scaled(7.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(5.))
            .rounded(RADIUS_CONTROL)
            .border_1()
            .border_color(t.faint(colour, 0.45))
            .bg(colour.opacity(0.1))
            .text_size(scaled(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(colour)
            .child(icon(which, 11.).text_color(colour))
            .child(text)
            .into_any_element()
    }

    /// The questions a timeline panel asks before acting on a pooled row
    /// before a deletion, and before a send (`composer.confirm_send`).
    fn render_confirms(&self, p: u64, model: &AccountModel) -> Vec<AnyElement> {
        let failed = self.render_held(p).into_iter();
        let mut asked: Vec<AnyElement> = failed.chain(self.render_deletion(p)).collect();
        let Some(ui) = self.timeline_ui.get(&p) else {
            return asked;
        };
        if let Some(pending) = &ui.confirm {
            let text = Text::new(|reader| {
                let (_, by) = self.decrypter(reader, pending.by);
                row_actions::confirm_text(&pending.act, model.name(reader), &by)
            });
            let (_, by) = self.decrypter(Reader::Eye, pending.by);
            asked.push(self.dialog(
                format!("confirm-{p}"),
                format!("kyubi.panel.timeline.{p}.confirm"),
                text,
                vec![
                    format!("enter: continue as {}", model.drawn_name()),
                    format!("o: open as {by}"),
                    "escape: cancel".to_owned(),
                ],
                model.drawn_id().as_slice(),
            ));
        }
        // It names the account the send goes out as.
        if ui.send_confirm.is_some() {
            asked.push(self.dialog(
                format!("send-confirm-{p}"),
                format!("kyubi.panel.timeline.{p}.send_confirm"),
                Text::new(|reader| send_as::confirm_text(model.name(reader))),
                vec![
                    format!("enter: send as {}", model.drawn_name()),
                    "escape: cancel".to_owned(),
                ],
                model.drawn_id().as_slice(),
            ));
        }
        asked
    }

    /// A question in a panel: an `AlertDialog` labelled with it, and the
    /// keys that answer it. `ids` are the identifiers its drawn text names,
    /// drawn in the monospace face (D123).
    pub(super) fn dialog(
        &self,
        id: String,
        accessibility_id: String,
        text: impl Into<Text>,
        answers: Vec<String>,
        ids: &[&str],
    ) -> AnyElement {
        let t = &self.tokens;
        let text = text.into();
        let name = format!("{id}-text");
        div()
            .id(SharedString::from(id))
            .role(Role::AlertDialog)
            .aria_label(text.label)
            .accessibility_id(accessibility_id)
            .my(scaled(5.))
            .px(scaled(11.))
            .py(scaled(8.))
            .rounded(RADIUS_CONTROL)
            .border_1()
            .border_color(t.border)
            .bg(t.overlay)
            .flex()
            .flex_col()
            .gap(scaled(5.))
            .child(id_wrap(&text.drawn, ids, &name))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(12.))
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .children(
                        answers.into_iter().enumerate().map(|(n, answer)| {
                            id_wrap(&answer, ids, &format!("{name}-answer-{n}"))
                        }),
                    ),
            )
            .into_any_element()
    }

    /// A timeline panel's composer. Its account's colour stands at its left
    /// edge with the account's avatar, so the account it sends as is never
    /// in doubt (D38; accounts-and-crypto.md, Never sending from the wrong
    /// account). While it is empty its hint says as whom and to where it
    /// sends; a draft stands alone, with no user ID before it (D104). The
    /// input itself carries the composer's label and ID
    /// (`reconcile_composers`).
    fn render_composer(
        &self,
        p: u64,
        account: usize,
        room: RoomKey,
        state: &gpui::Entity<TextareaState>,
        cx: &App,
    ) -> AnyElement {
        let t = &self.tokens;
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        let reply = self
            .timeline_ui
            .get(&p)
            .and_then(|u| u.reply_to)
            .map(|(row, _, _)| {
                let replied = model
                    .timelines
                    .get(&room)
                    .and_then(|rows| rows.iter().find(|r| r.key == row));
                // The label names a sender without a display name without
                // their user ID, which only the drawn text carries (D92), in
                // the monospace face (D123).
                let said = replied.map_or("", accounts::sender_label);
                let (drawn, by_id) = replied.map_or((String::new(), false), |r| {
                    (r.sender_name.clone(), r.named_by_id())
                });
                let text = format!("Replying to {drawn}");
                // A user ID is drawn as the core escapes it (D124).
                let styled = id_draw::styled(
                    if by_id {
                        id_draw::draw_ids(
                            &text,
                            std::slice::from_ref(&(text.len() - drawn.len()..text.len())),
                        )
                    } else {
                        id_draw::draw_ids(&text, &[])
                    },
                    &[],
                );
                div()
                    .id(SharedString::from(format!("reply-{p}")))
                    .role(Role::Status)
                    .aria_label(format!("{text}{said}"))
                    .accessibility_id(format!("kyubi.panel.timeline.{p}.reply"))
                    .pl(scaled(8.))
                    .border_l_2()
                    .border_color(t.link)
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(styled)
            })
            .or_else(|| self.render_waiting_reply(p));
        // A composer's button is named by its key in the composer, or else in
        // the panel around it.
        let places: Vec<FocusHandle> = self
            .composers
            .get(&p)
            .map(|composer| composer.read(cx).focus_handle(cx))
            .into_iter()
            .chain(self.focus_handles.get(&p).cloned())
            .collect();
        let button = |name: &str, which, label, then: Vec<Box<dyn Action>>| {
            let named = then.last().map(|action| action.boxed_clone());
            let tip = self.key_tip_in(Words::say(label), places.clone(), move |_| {
                named.iter().map(|action| action.boxed_clone()).collect()
            });
            div()
                .id(SharedString::from(format!("composer-{name}-{p}")))
                .role(Role::Button)
                .aria_label(label)
                .tooltip(tip)
                .pressable(
                    format!("kyubi.panel.timeline.{p}.{name}"),
                    click_all(p, then),
                )
                .cursor_pointer()
                .flex_none()
                .size(scaled(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(RADIUS_CONTROL)
                .hover(|d| d.bg(t.hover))
                .child(icon(which, 15.).text_color(t.text_muted))
        };
        // In a panel too narrow for the text and every button, this button
        // goes, the ones with the greater `first` before the others: it
        // wraps to a second line, which is not drawn (B359). Its action and
        // the composer's menu stay.
        let gives_way = |button: Stateful<Div>, first: f32| {
            div()
                .flex_shrink(first)
                .w(scaled(26.))
                .min_w_0()
                .h(scaled(26.))
                .flex()
                .flex_row()
                .flex_wrap()
                .overflow_hidden()
                .child(div().flex_none().w(px(0.5)).h_full())
                // Its margins let the holder lose a pixel or two, its share
                // while another button gives way, before it wraps.
                .child(button.ml(px(-0.5)).mr(px(-2.)))
        };
        div()
            .id(SharedString::from(format!("composer-{p}")))
            .role(Role::Group)
            .menu_of(Subject::Composer { panel: p })
            .aria_label(format!("Composer, sending as {}", model.label))
            .key_context(self.composer_context(p, state, cx))
            .flex_none()
            .px(scaled(14.))
            .pt(scaled(6.))
            .pb(scaled(10.))
            .child(
                div()
                    .relative()
                    .min_h(scaled(40.))
                    .pl(scaled(13.))
                    .pr(scaled(7.))
                    .py(scaled(6.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(scaled(6.))
                    .rounded(RADIUS_CONTROL)
                    .border_1()
                    .border_color(t.divider)
                    .bg(t.surface_raised)
                    .child(
                        account_edge(self.account_colour(Element::ComposerAccent, account), 3.5)
                            .debug_selector(|| format!("composer-{p}-accent")),
                    )
                    .children(reply)
                    .children(self.render_edit_bar(p))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(9.))
                            .child(
                                self.account_avatar(account, 18., Element::ComposerAvatar)
                                    .debug_selector(|| format!("composer-{p}-avatar")),
                            )
                            .children(self.crypto_marks(account, format!("composer-{p}-crypto")))
                            .child(
                                self.hinted_input(
                                    model,
                                    (account, room, format!("kyubi.panel.timeline.{p}.composer")),
                                    state,
                                    cx,
                                )
                                .children(self.render_completion(p, "timeline", cx))
                                .debug_selector(|| format!("composer-input-{p}"))
                                .flex_grow(1.)
                                .flex_shrink(1.)
                                .flex_basis(scaled(COMPOSER_TEXT))
                                .min_w_0()
                                .text_size(scaled(13.5)),
                            )
                            .child(gives_way(
                                button(
                                    "emoji",
                                    Icon::React,
                                    "Insert an emoji",
                                    vec![Box::new(composer::PickEmoji)],
                                ),
                                10_000.,
                            ))
                            .child(gives_way(
                                button(
                                    "attach",
                                    Icon::Attach,
                                    "Attach a file",
                                    vec![Box::new(composer::Attach::default())],
                                ),
                                100.,
                            ))
                            .child(button(
                                "send",
                                Icon::Send,
                                "Send",
                                vec![
                                    Box::new(accounts::FocusComposer),
                                    Box::new(composer::Send::default()),
                                ],
                            )),
                    ),
            )
            .into_any_element()
    }

    /// What the composer of panel `p` says while its draft answers a message
    /// that is not loaded (D412).
    fn render_waiting_reply(&self, p: u64) -> Option<Stateful<Div>> {
        let panel = self.layout.panels().into_iter().find(|id| id.raw() == p)?;
        if !self.drafts.reply_waits(self.messages_at(panel)?) {
            return None;
        }
        let t = &self.tokens;
        let text = "Replying to a message that is not loaded yet";
        Some(
            div()
                .id(SharedString::from(format!("reply-{p}")))
                .role(Role::Status)
                .aria_label(text)
                .accessibility_id(format!("kyubi.panel.timeline.{p}.reply"))
                .debug_selector(|| format!("composer-{p}-reply-waits"))
                .pl(scaled(8.))
                .border_l_2()
                .border_color(t.link)
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(text),
        )
    }

    /// The place among the rows the panel draws of each row of
    /// (`account`, `room`), from 0, and how many it draws: the rows the
    /// core's selection rests on (KS-35), a module's and the fallback's
    /// included (D55).
    pub(super) fn drawn_positions(
        &self,
        account: usize,
        room: RoomKey,
        modules: &Modules,
        setting: UnsupportedEvents,
    ) -> (Vec<Option<usize>>, usize) {
        let dispatched = row_actions::Dispatched::Chosen {
            modules,
            resolutions: self.features.resolutions(account, Some(room)),
            setting,
        };
        let mut drawn = 0;
        let places = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
            .map_or_else(Vec::new, |rows| {
                rows.iter()
                    .map(|r| {
                        row_actions::is_listed(r, dispatched).then(|| {
                            drawn += 1;
                            drawn - 1
                        })
                    })
                    .collect()
            });
        (places, drawn)
    }

    /// The row at place `ix` of a timeline panel's list: the mirror's row
    /// there as the panel draws it, or nothing for a row it does not draw.
    fn render_timeline_row(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        ix: usize,
        drawn_rows: &DrawnRows<'_>,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let empty = || div().into_any_element();
        let Some(rows) = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
        else {
            return empty();
        };
        let Some(r) = rows.get(ix) else {
            return empty();
        };
        if let RowContent::Virtual(divider) = r.content {
            return self.render_divider_row(divider);
        }
        let (places, loaded) = drawn_rows.positions;
        let Some(at) = places.get(ix).copied().flatten() else {
            return empty();
        };
        let p = panel.raw();
        let selected = self.timeline_ui.get(&p).and_then(|u| u.selected) == Some(r.key);
        let shown = self.selection_shown(p);
        let (mut label, body) = if r.content.is_dispatched() {
            let setting = drawn_rows.setting;
            let resolutions = self.features.resolutions(account, Some(room));
            let Some(choice) = drawn_rows.modules.choose(r, resolutions, setting) else {
                return empty();
            };
            // A formatted `m.text` the fallback may draw is parsed off the
            // UI thread, as a message's body is.
            self.parse_fallback((account, room), r, cx);
            let revealed = self.spoilers_revealed(p, r.key);
            let formatted = |html: &Arc<str>| self.fallback_formatted(html, revealed);
            let Some(drawn) =
                module_rows::prepare(r, choice, setting, (&self.tokens, &formatted), p)
            else {
                return empty();
            };
            (drawn.label, drawn.body)
        } else {
            // What the row shows, and the shared-key badge or the trust
            // notice the key pool adds (D46).
            let (text, muted) = match (&r.content, r.pool) {
                // A spoiler's text stays out until the panel reveals it.
                (RowContent::Message { body }, _) => {
                    (Text::from(self.shown_body(p, r, body)), false)
                }
                (RowContent::Undecryptable, Some(RowPool::Hidden { by })) => (
                    Text::new(|reader| row_actions::hidden_text(&self.decrypter(reader, by).1)),
                    true,
                ),
                (RowContent::Undecryptable, _) => {
                    (Text::from(row_actions::undecryptable_text(r)), true)
                }
                _ => return empty(),
            };
            let muted = muted || matches!(r.send_state, SendState::Sending | SendState::Failed(_));
            // "sender, time, text", then the badge and the send state.
            let mut label = labels::row_head(accounts::sender_label(r), r.time, &text.label);
            if let Some(badge) = self.pool_badge(Reader::Tree, r) {
                label.push_str(", ");
                label.push_str(&badge);
            }
            let body = div()
                .when(muted, |d| d.text_color(self.tokens.text_muted))
                .child(self.render_body((p, ix), (account, room), r, text.drawn, cx))
                .into_any_element();
            (label, body)
        };
        if let Some(thread) = &r.thread {
            label.push_str(", ");
            label.push_str(&thread_rows::label_part(thread));
        }
        if r.pinned {
            label.push_str(", pinned");
        }
        match r.send_state {
            SendState::Sending => label.push_str(", sending"),
            SendState::Failed(failure) => {
                label.push_str(", not sent: ");
                label.push_str(failure.text());
            }
            _ => {}
        }
        if let Some((text, _)) = super::unsent::change_note(r) {
            label.push_str(", ");
            label.push_str(&text);
        }
        let frame = RowFrame {
            view: "timeline",
            id: format!("row-{p}"),
            role: Role::Article,
            panel: p,
            place: (account, room),
            row: r,
            at: Some((at, *loaded)),
            selected,
            shown,
            label,
            readers: Some(row_readers::at_row(rows, places, ix)),
            select: Box::new(accounts::SelectRow { row: r.key.0 }),
        };
        let mut below = vec![body];
        below.extend(self.render_row_thread(p, r));
        below.extend(self.render_reactions(p, r));
        self.row_frame(frame, below)
            .on_hover(Self::pointed_at(p, r.key, PointedAt::Row, cx))
            .map(|d| {
                let pointed = self.timeline_ui.get(&p).and_then(|u| u.pointed.message());
                // The keys act on the selected message, so its buttons name
                // them; those of the one pointed at are icons alone.
                let named = selected && shown;
                if named || pointed == Some(r.key) {
                    d.child(self.render_row_buttons(p, account, r, named, cx))
                } else {
                    d
                }
            })
            .into_any_element()
    }

    /// The hover handler of a message's row or of its buttons, which shows
    /// the buttons of the message the pointer is at (D206).
    fn pointed_at(
        p: u64,
        key: RowKey,
        at: PointedAt,
        cx: &Context<'_, Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        cx.listener(move |this, over: &bool, _, cx| {
            if let Some(ui) = this.timeline_ui.get_mut(&p)
                && ui.pointed.moved(at, key, *over)
            {
                cx.notify();
            }
        })
    }

    /// The shared-key badge of a row shown from another account's keys
    /// (D46).
    fn pool_badge(&self, reader: Reader, r: &TimelineRow) -> Option<String> {
        match r.pool {
            Some(RowPool::Shown { by, .. }) => {
                Some(row_actions::badge_text(&self.decrypter(reader, by).1))
            }
            _ => None,
        }
    }

    /// A row's sender line (D123, D125): the display name in the sender's
    /// colour, then the user ID in the monospace face, muted and smaller, as
    /// the member list draws it, one gap after the name whatever the name's
    /// length. The line takes the row's free space up to the time, and the
    /// ID may use all of it. Only when the row is too narrow does anything
    /// give way: the name first, down to 40 pixels or its own width if that
    /// is less, then the ID's localpart, which ends in an ellipsis while its
    /// server part stays whole. A sender without a display name has the user
    /// ID alone, in their colour. Each text is moved down onto the head's
    /// one baseline.
    ///
    /// The order is exact, not weighted: the ID never shrinks and is at most
    /// the line's content box, which the line's left padding makes the line
    /// less the name's least width and the gap; the name takes that padding
    /// back with a negative margin, so it gives way alone until it is at its
    /// least, and then the ID is held to what is left (EX-1). The least
    /// width is the name's shaped width where that is under 40 pixels, so a
    /// short name is never padded out to 40 (bug B86); the line is built
    /// once layout knows that width.
    fn sender_line(&self, p: u64, r: &TimelineRow) -> AnyElement {
        let t = &self.tokens;
        let key = r.key.0;
        let colour = self
            .identity(Element::TimelineNames, r.face.seed)
            .unwrap_or(t.text);
        let muted = t.text_muted;
        let baseline = self.head_baseline.below_top();
        let sender = r.sender;
        let parts: Vec<(HeadText, Option<&'static str>, SenderText)> = sender_parts(r)
            .into_iter()
            .map(|part| {
                let text = match part {
                    SenderPart::Name(name) => SenderText::Name(name.to_owned()),
                    SenderPart::Id { id, alone } => SenderText::Id {
                        id: id.to_owned(),
                        alone,
                    },
                };
                (part.head_text(), part.family(), text)
            })
            .collect();
        let name = parts.iter().find_map(|(_, _, text)| match text {
            SenderText::Name(name) => Some(name.clone()),
            SenderText::Id { .. } => None,
        });
        // `least`: the name's least width in design pixels, for a line with
        // a name.
        let line = move |least: Option<f32>| -> AnyElement {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_row()
                .items_start()
                .gap(scaled(SENDER_GAP))
                .when_some(least, |d, least| d.pl(scaled(least + SENDER_GAP)))
                .debug_selector(|| format!("row-{p}-{key}-sender"))
                .children(parts.into_iter().map(|(text, family, part)| {
                    let (_, weight, size) = text.face();
                    let on_line = |d: Div| {
                        d.text_size(scaled(size))
                            .font_weight(weight)
                            .when_some(family, gpui::Styled::font_family)
                    };
                    match part {
                        SenderText::Name(name) => {
                            let least = least.unwrap_or(NAME_LEAST);
                            on_line(
                                div()
                                    .min_w(scaled(least))
                                    .ml(scaled(-(least + SENDER_GAP)))
                                    .truncate()
                                    .text_color(colour)
                                    .child(head_line::on_baseline(
                                        crate::emoji::text(name),
                                        baseline,
                                        move || format!("row-{p}-{key}-name"),
                                    ))
                                    .debug_selector(|| format!("row-{p}-{key}-name")),
                            )
                            .id(SharedString::from(format!("row-{p}-{key}-open-name")))
                            .map(|d| opens_person(d, p, sender))
                            .into_any_element()
                        }
                        SenderText::Id { id, alone } => {
                            // D124: each half is drawn as the core escapes
                            // it; cut between characters, the halves draw as
                            // the whole ID does (IE-3).
                            let (local, server) = id_halves(&id);
                            let (local, server) =
                                (id_draw::draw_id(local), id_draw::draw_id(server));
                            let escaped = local.escaped() || server.escaped();
                            let drawn = on_line(
                                div()
                                    .flex_shrink_0()
                                    .max_w(relative(1.))
                                    .min_w_0()
                                    .flex()
                                    .flex_row()
                                    .text_color(if alone { colour } else { muted })
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .child(head_line::on_baseline(
                                                id_draw::styled(local, &[]),
                                                baseline,
                                                move || format!("row-{p}-{key}-user-id-local"),
                                            ))
                                            .debug_selector(|| {
                                                format!("row-{p}-{key}-user-id-local")
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .whitespace_nowrap()
                                            .child(head_line::on_baseline(
                                                id_draw::styled(server, &[]),
                                                baseline,
                                                move || format!("row-{p}-{key}-user-id-server"),
                                            ))
                                            .debug_selector(|| {
                                                format!("row-{p}-{key}-user-id-server")
                                            }),
                                    )
                                    .debug_selector(|| format!("row-{p}-{key}-user-id")),
                            );
                            let drawn = drawn
                                .id(SharedString::from(format!("row-{p}-{key}-user-id")))
                                .map(|d| opens_person(d, p, sender));
                            if escaped {
                                // The tooltip names what is escaped (D124).
                                drawn
                                    .tooltip(id_tip(id.clone(), &[id.as_str()]))
                                    .into_any_element()
                            } else {
                                drawn.into_any_element()
                            }
                        }
                    }
                }))
                .into_any_element()
        };
        match name {
            Some(name) => head_line::shaped(name, HeadText::Name, move |width| {
                line(Some(width.min(NAME_LEAST)))
            })
            .into_any_element(),
            None => line(None),
        }
    }

    /// A message as every panel draws it: the sender's avatar, then their
    /// name in their colour and their user ID (D123) with the time and the
    /// row's marks, what it replies to, and `below`. A click selects the
    /// row.
    pub(super) fn row_frame(&self, frame: RowFrame<'_>, below: Vec<AnyElement>) -> Stateful<Div> {
        let t = &self.tokens;
        let RowFrame {
            view,
            id,
            role,
            panel: p,
            place: (account, room),
            row: r,
            at,
            selected,
            shown,
            label,
            readers,
            select,
        } = frame;
        let key = r.key.0;
        // D135: every panel's row label ends with the shield's words, as
        // its own node says them.
        let label = match trust_mark::of(r) {
            Some((_, words)) => format!("{label}, warning: {words}"),
            None => label,
        };
        let edited = self.edits.editing(p) == Some(r.key);
        let label = if edited {
            format!("{label}, being edited")
        } else {
            label
        };
        // Drawn as selected only while the panel's list holds the keys.
        let marked = selected && shown;
        // D125: every text of the head stands at the head's top and is
        // painted with its baseline on one device pixel row; the sender
        // line takes the free space, and the notes and the time stand at
        // the right edge (D138).
        let baseline = self.head_baseline.below_top();
        let head = div()
            .flex()
            .flex_row()
            .items_start()
            .gap_x(scaled(8.))
            .line_height(scaled(head_line::LINE))
            .debug_selector(|| format!("row-{p}-{key}-head"))
            .child(self.sender_line(p, r))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_x(scaled(MARK_GAP))
                    .debug_selector(|| format!("row-{p}-{key}-marks"))
                    // D138: the row's notes as icons, and the time last, so
                    // every row's time ends at the head's right edge.
                    .children(
                        self.row_notes(Reader::Eye, r)
                            .iter()
                            .map(|note| note.element(view, p, key, t)),
                    )
                    .children(r.time.and_then(labels::clock).map(|time| {
                        let (_, _, size) = HeadText::Time.face();
                        div()
                            .flex_none()
                            .font_family(MONO)
                            .text_size(scaled(size))
                            .text_color(t.text_muted)
                            .child(head_line::on_baseline(
                                StyledText::new(time),
                                baseline,
                                move || format!("row-{p}-{key}-time"),
                            ))
                            .debug_selector(move || format!("row-{p}-{key}-time"))
                    })),
            );
        // One edge at most: the selection's says where the keys act, so it
        // goes before a mention's. The message being edited has the edge
        // the bar above the composer has (D250).
        let edge = if marked || edited {
            Some((t.link, 2.))
        } else if r.mention {
            Some((t.accent, 2.5))
        } else {
            None
        };
        let back: Option<Hsla> = if marked {
            Some(t.selection)
        } else if r.mention {
            Some(t.mention_highlight)
        } else if r.own {
            Some(t.own_message)
        } else {
            None
        };
        div()
            .id(SharedString::from(format!("{id}-{key}")))
            .role(role)
            .aria_label(label)
            .keys_on(selected)
            .when_some(at, |d, (at, of)| {
                d.aria_position_in_set(at + 1).aria_size_of_set(of)
            })
            .selectable(format!("kyubi.panel.{view}.{p}.row.{key}"), Some(p), select)
            .when(
                view == "timeline" || view == super::threads::THREAD_VIEW,
                |d| d.menu_of(Subject::Row { panel: p, row: key }),
            )
            .relative()
            .w_full()
            .px(scaled(10.))
            .py(scaled(1.))
            .child(
                // The element with the hover style has an ID: GPUI keeps
                // hover state, and repaints when the pointer reaches or
                // leaves it, only for one that has (gpui 0.3.0,
                // `Interactivity::paint_mouse_listeners`); without it the
                // background waited for another repaint (bug B3).
                div()
                    .id(SharedString::from(format!("{id}-{key}-frame")))
                    .debug_selector(|| format!("{id}-{key}-frame"))
                    .relative()
                    .w_full()
                    .px(scaled(10.))
                    .py(scaled(6.))
                    .flex()
                    .flex_row()
                    .gap(scaled(10.))
                    .rounded(RADIUS_CONTROL)
                    .when_some(back, gpui::Styled::bg)
                    // Every row but one drawn as selected, an own or a
                    // mention row too.
                    .when(!marked, |d| d.hover(|d| d.bg(t.hover)))
                    .children(edge.map(|(colour, width)| account_edge(colour, width)))
                    .child(
                        self.person_avatar(
                            account,
                            room,
                            r.face,
                            &r.sender_name,
                            SENDER_AVATAR,
                            Some(Element::TimelineAvatars),
                        )
                        .debug_selector(|| format!("row-{p}-{key}-avatar"))
                        .id(SharedString::from(format!("row-{p}-{key}-open-avatar")))
                        .map(|d| opens_person(d, p, r.sender)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(scaled(ROW_GAP))
                            .line_height(relative(BODY_LINE))
                            .child(head)
                            .map(|content| {
                                let quote = r.reply.as_deref().map(|r| self.render_quote(r));
                                let Some(readers) = &readers else {
                                    return content.children(quote).children(below);
                                };
                                // D185: under the time, a column as wide on
                                // every row, whoever stands in it.
                                content.child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_start()
                                        .gap(scaled(8.))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(scaled(3.))
                                                .children(quote)
                                                .children(below),
                                        )
                                        .child(self.readers_column(
                                            view,
                                            (p, key),
                                            (account, room),
                                            readers,
                                        )),
                                )
                            }),
                    ),
            )
    }

    /// The message a row replies to, on one line.
    fn render_quote(&self, reply: &ReplyPreview) -> AnyElement {
        let t = &self.tokens;
        let body = reply.body.as_deref().map_or_else(
            || "A message that is not loaded".to_owned(),
            |body| body.split_whitespace().collect::<Vec<_>>().join(" "),
        );
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(7.))
            .px(scaled(8.))
            .py(scaled(2.))
            .border_l_2()
            .border_color(t.border)
            .rounded_r(scaled(3.))
            .bg(t.code_background)
            .text_size(scaled(11.8))
            .when(!reply.sender_name.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(
                            self.identity(Element::TimelineNames, reply.face.seed)
                                .unwrap_or(t.text),
                        )
                        .child(crate::emoji::text(reply.sender_name.clone())),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(t.text_muted)
                    .child(crate::emoji::text(body)),
            )
            .into_any_element()
    }

    /// The reactions under a message, the account's own outlined in the
    /// accent. A click sends or takes back that reaction on the row, as
    /// `timeline::React` with its key does.
    fn render_reactions(&self, p: u64, r: &TimelineRow) -> Option<AnyElement> {
        if r.reactions.is_empty() {
            return None;
        }
        let t = &self.tokens;
        let row = r.key.0;
        let count = r.reactions.len();
        let pill = |(i, reaction): (usize, &Reaction)| {
            let Reaction { key, count: n, .. } = reaction;
            let own = reaction.own;
            div()
                .id(SharedString::from(format!("reaction-{p}-{row}-{i}")))
                .role(Role::Button)
                .aria_label(who_reacted::label(reaction))
                .tooltip(self.reaction_tip(p, r, i, reaction))
                .aria_toggled(own.into())
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .pressable(
                    format!("kyubi.panel.timeline.{p}.row.{row}.reaction.{}", i + 1),
                    click_all(
                        p,
                        vec![
                            Box::new(accounts::SelectRow { row }),
                            Box::new(accounts::React { key: key.clone() }),
                        ],
                    ),
                )
                .cursor_pointer()
                .h(scaled(21.))
                .px(scaled(8. - REACTION_PAD))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(5. - REACTION_PAD))
                .rounded_full()
                .border_1()
                .text_size(scaled(REACTION_TEXT))
                .line_height(relative(REACTION_LINE))
                .map(|d| {
                    if own {
                        d.border_color(t.accent).bg(t.mention_highlight)
                    } else {
                        d.border_color(t.divider)
                            .bg(t.surface_raised)
                            .text_color(t.text_muted)
                            .hover(|d| d.border_color(t.border))
                    }
                })
                .child(
                    div()
                        .max_w(scaled(160.))
                        .px(scaled(REACTION_PAD))
                        .truncate()
                        .child(crate::emoji::reaction_key(key.clone())),
                )
                .child(div().font_family(MONO).child(n.to_string()))
        };
        Some(
            div()
                .id(SharedString::from(format!("reactions-{p}-{row}")))
                .role(Role::List)
                .aria_label("Reactions")
                .accessibility_id(format!("kyubi.panel.timeline.{p}.row.{row}.reactions"))
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(5.))
                .pt(scaled(2.))
                .children(r.reactions.iter().enumerate().map(pill))
                .into_any_element(),
        )
    }

    /// What can be done with a message, selected or pointed at. The buttons
    /// float over the row's head, before its notes and its time, which they
    /// neither cover nor take the pointer from (B216), so neither changes
    /// the row's height. Where they are `named` each has its key and its name; in a
    /// narrow panel, and otherwise, they are icons alone.
    fn render_row_buttons(
        &self,
        p: u64,
        account: usize,
        r: &TimelineRow,
        named: bool,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let row = r.key.0;
        let pointed = Self::pointed_at(p, r.key, PointedAt::Buttons, cx);
        let wide = self.row_buttons(p, account, r, named);
        let narrow = self.row_buttons(p, account, r, false);
        let back = t.overlay;
        let edge = t.divider;
        // As wide as the marks the head draws there, and drawn nowhere.
        let marks = row_notes::marks_apart(
            self.row_notes(Reader::Eye, r).len(),
            r.time.and_then(labels::clock),
        );
        container_query(move |size, window, _| {
            let buttons = if size.width < ROW_BUTTONS.to_pixels(window.rem_size()) {
                narrow
            } else {
                wide
            };
            div()
                .w_full()
                .flex()
                .flex_row()
                .justify_end()
                .gap(scaled(MARK_GAP))
                .child(
                    div()
                        .id(SharedString::from(format!("row-buttons-{p}-{row}")))
                        .debug_selector(|| format!("row-buttons-{p}-{row}"))
                        .occlude()
                        .on_hover(pointed)
                        .flex()
                        .flex_row()
                        .p(scaled(1.))
                        .rounded(RADIUS_CONTROL)
                        .border_1()
                        .border_color(edge)
                        .bg(back)
                        .relative()
                        .child(crate::paint::overlay_mark())
                        .children(buttons),
                )
                .child(marks)
        })
        .absolute()
        // On the line of the sender's name, clear of the message's first
        // line. Its right edge is the head's.
        .top(scaled(5.))
        .left(scaled(16.))
        .right(scaled(20.))
        .w_auto()
        .h(scaled(26.))
        .into_any_element()
    }

    /// The buttons of [`Self::render_row_buttons`], each with its key and its
    /// name where they are `named`.
    fn row_buttons(&self, p: u64, account: usize, r: &TimelineRow, named: bool) -> Vec<AnyElement> {
        let t = &self.tokens;
        let row = r.key.0;
        let threads = self.features.account_active(account, THREADS) == Some(true);
        let button = |name: &'static str, label: &'static str, which: Icon, act: RowButton| {
            div()
                .id(SharedString::from(format!("row-{name}-{p}-{row}")))
                .role(Role::Button)
                .aria_label(label)
                .tooltip(self.key_tip_for(Words::say(label), Some(p), move |cx| {
                    act.action(cx).into_iter().collect()
                }))
                .pressable(
                    format!("kyubi.panel.timeline.{p}.row.{row}.{name}"),
                    move |_, window, cx| {
                        cx.stop_propagation();
                        window.dispatch_action(Box::new(actions::ActivatePanel { panel: p }), cx);
                        window.dispatch_action(Box::new(accounts::SelectRow { row }), cx);
                        if let Some(action) = act.action(cx) {
                            window.dispatch_action(action, cx);
                        }
                    },
                )
                .cursor_pointer()
                .px(scaled(6.))
                .py(scaled(2.))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(5.))
                .rounded(scaled(3.))
                .text_size(scaled(11.5))
                .text_color(t.text_muted)
                .hover(|d| d.bg(t.hover).text_color(t.text))
                .map(|d| {
                    if named {
                        d.children(
                            self.frame_keys
                                .row_button(p, name)
                                .map(|keys| self.key_cap(&keys)),
                        )
                        .child(label)
                    } else {
                        d.child(icon(which, 13.).text_color(t.text_muted))
                    }
                })
                .into_any_element()
        };
        let mut buttons = vec![button("reply", "Reply", Icon::Reply, RowButton::Reply)];
        if threads {
            buttons.push(button(
                "open_thread",
                "Thread",
                Icon::Thread,
                RowButton::Thread,
            ));
        }
        buttons.push(button("react", "Thumbs up", Icon::React, RowButton::React));
        buttons.push(button("source", "Source", Icon::Source, RowButton::Source));
        // Any other file has the button on its card.
        if super::media::file_of(r).is_some_and(|file| file.kind == FileKind::Image) {
            buttons.push(button("save", "Save", Icon::Download, RowButton::Save));
        }
        buttons
    }

    /// A rule between rows: a day's start or the start of the room. It is
    /// no message, so the selection passes over it. Where another client
    /// left the account's read marker is not drawn: kyubi never moves the
    /// marker (D185, Q470).
    fn render_divider_row(&self, divider: Divider) -> AnyElement {
        let t = &self.tokens;
        let (text, colour, line) = match divider {
            Divider::Day(ms) => match labels::day(ms) {
                Some(day) => (day, t.text_muted, t.divider),
                None => return div().into_any_element(),
            },
            Divider::ReadMarker => return div().into_any_element(),
            Divider::Start => ("The start of this room".to_owned(), t.text_muted, t.divider),
        };
        let rule = || div().flex_1().h(px(1.)).bg(line);
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .px(scaled(14.))
            .py(scaled(7.))
            .font_family(MONO)
            .text_size(scaled(11.))
            .text_color(colour)
            .child(rule())
            .child(text)
            .child(rule())
            .into_any_element()
    }
}

/// How many people a direct room's hint names before the rest are counted.
const NAMED_PEOPLE: usize = 3;

/// The people of a direct room as its hint names them: up to
/// [`NAMED_PEOPLE`] user IDs, "a, b and c", and past that "a, b, c and 2
/// more"; with where each user ID stands in it, for the monospace face
/// (D123).
fn people(ids: &[String]) -> (String, Vec<std::ops::Range<usize>>) {
    let named = ids.len().min(NAMED_PEOPLE);
    let mut text = String::new();
    let mut at = Vec::with_capacity(named);
    for (i, id) in ids.iter().take(named).enumerate() {
        if i > 0 {
            text.push_str(if i + 1 == ids.len() { " and " } else { ", " });
        }
        let from = text.len();
        text.push_str(id);
        at.push(from..text.len());
    }
    let rest = ids.len() - named;
    if rest > 0 {
        text = format!("{text} and {rest} more");
    }
    (text, at)
}

/// A bar down the left edge of what it is put in, which is `relative`.
pub(super) fn account_edge(colour: Hsla, width: f32) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(scaled(width))
        .rounded_l(RADIUS_CONTROL)
        .bg(colour)
}

/// A button of the selected message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowButton {
    Reply,
    Thread,
    React,
    Source,
    /// On a message with an image, whose preview has no button of its own.
    Save,
}

impl RowButton {
    /// Every button, with the name in its `accessibility_id`.
    pub(super) const ALL: [(&'static str, Self); 5] = [
        ("reply", Self::Reply),
        ("open_thread", Self::Thread),
        ("react", Self::React),
        ("source", Self::Source),
        ("save", Self::Save),
    ];

    /// The action it dispatches: none for the threads module's in a build
    /// without it.
    pub(super) fn action(self, cx: &App) -> Option<Box<dyn Action>> {
        Some(match self {
            Self::Reply => Box::new(accounts::Reply),
            Self::Thread => return cx.build_action(OPEN_THREAD, None).ok(),
            Self::React => Box::new(accounts::React {
                key: "\u{1f44d}".to_owned(),
            }),
            Self::Source => Box::new(accounts::ViewSource),
            Self::Save => Box::new(super::media::actions::Save::default()),
        })
    }
}
