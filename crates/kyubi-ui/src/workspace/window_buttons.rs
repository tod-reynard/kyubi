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
// order.

//! The window's own buttons in the window bar: minimize, maximize or
//! restore, and close. gpui-component's title bar draws them at a width
//! fixed in pixels, which stays behind when the bar and the icons grow with
//! the interface zoom (B123), so kyubi draws its own.
//!
//! On Windows the system carries out a press, told by the button's
//! `WindowControlArea` which one it is; on Linux the button does. A screen
//! reader's press goes to the button on both, since it comes from no place
//! in the window that Windows could ask about (B348). macOS
//! draws its own buttons at a size of its own, and so does a Linux window
//! manager that decorates the window: there is nothing to draw then.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Decorations, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Pixels, Role, StatefulInteractiveElement as _, Styled as _, Window, WindowButton,
    WindowButtonLayout, WindowControlArea, div, px,
};
use gpui_component::{ActiveTheme as _, Sizable as _};

use crate::a11y::Pressable as _;
use crate::actions;
use crate::assets::{Icon, icon_path};
use crate::theme::scaled;

/// The width of one button, near the height of the bar.
const BUTTON: f32 = 34.;

/// An end of the window bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Left,
    Right,
}

/// The buttons that stand at `end` of the window bar, in their order, or
/// none where the system draws them. A desktop on Linux says which end each
/// is at.
pub(super) fn window_buttons(end: End, window: &Window, cx: &App) -> Option<AnyElement> {
    let ours = if cfg!(target_os = "linux") {
        matches!(window.window_decorations(), Decorations::Client { .. })
    } else {
        cfg!(target_os = "windows")
    };
    if !ours {
        return None;
    }
    let layout = layout(cx);
    let side = match end {
        End::Left => layout.left,
        End::Right => layout.right,
    };
    // A tiling compositor may support neither of the first two.
    let supported = window.window_controls();
    let buttons: Vec<WindowButton> = side
        .into_iter()
        .flatten()
        .filter(|button| match button {
            WindowButton::Minimize => supported.minimize,
            WindowButton::Maximize => supported.maximize,
            WindowButton::Close => true,
        })
        .collect();
    let last = buttons.len().checked_sub(1)?;
    // Only the outermost button at the right meets the window's corner,
    // which GPUI does not clip its background to.
    let corner = gpui_component::window_corner_radii(window, cx).top_right;
    let buttons = buttons.into_iter().enumerate().map(|(i, which)| {
        let outermost = end == End::Right && i == last;
        button(which, if outermost { corner } else { px(0.) }, window, cx)
    });
    Some(
        div()
            .flex()
            .flex_row()
            .flex_none()
            .h_full()
            .children(buttons)
            .into_any_element(),
    )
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

fn button(which: WindowButton, corner: Pixels, window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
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
    let (text, hovered, pressed) = if which == WindowButton::Close {
        (theme.danger_foreground, theme.danger, theme.danger_active)
    } else {
        (
            theme.secondary_foreground,
            theme.secondary_hover,
            theme.secondary_active,
        )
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
        .w(scaled(BUTTON))
        .h_full()
        .rounded_tr(corner)
        .hover(|d| d.bg(hovered).text_color(text))
        .active(|d| d.bg(pressed).text_color(text))
        .when(cfg!(target_os = "windows"), |d| {
            d.window_control_area(area).on_a11y_action(
                gpui::AccessibleAction::Click,
                move |_, window, cx| {
                    press(which, window, cx);
                },
            )
        })
        .when(cfg!(target_os = "linux"), |d| {
            d.pressable(id, move |_, window, cx| press(which, window, cx))
        })
        .child(gpui_component::Icon::empty().path(icon_path(icon)).small())
        .into_any_element()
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
