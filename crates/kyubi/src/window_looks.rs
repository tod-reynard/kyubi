// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Asks the operating system whether it wants see-through windows, which
//! effects it can draw behind one, for the user's accent colour
//! ([D884, D1001](../../../docs/architecture.md#decision-records)), and what
//! its settings say of motion, text size, colour and fonts
//! ([D1220](../../../docs/architecture.md#decision-records)).
//!
//! Windows and macOS answer a call at once, and `kyubi_ui::os_window` asks
//! them again. On Linux and FreeBSD the settings portal has what the desktop
//! says and tells of its changes, and the Wayland compositor says once
//! whether it blurs; no desktop there has a common setting against
//! transparency, and X11 has no blur that GPUI asks for, but see-through
//! windows where a compositing manager runs.

use gpui::App;
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
use kyubi_core::rich_text::Rgb;
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
use kyubi_core::see_through::{Can, Transparency};
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
use kyubi_core::system_looks::Says;
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
use kyubi_ui::os_window::SystemWindow;

/// Reads the system's answer, now and as it changes.
pub(crate) fn watch(cx: &mut App) {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    desktop::watch(cx);
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    kyubi_ui::os_window::ask_with(ask, cx);
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn ask() -> SystemWindow {
    let looks = kyubi_platform::window_looks();
    SystemWindow {
        transparency: match looks.transparency {
            Some(true) => Transparency::On,
            Some(false) => Transparency::Off,
            None => Transparency::Unknown,
        },
        can: Can {
            wallpaper: looks.wallpaper,
            blur: looks.blur,
            // Windows and macOS compose every window.
            clear: true,
        },
        accent: looks
            .accent
            .map(|[red, green, blue]| Rgb { red, green, blue }),
        less_motion: says(looks.less_motion),
        without_colour: says(looks.without_colour),
        text_size: looks.text_size.and_then(percent),
        ..SystemWindow::default()
    }
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn says(answer: Option<bool>) -> Says {
    match answer {
        Some(true) => Says::Yes,
        Some(false) => Says::No,
        None => Says::Unknown,
    }
}

/// `factor` in whole percent, or `None` for a size that no system has.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "only a factor from 0 to 100 gets to the cast"
)]
fn percent(factor: f64) -> Option<u32> {
    (factor > 0. && factor <= 100.).then(|| (factor * 100.).round() as u32)
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod desktop {
    use ashpd::desktop::{Color, settings::Settings};
    use futures_util::StreamExt as _;
    use gpui::{App, AsyncApp};
    use kyubi_core::rich_text::Rgb;
    use kyubi_core::see_through::{Can, Transparency};
    use kyubi_core::system_looks::{Desktop, Says};
    use kyubi_ui::os_window::{self, SystemWindow};
    use tokio::sync::mpsc;
    use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
    use wayland_client::protocol::wl_registry::{self, WlRegistry};
    use wayland_client::{Connection, Dispatch, QueueHandle};
    use x11rb::protocol::xproto::ConnectionExt as _;

    /// The protocols GPUI blurs with (`gpui_platform_linux` 0.3.0,
    /// `wayland/client.rs`).
    const BLURS: [&str; 2] = [
        "ext_background_effect_manager_v1",
        "org_kde_kwin_blur_manager",
    ];

    /// The settings every desktop should have
    /// (<https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html>).
    const COMMON: &str = "org.freedesktop.appearance";
    /// GNOME's own, which its portal passes on.
    const GNOME: &str = "org.gnome.desktop.interface";
    /// GNOME's own for accessibility.
    const GNOME_A11Y: &str = "org.gnome.desktop.a11y.interface";
    /// KDE's own begin with this.
    const KDE: &str = "org.kde.kdeglobals.";

    /// Asks on GPUI's background threads, never on tokio, as `contrast` does
    /// and for its reason (B814), and reports on the main one. GPUI itself
    /// hears of the text size, which it reads from the portal too.
    pub(super) fn watch(cx: &mut App) {
        let (answers, mut received) = mpsc::unbounded_channel();
        cx.background_executor().spawn(ask(answers)).detach();
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Some(now) = received.recv().await {
                cx.update(|cx| report(now, cx));
            }
        })
        .detach();
        cx.on_text_scale_factor_change(|cx| report(os_window::now(cx), cx))
            .detach();
    }

    fn report(mut now: SystemWindow, cx: &mut App) {
        now.text_size = super::percent(f64::from(cx.text_scale_factor()));
        os_window::report(now, cx);
    }

    /// What the compositor can do, then the desktop's settings as they are
    /// and after each change. Ends when the portal cannot be reached or the
    /// app has quit.
    async fn ask(answers: mpsc::UnboundedSender<SystemWindow>) -> ashpd::Result<()> {
        let (blur, clear) = match blurs() {
            Some(blur) => (blur, true),
            None => (false, is_composed()),
        };
        let mut now = SystemWindow {
            transparency: Transparency::Unknown,
            can: Can {
                wallpaper: false,
                blur,
                clear,
            },
            desktop: desktop(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()),
            ..SystemWindow::default()
        };
        if answers.send(now.clone()).is_err() {
            return Ok(());
        }
        let settings = Settings::new().await?;
        // Listened for before they are read, so that no change falls between
        // the two.
        let mut changes = settings.receive_setting_changed().await?;
        loop {
            read(&settings, &mut now).await;
            if answers.send(now.clone()).is_err() {
                return Ok(());
            }
            loop {
                let Some(change) = changes.next().await else {
                    return Ok(());
                };
                let of = change.namespace();
                if [COMMON, GNOME, GNOME_A11Y].contains(&of) || of.starts_with(KDE) {
                    break;
                }
            }
        }
    }

    /// Reads what the portal passes on. A desktop has few of these, and one
    /// it lacks is no answer.
    async fn read(settings: &Settings, now: &mut SystemWindow) {
        now.accent = settings.accent_color().await.ok().and_then(|c| rgb(&c));
        let common = settings.read::<u32>(COMMON, "reduced-motion").await;
        let gnome = settings.read::<bool>(GNOME, "enable-animations").await;
        let kde = settings
            .read::<String>("org.kde.kdeglobals.KDE", "AnimationDurationFactor")
            .await;
        now.less_motion = any(&[
            common.ok().map(|wish| wish == 1),
            gnome.ok().map(|on| !on),
            kde.ok().and_then(|factor| stands_still(&factor)),
        ]);
        let shapes = settings
            .read::<bool>(GNOME_A11Y, "show-status-shapes")
            .await;
        now.without_colour = any(&[shapes.ok()]);
        let keys = match now.desktop {
            Desktop::Kde => [
                ("org.kde.kdeglobals.General", "font"),
                ("org.kde.kdeglobals.General", "fixed"),
            ],
            _ => [(GNOME, "font-name"), (GNOME, "monospace-font-name")],
        };
        for ((of, key), font) in keys.into_iter().zip(&mut now.fonts) {
            *font = settings.read::<String>(of, key).await.ok().map(Into::into);
        }
    }

    /// Whether one of a desktop's settings asks for something: yes where one
    /// does, no where one says that it doesn't.
    fn any(answers: &[Option<bool>]) -> Says {
        if answers.contains(&Some(true)) {
            Says::Yes
        } else if answers.contains(&Some(false)) {
            Says::No
        } else {
            Says::Unknown
        }
    }

    /// Whether KDE's factor for how long animations take leaves none.
    fn stands_still(factor: &str) -> Option<bool> {
        factor.trim().parse::<f64>().ok().map(|factor| factor <= 0.)
    }

    /// The desktop that `XDG_CURRENT_DESKTOP` names, which is a list of names
    /// with colons between them, such as `ubuntu:GNOME`.
    fn desktop(names: &str) -> Desktop {
        let named = |name: &str| names.split(':').any(|n| n.eq_ignore_ascii_case(name));
        if named("KDE") {
            Desktop::Kde
        } else if named("GNOME") {
            Desktop::Gnome
        } else {
            Desktop::Linux
        }
    }

    /// The portal's colour, or `None` where a part is out of range, which is
    /// how it says that none is set.
    fn rgb(colour: &Color) -> Option<Rgb> {
        let byte = |share: f64| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "only a share from 0 to 1 gets here"
            )]
            let byte = (0. ..=1.)
                .contains(&share)
                .then(|| (share * 255.).round() as u8);
            byte
        };
        Some(Rgb {
            red: byte(colour.red())?,
            green: byte(colour.green())?,
            blue: byte(colour.blue())?,
        })
    }

    /// Whether the compositor of a Wayland session blurs what is behind a
    /// window, or `None` where the session is no Wayland one.
    fn blurs() -> Option<bool> {
        let connection = Connection::connect_to_env().ok()?;
        let globals = registry_queue_init::<Heard>(&connection);
        Some(globals.is_ok_and(|(globals, _)| offers(&globals)))
    }

    /// Whether a compositing manager runs on the X11 screen, without which a
    /// see-through window shows black. It holds this selection while it does
    /// (Extended Window Manager Hints, `_NET_WM_CM_Sn`).
    fn is_composed() -> bool {
        let owner = || -> Result<u32, Box<dyn std::error::Error>> {
            let (connection, screen) = x11rb::connect(None)?;
            let name = format!("_NET_WM_CM_S{screen}");
            let atom = connection.intern_atom(false, name.as_bytes())?.reply()?;
            Ok(connection.get_selection_owner(atom.atom)?.reply()?.owner)
        };
        owner().is_ok_and(|owner| owner != x11rb::NONE)
    }

    fn offers(globals: &GlobalList) -> bool {
        globals.contents().with_list(|list| {
            list.iter()
                .any(|global| BLURS.contains(&global.interface.as_str()))
        })
    }

    /// Hears of later changes to the list, which nothing waits for.
    struct Heard;

    impl Dispatch<WlRegistry, GlobalListContents> for Heard {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;

        /// Each of a distribution's names for its desktop counts.
        #[test]
        fn a_desktop_is_known_by_its_name() {
            assert!(desktop("ubuntu:GNOME") == Desktop::Gnome);
            assert!(desktop("KDE") == Desktop::Kde);
            assert!(desktop("sway") == Desktop::Linux);
            assert!(desktop("") == Desktop::Linux);
        }

        /// One setting that asks for less motion is enough, and a desktop
        /// without any of them has not said no.
        #[test]
        fn one_setting_is_enough() {
            assert!(any(&[Some(false), None, Some(true)]) == Says::Yes);
            assert!(any(&[None, Some(false)]) == Says::No);
            assert!(any(&[None, None]) == Says::Unknown);
            assert_eq!(stands_still("0"), Some(true));
            assert_eq!(stands_still("0.5"), Some(false));
            assert_eq!(stands_still("slow"), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::percent;

    /// A size that no system has is no answer.
    #[test]
    fn text_sizes_are_whole_percents() {
        assert_eq!(percent(1.), Some(100));
        assert_eq!(percent(2.25), Some(225));
        assert_eq!(percent(1.0001), Some(100));
        assert_eq!(percent(0.), None);
        assert_eq!(percent(f64::NAN), None);
    }
}
