// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's icon in the taskbar or the dock: the badge that counts unread
//! messages that notify, and the flash when a notification is shown
//! ([D830 to D832](../../docs/architecture.md#decision-records)).
//!
//! What is counted, what the icon shows and when it flashes are the core's
//! (`kyubi_core::taskbar`, verification.md §152). The stage hands over what
//! each profile counts (`count`) and whether the window is active
//! (`active`), and each workspace's notifier says when it has shown a
//! notification (`notified`). There is one icon, so all of this is the
//! process's.
//!
//! GPUI 0.3.0 has no badge, and its `request_attention` cannot be ended or
//! made to last. So Windows and macOS are asked through `kyubi_platform`,
//! and a Linux desktop through what the binary installs
//! ([`LauncherGlobal`]), since it takes D-Bus. That happens in a task of its
//! own, outside of every update: Windows may deliver other messages to the
//! window during such a call.
//!
//! An automation session decides everything and shows nothing, as with
//! notifications (D64). Its snapshot says what the icon would show.

use std::rc::Rc;

use gpui::{App, AsyncApp, Global, Window};
use kyubi_core::taskbar::{
    self as core, Attention, Badge, BadgeProfiles, BadgeStyle, FlashAct, FlashEvent, FlashStyle,
    ProfileUnread,
};
use kyubi_settings::groups::{IconBadge, IconBadgeProfiles, IconFlash, Notifications};

use crate::notify::{self, Delivery};
use crate::settings::SettingsGlobal;

#[cfg(any(windows, test))]
mod picture;

/// What a Linux desktop is told of the icon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Launcher {
    /// The number on it; 0 for none.
    pub count: u64,
    /// Whether it asks for attention.
    pub urgent: bool,
}

/// How a Linux desktop is told, which the binary installs.
pub struct LauncherGlobal(pub Rc<dyn Fn(Launcher)>);

impl Global for LauncherGlobal {}

/// What the icon shows: the core's badge, and the number it stands for, which
/// a dock that draws no dot shows in its place. 0 with no badge.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Icon {
    badge: Badge,
    number: u64,
}

const BARE: Icon = Icon {
    badge: Badge::Nothing,
    number: 0,
};

/// What of the icon has changed since the system was last told.
#[derive(Default)]
struct Due {
    icon: Option<Icon>,
    /// Never [`FlashAct::Nothing`].
    flash: Option<FlashAct>,
}

struct Taskbar {
    attention: Attention,
    /// The total for the badge and the window's title.
    total: u64,
    icon: Icon,
    /// Whether there is a window, whose stage counts and whose button it is.
    open: bool,
    /// Whether the window is the active one.
    active: bool,
    /// Whether the icon flashes, or did and still asks for attention.
    flashing: bool,
    /// How many flashes were started.
    flashes: u64,
    /// The window whose button it is.
    place: desktop::Place,
    due: Due,
    /// Whether a task is on its way that tells the system of `due`.
    telling: bool,
}

impl Global for Taskbar {}

impl Default for Taskbar {
    fn default() -> Self {
        Self {
            attention: Attention::unasked(),
            total: 0,
            icon: BARE,
            open: false,
            active: false,
            flashing: false,
            flashes: 0,
            place: desktop::Place::default(),
            due: Due::default(),
            telling: false,
        }
    }
}

/// The settings of the icon, as the core reads them.
struct IconSettings {
    style: BadgeStyle,
    which: BadgeProfiles,
    flash: FlashStyle,
    /// Whether other unread messages have a dot.
    unread: bool,
}

/// Reads them: the defaults where they cannot be read.
fn settings(cx: &App) -> IconSettings {
    let group = cx
        .try_global::<SettingsGlobal>()
        .and_then(|settings| {
            // Each is one for all profiles, so any names them.
            settings
                .0
                .stack(&kyubi_settings::store::Context::Window {
                    profile: kyubi_core::settings::DEFAULT_PROFILE,
                })
                .and_then(|stack| stack.group::<Notifications>())
                .ok()
        })
        .unwrap_or_default();
    IconSettings {
        style: match group.badge {
            IconBadge::Number => BadgeStyle::Number,
            IconBadge::Dot => BadgeStyle::Dot,
            IconBadge::Off => BadgeStyle::Off,
        },
        which: match group.badge_profiles {
            IconBadgeProfiles::Active => BadgeProfiles::Active,
            IconBadgeProfiles::Shown => BadgeProfiles::Shown,
        },
        flash: match group.flash {
            IconFlash::Brief => FlashStyle::Brief,
            IconFlash::UntilOpened => FlashStyle::UntilOpened,
            IconFlash::Off => FlashStyle::Off,
        },
        unread: group.badge_unread,
    }
}

/// Takes what each profile whose accounts run counts now, and answers the
/// total for the window's title (TB-2).
pub(crate) fn count(profiles: &[ProfileUnread], window: &Window, cx: &mut App) -> u64 {
    let icon = settings(cx);
    let total = core::taskbar_total(profiles, icon.which);
    let other = core::other_unread(profiles, icon.which, icon.unread);
    let badge = core::badge(icon.style, total, other);
    let icon = Icon {
        badge,
        number: if badge == Badge::Nothing { 0 } else { total },
    };
    let taskbar = cx.default_global::<Taskbar>();
    taskbar.open = true;
    taskbar.place = desktop::Place::of(window);
    taskbar.total = total;
    if taskbar.icon != icon {
        taskbar.icon = icon;
        taskbar.due.icon = Some(icon);
    }
    // A flash ends when nothing is unread in any profile, counted or not.
    let everywhere = core::taskbar_total(profiles, BadgeProfiles::Active);
    step(FlashEvent::Total(everywhere), cx);
    tell(cx);
    total
}

/// Takes whether the window is the active one.
pub(crate) fn active(active: bool, cx: &mut App) {
    cx.default_global::<Taskbar>().active = active;
    if active {
        step(FlashEvent::Activated, cx);
        tell(cx);
    }
}

/// Takes that the window is gone. Its stage counts no more, so the icon shows
/// nothing, though the process may go on: to stop the profiles one by one, or
/// as macOS has it.
pub(crate) fn closed(cx: &mut App) {
    let taskbar = cx.default_global::<Taskbar>();
    taskbar.open = false;
    taskbar.active = false;
    taskbar.total = 0;
    // On Windows the button went with the window, and its handle may name
    // another program's by now.
    taskbar.place = desktop::Place::default();
    if taskbar.icon != BARE {
        taskbar.icon = BARE;
        taskbar.due.icon = Some(BARE);
    }
    step(FlashEvent::Total(0), cx);
    tell(cx);
}

/// Takes that a desktop notification was shown: `is_new` for one of a message
/// that had none. Without a window there is no button to flash.
pub(crate) fn notified(is_new: bool, cx: &mut App) {
    if !cx.default_global::<Taskbar>().open {
        return;
    }
    let style = settings(cx).flash;
    let window_active = cx.default_global::<Taskbar>().active;
    let event = FlashEvent::Notified {
        is_new,
        window_active,
        style,
    };
    step(event, cx);
    tell(cx);
}

/// One step of the core's flash (TB-5, TB-6).
fn step(event: FlashEvent, cx: &mut App) {
    let taskbar = cx.default_global::<Taskbar>();
    let (attention, act) = core::attention_step(taskbar.attention, event);
    taskbar.attention = attention;
    match act {
        FlashAct::Nothing => return,
        FlashAct::Brief | FlashAct::UntilOpened => {
            taskbar.flashing = true;
            taskbar.flashes = taskbar.flashes.saturating_add(1);
        }
        FlashAct::Stop => taskbar.flashing = false,
    }
    // The last of several is the one that counts.
    taskbar.due.flash = Some(act);
}

/// Tells the system of what has changed, unless the session withholds it.
fn tell(cx: &mut App) {
    let withheld = notify::delivery(cx) == Delivery::Withheld;
    let taskbar = cx.default_global::<Taskbar>();
    if withheld {
        taskbar.due = Due::default();
        return;
    }
    let changed = taskbar.due.icon.is_some() || taskbar.due.flash.is_some();
    if !changed || std::mem::replace(&mut taskbar.telling, true) {
        return;
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        let (due, place) = cx.update(|cx| {
            let taskbar = cx.default_global::<Taskbar>();
            taskbar.telling = false;
            (std::mem::take(&mut taskbar.due), taskbar.place)
        });
        desktop::tell(&due, place, cx);
    })
    .detach();
}

/// What the snapshot says of the icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconSnap {
    /// `none`, `dot` or `number`.
    pub badge: &'static str,
    /// The total that the window's title shows, and the badge where it is a
    /// number.
    pub total: u64,
    /// Whether it asks for attention.
    pub flashing: bool,
    /// How many times it has started to.
    pub flashes: u64,
}

/// The icon now, or what it would be where the session withholds it.
pub(crate) fn snap(cx: &App) -> IconSnap {
    let taskbar = cx.try_global::<Taskbar>();
    IconSnap {
        badge: match taskbar.map_or(Badge::Nothing, |t| t.icon.badge) {
            Badge::Nothing => "none",
            Badge::Dot => "dot",
            Badge::Count(_) => "number",
        },
        total: taskbar.map_or(0, |t| t.total),
        flashing: taskbar.is_some_and(|t| t.flashing),
        flashes: taskbar.map_or(0, |t| t.flashes),
    }
}

/// The window's title for a total.
pub(crate) fn title(total: u64) -> String {
    if total == 0 {
        "Kyubi".to_owned()
    } else {
        format!("({total}) Kyubi")
    }
}

/// What the badge says to a screen reader.
#[cfg(any(windows, test))]
fn spoken(icon: Icon) -> String {
    match (icon.badge, icon.number) {
        (Badge::Nothing, _) => String::new(),
        (Badge::Dot, _) => "Unread messages".to_owned(),
        (Badge::Count(_), 1) => "1 unread message".to_owned(),
        (Badge::Count(_), n) => format!("{n} unread messages"),
    }
}

#[cfg(windows)]
mod desktop {
    //! An overlay icon on the window's taskbar button, and its flashing.

    use gpui::{AsyncApp, Window};
    use kyubi_core::taskbar::{FlashAct, overlay};
    use kyubi_platform::taskbar::{self, Overlay};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    use super::{Due, picture, spoken};

    /// The window's handle and scale; none for one without a handle, as in a
    /// view test.
    #[derive(Clone, Copy, Default)]
    pub(super) struct Place(Option<(isize, f32)>);

    impl Place {
        pub(super) fn of(window: &Window) -> Self {
            let handle = HasWindowHandle::window_handle(window).ok();
            Self(handle.and_then(|handle| match handle.as_raw() {
                RawWindowHandle::Win32(raw) => Some((raw.hwnd.get(), window.scale_factor())),
                _ => None,
            }))
        }
    }

    pub(super) fn tell(due: &Due, place: Place, _cx: &mut AsyncApp) {
        let Some((window, scale)) = place.0 else {
            return;
        };
        if let Some(icon) = due.icon {
            let picture = picture::draw(overlay(icon.badge), scale).map(|picture| Overlay {
                size: picture.size,
                rgba: picture.rgba,
                text: spoken(icon),
            });
            // Without a taskbar there is nothing to show it on.
            let _shown = taskbar::set_overlay(window, picture);
        }
        match due.flash {
            Some(FlashAct::Brief) => taskbar::flash(window, false),
            Some(FlashAct::UntilOpened) => taskbar::flash(window, true),
            Some(FlashAct::Stop) => taskbar::stop_flash(window),
            Some(FlashAct::Nothing) | None => {}
        }
    }
}

#[cfg(target_os = "macos")]
mod desktop {
    //! The Dock tile's label, and its bouncing.

    use std::cell::RefCell;

    use gpui::{AsyncApp, Window};
    use kyubi_core::taskbar::{Badge, FlashAct};
    use kyubi_platform::dock::{self, Bounce};

    use super::Due;

    thread_local! {
        /// The bounce under way, which only the main thread has.
        static BOUNCE: RefCell<Option<Bounce>> = const { RefCell::new(None) };
    }

    /// The Dock has one icon for all windows. A field of nothing, since clippy
    /// refuses `Place::default()` for a struct without one, and the other
    /// systems' places need that call.
    #[derive(Clone, Copy, Default)]
    pub(super) struct Place(());

    impl Place {
        pub(super) const fn of(_window: &Window) -> Self {
            Self(())
        }
    }

    pub(super) fn tell(due: &Due, _place: Place, _cx: &mut AsyncApp) {
        if let Some(icon) = due.icon {
            let label = match icon.badge {
                Badge::Nothing => None,
                Badge::Dot => Some("•".to_owned()),
                Badge::Count(count) => Some(count.to_string()),
            };
            dock::set_label(label.as_deref());
        }
        let start = match due.flash {
            Some(FlashAct::Brief) => Some(false),
            Some(FlashAct::UntilOpened) => Some(true),
            Some(FlashAct::Stop) => None,
            Some(FlashAct::Nothing) | None => return,
        };
        // One bounce at a time: an earlier one would go on by itself.
        if let Some(earlier) = BOUNCE.take() {
            dock::stop_bounce(earlier);
        }
        BOUNCE.set(start.and_then(dock::bounce));
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod desktop {
    //! What the binary tells the desktop over D-Bus, and on X11 the window's
    //! urgency hint.

    use gpui::{AnyWindowHandle, AsyncApp, Window};
    use kyubi_core::taskbar::FlashAct;

    use super::{Due, Launcher, LauncherGlobal, Taskbar};

    #[derive(Clone, Copy, Default)]
    pub(super) struct Place(Option<AnyWindowHandle>);

    impl Place {
        pub(super) fn of(window: &Window) -> Self {
            Self(Some(window.window_handle()))
        }
    }

    pub(super) fn tell(due: &Due, place: Place, cx: &mut AsyncApp) {
        cx.update(|cx| {
            let taskbar = cx.default_global::<Taskbar>();
            let entry = Launcher {
                count: taskbar.icon.number,
                urgent: taskbar.flashing,
            };
            if let Some(launcher) = cx.try_global::<LauncherGlobal>() {
                (launcher.0)(entry);
            }
            let starts = matches!(due.flash, Some(FlashAct::Brief | FlashAct::UntilOpened));
            // GPUI has no such hint on Wayland. Activating the window ends
            // it, and GPUI has no call that does (TODO.md, "The taskbar's
            // icon: what is left").
            if starts
                && super::hints(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref())
                && let Some(window) = place.0
            {
                let _gone = window.update(cx, |_, window, _| window.request_attention());
            }
        });
    }
}

/// Whether an X11 desktop of the names `desktops` (`XDG_CURRENT_DESKTOP`,
/// parted by colons) is given the urgency hint: GNOME's shell answers it with
/// a notification of its own (D832).
#[cfg(not(any(windows, target_os = "macos")))]
fn hints(desktops: Option<&str>) -> bool {
    !desktops
        .unwrap_or_default()
        .split(':')
        .any(|name| name.eq_ignore_ascii_case("gnome"))
}

#[cfg(test)]
mod tests {
    use kyubi_core::taskbar::Badge;

    use super::{BARE, Icon, spoken};

    #[test]
    fn a_screen_reader_hears_the_whole_number() {
        let icon = |badge, number| Icon { badge, number };
        assert_eq!(spoken(BARE), "");
        assert_eq!(spoken(icon(Badge::Dot, 4)), "Unread messages");
        assert_eq!(spoken(icon(Badge::Count(1), 1)), "1 unread message");
        assert_eq!(spoken(icon(Badge::Count(120), 120)), "120 unread messages");
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn gnome_gets_no_urgency_hint() {
        for (desktops, hint) in [
            (None, true),
            (Some("KDE"), true),
            (Some("XFCE"), true),
            (Some("GNOME"), false),
            (Some("ubuntu:GNOME"), false),
        ] {
            assert_eq!(super::hints(desktops), hint, "{desktops:?}");
        }
    }
}
