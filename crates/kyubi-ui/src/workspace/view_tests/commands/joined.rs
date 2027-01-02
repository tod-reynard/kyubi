// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of `/kick` and `/ban` with `--joined` (D1262): what is looked
//! for, and that whoever came in is listed in the question before anything
//! is done.

use kyubi_matrix::account::deleting::Who;
use kyubi_matrix::account::newcomers::{Arrived, Newcomer, Search};
use kyubi_matrix::account::steer::Stop;
use tokio::sync::oneshot::Sender;

use super::*;

/// A search for who came into rooms.
pub(super) struct Joining {
    pub(super) search: Search,
    pub(super) stop: Stop,
    pub(super) done: Sender<Option<Arrived>>,
}

/// These came into the room.
fn came(users: &[u64], unclear: usize) -> Arrived {
    let people = users.iter().map(|user| Newcomer {
        room: HOME,
        user: UserKey(*user),
        name: None,
        id: format!("@new{user}:spam.example"),
    });
    Arrived {
        people: people.collect(),
        unclear,
        missed: Vec::new(),
    }
}

impl Window<'_> {
    fn joined(&mut self, arrived: Arrived) -> Search {
        let joining = self.asked().joins.pop().expect("a search");
        let _heard = joining.done.send(Some(arrived));
        self.cx.run_until_parked();
        joining.search
    }
}

/// Everybody who came in lately is asked about by name, like those of a
/// pattern, and of whom it is not known is said. `--yes` answers it.
#[gpui::test]
fn whoever_joined_lately_is_asked_about(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/ban --joined 10m -d 1h raid");
    assert_eq!(w.acting(), None, "it is still read");
    let search = w.joined(came(&[5, 6], 2));
    assert_eq!((search.act, &search.rooms[..]), (Act::Ban, &[HOME][..]));
    assert!(search.who.is_empty() && search.range.since().is_some());
    let asked = w.acting().expect("it asks");
    assert_eq!((asked.stage, asked.going), ("asked", 2));
    assert_eq!(asked.delete_past.as_deref(), Some("1h"));
    let panel = w.focused().raw();
    let note = w.workspace.update(w.cx, |ws, _| {
        let question = ws.acting.question(panel);
        question.and_then(|question| question.note.clone())
    });
    assert!(note.is_some_and(|note| note.starts_with("Of 2 other members the homeserver")));
    w.keys("y");
    let batch = w.asked().acted.pop().expect("they are banned");
    assert!(batch.pattern);
    assert_eq!(batch.pairs.len(), 2);
    assert_eq!(batch.reason.as_ref().map(Reason::text), Some("raid"));
    w.delete("/kick -j 1h -y");
    w.joined(came(&[5], 0));
    assert_eq!(w.acting(), None);
    assert_eq!(w.asked().acted.len(), 1);
}

/// With names or patterns it is of those alone.
#[gpui::test]
fn names_narrow_who_joined(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/kick @*:spam.example @carol:example.org -j 5m");
    let search = w.joined(came(&[5], 0));
    assert!(matches!(
        &search.who[..],
        [Who::Pattern(pattern), Who::User(UserKey(1))] if pattern == "@*:spam.example"
    ));
    assert_eq!(w.asked().read, [], "the member list is not read for it");
}

/// What is no span, names nobody, or would take everybody for a mistyped
/// name is refused, and the command stays to be put right.
#[gpui::test]
fn a_joined_that_is_not_clear_is_refused(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for (typed, why) in [
        ("/ban --joined soon", "--joined takes a time"),
        ("/ban", "name somebody"),
        ("/ban raid", "name somebody"),
        ("/ban --joined 5m @zzz", "pick people from the menu"),
        (
            "/ban -j 5m @carol:example.org #lobby",
            "Put such a reason behind --reason",
        ),
    ] {
        w.delete(typed);
        let said = w.said().unwrap_or_default();
        assert!(said.contains(why), "{typed}: {said}");
        assert_eq!(w.text(), typed);
        w.clear();
    }
    assert_eq!(w.asked().joins.len(), 0);
}

/// Nobody who joined, a room that could not be read and an account that is
/// gone each say so, and nobody is asked about.
#[gpui::test]
fn a_reading_that_finds_nobody_says_so(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for (arrived, why) in [
        (came(&[], 0), "nobody it could be done to joined"),
        (came(&[], 1), "Of 1 other member the homeserver"),
        (
            Arrived {
                missed: vec![(SHED, Failure::NotAllowed)],
                ..came(&[5], 0)
            },
            "could not be read",
        ),
    ] {
        w.delete("/ban -j 5m");
        w.joined(arrived);
        let said = w.said().unwrap_or_default();
        assert!(said.contains(why), "{said}");
        assert_eq!(w.acting(), None);
        w.clear();
    }
}

/// The next command ends the reading of the one before.
#[gpui::test]
fn another_command_ends_the_reading(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.delete("/ban -j 1w");
    w.clear();
    w.delete("/kick @carol:example.org");
    assert!(w.asked().joins[0].stop.asked());
    assert_eq!(w.acting().map(|q| q.act), Some("remove"));
}
