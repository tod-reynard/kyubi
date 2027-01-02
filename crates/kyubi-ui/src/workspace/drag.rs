// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dragging panels, rooms and tab groups
//! ([D100, D102](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Drag and drop](../../../../docs/ui-and-keyboard.md#drag-and-drop)).
//!
//! What can be dragged is a room of the navigator, a row of its *On screen*
//! list, a tab, the header of a room that has no tab bar, and a whole
//! group by the part of its tab bar that the tabs leave free. Where the
//! pointer stands over a tab group is turned into whole pixels here; which
//! zone that is, and what a drop there does to the layout, is the core's
//! (`drop_zone` and `drop_plan`, DP-1 and on). What the window shows while a
//! drag is on is the plan the drop would have, so it never promises what the
//! core refuses. Letting go dispatches `panel::Drop`, and
//! `tab_group::MovePanel` and `tab_group::MoveGroup` are the keyboard's
//! forms of it (D25).

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Div, DragMoveEvent, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Point, Render, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, relative,
};
use kyubi_core::layout::{
    ContextKey, Dest, Direction, Dragged, DropAt, DropPlan, DropZone, NodeId, NodeView, PanelFacts,
    PanelId, drop_zone,
};
use kyubi_matrix::account::rows::RoomKey;

use super::navigator_view::tip;
use super::page_turns::AskedBy;
use super::{Workspace, node_name};
use crate::actions::Towards;
use crate::actions::panel::{Drop, Place, What};
use crate::emoji::faces::EmojiFaces as _;
use crate::theme::{OUTLINE, PILL, RADIUS_OVERLAY, Tokens, scaled, spaced};
use crate::views::ViewKind;

/// How opaque what is being dragged stays where it came from.
pub(super) const SOURCE_OPACITY: f32 = 0.48;

/// How much of a tab bar is left to drag the group by, however many tabs
/// there are.
const GRIP: f32 = 36.;

/// How strong the wash is that marks where a drop lands.
const WASH: f32 = 0.13;

/// What a drag carries.
pub(super) struct Dragging {
    what: What,
    /// Its name, as the window draws it.
    title: SharedString,
}

/// What follows the pointer.
pub(super) struct Ghost {
    title: SharedString,
    tokens: Tokens,
    /// Where in its source the drag began, which GPUI keeps under the
    /// pointer.
    offset: Point<Pixels>,
}

impl Ghost {
    pub(super) const fn new(title: SharedString, tokens: Tokens, offset: Point<Pixels>) -> Self {
        Self {
            title,
            tokens,
            offset,
        }
    }
}

impl Render for Ghost {
    fn render(&mut self, window: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let t = &self.tokens;
        let rem = window.rem_size();
        div()
            .pl(self.offset.x + scaled(12.).to_pixels(rem))
            .pt(self.offset.y + scaled(10.).to_pixels(rem))
            .child(
                div()
                    .px(scaled(10.))
                    .py(spaced(4.))
                    .max_w(scaled(240.))
                    .truncate()
                    .rounded(RADIUS_OVERLAY)
                    .border(OUTLINE)
                    .border_color(t.accent)
                    .bg(t.overlay)
                    .text_color(t.text)
                    .text_size(scaled(12.5))
                    .font_family(crate::theme::fonts::interface())
                    .emoji_faces()
                    .child(crate::emoji::text(self.title.clone())),
            )
    }
}

/// The element a drag is over.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Slot {
    /// A group's panel.
    Body(NodeId),
    /// One tab.
    Tab(PanelId),
    /// What is left of a tab bar after its tabs.
    Rest(NodeId),
}

/// What a drag is over, and what a drop there would do.
struct Over {
    slot: Slot,
    at: DropAt,
    plan: DropPlan,
    /// The layout's revision it was read from. After an edit the element
    /// may stand elsewhere or be gone, and the pointer has to say again
    /// what it is over.
    revision: u64,
}

/// The drag that is on, if one is.
#[derive(Default)]
pub(super) struct DragUi {
    what: Option<What>,
    title: SharedString,
    over: Option<Over>,
    /// Each tab bar's place, which clips the tabs scrolled out of it.
    bars: Vec<(NodeId, Bounds<Pixels>)>,
}

/// What a drop is shown as.
enum Shown {
    /// In the group.
    Into,
    /// In a new group on this side.
    Edge(Direction),
}

/// A distance in whole pixels, which is what the core reads.
fn whole(distance: Pixels) -> u32 {
    let distance = f32::from(distance).floor().clamp(0., 1_000_000.);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=1000000 just above"
    )]
    let distance = distance as u32;
    distance
}

fn toward(direction: Towards) -> Direction {
    match direction {
        Towards::Left => Direction::Left,
        Towards::Down => Direction::Down,
        Towards::Up => Direction::Up,
        Towards::Right => Direction::Right,
    }
}

impl Workspace {
    /// What the drag is over in the layout as it is now.
    fn over(&self) -> Option<&Over> {
        self.drag
            .over
            .as_ref()
            .filter(|o| o.revision == self.revision)
    }

    /// Forgets the last drag once GPUI has ended it. Each frame starts so.
    pub(super) fn settle_drag(&mut self, cx: &App) {
        if cx.has_active_drag() {
            return;
        }
        if self.drag.what.is_some() {
            self.drag = DragUi::default();
        }
        self.poll_dialogs.settle_drag();
    }

    /// Lets `source` be dragged as `what`, named `title`, and fades it
    /// while it is.
    pub(super) fn draggable(
        &self,
        source: Stateful<Div>,
        what: What,
        title: String,
    ) -> Stateful<Div> {
        let tokens = self.tokens.clone();
        let title = SharedString::from(title);
        source
            .on_drag(Dragging { what, title }, move |dragging, offset, _, cx| {
                let title = dragging.title.clone();
                let tokens = tokens.clone();
                cx.new(|_| Ghost::new(title, tokens, offset))
            })
            .when(self.drag.what == Some(what), |d| d.opacity(SOURCE_OPACITY))
    }

    /// The handlers of the whole window: what is being dragged, and letting
    /// go of it.
    pub(super) fn drag_root(root: Stateful<Div>, cx: &Context<'_, Self>) -> Stateful<Div> {
        let root = Self::rail_root(root, cx);
        root.on_drag_move(cx.listener(|this, event: &DragMoveEvent<Dragging>, _, cx| {
            let dragging = event.drag(cx);
            if this.drag.what != Some(dragging.what) {
                let (what, title) = (dragging.what, dragging.title.clone());
                this.drag.what = Some(what);
                this.drag.title = title;
                cx.notify();
            }
        }))
        .on_drop(cx.listener(|this, dragging: &Dragging, window, cx| {
            let at = this.over().map(|o| o.at);
            if let Some(action) = at.and_then(|at| this.drop_action(dragging.what, at)) {
                window.dispatch_action(Box::new(action), cx);
            }
            this.drag = DragUi::default();
            cx.notify();
        }))
    }

    /// The action that says what a drop of `what` at `at` does.
    fn drop_action(&self, what: What, at: DropAt) -> Option<Drop> {
        let (group, place) = match at {
            DropAt::Body(group, zone) => (
                group,
                match zone {
                    DropZone::Centre => Place::Centre,
                    DropZone::Edge(Direction::Up) => Place::Top,
                    DropZone::Edge(Direction::Down) => Place::Bottom,
                    DropZone::Edge(Direction::Left) => Place::Left,
                    DropZone::Edge(Direction::Right) => Place::Right,
                },
            ),
            DropAt::Tab(group, index) => (group, Place::Tab(index)),
        };
        let Some(NodeView::TabGroup { panels, .. }) = self.layout.node(group) else {
            return None;
        };
        let onto = panels.first()?.raw();
        Some(Drop { what, onto, place })
    }

    /// Notes that the drag is over `slot`, where a drop would be at `at`,
    /// or that it has left it.
    fn drag_over(
        &mut self,
        slot: Slot,
        at: Option<DropAt>,
        what: What,
        cx: &mut Context<'_, Self>,
    ) {
        let over = self.over();
        match at {
            Some(at) => {
                if over.is_some_and(|o| o.slot == slot && o.at == at) {
                    return;
                }
                let plan = match self.dragged(what) {
                    Some((dragged, _)) => {
                        self.layout
                            .drop_plan(ViewKind::Navigator.key(), dragged, at)
                    }
                    None => DropPlan::Refused,
                };
                self.drag.over = Some(Over {
                    slot,
                    at,
                    plan,
                    revision: self.revision,
                });
                cx.notify();
            }
            // The element the pointer is in now may have been heard first,
            // so only the one it left clears what that one said.
            None if over.is_some_and(|o| o.slot == slot) => {
                self.drag.over = None;
                cx.notify();
            }
            None => {}
        }
    }

    /// Lets `body`, the panel of `group`, be dropped on, and draws over it
    /// where a drop would land.
    pub(super) fn drop_body(
        group: NodeId,
        body: Stateful<Div>,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        body.relative().on_drag_move(cx.listener(
            move |this, event: &DragMoveEvent<Dragging>, _, cx| {
                let (bounds, at) = (event.bounds, event.event.position);
                let what = event.drag(cx).what;
                let at = bounds.contains(&at).then(|| {
                    let zone = drop_zone(
                        whole(at.x - bounds.left()),
                        whole(at.y - bounds.top()),
                        whole(bounds.size.width),
                        whole(bounds.size.height),
                    );
                    DropAt::Body(group, zone)
                });
                this.drag_over(Slot::Body(group), at, what, cx);
            },
        ))
    }

    /// Lets tab `tab`, the one at `index` of `group`, be dropped on: its
    /// left half puts what is dropped before it, its right half after it.
    /// A line shows which.
    pub(super) fn drop_tab(
        &self,
        tab: Stateful<Div>,
        (group, index): (NodeId, usize),
        panel: PanelId,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let slot = Slot::Tab(panel);
        let after = self
            .lands_on(slot)
            .map(|at| at != DropAt::Tab(group, index));
        let line = after.map(|after| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(scaled(2.5))
                .bg(self.tokens.accent)
                .map(|d| if after { d.right_0() } else { d.left_0() })
        });
        tab.on_drag_move(
            cx.listener(move |this, event: &DragMoveEvent<Dragging>, _, cx| {
                let (bounds, at) = (event.bounds, event.event.position);
                let what = event.drag(cx).what;
                let bar = this.drag.bars.iter().find(|(g, _)| *g == group);
                let drawn = bar.is_none_or(|(_, b)| b.contains(&at));
                let at = (drawn && bounds.contains(&at)).then(|| {
                    let after = at.x >= bounds.center().x;
                    DropAt::Tab(group, index + usize::from(after))
                });
                this.drag_over(slot, at, what, cx);
            }),
        )
        .children(line)
    }

    /// What the tabs `panels` leave of `group`'s tab bar. It drags the
    /// group, and what is dropped on it goes last. For the pointer alone,
    /// with no role: the actions do the same without it.
    pub(super) fn drop_rest(
        &self,
        group: NodeId,
        panels: &[PanelId],
        active: usize,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let t = &self.tokens;
        let count = panels.len();
        let slot = Slot::Rest(group);
        let here = self.lands_on(slot).is_some();
        let rest = div().id(SharedString::from(format!(
            "tabs-rest-{}",
            node_name(group)
        )));
        let rest = match (Self::whole_group(panels), panels.get(active)) {
            (Some(what), Some(shown)) => {
                let title = match (self.tab_title(*shown), count) {
                    (title, 1) => title,
                    (title, _) => format!("{title} and {} more", count.saturating_sub(1)),
                };
                self.draggable(rest, what, title)
                    .cursor_grab()
                    .tooltip(tip("Drag to move the group"))
            }
            _ => rest,
        };
        rest.flex_1()
            .min_w(scaled(GRIP))
            .h_full()
            .when(here, |d| {
                d.bg(t.accent.opacity(WASH))
                    .border_b_2()
                    .border_color(t.accent)
            })
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<Dragging>, _, cx| {
                    let what = event.drag(cx).what;
                    let at = event
                        .bounds
                        .contains(&event.event.position)
                        .then_some(DropAt::Tab(group, count));
                    this.drag_over(slot, at, what, cx);
                }),
            )
    }

    /// The group of `panels`, as a drag names it.
    fn whole_group(panels: &[PanelId]) -> Option<What> {
        panels.first().map(|p| What::Group(p.raw()))
    }

    /// Whether the drag that is on is of the group of `panels`.
    pub(super) fn drags_group(&self, panels: &[PanelId]) -> bool {
        self.drag.what.is_some() && self.drag.what == Self::whole_group(panels)
    }

    /// Notes where `group`'s tab bar is while something is dragged.
    pub(super) fn drop_bar(
        group: NodeId,
        bar: Stateful<Div>,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        bar.on_drag_move(
            cx.listener(move |this, event: &DragMoveEvent<Dragging>, _, _| {
                this.drag.bars.retain(|(g, _)| *g != group);
                this.drag.bars.push((group, event.bounds));
            }),
        )
    }

    /// Where a drop would be, if the drag is over `slot` and the drop would
    /// do something.
    fn lands_on(&self, slot: Slot) -> Option<DropAt> {
        let over = self.over().filter(|o| o.slot == slot)?;
        match over.plan {
            DropPlan::Refused | DropPlan::Nothing => None,
            _ => Some(over.at),
        }
    }

    /// Where a drop on `group`'s panel would land, drawn over it: a frame
    /// with the words of what it does. A picture for the pointer, with no
    /// role: the actions say the same without it.
    pub(super) fn render_landing(&self, group: NodeId) -> Option<AnyElement> {
        let t = &self.tokens;
        let over = self.over().filter(|o| o.slot == Slot::Body(group))?;
        let shown = match &over.plan {
            DropPlan::Refused | DropPlan::Nothing => return None,
            DropPlan::Split(..)
            | DropPlan::Move(_, Dest::Beside(..))
            | DropPlan::MoveGroup(_, Dest::Beside(..)) => match over.at {
                DropAt::Body(_, DropZone::Edge(side)) => Shown::Edge(side),
                _ => Shown::Into,
            },
            _ => Shown::Into,
        };
        let (what, colour) = match shown {
            Shown::Into if matches!(over.plan, DropPlan::JoinGroup(..)) => ("Join group", t.link),
            Shown::Into => ("Open in group", t.link),
            Shown::Edge(Direction::Up) => ("Split top", t.accent),
            Shown::Edge(Direction::Down) => ("Split bottom", t.accent),
            Shown::Edge(Direction::Left) => ("Split left", t.accent),
            Shown::Edge(Direction::Right) => ("Split right", t.accent),
        };
        let pill = div()
            .px(scaled(11.))
            .py(spaced(4.))
            .rounded(PILL)
            .bg(colour)
            .text_color(t.on_accent)
            .text_size(scaled(11.4))
            .font_weight(FontWeight::SEMIBOLD)
            .max_w_full()
            .truncate()
            .child(crate::emoji::text(format!(
                "{what} \u{2014} {}",
                self.drag.title
            )));
        let frame = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_OVERLAY)
            .border_2()
            .border_color(colour)
            .bg(colour.opacity(WASH))
            .child(pill);
        let half = div().absolute().p(scaled(4.));
        let place = match shown {
            Shown::Into => div().absolute().inset_0().p(scaled(6.)),
            Shown::Edge(Direction::Up) => half.top_0().left_0().w_full().h(relative(0.5)),
            Shown::Edge(Direction::Down) => half.bottom_0().left_0().w_full().h(relative(0.5)),
            Shown::Edge(Direction::Left) => half.top_0().left_0().h_full().w(relative(0.5)),
            Shown::Edge(Direction::Right) => half.top_0().right_0().h_full().w(relative(0.5)),
        };
        Some(place.child(frame).into_any_element())
    }

    /// What the core is told is dragged, with the room to open when it is a
    /// room of the navigator. None when there is no such panel, group or
    /// room, or the room's account is gone, or it is a space, which has no
    /// timeline.
    fn dragged(&self, what: What) -> Option<(Dragged, Option<(usize, RoomKey)>)> {
        match what {
            What::Panel(raw) => Some((Dragged::Panel(self.panel_numbered(raw)?), None)),
            What::Group(raw) => {
                let group = self.layout.group_of(self.panel_numbered(raw)?)?;
                Some((Dragged::Group(group), None))
            }
            What::Entry(key) => {
                let (account, room) = *self.timeline_contexts.get(&key)?;
                let model = self.accounts.get(account).filter(|m| !m.removed)?;
                let entry = Self::timeline_entry(model, room)?;
                (!entry.space).then_some((
                    Dragged::Context(ContextKey::new(key)),
                    Some((account, room)),
                ))
            }
        }
    }

    /// The open panel with the number `raw`.
    pub(super) fn panel_numbered(&self, raw: u64) -> Option<PanelId> {
        self.layout.panels().into_iter().find(|p| p.raw() == raw)
    }

    /// `panel::Drop`: does what the core says a drop there does.
    pub(super) fn drop_onto(
        &mut self,
        action: &Drop,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let group = self
            .panel_numbered(action.onto)
            .and_then(|p| self.layout.group_of(p));
        let Some(group) = group else {
            self.status = Some("Refused: no panel has that number".into());
            cx.notify();
            return;
        };
        let Some((dragged, room)) = self.dragged(action.what) else {
            self.status = Some("Refused: no such panel, group or room to drop".into());
            cx.notify();
            return;
        };
        let at = match action.place {
            Place::Centre => DropAt::Body(group, DropZone::Centre),
            Place::Top => DropAt::Body(group, DropZone::Edge(Direction::Up)),
            Place::Bottom => DropAt::Body(group, DropZone::Edge(Direction::Down)),
            Place::Left => DropAt::Body(group, DropZone::Edge(Direction::Left)),
            Place::Right => DropAt::Body(group, DropZone::Edge(Direction::Right)),
            Place::Tab(index) => DropAt::Tab(group, index),
        };
        let plan = self
            .layout
            .drop_plan(ViewKind::Navigator.key(), dragged, at);
        self.carry_out_drop(plan, room, window, cx);
    }

    /// Whether `tab_group::MovePanel` moves the focused panel that way.
    pub(super) fn can_move(&self, to: Towards) -> bool {
        let plan = self.layout.move_plan(ViewKind::Navigator.key(), toward(to));
        !matches!(plan, DropPlan::Refused | DropPlan::Nothing)
    }

    /// Whether `tab_group::MoveGroup` moves the focused group that way.
    pub(super) fn can_move_group(&self, to: Towards) -> bool {
        let plan = self
            .layout
            .move_group_plan(ViewKind::Navigator.key(), toward(to));
        !matches!(plan, DropPlan::Refused | DropPlan::Nothing)
    }

    /// `tab_group::MovePanel`: moves the focused panel as the core says.
    pub(super) fn move_toward(
        &mut self,
        direction: Towards,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let plan = self
            .layout
            .move_plan(ViewKind::Navigator.key(), toward(direction));
        self.carry_out_drop(plan, None, window, cx);
    }

    /// `tab_group::MoveGroup`: moves the focused group as the core says.
    pub(super) fn move_group_toward(
        &mut self,
        direction: Towards,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let plan = self
            .layout
            .move_group_plan(ViewKind::Navigator.key(), toward(direction));
        self.carry_out_drop(plan, None, window, cx);
    }

    /// Runs the edit a drop's plan names. `room` is the room to open when
    /// the plan makes a panel.
    fn carry_out_drop(
        &mut self,
        plan: DropPlan,
        room: Option<(usize, RoomKey)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match plan {
            DropPlan::Refused => {
                self.status = Some("Refused: it cannot go there".into());
                cx.notify();
            }
            DropPlan::Nothing => {
                self.status = None;
                cx.notify();
            }
            DropPlan::Keep(panel) => {
                self.activate_panel(panel.raw(), window, cx);
                self.keep_preview(panel.raw(), cx);
            }
            DropPlan::Move(panel, dest) => {
                self.edit(window, cx, |l| l.move_panel(panel, dest));
            }
            DropPlan::MoveGroup(group, dest) => {
                self.edit(window, cx, |l| l.move_group(group, dest));
            }
            DropPlan::JoinGroup(group, into, index) => {
                self.edit(window, cx, |l| l.join_group(group, into, index));
            }
            DropPlan::Insert(group, index) => {
                let Some((room, facts)) = self.dropped_room(room) else {
                    return;
                };
                let made = self.edited(window, cx, |l| l.insert(facts, group, index));
                if let Some(panel) = made {
                    self.activate_panel(panel.raw(), window, cx);
                    self.ask_timeline_by(room.0, room.1, AskedBy::Press, cx);
                }
            }
            DropPlan::Split(group, axis, side) => {
                let Some((room, facts)) = self.dropped_room(room) else {
                    return;
                };
                let made = self.edited(window, cx, |l| l.split(group, axis, side, facts));
                if made.is_some() {
                    self.ask_timeline_by(room.0, room.1, AskedBy::Press, cx);
                }
            }
        }
    }

    /// The room a drop opens, with its panel's facts.
    fn dropped_room(
        &mut self,
        room: Option<(usize, RoomKey)>,
    ) -> Option<((usize, RoomKey), PanelFacts)> {
        let (account, entry) = room?;
        Some(((account, entry), self.room_facts(account, entry)?))
    }
}
