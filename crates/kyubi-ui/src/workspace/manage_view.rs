// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `manage.rs` draws: the Manage view of a room or a space
//! ([D471](../../../../docs/architecture.md#decision-records)).
//!
//! Someone who may change nothing reads the same view without its controls,
//! and is told who could.

use std::collections::BTreeSet;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Div, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, div,
};
use gpui_base::input::{Input, Textarea};
use kyubi_core::addresses::Stands;
use kyubi_core::layout::PanelId;
use kyubi_core::moderation::EditRefusal;
use kyubi_matrix::account::room_admin::{EditKind, LevelName, MemberServer, Question, RoomAdmin};
use kyubi_matrix::account::rows::RoomKey;

use super::acting::counted;
use super::identity::Element;
use super::manage::{
    Half, Line, MANAGE_VIEW, PanelState, Saving, Section, Stage, actions, level_known, level_now,
    level_text, taken_off, warning_text, who_has,
};
use super::navigator_view::id_text;
use super::questions::Answer;
use super::timeline_view::click_all;
use super::upgrade;
use super::{Workspace, id_draw};
use crate::a11y::{self, Pressable as _};
use crate::assets::Icon;
use crate::scroll::scrolled;
use crate::theme::{MARK, OUTLINE, OnPage as _, RADIUS_CONTROL, fonts, scaled, spaced};

/// How wide the words of a setting run before its control, in design pixels.
const LABEL_COLUMN: f32 = 320.;

/// The same for a server's name, which may be long.
const SERVER_COLUMN: f32 = 480.;

/// How many names a question lists before it counts the rest.
const NAMED: usize = 8;

/// How the values of a line are drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    /// To choose from, side by side.
    Row,
    /// To choose from, under each other: each is a sentence.
    Listed,
    /// As [`Self::Listed`], but only to read.
    Shown,
}

/// `names` in a sentence, the ones past [`NAMED`] counted.
fn listed(names: &[String]) -> String {
    let shown = names.iter().take(NAMED).cloned().collect::<Vec<_>>();
    match names.len().saturating_sub(NAMED) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// The name of a line that every such line has.
fn line_label(line: &Line, space: bool) -> String {
    match line {
        Line::Picture => "Picture".to_owned(),
        Line::Name => "Name".to_owned(),
        Line::Topic => "Topic".to_owned(),
        Line::Encrypt => "Encrypt messages".to_owned(),
        Line::EncryptState => "Encrypt the name and topic too".to_owned(),
        Line::Version => "Version".to_owned(),
        Line::Join => "Who can join".to_owned(),
        Line::History if space => "Who can see the space's rooms".to_owned(),
        Line::History => "Who can read earlier messages".to_owned(),
        Line::Listed => "Show in the server's public list".to_owned(),
        Line::NewAddress => "New address".to_owned(),
        Line::Address(_) => "Address".to_owned(),
        Line::Level(name) => level_text(name),
        Line::NewEntry => "Server or pattern".to_owned(),
        Line::Server(_) => "Server".to_owned(),
        Line::Entry(Half::Allow, _) => "Let in".to_owned(),
        Line::Entry(Half::Deny, _) => "Shut out".to_owned(),
        Line::IpLiterals => "Let in servers that have only an IP address".to_owned(),
        Line::Rooms => "Do the same in the rooms of this space".to_owned(),
    }
}

impl Workspace {
    /// The Manage view of (account, room).
    pub(super) fn render_manage(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let p = panel.raw();
        let base = format!("kyubi.panel.{MANAGE_VIEW}.{p}");
        let column = div().flex().flex_col().flex_grow(1.).min_h_0();
        if let Some(history) = self.manage.history(p) {
            return column
                .child(self.render_manage_head(p, &base, account, room))
                .children(self.render_history(p, history, (account, room), cx))
                // Of the way to an entry.
                .children(
                    self.render_link_ask(p, false)
                        .map(|ask| div().flex_none().px(scaled(14.)).child(ask)),
                )
                .into_any_element();
        }
        let (Some(state), Some(admin)) = (self.manage.panel(p), self.admin_of(account, room))
        else {
            let text = match self.admin_failed(account, room) {
                Some(failure) => format!("These settings could not be read: {failure}."),
                None => "Reading\u{2026}".to_owned(),
            };
            return column
                .child(self.render_manage_head(p, &base, account, room))
                .child(
                    div()
                        .id(SharedString::from(format!("manage-{p}-state")))
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .accessibility_id(format!("{base}.state"))
                        .p(scaled(12.))
                        .text_size(scaled(12.5))
                        .text_color(self.tokens.text_muted)
                        .child(text),
                )
                .into_any_element();
        };
        let mut children: Vec<AnyElement> = Vec::new();
        let mut selected = None;
        let mut lead = None;
        let mut before = None;
        let mut heading = None;
        for (at, line) in self.manage_lines(p).iter().enumerate() {
            let section = line.section();
            if before == Some(Section::Addresses) && section != Section::Addresses {
                children.extend(self.more_note(state.unlisted.addresses));
            }
            if before != Some(section) {
                if state.led && at == state.selected {
                    lead = Some(children.len());
                }
                children.push(self.render_section(p, &base, admin, room, section));
                before = Some(section);
            }
            let over = match line {
                Line::Entry(half, _) => Some(*half),
                Line::Server(_) => None,
                _ => heading,
            };
            let first_server = matches!(line, Line::Server(_))
                && !matches!(
                    self.manage_lines(p).get(at.wrapping_sub(1)),
                    Some(Line::Server(_))
                );
            if first_server {
                children.push(self.sub_heading("Servers with people here"));
            } else if over != heading
                && let Some(half) = over
            {
                children.push(self.sub_heading(match half {
                    Half::Deny => "Shut out",
                    Half::Allow => "Let in",
                }));
            }
            heading = over;
            if at == state.selected {
                selected = Some(children.len());
            }
            children.push(self.render_manage_line(p, &base, state, admin, room, (at, line), cx));
        }
        children.extend(self.more_note(state.unlisted.servers));
        let name = self
            .accounts
            .get(account)
            .map_or_else(String::new, |model| model.room_name(room));
        let area = div()
            .id(SharedString::from(format!("manage-{p}-lines")))
            .role(Role::List)
            .aria_label(format!("What {name} is set to"))
            .accessibility_id(format!("{base}.list"))
            .flex()
            .flex_col()
            .px(scaled(6.))
            .pb(spaced(16.))
            .children(children);
        let foot = self.render_manage_foot(p, &base, state, cx);
        column
            .child(self.render_manage_head(p, &base, account, room))
            .child(
                scrolled(
                    format!("manage-{p}-scroll"),
                    div().flex_grow(1.).min_h_0(),
                    area,
                )
                .track(&state.scroll)
                .follow(selected)
                .lead(lead)
                .turn(self.manage_count(p, cx)),
            )
            .children(foot)
            // Of a link in the topic.
            .children(
                self.render_link_ask(p, false)
                    .map(|ask| div().flex_none().px(scaled(14.)).child(ask)),
            )
            .into_any_element()
    }

    /// The line at the top: whose settings these are, who sees them, and
    /// where the private ones are.
    fn render_manage_head(&self, p: u64, base: &str, account: usize, room: RoomKey) -> Div {
        let t = &self.tokens;
        let model = self.accounts.get(account);
        let name = model.map_or_else(String::new, |model| model.room_name(room));
        let space = model
            .and_then(|model| Self::timeline_entry(model, room))
            .is_some_and(|entry| entry.space);
        let face = self.child_face(account, room);
        let what = if space { "space" } else { "room" };
        let about = format!(
            "Everyone in this {what} can see what is set here. What Kyubi does with it for you \
             alone is in Kyubi's settings."
        );
        div()
            .flex_none()
            .px(scaled(12.))
            .py(spaced(8.))
            .flex()
            .flex_row()
            .items_start()
            .gap(scaled(8.))
            .border_b(OUTLINE)
            .border_color(t.divider)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(scaled(6.))
                    .child(
                        // As a timeline's header names its room, with the
                        // account under the name.
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(9.))
                            .children(
                                face.map(|face| self.room_face(account, room, face, &name, 30.)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("manage-{p}-title")))
                                            .role(Role::Heading)
                                            .aria_label(name.clone())
                                            .accessibility_id(format!("{base}.title"))
                                            .min_w_0()
                                            .truncate()
                                            .text_size(scaled(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .when_some(
                                                face.and_then(|face| {
                                                    self.identity(Element::TitleBarName, face.seed)
                                                }),
                                                gpui::Styled::text_color,
                                            )
                                            .child(crate::emoji::text(name)),
                                    )
                                    .children(model.map(|model| {
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap(scaled(4.))
                                            .text_size(scaled(11.5))
                                            .text_color(t.text_muted)
                                            .child("as")
                                            .child(id_draw::name_or_id(
                                                model.drawn_name(),
                                                model.drawn_id().is_some(),
                                            ))
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("manage-{p}-about")))
                            .role(Role::Paragraph)
                            .aria_label(about.clone())
                            .accessibility_id(format!("{base}.about"))
                            .text_size(scaled(12.))
                            .text_color(t.text_muted)
                            .child(about),
                    ),
            )
            .children(self.requests_button(p, format!("{base}.requests"), account, room))
            .child(self.icon_button(
                format!("{base}.show_history"),
                Icon::Late,
                "What moderators did",
                self.manage.history(p).is_some(),
                Some(p),
                Box::new(super::moderation_history::actions::ToggleHistory),
            ))
            .child(self.icon_button(
                format!("{base}.members"),
                Icon::Members,
                "Members",
                false,
                Some(p),
                Box::new(super::members::actions::OpenMembers),
            ))
            .child(self.icon_button(
                format!("{base}.settings"),
                Icon::Settings,
                "Kyubi's settings",
                false,
                Some(p),
                Box::new(crate::actions::OpenSettings),
            ))
    }

    fn sub_heading(&self, text: &'static str) -> AnyElement {
        div()
            .on_page(self.page_width)
            .px(scaled(8.))
            .pt(spaced(10.))
            .pb(spaced(2.))
            .text_size(scaled(11.5))
            .text_color(self.tokens.text_muted)
            .child(text)
            .into_any_element()
    }

    /// Says that `more` of a list are not drawn, if any.
    fn more_note(&self, more: usize) -> Option<AnyElement> {
        (more > 0).then(|| {
            self.manage_note(format!(
                "{} not shown. Type a part of the name above to find one.",
                counted(more, "more is", "more are")
            ))
        })
    }

    fn manage_note(&self, text: String) -> AnyElement {
        div()
            .on_page(self.page_width)
            .px(scaled(8.))
            .py(spaced(3.))
            .text_size(scaled(12.))
            .text_color(self.tokens.text_muted)
            .child(text)
            .into_any_element()
    }

    /// A section's heading, with what is good to know of it: who may change
    /// what is in it, if this account may not.
    fn render_section(
        &self,
        p: u64,
        base: &str,
        admin: &RoomAdmin,
        room: RoomKey,
        section: Section,
    ) -> AnyElement {
        let t = &self.tokens;
        let title = section.title();
        let mut notes: Vec<String> = section_lock(admin, room, section).into_iter().collect();
        match section {
            Section::Addresses => notes.push(format!(
                "An address leads people to the {}. The main one stands for it, and those listed \
                 are shown beside it. One that is not listed works all the same.",
                if admin.space { "space" } else { "room" }
            )),
            Section::Permissions => notes.push("Who is allowed to:".to_owned()),
            Section::Servers => {
                notes.push(
                    "The people of a server that is shut out can no longer take part here. \
                     *.example.org stands for every server under example.org."
                        .to_owned(),
                );
                if admin.present.is_err() {
                    notes.push("Which servers have people here could not be read.".to_owned());
                }
            }
            Section::Overview | Section::Access => {}
        }
        div()
            .on_page(self.page_width)
            .px(scaled(8.))
            .pt(spaced(16.))
            .pb(spaced(4.))
            .flex()
            .flex_col()
            .gap(scaled(3.))
            .child(
                div()
                    .id(SharedString::from(format!("manage-{p}-section-{title}")))
                    .role(Role::Heading)
                    .aria_label(title)
                    .accessibility_id(format!("{base}.section.{}", title.to_lowercase()))
                    .debug_selector(|| format!("manage-section-{title}"))
                    .text_size(scaled(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .children(notes.into_iter().map(|note| {
                div()
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(note)
            }))
            .into_any_element()
    }

    /// One line: what it is on the left, its value or its control on the
    /// right, and the text fields under their label.
    #[expect(clippy::too_many_arguments, reason = "all of them name the one line")]
    fn render_manage_line(
        &self,
        p: u64,
        base: &str,
        state: &PanelState,
        admin: &RoomAdmin,
        room: RoomKey,
        (at, line): (usize, &Line),
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let id = format!("{base}.{}", line.id(at));
        let selected = state.selected == at;
        let changed = self.line_changed(p, line, cx);
        let open = !state.is_busy()
            && (*line == Line::Version || admin.refuses(room, line.kind()).is_none());
        let label = line_label(line, admin.space);
        let (value, control) = self.render_value(p, &id, state, admin, open, (at, line), cx);
        // Who could change it, where the section does not say so for all.
        let who = match line {
            // One more level than the rest takes, and not the only reason.
            Line::Version => upgrade::offered(admin).err().map(|why| {
                let what = if admin.space { "space" } else { "room" };
                format!("This {what} cannot be upgraded here: {why}.")
            }),
            _ => section_lock(admin, room, line.section())
                .is_none()
                .then(|| locked(admin, room, line.kind()))
                .flatten(),
        };
        let who = who.map(|who| {
            div()
                .debug_selector(|| format!("manage-who-{at}"))
                .text_size(scaled(11.5))
                .text_color(t.text_muted)
                .child(who)
        });
        let spoken = [
            Some(label.as_str()),
            Some(value.as_str()),
            changed.then_some("changed"),
        ];
        let spoken = spoken
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let tall = matches!(
            line,
            Line::Picture
                | Line::Name
                | Line::Topic
                | Line::NewAddress
                | Line::NewEntry
                | Line::Join
                | Line::History
        );
        let left = match line {
            Line::Address(text) => {
                let now = state.address(text);
                let off = now.is_none_or(|now| now.stands == Stands::Gone);
                let lost = now.is_some_and(|now| now.leads == Some(false) && now.was.is_some());
                let shown = div()
                    .font_family(fonts::code())
                    .child(id_text(text.clone(), &[text.as_str()]))
                    .truncate()
                    .when(off, |d| d.line_through().text_color(t.text_muted));
                let lost = (lost && !off).then(|| {
                    div()
                        .flex_none()
                        .text_color(t.warning)
                        .child("Does not lead here")
                });
                Some(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(scaled(8.))
                        .child(shown)
                        .children(lost),
                )
            }
            Line::Entry(half, text) => {
                let off = taken_off(&state.draft, *half, text);
                let shown = if text == "*" {
                    div().child("Every other server")
                } else {
                    div()
                        .font_family(fonts::code())
                        .child(id_text(text.clone(), &[text.as_str()]))
                };
                Some(
                    shown
                        .truncate()
                        .when(off, |d| d.line_through().text_color(t.text_muted)),
                )
            }
            Line::Server(place) => admin
                .present
                .as_ref()
                .ok()
                .and_then(|present| present.get(*place))
                .map(|server| {
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(scaled(8.))
                        .child(
                            div()
                                .font_family(fonts::code())
                                .child(id_text(server.name.clone(), &[server.name.as_str()])),
                        )
                        .child(
                            div()
                                .text_color(t.text_muted)
                                .child(server_people(server, admin.levels.users_default)),
                        )
                }),
            Line::Level(name) if !level_known(name) => Some(
                div().flex().flex_row().gap(scaled(5.)).child("Send").child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(fonts::code())
                        .child(label.clone()),
                ),
            ),
            _ => Some(div().child(label.clone())),
        };
        let form = match line {
            _ if tall => None,
            Line::Server(_) | Line::Entry(..) | Line::Address(_) => Some(SERVER_COLUMN),
            _ => Some(LABEL_COLUMN),
        };
        let select = Box::new(actions::Select { line: at });
        div()
            .id(SharedString::from(format!("manage-{p}-line-{at}")))
            .role(Role::ListItem)
            .aria_label(spoken)
            .keys_on(selected)
            .selectable(id, Some(p), select)
            .on_page(self.page_width)
            .px(scaled(8.))
            .py(spaced(if tall { 6. } else { 4. }))
            .rounded(RADIUS_CONTROL)
            .when(selected, |d| d.bg(t.hover))
            .flex()
            .flex_col()
            .when(tall, |d| d.gap(scaled(4.)))
            .text_size(scaled(12.5))
            .child(self.manage_row(p, at, form, changed, left, control))
            // Under the row, not in it: a row that wraps for it is laid out
            // as tall as one line, and the next section stood on the note.
            .children(who)
            .into_any_element()
    }

    /// What a line is, and its control: under it, or beside it in a column
    /// that begins after `beside` design pixels at most, so that a control is
    /// near its words however wide the panel is.
    fn manage_row(
        &self,
        p: u64,
        at: usize,
        beside: Option<f32>,
        changed: bool,
        left: Option<Div>,
        control: Vec<AnyElement>,
    ) -> Div {
        let t = &self.tokens;
        let tall = beside.is_none();
        div()
            .flex()
            .map(|d| {
                if tall {
                    d.flex_col().gap(scaled(4.))
                } else {
                    // As tall without its control, so that nothing moves as
                    // the question before a save takes the controls away.
                    d.flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(scaled(8.))
                        .min_h(scaled(26.))
                }
            })
            .child(
                div()
                    .when_some(beside, |d, widest| {
                        d.flex_1().min_w(scaled(180.)).max_w(scaled(widest))
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .children(left)
                    // The mark of a change that waits to be saved.
                    .when(changed, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .size(scaled(6.))
                                .rounded_full()
                                .bg(t.accent),
                        )
                    }),
            )
            // A press on the control is the control's: the line's own would
            // give the keys back to the panel, and what is typed next would
            // run its keys.
            .when(!control.is_empty(), |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("manage-{p}-control-{at}")))
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            window.dispatch_action(Box::new(actions::Select { line: at }), cx);
                        })
                        .flex()
                        .map(|d| {
                            if tall {
                                d.flex_col()
                            } else {
                                d.flex_row().flex_wrap().items_center().gap(scaled(8.))
                            }
                        })
                        .children(control),
                )
            })
    }

    /// A line's value in words, and what is drawn for it: a control where
    /// the account may change it, and otherwise the words.
    #[expect(clippy::too_many_arguments, reason = "all of them name the one line")]
    fn render_value(
        &self,
        p: u64,
        id: &str,
        state: &PanelState,
        admin: &RoomAdmin,
        open: bool,
        (at, line): (usize, &Line),
        cx: &Context<'_, Self>,
    ) -> (String, Vec<AnyElement>) {
        let t = &self.tokens;
        let words = |text: String| {
            div()
                .text_color(t.text_muted)
                .child(text)
                .into_any_element()
        };
        let choose = |value| Box::new(actions::Choose { line: at, value });
        let button = |part: &str, label: &'static str| {
            self.text_button(p, format!("{id}.{part}"), label, false, choose(0))
        };
        let toggle = |label: &'static str, on: bool, locked: bool| {
            let value = if on { "on" } else { "off" }.to_owned();
            let control = if open && !locked {
                self.check_box(format!("{id}.toggle"), label.into(), on, Some(p), choose(0))
            } else {
                words(if on { "Yes" } else { "No" }.to_owned())
            };
            (value, vec![control])
        };
        match line {
            Line::Picture => (
                String::new(),
                self.render_picture(p, id, state, admin, (at, open)),
            ),
            Line::Name | Line::Topic => {
                let topic = *line == Line::Topic;
                // It stays while a save asks, so that nothing below moves.
                let writes = topic && admin.refuses(state.at().1, line.kind()).is_none();
                let note = writes.then(|| {
                    let note = if state.topic_whole {
                        "Markdown works here."
                    } else {
                        "Markdown works here. It cannot write some of this topic's formatting, \
                         which is lost once you save a change."
                    };
                    div()
                        .text_size(scaled(11.5))
                        .text_color(t.text_muted)
                        .child(note)
                        .into_any_element()
                });
                if !open && let Some(shown) = admin.topic.as_ref().filter(|_| topic) {
                    let shown = self.draw_topic((MANAGE_VIEW, p), state.at(), shown, cx);
                    let shown = div()
                        .min_h(scaled(30.))
                        .py(scaled(5.))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .text_color(t.text_muted)
                        .child(shown);
                    let shown = [shown.into_any_element()].into_iter().chain(note);
                    return (String::new(), shown.collect());
                }
                if !open {
                    let name = admin.name.clone().filter(|name| !topic && !name.is_empty());
                    let shown = name.unwrap_or_else(|| "None".to_owned());
                    let shown = div()
                        .min_h(scaled(30.))
                        .flex()
                        .items_center()
                        .text_color(t.text_muted)
                        .child(div().min_w_0().child(crate::emoji::text(shown)));
                    let shown = [shown.into_any_element()].into_iter().chain(note);
                    return (String::new(), shown.collect());
                }
                let field = if topic {
                    self.manage_box(
                        "ManageTopic",
                        &format!("{id}.field"),
                        state.topic.focus_handle(cx),
                    )
                    .child(Textarea::new(&state.topic))
                } else {
                    self.manage_box(
                        "ManageField",
                        &format!("{id}.field"),
                        state.name.focus_handle(cx),
                    )
                    .child(Input::new(&state.name))
                };
                let marks = admin.sealed;
                let mark = marks.map(|marks| if topic { marks.topic } else { marks.name });
                let what = if topic { "topic" } else { "name" };
                let plain = mark.and_then(|mark| super::room_info::state_note(what, mark));
                let mut shown = vec![field.into_any_element()];
                shown.extend(note);
                shown.extend(plain.map(words));
                (String::new(), shown)
            }
            Line::Encrypt => toggle(
                "On",
                admin.now.encrypted || state.draft.encrypt,
                admin.now.encrypted,
            ),
            Line::EncryptState => {
                let on = admin.state_encrypted || state.draft.encrypt_state;
                let (value, mut controls) = toggle("On", on, admin.state_encrypted);
                if admin.state_encrypted && !state.is_busy() {
                    controls.push(self.text_button(
                        p,
                        format!("{id}.resend"),
                        "Send again",
                        false,
                        Box::new(actions::ResendState),
                    ));
                }
                (value, controls)
            }
            Line::Version => self.render_version(p, id, admin, open),
            Line::Listed => toggle(
                "On",
                state.draft.listed.or(admin.listed).unwrap_or(false),
                false,
            ),
            Line::IpLiterals => toggle(
                "On",
                super::manage::edited(admin, &state.draft).ip_literals,
                false,
            ),
            Line::Rooms => toggle("On", state.draft.rooms, false),
            Line::Join | Line::History | Line::Level(_) => {
                let level = match line {
                    Line::Level(name) => Some(name),
                    _ => None,
                };
                let values = self.manage_values(p, line);
                let now = values.iter().find(|(_, on)| *on).map(|(text, _)| text);
                let value = match (now, level) {
                    (Some(text), _) => text.clone(),
                    (None, Some(name)) => level_now(admin, &state.draft, name).to_string(),
                    (None, None) => String::new(),
                };
                if !open {
                    // While a question is open the list stays as tall as it
                    // was, so that nothing under it moves.
                    let shown = if level.is_none() && state.is_busy() {
                        self.render_choice(p, id, at, &values, Choice::Shown)
                    } else {
                        words(value.clone())
                    };
                    return (value, vec![shown]);
                }
                let drawn = if level.is_none() {
                    Choice::Listed
                } else {
                    Choice::Row
                };
                let mut controls = vec![self.render_choice(p, id, at, &values, drawn)];
                if let Some(name) = level {
                    controls.push(self.render_number(p, id, state, name, &value, cx));
                }
                (value, controls)
            }
            Line::NewAddress if admin.addresses.is_err() => {
                let said = "The addresses could not be read.".to_owned();
                (said.clone(), vec![words(said)])
            }
            Line::NewAddress => {
                let field = self
                    .manage_box(
                        "ManageAddress",
                        &format!("{id}.field"),
                        state.address.focus_handle(cx),
                    )
                    .flex_1()
                    .min_w(scaled(180.))
                    .child(Input::new(&state.address));
                // It stays while a save asks, so that nothing below moves.
                let may = admin.refuses(state.at().1, line.kind()).is_none();
                let add = open.then(|| {
                    let add = Box::new(actions::AddAddress);
                    self.text_button(p, format!("{id}.add"), "Add", false, add)
                });
                let row = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(6.))
                    // As tall without the button.
                    .min_h(scaled(32.))
                    .child(field)
                    .children(add);
                let server = admin.addresses.as_ref().ok().filter(|_| may);
                let note = server.map(|held| {
                    let text = format!(
                        "A name alone becomes an address of {}. Write another server's address \
                         whole, as in #tea-house:example.org.",
                        held.server
                    );
                    div()
                        .text_size(scaled(11.5))
                        .text_color(t.text_muted)
                        .child(id_text(text, &[held.server.as_str()]))
                        .into_any_element()
                });
                let shown = [row.into_any_element()].into_iter().chain(note);
                (String::new(), shown.collect())
            }
            Line::Address(text) => {
                let now = state.address(text);
                let gone = now.is_none_or(|now| now.stands == Stands::Gone);
                let values = self.manage_values(p, line);
                let chosen = values.iter().find(|(_, on)| *on);
                let value = chosen.map_or("taken away", |(text, _)| text).to_owned();
                if !open {
                    let shown = if gone {
                        "Taken away".to_owned()
                    } else {
                        value.clone()
                    };
                    return (value, vec![words(shown)]);
                }
                let off = choose(values.len());
                let (part, label) = if gone {
                    ("put_back", "Keep")
                } else {
                    ("take_off", "Take away")
                };
                let take = self.text_button(p, format!("{id}.{part}"), label, false, off);
                let choice = self.render_choice(p, id, at, &values, Choice::Row);
                (value, vec![choice, take])
            }
            Line::NewEntry if open => {
                let row = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(6.))
                    .child(
                        self.manage_box(
                            "ManageEntry",
                            &format!("{id}.field"),
                            state.entry.focus_handle(cx),
                        )
                        .flex_1()
                        .min_w(scaled(180.))
                        .child(Input::new(&state.entry)),
                    )
                    .child(self.text_button(
                        p,
                        format!("{id}.shut_out"),
                        "Shut out",
                        false,
                        Box::new(actions::ShutOut),
                    ))
                    .child(self.text_button(
                        p,
                        format!("{id}.let_in"),
                        "Let in",
                        false,
                        Box::new(actions::LetIn),
                    ));
                (String::new(), vec![row.into_any_element()])
            }
            // The part of a name typed here also finds one in a long list,
            // which is of use to whoever only reads it.
            Line::NewEntry => {
                let field = self
                    .manage_box(
                        "ManageEntry",
                        &format!("{id}.field"),
                        state.entry.focus_handle(cx),
                    )
                    .child(Input::new(&state.entry));
                (String::new(), vec![field.into_any_element()])
            }
            Line::Entry(half, text) => {
                let off = taken_off(&state.draft, *half, text);
                let value = if off { "taken off" } else { "" };
                let control = open.then(|| {
                    if off {
                        button("put_back", "Put back")
                    } else {
                        button("take_off", "Take off")
                    }
                });
                (value.to_owned(), control.into_iter().collect())
            }
            Line::Server(place) => {
                let Some((_, own, standing)) = self.server_now(p, *place) else {
                    return (String::new(), Vec::new());
                };
                let value = if standing.out { "shut out" } else { "let in" };
                let control = if own {
                    words("Your server".to_owned())
                } else if standing.out && !standing.by_name {
                    words("Shut out by another entry".to_owned())
                } else if !open {
                    words(if standing.out { "Shut out" } else { "Let in" }.to_owned())
                } else if standing.out {
                    button("let_in", "Let in")
                } else {
                    button("shut_out", "Shut out")
                };
                (value.to_owned(), vec![control])
            }
        }
    }

    /// The frame of a text field, in key context `context`.
    fn manage_box(
        &self,
        context: &'static str,
        id: &str,
        focus: gpui::FocusHandle,
    ) -> gpui::Stateful<Div> {
        let t = &self.tokens;
        div()
            .id(SharedString::from(id.to_owned()))
            .key_context(context)
            .relative()
            .child(a11y::field_target(id.to_owned(), focus))
            .min_h(scaled(30.))
            .px(scaled(8.))
            .py(spaced(4.))
            .flex()
            .flex_col()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .bg(t.background)
    }

    /// The values of a line, one of them chosen, drawn as `drawn`.
    fn render_choice(
        &self,
        p: u64,
        id: &str,
        line: usize,
        values: &[(String, bool)],
        drawn: Choice,
    ) -> AnyElement {
        let t = &self.tokens;
        let stacked = drawn != Choice::Row;
        let live = drawn != Choice::Shown;
        let count = values.len();
        let entries = values.iter().enumerate().map(|(value, (text, chosen))| {
            let id = format!("{id}.value.{value}");
            let chosen = *chosen;
            div()
                .id(SharedString::from(id.clone()))
                .when(live, |d| {
                    d.role(Role::RadioButton)
                        .aria_label(text.clone())
                        .aria_toggled(chosen.into())
                        .aria_position_in_set(value + 1)
                        .aria_size_of_set(count)
                        .pressable(
                            id,
                            a11y::click_handler(Some(p), Box::new(actions::Choose { line, value })),
                        )
                        .cursor_pointer()
                        .when(!chosen, |d| d.hover(|d| d.bg(t.hover)))
                })
                .debug_selector(|| format!("manage-value-{line}-{value}"))
                // A long one wraps in a narrow panel.
                .max_w_full()
                .px(scaled(8.))
                .py(spaced(3.))
                .rounded(RADIUS_CONTROL)
                .text_color(if chosen { t.text } else { t.text_muted })
                .when(chosen && !stacked, |d| d.bg(t.selection))
                .when(stacked, |d| {
                    d.flex().flex_row().items_center().gap(scaled(8.)).child(
                        div()
                            .flex_none()
                            .size(scaled(13.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border(MARK)
                            .border_color(if chosen { t.accent } else { t.border })
                            .when(chosen, |d| {
                                d.child(div().size(scaled(7.)).rounded_full().bg(t.accent))
                            }),
                    )
                })
                .child(div().min_w_0().child(text.clone()))
        });
        div()
            .id(SharedString::from(format!("{id}-values")))
            .when(live, |d| d.role(Role::RadioGroup).aria_label("Value"))
            .flex()
            .map(|d| {
                if stacked {
                    d.flex_col().items_start()
                } else {
                    d.flex_row().flex_wrap()
                }
            })
            .gap(scaled(2.))
            .children(entries)
            .into_any_element()
    }

    /// The field for a power level of any number, or the button that opens
    /// it.
    fn render_number(
        &self,
        p: u64,
        id: &str,
        state: &PanelState,
        name: &LevelName,
        value: &str,
        cx: &gpui::App,
    ) -> AnyElement {
        if state.numbering.as_ref() == Some(name) {
            return self
                .manage_box(
                    "ManageNumber",
                    &format!("{id}.number"),
                    state.number.focus_handle(cx),
                )
                .w(scaled(76.))
                .child(Input::new(&state.number))
                .into_any_element();
        }
        let line = self
            .manage_lines(p)
            .iter()
            .position(|line| matches!(line, Line::Level(of) if of == name))
            .unwrap_or_default();
        // What everyone starts with has no role to choose, so its number is
        // what stands there.
        let shown = if *name == LevelName::UsersDefault {
            value.to_owned()
        } else {
            "\u{2026}".to_owned()
        };
        let t = &self.tokens;
        let id = format!("{id}.other");
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label("Another power level")
            .pressable(
                id,
                click_all(
                    p,
                    vec![Box::new(actions::Select { line }), Box::new(actions::Edit)],
                ),
            )
            .cursor_pointer()
            .px(scaled(8.))
            .py(spaced(3.))
            .rounded(RADIUS_CONTROL)
            .text_color(t.text_muted)
            .hover(|d| d.bg(t.hover))
            .child(shown)
            .into_any_element()
    }

    /// What stands under the lines: why something was not saved, the
    /// question before a save, and the buttons while something is changed.
    fn render_manage_foot(
        &self,
        p: u64,
        base: &str,
        state: &PanelState,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let t = &self.tokens;
        let count = self.manage_count(p, cx);
        if count == 0 && !state.is_busy() && state.problems.is_empty() {
            return None;
        }
        let asked = state.saving.as_ref().filter(|s| s.stage == Stage::Asked);
        let bar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.));
        let said = |text: String| {
            div()
                .id(SharedString::from(format!("manage-{p}-status")))
                .role(Role::Status)
                .aria_label(text.clone())
                .accessibility_id(format!("{base}.status"))
                .flex_1()
                .text_size(scaled(12.5))
                .child(text)
        };
        let cancel =
            |label: &'static str| Answer::plain("cancel", label.to_owned(), actions::Cancel);
        let answers = |answers| self.answers(p, base, answers, &[]);
        let space = self
            .admin_of(state.at().0, state.at().1)
            .is_some_and(|admin| admin.space);
        let upgrade = state
            .upgrading
            .iter()
            .flat_map(|upgrading| self.render_upgrade(p, base, space, upgrading));
        let bar = match state.saving.as_ref() {
            None if state.upgrading.is_some() => None,
            None if count > 0 => Some(bar.child(said(counted(count, "change", "changes"))).child(
                answers(vec![
                    Answer::strong("save", "Save".to_owned(), actions::Save),
                    Answer::plain("discard", "Discard".to_owned(), actions::Discard),
                ]),
            )),
            None => None,
            Some(saving) => Some(match saving.stage {
                Stage::Checking => bar
                    .child(said("Checking\u{2026}".to_owned()))
                    .child(answers(vec![cancel("Cancel")])),
                Stage::Asked => bar.child(answers(vec![
                    Answer::strong("confirm", "Save anyway".to_owned(), actions::Confirm),
                    cancel("Go on editing"),
                ])),
                Stage::Saving => {
                    let done = saving.changes.iter().filter(|(_, a)| a.is_some()).count();
                    let mut text = format!("Saving {done} of {}\u{2026}", saving.changes.len());
                    let mut then = Vec::new();
                    if let Some(task) = self.manage.task(p) {
                        then.extend(self.pause_answer(task));
                        if let Some(note) = self.task_note(task) {
                            text = format!("{text} {note}");
                        }
                    }
                    then.push(cancel("Stop"));
                    bar.child(said(text)).child(answers(then))
                }
            }),
        };
        let problems = state.problems.iter().enumerate().map(|(i, problem)| {
            div()
                .id(SharedString::from(format!("manage-{p}-problem-{i}")))
                .role(Role::Alert)
                .aria_label(problem.clone())
                .accessibility_id(format!("{base}.problem.{i}"))
                .text_size(scaled(12.5))
                .text_color(t.warning)
                .child(problem.clone())
        });
        Some(
            div()
                .flex_none()
                .px(scaled(14.))
                .py(spaced(10.))
                .border_t(OUTLINE)
                .border_color(t.divider)
                .bg(t.overlay)
                .flex()
                .flex_col()
                .gap(scaled(7.))
                .children(problems)
                .children(upgrade)
                .children(asked.map(|saving| self.render_manage_question(p, base, saving)))
                .children(bar)
                .into_any_element(),
        )
    }

    /// What the user is told before a save that is hard to take back.
    fn render_manage_question(&self, p: u64, base: &str, saving: &Saving) -> AnyElement {
        let t = &self.tokens;
        let room = self.manage.panel(p).map(PanelState::room);
        let mut asked = asked_lines(room, saving.other_questions());
        if saving.asks_for_state() {
            let at = self.manage.panel(p).map(PanelState::at);
            let admin = at.and_then(|(account, room)| self.admin_of(account, room));
            let said = super::resend_state::warnings(admin).into_iter();
            asked.splice(..0, said.map(|line| (line.to_owned(), Vec::new())));
        }
        let said: Vec<&str> = asked.iter().map(|(line, _)| line.as_str()).collect();
        let title = "Save this?";
        div()
            .id(SharedString::from(format!("manage-{p}-question")))
            .role(Role::AlertDialog)
            .aria_label(format!("{title} {}", said.join(" ")))
            .accessibility_id(format!("{base}.question"))
            .flex()
            .flex_col()
            .gap(scaled(5.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(scaled(14.))
                    .child(title),
            )
            .children(asked.into_iter().enumerate().map(|(i, (line, names))| {
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(3.))
                    .text_size(scaled(12.5))
                    .text_color(t.warning)
                    .child(line)
                    .when(!names.is_empty(), |d| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("manage-{p}-question-{i}")))
                                .max_h(scaled(120.))
                                .overflow_y_scroll()
                                .font_family(fonts::code())
                                .text_size(scaled(12.))
                                .text_color(t.text)
                                // Every one: this is what the user agrees to.
                                .child(names.join(", ")),
                        )
                    })
            }))
            .into_any_element()
    }
}

/// What a save asks, a sentence for each question of `room` itself and one
/// for the other rooms of the space, each with the servers it shuts out or
/// the addresses it frees. Their names are drawn, and said to no one else (D92).
fn asked_lines<'q>(
    room: Option<RoomKey>,
    questions: impl Iterator<Item = (RoomKey, &'q Question)>,
) -> Vec<(String, Vec<String>)> {
    let mut lines = Vec::new();
    let (mut rooms, mut elsewhere) = (0_usize, BTreeSet::new());
    for (of, question) in questions {
        match question {
            Question::Servers { names, .. } if Some(of) != room => {
                rooms += 1;
                elsewhere.extend(names.iter().cloned());
            }
            Question::Servers { names, .. } => lines.push((
                format!(
                    "{} with people here will be shut out, and those people with it:",
                    counted(names.len(), "server", "servers")
                ),
                names.clone(),
            )),
            Question::Addresses { names, .. } => lines.push((
                format!(
                    "{} will lead here no longer. Links with {} stop working, and anybody on \
                     your homeserver can use {} for another room:",
                    counted(names.len(), "address", "addresses"),
                    if names.len() == 1 { "it" } else { "them" },
                    if names.len() == 1 { "it" } else { "them" },
                ),
                names.clone(),
            )),
            Question::Setting(warning) => {
                lines.push((warning_text(*warning).to_owned(), Vec::new()));
            }
            Question::Levels {
                opens, own_falls, ..
            } => {
                if !opens.is_empty() {
                    let opens: Vec<String> = opens.iter().map(level_text).collect();
                    let line = format!("Everyone will be able to: {}.", listed(&opens));
                    lines.push((line, Vec::new()));
                }
                if *own_falls {
                    let line = "Your own power falls. You will not be able to raise it again \
                                yourself.";
                    lines.push((line.to_owned(), Vec::new()));
                }
            }
        }
    }
    if rooms > 0 {
        lines.push((
            format!(
                "In {}, {} with people there will be shut out:",
                counted(rooms, "other room of the space", "other rooms of the space"),
                counted(elsewhere.len(), "server", "servers")
            ),
            elsewhere.into_iter().collect(),
        ));
    }
    lines
}

/// Who could change what this account cannot.
fn locked(admin: &RoomAdmin, room: RoomKey, kind: EditKind) -> Option<String> {
    match admin.refuses(room, kind)? {
        EditRefusal::NotInRoom => Some("You are not in it, so you cannot change this.".to_owned()),
        EditRefusal::Level(level) => Some(format!(
            "Only {} can change this.",
            who_has(level, admin.levels.users_default).to_lowercase()
        )),
        EditRefusal::Unchanged => None,
    }
}

/// Who could change what is in a section, if this account may change none
/// of it and one sentence says why.
fn section_lock(admin: &RoomAdmin, room: RoomKey, section: Section) -> Option<String> {
    let kinds: &[EditKind] = match section {
        Section::Overview if admin.space => &[EditKind::Picture, EditKind::Name, EditKind::Topic],
        Section::Overview => &[
            EditKind::Picture,
            EditKind::Name,
            EditKind::Topic,
            EditKind::Encrypt,
            EditKind::EncryptState,
        ],
        Section::Access => &[EditKind::Join, EditKind::History, EditKind::Listed],
        Section::Addresses => &[EditKind::Addresses],
        Section::Permissions => &[EditKind::Levels],
        Section::Servers => &[EditKind::Servers],
    };
    let mut why = kinds.iter().map(|kind| locked(admin, room, *kind));
    let first = why.next()??;
    why.all(|other| other.as_ref() == Some(&first))
        .then_some(first)
}

/// How many people a server has in the room, and how many of them lead it.
/// A role that `everyone`'s own level gives says nothing of anyone.
fn server_people(server: &MemberServer, everyone: i64) -> String {
    let count = |n: u64, one, many| counted(usize::try_from(n).unwrap_or(usize::MAX), one, many);
    let led = [
        (server.creators, true, "creator", "creators"),
        (server.admins, everyone < 100, "admin", "admins"),
        (server.moderators, everyone < 50, "moderator", "moderators"),
    ];
    std::iter::once(count(server.members, "person", "people"))
        .chain(
            led.into_iter()
                .filter(|(n, said, ..)| *said && *n > 0)
                .map(|(n, _, one, many)| count(n, one, many)),
        )
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::room_admin::{MemberServer, Question};
    use kyubi_matrix::account::rows::RoomKey;

    use super::{asked_lines, server_people};

    /// Everyone who leads the room is counted, and a role that everyone has
    /// is left out.
    #[test]
    fn a_server_says_how_many_lead_the_room() {
        let server = |members, creators, admins, moderators| MemberServer {
            name: "a.example.org".to_owned(),
            members,
            creators,
            admins,
            moderators,
            own: false,
        };
        let said = |server, everyone| server_people(&server, everyone);
        assert_eq!(said(server(123, 0, 3, 0), 0), "123 people, 3 admins");
        assert_eq!(
            said(server(9, 1, 1, 2), 0),
            "9 people, 1 creator, 1 admin, 2 moderators"
        );
        assert_eq!(said(server(1, 0, 0, 0), 0), "1 person");
        assert_eq!(said(server(9, 0, 2, 7), 50), "9 people, 2 admins");
        assert_eq!(said(server(9, 1, 8, 0), 100), "9 people, 1 creator");
    }

    /// Every server a save shuts out is named, also one that only another
    /// room of the space has people of.
    #[test]
    fn the_servers_of_other_rooms_are_named_too() {
        let of = |room: u64, names: &[&str]| Question::Servers {
            room: RoomKey(room),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
        };
        let asked = [
            of(1, &["a.example.org"]),
            of(2, &["b.example.org", "c.example.org"]),
            of(3, &["c.example.org"]),
        ];
        let rooms = [1, 2, 3].map(RoomKey);
        let lines = asked_lines(Some(RoomKey(1)), rooms.into_iter().zip(&asked));
        let [here, there] = lines.as_slice() else {
            panic!("one line for the room and one for the others: {lines:?}")
        };
        assert_eq!(here.1, ["a.example.org"]);
        assert!(there.0.contains("2 other rooms") && there.0.contains("2 servers"));
        assert_eq!(there.1, ["b.example.org", "c.example.org"]);
    }
}
