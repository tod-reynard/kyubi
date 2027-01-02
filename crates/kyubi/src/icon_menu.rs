// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The entry "Choose a profile" in the menu of kyubi's icon
//! ([D1341](../../../docs/architecture.md#decision-records)).
//!
//! On Windows it is a task of the icon's jump list, which Windows keeps and
//! shows while kyubi does not run, and which starts `kyubi --choose-profile`.
//! On macOS it is in the Dock's menu while kyubi runs. On Linux the desktop
//! file has it (`packaging/linux/kyubi.desktop`), and nothing is done here.
//!
//! What the system keeps lies on the disk for anybody to read, so the entry
//! names no profile and no account, and is the same for every kyubi.

use gpui::App;
use kyubi_core::dirs::RootSource;

/// Writes the entry, where this kyubi is one the user's own menu may lead to.
#[cfg(windows)]
pub(crate) fn install(source: RootSource, automation: bool, cx: &App) {
    use kyubi_matrix::log_events;
    use kyubi_platform::taskbar::{Task, set_tasks};

    // The list is one for the whole user.
    if !kyubi_core::outside_link::takes_part(source, automation) {
        return;
    }
    cx.background_executor()
        .spawn(async {
            let entry = Task {
                title: kyubi_ui::CHOOSE_PROFILE,
                argument: crate::start_again::CHOOSE_PROFILE,
            };
            let written = std::env::current_exe()
                .and_then(|program| set_tasks(kyubi_ui::notify::APP_ID, &program, &[entry]));
            if let Err(e) = written {
                tracing::warn!(
                    name: log_events::TASKBAR_MENU_FAILED,
                    os_error = e.raw_os_error().unwrap_or_default()
                );
            }
        })
        .detach();
}

/// Puts it into the Dock's menu, which is this process's own.
#[cfg(target_os = "macos")]
pub(crate) fn install(_source: RootSource, automation: bool, cx: &App) {
    if !automation {
        cx.set_dock_menu(vec![gpui::MenuItem::action(
            kyubi_ui::CHOOSE_PROFILE,
            kyubi_ui::actions::profile::Choose,
        )]);
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) const fn install(_source: RootSource, _automation: bool, _cx: &App) {}

#[cfg(test)]
mod tests {
    use crate::start_again::CHOOSE_PROFILE;

    /// The desktop file starts what this program understands, under the same
    /// name as elsewhere.
    #[test]
    fn the_desktop_file_has_the_same_entry() {
        let file = include_str!("../../../packaging/linux/kyubi.desktop");
        let lines: Vec<&str> = file.lines().collect();
        let group = "[Desktop Action choose-profile]";
        let at = lines.iter().position(|line| *line == group);
        let at = at.expect("the action's group");
        assert!(lines[..at].contains(&"Actions=choose-profile;"));
        assert!(lines[at..].contains(&format!("Name={}", kyubi_ui::CHOOSE_PROFILE).as_str()));
        assert!(lines[at..].contains(&format!("Exec=kyubi {CHOOSE_PROFILE}").as_str()));
    }
}
