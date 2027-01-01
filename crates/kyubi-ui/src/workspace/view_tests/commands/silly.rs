// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the commands that put a face behind the message, which are
//! offered only where `writing.composer.silly_commands` is on (D469).

use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Options, Settings};

use super::*;
use crate::settings::SettingsGlobal;

/// Gives the window settings that no file holds, with the silly commands
/// `on`.
fn silly(w: &mut Window<'_>, on: bool) {
    let mut settings = Settings::load(Options {
        config: std::env::temp_dir().join("kyubi-no-such-directory"),
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the defaults")
    .with_memory_accounts();
    let acct = w.workspace.update(w.cx, |ws, _| ws.accounts[0].acct);
    let info = AccountInfo {
        profile: "default".to_owned(),
        network: kyubi_core::egress::NetworkPolicy::Direct,
    };
    settings.set_account(&acct.to_string(), info);
    settings
        .set_command_line("writing.composer.silly_commands", serde_json::json!(on))
        .expect("a setting");
    w.cx.update(|_, cx| cx.set_global(SettingsGlobal(settings)));
}

/// Off, as they are at first, they are in no list, nothing is sent, and the
/// answer names the setting. An escaped one is text as ever.
#[gpui::test]
fn silly_commands_are_off_until_asked_for(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for line in ["/shrug oh well", "/lenny", " /unflip"] {
        w.clear();
        w.typed(line);
        w.keys("enter");
        let name = line.trim().split(' ').next().unwrap_or_default();
        assert_eq!(
            w.said(),
            Some(format!(
                "Refused: {name} is off. Turn on \u{201c}Silly commands\u{201d} in the settings, or \
                 start with // to send the text"
            ))
        );
        assert_eq!(w.text(), line);
    }
    w.clear();
    // A slip of one of them is not led there.
    w.typed("/shurg oh well");
    w.keys("enter");
    let said = w.said().unwrap_or_default();
    assert!(!said.contains("shrug"), "{said}");
    assert_eq!(w.asked().sent.len(), 0);
    w.clear();
    w.typed("//shrug");
    w.keys("enter");
    assert_eq!(w.asked().sent[0].text, "/shrug");
}

/// Off, the menu leaves them out; on, it has them and they work.
#[gpui::test]
fn silly_commands_come_with_their_setting(cx: &mut TestAppContext) {
    for on in [false, true] {
        let mut w = Window::new(cx);
        silly(&mut w, on);
        w.typed("/tab");
        let offered = w.offered();
        assert_eq!(offered.len(), usize::from(on));
        assert!(
            offered
                .iter()
                .all(|entry| entry.starts_with("/tableflip, "))
        );
        w.clear();
        w.typed("/shrug who knows");
        w.keys("enter");
        let sent: Vec<String> = w.asked().sent.iter().map(|m| m.text.clone()).collect();
        if on {
            assert_eq!(sent, ["who knows ¯\\_(ツ)_/¯"]);
            assert_eq!(w.text(), "");
        } else {
            assert_eq!(sent.len(), 0);
        }
    }
}
