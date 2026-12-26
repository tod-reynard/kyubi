// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of `/whois` (D469): it opens the profile that a click on the
//! person's name opens.

use kyubi_matrix::account::person::PersonIn;

use super::*;
use crate::workspace::PanelKind;

const fn shown(user: u64) -> PanelKind {
    PanelKind::Person(
        0,
        PersonIn {
            room: HOME,
            user: UserKey(user),
        },
    )
}

impl Window<'_> {
    fn kind(&mut self) -> PanelKind {
        self.workspace
            .update(self.cx, |ws, _| ws.panel_kind(ws.layout.focused_panel()))
    }
}

/// It opens the view for this room, and its draft goes.
#[gpui::test]
fn whois_opens_a_profile(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/whois @carol:example.org");
    w.keys("enter");
    assert_eq!(w.kind(), shown(1));
    assert_eq!(w.said(), None);
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_room(0, HOME, OpenKind::Target, window, cx);
    });
    w.write();
    assert_eq!(w.text(), "");
}

/// Nobody's profile opens who is not in the room, though the account knows
/// of them: the view would ask the profile's other accounts about somebody
/// they may never have met.
#[gpui::test]
fn whois_opens_nobody_from_elsewhere(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for line in [
        "/whois @dave:example.org",
        "/whois @b:spam.example",
        "/whois @c:spam.example",
    ] {
        w.clear();
        w.typed(line);
        w.keys("enter");
        let said = w.said();
        let why = "Refused: /whois: that person is not in this room";
        assert_eq!(said.as_deref(), Some(why), "{line}");
        assert_eq!(w.text(), line);
    }
}

/// What names nobody opens nothing, and stays to be put right.
#[gpui::test]
fn whois_needs_one_whole_name(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for line in [
        "/whois",
        "/whois carol",
        "/whois @nobody:example.org",
        "/whois @*:example.org",
        "/whois @carol:example.org @dave:example.org",
    ] {
        w.clear();
        w.typed(line);
        w.keys("enter");
        let said = w.said().unwrap_or_default();
        assert!(said.starts_with("Refused: /whois: "), "{line}: {said}");
        assert_eq!(w.text(), line);
    }
}
