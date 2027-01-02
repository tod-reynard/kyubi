// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the thread panel and the thread list are drawn
//! ([ui-and-keyboard.md, Threads](../../../../docs/ui-and-keyboard.md#threads),
//! D260); their state, their actions and their rows are `threads.rs`'s.
//!
//! Each has a head: what it shows at the left, and at the right the buttons
//! of the threads module's actions, so that everything its keys do works by
//! mouse. It is in the panel's header where the panel has one, and otherwise
//! a strip as high as the member list's (D612). The module registers those
//! actions, so a button is made from the action's name and is left out where
//! the module is not there.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, Context, Div, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement, Styled as _, Window, div,
    list, px,
};
use gpui_base::ElementExt as _;
use kyubi_core::layout::PanelId;
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::room_sidebar::SidebarList;
use kyubi_core::thread_rules::{self, Subscription, ThreadFilter};
use kyubi_matrix::account::rows::{Person, RoomKey};
use kyubi_matrix::account::threads::{ThreadEntry, ThreadKey, subscription_name};

use super::badges::Badged as _;
use super::context_menu::HasMenu as _;
use super::context_menu::actions::Subject;
use super::identity::Element;
use super::labels;
use super::navigator_view::id_text;
use super::people::{label_of, plain_name};
use super::questions::module_action;
use super::room_sidebar::THREADS_WIDTH;
use super::thread_rows::replies_text;
use super::threads::{
    THREAD_LIST_VIEW, THREAD_VIEW, actions, badge_text, paging_name, room_badge_text, wants_reading,
};
use super::timeline_view::{ComposerPlace, ROW_ABOUT, RoundEdge, account_edge};
use super::whole_time;
use super::{PanelKind, Workspace};
use crate::a11y::{self, Pressable as _};
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::scroll::{list_scroll_bar, scrolled};
use crate::theme::{OUTLINE, RADIUS_CONTROL, fonts, scaled, spaced};

/// The height of the strip under a thread view's header, the member
/// list's.
const STRIP: f32 = 34.;
/// The size of a thread's avatar in the list, its root's sender.
const ENTRY_AVATAR: f32 = 28.;

/// What the head of a thread view says, and the buttons at its right.
pub(super) struct Head {
    pub(super) what: AnyElement,
    pub(super) buttons: Vec<AnyElement>,
}

/// What a listed thread's entry is called in the accessibility tree,
/// without a user ID (D92); `open` says that a thread panel shows it.
pub(super) fn entry_label(e: &ThreadEntry, setting: RoomMentions, open: bool) -> String {
    let mut label = format!(
        "{}: {}, {}, {}",
        label_of(&e.root),
        plain_name(&e.root_body),
        replies_text(e.replies),
        badge_text(thread_rules::thread_badge(e.info.facts(setting)))
    );
    if thread_rules::subscription_offered(e.info.subscription) {
        label.push_str(", ");
        label.push_str(subscription_name(e.info.subscription));
    }
    if open {
        label.push_str(", open");
    }
    label
}

impl Workspace {
    /// The strip under a thread view's header: the account it is seen
    /// through, where no header beside it says that already, `what`, and
    /// `buttons` at the right.
    fn thread_strip(
        &self,
        account: Option<usize>,
        what: impl gpui::IntoElement,
        buttons: Vec<AnyElement>,
    ) -> Div {
        div()
            .flex_none()
            .h(scaled(STRIP))
            .pl(scaled(12.))
            .pr(scaled(5.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .border_b(OUTLINE)
            .border_color(self.tokens.divider)
            .text_size(scaled(12.5))
            .children(account.map(|a| self.account_face(a, 16.)))
            .child(what)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(3.))
                    .children(buttons),
            )
    }

    /// A strip's button that says what it does in a word, drawn as chosen
    /// while `on`.
    pub(super) fn strip_button(
        &self,
        id: String,
        text: &'static str,
        label: &'static str,
        on: bool,
        panel: u64,
        action: Box<dyn Action>,
    ) -> gpui::Stateful<Div> {
        let t = &self.tokens;
        let tip = self.badge_tip(
            super::key_tip::Words::say(label),
            Some(panel),
            action.boxed_clone(),
        );
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(label)
            .debug_selector(|| id.clone())
            .pressable(id, a11y::click_handler(Some(panel), action))
            .key_tipped(tip)
            .cursor_pointer()
            .flex_none()
            .px(scaled(8.))
            .py(spaced(3.))
            .rounded(RADIUS_CONTROL)
            .text_size(scaled(12.))
            .text_color(if on { t.text } else { t.text_muted })
            .when(on, |d| d.bg(t.selection))
            .when(!on, |d| d.hover(|d| d.bg(t.hover)))
            .child(text)
    }

    /// Draws a thread panel: a strip with its root and its buttons, its
    /// rows, and its composer, which is the timeline's.
    pub(super) fn render_thread(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        self.ready_quick_reactions((account, room), Some(&thread), cx);
        let room_name = model.room_name(room);
        // The list holds one item for each row of the thread's mirror,
        // drawn or not, and draws each by its place, as a timeline panel's
        // does. The rows' places among those the selection rests on, for the
        // feed's set positions, are counted once a frame.
        let modules = super::row_actions::modules_or_none(cx);
        let positions = Rc::new(self.thread_positions(account, room, thread, &modules, cx));
        let awaited = (positions.1 == 0)
            .then(|| self.say_awaited(p, model.state, "Loading the thread\u{2026}"))
            .flatten();
        let runs = Rc::new(self.threads.runs(p, &positions.0, &self.arrived));
        let rows = self.threads.list_of(p).cloned().map(|state| {
            list(
                state,
                cx.processor(move |this: &mut Self, ix: usize, _window, cx| {
                    let row = this.render_thread_row(
                        panel,
                        (account, room, thread),
                        ix,
                        &modules,
                        (&positions, &runs),
                        cx,
                    );
                    this.threads.drawn_row(p, ix, row)
                }),
            )
            // The feed's column gives the list the height left over.
            .flex_1()
            .w_full()
        });
        // The confirmation `writing.composer.confirm_send` asks for, naming the
        // account the reply goes out as, or the one for a reply to a pooled
        // root, which names the account whose keys decrypted it (D46).
        let asked = |reader| {
            self.thread_send_waiting(reader, panel)
                .map(|(_, text)| text)
        };
        let send_confirm = asked(Reader::Eye)
            .zip(asked(Reader::Tree))
            .map(|(drawn, label)| {
                let id = format!("kyubi.panel.{THREAD_VIEW}.{p}.send_confirm");
                let text = crate::accounts::Text { drawn, label };
                div().flex_none().px(scaled(14.)).child(self.ask_send(
                    p,
                    &id,
                    text,
                    model,
                    self.thread_waiting_bot(panel),
                ))
            })
            .or_else(|| {
                let id = format!("kyubi.panel.{THREAD_VIEW}.{p}.send_confirm");
                let long = self.render_long_ask(p, &id)?;
                Some(div().flex_none().px(scaled(14.)).child(long))
            });
        let composer = self
            .threads
            .composer(p)
            .map(|state| self.render_composer(ComposerPlace::Thread, p, account, room, state, cx));
        div()
            .flex()
            .flex_col()
            .size_full()
            .children(self.view_strip(panel, cx))
            .child(
                div()
                    .id(SharedString::from(format!("thread-rows-{p}")))
                    .role(Role::Feed)
                    .aria_label(format!("Replies in the thread in {room_name}"))
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_grow(1.)
                    .min_h_0()
                    .text_color(t.text)
                    .children(rows)
                    .children(awaited)
                    .children(
                        self.threads
                            .list_of(p)
                            .map(|l| list_scroll_bar(l, px(ROW_ABOUT))),
                    )
                    // A selection stays in its list (D207).
                    .contain_text_selection("text"),
            )
            .children(send_confirm)
            .children(
                self.render_identity(p)
                    .into_iter()
                    .chain(self.render_held(p))
                    .chain(self.render_deletion(p))
                    .chain(self.render_row_confirm(p, THREAD_VIEW, model))
                    .map(|asked| div().flex_none().px(scaled(14.)).child(asked)),
            )
            .children(self.render_who_reacted(panel))
            .children(self.render_emoji_card(panel))
            .children(self.render_links_card(panel, cx))
            .children(self.render_readers(panel, cx))
            // One taller than the panel scrolls, as in a timeline.
            .children(self.render_review(p, model, cx).map(|review| {
                scrolled(
                    format!("asked-{p}-scroll"),
                    div().min_h_0(),
                    div()
                        .id(SharedString::from(format!("asked-{p}")))
                        .flex()
                        .flex_col()
                        .px(scaled(14.))
                        .child(review),
                )
            }))
            .children(self.render_emoji_picker(p, false))
            .child(
                // One taller than the panel scrolls, so its answers and the
                // composer stay in reach.
                scrolled(
                    format!("thread-asked-{p}-scroll"),
                    div().min_h_0(),
                    div()
                        .id(SharedString::from(format!("thread-asked-{p}")))
                        .flex()
                        .flex_col()
                        .px(scaled(14.))
                        .children(self.render_link_ask(p, false))
                        .children(self.render_leaving(p, THREAD_VIEW))
                        .children(self.render_acting(p, THREAD_VIEW, cx))
                        .children(self.render_deleting(p, THREAD_VIEW, cx))
                        .children(self.render_knock(p, THREAD_VIEW))
                        .children(self.render_sharing(p, THREAD_VIEW))
                        .children(self.render_invite(p, THREAD_VIEW, cx))
                        .children(self.render_report(p, &room_name))
                        .children(self.render_button_form(p, cx))
                        .children(
                            self.messages_at(panel)
                                .and_then(|at| self.render_message_text(at)),
                        )
                        .children(self.render_own_words(p, cx)),
                ),
            )
            .children(
                // As wide as the composer they ask for.
                self.render_rooms_question(p, THREAD_VIEW)
                    .into_iter()
                    .chain(self.render_paste_ask(THREAD_VIEW, panel))
                    .map(|asked| div().flex_none().px(scaled(14.)).child(asked)),
            )
            .children(if self.is_out_of(panel) {
                self.render_put_out(THREAD_VIEW, panel)
            } else if self.reads_only(panel) {
                Some(self.render_read_only(THREAD_VIEW, p, account))
            } else {
                composer
            })
            .map(|d| self.takes_files(d, panel, cx))
            .into_any_element()
    }

    /// What the head of thread view `panel` says and its buttons: a thread
    /// panel's, or a thread list's, which a timeline may have at its side.
    /// None for any other panel.
    pub(super) fn thread_head(&self, panel: PanelId, cx: &App) -> Option<Head> {
        let p = panel.raw();
        if let PanelKind::Thread(account, room, thread) = self.panel_kind(panel) {
            self.one_threads_head(p, account, room, thread, cx)
        } else {
            let (account, room) = self.thread_list_of(panel)?;
            self.thread_lists_head(p, account, room, cx)
        }
    }

    /// The strip over a thread view's content, where no header of its own
    /// says the same: under a tab bar, and at a timeline's side. While
    /// messages of a thread are ticked, their bar takes its place.
    fn view_strip(&self, panel: PanelId, cx: &App) -> Option<AnyElement> {
        if self.is_headed(panel) {
            return None;
        }
        if let Some(bar) = self.thread_bar(panel) {
            return Some(bar);
        }
        let head = self.thread_head(panel, cx)?;
        // The timeline's header says which account it is beside.
        let own = (!self.threads_shown(panel.raw()))
            .then(|| self.panel_account(panel))
            .flatten();
        Some(
            self.thread_strip(own, head.what, head.buttons)
                .into_any_element(),
        )
    }

    /// The bar of the messages ticked in thread panel `panel`, as a room's
    /// header has it; none while nothing is ticked there.
    pub(super) fn thread_bar(&self, panel: PanelId) -> Option<AnyElement> {
        let at = self.messages_at(panel)?;
        at.thread?;
        self.render_messages_bar(at)
    }

    /// A thread panel's head: whose message the thread is under and how it
    /// begins, what is unread in it, and its buttons.
    fn one_threads_head(
        &self,
        p: u64,
        account: usize,
        room: RoomKey,
        thread: ThreadKey,
        cx: &App,
    ) -> Option<Head> {
        let t = &self.tokens;
        let model = self.accounts.get(account)?;
        let room_name = model.room_name(room);
        let root = self.threads.root(account, room, thread);
        let info = self
            .threads
            .info(account, room, thread)
            .map(|(_, info)| *info);
        let badge = info.map(|i| thread_rules::thread_badge(i.facts(model.room_mentions(room))));
        let subscription = info
            .map(|i| i.subscription)
            .filter(|s| thread_rules::subscription_offered(*s));
        let status = {
            let mut parts = Vec::new();
            parts.extend(badge.map(badge_text));
            parts.extend(subscription.map(|s| format!("subscription: {}", subscription_name(s))));
            parts.join(", ")
        };
        let label = match root {
            Some((sender, text)) => {
                format!(
                    "Thread in {room_name}: {}, {}",
                    label_of(sender),
                    plain_name(text)
                )
            }
            None => format!("Thread in {room_name}"),
        };
        let headed = self.panel_numbered(p).is_some_and(|id| self.is_headed(id));
        let what = div()
            .id(SharedString::from(format!("thread-header-{p}")))
            .debug_selector(|| format!("thread-header-{p}"))
            .role(Role::Heading)
            .aria_label(format!("{label}, as {}", model.label))
            .accessibility_id(format!("kyubi.panel.{THREAD_VIEW}.{p}.header"))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .map(|d| match root {
                // Its writer is on the thread's first message, right below.
                Some((_, text)) if !text.trim().is_empty() => d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(t.text_muted)
                        .child(crate::emoji::text(plain_name(text))),
                ),
                Some((sender, _)) => d.child(self.writer_name(sender).flex_shrink(1.)),
                // The header says so already where there is one.
                None if headed => d,
                None => d.child(div().text_color(t.text_muted).child("Thread")),
            });
        // Always in the accessibility tree, drawn only when something is
        // unread.
        let unread = div()
            .id(SharedString::from(format!("thread-status-{p}")))
            .role(Role::Status)
            .aria_label(if status.is_empty() {
                "No facts yet".to_owned()
            } else {
                status
            })
            .accessibility_id(format!("kyubi.panel.{THREAD_VIEW}.{p}.badge"))
            .flex_none()
            .children(badge.filter(|b| wants_reading(*b)).map(|b| {
                let called = self.is_called((account, room), b.count, b.mentions);
                self.unread_pill(b.count, called, None)
            }));
        let id = |name: &str| format!("kyubi.panel.{THREAD_VIEW}.{p}.{name}");
        let press = |name: &str, which, label, action: &str| {
            module_action(action, cx).map(|action| {
                self.icon_button(id(name), which, label, false, Some(p), action)
                    .into_any_element()
            })
        };
        let follow = subscription.and_then(|s| {
            let followed = s == Subscription::Subscribed;
            let (text, label) = if followed {
                ("Following", "Stop following the thread")
            } else {
                ("Follow", "Follow the thread")
            };
            module_action("threads::ToggleSubscription", cx).map(|action| {
                self.strip_button(id("follow"), text, label, followed, p, action)
                    .aria_toggled(followed.into())
                    .into_any_element()
            })
        });
        let read = badge
            .filter(|b| wants_reading(*b))
            .and_then(|_| press("read", Icon::Check, "Mark as read", "threads::MarkRead"));
        let buttons = [
            Some(unread.into_any_element()),
            read,
            follow,
            press(
                "threads",
                Icon::Thread,
                "All threads of the room",
                "threads::FocusList",
            ),
            press("room", Icon::Chat, "Show the room", "threads::FocusParent"),
        ];
        Some(Head {
            what: what.into_any_element(),
            buttons: buttons.into_iter().flatten().collect(),
        })
    }

    /// A person's display name in their colour, or their user ID in the
    /// monospace face where they have none, cut off where it does not fit.
    fn writer_name(&self, person: &Person) -> Div {
        let colour = self
            .identity(Element::TimelineNames, person.face.seed)
            .unwrap_or(self.tokens.text);
        let named = person.id.is_some();
        div()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colour)
            .when(!named, |d| {
                d.font_family(fonts::code()).text_size(scaled(11.))
            })
            .child(if named {
                crate::emoji::text(plain_name(&person.name))
            } else {
                id_text(person.name.clone(), &[person.name.as_str()])
            })
    }

    /// What the `accessibility_id`s of the thread list panel `panel` shows
    /// start with: a thread list's own, or a timeline's with its part.
    pub(super) fn threads_id(&self, panel: u64) -> String {
        if self.threads_shown(panel) {
            format!("kyubi.panel.timeline.{panel}.{THREAD_LIST_VIEW}")
        } else {
            format!("kyubi.panel.{THREAD_LIST_VIEW}.{panel}")
        }
    }

    /// The threads at the side of timeline panel `panel`: the thread list,
    /// whose keys work here while it has the panel's.
    pub(super) fn render_thread_sidebar(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let p = panel.raw();
        let Some(focus) = self.sidebar_focus(p) else {
            return div().into_any_element();
        };
        self.sidebar_box(
            panel,
            format!("threads-{p}-sidebar"),
            THREADS_WIDTH,
            focus,
            cx,
        )
        .role(Role::Complementary)
        .aria_label("Threads")
        .accessibility_id(self.threads_id(p))
        .key_context("Navigation ThreadList ThreadsSidebar")
        .child(self.render_thread_list(panel, account, room, cx))
        .into_any_element()
    }

    /// Draws a thread list: its strip with the filter, and one entry per
    /// thread its filter shows, newest activity first as the actor orders
    /// them.
    pub(super) fn render_thread_list(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        let room_name = model.room_name(room);
        let entries = self.shown_entries(p, account, room);
        let selected = self.threads.selected_entry(p);
        let filter = self.threads.filter(p);
        let paging = self
            .threads
            .list(account, room)
            .map_or("loading", paging_name);
        let count = entries.len();
        let rows: Vec<AnyElement> = entries
            .iter()
            .enumerate()
            .map(|(at, e)| {
                self.render_thread_entry(
                    panel,
                    (account, room),
                    e,
                    (at, count),
                    selected == Some(e.thread),
                    cx,
                )
            })
            .collect();
        let note = match (paging, filter) {
            ("failed", _) => Some("The threads could not be read"),
            ("loading", _) if count == 0 => Some("Reading the threads"),
            (_, ThreadFilter::All) if count == 0 => Some("No threads in this room yet"),
            (_, ThreadFilter::Mine) if count == 0 => {
                Some("No thread here that you started, answered or follow")
            }
            _ => None,
        };
        let more = (paging == "more")
            .then(|| module_action("threads::LoadMore", cx))
            .flatten()
            .map(|action| {
                div()
                    .flex()
                    .justify_center()
                    .py(spaced(6.))
                    .child(self.strip_button(
                        format!("{}.more", self.threads_id(p)),
                        "Show older threads",
                        "Show older threads",
                        false,
                        p,
                        action,
                    ))
            });
        div()
            .flex()
            .flex_col()
            .size_full()
            .children(self.view_strip(panel, cx))
            .children(note.map(|text| {
                div()
                    .flex_none()
                    .px(scaled(12.))
                    .py(spaced(8.))
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(text)
            }))
            .child(
                scrolled(
                    format!("thread-list-scroll-{p}"),
                    div().flex_1().min_h_0(),
                    div()
                        .id(SharedString::from(format!("thread-list-entries-{p}")))
                        .role(Role::List)
                        .aria_label(format!("Threads of {room_name}"))
                        .flex()
                        .flex_col()
                        .pt(spaced(4.))
                        .children(rows)
                        .children(more),
                )
                .follow(entries.iter().position(|e| selected == Some(e.thread))),
            )
            .into_any_element()
    }

    /// A thread list's head: how many threads it shows, what is unread in
    /// the room, and the filter's two answers.
    fn thread_lists_head(&self, p: u64, account: usize, room: RoomKey, cx: &App) -> Option<Head> {
        let t = &self.tokens;
        let model = self.accounts.get(account)?;
        let count = self.shown_entries(p, account, room).len();
        let list = self.threads.list(account, room);
        let badge = list.map(|list| list.room_badge(self.room_mentions(account, room)));
        let filter = self.threads.filter(p);
        let filter_text = match filter {
            ThreadFilter::All => "Showing every thread",
            ThreadFilter::Mine => "Showing your threads",
        };
        let headed =
            !self.threads_shown(p) && self.panel_numbered(p).is_some_and(|id| self.is_headed(id));
        let what = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .child(
                div()
                    .id(SharedString::from(format!("thread-list-header-{p}")))
                    .role(Role::Heading)
                    .aria_label(format!(
                        "Threads of {}, as {}",
                        model.room_name(room),
                        model.label
                    ))
                    .font_weight(FontWeight::SEMIBOLD)
                    // The header's title says so already where there is one.
                    .when(!headed, |d| d.child("Threads")),
            )
            .child(
                div()
                    .id(SharedString::from(format!("thread-list-badge-{p}")))
                    .debug_selector(|| format!("thread-list-badge-{p}"))
                    .role(Role::Status)
                    .aria_label(format!(
                        "Room: {}; {filter_text}; {}",
                        badge.map_or_else(|| "not loaded".to_owned(), room_badge_text),
                        list.map_or("loading", paging_name),
                    ))
                    .accessibility_id(format!("{}.filter", self.threads_id(p)))
                    .text_color(t.text_muted)
                    .child(count.to_string()),
            );
        // The one action turns the filter over, so the answer in force is
        // drawn as chosen and pressing it does nothing.
        let answer = |which: ThreadFilter, name: &str, text, label| {
            let action = module_action("threads::ToggleFilter", cx)?;
            let on = filter == which;
            let id = format!("{}.{name}", self.threads_id(p));
            Some(if on {
                self.chosen_answer(id, text, label).into_any_element()
            } else {
                self.strip_button(id, text, label, false, p, action)
                    .into_any_element()
            })
        };
        let close = self
            .threads_shown(p)
            .then(|| module_action("threads::ToggleList", cx))
            .flatten()
            .map(|action| {
                self.icon_button(
                    format!("{}.close", self.threads_id(p)),
                    Icon::Close,
                    "Hide the threads",
                    false,
                    Some(p),
                    action,
                )
                .into_any_element()
            });
        let buttons = [
            answer(ThreadFilter::All, "all", "All", "Every thread"),
            answer(
                ThreadFilter::Mine,
                "mine",
                "Mine",
                "Threads you started, answered or follow",
            ),
            close,
        ];
        Some(Head {
            what: what.into_any_element(),
            buttons: buttons.into_iter().flatten().collect(),
        })
    }

    /// The answer of a strip's choice that is in force: drawn as
    /// [`Self::strip_button`] draws a chosen one, and pressed for nothing.
    fn chosen_answer(&self, id: String, text: &'static str, label: &'static str) -> Div {
        let t = &self.tokens;
        div().child(
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::Button)
                .aria_label(label)
                .aria_toggled(true.into())
                .pressable(id, |_, _, _| {})
                .px(scaled(8.))
                .py(spaced(3.))
                .rounded(RADIUS_CONTROL)
                .text_size(scaled(12.))
                .text_color(t.text)
                .bg(t.selection)
                .child(text),
        )
    }

    /// One thread of the list: its root's sender and text, how many
    /// replies it has with the latest, when it was last active, and what is
    /// unread in it. A click opens it, as `enter` does the selected one;
    /// the accessibility tree's press selects it, as every list's does.
    fn render_thread_entry(
        &self,
        panel: PanelId,
        (account, room): (usize, RoomKey),
        e: &ThreadEntry,
        (at, count): (usize, usize),
        selected: bool,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let setting = self.room_mentions(account, room);
        let badge = thread_rules::thread_badge(e.info.facts(setting));
        let key = e.thread.0;
        let select = Box::new(actions::Select { thread: key });
        let (me, thread) = (cx.weak_entity(), e.thread);
        let unread = wants_reading(badge);
        let open = self.thread_is_open(account, room, thread);
        // At a timeline's side it is chosen in only while it has the keys.
        let held = !self.threads_shown(p) || self.active_list(p) == Some(SidebarList::Threads);
        let id = format!("{}.entry.{key}", self.threads_id(p));
        let head = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(self.writer_name(&e.root).flex_1().text_size(scaled(12.5)))
            .children(labels::lately(e.last_activity).map(|time| {
                let drawn = div()
                    .flex_none()
                    .font_family(fonts::code())
                    .text_size(scaled(10.5))
                    .text_color(t.text_muted)
                    .child(time);
                let at = Some(e.last_activity);
                whole_time::timed(drawn, format!("{id}-time"), "Last message", at)
            }))
            .when(unread, |d| {
                d.child(self.unread_pill(
                    badge.count,
                    self.is_called((account, room), badge.count, badge.mentions),
                    None,
                ))
            });
        let foot = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(5.))
            .text_size(scaled(11.5))
            .text_color(t.link)
            .child(icon(Icon::Thread, 11.).text_color(t.link))
            .child(replies_text(e.replies));
        let latest = e.latest.as_ref().map(|latest| {
            let id = format!("thread-entry-{p}-{key}");
            self.latest_line((account, room), latest, &id)
                .text_size(scaled(11.5))
                .text_color(t.text_muted)
        });
        div()
            .id(SharedString::from(format!("thread-entry-{p}-{key}")))
            .role(Role::ListItem)
            .aria_label(entry_label(e, setting, open))
            .aria_selected(selected)
            .when(
                selected && held,
                StatefulInteractiveElement::aria_active_descendant,
            )
            .aria_position_in_set(at + 1)
            .aria_size_of_set(count)
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                a11y::select_handler(Some(p), select),
            )
            .pressable(
                id,
                // Hint mode presses from inside an update of the workspace,
                // so the press waits for its end.
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    cx.stop_propagation();
                    let me = me.clone();
                    window.defer(cx, move |window, cx| {
                        let _gone =
                            me.update(cx, |ws, cx| ws.press_thread(panel, thread, window, cx));
                    });
                },
            )
            .menu_of(Subject::Thread {
                panel: p,
                thread: key,
            })
            .debug_selector(|| format!("thread-entry-{p}-{key}"))
            .cursor_pointer()
            .flex_none()
            .mx(scaled(6.))
            .px(scaled(6.))
            .py(spaced(6.))
            .flex()
            .flex_row()
            .gap(scaled(9.))
            .rounded(RADIUS_CONTROL)
            .relative()
            .when(selected && held, |d| d.bg(t.selection))
            .when(!(selected && held), |d| {
                d.when(open, |d| d.bg(t.hover)).hover(|d| d.bg(t.hover))
            })
            .when(open, |d| {
                d.child(account_edge(t.accent, 2.5, RoundEdge::CONTROL, || {
                    format!("thread-entry-{p}-{key}-edge")
                }))
            })
            .child(self.sender_face(account, room, e.root.face, &e.root.name, ENTRY_AVATAR))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(scaled(2.))
                    .child(head)
                    .child(
                        div()
                            .line_clamp(2)
                            .text_size(scaled(12.5))
                            .when(!unread, |d| d.text_color(t.text))
                            .when(unread, |d| d.font_weight(FontWeight::MEDIUM))
                            .child(crate::emoji::text(plain_name(&e.root_body))),
                    )
                    .child(foot)
                    .children(latest),
            )
            .into_any_element()
    }
}
