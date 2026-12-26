// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of `/myroomnick` and `/myroomavatar` (D469): what they ask the
//! account to change, in the room they were typed in, and what they say.

use super::*;

impl Window<'_> {
    /// The one change that was asked for since the last look.
    fn own(&mut self) -> Option<(RoomKey, OwnChange)> {
        let mut asked = self.asked();
        let change = asked.own.pop();
        assert!(asked.own.is_empty(), "one change");
        change
    }
}

/// A name and the way back from it; the draft goes once the room has it.
#[gpui::test]
fn a_name_is_changed_in_this_room_only(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/myroomnick  Carol the Second ");
    w.keys("enter");
    let name = OwnChange::Name("Carol the Second".to_owned());
    assert_eq!(w.own(), Some((HOME, name)));
    assert_eq!(
        w.said().as_deref(),
        Some("Everyone in this room now sees your new name")
    );
    assert_eq!(w.text(), "");

    w.typed("/myroomnick --clear");
    w.keys("enter");
    assert_eq!(w.own(), Some((HOME, OwnChange::AccountName)));
    assert_eq!(w.text(), "");

    w.asked().own_refused = true;
    w.typed("/myroomnick Carol");
    w.keys("enter");
    assert_eq!(
        w.said().as_deref(),
        Some("/myroomnick: this account is not in this room")
    );
    assert_eq!(w.text(), "/myroomnick Carol", "it can be tried again");
}

/// What makes no sense asks the account nothing.
#[gpui::test]
fn a_name_that_is_none_is_refused(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for (line, said) in [
        (
            "/myroomnick",
            "it has no name; --clear goes back to your account's own",
        ),
        ("/myroomnick --clear Carol", "--clear takes no name"),
    ] {
        w.clear();
        w.typed(line);
        w.keys("enter");
        assert_eq!(w.said(), Some(format!("Refused: /myroomnick: {said}")));
        assert_eq!(w.own(), None);
        assert_eq!(w.text(), line);
    }
}

/// A picture is asked for with the system's file dialog, its bytes go to
/// the account, and the way back needs none. A closed dialog changes
/// nothing.
#[gpui::test]
fn a_picture_is_chosen_from_a_file(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let file = std::env::temp_dir().join(format!("kyubi-own-{}", std::process::id()));
    std::fs::write(&file, b"a picture").expect("a file");
    for (chosen, asked) in [
        (None, None),
        (Some(file.clone()), Some(b"a picture".to_vec())),
    ] {
        w.clear();
        w.typed("/myroomavatar");
        w.keys("enter");
        assert!(w.cx.did_prompt_for_paths(), "the dialog");
        w.cx.simulate_path_prompt_response(|_| chosen.map(|path| vec![path]));
        w.cx.run_until_parked();
        let went = asked.is_some();
        assert_eq!(
            w.own(),
            asked.map(|bytes| (HOME, OwnChange::Picture(bytes)))
        );
        assert_eq!(w.text(), if went { "" } else { "/myroomavatar" });
    }
    let _gone = std::fs::remove_file(&file);

    w.clear();
    w.typed("/myroomavatar --clear");
    w.keys("enter");
    assert!(!w.cx.did_prompt_for_paths());
    assert_eq!(w.own(), Some((HOME, OwnChange::AccountPicture)));
}
