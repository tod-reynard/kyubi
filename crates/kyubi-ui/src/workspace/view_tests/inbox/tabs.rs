// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the inbox's tabs (D437): what each lists and counts, how
//! the user goes from one to the other, and answering an invitation in its
//! row by key and by mouse.

use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::membership::{ChangeMembership, InCommon, Invitation, MembershipAsk};
use kyubi_matrix::account::person::{CutText, Verified};
use kyubi_matrix::account::rows::{Person, UserKey};

use super::*;
use crate::notify::actions::{SetTab, TabArg};
use crate::workspace::people::UNNAMED_PERSON;

/// An actor that keeps the changes of membership it is asked for.
struct Answering {
    acct: AcctId,
    asked: Asked,
}

type Asked = Arc<Mutex<Vec<ChangeMembership>>>;

impl AccountHandle for Answering {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::ChangeMembership(change) => {
                let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
                asked.push(change);
            }
            Command::ReadInvitation { room, done } => {
                let _unread = done.send(Some(read_of(room)));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// What an account's store says of the invitation to `room`: Ada sent it,
/// or somebody without a name to room 9.
fn read_of(room: RoomKey) -> Invitation {
    let id = "@ada:example.org".to_owned();
    let (name, id) = if room == RoomKey(9) {
        (id, None)
    } else {
        ("Ada".to_owned(), Some(id))
    };
    let reason = Some(CutText {
        text: "Join us".to_owned(),
        cut: false,
    });
    Invitation {
        inviter: Person {
            user: UserKey(9),
            name,
            id,
            face: Face::default(),
        },
        verified: Verified::Changed,
        reason: reason.clone(),
        listed_reason: reason,
        space: false,
        direct: false,
        encrypted: false,
        state_encrypted: false,
        members: None,
        rooms: InCommon::default(),
        spaces: InCommon::default(),
    }
}

/// Handles of two accounts, and what each was asked.
fn answering() -> (Vec<Arc<dyn AccountHandle>>, [Asked; 2]) {
    let asked = [Asked::default(), Asked::default()];
    let handles = asked.iter().map(|asked| {
        Arc::new(Answering {
            acct: AcctId::new_random(),
            asked: Arc::clone(asked),
        }) as Arc<dyn AccountHandle>
    });
    (handles.collect(), asked)
}

/// What an account was asked so far; the answers stay out.
fn changes(asked: &Asked) -> Vec<(u64, MembershipAsk)> {
    let asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
    asked.iter().map(|ask| (ask.room.0, ask.ask)).collect()
}

fn invited(key: u64, name: &str) -> RoomEntry {
    RoomEntry {
        membership: Membership::Invited,
        ..room(key, name, 0, 0)
    }
}

/// The centre of the element with this debug name.
pub(super) fn click(cx: &mut VisualTestContext, name: String) {
    let name: &'static str = Box::leak(name.into_boxed_str());
    let place = cx.debug_bounds(name).expect("it is drawn").center();
    cx.simulate_click(place, Modifiers::default());
    cx.run_until_parked();
}

/// The panel's number and the interned key of a room.
pub(super) fn numbers(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    at: (usize, u64),
) -> (u64, u64) {
    workspace.update(cx, |ws, _| {
        let panel = ws.layout.find(ViewKind::Notifications.key());
        let key = ws.timeline_context(at.0, RoomKey(at.1)).raw();
        (panel.expect("the inbox is open").raw(), key)
    })
}

/// Messages and invitations stand on tabs of their own, each with its
/// number, and the button has the sum. The keys go round the tabs, and each
/// comes back with the row that was selected on it. A step through the
/// filters does nothing beside the messages, and a filter chosen by name
/// shows them.
#[gpui::test]
fn each_tab_lists_and_counts_its_own(cx: &mut TestAppContext) {
    let (handles, _) = answering();
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(
        &workspace,
        cx,
        0,
        vec![room(1, "general", 2, 0), invited(2, "chess")],
    );
    list(&workspace, cx, 1, vec![invited(3, "book club")]);
    arrive(&workspace, cx, 0, message(1, 10, "first"));
    arrive(&workspace, cx, 0, message(1, 11, "second"));
    let messages = ["1 room general", "  second", "  first"];
    assert_eq!(rows(&workspace, cx), messages);
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.tab, snap.waiting, snap.invites), ("messages", 4, 2));

    cx.simulate_keystrokes("j j ]");
    cx.run_until_parked();
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.tab, snap.selected), ("invites", Some(0)));
    // The latest first: the second account's list is a moment younger.
    let invitations = ["2 invitation book club", "1 invitation chess"];
    let mut listed = rows(&workspace, cx);
    listed.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(listed, invitations);

    cx.simulate_keystrokes("j } ]");
    cx.run_until_parked();
    assert_eq!(inbox(&workspace, cx).tab, "requests");
    cx.simulate_keystrokes("]");
    cx.run_until_parked();
    assert_eq!(inbox(&workspace, cx).tab, "removals");
    cx.simulate_keystrokes("]");
    cx.run_until_parked();
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.tab, snap.filter), ("messages", "all"));
    assert_eq!(snap.selected, Some(2), "as it was left");
    cx.simulate_keystrokes("[ [ [");
    cx.run_until_parked();
    assert_eq!(inbox(&workspace, cx).selected, Some(1), "as it was left");

    let filter = FilterArg::Threads;
    act(cx, SetFilter { filter });
    let snap = inbox(&workspace, cx);
    assert_eq!((snap.tab, snap.filter), ("messages", "threads"));
    assert_eq!(snap.waiting, 4, "whatever is shown");

    let (panel, _) = numbers(&workspace, cx, (0, 1));
    click(cx, format!("inbox-{panel}-tab-invites"));
    assert_eq!(inbox(&workspace, cx).tab, "invites");
}

/// The palette's entry shows a tab wherever the user is, and opens the
/// inbox for it.
#[gpui::test]
fn a_tab_opens_the_inbox(cx: &mut TestAppContext) {
    let (handles, _) = answering();
    let (workspace, cx) = workspace_of(cx, handles);
    list(&workspace, cx, 0, vec![invited(2, "chess")]);
    let tab = TabArg::Invites;
    act(cx, SetTab { tab });
    assert_eq!(rows(&workspace, cx), ["1 invitation chess"]);
    let focused = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert_eq!(focused, PanelKind::View(ViewKind::Notifications));
}

/// The invitations of a muted account are listed and not counted, whether
/// its level mutes it or a mute for a while, and so is one to a room that is
/// muted itself.
#[gpui::test]
fn a_muted_accounts_invitations_do_not_count(cx: &mut TestAppContext) {
    let (handles, _) = answering();
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let tab = TabArg::Invites;
    act(cx, SetTab { tab });
    list(
        &workspace,
        cx,
        0,
        vec![invited(2, "chess"), invited(3, "go")],
    );
    let count = |cx: &mut VisualTestContext| {
        assert_eq!(rows(&workspace, cx).len(), 2, "listed");
        inbox(&workspace, cx).invites
    };
    assert_eq!(count(cx), 2);
    tell(&workspace, cx, 0, AccountEvent::AccountMuted(true));
    assert_eq!(count(cx), 0);
    tell(&workspace, cx, 0, AccountEvent::AccountMuted(false));
    assert_eq!(count(cx), 2);
    let muted = |account, rooms| AccountEvent::Mutes(Mutes { account, rooms });
    tell(&workspace, cx, 0, muted(Some(Mute::Always), Vec::new()));
    assert_eq!(count(cx), 0);
    let one = vec![(RoomKey(2), Mute::Always)];
    tell(&workspace, cx, 0, muted(None, one));
    assert_eq!(count(cx), 1);
}

/// An invitation is accepted and declined in its row: by key for the
/// selected one, and by its buttons, each through the account it is for.
/// While the homeserver has not answered, nothing more is sent.
#[gpui::test]
fn an_invitation_is_answered_in_its_row(cx: &mut TestAppContext) {
    let (handles, asked) = answering();
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let tab = TabArg::Invites;
    act(cx, SetTab { tab });
    list(&workspace, cx, 0, vec![invited(2, "chess")]);
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert_eq!(changes(&asked[0]), [(2, MembershipAsk::Accept)]);
    cx.simulate_keystrokes("d");
    cx.run_until_parked();
    assert_eq!(changes(&asked[0]).len(), 1, "one at a time");

    list(&workspace, cx, 1, vec![invited(3, "go"), invited(4, "tea")]);
    // Each row says which account it is for.
    for at in [(0, 2), (1, 3), (1, 4)] {
        let (panel, key) = numbers(&workspace, cx, at);
        let named: &'static str = Box::leak(format!("inbox-{panel}-as-{key}").into_boxed_str());
        assert!(cx.debug_bounds(named).is_some(), "{at:?}");
    }
    for (room, name, ask) in [
        (4, "decline", MembershipAsk::Decline),
        (3, "accept", MembershipAsk::Accept),
    ] {
        let (panel, key) = numbers(&workspace, cx, (1, room));
        let button = format!("kyubi.panel.notifications.{panel}.room.{key}.{name}");
        click(cx, button);
        assert_eq!(changes(&asked[1]).last(), Some(&(room, ask)));
    }
    assert_eq!(changes(&asked[0]).len(), 1, "no other account is asked");
    assert_eq!(shown(&workspace, cx), None, "the row was not opened");
}

/// On the first tab the keys that answer do nothing, and where the list has
/// moved under the selection an answer is refused.
#[gpui::test]
fn an_answer_needs_the_invitation_that_was_drawn(cx: &mut TestAppContext) {
    let (handles, asked) = answering();
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(
        &workspace,
        cx,
        0,
        vec![
            room(1, "general", 1, 0),
            invited(2, "chess"),
            invited(3, "go"),
        ],
    );
    arrive(&workspace, cx, 0, message(1, 10, "first"));
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert_eq!(changes(&asked[0]), []);

    cx.simulate_keystrokes("]");
    cx.run_until_parked();
    // The invitation is taken back before the next frame.
    workspace.update_in(cx, |ws, window, cx| {
        let values: Vector<RoomEntry> = [invited(3, "go")].into_iter().collect();
        let rooms = AccountEvent::Rooms(vec![VectorDiff::Reset { values }]);
        ws.account_event(0, rooms, cx);
        ws.ask_membership(MembershipAsk::Accept, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(changes(&asked[0]), [], "nobody chose the other one");
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    assert_eq!(changes(&asked[0]), [(3, MembershipAsk::Accept)]);
}

/// `shift-d` asks why under the tabs, about the selected invitation by name.
/// Nothing is sent before the answer, whatever is selected by then.
#[gpui::test]
fn an_invitation_is_declined_with_a_reason_in_the_inbox(cx: &mut TestAppContext) {
    let (handles, asked) = answering();
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let tab = TabArg::Invites;
    act(cx, SetTab { tab });
    list(&workspace, cx, 0, vec![invited(2, "chess")]);
    let question = |cx: &mut VisualTestContext| inbox(&workspace, cx).leaving;
    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    let open = question(cx).expect("it asks");
    assert_eq!((open.room, open.ask, open.state), (2, "decline", "asked"));
    cx.simulate_keystrokes("escape escape");
    cx.run_until_parked();
    assert!(question(cx).is_none());
    assert_eq!(changes(&asked[0]), []);

    cx.simulate_keystrokes("shift-d");
    cx.run_until_parked();
    cx.simulate_input("not now");
    // Another invitation arrives above the one asked about.
    list(
        &workspace,
        cx,
        0,
        vec![invited(3, "go"), invited(2, "chess")],
    );
    cx.simulate_keystrokes("secondary-enter");
    cx.run_until_parked();
    assert_eq!(changes(&asked[0]), [(2, MembershipAsk::Decline)]);
    let said: Vec<Option<String>> = asked[0]
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|ask| ask.reason.as_ref().map(|why| why.text().to_owned()))
        .collect();
    assert_eq!(said, [Some("not now".to_owned())]);
}

/// An invitation's row says who sent it and what this device knows of them,
/// once the tab is shown. The user ID is drawn, and stands in no snapshot.
#[gpui::test]
fn an_invitation_says_who_sent_it(cx: &mut TestAppContext) {
    let (handles, _) = answering();
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    list(&workspace, cx, 0, vec![invited(2, "chess")]);
    list(&workspace, cx, 1, vec![invited(9, "go")]);
    let words = |cx: &mut VisualTestContext, at: (usize, u64)| {
        workspace.update(cx, |ws, _| {
            let words = ws.invitation_words(at.0, RoomKey(at.1))?;
            Some((words.said(), words.user_id))
        })
    };
    assert_eq!(words(cx, (0, 2)), None, "nothing is read for another tab");

    let tab = TabArg::Invites;
    act(cx, SetTab { tab });
    cx.run_until_parked();
    let known =
        "Verified before, and their identity changed · This account knows of no room in common";
    for (at, sender) in [((0, 2), "Ada"), ((1, 9), UNNAMED_PERSON)] {
        let said = format!("from {sender}. {known}. Join us");
        let (heard, id) = words(cx, at).expect("it was read");
        assert_eq!((&heard, id.as_str()), (&said, "@ada:example.org"));
        let row = inbox(&workspace, cx)
            .rows
            .into_iter()
            .find(|row| row.account == at.0 + 1);
        assert_eq!(row.and_then(|row| row.text), Some(said));
        let (panel, key) = numbers(&workspace, cx, at);
        let drawn: &'static str =
            Box::leak(format!("inbox-{panel}-inviter-id-{key}").into_boxed_str());
        let id = cx.debug_bounds(drawn).expect("the user ID is drawn");
        assert!(id.size.width > gpui::px(0.));
    }

    let tab = TabArg::Messages;
    act(cx, SetTab { tab });
    assert_eq!(words(cx, (0, 2)), None, "nothing is kept");
}
