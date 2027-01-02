// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shape everything is drawn in: corners, spacing, gaps, lines, shadows
//! and raised edges, as `appearance.shape` or the theme has them (D886).
//!
//! A view names what it draws ([`RADIUS_CONTROL`], [`OUTLINE`], [`spaced`]) and
//! never a number of its own, and the name becomes a length when the element
//! is built. One shape serves the process, like the icons' thickness and the
//! components' theme (Q424).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AbsoluteLength, AnyElement, Bounds, BoxShadow, ContentMask, Corners, Div, Hsla,
    InteractiveElement as _, IntoElement, ParentElement, Pixels, Rems, Styled, canvas, div, fill,
    hsla, point, px, size,
};
use kyubi_core::window_chrome::{self, Borders, CloseSide, Edge};
use kyubi_settings::groups::{
    AppearanceShape, DimStyle, Edges, NavigatorStyle, SelectionStyle, TabCloseSide, TabStyle,
};

use super::{Tokens, scaled};

/// The shape in numbers: design pixels, but for `spacing`, which is a share
/// of the usual.
#[derive(Clone, Copy, PartialEq)]
struct Shape {
    corners: f32,
    /// `None` is `auto`.
    panel_corners: Option<f32>,
    round_people: bool,
    spacing: f32,
    gaps: f32,
    /// The gap between message cards, or `None` where messages have none.
    cards: Option<f32>,
    lines: f32,
    /// `None` is `auto`.
    focus_line: Option<f32>,
    /// Whether the focused panel may have a frame of its own.
    framed: bool,
    shadows: f32,
    panel_shadows: f32,
    raised: bool,
    panel_edges: Edges,
    card_edges: Edges,
    /// Which of the two are the user's own choice and not a theme's.
    own_edges: OwnEdges,
    card_padding: f32,
    navigator: NavigatorStyle,
    chosen: SelectionStyle,
    double_focus: bool,
    bar_line: bool,
    tabs: TabStyle,
    tab_close: TabCloseSide,
    dim: DimStyle,
    dim_strength: f32,
    dialog_shade: f32,
}

/// Which edges the user chose, and no theme, which can't take them away in
/// high contrast (WC-6).
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct OwnEdges {
    /// `appearance.shape.panel_borders`.
    pub(crate) panels: bool,
    /// `appearance.shape.card_borders`.
    pub(crate) cards: bool,
}

/// Kyubi's own shape, which the settings' defaults are; a test holds them to
/// each other.
const USUAL: Shape = Shape {
    corners: 5.,
    panel_corners: None,
    round_people: true,
    spacing: 1.,
    gaps: 0.,
    cards: None,
    lines: 1.,
    focus_line: None,
    framed: false,
    shadows: 15.,
    panel_shadows: 0.,
    raised: false,
    panel_edges: Edges::Hairline,
    card_edges: Edges::Hairline,
    own_edges: OwnEdges {
        panels: false,
        cards: false,
    },
    card_padding: 10.,
    navigator: NavigatorStyle::Panel,
    chosen: SelectionStyle::Fill,
    double_focus: false,
    bar_line: true,
    tabs: TabStyle::Kyubi,
    tab_close: TabCloseSide::Auto,
    dim: DimStyle::Fade,
    dim_strength: 0.35,
    dialog_shade: 0.,
};

thread_local! {
    static SHAPE: Cell<Shape> = const { Cell::new(USUAL) };
    /// Whether what is drawn is dark.
    static DARK: Cell<bool> = const { Cell::new(false) };
}

fn shape() -> Shape {
    SHAPE.get()
}

/// Draws in `wanted` from now on, of which the user chose none, and says
/// whether that is another shape than before.
#[cfg(test)]
pub(crate) fn set(wanted: &AppearanceShape) -> bool {
    set_with(wanted, OwnEdges::default())
}

/// Draws in `wanted` from now on, in which the user chose `own_edges`, and
/// says whether that is another shape than before.
pub(crate) fn set_with(wanted: &AppearanceShape, own_edges: OwnEdges) -> bool {
    // Every setting's bound is far below 65,536, so the conversion is exact.
    let number = |n: u32| f32::from(u16::try_from(n).unwrap_or(u16::MAX));
    let wanted = Shape {
        corners: number(wanted.corners.get()),
        panel_corners: wanted.panel_corners.get().map(number),
        round_people: wanted.round_people,
        spacing: number(wanted.spacing.get()) / 100.,
        gaps: number(wanted.gaps.get()),
        cards: wanted
            .message_cards
            .then(|| number(wanted.message_gaps.get())),
        lines: number(wanted.lines.get()),
        focus_line: wanted.focus_line.get().map(number),
        framed: shape().framed,
        shadows: number(wanted.shadows.get()),
        panel_shadows: number(wanted.panel_shadows.get()),
        raised: wanted.raised,
        panel_edges: wanted.panel_borders,
        card_edges: wanted.card_borders,
        own_edges,
        card_padding: number(wanted.card_padding.get()),
        navigator: wanted.navigator_style,
        chosen: wanted.selection_style,
        double_focus: wanted.focus_line_double,
        bar_line: wanted.window_bar_line,
        tabs: wanted.tab_style,
        tab_close: wanted.tab_close_side,
        dim: wanted.dim_style,
        dim_strength: number(wanted.dim_strength.get()) / 100.,
        dialog_shade: number(wanted.dialog_shade.get()) / 100.,
    };
    SHAPE.replace(wanted) != wanted
}

/// Says before a window is drawn whether its focused panel can have a frame
/// of its own there, for which there is then always a line.
pub(crate) fn set_framed(framed: bool) {
    SHAPE.set(Shape { framed, ..shape() });
}

/// Raises edges for a dark or a light look from now on.
pub(super) fn set_dark(dark: bool) {
    DARK.set(dark);
}

/// The corners of a kind of thing. With square corners all of them are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Corner {
    /// `appearance.shape.corners`, and this much more.
    Rounder(f32),
    /// A small thing's own radius at the usual setting, which follows it down
    /// to square and a little way up: a checkbox must not become a disc.
    Small(f32),
    /// The corners of a picture of this size, which never become so round
    /// that a room's picture looks like a person's, where those are round.
    Picture(f32, f32),
    /// Round ends, unless corners are square.
    Pill,
    /// `appearance.shape.panel_corners`, which is a sheet's radius where it
    /// says `auto`.
    Panel,
    /// The same inside the outline of the panel.
    InPanel,
}

/// The corners of a control: a button, an input, a list row.
pub const RADIUS_CONTROL: Corner = Corner::Rounder(0.);
/// The corners of an account's avatar in the account strip.
pub const RADIUS_ACCOUNT: Corner = Corner::Rounder(2.);
/// The corners of a floating sheet: the palette, a popover.
pub const RADIUS_OVERLAY: Corner = Corner::Rounder(3.);
/// The corners of a panel with gaps around it, of a tab and of a message's
/// card.
pub const RADIUS_PANEL: Corner = Corner::Panel;
/// The corners of a small mark: a checkbox, a badge, a key.
pub const RADIUS_SMALL: Corner = Corner::Small(3.);
/// Round ends: a reaction, a count.
pub const PILL: Corner = Corner::Pill;

impl Corner {
    /// The radius in design pixels.
    fn design(self) -> f32 {
        let corners = shape().corners;
        match self {
            Self::Panel => shape()
                .panel_corners
                .unwrap_or_else(|| RADIUS_OVERLAY.design()),
            Self::InPanel => (Self::Panel.design() - FRAME.design()).max(0.),
            _ if corners <= 0. => 0.,
            Self::Rounder(more) => corners + more,
            Self::Picture(more, size) => {
                let most = if shape().round_people { 0.3 } else { 0.5 };
                (corners + more).min(size * most)
            }
            Self::Small(usual) => usual * corners.min(8.) / USUAL.corners,
            Self::Pill => 9999.,
        }
    }

    /// The radius.
    pub fn radius(self) -> Rems {
        scaled(self.design())
    }

    /// The radius just inside the outline of what has these corners.
    pub fn inside_outline(self) -> Rems {
        scaled((self.design() - OUTLINE.design()).max(0.))
    }

    /// The radius in a window whose text size is `rem`.
    pub fn to_pixels(self, rem: Pixels) -> Pixels {
        scaled(self.design()).to_pixels(rem)
    }
}

impl From<Corner> for AbsoluteLength {
    fn from(corner: Corner) -> Self {
        scaled(corner.design()).into()
    }
}

/// The thickness of an outline (D1133).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// `appearance.shape.lines`, which can be nothing.
    Outline,
    /// `appearance.shape.focus_line`, which can be nothing too.
    Focus,
    /// The same as an outline, and never nothing.
    Mark,
    /// The frame of a panel: an outline, and never nothing where it can show
    /// which panel has the focus.
    Frame,
}

/// The outline of a control, or a line between two panels.
pub const OUTLINE: Line = Line::Outline;
/// The outline of the field or the row that has the keys.
pub const FOCUS: Line = Line::Focus;
/// A line that is itself what it tells: the square of a tick box, or what
/// marks the chosen one of several. Where it only tells something at times,
/// its colour at others is [`line_colour`].
pub const MARK: Line = Line::Mark;
/// The frame of a panel.
pub const FRAME: Line = Line::Frame;

impl Line {
    /// The thickness in pixels.
    fn design(self) -> f32 {
        let Shape {
            lines,
            focus_line,
            framed,
            ..
        } = shape();
        match self {
            Self::Frame if framed => lines.max(1.),
            Self::Outline | Self::Frame => lines,
            Self::Focus => focus_line.unwrap_or(lines.max(1.)),
            Self::Mark => lines.max(1.),
        }
    }

    /// The thickness.
    pub fn thick(self) -> Pixels {
        px(self.design())
    }
}

impl From<Line> for AbsoluteLength {
    fn from(line: Line) -> Self {
        line.thick().into()
    }
}

/// `colour` for a line that is an outline and nothing more: none where there
/// are no outlines, for one drawn in [`MARK`] or by a widget of a library.
pub fn line_colour(colour: Hsla) -> Hsla {
    if OUTLINE.design() > 0. {
        colour
    } else {
        gpui::transparent_black()
    }
}

/// The outline of a field, which is laid over it so that nothing in it moves
/// where the one of the focus is thicker. The field's box is `relative()`.
pub fn field_frame(focused: bool, colour: Hsla) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(RADIUS_CONTROL)
        .border(if focused { FOCUS } else { OUTLINE })
        .border_color(colour)
        .children(focused.then(second_line).flatten().map(inner_ring))
}

/// The colour of the second outline of a field with the keys, one pixel
/// inside the first, where there is one: dark in a dark look and light in a
/// light one, where the first is the other way round.
pub(crate) fn second_line() -> Option<Hsla> {
    shape().double_focus.then(|| {
        if DARK.get() {
            gpui::black()
        } else {
            gpui::white()
        }
    })
}

/// The second outline of a field with the keys, in `ink`.
fn inner_ring(ink: Hsla) -> Div {
    let inside = (RADIUS_CONTROL.design() - FOCUS.design()).max(0.);
    div()
        .absolute()
        .inset_0()
        .rounded(scaled(inside))
        .border(px(1.))
        .border_color(ink)
        .debug_selector(|| "focus-inner".to_owned())
}

const fn borders(edges: Edges) -> Borders {
    match edges {
        Edges::None => Borders::Nothing,
        Edges::Hairline => Borders::Hairline,
        Edges::Solid => Borders::Solid,
    }
}

/// The line round a panel, as the core decides it (WC-6): `apart` is whether
/// there is space round it, and `marked` whether its frame marks the focus.
pub(crate) fn panel_edge(apart: bool, marked: bool, high_contrast: bool) -> Edge {
    let Shape {
        panel_edges,
        own_edges,
        lines,
        ..
    } = shape();
    window_chrome::edge(
        borders(panel_edges),
        own_edges.panels,
        apart,
        lines > 0.,
        marked,
        high_contrast,
    )
}

/// The same for a message's card, `marked` where it is selected, edited or
/// mentions the account.
pub(crate) fn card_edge(marked: bool, high_contrast: bool) -> Edge {
    let Shape {
        card_edges,
        own_edges,
        lines,
        ..
    } = shape();
    window_chrome::edge(
        borders(card_edges),
        own_edges.cards,
        true,
        lines > 0.,
        marked,
        high_contrast,
    )
}

/// The room between the edge of a message's card and what is in it.
pub fn card_padding() -> f32 {
    shape().card_padding
}

/// How the navigator stands in a dock beside the centre.
pub(crate) fn navigator_style() -> NavigatorStyle {
    shape().navigator
}

/// How what is chosen in a list is marked.
pub(crate) fn chosen() -> SelectionStyle {
    shape().chosen
}

/// How the chosen row of a list is drawn (D1223).
pub(crate) trait Chosen: Styled + ParentElement + Sized {
    /// The chosen row's ground, and what else `appearance.shape.selection_style`
    /// has mark it. The row has [`RADIUS_CONTROL`].
    #[must_use]
    fn chosen(self, t: &Tokens) -> Self {
        let row = self.relative().bg(t.selection);
        match chosen() {
            SelectionStyle::Fill => row,
            SelectionStyle::Bar => row.child(chosen_bar(t.accent)),
            SelectionStyle::Pill => row.rounded(PILL),
            SelectionStyle::Outline => row.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(RADIUS_CONTROL)
                    .border(MARK)
                    .border_color(t.accent),
            ),
        }
    }
}

impl<E: Styled + ParentElement> Chosen for E {}

/// A short bar at the start of a chosen row, in `colour`.
pub(crate) fn chosen_bar(colour: Hsla) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .flex()
        .items_center()
        .child(
            div()
                .w(scaled(3.))
                .h(scaled(16.))
                .rounded(Corner::Small(1.5))
                .bg(colour)
                .debug_selector(|| "chosen-bar".to_owned()),
        )
}

/// Whether a line divides the window bar from what is under it.
pub(crate) fn has_bar_line() -> bool {
    shape().bar_line
}

/// The look of tabs.
pub(crate) fn tab_style() -> TabStyle {
    shape().tabs
}

/// Whether tabs fill their bar, where they have room.
pub(crate) fn tabs_fill() -> bool {
    matches!(shape().tabs, TabStyle::Macos | TabStyle::Adwaita)
}

/// Whether a tab's button to close it is at its left (WC-4).
pub(crate) fn tab_closes_at_left() -> bool {
    let side = match shape().tab_close {
        TabCloseSide::Auto => CloseSide::Auto,
        TabCloseSide::Left => CloseSide::Left,
        TabCloseSide::Right => CloseSide::Right,
    };
    window_chrome::closes_at_left(side, shape().tabs == TabStyle::Macos)
}

/// What lies over a panel on `under` that is dimmed.
pub(crate) fn dimming(under: Hsla) -> Hsla {
    let Shape {
        dim, dim_strength, ..
    } = shape();
    match dim {
        DimStyle::Fade => under.opacity(dim_strength),
        DimStyle::Shade => gpui::black().opacity(dim_strength),
    }
}

/// What lies over the window while a dialog is open, or `None` where
/// nothing does.
pub(crate) fn dialog_shade() -> Option<Hsla> {
    let shade = shape().dialog_shade;
    (shade > 0.).then(|| gpui::black().opacity(shade))
}

/// The room above or below something that is `pixels` at the usual spacing.
pub fn spaced(pixels: f32) -> Rems {
    scaled(pixels * shape().spacing)
}

/// The height of a row that is `pixels` high at the usual spacing, of which
/// `text` is its lines of text, which keep their height.
pub fn row_height(pixels: f32, text: f32) -> f32 {
    (pixels - text).mul_add(shape().spacing, text)
}

/// The gap between panels, or `None` where a line divides them.
pub fn gap() -> Option<f32> {
    Some(shape().gaps).filter(|gap| *gap > 0.)
}

/// The upper corners of tabs, or `None` where nobody set those of panels.
pub fn tab_corners() -> Option<Corner> {
    let set = shape().panel_corners.filter(|corners| *corners > 0.);
    set.map(|_| RADIUS_PANEL)
}

/// The gap between messages that each lie on a card, or `None` where they lie
/// on the panel.
pub fn message_cards() -> Option<f32> {
    shape().cards
}

/// Whether people's pictures are round whatever other corners are.
pub fn round_people() -> bool {
    shape().round_people
}

/// Whether controls have raised edges.
pub fn is_raised() -> bool {
    shape().raised
}

/// All four corners of a panel, round where there are gaps around panels.
pub fn panel_corners() -> Corners<bool> {
    let round = gap().is_some();
    Corners {
        top_left: round,
        top_right: round,
        bottom_right: round,
        bottom_left: round,
    }
}

/// What lies at a corner of a panel. GPUI clips what is in a panel to a
/// rectangle, so each ground, bar and veil there is round by itself.
pub trait InCorner: Styled + Sized {
    /// Round where the element lies `at` a corner of its panel.
    #[must_use]
    fn in_corner(self, at: Corners<bool>) -> Self {
        let round = |at: bool| -> AbsoluteLength {
            if at {
                Corner::InPanel.into()
            } else {
                px(0.).into()
            }
        };
        self.rounded_tl(round(at.top_left))
            .rounded_tr(round(at.top_right))
            .rounded_bl(round(at.bottom_left))
            .rounded_br(round(at.bottom_right))
    }
}

impl<E: Styled> InCorner for E {}

/// A bar at the edge of a panel: a header, tabs, a rail.
pub trait BarGround: Styled + ParentElement + Sized {
    /// The ground of a bar that lies `at` one or two corners of its panel,
    /// and has a line on the side away from them: below or above it with two
    /// corners, and at its right with one. It is as round there as the
    /// panel, also where the bar is less than two corners wide, to which GPUI
    /// would hold an element's own. Called before the bar gets its children.
    #[must_use]
    fn bar_ground(self, colour: Hsla, at: Corners<bool>) -> Self {
        let (above, below) = (
            at.top_left || at.top_right,
            at.bottom_left || at.bottom_right,
        );
        if !above && !below {
            return self.bg(colour);
        }
        let ground = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let round = Corner::InPanel.to_pixels(window.rem_size());
                let mut sheet = bounds;
                sheet.size.width = sheet.size.width.max(round * 2.);
                sheet.size.height = sheet.size.height.max(round * 2.);
                if below {
                    sheet.origin.y = bounds.bottom() - sheet.size.height;
                }
                let corners = at.map(|at| if *at { round } else { px(0.) });
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    window.paint_quad(fill(sheet, colour).corner_radii(corners));
                });
            },
        );
        let two = (at.top_left && at.top_right) || (at.bottom_left && at.bottom_right);
        let ground = ground.absolute().inset_0();
        let line = -OUTLINE.thick();
        self.child(match (two, above) {
            (false, _) => ground.right(line),
            (true, true) => ground.bottom(line),
            (true, false) => ground.top(line),
        })
    }
}

impl<E: Styled + ParentElement> BarGround for E {}

/// What makes a card of the panel it is laid over: its corners in `behind`,
/// the colour of the gap or none, with the shadow that falls there, and its
/// raised edges. The panel's own box has to clip it. What is in the panel
/// leaves the corners free ([`InCorner`]); where nothing shows through they
/// are covered whatever is there.
pub fn card(behind: Option<Hsla>) -> Div {
    let round = RADIUS_PANEL.design();
    let radius = scaled(round);
    // The panel's shadow lies under the corners, about as strong as this.
    let reach = shape().panel_shadows;
    let shade = if reach > 0. { PANEL_SHADOW * 0.3 } else { 0. };
    let ground = behind.unwrap_or_else(gpui::transparent_black);
    let covers = shade + ground.a * (1. - shade);
    let colour = Hsla {
        a: covers,
        ..super::tinted(ground, gpui::black(), shade / covers.max(f32::EPSILON))
    };
    let cover = || {
        div()
            .absolute()
            .inset(-radius)
            .border(radius)
            .border_color(colour)
            .rounded(scaled(2. * round))
    };
    div()
        .absolute()
        .inset_0()
        .child(raised_frame())
        .when(round > 0. && covers > 0., |d| d.child(cover()))
}

/// How strong a panel's shadow is.
const PANEL_SHADOW: f32 = 0.18;

/// The places of the panels in this frame, for their shadows.
pub(crate) type Cards = Rc<RefCell<Vec<Bounds<Pixels>>>>;

/// The shadows of all `cards`, each of which is to hold [`marks_card`], for
/// the box around them, whose edge is a gap away from them. With `under` it is
/// painted before all of them, so that none falls on another panel, and
/// without it after them, and each shadow then ends with the gap: something
/// shows through the panels, and must not show a shadow.
pub(crate) fn shadows(cards: &Cards, under: bool) -> Option<AnyElement> {
    let reach = shape().panel_shadows;
    let gap = gap().filter(|_| reach > 0.)?;
    let cards = Rc::clone(cards);
    let drawn = canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let rem = window.rem_size();
            let long = |design: f32| scaled(design).to_pixels(rem);
            let ink = hsla(0., 0., 0., PANEL_SHADOW);
            let shadow = [shadow(ink, reach * 0.2, reach, 0.)];
            let corners = RADIUS_PANEL.to_pixels(rem);
            let around = long(gap);
            for card in cards.borrow().iter() {
                if under {
                    window.paint_drop_shadows(*card, Corners::all(corners), &shadow);
                    continue;
                }
                for strip in strips_around(*card, around) {
                    window.with_content_mask(Some(ContentMask { bounds: strip }), |window| {
                        window.paint_drop_shadows(*card, Corners::all(corners), &shadow);
                    });
                }
            }
        },
    );
    Some(
        div()
            .absolute()
            .inset(-scaled(gap))
            .overflow_hidden()
            .child(drawn.size_full())
            .into_any_element(),
    )
}

/// What is `wide` around `card` on each side: above and below it as wide as
/// it is with its corners, and left and right of it.
fn strips_around(card: Bounds<Pixels>, wide: Pixels) -> [Bounds<Pixels>; 4] {
    let across = size(card.size.width + wide * 2., wide);
    let beside = size(wide, card.size.height);
    let (left, top) = (card.left() - wide, card.top() - wide);
    [
        Bounds::new(point(left, top), across),
        Bounds::new(point(left, card.bottom()), across),
        Bounds::new(point(left, card.top()), beside),
        Bounds::new(point(card.right(), card.top()), beside),
    ]
}

/// Tells [`shadows`] where the panel is that it is laid over.
pub(crate) fn marks_card(cards: &Cards) -> impl IntoElement + use<> {
    let cards = Rc::clone(cards);
    canvas(
        move |bounds, _, _| cards.borrow_mut().push(bounds),
        |_, (), _, _| (),
    )
    .absolute()
    .inset_0()
}

/// The raised edges of a panel, inside its frame.
fn raised_frame() -> Div {
    let mut frame = div().absolute().inset(FRAME.thick()).rounded(RADIUS_PANEL);
    frame.style().box_shadow = Some(edges(0., false));
    frame
}

/// What an element's shadow says about it.
pub trait Depth: Styled + Sized {
    /// The shadow of a sheet that floats over the rest, as far as
    /// `appearance.shape.shadows` has it reach.
    #[must_use]
    fn floats(mut self) -> Self {
        let reach = shape().shadows;
        let mut shadows = edges(shape().lines, false);
        if reach > 0. {
            let ink = hsla(0., 0., 0., 0.1);
            shadows.push(shadow(ink, reach * 2. / 3., reach, -reach / 5.));
            shadows.push(shadow(
                ink,
                reach * 4. / 15.,
                reach * 0.4,
                -reach * 4. / 15.,
            ));
        }
        self.style().box_shadow = Some(shadows);
        self
    }

    /// The edges of a control that can be pressed, where they are raised;
    /// `held` turns them round, as while it is pressed or on.
    #[must_use]
    fn stands_out(mut self, held: bool) -> Self {
        let edges = edges(shape().lines, held);
        if !edges.is_empty() {
            self.style().box_shadow = Some(edges);
        }
        self
    }

    /// The edges of a field that is typed in, which looks sunk in where the
    /// edges of buttons are raised.
    #[must_use]
    fn sinks_in(mut self) -> Self {
        let edges = sunken_edges();
        if !edges.is_empty() {
            self.style().box_shadow = Some(edges);
        }
        self
    }
}

impl<E: Styled> Depth for E {}

fn shadow(ink: Hsla, down: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow::new(px(0.), px(down), ink)
        .blur_radius(px(blur))
        .spread_radius(px(spread))
}

/// The edges of a field that is typed in: none where edges are flat.
pub(crate) fn sunken_edges() -> Vec<BoxShadow> {
    edges(shape().lines, true)
}

/// The light and the dark edge of what is raised, inside its outline of
/// `outline` pixels, which is drawn over them: none where edges are flat.
fn edges(outline: f32, held: bool) -> Vec<BoxShadow> {
    if !is_raised() {
        return Vec::new();
    }
    // On a dark surface a white edge shows far more than a black one.
    let (light, dark) = if DARK.get() {
        (hsla(0., 0., 1., 0.16), hsla(0., 0., 0., 0.55))
    } else {
        (hsla(0., 0., 1., 0.9), hsla(0., 0., 0., 0.3))
    };
    let (above, below) = if held { (dark, light) } else { (light, dark) };
    let by = outline + 1.;
    [(by, above), (-by, below)]
        .into_iter()
        .map(|(by, ink)| {
            let mut edge = BoxShadow::new(px(by), px(by), ink);
            edge.inset = true;
            edge
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use kyubi_settings::groups::OrAuto;

    use super::*;

    /// The defaults of the settings are Kyubi's own shape.
    #[test]
    fn the_usual_shape_is_the_default() {
        assert!(!set(&AppearanceShape::default()));
    }

    /// Square corners make everything square, and small things stay small.
    #[test]
    fn corners_follow_the_setting() {
        let of = |corners: u32| {
            let corners = corners.try_into().unwrap_or_default();
            let shape = AppearanceShape {
                corners,
                ..AppearanceShape::default()
            };
            set(&shape);
            [RADIUS_CONTROL, RADIUS_OVERLAY, RADIUS_SMALL, PILL].map(Corner::design)
        };
        assert_eq!(of(0), [0.; 4]);
        assert_eq!(of(5), [5., 8., 3., 9999.]);
        assert_eq!(of(16), [16., 19., 4.8, 9999.]);
        set(&AppearanceShape::default());
    }

    /// The focus keeps a line where the others are taken away, until it is
    /// taken away itself, and what is a line always has one (D1133).
    #[test]
    fn lines_can_go() {
        let of = |lines: u32, focus_line| {
            let shape = AppearanceShape {
                lines: lines.try_into().unwrap_or_default(),
                focus_line,
                ..AppearanceShape::default()
            };
            set(&shape);
            assert_eq!(FRAME.design(), OUTLINE.design());
            [OUTLINE, FOCUS, MARK].map(Line::design)
        };
        let given = |n: u32| OrAuto::try_from(n).unwrap_or(OrAuto::Auto);
        assert_eq!(of(1, OrAuto::Auto), [1.; 3]);
        assert_eq!(of(3, OrAuto::Auto), [3.; 3]);
        assert_eq!(of(0, OrAuto::Auto), [0., 1., 1.]);
        assert_eq!(of(0, given(0)), [0., 0., 1.]);
        assert_eq!(of(2, given(0)), [2., 0., 2.]);
        assert_eq!(of(1, given(4)), [1., 4., 1.]);
        of(0, OrAuto::Auto);
        set_framed(true);
        assert_eq!([OUTLINE, FRAME].map(Line::design), [0., 1.]);
        set_framed(false);
        set(&AppearanceShape::default());
    }
}
