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

/// Somebody the account need not have met has a profile too. The account is
/// asked by a link to them, and nobody is asked who is in the room.
#[gpui::test]
fn whois_opens_a_stranger(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/whois @nobody:example.org");
    w.keys("enter");
    assert_eq!(w.kind(), shown(STRANGER.0));
    assert_eq!(w.said(), None);
    let link = "https://matrix.to/#/@nobody:example.org";
    let asked = w.asked();
    assert_eq!(asked.links, [(link.to_owned(), false)]);
    assert_eq!(asked.read, []);
}

/// A mention from the completion menu names the person itself: the account
/// is asked for nothing.
#[gpui::test]
fn whois_takes_a_mention(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/whois @carol");
    w.keys("enter enter");
    assert_eq!(w.kind(), shown(1));
    assert_eq!(w.asked().links, []);
}

/// The answer opens nothing once the user went on: a person's number means
/// somebody else to another account, which the panel may show by then.
#[gpui::test]
fn a_late_profile_does_not_open(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let command = "/whois @nobody:example.org";
    w.wait();
    w.typed(command);
    w.keys("enter");
    w.typed("!");
    w.answer();
    assert_eq!(w.room(), Some(HOME));
    assert_eq!(w.said(), Some(format!("Refused: /whois: {WENT_ON}")));
    assert_eq!(w.text(), format!("{command}!"));
    w.clear();

    w.wait();
    w.typed(command);
    w.keys("enter");
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_room(0, GARDEN, OpenKind::Target, window, cx);
    });
    w.answer();
    assert_eq!(w.room(), Some(GARDEN));
}

/// Where the account does not take the name, the command stays.
#[gpui::test]
fn a_name_the_account_refuses_stays(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let command = "/whois @refused:example.org";
    w.typed(command);
    w.keys("enter");
    let why = LinkError::Identifier;
    assert_eq!(w.said(), Some(format!("Refused: /whois: {why}")));
    assert_eq!(w.text(), command);
}

/// What names nobody opens nothing, and stays to be put right.
#[gpui::test]
fn whois_needs_one_whole_name(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for line in [
        "/whois",
        "/whois carol",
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
