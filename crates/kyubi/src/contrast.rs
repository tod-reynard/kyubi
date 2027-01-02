// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Asks the operating system whether the user wants high contrast, for
//! `appearance.colours.contrast` at `system`
//! ([D401](../../../docs/architecture.md#decision-records)).
//!
//! Windows and macOS answer a call at once, and `kyubi_ui::os_contrast` asks
//! them again. On Linux and FreeBSD the desktop's settings portal is asked
//! over the session bus, as GPUI asks it for light or dark, and says when the
//! setting changes; a desktop without a portal leaves the answer unknown.

use gpui::App;
#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
use kyubi_core::appearance::OsContrast;

/// Reads the system's answer, now and as it changes.
pub(crate) fn watch(cx: &mut App) {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    portal::watch(cx);
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    kyubi_ui::os_contrast::ask_with(ask, cx);
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
fn ask() -> OsContrast {
    match kyubi_platform::high_contrast() {
        Some(true) => OsContrast::High,
        Some(false) => OsContrast::Normal,
        None => OsContrast::Unknown,
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod portal {
    use ashpd::desktop::settings::{Contrast, Settings};
    use futures_util::StreamExt as _;
    use gpui::{App, AsyncApp};
    use kyubi_core::appearance::OsContrast;
    use tokio::sync::mpsc;

    /// Asks on GPUI's background threads and reports on its main one.
    ///
    /// Never on tokio: ashpd keeps one connection to the session bus for the
    /// whole program, and zbus ties a connection to the runtime of whoever
    /// opens it. GPUI asks the portal through the same one outside tokio, so
    /// a connection opened on tokio ends the program there (B814).
    pub(super) fn watch(cx: &mut App) {
        let (answers, mut received) = mpsc::unbounded_channel();
        cx.background_executor().spawn(ask(answers)).detach();
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Some(now) = received.recv().await {
                cx.update(|cx| kyubi_ui::os_contrast::report(now, cx));
            }
        })
        .detach();
    }

    /// The setting as it is, then each change. Listens before it asks, so
    /// that no change falls between the two. Ends when the portal cannot be
    /// reached or the app has quit.
    async fn ask(answers: mpsc::UnboundedSender<OsContrast>) -> ashpd::Result<()> {
        let settings = Settings::new().await?;
        let mut changes = settings.receive_contrast_changed().await?;
        let mut now = settings.contrast().await.map_or(OsContrast::Unknown, os);
        while answers.send(now).is_ok() {
            let Some(change) = changes.next().await else {
                break;
            };
            now = os(change);
        }
        Ok(())
    }

    fn os(contrast: Contrast) -> OsContrast {
        match contrast {
            Contrast::High => OsContrast::High,
            Contrast::NoPreference => OsContrast::Normal,
        }
    }
}
