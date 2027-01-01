// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Asks the operating system whether it wants see-through windows, which
//! effects it can draw behind one, and for the user's accent colour
//! ([D884, D1001](../../../docs/architecture.md#decision-records)).
//!
//! Windows and macOS answer a call at once, and `kyubi_ui::os_window` asks
//! them again. On Linux and FreeBSD the settings portal has the accent colour
//! and tells of its changes, and the Wayland compositor says once whether it
//! blurs; no desktop there has a common setting against transparency, and X11
//! has no blur that GPUI asks for, but see-through windows where a
//! compositing manager runs.

use gpui::App;
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
use kyubi_core::rich_text::Rgb;
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
use kyubi_core::see_through::{Can, Transparency};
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
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod desktop {
    use ashpd::desktop::{Color, settings::Settings};
    use futures_util::StreamExt as _;
    use gpui::{App, AsyncApp};
    use kyubi_core::rich_text::Rgb;
    use kyubi_core::see_through::{Can, Transparency};
    use kyubi_ui::os_window::SystemWindow;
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

    /// Asks on GPUI's background threads, never on tokio, as `contrast` does
    /// and for its reason (B814), and reports on the main one.
    pub(super) fn watch(cx: &mut App) {
        let (answers, mut received) = mpsc::unbounded_channel();
        cx.background_executor().spawn(ask(answers)).detach();
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Some(now) = received.recv().await {
                cx.update(|cx| kyubi_ui::os_window::report(now, cx));
            }
        })
        .detach();
    }

    /// What the compositor can do, then the accent colour as it is and each
    /// change. Ends when the portal cannot be reached or the app has quit.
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
            accent: None,
        };
        if answers.send(now).is_err() {
            return Ok(());
        }
        let settings = Settings::new().await?;
        let mut changes = settings.receive_accent_color_changed().await?;
        now.accent = settings.accent_color().await.ok().and_then(|c| rgb(&c));
        while answers.send(now).is_ok() {
            let Some(change) = changes.next().await else {
                break;
            };
            now.accent = rgb(&change);
        }
        Ok(())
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
}
