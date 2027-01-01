// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `several.rs` draws: the page that sets several rooms and spaces
//! together
//! ([D1020](../../../../docs/architecture.md#decision-records)), and the
//! list of changes that stands in its place until the user agrees to it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Div, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, div, list, px,
};
use gpui_base::input::Input;
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::rows::RoomKey;

use super::acting::counted;
use super::questions::Answer;
use super::several::{Entry, Line, Page, Review, SEVERAL_VIEW, Side, Stage, Told, actions};
use super::tick::{tick_box, whole};
use super::timeline_view::click_all;
use super::{Workspace, id_draw};
use crate::a11y::{self, Pressable as _};
use crate::assets::{Icon, icon};
use crate::scroll::{list_scroll_bar, scrolled};
use crate::theme::{Mark, OUTLINE, RADIUS_CONTROL, Tokens, mark_icon, scaled, spaced};

/// How wide the lines get, in design pixels.
const WIDTH: f32 = 860.;
/// How tall a row of the list of changes is taken to be before it is drawn.
const ROW_ABOUT: f32 = 30.;

/// The mark of a warning, on the page or on the row the keys are on. No
/// theme may hide it (D885).
fn careful(t: &Tokens) -> AnyElement {
    let backs = [t.background, t.surface, t.hover];
    mark_icon(t, Icon::ShieldWarning, 12., Mark::Careful, &backs)
}

impl Workspace {
    /// The page of `context`.
    pub(super) fn render_several(
        &self,
        panel: PanelId,
        context: u64,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let p = panel.raw();
        let base = format!("kyubi.panel.{SEVERAL_VIEW}.{p}");
        let column = div().flex().flex_col().flex_grow(1.).min_h_0();
        let Some(page) = self.several.page(context) else {
            return column.into_any_element();
        };
        let head = self.render_several_head(p, &base, page);
        let half = page.half();
        if let Some(review) = &half.review {
            return column
                .child(head)
                .child(self.render_review_head(p, &base, page, review))
                .child(Self::render_changes(p, &base, context, page, review, cx))
                .child(self.render_review_foot(p, &base, page, review))
                .into_any_element();
        }
        if !half.read {
            let text = "Reading\u{2026}";
            return column
                .child(head)
                .child(
                    div()
                        .id(SharedString::from(format!("several-{p}-state")))
                        .role(Role::Status)
                        .aria_label(text)
                        .accessibility_id(format!("{base}.state"))
                        .p(scaled(12.))
                        .text_size(scaled(12.5))
                        .text_color(self.tokens.text_muted)
                        .child(text),
                )
                .into_any_element();
        }
        let mut children: Vec<AnyElement> = Vec::new();
        let (mut selected, mut lead, mut before) = (None, None, None);
        for (at, line) in half.lines.iter().enumerate() {
            if before != Some(line.section) {
                before = Some(line.section);
                if half.led && at == half.selected {
                    lead = Some(children.len());
                }
                children.push(Self::several_section(p, &base, line.section));
            }
            if at == half.selected {
                selected = Some(children.len());
            }
            children.push(self.render_several_line(p, &base, page, (at, line), cx));
        }
        if page.side == Side::Mine {
            children.push(
                div()
                    .max_w(scaled(WIDTH))
                    .px(scaled(10.))
                    .pt(spaced(18.))
                    .text_size(scaled(12.))
                    .text_color(self.tokens.text_muted)
                    .child(
                        "\u{201c}Usual\u{201d} takes a room's own value away, so it follows its \
                         space, the account and the profile again.",
                    )
                    .into_any_element(),
            );
        }
        let area = div()
            .id(SharedString::from(format!("several-{p}-lines")))
            .role(Role::List)
            .aria_label("Settings")
            .accessibility_id(format!("{base}.list"))
            .flex()
            .flex_col()
            .px(scaled(6.))
            .pb(spaced(16.))
            .children(children);
        column
            .child(head)
            .child(
                scrolled(
                    format!("several-{p}-scroll"),
                    div().flex_grow(1.).min_h_0(),
                    area,
                )
                .track(&page.scroll)
                .follow(selected)
                .lead(lead),
            )
            .children(self.render_several_foot(p, &base, page))
            .into_any_element()
    }

    /// The top: what the page is about, its two sides, the rooms, and who
    /// sees what is set.
    fn render_several_head(&self, p: u64, base: &str, page: &Page) -> Div {
        let t = &self.tokens;
        let heading = self.several_heading(page);
        let about = match page.side {
            Side::Everyone => "Everyone in these rooms can see what is set here.",
            Side::Mine => {
                "What Kyubi does with these rooms for you, on this computer. Nobody else sees it."
            }
        };
        let model = self.accounts.get(page.account);
        let side = |of: Side, name: &'static str, label: &'static str| {
            self.several_tab(
                p,
                format!("{base}.side.{name}"),
                label,
                page.side == of,
                Box::new(actions::ShowSide {
                    everyone: of == Side::Everyone,
                }),
            )
        };
        let open = page.half().review.is_none();
        let rooms = page
            .rooms
            .iter()
            .enumerate()
            .map(|(at, room)| self.several_chip(p, base, page.account, (at, *room), open));
        div()
            .flex_none()
            .px(scaled(16.))
            .py(spaced(10.))
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .border_b(OUTLINE)
            .border_color(t.divider)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(8.))
                    .child(
                        div()
                            .id(SharedString::from(format!("several-{p}-title")))
                            .role(Role::Heading)
                            .aria_label(heading.clone())
                            .accessibility_id(format!("{base}.title"))
                            .text_size(scaled(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading),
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
                    }))
                    .child(div().flex_1())
                    .child(
                        div()
                            .id(SharedString::from(format!("several-{p}-sides")))
                            .role(Role::TabList)
                            .aria_label("Who sees it")
                            .flex()
                            .flex_row()
                            .gap(scaled(2.))
                            .child(side(Side::Everyone, "everyone", "For everyone in them"))
                            .child(side(Side::Mine, "mine", "For you alone")),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("several-{p}-rooms")))
                    .role(Role::List)
                    .aria_label("Rooms and spaces")
                    .accessibility_id(format!("{base}.rooms"))
                    // Hundreds of rooms leave room for the settings.
                    .max_h(scaled(96.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(6.))
                    .children(rooms),
            )
            .child(
                div()
                    .id(SharedString::from(format!("several-{p}-about")))
                    .role(Role::Paragraph)
                    .aria_label(about)
                    .accessibility_id(format!("{base}.about"))
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(about),
            )
    }

    /// One of two ways to look at something, of which one is `on`.
    fn several_tab(
        &self,
        p: u64,
        id: String,
        label: &'static str,
        on: bool,
        show: Box<dyn gpui::Action>,
    ) -> AnyElement {
        let t = &self.tokens;
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Tab)
            .aria_label(label)
            .aria_selected(on)
            .debug_selector(|| id.clone())
            .selectable(id, Some(p), show)
            .cursor_pointer()
            .px(scaled(9.))
            .py(spaced(4.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .text_size(scaled(12.5))
            .map(|d| {
                if on {
                    d.border_color(t.divider)
                        .bg(t.surface_raised)
                        .font_weight(FontWeight::MEDIUM)
                } else {
                    d.border_color(gpui::transparent_black())
                        .text_color(t.text_muted)
                        .hover(|d| d.bg(t.hover))
                }
            })
            .child(label)
            .into_any_element()
    }

    /// A room the page is about, with the button that takes it out.
    fn several_chip(
        &self,
        p: u64,
        base: &str,
        account: usize,
        (at, room): (usize, RoomKey),
        open: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let name = self.several_name(account, room);
        let face = self.child_face(account, room);
        let id = format!("{base}.room.{at}");
        let out = format!("{id}.take_out");
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::ListItem)
            .aria_label(name.clone())
            .accessibility_id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .h(scaled(24.))
            .px(scaled(6.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .text_size(scaled(12.))
            .children(face.map(|face| self.room_face(account, room, face, &name, 16.)))
            .child(
                div()
                    .max_w(scaled(180.))
                    .truncate()
                    .child(crate::emoji::text(name.clone())),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .id(SharedString::from(out.clone()))
                        .role(Role::Button)
                        .aria_label(format!("Take {name} out"))
                        .debug_selector(|| out.clone())
                        .pressable(
                            out.clone(),
                            a11y::click_handler(Some(p), Box::new(actions::TakeOut { room: at })),
                        )
                        .cursor_pointer()
                        .size(scaled(16.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(RADIUS_CONTROL)
                        .hover(|d| d.bg(t.hover))
                        .child(icon(Icon::Close, 11.).text_color(t.text_muted)),
                )
            })
            .into_any_element()
    }

    fn several_section(p: u64, base: &str, title: &'static str) -> AnyElement {
        let id = title.to_lowercase().replace(' ', "_");
        div()
            .id(SharedString::from(format!("several-{p}-section-{id}")))
            .role(Role::Heading)
            .aria_label(title)
            .accessibility_id(format!("{base}.section.{id}"))
            .max_w(scaled(WIDTH))
            .px(scaled(10.))
            .pt(spaced(18.))
            .pb(spaced(4.))
            .text_size(scaled(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title)
            .into_any_element()
    }

    /// One setting: its name, what it says of the rooms, the values to
    /// choose from, and under them what the choice does.
    fn render_several_line(
        &self,
        p: u64,
        base: &str,
        page: &Page,
        (at, line): (usize, &Line),
        cx: &gpui::App,
    ) -> AnyElement {
        let t = &self.tokens;
        let half = page.half();
        let selected = half.selected == at;
        let setting = line.subject.setting;
        let opened = half.opened == Some(setting);
        let writing = page.writing == Some(setting);
        let id = format!("{base}.line.{}", line.id);
        let agreement = line.agreement();
        let chosen = line.offers.iter().find(|offer| offer.chosen);
        let mut spoken = vec![line.title.clone(), agreement.clone()];
        if line.edited() {
            spoken.extend(chosen.map(|offer| format!("to be {}", offer.label)));
        }
        spoken.extend(line.effect.clone());
        let select = Box::new(actions::Select { line: at });
        let show_id = format!("{id}.rooms");
        let show = div()
            .id(SharedString::from(show_id.clone()))
            .role(Role::Button)
            .aria_label(format!("{agreement}: show which rooms"))
            .aria_expanded(opened)
            .debug_selector(|| show_id.clone())
            .pressable(
                show_id.clone(),
                click_all(
                    p,
                    vec![
                        Box::new(actions::Select { line: at }),
                        Box::new(actions::ShowRooms),
                    ],
                ),
            )
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(3.))
            .px(scaled(4.))
            .py(spaced(3.))
            .rounded(RADIUS_CONTROL)
            .text_size(scaled(11.5))
            .text_color(t.text_muted)
            .hover(|d| d.bg(t.hover))
            .child(agreement)
            .child(
                icon(
                    if opened {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    },
                    11.,
                )
                .text_color(t.text_muted),
            );
        let below = line.stacked && line.locked.is_none();
        let value = match &line.locked {
            Some(why) => div()
                .text_color(t.text_muted)
                .child(why.clone())
                .into_any_element(),
            None => self.several_offers_row(p, &id, page, (at, line), writing, cx),
        };
        let (beside, below) = if below {
            (None, Some(value))
        } else {
            (Some(value), None)
        };
        let control = div()
            // A press on a control is the control's, not the line's too.
            .id(SharedString::from(format!("{id}-control")))
            .on_click(|_, _, cx| cx.stop_propagation())
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(scaled(4.))
            .child(show)
            .children(beside);
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::ListItem)
            .aria_label(spoken.join(", "))
            .keys_on(selected)
            .selectable(id.clone(), Some(p), select)
            .max_w(scaled(WIDTH))
            .pl(scaled(8.))
            .pr(scaled(10.))
            .py(spaced(5.))
            .rounded(RADIUS_CONTROL)
            .border_l_2()
            .border_color(if line.edited() {
                t.accent
            } else {
                gpui::transparent_black()
            })
            .when(selected, |d| d.bg(t.hover))
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .text_size(scaled(12.5))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(8.))
                    .min_h(scaled(28.))
                    .child(div().flex_1().min_w(scaled(180.)).child(line.title.clone()))
                    .child(control),
            )
            .children(below.map(|value| {
                div()
                    .id(SharedString::from(format!("{id}-values-below")))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .pb(spaced(4.))
                    .child(value)
            }))
            .children(line.effect.clone().map(|effect| {
                let undo = format!("{id}.undo");
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(8.))
                    .child(div().child(effect))
                    .child(self.several_link(
                        p,
                        undo,
                        "Undo",
                        vec![
                            Box::new(actions::Select { line: at }),
                            Box::new(actions::Undo),
                        ],
                    ))
            }))
            .children(line.warnings.iter().enumerate().map(|(n, warning)| {
                div()
                    .id(SharedString::from(format!("{id}-warning-{n}")))
                    .role(Role::Paragraph)
                    .aria_label(warning.clone())
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(scaled(6.))
                    .text_size(scaled(12.))
                    .text_color(t.warning)
                    .child(div().pt(spaced(2.)).child(careful(t)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(crate::emoji::text(warning.clone())),
                    )
            }))
            .when(opened, |d| d.child(self.several_which(page, line)))
            .into_any_element()
    }

    fn several_link(
        &self,
        p: u64,
        id: String,
        label: &'static str,
        acts: Vec<Box<dyn gpui::Action>>,
    ) -> AnyElement {
        let t = &self.tokens;
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(label)
            .debug_selector(|| id.clone())
            .pressable(id, click_all(p, acts))
            .cursor_pointer()
            .text_color(t.link)
            .hover(gpui::Styled::underline)
            .child(label)
            .into_any_element()
    }

    /// The values of a line side by side, each with how many rooms have it,
    /// and the field for one of its own.
    fn several_offers_row(
        &self,
        p: u64,
        id: &str,
        page: &Page,
        (at, line): (usize, &Line),
        writing: bool,
        cx: &gpui::App,
    ) -> AnyElement {
        let t = &self.tokens;
        let count = line.offers.len();
        let edited = line.edited();
        let offers = line.offers.iter().enumerate().map(|(value, offer)| {
            let id = format!("{id}.value.{value}");
            let spoken = match offer.rooms {
                0 => offer.label.clone(),
                rooms => format!("{}, now in {rooms}", offer.label),
            };
            let strong = offer.chosen && edited;
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::RadioButton)
                .aria_label(spoken)
                .aria_toggled(offer.chosen.into())
                .aria_position_in_set(value + 1)
                .aria_size_of_set(count)
                .debug_selector(|| format!("several-value-{at}-{value}"))
                .pressable(
                    id,
                    a11y::click_handler(Some(p), Box::new(actions::Choose { line: at, value })),
                )
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(5.))
                .when(!line.stacked, |d| d.max_w(scaled(260.)))
                .px(scaled(8.))
                .py(spaced(3.))
                .rounded(RADIUS_CONTROL)
                .map(|d| match (strong, offer.chosen) {
                    (true, _) => d.bg(t.accent).text_color(t.on_accent),
                    (false, true) => d.bg(t.selection),
                    (false, false) => d.text_color(t.text_muted).hover(|d| d.bg(t.hover)),
                })
                .when(offer.chosen, |d| d.font_weight(FontWeight::MEDIUM))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(crate::emoji::text(offer.label.clone())),
                )
                .when(offer.rooms > 0, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_size(scaled(11.))
                            .child(offer.rooms.to_string()),
                    )
                })
        });
        let field = writing.then(|| {
            let focus = page.field.focus_handle(cx);
            let field = format!("{id}.field");
            div()
                .id(SharedString::from(field.clone()))
                .key_context("SeveralValue")
                .relative()
                .child(a11y::field_target(field, focus))
                .w(scaled(220.))
                .min_h(scaled(28.))
                .px(scaled(8.))
                .flex()
                .flex_col()
                .justify_center()
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.divider)
                .bg(t.background)
                .child(Input::new(&page.field))
        });
        let write = (line.writes && !writing).then(|| {
            self.several_link(
                p,
                format!("{id}.write"),
                "Write one for all\u{2026}",
                vec![
                    Box::new(actions::Select { line: at }),
                    Box::new(actions::Write),
                ],
            )
        });
        div()
            .id(SharedString::from(format!("{id}-values")))
            .role(Role::RadioGroup)
            .aria_label(line.title.clone())
            .flex()
            .map(|d| {
                if line.stacked {
                    d.flex_col().items_start()
                } else {
                    d.flex_row().flex_wrap().items_center().justify_end()
                }
            })
            .gap(scaled(2.))
            .children(offers)
            .children(field)
            .children(write.map(|write| div().pl(scaled(6.)).child(write)))
            .into_any_element()
    }

    /// What an opened line shows: what the setting does, and which rooms
    /// have which value.
    fn several_which(&self, page: &Page, line: &Line) -> AnyElement {
        let t = &self.tokens;
        let values = line.which.iter().map(|(value, rooms)| {
            let names: Vec<String> = rooms
                .iter()
                .map(|room| self.several_name(page.account, *room))
                .collect();
            div()
                .flex()
                .flex_row()
                .gap(scaled(10.))
                .child(
                    div()
                        .flex_none()
                        .w(scaled(170.))
                        .text_color(t.text_muted)
                        .child(crate::emoji::text(value.clone())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(crate::emoji::text(names.join(", "))),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .pb(spaced(4.))
            .text_size(scaled(12.))
            .when(!line.about.is_empty(), |d| {
                d.child(div().text_color(t.text_muted).child(line.about.clone()))
            })
            .children(values)
            .into_any_element()
    }

    /// The bar under the lines while something is chosen.
    fn render_several_foot(&self, p: u64, base: &str, page: &Page) -> Option<AnyElement> {
        if !page.edited() {
            return None;
        }
        let yet = match page.side {
            Side::Everyone => "Nothing is sent yet.",
            Side::Mine => "Nothing is changed yet.",
        };
        let changes = page.changes();
        let text = changes.as_ref().map_or_else(
            || "What is chosen would change nothing.".to_owned(),
            |(settings, places)| {
                let settings = counted(*settings, "setting", "settings");
                format!("{settings} to change in {places}. {yet}")
            },
        );
        let mut answers = vec![Answer::plain(
            "discard",
            "Discard".to_owned(),
            actions::Discard,
        )];
        if changes.is_some() {
            answers.push(Answer::strong(
                "review",
                "Review changes\u{2026}".to_owned(),
                actions::Review,
            ));
        }
        Some(self.several_bar(p, base, text, answers))
    }

    fn several_bar(&self, p: u64, base: &str, text: String, answers: Vec<Answer>) -> AnyElement {
        let t = &self.tokens;
        div()
            .flex_none()
            .px(scaled(16.))
            .py(spaced(10.))
            .border_t(OUTLINE)
            .border_color(t.divider)
            .bg(t.overlay)
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.))
            .child(
                div()
                    .id(SharedString::from(format!("several-{p}-status")))
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .accessibility_id(format!("{base}.status"))
                    .flex_1()
                    .min_w(scaled(180.))
                    .text_size(scaled(12.5))
                    .child(text),
            )
            .child(self.answers(p, base, answers, &[]))
            .into_any_element()
    }

    /// The question over the list of changes, and how it is grouped.
    fn render_review_head(&self, p: u64, base: &str, page: &Page, review: &Review) -> AnyElement {
        let t = &self.tokens;
        let title = match review.stage {
            Stage::Asking => "Make these changes?",
            Stage::Making => "Making the changes\u{2026}",
            Stage::Made => "Not every change was made",
        };
        let about = match (review.stage, page.side) {
            (Stage::Asking, Side::Everyone) => {
                "Everyone in the rooms sees them. Clear a tick to leave a room as it is."
            }
            (Stage::Asking, Side::Mine) => {
                "Only you see what they do. Clear a tick to leave a room as it is."
            }
            (Stage::Making, _) => "Each room is looked at again right before it is changed.",
            (Stage::Made, _) => "The list says what became of each.",
        };
        let way = |by_room: bool, name: &str, label: &'static str| {
            self.several_tab(
                p,
                format!("{base}.group.{name}"),
                label,
                page.by_room == by_room,
                Box::new(actions::Group { by_room }),
            )
        };
        div()
            .flex_none()
            .max_w(scaled(WIDTH + 32.))
            .px(scaled(16.))
            .pt(spaced(12.))
            .pb(spaced(8.))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.))
            .child(
                div()
                    .flex_1()
                    .min_w(scaled(200.))
                    .flex()
                    .flex_col()
                    .gap(scaled(3.))
                    .child(
                        div()
                            .id(SharedString::from(format!("several-{p}-question")))
                            .role(Role::Heading)
                            .aria_label(format!("{title} {about}"))
                            .accessibility_id(format!("{base}.question"))
                            .text_size(scaled(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(scaled(12.))
                            .text_color(t.text_muted)
                            .child(about),
                    ),
            )
            .when(review.stage == Stage::Asking, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("several-{p}-groups")))
                        .role(Role::TabList)
                        .aria_label("How the changes are listed")
                        .flex()
                        .flex_row()
                        .gap(scaled(2.))
                        .child(way(false, "setting", "By setting"))
                        .child(way(true, "room", "By room")),
                )
            })
            .into_any_element()
    }

    /// The list of changes. Only the rows in view are drawn: there is one
    /// for each room of each setting.
    fn render_changes(
        p: u64,
        base: &str,
        context: u64,
        page: &Page,
        review: &Review,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let id = base.to_owned();
        let account = page.account;
        let rows = list(
            review.list.clone(),
            cx.processor(move |this: &mut Self, at: usize, _window, _cx| {
                let page = this.several.page(context);
                let review = page.and_then(|page| page.half().review.as_ref());
                review
                    .and_then(|review| Some((review, review.entries.get(at)?)))
                    .map_or_else(
                        || div().into_any_element(),
                        |(review, entry)| this.review_row(p, &id, account, review, (at, entry)),
                    )
            }),
        )
        .flex_1()
        .w_full();
        div()
            .id(SharedString::from(format!("several-{p}-changes")))
            .role(Role::List)
            .aria_label("Changes")
            .accessibility_id(format!("{base}.changes"))
            .relative()
            .flex()
            .flex_col()
            .flex_grow(1.)
            .min_h_0()
            .child(rows)
            .child(list_scroll_bar(&review.list, px(ROW_ABOUT)))
            .into_any_element()
    }

    fn review_row(
        &self,
        p: u64,
        base: &str,
        account: usize,
        review: &Review,
        (at, entry): (usize, &Entry),
    ) -> AnyElement {
        let t = &self.tokens;
        let frame = || div().px(scaled(16.));
        let inner = || {
            div()
                .max_w(scaled(WIDTH))
                .px(scaled(10.))
                .border_x(OUTLINE)
                .border_color(t.divider)
                .text_size(scaled(12.5))
        };
        // The box around a group is drawn by its rows: the first has the
        // upper edge, and the last the lower one.
        let last = !matches!(
            review.entries.get(at + 1),
            Some(Entry::Change { .. } | Entry::Note { .. })
        );
        let close = |d: Div| d.when(last, |d| d.border_b(OUTLINE).rounded_b(RADIUS_CONTROL));
        match entry {
            Entry::Heading { text, count } => frame()
                .when(at > 0, |d| d.pt(spaced(10.)))
                .child(
                    inner()
                        .border_t(OUTLINE)
                        .rounded_t(RADIUS_CONTROL)
                        .bg(t.surface_raised)
                        .py(spaced(7.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(8.))
                        .child(
                            div()
                                .id(SharedString::from(format!("several-{p}-group-{at}")))
                                .role(Role::Heading)
                                .aria_label(format!("{text}, {count}"))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(crate::emoji::text(text.clone())),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(scaled(12.))
                                .text_color(t.text_muted)
                                .child(count.clone()),
                        ),
                )
                .into_any_element(),
            Entry::Note { warning, text } => frame()
                .child(
                    close(inner())
                        .py(spaced(4.))
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(scaled(6.))
                        .text_size(scaled(12.))
                        .text_color(if *warning { t.warning } else { t.text_muted })
                        .when(*warning, |d| {
                            d.child(div().pt(spaced(2.)).child(careful(t)))
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("several-{p}-note-{at}")))
                                .role(Role::Paragraph)
                                .aria_label(text.clone())
                                .flex_1()
                                .min_w_0()
                                .child(crate::emoji::text(text.clone())),
                        ),
                )
                .into_any_element(),
            Entry::Change {
                place,
                room,
                text,
                old,
                new,
                on,
                told,
                ..
            } => {
                let id = format!("{base}.change.{place}");
                let asking = review.stage == Stage::Asking;
                let selected = review.selected == *place;
                let face = self.child_face(account, *room);
                let said = match told {
                    Some(Told::Done) => Some(("Done".to_owned(), t.text_muted)),
                    Some(Told::Not(why)) => Some((format!("{why}."), t.warning)),
                    None => None,
                };
                let mut spoken = format!("{text}, from {old} to {new}");
                if let Some((said, _)) = &said {
                    spoken = format!("{spoken}. {said}");
                }
                let press: Box<dyn gpui::Action> = if asking {
                    Box::new(actions::MarkChange { change: *place })
                } else {
                    Box::new(actions::Select { line: *place })
                };
                let muted = !on;
                let line = close(inner())
                    .border_t(OUTLINE)
                    .py(spaced(6.))
                    .when(selected, |d| d.bg(t.hover))
                    .flex()
                    .flex_col()
                    .gap(scaled(3.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(8.))
                            .child(tick_box(t, whole(*on), !asking))
                            .children(face.map(|face| {
                                self.room_face(
                                    account,
                                    *room,
                                    face,
                                    &self.several_name(account, *room),
                                    18.,
                                )
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .when(muted, |d| d.text_color(t.text_muted))
                                    .child(crate::emoji::text(text.clone())),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .line_clamp(3)
                                    .text_color(t.text_muted)
                                    .child(crate::emoji::text(old.clone())),
                            )
                            .child(div().flex_none().text_color(t.text_muted).child("\u{2192}"))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .line_clamp(3)
                                    .map(|d| {
                                        if muted {
                                            d.text_color(t.text_muted).line_through()
                                        } else {
                                            d.font_weight(FontWeight::SEMIBOLD)
                                        }
                                    })
                                    .child(crate::emoji::text(new.clone())),
                            ),
                    )
                    .children(said.map(|(said, colour)| {
                        div()
                            .pl(scaled(23.))
                            .text_size(scaled(12.))
                            .text_color(colour)
                            .child(said)
                    }));
                frame()
                    .child(
                        div()
                            .id(SharedString::from(id.clone()))
                            .role(Role::CheckBox)
                            .aria_label(spoken)
                            .aria_toggled((*on).into())
                            .keys_on(selected)
                            .debug_selector(|| id.clone())
                            .pressable(id.clone(), a11y::click_handler(Some(p), press))
                            .when(asking, gpui::Styled::cursor_pointer)
                            .child(line),
                    )
                    .into_any_element()
            }
        }
    }

    /// The bar under the list of changes: its answers, or how far it is.
    fn render_review_foot(&self, p: u64, base: &str, page: &Page, review: &Review) -> AnyElement {
        let changes = counted(review.changes, "change", "changes");
        let (text, answers) = match review.stage {
            Stage::Asking => {
                let text = match page.side {
                    Side::Everyone => {
                        "Sent one after another. If somebody changes one of these values first, \
                         that room is left alone and you are told."
                    }
                    Side::Mine => {
                        "If one of these values changes first, that room is left alone and you \
                         are told."
                    }
                };
                let mut answers = vec![Answer::plain("back", "Go back".to_owned(), actions::Back)];
                if review.changes > 0 {
                    answers.push(Answer::strong(
                        "make",
                        format!("Make {changes} in {}", review.places),
                        actions::Make,
                    ));
                }
                let text = match review.warnings {
                    0 => text.to_owned(),
                    warnings => format!(
                        "The list has {}. {text}",
                        counted(warnings, "warning", "warnings")
                    ),
                };
                (text, answers)
            }
            Stage::Making => {
                let mut text = format!("{} of {changes} done\u{2026}", review.told());
                let mut answers = Vec::new();
                if let Some(task) = review.task {
                    answers.extend(self.pause_answer(task));
                    if let Some(note) = self.task_note(task) {
                        text = format!("{text} {note}");
                    }
                }
                answers.push(Answer::plain("back", "Stop".to_owned(), actions::Back));
                (text, answers)
            }
            Stage::Made => {
                let missed = review.missed();
                (
                    format!(
                        "{} made, and {missed} not.",
                        counted(review.told() - missed, "change", "changes")
                    ),
                    vec![Answer::strong("back", "Go back".to_owned(), actions::Back)],
                )
            }
        };
        self.several_bar(p, base, text, answers)
    }
}
