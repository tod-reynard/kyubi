// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A context menu in a window of its own, as the system draws its menus
//! ([D1225](../../../../docs/architecture.md#decision-records)), where
//! `labs.native_menus` asks for it and the system can.
//!
//! The menu stays in the window it is of, at the same place and with the
//! keys, its actions, its roles and its IDs, but is drawn there as nothing.
//! The small window lies exactly over that place, draws the same entries and
//! takes the pointer. So the keys, a screen reader and `kyubi-ctl` meet one
//! menu, whichever way it is drawn, and a press in the small window is acted
//! on in the other.

use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, FocusHandle, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Render, Styled as _, Subscription, WeakEntity, Window,
    WindowBounds, WindowHandle, WindowKind, WindowOptions, canvas, div,
};

use super::Workspace;
use super::context_menu::ContextMenu;
use crate::emoji::faces::EmojiFaces as _;
use crate::theme::{OUTLINE, TEXT, Tokens, fonts, scaled};

/// Where a menu is drawn.
pub(super) enum Lift {
    /// In the window it is of.
    Within,
    /// In a window of its own, once its place is known.
    Wanted,
    /// In a window of its own, which is being opened.
    Opening,
    /// In this one.
    Open(WindowHandle<MenuWindow>),
}

/// Whether this system can draw a menu in a window of its own that looks as
/// its own do and takes no keys.
fn can_lift() -> bool {
    #[cfg(test)]
    if let Some(can) = tests::CAN.get() {
        return can;
    }
    #[cfg(windows)]
    return kyubi_platform::draws_behind();
    #[cfg(not(windows))]
    false
}

/// What the small window needs to look like the menu of the other.
#[cfg_attr(
    not(windows),
    expect(dead_code, reason = "Windows alone is asked to draw it")
)]
pub(super) struct Look {
    tokens: Tokens,
    /// Whether the window may be in no picture of the screen (D42).
    hide: bool,
    dark: bool,
}

impl Workspace {
    /// Whether a menu opens in a window of its own.
    pub(super) fn lifts_menus(&self, cx: &App) -> bool {
        can_lift() && self.labs(cx).native_menus
    }

    /// How the window of a menu is to look.
    pub(super) fn menu_look(&self, cx: &App) -> Look {
        Look {
            tokens: self.tokens.clone(),
            hide: self.hides_from_capture(cx),
            dark: self.mode == kyubi_core::appearance::ThemeMode::Dark,
        }
    }
}

impl ContextMenu {
    /// Something that is drawn as nothing and tells where the menu is, while
    /// its window waits for that.
    pub(super) fn tells_place(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        if !matches!(self.lift, Lift::Wanted) {
            return None;
        }
        let menu = cx.weak_entity();
        let tell = canvas(
            |_, _, _| (),
            move |within, (), window, cx| {
                // The line around the menu is part of it.
                let bounds = within.dilate(OUTLINE.thick());
                window.defer(cx, move |window, cx| {
                    let _gone = menu.update(cx, |menu, cx| menu.open_outside(bounds, window, cx));
                });
            },
        );
        Some(tell.absolute().inset_0().into_any_element())
    }

    /// Whether the menu is drawn as nothing in the window it is of.
    pub(super) const fn is_lifted(&self) -> bool {
        !matches!(self.lift, Lift::Within)
    }

    /// Opens the menu's window over `place`, where the menu is in `window`.
    /// Where that fails, the menu is drawn in `window` after all.
    fn open_outside(
        &mut self,
        place: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !matches!(self.lift, Lift::Wanted) {
            return;
        }
        let Ok(look) = self.workspace.update(cx, |ws, cx| ws.menu_look(cx)) else {
            return;
        };
        self.lift = Lift::Opening;
        self.rem = window.rem_size();
        let over = Bounds::new(window.bounds().origin + place.origin, place.size);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(over)),
            display_id: window.display(cx).map(|display| display.id()),
            kind: WindowKind::PopUp,
            focus: false,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            titlebar: None,
            ..crate::own_frame(kyubi_settings::groups::WindowFrame::Integrated)
        };
        let menu = cx.weak_entity();
        let opening = cx.open_window(options, move |window, cx| {
            use gpui::AppContext as _;
            cx.new(|cx| MenuWindow::new(menu, window, cx))
        });
        cx.spawn(async move |menu, cx| {
            let opened = opening.await.ok().and_then(|outside| {
                let dressed = outside.update(cx, |_, window, _| dress(&look, window));
                if matches!(dressed, Ok(true)) {
                    return Some(outside);
                }
                // One that could be seen in a picture of the screen, or that
                // would take the keys, is no window for a menu.
                let _gone = outside.update(cx, |_, window, _| window.remove_window());
                None
            });
            let _gone = menu.update(cx, |menu, cx| {
                menu.lift = opened.map_or(Lift::Within, Lift::Open);
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether the pointer is on the menu's own window.
    pub(super) fn is_pointed_outside(&self, cx: &mut App) -> bool {
        let Lift::Open(outside) = self.lift else {
            return false;
        };
        let over = outside.update(cx, |_, window, _| window.is_window_hovered());
        over.unwrap_or(false)
    }

    /// Runs `act` with the window the menu is of: a press may come from the
    /// one it is drawn in, where nothing of the workspace is.
    pub(super) fn at_home(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        act: fn(&mut Self, &mut Window, &mut Context<'_, Self>),
    ) {
        let home: AnyWindowHandle = self.home;
        if window.window_handle() == home {
            return act(self, window, cx);
        }
        let menu = cx.weak_entity();
        cx.defer(move |cx| {
            let _gone = home.update(cx, |_, window, cx| {
                menu.update(cx, |menu, cx| act(menu, window, cx))
            });
        });
    }
}

/// Has the system draw `window` as a menu's, hidden from pictures of the
/// screen as the window it is of is. Says whether both went well.
fn dress(look: &Look, window: &mut Window) -> bool {
    let hidden = crate::capture::apply(window, look.hide);
    if look.hide && hidden.is_err() && !cfg!(test) {
        return false;
    }
    dressed(look, window)
}

#[cfg(windows)]
fn dressed(look: &Look, window: &mut Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let (_, through) = look.tokens.menu_sheet();
    window.set_background_appearance(if through {
        gpui::WindowBackgroundAppearance::MicaBackdrop
    } else {
        gpui::WindowBackgroundAppearance::Opaque
    });
    let edge = crate::theme::to_rgb(look.tokens.border);
    let dress = kyubi_platform::MenuDress {
        edge: [edge.red, edge.green, edge.blue],
        through,
        dark: look.dark,
    };
    let handle = HasWindowHandle::window_handle(window).ok();
    let Some(RawWindowHandle::Win32(raw)) = handle.map(|handle| handle.as_raw()) else {
        // GPUI's test window has no handle.
        return cfg!(test);
    };
    kyubi_platform::dress_menu(raw.hwnd.get(), dress).is_ok()
}

#[cfg(not(windows))]
fn dressed(_look: &Look, _window: &mut Window) -> bool {
    cfg!(test)
}

/// The small window.
pub(super) struct MenuWindow {
    menu: WeakEntity<ContextMenu>,
    /// Has the keys here if the system gives them to this window all the same.
    focus: FocusHandle,
    _watching: Vec<Subscription>,
}

impl MenuWindow {
    fn new(menu: WeakEntity<ContextMenu>, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let watching = menu.upgrade().map_or_else(Vec::new, |menu| {
            vec![
                cx.observe(&menu, |_, _, cx| cx.notify()),
                // It ends with the menu, however that was closed.
                cx.observe_release_in(&menu, window, |_, _, window, _| window.remove_window()),
            ]
        });
        if watching.is_empty() {
            window.remove_window();
        }
        Self {
            menu,
            focus,
            _watching: watching,
        }
    }
}

impl Render for MenuWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        crate::a11y::Pressables::begin_frame(window, cx);
        let sheet = self.menu.upgrade().map(|menu| {
            menu.update(cx, |menu, cx| {
                window.set_rem_size(menu.rem);
                menu.sheet(Some(&self.focus), window, cx)
            })
        });
        div()
            .size_full()
            .debug_selector(|| "menu-window".to_owned())
            .font_family(fonts::interface())
            .emoji_faces()
            .text_size(scaled(TEXT))
            .children(sheet)
    }
}

#[cfg(test)]
#[path = "menu_window_tests.rs"]
mod tests;
