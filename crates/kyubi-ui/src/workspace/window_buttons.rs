// SPDX-FileCopyrightText: 2024 - 2026 Longbridge <https://longbridge.com>
// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later AND Apache-2.0
//
// Origin: gpui-component 1.0.0 (crates.io), src/title_bar.rs, `WindowControl`
// and `WindowControls`, Apache-2.0. Kyubi's changes: the width is measured in
// text units, so that it follows the interface zoom (D170); a button hides
// what is behind it from the mouse, since it stands within the bar's drag
// area; on Linux a button is a target of hint mode (D122), and close quits;
// a screen reader can press one on every system (B348); no right-to-left
// order; the looks of other systems, and another end of the bar (D1223).

//! The window's own buttons in the window bar: minimize, maximize or
//! restore, and close. gpui-component's title bar draws them at a width
//! fixed in pixels, which stays behind when the bar and the icons grow with
//! the interface zoom (B123), so kyubi draws its own.
//!
//! On Windows the system carries out a press, told by the button's
//! `WindowControlArea` which one it is; elsewhere the button does. A screen
//! reader's press goes to the button on both, since it comes from no place
//! in the window that Windows could ask about (B348). macOS
//! draws its own buttons at a size of its own, and so does a system that
//! puts a title bar of its own over the window: there is nothing to draw
//! then. Who draws them, in which look and where is the core's to say
//! (component 202).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Decorations, Div, Hsla, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Pixels, Role, Stateful, StatefulInteractiveElement as _, Styled as _,
    Window, WindowButton, WindowButtonLayout, WindowControlArea, div, px, rgb,
};
use gpui_component::{ActiveTheme as _, Sizable as _};
use kyubi_core::system_looks::Desktop;
use kyubi_core::window_chrome::{
    Button, Drawer, Has, Look, Placement, Stand, Style, drawer, moved_to, stand,
};
use kyubi_settings::groups::{ControlsPlacement, ControlsStyle};

use crate::a11y::Pressable as _;
use crate::actions;
use crate::assets::{Icon, icon_path};
use crate::os_window;
use crate::theme::{PILL, scaled};

/// What is asked of the window's buttons: `appearance.window.controls_style`
/// and `appearance.window.controls_placement`.
pub(super) type Asked = (ControlsStyle, ControlsPlacement);

/// The width of one button of `look`.
const fn width(look: Look) -> f32 {
    match look {
        // Near the height of the bar.
        Look::Theme | Look::Adwaita => 34.,
        Look::Fluent => 46.,
        Look::MacOs => 20.,
        Look::Breeze => 30.,
    }
}

/// An end of the window bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Left,
    Right,
}

/// The window's buttons as they are drawn at one end of the bar.
pub(super) struct Drawn {
    /// Them, in a row.
    pub(super) row: AnyElement,
    /// How wide the row is, in design pixels.
    pub(super) wide: f32,
}

/// Who draws the buttons of `window`, where `asked` is asked of them.
fn drawn_by((style, placement): Asked, window: &Window) -> Drawer {
    let style = match style {
        ControlsStyle::Theme => Style::Theme,
        ControlsStyle::System => Style::System,
        ControlsStyle::Fluent => Style::Fluent,
        ControlsStyle::Macos => Style::MacOs,
        ControlsStyle::Adwaita => Style::Adwaita,
        ControlsStyle::Breeze => Style::Breeze,
    };
    drawer(
        style,
        place(placement),
        os_window::desktop(),
        is_framed(window),
    )
}

const fn place(placement: ControlsPlacement) -> Placement {
    match placement {
        ControlsPlacement::System => Placement::System,
        ControlsPlacement::Left => Placement::Left,
        ControlsPlacement::Right => Placement::Right,
        ControlsPlacement::None => Placement::Hidden,
    }
}

/// Hides the lights of macOS where Kyubi draws the window's buttons itself,
/// or nobody does, and shows them where they are what is `asked` for.
#[cfg(target_os = "macos")]
pub(super) fn settle_lights(asked: Asked, window: &Window) {
    kyubi_platform::lights::show(matches!(drawn_by(asked, window), Drawer::System));
}

/// Only macOS has buttons of its own in Kyubi's bar.
#[cfg(not(target_os = "macos"))]
pub(super) const fn settle_lights(_asked: Asked, _window: &Window) {}

/// Whether the system draws a title bar of its own over `window`.
pub(super) fn is_framed(window: &Window) -> bool {
    if cfg!(target_os = "linux") {
        !matches!(window.window_decorations(), Decorations::Client { .. })
    } else {
        crate::opened_framed()
    }
}

/// Whether the bar keeps room at its left for the lights of macOS, which are
/// in it but are not Kyubi's.
pub(super) fn keeps_lights(asked: Asked, window: &Window) -> bool {
    os_window::desktop() == Desktop::MacOs
        && !is_framed(window)
        && !window.is_fullscreen()
        && matches!(drawn_by(asked, window), Drawer::System)
}

/// The buttons that stand at `end` of the window bar, in their order, or
/// none where Kyubi draws none there. A desktop on Linux says which end each
/// is at, unless `asked` puts all at one.
pub(super) fn window_buttons(end: End, asked: Asked, window: &Window, cx: &App) -> Option<Drawn> {
    let Drawer::Kyubi(look) = drawn_by(asked, window) else {
        return None;
    };
    // A tiling compositor may support neither of the first two.
    let supported = window.window_controls();
    let can = |button: &WindowButton| match button {
        WindowButton::Minimize => supported.minimize,
        WindowButton::Maximize => supported.maximize,
        WindowButton::Close => true,
    };
    let layout = layout(cx);
    let buttons: Vec<WindowButton> = match stand(place(asked.1), os_window::desktop()) {
        Stand::Listed => {
            let side = match end {
                End::Left => layout.left,
                End::Right => layout.right,
            };
            side.into_iter().flatten().filter(can).collect()
        }
        at @ (Stand::Left | Stand::Right) => {
            let left = matches!(at, Stand::Left);
            if left != (end == End::Left) {
                return None;
            }
            let all = layout.left.into_iter().chain(layout.right).flatten();
            let all: Vec<WindowButton> = all.filter(can).collect();
            let has = Has {
                minimize: all.contains(&WindowButton::Minimize),
                maximize: all.contains(&WindowButton::Maximize),
                close: all.contains(&WindowButton::Close),
            };
            let moved = moved_to(has, left).into_iter();
            moved
                .map(|button| match button {
                    Button::Minimize => WindowButton::Minimize,
                    Button::Maximize => WindowButton::Maximize,
                    Button::Close => WindowButton::Close,
                })
                .collect()
        }
    };
    let count = u8::try_from(buttons.len()).unwrap_or(u8::MAX);
    let last = buttons.len().checked_sub(1)?;
    // Round buttons stand a little in from the window's edge.
    let aside = match look {
        Look::Theme | Look::Fluent => 0.,
        Look::MacOs => 8.,
        Look::Adwaita | Look::Breeze => 4.,
    };
    // Only the outermost button meets the window's corner, which GPUI does
    // not clip its background to, and a pointer thrown there means it (D812).
    let corners = gpui_component::window_corner_radii(window, cx);
    let active = window.is_window_active();
    let buttons = buttons.into_iter().enumerate().map(|(i, which)| {
        let mut is = Drawing {
            look,
            corners: (px(0.), px(0.)),
            aside: (0., 0.),
            active,
        };
        match end {
            End::Left if i == 0 => {
                is.corners.0 = corners.top_left;
                is.aside.0 = aside;
            }
            End::Right if i == last => {
                is.corners.1 = corners.top_right;
                is.aside.1 = aside;
            }
            End::Left | End::Right => {}
        }
        button(which, is, window, cx)
    });
    let row = div()
        .group(LIGHTS)
        .flex()
        .flex_row()
        .flex_none()
        .h_full()
        .children(buttons)
        .into_any_element();
    Some(Drawn {
        row,
        wide: f32::from(count).mul_add(width(look), aside),
    })
}

/// The group of the buttons' hover: the lights of macOS all show their signs
/// while the pointer is on one.
const LIGHTS: &str = "window-buttons";

/// How a button is drawn.
#[derive(Clone, Copy)]
struct Drawing {
    look: Look,
    /// The corners of the window it lies at, upper left and upper right.
    corners: (Pixels, Pixels),
    /// The room between it and the window's left and right edge, which is
    /// part of it.
    aside: (f32, f32),
    /// Whether the window has the keys.
    active: bool,
}

#[cfg(target_os = "linux")]
fn layout(cx: &App) -> WindowButtonLayout {
    cx.button_layout()
        .unwrap_or_else(WindowButtonLayout::linux_default)
}

#[cfg(not(target_os = "linux"))]
fn layout(_cx: &App) -> WindowButtonLayout {
    WindowButtonLayout {
        left: [None; gpui::MAX_BUTTONS_PER_SIDE],
        right: [
            Some(WindowButton::Minimize),
            Some(WindowButton::Maximize),
            Some(WindowButton::Close),
        ],
    }
}

fn button(which: WindowButton, is: Drawing, window: &Window, cx: &App) -> AnyElement {
    let (id, label, icon, area) = match which {
        WindowButton::Minimize => (
            "kyubi.bar.minimize",
            "Minimize",
            Icon::Minimize,
            WindowControlArea::Min,
        ),
        WindowButton::Maximize if window.is_maximized() => (
            "kyubi.bar.maximize",
            "Restore",
            Icon::Restore,
            WindowControlArea::Max,
        ),
        WindowButton::Maximize => (
            "kyubi.bar.maximize",
            "Maximize",
            Icon::Maximize,
            WindowControlArea::Max,
        ),
        WindowButton::Close => (
            "kyubi.bar.close",
            "Close",
            Icon::Close,
            WindowControlArea::Close,
        ),
    };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .accessibility_id(id)
        .debug_selector(|| id.to_owned())
        .occlude()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(scaled(width(is.look) + is.aside.0 + is.aside.1))
        .pl(scaled(is.aside.0))
        .pr(scaled(is.aside.1))
        .h_full()
        .when(cfg!(target_os = "windows"), |d| {
            d.window_control_area(area).on_a11y_action(
                gpui::AccessibleAction::Click,
                move |_, window, cx| {
                    press(which, window, cx);
                },
            )
        })
        .when(cfg!(not(target_os = "windows")), |d| {
            d.pressable(id, move |_, window, cx| press(which, window, cx))
        })
        .map(|d| dressed(d, which, icon, is, cx))
        .into_any_element()
}

/// Gives a button of its look its ground and its sign.
fn dressed(
    button: Stateful<Div>,
    which: WindowButton,
    icon: Icon,
    is: Drawing,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let ink = theme.foreground;
    let closes = which == WindowButton::Close;
    let sign = |size: f32| {
        gpui_component::Icon::empty()
            .path(icon_path(icon))
            .size(scaled(size))
    };
    // In a window without the keys the signs are paler, as the systems have
    // them.
    let quiet = |d: Stateful<Div>| d.when(!is.active, |d| d.text_color(theme.muted_foreground));
    match is.look {
        Look::Theme => {
            let (text, hovered, pressed) = if closes {
                (theme.danger_foreground, theme.danger, theme.danger_active)
            } else {
                (
                    theme.secondary_foreground,
                    theme.secondary_hover,
                    theme.secondary_active,
                )
            };
            button
                .rounded_tl(is.corners.0)
                .rounded_tr(is.corners.1)
                .hover(|d| d.bg(hovered).text_color(text))
                .active(|d| d.bg(pressed).text_color(text))
                .child(gpui_component::Icon::empty().path(icon_path(icon)).small())
        }
        Look::Fluent => {
            let wash = |strong: f32| ink.opacity(strong);
            let (text, hovered, pressed) = if closes {
                let danger: Hsla = rgb(0x00C4_2B1C).into();
                (gpui::white(), danger, danger.opacity(0.9))
            } else {
                (theme.foreground, wash(0.06), wash(0.04))
            };
            quiet(button)
                .rounded_tl(is.corners.0)
                .rounded_tr(is.corners.1)
                .hover(|d| d.bg(hovered).text_color(text))
                .active(|d| d.bg(pressed).text_color(text))
                .child(sign(12.))
        }
        Look::Adwaita => {
            let wash = |strong: f32| ink.opacity(strong);
            let id = button_group(which);
            quiet(button).group(id).child(
                disc(24., wash(0.1))
                    .id("disc")
                    .group_hover(id, |d| d.bg(wash(0.15)))
                    .group_active(id, |d| d.bg(wash(0.3)))
                    .child(sign(13.)),
            )
        }
        Look::Breeze => {
            let (fill, text): (Hsla, Hsla) = if closes {
                (rgb(0x00DA_4453).into(), gpui::white())
            } else {
                (theme.foreground, theme.background)
            };
            let id = button_group(which);
            quiet(button).group(id).child(
                disc(20., gpui::transparent_black())
                    .id("disc")
                    .group_hover(id, |d| d.bg(fill).text_color(text))
                    .group_active(id, |d| d.bg(fill.opacity(0.8)).text_color(text))
                    .child(sign(12.)),
            )
        }
        Look::MacOs => {
            let light: Hsla = match which {
                _ if !is.active => ink.opacity(0.2),
                WindowButton::Close => rgb(0x00FF_5F57).into(),
                WindowButton::Minimize => rgb(0x00FE_BC2E).into(),
                WindowButton::Maximize => rgb(0x0028_C840).into(),
            };
            let on_light = gpui::black().opacity(0.6);
            button.child(
                disc(12., light).child(
                    div()
                        .invisible()
                        .group_hover(LIGHTS, gpui::Styled::visible)
                        .text_color(on_light)
                        .child(sign(8.)),
                ),
            )
        }
    }
}

/// The group of one button's hover.
const fn button_group(which: WindowButton) -> &'static str {
    match which {
        WindowButton::Minimize => "window-minimize",
        WindowButton::Maximize => "window-maximize",
        WindowButton::Close => "window-close",
    }
}

/// A round ground of `size`, in `colour`, with what is in its middle.
fn disc(size: f32, colour: Hsla) -> Div {
    div()
        .flex_none()
        .size(scaled(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(PILL)
        .bg(colour)
}

/// Does what a button says.
fn press(which: WindowButton, window: &mut Window, cx: &mut App) {
    match which {
        WindowButton::Minimize => window.minimize_window(),
        // GPUI's zoom on Windows maximizes and does not take it back.
        WindowButton::Maximize if window.is_maximized() && restore(window) => {}
        WindowButton::Maximize => window.zoom_window(),
        // Quitting saves the layout; a removed window does not.
        WindowButton::Close => window.dispatch_action(Box::new(actions::Quit), cx),
    }
}

/// Gives a maximized window its size back, and whether that was asked of
/// the system here.
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "ShowWindowAsync on the window kyubi-ui holds (D35)"
)]
fn restore(window: &Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SW_RESTORE, ShowWindowAsync};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return false;
    };
    let RawWindowHandle::Win32(raw) = handle.as_raw() else {
        return false;
    };
    let hwnd = HWND(raw.hwnd.get() as *mut core::ffi::c_void);
    // SAFETY: `hwnd` is the live top-level window GPUI created for `window`,
    // which the borrowed handle keeps alive for this call.
    unsafe { ShowWindowAsync(hwnd, SW_RESTORE) }.as_bool()
}

/// GPUI's zoom does it elsewhere.
#[cfg(not(windows))]
fn restore(_window: &Window) -> bool {
    false
}
