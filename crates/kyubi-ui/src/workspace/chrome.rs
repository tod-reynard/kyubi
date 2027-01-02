// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What frames the panels
//! ([design-language.md, Window](../../../../docs/design-language.md#window)):
//! the window bar, a tab group's tabs, and the icon
//! buttons and key caps they share with the panels. Each button dispatches
//! a named action that a key also reaches (D25), and says which in its
//! tooltip.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, Context, Corners, Entity, FontWeight, InteractiveElement as _,
    IntoElement as _, MouseButton, ParentElement as _, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, relative, transparent_black,
};
use gpui_base::input::InputState;
use gpui_component::TitleBar;
use kyubi_core::identity::{FocusMark, Frame, can_frame, focus_frame, mark_drawn};
use kyubi_core::layout::{Axis, DockPress, Layout, NodeId, NodeView, PanelId, Region};
use kyubi_core::thread_rules::RoomBadge;
use kyubi_core::window_chrome::{Centre, Edge, Stands, merges};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::groups::{TabOverflow, TabStyle};

use super::badges::Badged as _;
use super::context_menu::actions::{At, Open as OpenMenu, Subject};
use super::context_menu::{APP_MENU, HasMenu as _, side_of};
use super::identity::{Element, quiet_frame};
use super::key_tip::{Words, key_cap};
use super::navigator_view::id_text;
use super::pointing::Shows as _;
use super::status_bar::at_click;
use super::tab_row::{SHRUNK, TabRow};
use super::tab_style as tabs_as;
use super::window_buttons::{Drawn, End, keeps_lights, window_buttons};
use super::{PanelKind, SettingsOf, Workspace, node_name, region_name};
use crate::a11y::{self, Pressable as _};
use crate::accounts::{self, Reader};
use crate::actions::panel::What;
use crate::actions::{self, Side};
use crate::assets::{Icon, icon};
use crate::theme::{
    BarGround as _, InCorner as _, OUTLINE, Place, RADIUS_CONTROL, RADIUS_SMALL, scaled, shape,
    spaced,
};
use crate::views::ViewKind;
use kyubi_settings::theme::Token;

/// The height of the window bar.
pub(super) const WINDOW_BAR: f32 = 36.;
/// The least the window bar keeps free at each end for its mark and buttons,
/// on both sides alike so that the field between stays centred.
const BAR_ENDS: f32 = 240.;
/// The width of the window bar's field, where the window has room for it.
const BAR_FIELD: f32 = 360.;
/// The height it is drawn at. What a press on it takes is as high as the bar.
const BAR_FIELD_HIGH: f32 = 25.;
/// The IDs of its two halves.
const BAR_SWITCHER: &str = "kyubi.bar.switcher";
const BAR_PALETTE: &str = "kyubi.bar.palette";
/// The least width of that field while it is centred: its words.
const BAR_FIELD_LEAST: f32 = 210.;
/// The least width of the field between the bar's ends, in a window with no
/// room to centre it: enough to see and to press.
const BAR_FIELD_NARROW: f32 = 60.;
/// What the mark and the name take at the bar's left, their spaces included.
const BAR_NAME: f32 = 104.;
/// What the profile's button takes at most beside the name.
const BAR_PROFILE: f32 = 148.;
/// What the buttons that go back and forward take beside it.
const BAR_JUMPS: f32 = 63.;
/// The width below which the profile's button has little room for its name.
const BAR_PROFILE_ROOMY: f32 = 480.;

/// The least width the window bar has for a room's header (D1223).
const BAR_HEADER: f32 = 320.;

/// How wide the window bar is, in design pixels.
fn bar_room(window: &Window) -> f32 {
    // Where Kyubi decorates the window, a shadow stands around the frame.
    let shadow = gpui_component::window_paddings(window);
    let room = window.viewport_size().width - shadow.left - shadow.right;
    room / window.rem_size() * 16.
}

/// What the fuller end of the window bar takes, and so what stays
/// free at both while its field is centred: with a `profile` to switch and
/// `jumps`, the buttons that go back and forward, at its left, `buttons`
/// icon buttons at its right, and the window's own buttons, or the system's,
/// `left` wide at its left and `right` at its right.
fn bar_end((profile, jumps): (bool, bool), buttons: usize, (left, right): (f32, f32)) -> f32 {
    let buttons = u8::try_from(buttons).unwrap_or(u8::MAX);
    let profile = if profile { BAR_PROFILE } else { 0. };
    let jumps = if jumps { BAR_JUMPS } else { 0. };
    let start = BAR_NAME + profile + jumps + left;
    let end = 16. + f32::from(buttons) * 29. + right;
    start.max(end)
}

/// Whether a window bar `room` wide is too narrow to centre its field
/// between ends that take `end`. The field then stands between them, which
/// it would cover, and the name gives way to it.
fn bar_is_crowded(room: f32, end: f32) -> bool {
    room < BAR_FIELD_LEAST + 2. * end
}
/// The height of a tab bar.
pub(super) const TAB_BAR: f32 = 32.;
/// How opaque a button that would do nothing now is, such as that of a jump
/// that leads nowhere (D494).
pub(super) const NOWHERE: f32 = 0.4;

/// A dot that says a profile in the background has unread mentions. An
/// element of its own, because it reads the other workspaces, which it can
/// only once this one's `render` is over.
#[derive(gpui::IntoElement)]
struct ElsewhereDot {
    stage: gpui::WeakEntity<crate::stage::Stage>,
    tokens: crate::theme::Tokens,
}

impl gpui::RenderOnce for ElsewhereDot {
    fn render(self, _: &mut Window, cx: &mut App) -> impl gpui::IntoElement {
        let elsewhere = self
            .stage
            .upgrade()
            .is_some_and(|stage| stage.read(cx).mentions_elsewhere(cx));
        div().when(elsewhere, |d| {
            d.child(
                div()
                    .id("bar-profile-elsewhere")
                    .debug_selector(|| "bar-profile-elsewhere".to_owned())
                    .role(Role::Status)
                    .aria_label("Another profile has unread mentions")
                    .absolute()
                    .top(scaled(-2.))
                    .right(scaled(-2.))
                    .size(scaled(7.))
                    .rounded_full()
                    .bg(self.tokens.highlight_badge)
                    .shows(Token::HighlightBadge),
            )
        })
    }
}

impl Workspace {
    /// A button that is an icon alone: `label` is what a screen reader and
    /// its tooltip say, `on` whether what it toggles is on, if it toggles.
    /// A click brings `panel` forward first, when the button acts on one.
    pub(super) fn icon_button(
        &self,
        accessibility_id: String,
        which: Icon,
        label: impl Into<SharedString> + Copy,
        on: bool,
        panel: Option<u64>,
        action: Box<dyn Action>,
    ) -> Stateful<gpui::Div> {
        let tip = self.badge_tip(Words::say(label), panel, action.boxed_clone());
        self.icon_button_with(accessibility_id, which, label, on, panel, action)
            .key_tipped(tip)
    }

    /// [`Self::icon_button`] without its tooltip, for one that names the key
    /// of another action too.
    pub(super) fn icon_button_with(
        &self,
        accessibility_id: String,
        which: Icon,
        label: impl Into<SharedString>,
        on: bool,
        panel: Option<u64>,
        action: Box<dyn Action>,
    ) -> Stateful<gpui::Div> {
        let t = &self.tokens;
        div()
            .id(SharedString::from(accessibility_id.clone()))
            .role(Role::Button)
            .aria_label(label.into())
            .debug_selector(|| accessibility_id.clone())
            .pressable(accessibility_id, a11y::click_handler(panel, action))
            .cursor_pointer()
            .flex_none()
            .size(scaled(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .text_color(if on { t.text } else { t.text_muted })
            .when(on, |d| d.bg(t.selection).shows(Token::Selection))
            .when(!on, |d| d.hover(|d| d.bg(t.bar_hover())))
            .child(icon(which, 15.).text_color(if on { t.text } else { t.text_muted }))
    }

    /// [`Self::icon_button`] in the window bar: it is as high as the bar,
    /// so that a pointer thrown at the top of the screen is on it (D812),
    /// and looks like the others.
    pub(super) fn bar_button(
        &self,
        accessibility_id: String,
        which: Icon,
        label: &'static str,
        on: bool,
        action: Box<dyn Action>,
    ) -> Stateful<gpui::Div> {
        let t = &self.tokens;
        let colour = if on { t.text } else { t.text_muted };
        let tip = self.badge_tip(Words::say(label), None, action.boxed_clone());
        let group = SharedString::from(accessibility_id.clone());
        div()
            .id(group.clone())
            .group(group.clone())
            .role(Role::Button)
            .aria_label(label)
            .debug_selector(|| accessibility_id.clone())
            .pressable(accessibility_id, a11y::click_handler(None, action))
            .key_tipped(tip)
            .cursor_pointer()
            .flex_none()
            .h_full()
            .flex()
            .items_center()
            .child(
                div()
                    .size(scaled(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(RADIUS_CONTROL)
                    .when(on, |d| d.bg(t.selection))
                    .when(!on, |d| d.group_hover(group, |d| d.bg(t.bar_hover())))
                    .child(icon(which, 15.).text_color(colour)),
            )
    }

    /// The button at the end of panel `panel`'s filter field that empties
    /// it, `named` by what it clears; none while `input` is empty.
    pub(super) fn clear_button(
        &self,
        panel: u64,
        accessibility_id: String,
        named: &'static str,
        input: &Entity<InputState>,
        action: Box<dyn Action>,
        cx: &App,
    ) -> Option<AnyElement> {
        (!input.read(cx).value().is_empty()).then(|| {
            self.icon_button(
                accessibility_id,
                Icon::Close,
                named,
                false,
                Some(panel),
                action,
            )
            // It stands in a field one line high.
            .size(scaled(20.))
            .into_any_element()
        })
    }

    /// The button that hides dock `dock`, drawn at the end of the tab bar or
    /// the header of its panel `panel` (D160).
    pub(super) fn hide_dock_button(&self, dock: Region, panel: u64) -> AnyElement {
        let (side, which, label) = match dock {
            Region::Left => (Side::Left, Icon::Sidebar, "Hide the left dock"),
            Region::Right => (Side::Right, Icon::Expand, "Hide the right dock"),
            Region::Bottom => (Side::Bottom, Icon::BottomPanel, "Hide the bottom dock"),
            // The centre is no dock.
            Region::Centre => return div().into_any_element(),
        };
        self.icon_button(
            format!("kyubi.dock.{}.hide.{panel}", region_name(dock)),
            which,
            label,
            false,
            None,
            Box::new(actions::ToggleDock { side }),
        )
        .into_any_element()
    }

    /// A key, or keys pressed in turn, as a small cap.
    pub(super) fn key_cap(&self, keys: &str) -> gpui::Div {
        key_cap(&self.tokens, keys)
    }

    /// The window bar: the mark, the field that opens the command palette,
    /// and the buttons that show and hide the docks, and the window's own
    /// buttons ([`window_buttons`]) in gpui-component's `TitleBar`, which
    /// moves the window. The field lies over the bar, centred on the window
    /// whatever stands at either end, while there is room for it there
    /// ([`bar_is_crowded`]).
    pub(super) fn render_window_bar(&self, window: &Window, cx: &Context<'_, Self>) -> AnyElement {
        let resting = self.resting;
        let t = &self.tokens;
        // With no profile connected there is nothing for these to act on.
        let dock = |region: Region, side: Side, which: Icon, label: &'static str| {
            if resting {
                return None;
            }
            let shown = self.dock_is_drawn(region);
            // In every profile, whatever its docks hold (D1211): an empty one
            // gets the view that belongs there.
            let leads = self.layout.root(region).is_some() || ViewKind::first_in(region).is_some();
            let button = self
                .bar_button(
                    format!("kyubi.bar.dock.{}", region_name(region)),
                    which,
                    label,
                    shown,
                    Box::new(actions::ToggleDock { side }),
                )
                .aria_toggled(shown.into())
                .menu_of(Subject::Dock { side })
                .when(!leads, |d| d.opacity(t.fade(NOWHERE)));
            Some(button)
        };
        // One field in two halves: where to go, and what to do. In a window
        // with no room for its keys beside the bar's ends the halves keep
        // their words, and their tooltips say the keys.
        let room = bar_room(window);
        let settings = (!resting).then(|| {
            self.bar_button(
                "kyubi.bar.settings".to_owned(),
                Icon::Settings,
                "Settings",
                false,
                Box::new(actions::OpenSettings),
            )
        });
        let privacy = (!resting).then(|| self.render_privacy_button());
        let mut buttons: Vec<_> = [
            privacy,
            settings,
            dock(Region::Left, Side::Left, Icon::Sidebar, "Left dock"),
            dock(
                Region::Bottom,
                Side::Bottom,
                Icon::BottomPanel,
                "Bottom dock",
            ),
            dock(Region::Right, Side::Right, Icon::Expand, "Right dock"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let (own_left, own_right) = (
            window_buttons(End::Left, self.controls, window, cx),
            window_buttons(End::Right, self.controls, window, cx),
        );
        // The system's own buttons stand at the left on macOS, in a space that
        // the zoom leaves as it is.
        let lights = keeps_lights(self.controls, window);
        let system = if lights {
            gpui::px(80.) / window.rem_size() * 16.
        } else {
            0.
        };
        let wide = |own: &Option<Drawn>| own.as_ref().map_or(0., |own| own.wide);
        let taken = (wide(&own_left) + system, wide(&own_right));
        let (own_left, own_right) = (own_left.map(|own| own.row), own_right.map(|own| own.row));
        let chip = self.profile_chip(room >= BAR_PROFILE_ROOMY, cx);
        let end_of = |buttons| bar_end((chip.is_some(), !resting), buttons, taken);
        if !resting && !bar_is_crowded(room, end_of(buttons.len().max(2) + 1)) {
            buttons.insert(0, self.render_network_map_button());
        }
        // The settings', and the dashboard's, which may hold a number.
        let end = end_of(buttons.len().max(2));
        let crowded = bar_is_crowded(room, end);
        let end = end.max(BAR_ENDS);
        let roomy = room >= end * 2. + BAR_FIELD * 0.9;
        // Where a header has the field's place, a button goes where it went.
        if self.merged.is_some() {
            buttons.insert(
                0,
                self.bar_button(
                    BAR_SWITCHER.to_owned(),
                    Icon::Search,
                    "Go to a room, a space or a view",
                    false,
                    Box::new(actions::switcher::Open),
                ),
            );
        }
        // At the window's own corner the last button is what a pointer thrown
        // there means, so the space beside it is the button's too.
        let beside = scaled(8.);
        if own_right.is_none()
            && let Some(last) = buttons.pop()
        {
            buttons.push(last.pr(beside));
        }
        // Each half is as high as the bar, and the field drawn behind the two.
        let half = |id: &'static str, label: &'static str, action: Box<dyn Action>| {
            let tip = self.badge_tip(Words::say(label), None, action.boxed_clone());
            div()
                .id(id)
                .group(id)
                .role(Role::Button)
                .aria_label(label)
                .debug_selector(|| id.to_owned())
                .pressable(id, a11y::click_handler(None, action))
                .key_tipped(tip)
                .cursor_pointer()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
        };
        let words = |id: &'static str| {
            div()
                .w_full()
                .min_w_0()
                .h(scaled(BAR_FIELD_HIGH - 2.))
                .px(scaled(9.))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(8.))
                .group_hover(id, |d| d.bg(t.bar_hover()).text_color(t.text))
        };
        let search = div()
            .occlude()
            .map(|d| {
                if crowded {
                    d
                } else {
                    // The field gives way before the bar's ends do, down to
                    // its words, and never past its edge.
                    d.w(scaled(BAR_FIELD))
                        .min_w(scaled(BAR_FIELD_LEAST))
                        .flex_shrink(1000.)
                }
            })
            .overflow_hidden()
            .debug_selector(|| "bar-search".to_owned())
            .relative()
            .h_full()
            .px(gpui::px(1.))
            .flex()
            .flex_row()
            .items_center()
            .text_size(scaled(12.))
            .text_color(t.text_muted)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .h(scaled(BAR_FIELD_HIGH))
                            .rounded(RADIUS_CONTROL)
                            .border(OUTLINE)
                            .border_color(t.divider)
                            .bg(t.surface),
                    ),
            )
            .child(
                half(
                    BAR_SWITCHER,
                    "Go to a room, a space or a view",
                    Box::new(actions::switcher::Open),
                )
                .child(
                    words(BAR_SWITCHER)
                        .children(roomy.then(|| icon(Icon::Search, 13.).text_color(t.text_muted)))
                        .child(div().flex_1().min_w_0().truncate().child("Go to a room"))
                        .children(
                            self.frame_keys
                                .switcher()
                                .filter(|_| roomy)
                                .map(|k| self.key_cap(&k)),
                        ),
                ),
            )
            .child(
                div()
                    .flex_none()
                    .w(OUTLINE.thick())
                    .h(scaled(BAR_FIELD_HIGH - 2.))
                    .bg(t.divider),
            )
            .child(
                half(
                    BAR_PALETTE,
                    "Open the command palette",
                    Box::new(actions::palette::Open),
                )
                .child(
                    words(BAR_PALETTE)
                        .child(div().flex_1().min_w_0().truncate().child("Run a command"))
                        .children(
                            self.frame_keys
                                .palette()
                                .filter(|_| roomy)
                                .map(|k| self.key_cap(&k)),
                        ),
                ),
            );
        let header = self.merged.and_then(|panel| {
            let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
                return None;
            };
            let model = self.accounts.get(account)?;
            Some(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .debug_selector(|| "bar-header".to_owned())
                    .child(self.render_timeline_header(panel, account, room, model, cx))
                    .into_any_element(),
            )
        });
        // The ends then take what they need, and the header the rest.
        let crowded = crowded || header.is_some();
        let (between, over) = match (resting, crowded) {
            (true, _) => (None, None),
            (false, true) if header.is_some() => (header, None),
            // The bar's row is never narrower than what stands in it, so the
            // field lies over the space that the ends leave: its words would
            // push the buttons beside it out of a narrow window.
            (false, true) => {
                let space = div().relative().flex_1().h_full();
                let space = space.min_w(scaled(BAR_FIELD_NARROW));
                let field = search.absolute().inset_0();
                let space = space.mx(scaled(8.)).child(field);
                (Some(space.into_any_element()), None)
            }
            (false, false) => (None, Some(search.into_any_element())),
        };
        let bar = TitleBar::new()
            .window_controls(false)
            .h(scaled(WINDOW_BAR))
            .when(!shape::has_bar_line(), gpui::Styled::border_b_0)
            // On macOS the bar keeps room for the system's own buttons, and
            // elsewhere the mark has the corner.
            .when(!lights, gpui::Styled::pl_0)
            .children(own_left)
            .bg(t.through(Place::Bars, t.background))
            .text_color(t.text)
            .child(
                div()
                    .when(!crowded, gpui::Styled::flex_1)
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(8.))
                    .child(self.bar_mark(!crowded, lights))
                    .children(chip)
                    .children((!resting).then(|| self.jump_buttons())),
            )
            .children(between)
            .child(
                div()
                    .map(|d| if crowded { d.flex_none() } else { d.flex_1() })
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .h_full()
                    .when(own_right.is_some(), |d| d.pr(beside))
                    .child(
                        div()
                            .occlude()
                            .h_full()
                            .flex()
                            .flex_row()
                            .gap(scaled(3.))
                            .children(buttons),
                    ),
            )
            .children(own_right);
        div()
            .relative()
            .flex_none()
            .w_full()
            .debug_selector(|| "window-bar".to_owned())
            .child(bar)
            .children(over.map(|search| {
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .child(div().w(scaled(end)).flex_shrink(1.))
                    .child(search)
                    .child(div().w(scaled(end)).flex_shrink(1.))
            }))
            .into_any_element()
    }

    /// Kyubi's mark, with its `named` name where there is room for it. A
    /// click opens the menu of what acts on Kyubi as a whole (D810), for a
    /// hand on the mouse that would otherwise have to type a command's name.
    /// With no profile connected there is nothing for a menu to act on.
    /// The space before it, up to the window's corner, is part of it (D812).
    fn bar_mark(&self, named: bool, lights: bool) -> AnyElement {
        let t = &self.tokens;
        // The system's own buttons stand in that corner on macOS.
        let before = if lights { 0. } else { 12. };
        let named = named && self.app_named;
        let mark = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(scaled(8.))
            .debug_selector(|| "bar-mark".to_owned())
            .child(icon(Icon::Kamon, 17.).text_color(t.accent))
            .when(named, |d| {
                d.child(
                    div()
                        .text_size(scaled(13.5))
                        .font_weight(FontWeight::BOLD)
                        .child("Kyubi"),
                )
            });
        if self.resting {
            return mark.ml(scaled(before)).into_any_element();
        }
        let open = |at: Option<At>| OpenMenu {
            on: Some(Subject::App),
            at,
        };
        // The hover's ground stands around the mark, which stays where it was.
        let ground = mark
            .gap(scaled(6.))
            .px(scaled(4.))
            .py(spaced(3.))
            .rounded(RADIUS_CONTROL)
            .group_hover(APP_MENU, |d| d.bg(t.bar_hover()))
            .when(named, |d| {
                d.child(icon(Icon::ChevronDown, 11.).text_color(t.text_muted))
            });
        div()
            .id(APP_MENU)
            .group(APP_MENU)
            .role(Role::Button)
            .aria_label("Kyubi menu")
            .pressable(APP_MENU, move |event, window, cx| {
                window.dispatch_action(Box::new(open(Some(at_click(event)))), cx);
            })
            .menu_of(Subject::App)
            .key_tipped(self.badge_tip(Words::say("Kyubi menu"), None, Box::new(open(None))))
            .occlude()
            .cursor_pointer()
            .flex_none()
            .h_full()
            .flex()
            .items_center()
            .map(|d| {
                if before > 0. {
                    d.pl(scaled(before - 4.))
                } else {
                    d.ml(scaled(-4.))
                }
            })
            .mr(scaled(-4.))
            .child(ground)
            .into_any_element()
    }

    /// The buttons that go back and forward through what had the focus
    /// (D494), as the mouse's side buttons do. They are grey where there is
    /// nowhere to go, and a press then says so.
    fn jump_buttons(&self) -> gpui::Div {
        let t = &self.tokens;
        let jump = |id: &str, which: Icon, label: &'static str, action: Box<dyn Action>| {
            let leads = self.layout.can_jump(id == "back");
            self.bar_button(format!("kyubi.bar.{id}"), which, label, false, action)
                .when(!leads, |d| d.opacity(t.fade(NOWHERE)))
        };
        div()
            .occlude()
            .h_full()
            .flex()
            .flex_none()
            .flex_row()
            .gap(scaled(3.))
            .child(jump(
                "back",
                Icon::Back,
                "Back",
                Box::new(actions::JumpBack),
            ))
            .child(jump(
                "forward",
                Icon::Forward,
                "Forward",
                Box::new(actions::JumpForward),
            ))
    }

    /// The profile the window shows, by its label in its colour: a click
    /// opens the switcher under it. A dot on its corner says that a profile
    /// in the background has unread mentions. None in a window without a
    /// stage, or with no profile connected.
    fn profile_chip(&self, roomy: bool, cx: &App) -> Option<AnyElement> {
        let stage = self.stage.clone().filter(|_| !self.resting)?;
        let t = self.tokens.clone();
        let name = self.window_profile().to_owned();
        let title = crate::stage::title(&name, cx);
        let action = || Box::new(actions::profile::OpenSwitcher);
        let tip = self.badge_tip(Words::say("Switch profile"), None, action());
        let open = a11y::click_handler(None, action());
        let behind = stage.clone();
        Some(
            div()
                .id("bar-profile")
                .group("bar-profile")
                .role(Role::Button)
                .aria_label(format!("Profile {title}"))
                .debug_selector(|| "bar-profile".to_owned())
                .pressable("kyubi.bar.profile", move |event, window, cx| {
                    let shut = behind.upgrade();
                    if !shut.is_some_and(|stage| stage.read(cx).pressed_shut()) {
                        open(event, window, cx);
                    }
                })
                .menu_of(Subject::Profile { name: None })
                .key_tipped(tip)
                .occlude()
                .cursor_pointer()
                // As high as the bar, whose top it takes (D812).
                .h_full()
                .flex()
                .flex_none()
                .items_center()
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_none()
                        // In a narrow window the label is cut sooner.
                        .max_w(scaled(if roomy { 140. } else { 64. }))
                        .rounded(RADIUS_CONTROL)
                        .group_hover("bar-profile", |d| d.bg(t.bar_hover()))
                        .child(crate::stage::tag(&t, &name, &title))
                        .child(ElsewhereDot { stage, tokens: t }),
                )
                .into_any_element(),
        )
    }

    /// A panel's accessible title, which says when it is a preview: the
    /// slant of its name alone does not (WCAG 2.2 SC 1.3.1). A room's
    /// threads are told apart in it, as they are on their tabs.
    pub(super) fn marked_title(&self, panel: PanelId) -> String {
        let mut title = self.panel_title(panel);
        if let PanelKind::Thread(account, room, thread) = self.panel_kind(panel)
            && let Some(start) = self.thread_start(account, room, thread)
        {
            title = format!("{title}: {start}");
        }
        if self.gives_way(panel) {
            format!("{title}, preview")
        } else {
            title
        }
    }

    /// The user ID of the account panel `panel` is bound to, where the
    /// account is drawn by it: what its title and tooltip draw in the
    /// monospace face (D123).
    fn panel_account_id(&self, panel: PanelId) -> Option<&str> {
        self.panel_account(panel)
            .and_then(|a| self.accounts.get(a))
            .and_then(accounts::AccountModel::drawn_id)
    }

    /// A panel's name on its tab: the room alone, since the avatars beside
    /// it show the room and, where the tabs mix accounts, the account; what
    /// an account's view is, after the account's avatar; or the panel's
    /// title.
    pub(super) fn tab_title(&self, panel: PanelId) -> String {
        let kind = self.panel_kind(panel);
        let room = |account: usize, room| {
            self.accounts
                .get(account)
                .map_or_else(String::new, |a| a.room_name(room))
        };
        match kind {
            PanelKind::Timeline(a, r) => room(a, r),
            PanelKind::Members(a, r) => format!("Members · {}", room(a, r)),
            PanelKind::Manage(a, r) => format!("Manage · {}", room(a, r)),
            PanelKind::Several(_, context) => self
                .several
                .page(context)
                .map_or_else(String::new, |page| self.several_heading(page)),
            PanelKind::Search(..) => self.search_tab_text(panel),
            PanelKind::RoomInfo(a, r) => format!("About {}", room(a, r)),
            PanelKind::Person(a, person) => self
                .person_name(a, person)
                .unwrap_or_else(|| "Profile".to_owned()),
            PanelKind::Thread(a, r, thread) => match self.thread_start(a, r, thread) {
                // The tabs of a room's threads are told apart.
                Some(start) => format!("Thread · {start}"),
                None => format!("Thread · {}", room(a, r)),
            },
            PanelKind::ThreadList(a, r) => format!("Threads · {}", room(a, r)),
            PanelKind::Event(a, r, focus) if self.focused.preview(focus).is_some() => {
                format!("Preview · {}", self.preview_name(a, r, focus))
            }
            PanelKind::Event(a, r, _) => format!("Message · {}", room(a, r)),
            PanelKind::Source(a, r, _) => format!("Source · {}", room(a, r)),
            PanelKind::SpaceBrowser(context) => self.browser_name(context),
            PanelKind::Settings(SettingsOf::Room(a, r)) => format!("Settings · {}", room(a, r)),
            PanelKind::Verification(_) => "Verification".to_owned(),
            PanelKind::View(_) | PanelKind::Settings(SettingsOf::Window) | PanelKind::Kept(_) => {
                self.title_for(Reader::Eye, panel)
            }
        }
    }

    /// What a room's tab leads with: the room's avatar, or its initials
    /// where it has none, with the account's as a badge on it where the
    /// group's tabs are of more than one account (D496); `back` is the colour
    /// under them.
    /// The tab of a view of an account leads with the account's, and that of
    /// any other panel that is no room's has none, but the settings' has
    /// their icon.
    pub(super) fn tab_avatars(
        &self,
        panel: PanelId,
        mixed: bool,
        back: gpui::Hsla,
    ) -> Option<gpui::Div> {
        let p = panel.raw();
        // Larger under a badge, which covers a corner of it.
        let size = if mixed { 18. } else { 16. };
        // A space browser's leads with the space's.
        let browsed = match self.panel_kind(panel) {
            PanelKind::SpaceBrowser(context) => self
                .browsers
                .get(&context)
                .and_then(|b| b.room.map(|r| (b.account, r, b.name.clone()))),
            // The window's settings are of no account (D660).
            PanelKind::Settings(SettingsOf::Window) => {
                let settings = icon(Icon::Settings, 14.).text_color(self.tokens.text_muted);
                return Some(
                    div()
                        .flex_none()
                        .child(settings)
                        .debug_selector(|| format!("tab-{p}-settings")),
                );
            }
            // One of all accounts is of no single one.
            PanelKind::Search(..) if self.searches_all(panel) => {
                let search = icon(Icon::Search, 14.).text_color(self.tokens.text_muted);
                return Some(
                    div()
                        .flex_none()
                        .child(search)
                        .debug_selector(|| format!("tab-{p}-search")),
                );
            }
            PanelKind::Verification(account)
            | PanelKind::Search(account, None)
            | PanelKind::Several(account, _) => {
                let avatar = self.account_face(account, 16.);
                let avatar = avatar.debug_selector(|| format!("tab-{p}-account"));
                return Some(div().flex_none().child(avatar));
            }
            _ => None,
        };
        let (account, room, name) = browsed.or_else(|| {
            let (account, room) = self.panel_room(panel)?;
            let model = self.accounts.get(account);
            let name = model.map_or_else(String::new, |m| m.room_name(room));
            Some((account, room, name))
        })?;
        // A person's tab leads with the person, and the room is not named.
        let shown = if let PanelKind::Person(_, person) = self.panel_kind(panel) {
            let face = self.person_face(account, person)?;
            let name = self.person_name(account, person).unwrap_or_default();
            self.sender_face(account, room, face, &name, size)
        } else {
            let face = self.child_face(account, room).unwrap_or_default();
            self.room_face(account, room, face, &name, size)
        };
        let shown = shown.debug_selector(|| format!("tab-{p}-room"));
        Some(if mixed {
            let named = format!("tab-{p}-account");
            self.with_account(shown, account, back, named)
        } else {
            div().flex_none().child(shown)
        })
    }

    /// The number or the dot of `marks` on a tab (D505), as on a room's row
    /// in the room list (D1145), named after `of` for the tests. Both take
    /// the colour of `room`, whose tab it is, where the row's does.
    pub(super) fn tab_mark_of(
        &self,
        of: &str,
        marks: RoomBadge,
        room: Option<(usize, RoomKey)>,
    ) -> Option<gpui::Div> {
        let seed = room.and_then(|(account, room)| self.room_seed(account, room));
        if marks.count > 0 {
            let own = seed.and_then(|seed| self.identity(Element::RoomListUnread, seed));
            let name = format!("{of}-count");
            return Some(
                self.unread_pill(marks.count, marks.mentions > 0, own)
                    .debug_selector(|| name),
            );
        }
        marks.unread.then(|| {
            let name = format!("{of}-unread");
            self.own_dot(Element::RoomListUnread, seed)
                .debug_selector(|| name)
        })
    }

    /// Whether `panel` draws a header of its own, or needs none: a room, a
    /// list of rooms and the start panel (D205).
    fn names_itself(&self, panel: PanelId) -> bool {
        matches!(
            self.panel_kind(panel),
            PanelKind::Timeline(..) | PanelKind::View(ViewKind::Navigator | ViewKind::Start)
        )
    }

    /// Whether `panel` has the header [`Self::render_view_header`] draws: a
    /// view that is alone in a group of the centre, unless the group is
    /// zoomed and says so in its tab bar.
    pub(super) fn is_headed(&self, panel: PanelId) -> bool {
        self.layout.group_of(panel).is_some_and(|group| {
            self.alone(panel)
                && !self.names_itself(panel)
                && self.dock_of(group).is_none()
                && self.layout.zoomed() != Some(group)
                && self.merged != Some(panel)
        })
    }

    /// The panel whose header stands in the window bar in this frame, as the
    /// core decides it (WC-5): a room's, alone in the centre of a window that
    /// has room for it.
    pub(super) fn merging(&self, window: &Window) -> Option<PanelId> {
        let groups = self.layout.reading_order(Region::Centre);
        let group = groups.first().copied()?;
        let Some(NodeView::TabGroup { panels, active, .. }) = self.layout.node(group) else {
            return None;
        };
        let panel = panels.get(active).copied()?;
        let centre = Centre {
            groups: groups.len(),
            tabs: panels.len(),
            headed: matches!(self.panel_kind(panel), PanelKind::Timeline(..))
                && !self.has_tab_bar(group, &panels),
            zoomed: self.layout.zoomed().is_some(),
        };
        let roomy = bar_room(window) >= BAR_ENDS * 2. + BAR_HEADER;
        merges(self.merges_header, centre, roomy).then_some(panel)
    }

    /// The header of a view that is alone in its centre group, in place of a
    /// tab bar (D205): its name, slanted while it is a preview, and the
    /// buttons that keep and close it. Dragging it moves the panel (D100)
    /// and a double click keeps it (D99), as a room's header does.
    ///
    /// A thread view's says what its strip says under a tab bar, and has
    /// its buttons (D612). While messages of the thread are ticked, their
    /// bar takes its place, as in a room.
    fn render_view_header(&self, panel: PanelId, cx: &App) -> AnyElement {
        if let Some(bar) = self.thread_bar(panel) {
            return bar;
        }
        let t = &self.tokens;
        let p = panel.raw();
        let preview = self.gives_way(panel);
        let (what, acts) = self
            .thread_head(panel, cx)
            .map_or_else(Default::default, |head| (Some(head.what), head.buttons));
        let thread_view = what.is_some();
        let keep = actions::panel::KeepOpen { panel: Some(p) };
        let button = |name: &str, which, label, action| {
            self.icon_button(
                format!("kyubi.header.{p}.{name}"),
                which,
                label,
                false,
                Some(p),
                action,
            )
        };
        let grip = div().id(SharedString::from(format!("header-{p}")));
        let grip = self
            .draggable(grip, What::Panel(p), self.tab_title(panel))
            .on_click({
                let keep = keep.clone();
                move |event, window, cx| {
                    if event.click_count() > 1 {
                        window.dispatch_action(Box::new(keep.clone()), cx);
                    }
                }
            })
            .menu_of(Subject::Panel { panel: p })
            .tooltip(self.id_tip(
                self.title_for(Reader::Eye, panel),
                self.panel_account_id(panel).as_slice(),
            ))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(9.))
            .children(self.tab_avatars(panel, thread_view, t.surface))
            .child(
                div()
                    .id(SharedString::from(format!("header-{p}-title")))
                    .role(Role::Heading)
                    .aria_label(self.marked_title(panel))
                    .min_w_0()
                    .truncate()
                    .text_size(scaled(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(preview, gpui::Styled::italic)
                    .child(match self.panel_kind(panel) {
                        // What it is under says which thread it is.
                        PanelKind::Thread(..) => "Thread".into_any_element(),
                        _ => id_text(
                            self.tab_title(panel),
                            self.panel_account_id(panel).as_slice(),
                        )
                        .into_any_element(),
                    }),
            )
            .children(what);
        let close = Box::new(actions::panel::Close { panel: p });
        let ground = match self.layout.group_of(panel) {
            Some(_) => self.panel_ground(panel, t.surface),
            None => t.surface,
        };
        let veil = self.layout.group_of(panel).and_then(|g| self.bar_veil(g));
        div()
            .relative()
            .flex_none()
            .h(scaled(super::timeline_view::HEADER))
            .px(scaled(12.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(3.))
            .bar_ground(ground, Self::upper_corners())
            .border_b(OUTLINE)
            .border_color(t.divider)
            .debug_selector(|| format!("header-{p}"))
            .child(grip)
            .children(acts)
            .children(preview.then(|| button("keep", Icon::Keep, "Keep open", Box::new(keep))))
            .child(button("close", Icon::Close, "Close", close))
            .children(veil)
            .into_any_element()
    }

    /// Whether the rooms of `panels`, a group's, are seen through more than
    /// one account, so that each tab names its account too.
    pub(super) fn of_several_accounts(&self, panels: &[PanelId]) -> bool {
        let mut accounts = panels
            .iter()
            .filter_map(|panel| match self.panel_kind(*panel) {
                PanelKind::SpaceBrowser(context) => self.browsers.get(&context).map(|b| b.account),
                _ => self.panel_room(*panel).map(|(account, _)| account),
            });
        let first = accounts.next();
        accounts.any(|account| Some(account) != first)
    }

    /// Whether group `id` of `panels` has a tab bar drawn.
    fn has_tab_bar(&self, id: NodeId, panels: &[PanelId]) -> bool {
        // A zoomed group says so in its bar, so it always has one.
        let zoomed = self.layout.zoomed() == Some(id);
        match panels {
            [only] => {
                zoomed
                    || self.is_pinned(*only)
                    || self.dock_of(id).is_some() && !self.names_itself(*only)
            }
            _ => zoomed || panels.len() > 1,
        }
    }

    /// The corners of its card that `panel` lies at: the lower ones, and the
    /// upper ones where neither tabs nor a header stand over it. None where
    /// panels are no cards.
    pub(super) fn corners_of(&self, panel: PanelId) -> Corners<bool> {
        let group = self.layout.group_of(panel);
        let all = match group {
            Some(group) => Self::round_if(self.stands_apart(group)),
            None => shape::panel_corners(),
        };
        let topped = group.is_some_and(|group| {
            let Some(NodeView::TabGroup { panels, .. }) = self.layout.node(group) else {
                return false;
            };
            self.is_headed(panel) || self.has_tab_bar(group, &panels)
        });
        if topped {
            Corners {
                top_left: false,
                top_right: false,
                ..all
            }
        } else {
            all
        }
    }

    const fn round_if(round: bool) -> Corners<bool> {
        Corners {
            top_left: round,
            top_right: round,
            bottom_right: round,
            bottom_left: round,
        }
    }

    /// The corners of its card that a bar over a panel lies at.
    fn upper_corners() -> Corners<bool> {
        Corners {
            bottom_left: false,
            bottom_right: false,
            ..shape::panel_corners()
        }
    }

    /// A tab group's tabs. The bar is always in the accessibility tree. A
    /// room alone in its group names itself in its own header, which also
    /// closes it and is dragged, so no bar is drawn; nor is one for the
    /// navigator or the start panel alone. Any other panel has its tab
    /// drawn to be closed and dragged by, also alone.
    /// A preview's name is slanted, and a double click keeps it (D99). A tab
    /// is dragged, and dropped on, as `drag.rs` has it. What the tabs leave
    /// of the bar drags the group (D102). It stands beside the list that
    /// scrolls and not in it, so some of it is there however many tabs.
    pub(super) fn render_tabs(
        &self,
        id: NodeId,
        panels: &[PanelId],
        active: usize,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let count = panels.len();
        let dock = self.dock_of(id);
        let headed = match panels {
            [only] if self.is_headed(*only) => Some(*only),
            _ => None,
        };
        let zoomed = self.layout.zoomed() == Some(id);
        let drawn = self.has_tab_bar(id, panels);
        // Whether the digits choose among these tabs (D860).
        let numbered = self.group_of_tabs() == id;
        let mixed = self.of_several_accounts(panels);
        let overflow = self.tabs.overflow;
        let shrinks = overflow == TabOverflow::Shrink;
        let named_pins = self.tabs.pinned_names;
        let style = shape::tab_style();
        let fills = shape::tabs_fill() && overflow != TabOverflow::Wrap;
        let pinned = panels.iter().filter(|p| self.is_pinned(**p)).count();
        let tabs = panels.iter().enumerate().map(|(i, panel)| {
            let p = panel.raw();
            let pin = self.is_pinned(*panel);
            // A pinned tab shows its icon only, unless its name is asked for.
            let bare = pin && !named_pins;
            let shown = i == active;
            let preview = self.gives_way(*panel);
            let marks = self.panel_marks(*panel);
            let title = Self::with_marks(self.marked_title(*panel), marks);
            let title = if pin {
                format!("{title}, pinned")
            } else {
                title
            };
            let tab = div()
                .id(SharedString::from(format!("tab-{p}")))
                .role(Role::Tab)
                .aria_label(title)
                .aria_selected(shown)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .on_a11y_action(
                    gpui::AccessibleAction::Click,
                    a11y::select_handler(None, Box::new(actions::ActivatePanel { panel: p })),
                )
                .pressable(format!("kyubi.tab.{p}"), move |event, window, cx| {
                    window.dispatch_action(Box::new(actions::ActivatePanel { panel: p }), cx);
                    if event.click_count() > 1 {
                        let keep = actions::panel::KeepOpen { panel: Some(p) };
                        window.dispatch_action(Box::new(keep), cx);
                    }
                });
            if !drawn {
                return tab.into_any_element();
            }
            // A middle click closes the tab, a dock's too, and leaves the
            // focus where it was unless it was there (D160).
            let close = move |window: &mut Window, cx: &mut App| {
                window.dispatch_action(Box::new(actions::panel::Close { panel: p }), cx);
            };
            let back = if shown { t.surface } else { t.background };
            let avatar = self.tab_avatars(*panel, mixed, back);
            // A room's tab takes the room's colour on its name and on the
            // mark over it where their switches are on (D116).
            let room = self.panel_room(*panel);
            let named = room.and_then(|(a, r)| self.room_identity(Element::TabName, a, r));
            let rule = room
                .and_then(|(a, r)| self.room_identity(Element::TabIndicator, a, r))
                .unwrap_or(t.accent);
            // Its second half is the account's, where the tab says whose the
            // room is (D496).
            let whose = room
                .filter(|_| mixed)
                .and_then(|(a, _)| self.account_identity(Element::TabAccountIndicator, a));
            // A tab that gets narrower has its X only under the pointer, over
            // the end of its name, unless it is the one shown.
            let narrow = SharedString::from(format!("tab-{p}-over"));
            let over = (shrinks || style == TabStyle::Macos) && !shown && !pin;
            // A dock's tabs carry no X: the dock is hidden, and a panel of it
            // is closed by name, from its menu (D160). Nor does a pinned one.
            let closes = dock.is_none() && !pin;
            let crossed = closes && !over;
            let left = shape::tab_closes_at_left();
            let cross = closes.then(|| {
                div()
                    .id(SharedString::from(format!("tab-close-{p}")))
                    .role(Role::Button)
                    .aria_label("Close")
                    .pressable(format!("kyubi.tab.{p}.close"), move |_, window, cx| {
                        cx.stop_propagation();
                        close(window, cx);
                    })
                    .map(|d| {
                        let of = shown.then_some(p);
                        let tip = self.badge_tip(Words::say("Close"), of, Box::new(actions::Close));
                        // The key closes the tab that is shown.
                        if shown {
                            d.key_tipped(tip)
                        } else {
                            d.tooltip(tip.alone())
                        }
                    })
                    .size(scaled(17.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(RADIUS_SMALL)
                    .when(over, |d| {
                        d.absolute()
                            .map(|d| {
                                if left {
                                    d.left(scaled(6.))
                                } else {
                                    d.right(scaled(6.))
                                }
                            })
                            .top(scaled((TAB_BAR - 17.) / 2.))
                            .bg(t.bar_hover())
                            .invisible()
                            .group_hover(narrow.clone(), gpui::Styled::visible)
                    })
                    .hover(|d| d.bg(t.surface_raised))
                    .child(icon(Icon::Close, 10.).text_color(t.text_muted))
            });
            let (before, behind) = if left { (cross, None) } else { (None, cross) };
            // Where the X stands a tab keeps less room at that end.
            let (start, end) = match (crossed, left) {
                (true, true) => (6., 10.),
                (true, false) => (10., 6.),
                (false, _) => (10., 10.),
            };
            let tab = self.draggable(tab, What::Panel(p), self.tab_title(*panel));
            let tab = self.drop_tab(tab, (id, i), *panel, cx);
            let tab = tab
                .menu_of(Subject::Panel { panel: p })
                .when(numbered, |d| {
                    d.key_badge(self.focused_place(), move |_| {
                        vec![Box::new(actions::ActivateTab { tab: i + 1 })]
                    })
                })
                .map(|d| {
                    if pin {
                        d.on_mouse_up(
                            MouseButton::Middle,
                            cx.listener(|this, _, _, cx| this.say_pinned(cx)),
                        )
                    } else {
                        d.on_mouse_up(MouseButton::Middle, move |_, window, cx| {
                            close(window, cx);
                        })
                    }
                })
                .tooltip(self.id_tip(
                    self.title_for(Reader::Eye, *panel),
                    self.panel_account_id(*panel).as_slice(),
                ))
                .cursor_pointer()
                .relative()
                .flex_auto()
                .min_w_0()
                .map(|d| {
                    if overflow == TabOverflow::Wrap {
                        d.h(scaled(TAB_BAR))
                    } else {
                        d.h_full()
                    }
                })
                .when(!fills, |d| d.max_w(scaled(220.)))
                .group(narrow.clone())
                .debug_selector(|| format!("tab-{p}"))
                // As much room at both ends (B993): the X has some around
                // its sign, and only a tab that ends in one counts on that.
                .pl(scaled(start))
                .pr(scaled(end))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(7.))
                .map(|d| tabs_as::shaped(d, t, style, (i, active, count), &narrow))
                .text_size(scaled(12.5))
                .map(|d| {
                    if shown {
                        d.when(!tabs_as::are_pills(style), |d| d.bg(t.shown_tab()))
                            .shows(Token::Surface)
                            .text_color(t.text)
                            .font_weight(FontWeight::SEMIBOLD)
                            .children(tabs_as::rule(style, rule, whose, p))
                    } else {
                        let pills = tabs_as::are_pills(style);
                        d.text_color(t.text_muted).hover(|d| {
                            let d = d.text_color(t.text);
                            if pills { d } else { d.bg(t.bar_hover()) }
                        })
                    }
                })
                .children(before)
                .child(avatar.unwrap_or_else(|| self.tab_icon(&format!("tab-{p}"), *panel)))
                .children((!bare).then(|| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .debug_selector(|| format!("tab-{p}-name"))
                        .when(preview, gpui::Styled::italic)
                        .when_some(named, gpui::Styled::text_color)
                        .child(id_text(
                            self.tab_title(*panel),
                            self.panel_account_id(*panel).as_slice(),
                        ))
                }))
                .children(self.tab_mark_of(&format!("tab-{p}"), marks, room))
                // Where another has its X.
                .children((pin && !bare).then(|| {
                    icon(Icon::Pin, 11.)
                        .text_color(t.text_muted)
                        .debug_selector(|| format!("tab-{p}-pin"))
                }))
                .children(behind);
            // No tab is wider than what shows it, however narrow that is.
            div()
                .flex()
                .flex_row()
                .max_w(relative(1.))
                // The shown tab keeps its name whole while the others give
                // up theirs.
                .map(|d| {
                    if shrinks && !shown && !bare {
                        d.flex_shrink_1().min_w(scaled(SHRUNK))
                    } else {
                        d.flex_none()
                    }
                })
                .when(fills && !bare, |d| d.flex_grow(1.))
                .when(overflow != TabOverflow::Wrap, gpui::Styled::h_full)
                .child(tab)
                .into_any_element()
        });
        let bar = div().id(SharedString::from(format!("tabs-{}", node_name(id))));
        let shown = panels.get(active).map_or(0, PanelId::raw);
        let bar = Self::drop_bar(id, bar, cx)
            .debug_selector(|| format!("tabs-of-{shown}"))
            .role(Role::TabList)
            .aria_label("Tabs")
            .aria_expanded(true)
            .flex()
            .flex_row();
        if !drawn {
            return div()
                .flex_none()
                .child(bar.flex_none().children(tabs))
                .children(headed.map(|panel| self.render_view_header(panel, cx)))
                .into_any_element();
        }
        div()
            .flex_none()
            .flex()
            .flex_row()
            .map(|d| {
                if overflow == TabOverflow::Wrap {
                    d.min_h(scaled(TAB_BAR))
                } else {
                    d.h(scaled(TAB_BAR))
                }
            })
            .bar_ground(
                self.ground_in(id, panels.get(active).copied(), t.background),
                Self::upper_corners(),
            )
            // The tab that grows out of its panel has no line under it.
            .when(style != TabStyle::Fluent || t.high_contrast, |d| {
                d.border_b(OUTLINE).border_color(t.divider)
            })
            .child(TabRow::new(
                cx.weak_entity(),
                id,
                bar,
                tabs.collect(),
                (panels, active),
                pinned,
                overflow,
            ))
            .map(|d| {
                let rest = self.drop_rest(id, panels, active, cx);
                match dock.and_then(|dock| Some((dock, side_of(dock)?))) {
                    Some((dock, side)) => {
                        let shown = panels.get(active).map_or(0, PanelId::raw);
                        d.child(rest.menu_of(Subject::Dock { side })).child(
                            div()
                                .flex_none()
                                .px(scaled(3.))
                                .child(self.hide_dock_button(dock, shown)),
                        )
                    }
                    None => d.child(rest),
                }
            })
            .children(zoomed.then(|| self.unzoom_button(id, panels.get(active).copied())))
            .items_center()
            .relative()
            .children(self.bar_veil(id))
            .into_any_element()
    }

    /// The badge in a zoomed group's bar, which ends the zoom when pressed.
    fn unzoom_button(&self, id: NodeId, shown: Option<PanelId>) -> Stateful<gpui::Div> {
        let t = &self.tokens;
        let name = node_name(id);
        div()
            .id(SharedString::from(format!("unzoom-{name}")))
            .role(Role::Button)
            .aria_label("Zoomed. Show the other groups")
            .pressable(format!("kyubi.group.{name}.unzoom"), |_, window, cx| {
                window.dispatch_action(Box::new(actions::ToggleZoom), cx);
            })
            .key_tipped(self.badge_tip(
                Words::say("Show the other groups"),
                shown.as_ref().map(PanelId::raw),
                Box::new(actions::ToggleZoom),
            ))
            .debug_selector(|| "unzoom".into())
            .flex_none()
            .mx(scaled(6.))
            .px(scaled(6.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .text_size(scaled(11.5))
            .text_color(t.text_muted)
            .hover(|d| d.bg(t.bar_hover()).text_color(t.text))
            .child("Zoomed")
    }

    /// A collapsed group while it has no focus: a strip with the mark of
    /// its active tab, that tab's name where the strip lies flat, and how
    /// many tabs there are. A press focuses it, which draws it in full.
    pub(super) fn render_strip(
        &self,
        id: NodeId,
        panels: &[PanelId],
        active: usize,
        within: Option<Axis>,
    ) -> Option<AnyElement> {
        let panel = panels.get(active).copied()?;
        let t = &self.tokens;
        let p = panel.raw();
        let count = panels.len();
        // What is unread in any of its tabs, most of which it doesn't name.
        let marks = self.group_marks(panels);
        // Above or below its siblings it is a row, and else a column.
        let flat = within == Some(Axis::Vertical);
        let tab = div()
            .id(SharedString::from(format!("tab-{p}")))
            .role(Role::Tab)
            .aria_label(self.marked_title(panel))
            .aria_selected(true)
            .aria_position_in_set(active + 1)
            .aria_size_of_set(count)
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                a11y::select_handler(None, Box::new(actions::ActivatePanel { panel: p })),
            )
            .pressable(format!("kyubi.tab.{p}"), move |_, window, cx| {
                window.dispatch_action(Box::new(actions::ActivatePanel { panel: p }), cx);
            })
            .menu_of(Subject::Panel { panel: p })
            .tooltip(self.id_tip(
                self.title_for(Reader::Eye, panel),
                self.panel_account_id(panel).as_slice(),
            ))
            .debug_selector(|| format!("strip-{p}"))
            .cursor_pointer()
            .size_full()
            .flex()
            .items_center()
            .gap(scaled(7.))
            .overflow_hidden()
            .hover(|d| d.bg(t.bar_hover()).text_color(t.text))
            .map(|d| {
                if flat {
                    d.flex_row().px(scaled(10.))
                } else {
                    d.flex_col().py(spaced(8.))
                }
            })
            .children(self.tab_avatars(panel, false, t.background))
            .when(flat, |d| {
                d.child(div().min_w_0().truncate().child(id_text(
                    self.tab_title(panel),
                    self.panel_account_id(panel).as_slice(),
                )))
            })
            .child(div().flex_none().child(count.to_string()))
            .children(self.tab_mark_of(&format!("strip-{p}"), marks, None));
        let tabs = if count == 1 { "tab" } else { "tabs" };
        let strip = div()
            .id(SharedString::from(format!("tabs-{}", node_name(id))))
            .role(Role::TabList)
            .aria_label(Self::with_marks(
                format!("{count} {tabs}, collapsed"),
                marks,
            ))
            .aria_expanded(false)
            .size_full()
            .in_corner(shape::panel_corners())
            .bg(self.ground_in(id, panels.get(active).copied(), t.background))
            .text_size(scaled(12.5))
            .text_color(t.text_muted)
            .child(tab);
        Some(strip.into_any_element())
    }

    /// The colour of a group's frame, as the core decides it (UC-12, D117,
    /// D120): for the focused one of a split centre, the colour of the room
    /// its `active` panel shows, or the theme's accent where it shows none,
    /// or the accent or the text as `interface.panels.focus_mark` says, mixed
    /// into the theme's ordinary border ([`quiet_frame`], D141); nothing for
    /// a lone centre group or a group in a dock, which in a see-through
    /// window is the panel's own ground.
    pub(super) fn group_frame(&self, id: NodeId, active: Option<PanelId>) -> gpui::Hsla {
        let room = active
            .and_then(|panel| self.panel_room(panel))
            .and_then(|(account, room)| self.room_seed(account, room));
        let t = &self.tokens;
        let look = self.group_look(id, room);
        let own = match look {
            Frame::Clear | Frame::Dimmed | Frame::Muted => None,
            Frame::Accent => Some(t.accent),
            Frame::Neutral => Some(t.text),
            Frame::Identity(seed) => Some(t.hashed(seed)),
        };
        let edge = shape::panel_edge(self.stands_apart(id), own.is_some(), t.high_contrast);
        match edge {
            Edge::Focus => own.map_or_else(transparent_black, |own| quiet_frame(t, own)),
            Edge::Faint => t.divider,
            Edge::Strong => t.border,
            // Nothing else is painted under a frame, and here what lies behind
            // the window would show there bare (B914).
            // And one on the window itself has the window's ground to its end.
            Edge::Nothing
                if self.shows_through(id) || self.group_stands(id) == Stands::Embedded =>
            {
                match active {
                    Some(panel) => self.panel_ground(panel, t.surface),
                    None => self.ground_in(id, None, t.surface),
                }
            }
            Edge::Nothing => transparent_black(),
        }
    }

    /// Whether the focused panel can have a frame: the centre is split, and
    /// `interface.panels.focus_mark` draws one there.
    pub(super) fn can_frame(&self) -> bool {
        let groups = self.layout.reading_order(Region::Centre).len();
        can_frame(self.mark(), groups)
    }

    /// `interface.panels.focus_mark` as the core has it drawn in this look.
    fn mark(&self) -> FocusMark {
        use kyubi_settings::groups::FocusMark as Set;
        let mark = match self.focus_mark {
            Set::Room => FocusMark::Room,
            Set::Accent => FocusMark::Accent,
            Set::Neutral => FocusMark::Neutral,
            Set::Dim => FocusMark::Dim,
            Set::TabOnly => FocusMark::TabOnly,
            Set::Off => FocusMark::Off,
        };
        mark_drawn(mark, self.tokens.high_contrast)
    }

    /// How the core has tab group `id` drawn, whose active tab shows the
    /// room of seed `room`, by `interface.panels.focus_mark` (D117, D493, D414).
    fn group_look(&self, id: NodeId, room: Option<u64>) -> Frame {
        focus_frame(
            self.layout.region_of(id) == Some(Region::Centre),
            self.layout.reading_order(Region::Centre).len(),
            self.layout.focus() == id,
            self.mark(),
            room,
        )
    }

    /// The veil over tab group `id` where `interface.panels.focus_mark` dims it:
    /// the panels' own background, so that what is under it loses strength
    /// evenly, in a high-contrast theme too (D414), or a shade of black, as
    /// `appearance.shape.dim_style` has it (D1223). It takes no press, and a
    /// screen reader does not meet it.
    pub(super) fn veil(&self, id: NodeId) -> Option<gpui::Div> {
        (self.group_look(id, None) == Frame::Dimmed).then(|| {
            div()
                .absolute()
                .inset_0()
                .in_corner(Self::round_if(self.stands_apart(id)))
                .bg(shape::dimming(self.tokens.surface))
                .debug_selector(|| format!("group-{}-veil", node_name(id)))
        })
    }

    /// The same over the bar or the header alone of tab group `id`, where
    /// `interface.panels.focus_mark` is `tab-only` and another one has the focus
    /// (UC-14). What it lies over is `relative()`.
    pub(super) fn bar_veil(&self, id: NodeId) -> Option<gpui::Div> {
        (self.group_look(id, None) == Frame::Muted).then(|| {
            div()
                .absolute()
                .inset_0()
                .in_corner(Self::upper_corners())
                .bg(shape::dimming(self.tokens.background))
                .debug_selector(|| format!("group-{}-bar-veil", node_name(id)))
        })
    }

    /// Whether dock `region` is on screen, as its button and its menu say it
    /// (D491).
    pub(super) fn dock_is_drawn(&self, region: Region) -> bool {
        let (em, lines) = self.window_units;
        self.layout.dock_drawn(region, em, lines)
    }

    /// `workspace::ToggleDock`: brings dock `region` on screen, or puts it
    /// away, by what is drawn (D491).
    pub(super) fn press_dock(
        &mut self,
        region: Region,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (em, lines) = self.window_units;
        match self.layout.dock_press(region, em, lines) {
            DockPress::Hide | DockPress::Show => {
                self.edit(window, cx, |l| l.toggle_dock(region));
            }
            DockPress::Focus => self.edit(window, cx, |l| l.focus_dock(region)),
            // A dock with no panel gets the view that belongs in it (D1211).
            DockPress::Refuse => match ViewKind::first_in(region) {
                Some(ViewKind::ThemeEditor) => self.open_theme_editor(window, cx),
                Some(view) => self.open_in_bottom_dock(view, window, cx),
                // Such a dock cannot be focused, and that refusal says so.
                None => self.edit(window, cx, |l| l.focus_dock(region)),
            },
            DockPress::Leave => self.edit(window, cx, Layout::toggle_dock_focus),
        }
    }
}
