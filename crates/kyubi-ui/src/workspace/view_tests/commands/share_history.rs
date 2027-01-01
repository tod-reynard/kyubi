// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of sharing a room's older messages (`share_history.rs`, D1100
//! and D1101): `/sharehistory` and the member menu end in one question,
//! whose yes says what it showed; nothing goes without it; and what others
//! offer is got, or not, by its buttons and by keys.

use kyubi_core::history_share::{KnownAs, Mentions, OfferPhase, SameName, ShareRefusal, ShareYes};
use kyubi_matrix::account::history_share::offers::{OfferedHistory, TakeError, Taken};
use kyubi_matrix::account::history_share::{ShareEnd, ShareError, ShareOutcome};
use kyubi_matrix::account::members::{MembersEvent, Rest};
use kyubi_settings::groups::{Keymap, KeymapPreset};
use tokio::sync::oneshot;

use super::super::super::context_menu_tests::{click, drawn, pick, right_click};
use super::*;
use crate::workspace::members_actions;
use crate::workspace::{OfferedHistorySnap, SharingSnap};

const CAROL: UserKey = UserKey(1);

/// A question about Carol in `HOME` with nothing unusual in it.
const PLAIN: Mentions = Mentions {
    room: HOME.0,
    person: CAROL.0,
    not_signed: 0,
    blocked: 0,
    same_name: SameName::Nobody,
    not_verified: false,
    replaced: false,
};

const SENT: ShareOutcome = Ok(ShareEnd::Sent {
    devices: 2,
    sessions: 9,
});

/// A yes as a test can compare it: the core's types have no `Debug`.
fn words(yes: ShareYes) -> String {
    match yes {
        ShareYes::NotAsked => "not asked".to_owned(),
        ShareYes::Skipped => "skipped".to_owned(),
        ShareYes::Answered(m) => format!("yes, {} left out", m.not_signed + m.blocked),
    }
}

impl Window<'_> {
    /// The only share asked for, which is about Carol in `HOME`, and what
    /// answers it.
    fn share(&mut self) -> (String, oneshot::Sender<ShareOutcome>) {
        let mut asked = self.asked();
        let command = asked.history.pop().expect("a share is asked for");
        assert!(asked.history.is_empty(), "one share");
        match command {
            HistoryCommand::Share {
                room,
                user,
                yes,
                done,
            } => {
                assert_eq!((room, user), (HOME, CAROL));
                (words(yes), done)
            }
            other => panic!("{other:?} is no share"),
        }
    }

    /// Answers the only share asked for, which said `yes`.
    fn shares(&mut self, yes: &str, outcome: ShareOutcome) {
        let (said, done) = self.share();
        assert_eq!(said, yes);
        done.send(outcome).expect("it waits");
        self.cx.run_until_parked();
    }

    fn nothing_shared(&self) {
        assert!(self.asked().history.is_empty());
    }

    fn sharing(&mut self) -> Option<SharingSnap> {
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| workspace.read(cx).snapshot(cx).sharing)
    }

    /// Opens the question about Carol by the command.
    fn asks(&mut self, mentions: Mentions) {
        self.typed("/sharehistory @carol:example.org");
        self.keys("enter");
        self.shares("not asked", Ok(ShareEnd::Ask(mentions)));
        assert!(self.sharing().is_some());
    }

    fn tree(&mut self) -> String {
        self.cx.update(|window, cx| window.draw(cx).clear(cx));
        self.cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("the tree is there")
    }

    fn offers(&mut self, offers: &[(u64, u64, Option<KnownAs>, OfferPhase)]) {
        let offers = offers.iter().map(|&(key, user, known_as, phase)| {
            let name = (user == 1).then(|| "Carol".to_owned());
            OfferedHistory {
                key,
                user: UserKey(user),
                name,
                user_id: format!("@user{user}:example.org"),
                known_as,
                phase,
            }
        });
        let event = (HOME, offers.collect());
        self.workspace.update(self.cx, |ws, cx| {
            ws.history_offered(0, event.0, event.1, cx);
        });
        self.cx.run_until_parked();
    }

    fn offered_here(&mut self) -> Vec<OfferedHistorySnap> {
        let panel = self.focused();
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
                Some(ModelSnap::Timeline {
                    offered_history, ..
                }) => offered_history,
                _ => panic!("no timeline is focused"),
            })
    }

    /// The only take asked for: its offer, and how it was shown.
    fn taken(&mut self) -> (u64, bool, oneshot::Sender<Result<Taken, TakeError>>) {
        let command = self.asked().history.pop().expect("a take is asked for");
        self.nothing_shared();
        match command {
            HistoryCommand::Take {
                key,
                shown_as,
                done,
            } => (key, shown_as == KnownAs::Verified, done),
            other => panic!("{other:?} is no take"),
        }
    }

    /// Turns Vim's keys on, whose `space` sequences the offers' actions
    /// have, and gives the keys to the timeline instead of its composer.
    fn read(&mut self) {
        self.cx.update(|_, cx| {
            cx.clear_key_bindings();
            crate::keymap::bind_preset(cx, Keymap::vim(KeymapPreset::Kyubi));
        });
        self.keys("escape k");
    }
}

/// By keys alone: the command asks the account, its question stands in the
/// place of the draft, `enter` alone shares nothing, `y` does, and the
/// composer has the keys again.
#[gpui::test]
fn the_command_asks_before_it_shares(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.asks(PLAIN);
    assert_eq!(w.text(), "");
    let snap = w.sharing().expect("it asks");
    assert_eq!((snap.room, snap.user), (HOME.0, CAROL.0));
    assert_eq!((snap.same_name, snap.known_as), ("nobody", "verified"));
    w.keys("enter");
    w.nothing_shared();
    w.keys("y");
    assert!(w.sharing().expect("it stands while it sends").sending);
    w.keys("y");
    w.shares("yes, 0 left out", SENT);
    assert_eq!(w.sharing(), None);
    assert_eq!(
        w.said().as_deref(),
        Some("Older messages shared with 2 devices of theirs")
    );
    w.typed("hello");
    assert_eq!(w.text(), "hello");
}

/// `n` and `escape` share nothing.
#[gpui::test]
fn a_no_shares_nothing(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    for key in ["n", "escape"] {
        w.asks(PLAIN);
        w.keys(key);
        assert_eq!(w.sharing(), None);
        w.nothing_shared();
        w.write();
    }
}

/// `--yes` asks nothing, but where the core does so all the same the
/// question opens.
#[gpui::test]
fn yes_beforehand_skips_what_is_usual(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/sharehistory @carol:example.org --yes");
    w.keys("enter");
    w.shares("skipped", SENT);
    assert_eq!((w.sharing(), w.text()), (None, String::new()));
    w.typed("/sharehistory @carol:example.org --yes");
    w.keys("enter");
    let twin = Mentions {
        same_name: SameName::Somebody,
        ..PLAIN
    };
    w.shares("skipped", Ok(ShareEnd::Ask(twin)));
    assert_eq!(w.sharing().expect("it asks").same_name, "somebody");
}

/// The question says what is unusual, in words, and names the person but
/// not their user ID to a screen reader (D92).
#[gpui::test]
fn the_question_says_what_is_unusual(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let odd = Mentions {
        not_signed: 1,
        blocked: 2,
        same_name: SameName::Somebody,
        not_verified: true,
        replaced: true,
        ..PLAIN
    };
    w.asks(odd);
    let tree = w.tree();
    for said in [
        "Share the older messages of home with",
        "Their identity is not the one Kyubi first saw",
        "Somebody else in the room has the same name",
        "1 device of theirs gets nothing, because they have not verified it",
        "2 devices of theirs get nothing, because you blocked them",
        "You can't take this back",
    ] {
        assert!(tree.contains(said), "{said}");
    }
    assert!(!tree.contains("@carol"));
}

/// Where something else is unusual by the time of the yes, nothing went:
/// the question says it, and only a second yes counts for it.
#[gpui::test]
fn a_changed_question_is_asked_again(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.asks(PLAIN);
    w.keys("y");
    let fewer = Mentions {
        not_signed: 1,
        ..PLAIN
    };
    w.shares("yes, 0 left out", Ok(ShareEnd::Ask(fewer)));
    assert_eq!(w.sharing().expect("it asks again").not_signed, 1);
    assert!(w.said().unwrap_or_default().contains("nothing was shared"));
    w.keys("y");
    w.shares("yes, 1 left out", SENT);
    assert_eq!(w.sharing(), None);
}

/// What another try may change keeps the question, and a refusal closes it.
#[gpui::test]
fn a_failure_can_be_tried_again(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.asks(PLAIN);
    w.keys("y");
    w.shares("yes, 0 left out", Err(ShareError::Failed("upload")));
    assert!(!w.sharing().expect("it stays").sending);
    assert!(w.said().unwrap_or_default().contains("were not shared"));
    w.keys("y");
    let left = ShareError::Refused(ShareRefusal::PersonNotHere);
    w.shares("yes, 0 left out", Err(left));
    assert_eq!(w.sharing(), None);
    assert_eq!(
        w.said().as_deref(),
        Some("Refused: that person is not in this room")
    );
}

/// A command that is refused stays in its composer and says why; one that
/// names nobody in the room asks the account nothing more.
#[gpui::test]
fn a_refused_command_stays(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let line = "/sharehistory @carol:example.org";
    w.typed(line);
    w.keys("enter");
    let closed = ShareError::Refused(ShareRefusal::HistoryClosed);
    w.shares("not asked", Err(closed));
    assert_eq!(w.text(), line);
    assert_eq!(
        w.said().as_deref(),
        Some(
            "Refused: /sharehistory: the room does not let new members read what was written \
             before they came"
        )
    );
    for (line, why) in [
        (
            "/sharehistory @nobody:example.org",
            "that person is not in this room",
        ),
        ("/sharehistory carol", ""),
        ("/sharehistory", ""),
    ] {
        w.clear();
        w.typed(line);
        w.keys("enter");
        let said = w.said().unwrap_or_default();
        let start = format!("Refused: /sharehistory: {why}");
        assert!(said.starts_with(&start), "{line}: {said}");
        assert_eq!(w.text(), line);
        w.nothing_shared();
    }
}

/// A question that is ready late does not open over what the user writes
/// by then: a letter of it would be the answer.
#[gpui::test]
fn a_late_question_does_not_take_the_keys(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed("/sharehistory @carol:example.org");
    w.keys("enter");
    w.typed(" y");
    w.shares("not asked", Ok(ShareEnd::Ask(PLAIN)));
    assert_eq!(w.sharing(), None);
    assert!(w.said().unwrap_or_default().contains("you went on"));
    assert_eq!(w.text(), "/sharehistory @carol:example.org y");
}

/// By mouse alone: a member's menu offers it in an encrypted room, and the
/// question's button shares. It is not offered where there is no key to
/// share, nor about the account itself.
#[gpui::test]
fn a_members_menu_shares(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.cx.dispatch_action(members_actions::OpenMembers);
    w.cx.run_until_parked();
    let list = MembersEvent::List {
        room: HOME,
        outcome: Ok(everybody()),
        rest: Rest::Nothing,
        rights: None,
    };
    w.workspace
        .update(w.cx, |ws, cx| ws.members_event(0, list, cx));
    w.cx.run_until_parked();
    let at = drawn(w.cx, "kyubi.panel.", ".member.1");
    right_click(w.cx, at);
    assert!(!w.tree().contains("Share older messages"));
    w.keys("escape");
    let mut home = entry(HOME, "home");
    home.encrypted = true;
    let values = std::iter::once(home).collect();
    w.workspace.update(w.cx, |ws, cx| {
        let diffs = vec![VectorDiff::Reset { values }];
        ws.account_event(0, AccountEvent::Rooms(diffs), cx);
    });
    w.cx.run_until_parked();
    let own = drawn(w.cx, "kyubi.panel.", ".member.9");
    right_click(w.cx, own);
    assert!(!w.tree().contains("Share older messages"));
    w.keys("escape");
    let at = drawn(w.cx, "kyubi.panel.", ".member.1");
    right_click(w.cx, at);
    pick(w.cx, "share_history");
    w.shares("not asked", Ok(ShareEnd::Ask(PLAIN)));
    let yes = drawn(w.cx, "kyubi.panel.members.", ".share_history.confirm");
    click(w.cx, yes);
    w.shares("yes, 0 left out", SENT);
    assert_eq!(w.sharing(), None);
}

/// What somebody offers stands in the room until it is answered; the
/// buttons and the keys say which offer and how it was shown.
#[gpui::test]
fn an_offer_is_got_or_not(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let verified = Some(KnownAs::Verified);
    w.offers(&[(7, 1, verified, OfferPhase::Waiting)]);
    let shown = w.offered_here();
    assert_eq!(
        (shown[0].offer, shown[0].known_as, shown[0].phase),
        (7, Some("verified"), "waiting")
    );
    let tree = w.tree();
    assert!(tree.contains("Carol offers you older messages of this room"));
    assert!(!tree.contains("@user1"));
    w.nothing_shared();

    let get = drawn(w.cx, "kyubi.panel.timeline.", ".offered_history.7.get");
    click(w.cx, get);
    let (key, as_verified, done) = w.taken();
    assert_eq!((key, as_verified), (7, true));
    // The account asks the homeserver about Carol first, and tells nothing
    // yet: the notice says all the same that something is under way.
    assert_eq!(w.offered_here()[0].phase, "fetching");
    assert!(w.tree().contains("Fetching the keys"));
    w.read();
    w.keys("space i g");
    w.nothing_shared();
    assert!(w.said().unwrap_or_default().contains("fetched already"));
    done.send(Err(TakeError::ForNow)).expect("it waits");
    w.cx.run_until_parked();
    assert!(w.said().unwrap_or_default().contains("try again"));

    w.offers(&[(7, 1, Some(KnownAs::NotVerified), OfferPhase::Failed)]);
    w.keys("space i g");
    let (key, as_verified, done) = w.taken();
    assert_eq!((key, as_verified), (7, false));
    w.offers(&[(7, 1, None, OfferPhase::Fetching)]);
    w.keys("space i g");
    w.nothing_shared();
    done.send(Ok(Taken::Here { sessions: 3 }))
        .expect("it waits");
    w.offers(&[]);
    assert_eq!(
        w.said().as_deref(),
        Some("You can read the older messages now")
    );
    assert_eq!(w.offered_here(), []);

    w.offers(&[(8, 1, verified, OfferPhase::Waiting)]);
    w.keys("space i n");
    let not_now = w.asked().history.pop();
    assert!(matches!(not_now, Some(HistoryCommand::NotNow { key: 8 })));
    assert_eq!(w.offered_here(), []);

    // One that a stopped account left behind goes once it turns out so.
    w.offers(&[(9, 1, verified, OfferPhase::Waiting)]);
    w.keys("space i g");
    w.taken().2.send(Err(TakeError::Gone)).expect("it waits");
    w.cx.run_until_parked();
    assert_eq!(w.offered_here(), []);
}

/// Among several offers a key alone names none; each button names its own.
#[gpui::test]
fn several_offers_are_told_apart(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let known = Some(KnownAs::NotVerified);
    w.offers(&[
        (3, 1, known, OfferPhase::Waiting),
        (4, 5, known, OfferPhase::Waiting),
    ]);
    w.read();
    w.keys("space i g");
    w.nothing_shared();
    assert!(w.said().unwrap_or_default().contains("several people"));
    let not_now = drawn(w.cx, "kyubi.panel.timeline.", ".offered_history.4.not_now");
    click(w.cx, not_now);
    let command = w.asked().history.pop();
    assert!(matches!(command, Some(HistoryCommand::NotNow { key: 4 })));
}
