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

use eyeball_im::Vector;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, Animation, AnimationExt as _, AnyElement, App, Context, Div, ExternalPaths,
    FocusHandle, Focusable as _, FontWeight, HighlightStyle, Hsla, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, StyledText, Window, container_query, div, list,
    px, relative, rems,
};
use gpui_base::ElementExt as _;
use gpui_base::input::{Textarea, TextareaState, Undo};
use kyubi_core::appearance::LastInput;
use kyubi_core::changes::Place;
use kyubi_core::key_pool::RowKind;
use kyubi_core::layout::{NodeView, PanelId};
use kyubi_core::room_sidebar::SidebarList;
use kyubi_core::window_chrome::Edge;
use kyubi_matrix::account::actor::AccountState;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{
    Divider, FileKind, Reaction, RoomEntry, RoomKey, RowContent, RowKey, RowPool, SendState,
    TimelineRow, UserKey,
};

use super::badges::Badged as _;
use super::bot_commands::BotName;
use super::changes::{ChangeFrame, Stood};
use super::context_menu::HasMenu as _;
use super::context_menu::actions::{At, Subject};
use super::head_line::{self, HeadText};
use super::header_fit::{self, Buttons, Rank};
use super::id_draw;
use super::id_words::id_halves;
use super::identity::Element;
use super::key_tip::Words;
use super::pointing::Shows as _;
use super::questions::{Answer, module_action};
use super::quotes::QUOTE_APART;
use super::rich_rows::as_said;
use super::room_sidebar::{self, keeps_keys};
use super::row_actions::{Pointed, PointedAt};
use super::row_readers::{self, Group};
use super::runs::{self, Run};
use super::tick::bring_forward;
use super::topic::one_line;
use super::{
    DrawnRows, Workspace, labels, row_actions, row_notes, send_as, thread_rows, trust_mark,
    who_reacted,
};
use crate::a11y::{self, Pressable as _};
use crate::accounts::{self, AccountModel, Reader, Text, composer};
use crate::actions;
use crate::actions::panel::What;
use crate::assets::{Icon, icon};
use crate::emoji::{REACTION_LINE, REACTION_PAD, REACTION_PICTURE, REACTION_TEXT};
use crate::module_rows;
use crate::scroll::{list_scroll_bar, scrolled};
use crate::theme::{
    Corner, FOCUS, Mark, OUTLINE, PILL, RADIUS_CONTROL, RADIUS_PANEL, RADIUS_SMALL, TEXT, fonts,
    scaled,
    shape::{self, Depth as _},
    spaced, tinted,
};
use crate::workspace::message_ticks::{self, MESSAGE_MARGIN};
use kyubi_settings::theme::Token;
use row_notes::{MARK_GAP, Note};

/// How tall a message not drawn yet is taken to be, for the scroll bar.
pub(super) const ROW_ABOUT: f32 = 44.;

/// How far a row's frame stands from the right edge of its list, and from
/// the left where no margin is kept for boxes, in design pixels.
pub(super) const FRAME_APART: f32 = 10.;

/// How far what a row shows stands from its frame's left and right edges,
/// where messages don't lie on cards, in design pixels.
const FRAME_PAD: f32 = 10.;

/// How far what a row shows stands from its frame's left and right edges, in
/// design pixels: a message's and a change's alike. On a card it is what the
/// theme or the user asks for (D1223, bug B1583).
pub(super) fn frame_pad() -> f32 {
    if shape::message_cards().is_some() {
        shape::card_padding()
    } else {
        FRAME_PAD
    }
}

/// The space between a message's text and the upper or lower edge of its
/// frame, before the spacing of rows: what a card keeps free grows with its
/// setting on all sides. `end` says that no message of the same run lies
/// beyond that edge.
fn row_pad(end: bool) -> f32 {
    if shape::message_cards().is_some() {
        ROW_PAD * shape::card_padding() / FRAME_PAD
    } else if end {
        ROW_PAD
    } else {
        RUN_PAD
    }
}

/// How far the frame of a row of `view` stands from the left of its list, in
/// design pixels: a message's and a change's alike, so that their texts
/// start at one place (bug B1773).
pub(super) fn frame_from(view: &str) -> f32 {
    if view == "timeline" {
        MESSAGE_MARGIN
    } else {
        FRAME_APART
    }
}

/// The height of a panel's header.
pub(super) const HEADER: f32 = 41.;
/// The least width a sender's display name gives way to, in design pixels
/// (D125).
const NAME_LEAST: f32 = 40.;
/// The gap between a sender's display name and their user ID, in design
/// pixels.
const SENDER_GAP: f32 = 6.;
/// How strong a composer's hint is, beside other muted text.
const HINT: f32 = 0.75;
/// The line height of a row's body, as a multiple of its text size.
pub(super) const BODY_LINE: f32 = 1.48;
/// The gap between a row's head and what stands below it, in design
/// pixels.
pub(super) const ROW_GAP: f32 = 3.;
/// The gap between a row's avatar and what stands beside it, in design
/// pixels.
pub(super) const AVATAR_GAP: f32 = 10.;

/// The space above a message's head and below the last message under it.
const ROW_PAD: f32 = 6.;

/// The space above and below a line between two messages under one head
/// (D264).
const RUN_PAD: f32 = 1.5;
/// The size of a sender's avatar beside their message, in design pixels:
/// the head's line, the gap below it and one line of the body, so the
/// avatar spans the two lines every message has, its top on the head's
/// and its bottom on the first body line's.
pub(super) const SENDER_AVATAR: f32 = head_line::LINE + ROW_GAP + TEXT * BODY_LINE;
/// The width below which a selected message's buttons are icons alone.
/// The row's marks beside them included.
const ROW_BUTTONS: gpui::Rems = scaled(500.);
/// The action that shows a room's threads at its timeline's side, which the
/// threads module registers.
pub(super) const SHOW_THREADS: &str = "threads::ToggleList";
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

    /// The face the part is drawn in: `None` for the interface's. Every
    /// user ID is drawn in the code font, whose letters are hard to mistake
    /// for each other in Kyubi's own and most others (D123, D1009).
    pub(super) fn family(self) -> Option<SharedString> {
        match self {
            Self::Name(_) => None,
            Self::Id { .. } => Some(fonts::code()),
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
    /// Whether it has its sender's head, and whether the row below goes on
    /// under it (D264).
    pub(super) run: Run,
    /// The absolute action that selects the row.
    pub(super) select: Box<dyn Action>,
}

/// The time a message's row draws: its minute, since the rule above it names
/// the day, and the date before it where that rule names another (D701).
fn short_time(r: &TimelineRow, run: Run) -> Option<String> {
    r.time.and_then(if run.dated {
        labels::moment
    } else {
        labels::clock
    })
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

/// The least width of a composer's field, in design pixels: a few words.
const LEAST_FIELD: f32 = 120.;

/// Which panel a composer stands in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ComposerPlace {
    /// A room's timeline.
    Timeline,
    /// A thread panel, whose composer replies in the thread. It has no
    /// button that attaches a file: files go to the room's timeline alone.
    Thread,
}

impl ComposerPlace {
    /// The view's name in accessibility IDs.
    fn view(self) -> &'static str {
        match self {
            Self::Timeline => "timeline",
            Self::Thread => super::threads::THREAD_VIEW,
        }
    }

    /// How the composer's hint begins.
    fn verb(self) -> &'static str {
        match self {
            Self::Timeline => "Send",
            Self::Thread => "Reply in the thread",
        }
    }
}

/// Draws `words` a little after they are first asked for, so that what
/// stands in a list for the moment it takes to fill is never seen. `id` is
/// what they say it of.
pub(super) fn come_late(id: String, words: Div) -> AnyElement {
    words
        .with_animation(
            SharedString::from(id),
            Animation::new(std::time::Duration::from_millis(500)),
            // At once and whole, never faint (D400).
            |d, at| d.when(at < 1., gpui::Styled::invisible),
        )
        .into_any_element()
}

/// What a list of an account in `state` says while nothing has come for it:
/// `loading` while it is on its way, and what it waits for where it is not.
/// None in a state that says itself what to do.
pub(super) fn awaited(state: AccountState, loading: &'static str) -> Option<&'static str> {
    match state {
        AccountState::Starting | AccountState::Syncing => Some(loading),
        AccountState::Offline | AccountState::WaitingForTor => {
            Some("This loads once the account is online")
        }
        _ => None,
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
                .children(
                    (self.merged != Some(panel))
                        .then(|| self.render_timeline_header(panel, account, room, model, cx)),
                )
                .child(self.render_not_joined(p, account, room))
                .children(self.render_knock(p, "timeline"))
                .children(self.render_paste_ask("timeline", panel))
                .into_any_element();
        }
        self.ready_quick_reactions((account, room), None, cx);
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
        let stood = Rc::new(self.stood(account, room, &modules, setting, cx));
        let positions = Rc::new(drawn_positions(&stood));
        let line = self.readers.line(p);
        // Which rows have a head is asked for the whole list once a frame,
        // and a row whose answer changed is measured again before the list
        // lays its rows out (D264). A day's rule is drawn and is no message.
        let runs = Rc::new(model.timelines.get(&room).map_or_else(Vec::new, |rows| {
            let drawn = |ix, row: &TimelineRow| match row.content {
                RowContent::Virtual(divider) => divider_text(divider).is_some(),
                _ => positions.0.get(ix).copied().flatten().is_some(),
            };
            let alone = |ix| {
                matches!(
                    stood.get(ix).and_then(|stood: &Stood| stood.change),
                    Some(Place::Apart)
                )
            };
            let reached = |row| self.arrived.reached(account, row);
            let runs = runs::runs(rows, line, drawn, alone, reached);
            self.lists.settle_runs(p, rows, &runs, &stood);
            runs
        }));
        let rows = self.lists.list(p).cloned().map(|state| {
            list(
                state,
                cx.processor(move |this: &mut Self, ix: usize, _window, cx| {
                    let drawn = DrawnRows {
                        modules: &modules,
                        setting,
                        positions: &positions,
                        stood: &stood,
                        runs: &runs,
                    };
                    let row = this.render_timeline_row(panel, account, room, ix, &drawn, cx);
                    // The line is part of the row it stands over, so that the
                    // list's places are those of the mirror.
                    let row = if line.is_some() && line == this.key_at(account, room, ix) {
                        let line = this.render_new_line(p);
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .child(line)
                            .child(row)
                            .into_any_element()
                    } else {
                        row
                    };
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
        let sidebar = self.sidebar_list(p).map(|list| match list {
            SidebarList::Members => self.render_member_sidebar(panel, account, room, cx),
            SidebarList::Threads => self.render_thread_sidebar(panel, account, room, cx),
        });
        let messages = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .capture_any_mouse_down(Self::leaves_sidebar(p, cx))
            .children(self.render_pinned(p, &room_name, cx))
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
                    .children(self.render_awaited(p, account, model, room))
                    .children(
                        self.lists
                            .list(p)
                            .map(|l| list_scroll_bar(l, px(ROW_ABOUT))),
                    )
                    .children(self.reader_buttons(p))
                    // A selection stays in its list (D207).
                    .contain_text_selection("text"),
            );
        let below = div()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .capture_any_mouse_down(Self::leaves_sidebar(p, cx))
            .child(
                // The dialogs, which the composer waits for.
                // One taller than the panel scrolls, so its
                // answers and the composer stay in reach.
                scrolled(
                    format!("asked-{p}-scroll"),
                    div().min_h_0(),
                    div()
                        .id(SharedString::from(format!("asked-{p}")))
                        .flex()
                        .flex_col()
                        .px(scaled(14.))
                        .children(self.render_confirms(p, model))
                        .children(self.render_link_ask(p, false))
                        .children(self.render_leaving(p, "timeline"))
                        .children(self.render_rooms_question(p, "timeline"))
                        .children(self.render_acting(p, "timeline", cx))
                        .children(self.render_deleting(p, "timeline", cx))
                        .children(self.render_knock(p, "timeline"))
                        .children(self.render_sharing(p, "timeline"))
                        .children(self.render_failed_invites(p, account, room))
                        .children(self.render_lacking_keys(p, account, room))
                        .children(self.render_offered_history(p, account, room))
                        .children(self.render_report(p, &room_name))
                        .children(self.render_invite(p, "timeline", cx))
                        .children(self.render_poll_dialog(p, cx))
                        .children(self.render_button_form(p, cx))
                        .children(
                            self.messages_at(panel)
                                .and_then(|at| self.render_message_text(at)),
                        )
                        .children(self.render_own_words(p, cx))
                        .children(self.render_review(p, model, cx))
                        .children(self.render_paste_ask("timeline", panel)),
                ),
            )
            .children(self.render_who_reacted(panel))
            .children(self.render_emoji_card(panel))
            .children(self.render_links_card(panel, cx))
            .children(self.render_readers(panel, cx))
            .child(self.render_typing(p, account, room))
            .children(self.render_emoji_picker(p, false))
            .children(self.render_replaced_bar(panel, account, room))
            .children(if self.is_out_of(panel) {
                self.render_put_out("timeline", panel)
            } else if self.reads_only(panel) {
                Some(self.render_read_only("timeline", p, account))
            } else {
                self.composers.get(&p).map(|state| {
                    let at = ComposerPlace::Timeline;
                    self.render_composer(at, p, account, room, state, cx)
                })
            });
        div()
            .flex()
            .flex_col()
            .size_full()
            .children(
                (self.merged != Some(panel))
                    .then(|| self.render_timeline_header(panel, account, room, model, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.beside(p, cx).draw(messages, below, sidebar)),
            )
            .children(self.render_topic_card(panel, account, room, cx))
            .map(|d| self.takes_files(d, panel, cx))
            .into_any_element()
    }

    /// `body`, all of panel `panel`, with a file let go anywhere on it
    /// attached, as `composer::Attach` does it (`pasted.rs`).
    pub(super) fn takes_files(&self, body: Div, panel: PanelId, cx: &Context<'_, Self>) -> Div {
        let p = panel.raw();
        let dropped = SharedString::from(format!("drop-files-{p}"));
        body.relative()
            .group(dropped.clone())
            .on_drop(cx.listener(move |this, files: &ExternalPaths, window, cx| {
                this.activate_panel(p, window, cx);
                if this.refuse_read_only(panel, cx) {
                    return;
                }
                this.attach_paths(panel, files.paths(), window, cx);
            }))
            .child(self.render_drop_hint(dropped))
    }

    /// What stands in timeline panel `p` while it holds no row yet: a room
    /// whose first messages are on their way, since one that has none still
    /// has its start. It comes in a little later than the panel, so that a
    /// room read from the store shows none of it.
    fn render_awaited(
        &self,
        p: u64,
        account: usize,
        model: &AccountModel,
        room: RoomKey,
    ) -> Option<AnyElement> {
        // Of a room it was never in no message is asked for (D439).
        if self.is_other_ban((account, room)) {
            return Some(
                self.say_instead(p, "You were never in this room, so it has no messages here"),
            );
        }
        if model
            .timelines
            .get(&room)
            .is_some_and(|rows| !rows.is_empty())
        {
            return None;
        }
        self.say_awaited(p, model.state, "Loading messages\u{2026}")
    }

    /// `loading`, or what the account waits for, in the middle of panel `p`.
    pub(super) fn say_awaited(
        &self,
        p: u64,
        state: AccountState,
        loading: &'static str,
    ) -> Option<AnyElement> {
        let said = awaited(state, loading)?;
        Some(self.say_instead(p, said))
    }

    /// `said` in the middle of panel `p`, where its rows would be.
    fn say_instead(&self, p: u64, said: &'static str) -> AnyElement {
        let shown = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .text_size(scaled(12.))
            .text_color(self.tokens.text_muted)
            .child(
                div()
                    .id(SharedString::from(format!("awaited-{p}")))
                    .role(Role::Status)
                    .aria_label(said)
                    .child(said),
            );
        come_late(format!("awaited-{p}-comes"), shown)
    }

    /// What lies over a panel while a file is dragged across it.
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

    /// The room as the account's lists hold it, or as it was when the
    /// account was put out of it (D438).
    pub(super) fn timeline_entry(model: &AccountModel, room: RoomKey) -> Option<&RoomEntry> {
        model
            .rooms
            .iter()
            .chain(model.tab_rooms.iter())
            .chain(model.out.iter().map(|out| &out.room))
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
    ///
    /// While messages are ticked, their bar takes its place.
    ///
    /// It stands in the window bar where [`Workspace::merging`] says so, and
    /// then moves the window instead of the panel (D1223).
    pub(super) fn render_timeline_header(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        model: &AccountModel,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let room_name = &model.room_name(room);
        let merged = self.merged == Some(panel);
        let bar = self
            .messages_at(panel)
            .and_then(|at| self.render_messages_bar(at));
        if let Some(bar) = bar {
            return bar;
        }
        let alone = self.alone(panel);
        let preview = self.gives_way(panel);
        // Of a room the account is not in, its members and threads are not
        // to be had, and the invitation says nothing of its encryption.
        let joined = !self.not_joined_yet(account, room);
        let entry = Self::timeline_entry(model, room);
        // One line: a topic's own line breaks would grow the header.
        let topic = if joined {
            self.topic_text(account, room).map(one_line)
        } else {
            entry.and_then(|e| e.topic.as_deref()).map(one_line)
        };
        let face = model.room_face(room).unwrap_or_default();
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
        let shown = self.sidebar_on(p, SidebarList::Members);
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
        let grip = if alone && !merged {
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
            .then(|| button("keep", Icon::Keep, "Keep open", false, Box::new(keep)));
        let heading = div()
            .id(SharedString::from(format!("timeline-header-{p}")))
            .role(Role::Heading)
            .aria_label(format!(
                "{room_name}, as {}{}{}",
                model.label,
                self.crypto_marks_label(account),
                if preview { ", preview" } else { "" }
            ))
            .tooltip(self.id_tip(tooltip, &header_ids))
            .flex_shrink(1.)
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(9.))
            .child(
                self.room_face(account, room, face, room_name, 24.)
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
                let line = div().flex_1().min_w(scaled(90.)).truncate();
                if !joined {
                    // The invitation below says all of it.
                    return line.child(crate::emoji::text(topic)).into_any_element();
                }
                self.topic_button(line, p, topic, cx).into_any_element()
            }));
        let mut buttons = Buttons::default();
        if let Some(keep) = keep {
            buttons.push(Rank::Keep, keep);
        }
        if joined {
            for list in [
                self.pins_button(p, account),
                self.threads_button(p, account, cx),
            ]
            .into_iter()
            .flatten()
            {
                buttons.push(Rank::Lists, list);
            }
            buttons.push(
                Rank::Often,
                button(
                    "search",
                    Icon::Search,
                    "Search messages",
                    false,
                    Box::new(super::search::actions::InRoom),
                ),
            );
        }
        buttons.push(
            Rank::Info,
            button(
                "info",
                Icon::Info,
                "Room info",
                false,
                Box::new(super::room_info::actions::Open),
            ),
        );
        if joined
            && let Some(waiting) = self.requests_button(
                p,
                format!("kyubi.panel.timeline.{p}.requests"),
                account,
                room,
            )
        {
            buttons.push(Rank::Often, waiting);
        }
        if joined {
            buttons.push(
                Rank::Often,
                keeps_keys(button(
                    "members",
                    Icon::Members,
                    "Members",
                    shown,
                    Box::new(super::members::actions::ToggleMembers),
                ))
                .aria_toggled(shown.into()),
            );
        }
        // A dock is not split or closed as a group is (D160).
        if let Some(dock) = dock {
            buttons.push(Rank::Always, self.hide_dock_button(dock, p));
        } else {
            buttons.push(
                Rank::Split,
                button(
                    "split_right",
                    Icon::SplitRight,
                    "Split right",
                    false,
                    Box::new(actions::SplitRight),
                ),
            );
            buttons.push(
                Rank::Split,
                button(
                    "split_down",
                    Icon::SplitDown,
                    "Split down",
                    false,
                    Box::new(actions::SplitDown),
                ),
            );
            // With a tab bar, the tab has it.
            if alone {
                buttons.push(
                    Rank::Always,
                    button(
                        "close",
                        Icon::Close,
                        "Close",
                        false,
                        Box::new(actions::panel::Close { panel: p }),
                    ),
                );
            }
        }
        let more = self.more_button(p);
        let badge = entry.filter(|_| joined).map(|e| {
            (
                self.encryption_badge(p, e.encrypted, true),
                self.encryption_badge(p, e.encrypted, false),
            )
        });
        let accent = account_edge(
            // The room's colour where its switch is on (D116), and neutral
            // otherwise (D140).
            entry
                .and(self.identity(Element::TitleBarAccent, face.seed))
                .unwrap_or(t.text_muted),
            4.,
            RoundEdge {
                corner: Corner::InPanel,
                above: self.corners_of(panel).top_left,
                below: false,
                goes_on: true,
                line: EdgeLine::None,
            },
            || format!("timeline-header-{p}-accent"),
        );
        // Always in the accessibility tree, drawn only when there is
        // something to say.
        let sync = div()
            .id(SharedString::from(format!("sync-{p}")))
            .role(Role::Status)
            .aria_label(format!("{}: {state}", model.label))
            .accessibility_id(format!("kyubi.panel.timeline.{p}.sync"))
            .flex_none()
            .text_size(scaled(11.5))
            .text_color(t.warning)
            .when(!syncing, |d| d.child(state));
        let grip = grip
            .menu_of(Subject::Panel { panel: p })
            .child(heading)
            .child(topic);
        let divider = t.divider;
        div()
            .relative()
            .map(|d| {
                if merged {
                    d.size_full()
                } else {
                    d.flex_none().h(scaled(HEADER))
                }
            })
            .child(container_query(move |size, window, _| {
                let badge = badge.map(|(words, lock)| {
                    if header_fit::badge_words(size.width, window) {
                        words
                    } else {
                        lock
                    }
                });
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(9.))
                    .pl(scaled(12.))
                    .pr(scaled(8.))
                    .when(!merged, |d| {
                        d.border_b(OUTLINE).border_color(divider).child(accent)
                    })
                    .child(grip)
                    .child(sync)
                    .children(badge)
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .flex_row()
                            .gap(scaled(3.))
                            .occlude()
                            .children(buttons.fitting(size.width, more, window)),
                    )
            }))
            .children(
                self.layout
                    .group_of(panel)
                    .and_then(|group| self.bar_veil(group)),
            )
            .into_any_element()
    }

    /// The button that stands for those a narrow header leaves out: it
    /// opens the panel's menu, which has them all.
    fn more_button(&self, p: u64) -> AnyElement {
        let id = format!("kyubi.panel.timeline.{p}.more");
        self.menu_button(p, id, "More", Some(Subject::Panel { panel: p }))
    }

    /// The button `label` of panel `p` that opens the menu of `on`, or of
    /// what is selected in the panel, where it was pressed.
    pub(super) fn menu_button(
        &self,
        p: u64,
        id: String,
        label: &'static str,
        on: Option<Subject>,
    ) -> AnyElement {
        let t = &self.tokens;
        let of_selected = on.is_none();
        let open = move |at| super::context_menu::actions::Open { on: on.clone(), at };
        let named = open(None);
        div()
            .id(SharedString::from(format!("{id}-button")))
            .role(Role::Button)
            .aria_label(label)
            .key_tipped(self.badge_tip(Words::say(label), Some(p), Box::new(named)))
            .pressable(id, move |event, window, cx| {
                if of_selected {
                    bring_forward(Some(p), window, cx);
                }
                let at = event.position();
                let at = At {
                    x: at.x.into(),
                    y: at.y.into(),
                };
                window.dispatch_action(Box::new(open(Some(at))), cx);
            })
            .cursor_pointer()
            .flex_none()
            .size(scaled(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .hover(|d| d.bg(t.hover))
            .child(icon(Icon::More, 15.).text_color(t.text_muted))
            .into_any_element()
    }

    /// Whether `panel` is its group's only one, so that no tab is drawn. A
    /// pinned one has its tab, which says that it is.
    pub(super) fn alone(&self, panel: PanelId) -> bool {
        let group = self.layout.group_of(panel);
        !self.is_pinned(panel)
            && matches!(
                group.and_then(|g| self.layout.node(g)),
                Some(NodeView::TabGroup { panels, .. }) if panels.len() == 1
            )
    }

    /// The button that shows the room's threads at the timeline's side,
    /// where the threads module is active for the account.
    fn threads_button(&self, p: u64, account: usize, cx: &App) -> Option<Stateful<Div>> {
        if self.features.account_active(account, THREADS) != Some(true) {
            return None;
        }
        let action = module_action(SHOW_THREADS, cx)?;
        let on = self.sidebar_on(p, SidebarList::Threads);
        // The button's own action has no key from the messages, where the one
        // that also takes the keys to the list does as much.
        let tip = self.badge_tip_for(Words::say("Threads"), Some(p), |cx| {
            [SHOW_THREADS, "threads::FocusList"]
                .into_iter()
                .filter_map(|name| module_action(name, cx))
                .collect()
        });
        let button = self.icon_button_with(
            room_sidebar::button_id(p, SidebarList::Threads),
            Icon::Thread,
            "Threads",
            on,
            Some(p),
            action,
        );
        Some(keeps_keys(button).key_tipped(tip).aria_toggled(on.into()))
    }

    /// What an empty composer says: whether the message will be encrypted,
    /// as which user it goes out, and to where: in a direct room the other
    /// people's user IDs (D104), elsewhere the room's main alias or else its
    /// room ID. Display names may be shared, and these are not. Text to
    /// draw only (D92): the input's label names both without it.
    #[cfg(test)]
    pub(super) fn composer_hint(model: &AccountModel, room: RoomKey) -> String {
        Self::composer_hint_parts(ComposerPlace::Timeline, model, room).text
    }

    /// The composer's hint, with where its user ID and its room stand in
    /// it, for their identity colours (D116).
    pub(super) fn composer_hint_parts(
        place: ComposerPlace,
        model: &AccountModel,
        room: RoomKey,
    ) -> HintParts {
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
        let mut text = format!("{} {how}as ", place.verb());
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
        place: ComposerPlace,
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
            .font_family(fonts::messages())
            .child(self.mention_pills(Textarea::new(state), account, room, state, cx))
            .child(a11y::field_target(id, focus))
            .children(self.vim_caret(state))
            .when(empty, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .font_family(fonts::interface())
                        .text_size(scaled(12.))
                        .line_height(scaled(14.))
                        .text_color(self.tokens.faint(self.tokens.text_muted, HINT))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .max_h(scaled(28.))
                                .overflow_hidden()
                                .child(self.composer_hint_text(place, model, room, &hint)),
                        ),
                )
            })
    }

    /// The composer's hint as drawn: the user ID and the room in their
    /// identity colours, as faint as the rest, where their switches are on
    /// (D116; both off by default, so the hint keeps its dim grey),
    /// wrapped between words only (D130). `name` names its parts for the
    /// tests.
    fn composer_hint_text(
        &self,
        place: ComposerPlace,
        model: &AccountModel,
        room: RoomKey,
        name: &str,
    ) -> Div {
        let parts = Self::composer_hint_parts(place, model, room);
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

    /// Whether the room is encrypted, in a lock, and in `words` or a tooltip.
    /// A room whose state is not known counts as not
    /// (`RoomEntry::encrypted`).
    fn encryption_badge(&self, p: u64, encrypted: bool, words: bool) -> AnyElement {
        let t = &self.tokens;
        let (text, colour, which) = if encrypted {
            ("Encrypted", Mark::Safe, Icon::Lock)
        } else {
            ("Not encrypted", Mark::Careful, Icon::Unlock)
        };
        let ground = tinted(t.surface, t.mark(colour, t.surface), 0.1);
        let colour = t.mark(colour, ground);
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
            .border(OUTLINE)
            .border_color(t.faint(colour, 0.45))
            .bg(ground)
            .text_size(scaled(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(colour)
            .child(icon(which, 11.).text_color(colour))
            .when(words, |d| d.child(text))
            .when(!words, |d| d.tooltip(self.id_tip(text.to_owned(), &[])))
            .into_any_element()
    }

    /// The questions a timeline panel asks before acting on a pooled row
    /// before a deletion, and before a send (`writing.composer.confirm_send`).
    fn render_confirms(&self, p: u64, model: &AccountModel) -> Vec<AnyElement> {
        let changed = self.render_identity(p).into_iter();
        let mut asked: Vec<AnyElement> = changed
            .chain(self.render_held(p))
            .chain(self.render_deletion(p))
            .collect();
        let Some(ui) = self.timeline_ui.get(&p) else {
            return asked;
        };
        asked.extend(self.render_row_confirm(p, "timeline", model));
        let id = format!("kyubi.panel.timeline.{p}.send_confirm");
        if let Some(long) = self.render_long_ask(p, &id) {
            asked.push(long);
        } else if let Some(pending) = &ui.send_confirm {
            // It names the account the send goes out as.
            let text = Text::new(|reader| send_as::question(pending, model.name(reader), reader));
            let bot = pending.bot().and_then(BotName::drawn_id);
            asked.push(self.ask_send(p, &id, text, model, bot));
        }
        asked
    }

    /// The question panel `p`, a `view` of messages, asks before acting on a
    /// row that another account's keys decrypted (KS-24).
    pub(super) fn render_row_confirm(
        &self,
        p: u64,
        view: &str,
        model: &AccountModel,
    ) -> Option<AnyElement> {
        let pending = self.timeline_ui.get(&p)?.confirm.as_ref()?;
        let text = Text::new(|reader| {
            let by = self.decrypters(reader, &pending.decrypted_by());
            row_actions::confirm_text(&pending.act, pending.several.len(), model.name(reader), &by)
        });
        let by = self.decrypters(Reader::Eye, &pending.decrypted_by());
        let id = format!("kyubi.panel.{view}.{p}.confirm");
        // Messages of several accounts are open in no one of them.
        let open_as = pending.others.is_empty().then(|| {
            Answer::plain(
                "open_as",
                Text::new(|reader| format!("Open as {}", self.decrypter(reader, pending.by).1)),
                accounts::pooled_row::OpenInDecrypter,
            )
        });
        let answers = std::iter::once(Answer::strong(
            "continue",
            Text::new(|reader| format!("Continue as {}", model.name(reader))),
            accounts::pooled_row::Continue,
        ));
        let answers = answers.chain(open_as);
        let answers = answers.chain([Answer::cancel(accounts::pooled_row::Cancel)]);
        Some(
            self.ask(
                p,
                &id,
                text,
                answers.collect(),
                &[model.drawn_id(), Some(by.as_str())]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>(),
            ),
        )
    }

    /// The composer of a timeline or a thread panel. Its account's colour stands at its left
    /// edge with the account's avatar, so the account it sends as is never
    /// in doubt (D38; accounts-and-crypto.md, Never sending from the wrong
    /// account). While it is empty its hint says as whom and to where it
    /// sends; a draft stands alone, with no user ID before it (D104). The
    /// input itself carries the composer's label and ID
    /// (`reconcile_composers`).
    pub(super) fn render_composer(
        &self,
        place: ComposerPlace,
        p: u64,
        account: usize,
        room: RoomKey,
        state: &gpui::Entity<TextareaState>,
        cx: &App,
    ) -> AnyElement {
        let t = &self.tokens;
        let view = place.view();
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        // A composer's button is named by its key in the composer, or else in
        // the panel around it.
        let places: Vec<FocusHandle> = std::iter::once(state.read(cx).focus_handle(cx))
            .chain(self.focus_handles.get(&p).cloned())
            .collect();
        let reply = self.messages_in(p).and_then(|at| {
            let lines = self.render_answered(at)?;
            Some(self.reply_bar(at, lines, &places))
        });
        let button = |name: &str, which, label, then: Vec<Box<dyn Action>>| {
            let named = then.last().map(|action| action.boxed_clone());
            let tip = self.badge_tip_in(Words::say(label), places.clone(), move |_| {
                named.iter().map(|action| action.boxed_clone()).collect()
            });
            div()
                .id(SharedString::from(format!("composer-{name}-{p}")))
                .debug_selector(|| format!("composer-{name}-{p}"))
                .role(Role::Button)
                .aria_label(label)
                .key_tipped(tip)
                .pressable(format!("kyubi.panel.{view}.{p}.{name}"), click_all(p, then))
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
        // A poll is started in the room, so a thread's composer has no
        // button for one (D1050).
        let offered = place == ComposerPlace::Timeline
            && (self.features.offered(account, room, "polls") || self.poll_dialogs.is_open(p));
        let poll = offered.then(|| {
            let (label, on) = self.poll_button(p, (account, room));
            let toggle = vec![Box::new(composer::TogglePoll) as Box<dyn Action>];
            button("poll", Icon::Poll, label, toggle).when(on, |d| d.bg(t.selection))
        });
        div()
            .id(SharedString::from(format!("composer-{p}")))
            .role(Role::Group)
            .menu_of(Subject::Composer { panel: p })
            .aria_label(match place {
                ComposerPlace::Timeline => format!("Composer, sending as {}", model.label),
                ComposerPlace::Thread => {
                    format!("Composer, replying in thread as {}", model.label)
                }
            })
            .key_context(self.composer_context(p, state, cx))
            .capture_action({
                let state = state.clone();
                move |_: &Undo, window, cx| super::completion::undone(&state, window, cx)
            })
            .flex_none()
            .px(scaled(14.))
            .pt(spaced(6.))
            .pb(spaced(10.))
            .child(
                div()
                    .relative()
                    .min_h(scaled(40.))
                    .pl(scaled(13.))
                    .pr(scaled(7.))
                    .py(spaced(6.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(scaled(6.))
                    .rounded(RADIUS_CONTROL)
                    .border(OUTLINE)
                    .border_color(t.divider)
                    .sinks_in()
                    .bg(t.surface_raised)
                    .shows(Token::SurfaceRaised)
                    .child(account_edge(
                        self.account_colour(Element::ComposerAccent, account),
                        3.5,
                        RoundEdge::FIELD,
                        || format!("composer-{p}-accent"),
                    ))
                    // As wide as the composer, whose buttons narrow the field.
                    .children(self.render_completion(p, view, cx))
                    .children(reply)
                    .children(self.render_edit_bar(p))
                    .child(
                        // In a narrow panel the buttons go under the field, or
                        // they would leave it no width at all.
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(scaled(9.))
                            .child(
                                self.account_face(account, 18.)
                                    .debug_selector(|| format!("composer-{p}-avatar")),
                            )
                            .children(self.crypto_marks(account, format!("composer-{p}-crypto")))
                            .child(
                                self.hinted_input(
                                    place,
                                    model,
                                    (account, room, format!("kyubi.panel.{view}.{p}.composer")),
                                    state,
                                    cx,
                                )
                                .debug_selector(|| format!("composer-input-{p}"))
                                .flex_1()
                                .min_w(scaled(LEAST_FIELD))
                                .text_size(scaled(13.5)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .ml_auto()
                                    .flex()
                                    .flex_row()
                                    .gap(scaled(9.))
                                    .child(button(
                                        "emoji",
                                        Icon::React,
                                        "Insert an emoji",
                                        vec![Box::new(composer::PickEmoji)],
                                    ))
                                    .child(button(
                                        "attach",
                                        Icon::Attach,
                                        "Attach a file",
                                        vec![Box::new(composer::Attach::default())],
                                    ))
                                    .children(poll)
                                    .child(button(
                                        "send",
                                        Icon::Send,
                                        "Send",
                                        vec![
                                            Box::new(accounts::FocusComposer),
                                            Box::new(composer::Send {
                                                secondary: self.enter_breaks(p, cx),
                                            }),
                                        ],
                                    )),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The row at place `ix` of a timeline panel's list: the mirror's row
    /// there as the panel draws it, or nothing for a row it does not draw.
    /// The key of row `ix` of (`account`, `room`).
    fn key_at(&self, account: usize, room: RoomKey, ix: usize) -> Option<u64> {
        let rows = self.accounts.get(account)?.timelines.get(&room)?;
        Some(rows.get(ix)?.key.0)
    }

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
        let run = drawn_rows.runs.get(ix).copied().unwrap_or(Run::ALONE);
        if let RowContent::Virtual(divider) = r.content {
            // A day that no message under it needs named has no rule (D701).
            return if run.rule || !matches!(divider, Divider::Day(_)) {
                self.render_divider_row(divider)
            } else {
                empty()
            };
        }
        let (places, loaded) = drawn_rows.positions;
        let Some(at) = places.get(ix).copied().flatten() else {
            return empty();
        };
        let p = panel.raw();
        let selected = self.timeline_ui.get(&p).and_then(|u| u.selected) == Some(r.key);
        let shown = self.selection_shown(p) || self.readers.points_out(p);
        // A deleted message that stands by itself is drawn as the message
        // was, under its sender's name (D1033).
        let place = drawn_rows.stood.get(ix).and_then(|stood| stood.change);
        let deletion = matches!(place, Some(Place::Apart))
            .then(|| super::changes::deletion(r))
            .flatten();
        if let Some(place) = place
            && deletion.is_none()
        {
            let frame = ChangeFrame {
                view: "timeline",
                id: format!("row-{p}"),
                role: Role::Article,
                panel: p,
                place: (account, room),
                at: Some((at, *loaded)),
                selected,
                shown,
                readers: Some(row_readers::at_row(rows, places, ix)),
                select: Box::new(accounts::SelectRow { row: r.key.0 }),
                workspace: cx.weak_entity(),
            };
            return self.render_change(frame, rows, ix, place);
        }
        let drawn_kind = drawn_rows.stood.get(ix).map(|stood| stood.kind);
        let (mut label, body) = if let Some(line) = deletion {
            let label = labels::row_head(accounts::sender_label(r), r.time, &line.label);
            let at = ("timeline", format!("row-{p}"), p);
            let chosen = selected && shown;
            (
                label,
                self.render_deleted(at, (account, room), (r, chosen), &line, cx),
            )
        } else if r.content.is_dispatched() || drawn_kind == Some(RowKind::Module) {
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
                (RowContent::Message { body, .. }, _) => {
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
            let said = as_said(r, text.label);
            let mut label = labels::row_head(accounts::sender_label(r), r.time, &said);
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
            label.push_str(&thread_rows::label_part(
                thread,
                self.room_mentions(account, room),
            ));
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
            run,
            select: Box::new(accounts::SelectRow { row: r.key.0 }),
        };
        let mut below = vec![body];
        let buttons = self
            .messages_at(panel)
            .and_then(|at| self.render_buttons(at, r));
        below.extend(buttons);
        below.extend(self.render_row_thread(p, r));
        below.extend(self.render_reactions("timeline", p, r));
        let row = self.row_frame(frame, below);
        let at = (p, account);
        self.with_buttons(row, "timeline", at, rows, (ix, drawn_rows.runs), cx)
            .into_any_element()
    }

    /// How message `key` of panel `p`, selected or pointed at, has its buttons
    /// drawn, if it has. `keyed` says whether it is the selected message and
    /// the panel's list holds the keys, `head` whether it has a head (D264).
    fn row_buttons_as(&self, p: u64, key: RowKey, keyed: bool, head: bool) -> Option<ButtonsAs> {
        let by_key = self.frame_keys.last_input == Some(LastInput::Key);
        // While the keys lead, only the selected message has them.
        if by_key && !keyed && self.selection_shown(p) {
            return None;
        }
        // While its reactions are picked they stay as they were (B710). The
        // keys act on the selected message, so its buttons name them; those
        // of the one pointed at are icons alone.
        let picking = self.picking_reaction(p, key);
        let named = picking.unwrap_or(keyed && (head || by_key));
        Some(match (head, named) {
            (true, named) => ButtonsAs::OnHead { named },
            (false, true) => ButtonsAs::Above,
            (false, false) => ButtonsAs::OnLine,
        })
    }

    /// `row`, the message at place `ix` of `rows`, with its buttons while it
    /// is selected or pointed at. `runs` says how each row stands among its
    /// sender's.
    pub(super) fn with_buttons(
        &self,
        row: Stateful<Div>,
        view: &'static str,
        (p, account): (u64, usize),
        rows: &Vector<TimelineRow>,
        (ix, runs): (usize, &[Run]),
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        // Nothing is left of a deleted message to answer.
        let Some(r) = rows
            .get(ix)
            .filter(|r| !matches!(r.content, RowContent::Change(_)))
        else {
            return row;
        };
        let at = self.panel_numbered(p).and_then(|p| self.messages_at(p));
        let selected = at.and_then(|at| self.chosen_message(at)) == Some(r.key);
        // The keys act on the selected message, so its buttons name them;
        // those of the one pointed at are icons alone.
        let named = selected && self.selection_shown(p);
        let row = row.on_hover(Self::pointed_at(p, r.key, PointedAt::Row, cx));
        if !named && self.pointed(p).message() != Some(r.key) {
            return row;
        }
        // How many notes the row above has beside its text, for a message
        // without a head (D264).
        let run = runs.get(ix).copied().unwrap_or(Run::ALONE);
        let above = (!run.head).then(|| {
            let above = runs.get(..ix)?.iter().rposition(|r| r.goes_on)?;
            let beside = !runs.get(above)?.head;
            let above = rows.get(above)?;
            beside.then(|| self.beside_readers(p, above))
        });
        let above = above.map(Option::unwrap_or_default);
        row.child(self.render_row_buttons(view, (p, account), (r, run), (named, above), cx))
    }

    /// How many notes of message `r` may stand beside its readers: how far an
    /// edit of it is sent. A message that is being sent has no readers, so
    /// its own note stands in their place.
    fn beside_readers(&self, p: u64, r: &TimelineRow) -> usize {
        let notes = row_notes::placed(self.row_notes(p, Reader::Eye, r, false));
        let sent = matches!(r.send_state, SendState::Sending | SendState::Failed(_));
        notes.sending.len().saturating_sub(sent.into())
    }

    /// Where the pointer is among the messages of panel `p`.
    fn pointed(&self, p: u64) -> Pointed {
        let ui = self.timeline_ui.get(&p);
        ui.map_or_else(|| self.threads.pointed(p), |ui| ui.pointed)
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
            let pointed = match this.timeline_ui.get_mut(&p) {
                Some(ui) => Some(&mut ui.pointed),
                None => this.threads.pointed_mut(p),
            };
            if pointed.is_some_and(|pointed| pointed.moved(at, key, *over)) {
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
    fn sender_line(&self, p: u64, r: &TimelineRow, bot: bool) -> AnyElement {
        let t = &self.tokens;
        let key = r.key.0;
        let colour = self
            .identity(Element::TimelineNames, r.face.seed)
            .unwrap_or(t.text);
        let muted = t.text_muted;
        let baseline = self.head_baseline.below_top();
        let sender = r.sender;
        let parts: Vec<(HeadText, Option<SharedString>, SenderText)> = sender_parts(r)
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
        // The tooltip of an ID that is not drawn as it is written names what
        // is escaped (D124).
        let mut tip = parts.iter().find_map(|(_, _, text)| match text {
            SenderText::Id { id, .. } if id_draw::draw_id(id).escaped() => {
                Some(self.id_tip(id.clone(), &[id.as_str()]))
            }
            _ => None,
        });
        // `least`: the name's least width in design pixels, for a line with
        // a name.
        let line = move |least: Option<f32>| -> AnyElement {
            div()
                // The tag of a bot follows its name.
                .map(|d| if bot { d.flex_initial() } else { d.flex_1() })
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
                            match tip.take() {
                                Some(tip) => drawn.tooltip(tip).into_any_element(),
                                None => drawn.into_any_element(),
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

    /// The head of a message's row: its sender's name and user ID (D123),
    /// the tag of a `bot`, then whether it arrived late (D701), and the time
    /// last, so that every row's time ends at the head's right edge (D138).
    fn row_head(
        &self,
        (id, p, account): (&str, u64, usize),
        r: &TimelineRow,
        bot: bool,
        (time, late): (Option<String>, Option<AnyElement>),
        baseline: gpui::Rems,
    ) -> Div {
        let key = r.key.0;
        div()
            .flex()
            .flex_row()
            .items_start()
            .gap_x(scaled(8.))
            .line_height(scaled(head_line::LINE))
            .debug_selector(|| format!("row-{p}-{key}-head"))
            .child(self.sender_line(p, r, bot))
            .children(bot.then(|| {
                let tag = super::bot_marks::told(self, format!("row-{p}-{key}-bot"));
                // On the line of the name, with the rest of the head's width
                // behind it.
                div()
                    .flex_1()
                    .h(scaled(head_line::LINE))
                    .flex()
                    .items_center()
                    .child(tag)
            }))
            .children(late)
            .children(time.map(|time| {
                let (_, _, size) = HeadText::Time.face();
                let time_box = div()
                    .flex_none()
                    .font_family(fonts::code())
                    .text_size(scaled(size))
                    .text_color(self.tokens.text_muted)
                    .child(head_line::on_baseline(
                        StyledText::new(time),
                        baseline,
                        move || format!("row-{p}-{key}-time"),
                    ))
                    .debug_selector(move || format!("row-{p}-{key}-time"));
                self.message_time(time_box, format!("{id}-{key}-time"), account, r)
            }))
    }

    /// A message as every panel draws it: the sender's avatar, then their
    /// name in their colour and their user ID (D123) with the time and the
    /// row's marks, and `below`; what it replies to stands over all of it
    /// (D693). One that continues the
    /// same person's message above it has no avatar, name and user ID
    /// (D264). A click selects the row.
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
            run,
            select,
        } = frame;
        let key = r.key.0;
        // D135: every panel's row label ends with the shield's words, as
        // its own node says them.
        let label = match trust_mark::said(r, Reader::Tree) {
            Some((words, _)) => format!("{label}, warning: {words}"),
            None => label,
        };
        // The head of a run has the tag, and every row of it says so.
        let bot = r
            .sender
            .is_some_and(|user| self.is_bot(account, room, user));
        let label = if bot {
            format!("{label}, from a bot")
        } else {
            label
        };
        let label = if run.late {
            format!("{label}, arrived late")
        } else {
            label
        };
        let edited = self.edits.editing(p) == Some(r.key);
        let label = if edited {
            format!("{label}, being edited")
        } else {
            label
        };
        // The messages of a room and of a thread are ticked by the box in
        // their margin (D1011, D1438), or by a click on them with a key held.
        let ticked_at = self.messages_in(p);
        let ticks = ticked_at.is_some();
        let label = if ticks && self.message_is_ticked(p, key) {
            format!("{label}, ticked")
        } else {
            label
        };
        let row_group = SharedString::from(format!("{id}-{key}-row"));
        let tick = ticked_at.map(|at| {
            let label = format!("message from {}", accounts::sender_label(r));
            self.message_tick(at, key, row_group.clone(), &label)
        });
        // Drawn as selected only while the panel's list holds the keys.
        let marked = selected && shown;
        // The buttons take the pointer from the row they lie on, which
        // still looks pointed at.
        let on_buttons =
            self.pointed(p).at_buttons(r.key) && self.frame_keys.last_input != Some(LastInput::Key);
        // D125: every text of the head stands at the head's top and is
        // painted with its baseline on one device pixel row; the sender
        // line takes the free space, and the notes and the time stand at
        // the right edge (D138).
        let baseline = self.head_baseline.below_top();
        // D138: the row's notes as icons.
        let notes = row_notes::placed(self.row_notes(p, Reader::Eye, r, run.late));
        // The height of a line of the message's text.
        let line = TEXT * BODY_LINE;
        let drawn = |notes: &[Note]| -> Vec<AnyElement> {
            let drawn = notes
                .iter()
                .map(|note| note.element((view, p, key), line, self));
            drawn.collect()
        };
        let sending = drawn(&notes.sending);
        let first = if run.head { head_line::LINE } else { line };
        let late = notes
            .late
            .map(|note| note.element((view, p, key), first, self));
        let lock = notes
            .lock
            .map(|note| note.element((view, p, key), first, self));
        let end = self.body_end((p, r.key));
        let mut below = below.into_iter();
        let body = below.next().map(|body| match notes.about.as_slice() {
            [] => body,
            about => row_notes::after_text(body, end, drawn(about)).into_any_element(),
        });
        let below = body.into_iter().chain(below);
        let time = short_time(r, run);
        // D264: a message that continues the one above it has its time where
        // the avatar would stand, for as long as it is pointed at or
        // selected.
        let group = SharedString::from(format!("{id}-{key}-pointed"));
        let head = run
            .head
            .then(|| self.row_head((&id, p, account), r, bot, (time.clone(), late), baseline));
        let beside = if run.head {
            self.sender_face(account, room, r.face, &r.sender_name, SENDER_AVATAR)
                .debug_selector(|| format!("row-{p}-{key}-avatar"))
                .id(SharedString::from(format!("row-{p}-{key}-open-avatar")))
                .map(|d| opens_person(d, p, r.sender))
                .into_any_element()
        } else {
            let (_, _, size) = HeadText::Time.face();
            let time_box = div()
                .flex_none()
                .w(scaled(self.sender_margin.width()))
                .flex()
                .flex_row()
                .justify_end()
                .whitespace_nowrap()
                .font_family(fonts::code())
                .text_color(t.text_muted)
                .shows(Token::TextMuted)
                .line_height(scaled(TEXT * BODY_LINE))
                .text_size(scaled(size))
                .when(!marked && !on_buttons, |d| {
                    d.invisible()
                        .group_hover(group.clone(), gpui::Styled::visible)
                })
                .children(time.map(|time| {
                    div()
                        .flex_none()
                        .debug_selector(|| format!("row-{p}-{key}-time-words"))
                        .child(time)
                }))
                .debug_selector(|| format!("row-{p}-{key}-time"));
            self.message_time(time_box, format!("{id}-{key}-time"), account, r)
                .into_any_element()
        };
        // D693: what a message replies to is a line over its head, whose
        // curve starts at the avatar. A reply always has a head (D264).
        let quote = r
            .reply
            .as_deref()
            .map(|reply| self.render_quote(reply, (p, key), (account, room)));
        let over = scaled(if quote.is_some() { QUOTE_APART } else { 0. });
        let beside = div()
            .flex_none()
            .w(scaled(self.sender_margin.width()))
            .mt(over)
            .child(beside);
        // One edge at most: the selection's says where the keys act, so it
        // goes before a mention's. The message being edited has the edge
        // the bar above the composer has (D250).
        let mentions = self.row_mentions(account, room, r);
        let edge = if marked || edited {
            Some((t.link, 2.))
        } else if mentions {
            Some((t.accent, 2.5))
        } else {
            None
        };
        let back = if marked {
            Some(Token::Selection)
        } else if mentions {
            Some(Token::MentionHighlight)
        } else if r.own {
            Some(Token::OwnMessage)
        } else {
            None
        };
        // On a card of its own a message has the room and the corners of one
        // that stands alone.
        let card = shape::message_cards();
        let (first, last) = (run.head || card.is_some(), !run.goes_on || card.is_some());
        let back = back.or_else(|| card.map(|_| Token::SurfaceRaised));
        let corner = if card.is_some() {
            RADIUS_PANEL
        } else {
            RADIUS_CONTROL
        };
        div()
            .id(SharedString::from(format!("{id}-{key}")))
            .role(role)
            .aria_label(label)
            .keys_on(selected)
            .when_some(at, |d, (at, of)| {
                d.aria_position_in_set(at + 1).aria_size_of_set(of)
            })
            .map(|d| {
                let id = format!("kyubi.panel.{view}.{p}.row.{key}");
                if ticks {
                    let any = self.messages_ticked(p);
                    d.on_a11y_action(
                        gpui::AccessibleAction::Click,
                        a11y::select_handler(Some(p), select.boxed_clone()),
                    )
                    .pressable(id, message_ticks::click_row((p, key), any, select))
                    .group(row_group)
                } else {
                    d.selectable(id, Some(p), select)
                }
            })
            .when(
                view == "timeline" || view == super::threads::THREAD_VIEW,
                |d| d.menu_of(Subject::Row { panel: p, row: key }),
            )
            .relative()
            .w_full()
            .pl(scaled(frame_from(view)))
            .pr(scaled(FRAME_APART))
            .children(tick)
            // The rows of one run stand closer together than two people's.
            .when(first, |d| d.pt(spaced(1.)))
            .when(last, |d| d.pb(spaced(1.)))
            .when_some(card, |d, gap| d.py(scaled(gap / 2.)))
            .child(
                // The element with the hover style has an ID: GPUI keeps
                // hover state, and repaints when the pointer reaches or
                // leaves it, only for one that has (gpui 0.3.0,
                // `Interactivity::paint_mouse_listeners`); without it the
                // background waited for another repaint (bug B3).
                div()
                    .id(SharedString::from(format!("{id}-{key}-frame")))
                    .debug_selector(|| format!("{id}-{key}-frame"))
                    .group(group)
                    .relative()
                    .w_full()
                    .px(scaled(frame_pad()))
                    .pt(spaced(row_pad(first)))
                    .pb(spaced(row_pad(last)))
                    .flex()
                    .flex_row()
                    .when(first, |d| d.rounded_t(corner))
                    .when(last, |d| d.rounded_b(corner))
                    .when(card.is_some(), |d| {
                        let told = marked || edited || r.mention;
                        let edge = shape::card_edge(told, t.high_contrast);
                        d.border(OUTLINE).border_color(match edge {
                            Edge::Focus if marked || edited => t.link,
                            Edge::Focus => t.accent,
                            Edge::Strong => t.border,
                            Edge::Faint => t.divider,
                            Edge::Nothing => gpui::transparent_black(),
                        })
                    })
                    .when_some(back, |d, token| d.bg(t.colour(token)).shows(token))
                    // Every row but one drawn as selected, an own or a
                    // mention row too.
                    .when(!marked, |d| d.hover(|d| d.bg(t.hover)))
                    .when(!marked && on_buttons, |d| d.bg(t.hover))
                    .children(edge.map(|(colour, width)| {
                        let edge = RoundEdge {
                            corner,
                            above: first,
                            below: last,
                            goes_on: false,
                            line: card.map_or(EdgeLine::None, |_| EdgeLine::Drawn),
                        };
                        account_edge(colour, width, edge, || format!("{id}-{key}-edge"))
                    }))
                    .child(beside)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ml(scaled(AVATAR_GAP))
                            .flex()
                            .flex_col()
                            .gap(scaled(ROW_GAP))
                            .line_height(relative(BODY_LINE))
                            .debug_selector(|| format!("row-{p}-{key}-words"))
                            .children(quote)
                            .children(head)
                            .map(|content| {
                                if readers.is_none() && sending.is_empty() {
                                    return content.children(below);
                                }
                                // D185: a column as wide on every row,
                                // whoever stands in it, level with the last
                                // line of what the message shows (D1400).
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
                                                .children(below),
                                        )
                                        .child(self.readers_column(
                                            view,
                                            (p, key),
                                            (account, room),
                                            readers.as_ref(),
                                            sending,
                                            line,
                                        )),
                                )
                            }),
                    )
                    .child(
                        row_notes::lock_column(lock)
                            .mt(over)
                            .debug_selector(|| format!("row-{p}-{key}-lock")),
                    ),
            )
    }

    /// The reactions under a message of panel `p`, a `view`. A click sends
    /// or takes back that reaction on the row, as `timeline::React` with its
    /// key does.
    pub(super) fn render_reactions(
        &self,
        view: &'static str,
        p: u64,
        r: &TimelineRow,
    ) -> Option<AnyElement> {
        if r.reactions.is_empty() {
            return None;
        }
        let row = r.key.0;
        let pill = |(i, reaction): (usize, &Reaction)| {
            let id = format!("kyubi.panel.{view}.{p}.row.{row}.reaction.{}", i + 1);
            let react = accounts::React {
                key: reaction.key.clone(),
            };
            let press =
                message_ticks::click_alone(p, row, vec![selects(view, row), Box::new(react)]);
            self.reaction_pill(p, r, i, reaction).pressable(id, press)
        };
        Some(
            div()
                .id(SharedString::from(format!("reactions-{p}-{row}")))
                .role(Role::List)
                .aria_label("Reactions")
                .accessibility_id(format!("kyubi.panel.{view}.{p}.row.{row}.reactions"))
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(5.))
                .pt(spaced(2.))
                .children(r.reactions.iter().enumerate().map(pill))
                .into_any_element(),
        )
    }

    /// The reaction at place `i` of message `r`, from 0, with how many sent
    /// it, outlined in the accent where the account did. The caller gives it
    /// its press.
    pub(super) fn reaction_pill(
        &self,
        p: u64,
        r: &TimelineRow,
        i: usize,
        reaction: &Reaction,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        let Reaction { count, own, .. } = reaction;
        let shown = self.reaction_of(p, reaction);
        div()
            .id(SharedString::from(format!("reaction-{p}-{}-{i}", r.key.0)))
            .debug_selector(|| format!("row-{p}-{}-reaction-{i}", r.key.0))
            .role(Role::Button)
            .aria_label(who_reacted::label(&shown.name, reaction))
            .tooltip(self.reaction_tip(p, r, i, reaction))
            .aria_toggled((*own).into())
            .aria_position_in_set(i + 1)
            .aria_size_of_set(r.reactions.len())
            .cursor_pointer()
            .h(scaled(21.))
            .px(scaled(8. - REACTION_PAD))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(5. - REACTION_PAD))
            .rounded(PILL)
            .border(OUTLINE)
            .stands_out(false)
            .text_size(scaled(REACTION_TEXT))
            .line_height(relative(REACTION_LINE))
            .map(|d| {
                if *own {
                    d.border_color(t.accent)
                        .bg(t.mention_highlight)
                        .shows(Token::MentionHighlight)
                } else {
                    d.border_color(t.divider)
                        .bg(t.surface_raised)
                        .shows(Token::SurfaceRaised)
                        .text_color(t.text_muted)
                        .hover(|d| d.border_color(t.border))
                }
            })
            .child(
                div()
                    .max_w(scaled(160.))
                    .px(scaled(REACTION_PAD))
                    .truncate()
                    .child(shown.drawn(REACTION_PICTURE)),
            )
            .child(div().font_family(fonts::code()).child(count.to_string()))
    }

    /// What can be done with a message, selected or pointed at. The buttons
    /// float over the row's head, before its notes and its time, which they
    /// neither cover nor take the pointer from (B216), so neither changes
    /// the row's height. Those of a message without a head float over the
    /// row above, which has `above` notes beside its text. Where they are
    /// `named` each has its key and its name; in a narrow panel, and
    /// otherwise, they are icons alone.
    fn render_row_buttons(
        &self,
        view: &'static str,
        (p, account): (u64, usize),
        (r, run): (&TimelineRow, Run),
        (named, above): (bool, Option<usize>),
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let row = r.key.0;
        let Some(as_) = self.row_buttons_as(p, r.key, named, above.is_none()) else {
            return div().into_any_element();
        };
        let named = matches!(as_, ButtonsAs::OnHead { named: true } | ButtonsAs::Above);
        // On the row itself they are beside its own notes alone.
        let above = above.map(|notes| if as_ == ButtonsAs::Above { notes } else { 0 });
        let pointed = Self::pointed_at(p, r.key, PointedAt::Buttons, cx);
        let wide = self.row_buttons(view, (p, account), r, named);
        let narrow = self.row_buttons(view, (p, account), r, false);
        let back = t.overlay;
        let edge = t.divider;
        // As wide as the marks drawn there, and drawn nowhere: the head's,
        // or those beside the text of this row and of the one above, since
        // the buttons reach into both. With a head or without they are as
        // wide as the readers' column at least, so that the buttons end in
        // one place on every message (B1770).
        let marks = match above {
            None => row_notes::marks_apart(run.late.into(), short_time(r, run)),
            Some(above) => {
                let own = self.beside_readers(p, r);
                row_notes::marks_apart(own.max(above), None)
            }
        };
        let marks = row_readers::beside(marks, above.is_some_and(|notes| notes > 0));
        container_query(move |size, window, _| {
            let buttons = if size.width < ROW_BUTTONS.to_pixels(window.rem_size()) {
                narrow
            } else {
                wide
            };
            div()
                .size_full()
                .flex()
                .flex_row()
                // With their keys they are higher than the line they are on.
                .map(|d| match as_ {
                    ButtonsAs::Above => d.items_end(),
                    _ => d.items_center(),
                })
                .justify_end()
                .gap(scaled(MARK_GAP))
                .child(
                    div()
                        .id(SharedString::from(format!("row-buttons-{p}-{row}")))
                        .debug_selector(|| format!("row-buttons-{p}-{row}"))
                        .block_mouse_except_scroll()
                        .on_hover(pointed)
                        .flex()
                        .flex_row()
                        .p(scaled(1.))
                        .rounded(RADIUS_CONTROL)
                        .border(OUTLINE)
                        .border_color(edge)
                        .bg(back)
                        .relative()
                        .child(crate::paint::overlay_mark())
                        .children(buttons),
                )
                .child(marks)
        })
        .absolute()
        // Their right edge is the head's.
        .top(as_.top(r.reply.is_some()))
        .left(scaled(16.))
        .right(scaled(FRAME_APART + frame_pad() + row_notes::LOCK_APART))
        .w_auto()
        .h(scaled(ButtonsAs::HIGH))
        .into_any_element()
    }

    /// The buttons of [`Self::render_row_buttons`], each with its key and its
    /// name where they are `named`.
    fn row_buttons(
        &self,
        view: &'static str,
        (p, account): (u64, usize),
        r: &TimelineRow,
        named: bool,
    ) -> Vec<AnyElement> {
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
                    format!("kyubi.panel.{view}.{p}.row.{row}.{name}"),
                    move |_, window, cx| {
                        cx.stop_propagation();
                        let all = [Some(selects(view, row)), act.action(cx)];
                        let all = all.into_iter().flatten().collect();
                        message_ticks::dispatch_alone(p, row, all, window, cx);
                    },
                )
                .cursor_pointer()
                .px(scaled(6.))
                .py(spaced(2.))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(5.))
                .rounded(RADIUS_SMALL)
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
        // A thread has no thread of its own (D1436).
        let in_room = view != super::threads::THREAD_VIEW;
        let mut buttons = vec![button("reply", "Reply", Icon::Reply, RowButton::Reply)];
        if in_room && threads {
            buttons.push(button(
                "open_thread",
                "Thread",
                Icon::Thread,
                RowButton::Thread,
            ));
        }
        buttons.push(button("react", "React", Icon::React, RowButton::React));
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
    pub(super) fn render_divider_row(&self, divider: Divider) -> AnyElement {
        let t = &self.tokens;
        let Some(text) = divider_text(divider) else {
            return div().into_any_element();
        };
        let rule = || div().flex_1().h(px(1.)).bg(t.divider);
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .px(scaled(14.))
            .py(spaced(7.))
            .font_family(fonts::code())
            .text_size(scaled(11.))
            .text_color(t.text_muted)
            .shows(Token::Divider)
            .child(rule())
            .child(div().shows(Token::TextMuted).child(text))
            .child(rule())
            .into_any_element()
    }
}

/// The action that selects message `row` of the focused panel, a `view`.
pub(super) fn selects(view: &str, row: u64) -> Box<dyn Action> {
    if view == super::threads::THREAD_VIEW {
        Box::new(super::threads::actions::SelectRow { row })
    } else {
        Box::new(accounts::SelectRow { row })
    }
}

/// What a rule between rows says; `None` where nothing is drawn: for the read
/// marker, and for a day this machine's calendar cannot name.
pub(super) fn divider_text(divider: Divider) -> Option<String> {
    match divider {
        Divider::Day(ms) => labels::day(ms),
        Divider::ReadMarker => None,
        Divider::Start => Some("The start of this room".to_owned()),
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

/// The place among the rows the panel draws of each row of a room, from 0,
/// and how many it draws: the rows the core's selection rests on (KS-35), a
/// module's and the fallback's included (D55).
pub(super) fn drawn_positions(stood: &[Stood]) -> (Vec<Option<usize>>, usize) {
    let mut drawn = 0;
    let places = stood
        .iter()
        .map(|row| {
            kyubi_core::key_pool::selectable(row.kind).then(|| {
                drawn += 1;
                drawn - 1
            })
        })
        .collect();
    (places, drawn)
}

/// The outline of what a coloured bar is the edge of.
#[derive(Clone, Copy)]
pub(super) enum EdgeLine {
    None,
    /// The bar stands inside it.
    Drawn,
    /// It is only drawn at times, and the bar lies over it.
    Clear,
}

/// The left edge of what [`account_edge`] puts its bar in.
#[derive(Clone, Copy)]
pub(super) struct RoundEdge {
    /// How round its corners are.
    pub corner: Corner,
    /// Whether the upper one is round.
    pub above: bool,
    /// Whether the lower one is.
    pub below: bool,
    /// Whether it goes on below the bar, as a panel's below its header.
    pub goes_on: bool,
    pub line: EdgeLine,
}

impl RoundEdge {
    /// The edge of a control or a row without an outline.
    pub(super) const CONTROL: Self = Self {
        corner: RADIUS_CONTROL,
        above: true,
        below: true,
        goes_on: false,
        line: EdgeLine::None,
    };
    /// That of a field.
    const FIELD: Self = Self {
        line: EdgeLine::Drawn,
        ..Self::CONTROL
    };
    /// That of a row in a list, which has an outline while the keys are on it.
    pub(super) const ROW: Self = Self {
        line: EdgeLine::Clear,
        ..Self::CONTROL
    };
}

/// A bar down the left `edge` of what it is put in, which is `relative`. It is
/// the edge of a sheet with the same corners, so it never stands out of them.
/// `name` is its debug selector.
pub(super) fn account_edge(
    colour: Hsla,
    width: f32,
    edge: RoundEdge,
    name: impl FnOnce() -> String,
) -> Div {
    let (line, radius) = match edge.line {
        EdgeLine::None => (px(0.), edge.corner.radius()),
        EdgeLine::Drawn => (px(0.), edge.corner.inside_outline()),
        EdgeLine::Clear => (FOCUS.thick(), edge.corner.radius()),
    };
    let wide = rems(radius.0 * 2.);
    div()
        .absolute()
        .left(-line)
        .top(-line)
        .bottom(-line)
        .w(scaled(width))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                // GPUI makes no corner rounder than half of an element's
                // shorter side.
                .w(wide)
                .min_w_full()
                .when(edge.goes_on, |d| d.min_h(wide))
                .when(edge.above, |d| d.rounded_tl(radius))
                .when(edge.below, |d| d.rounded_bl(radius))
                .bg(colour)
                .debug_selector(name),
        )
}

/// Where a message's buttons are drawn, and whether they name their keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonsAs {
    /// On the line of the sender's name, clear of the message's words.
    OnHead { named: bool },
    /// For a message without a head (D264), which has no such line, while
    /// the keys are used: with their names, over the row above, so that the
    /// selected message's words can be read.
    Above,
    /// For such a message while the pointer is used: over the end of its
    /// first line. They cover the row's whole height, so the pointer gets
    /// to them without crossing another row, whose own buttons would take
    /// their place (B710).
    OnLine,
}

impl ButtonsAs {
    /// How high the buttons are.
    const HIGH: f32 = 22.;

    /// How high they are where they name their keys.
    const NAMED_HIGH: f32 = 29.;

    /// Where they start below the row's top: in the middle of the line they
    /// are on, under what the message `replies` to (D693), or right over the
    /// message's box.
    fn top(self, replies: bool) -> gpui::Rems {
        let card = shape::message_cards();
        let middle = |line: f32| scaled((line - Self::HIGH) / 2.);
        let head = matches!(self, Self::OnHead { .. });
        // What lies between the row's top and that of its box.
        let over = match card {
            Some(gap) => scaled(gap / 2.),
            None => spaced(if head { 1. } else { 0. }),
        };
        match self {
            Self::Above => over - scaled(Self::HIGH),
            Self::OnHead { .. } | Self::OnLine => {
                let line = if head {
                    head_line::LINE
                } else {
                    TEXT * BODY_LINE
                };
                let quote = scaled(if replies { QUOTE_APART } else { 0. });
                // Those that name their keys are higher than the gap under
                // the quote leaves room for, and cover none of it.
                let named = matches!(self, Self::OnHead { named: true });
                let under = if replies && named {
                    (Self::NAMED_HIGH - line) / 2. - ROW_GAP
                } else {
                    0.
                };
                over + spaced(row_pad(head)) + quote + middle(line) + scaled(under)
            }
        }
    }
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
            Self::React => Box::new(accounts::PickReaction),
            Self::Source => Box::new(accounts::ViewSource),
            Self::Save => Box::new(super::media::actions::Save::default()),
        })
    }
}
