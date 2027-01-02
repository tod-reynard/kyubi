// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what a link names (`link_tips.rs`, D713), with a fake
//! account that says it: the tooltip of a link to a person and to a message,
//! that the homeserver is asked for a message only where the account says it
//! may be and only once the tooltip is there, that a spoiler gives nothing
//! away, and the card that shows the same by key.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::OpenKind;
use kyubi_core::person::Cause;
use kyubi_core::replied::Stage;
use kyubi_matrix::account::actor::{AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::avatars::{AvatarKey, Face};
use kyubi_matrix::account::links::{LinkCame, LinkCommand, LinkError, LinkLook, LinkNames};
use kyubi_matrix::account::person::{PersonCommand, PersonIn};
use kyubi_matrix::account::quotes::{QuoteAnswer, QuoteCommand};
use kyubi_matrix::account::rows::{
    Person, QuoteShown, QuoteText, Quoted, ReplyPreview, RoomKey, RowKey, RowPool, Shield, UserKey,
};
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::link_tips::LinkAt;
use super::super::rich_text_actions::{OpenLink, ToggleSpoilers};
use super::super::{PanelKind, Workspace};
use super::links::{linked_row, settings};
use super::{feed, topics, workspace};
use crate::accounts::ShowLinks;

const MIKA: &str = "https://matrix.to/#/@mika:example.org";
const MESSAGE: &str = "https://matrix.to/#/!den:example.org/$event?via=example.org";
const PAGE: &str = "https://example.org/page";

/// What the account was asked.
#[derive(Default)]
struct Asked {
    /// The links it was to look at.
    looks: Vec<(String, bool)>,
    /// The messages its homeserver was to be asked for.
    turns: Vec<u64>,
    /// The answers it owes for them.
    owed: Vec<oneshot::Sender<QuoteAnswer>>,
    /// The people it was to follow, and why.
    people: Vec<(PersonIn, Cause)>,
    /// The pictures it was to load, each with the room it is of.
    faces: Vec<(AvatarKey, Option<RoomKey>)>,
    /// The links it was to open as [`LinkCommand::Open`] has them.
    opened: usize,
}

/// An account that knows Mika and message 7.
struct Knowing {
    acct: AcctId,
    asks: bool,
    message: Arc<Mutex<ReplyPreview>>,
    asked: Arc<Mutex<Asked>>,
}

impl AccountHandle for Knowing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        match command {
            Command::Links(LinkCommand::Look {
                href, came, done, ..
            }) => {
                let names = if href == MIKA {
                    LinkNames::Person(Person {
                        user: UserKey(3),
                        name: "Mika".to_owned(),
                        id: Some("@mika:example.org".to_owned()),
                        face: Face {
                            avatar: Some(AvatarKey(9)),
                            ..Face::default()
                        },
                    })
                } else {
                    let message = self.message.lock().unwrap_or_else(PoisonError::into_inner);
                    LinkNames::Message {
                        room: RoomKey(2),
                        preview: Arc::new(message.clone()),
                    }
                };
                asked.looks.push((href, came.pooled));
                let asks = self.asks;
                let _heard = done.send(Some(LinkLook {
                    names,
                    face_in: RoomKey(2),
                    asks,
                }));
            }
            Command::Links(LinkCommand::Person { href, done }) => {
                let known = (href == MIKA).then_some(UserKey(3));
                let _heard = done.send(known.ok_or(LinkError::Identifier));
            }
            Command::LoadAvatars { asks } => {
                let wants = asks.iter().filter(|ask| ask.anew).map(|ask| ask.want);
                let faces = wants.filter(|want| want.avatar == AvatarKey(9));
                asked
                    .faces
                    .extend(faces.map(|want| (want.avatar, want.room)));
            }
            Command::Links(LinkCommand::Open { .. }) => asked.opened += 1,
            Command::Person(PersonCommand::Open { person, cause }) => {
                asked.people.push((person, cause));
            }
            Command::Quotes(QuoteCommand::Turn { quote, done }) => {
                asked.turns.push(quote);
                asked.owed.push(done);
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

struct Window<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    panel: u64,
    message: Arc<Mutex<ReplyPreview>>,
    asked: Arc<Mutex<Asked>>,
}

impl<'a> Window<'a> {
    /// A window on a room with one message, of `html`, selected.
    fn new(cx: &'a mut TestAppContext, asks: bool, html: &str) -> Self {
        let message = Arc::new(Mutex::new(ReplyPreview {
            quoted: Some(Quoted {
                number: 7,
                stage: Stage::NotAsked,
            }),
            ..ReplyPreview::default()
        }));
        let asked = Arc::<Mutex<Asked>>::default();
        let handle: Arc<dyn AccountHandle> = Arc::new(Knowing {
            acct: AcctId::new_random(),
            asks,
            message: Arc::clone(&message),
            asked: Arc::clone(&asked),
        });
        let (workspace, cx) = workspace(cx, handle);
        workspace.update_in(cx, |ws, window, cx| {
            ws.accounts[0].state = AccountState::Syncing;
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
        let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
        let mut row = linked_row(5, "");
        if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
            source.html = Some(Arc::from(html));
        }
        let values = [row].into_iter().collect();
        feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
        workspace.update(cx, |ws, _| {
            ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
        });
        let mut w = Self {
            workspace,
            cx,
            panel,
            message,
            asked,
        };
        w.draw();
        w
    }

    fn draw(&mut self) {
        for _ in 0..2 {
            self.cx.run_until_parked();
            self.cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        self.cx.run_until_parked();
    }

    fn link_id(&self, n: usize) -> String {
        format!("kyubi.panel.timeline.{}.row.5.link.{n}", self.panel)
    }

    /// The middle of the drawn element `id`.
    fn middle_of(&mut self, id: &str) -> gpui::Point<gpui::Pixels> {
        self.cx.update(|window, cx| {
            let drawn = crate::a11y::Pressables::drawn(window, cx);
            let found = drawn.into_iter().find(|p| p.id == id);
            found.expect("it is drawn").bounds.center()
        })
    }

    /// Puts the pointer on link `n` of the message.
    fn point_at(&mut self, n: usize) {
        let id = self.link_id(n);
        let at = self.middle_of(&id);
        self.move_to(at);
    }

    fn move_to(&mut self, at: gpui::Point<gpui::Pixels>) {
        // A real pointer moves more than once over what it stops at.
        for _ in 0..2 {
            self.cx
                .simulate_mouse_move(at, None, gpui::Modifiers::default());
            self.cx.run_until_parked();
        }
    }

    /// Lets the pointer rest until a tooltip comes.
    fn rest(&mut self) {
        self.cx.executor().advance_clock(Duration::from_secs(1));
        self.draw();
    }

    fn drawn(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    fn turns(&self) -> Vec<u64> {
        self.asked.lock().expect("one test").turns.clone()
    }

    fn looks(&self) -> Vec<(String, bool)> {
        self.asked.lock().expect("one test").looks.clone()
    }

    /// The card's entries, by their numbers.
    fn listed(&mut self) -> Vec<String> {
        let base = format!("kyubi.panel.timeline.{}.links.", self.panel);
        self.cx.update(|window, cx| {
            let drawn = crate::a11y::Pressables::drawn(window, cx);
            let mut listed = Vec::new();
            for pressable in drawn {
                if let Some(end) = pressable.id.strip_prefix(&base)
                    && end != "close"
                {
                    listed.push(end.to_owned());
                }
            }
            listed
        })
    }
}

fn link(href: &str, text: &str) -> String {
    format!("<a href=\"{href}\">{text}</a>")
}

/// A link to `href` in a message of the room that came in the clear.
fn at(href: &'static str) -> LinkAt {
    LinkAt {
        account: 0,
        room: RoomKey(1),
        came: LinkCame {
            encrypted: false,
            pooled: false,
        },
        href: href.into(),
    }
}

/// A link to a person shows who they are, and asks nothing further.
#[gpui::test]
fn a_link_to_a_person_shows_them(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, true, &format!("ask {} please", link(MIKA, "somebody")));
    assert!(w.looks().is_empty(), "nothing is read before a pointer");
    w.point_at(0);
    assert_eq!(w.looks(), [(MIKA.to_owned(), false)]);
    assert!(!w.drawn("link-tip-person"), "no tooltip yet");
    w.rest();
    assert!(w.drawn("link-tip-person"));
    assert_eq!(w.turns().len(), 0);
    // The account has their picture from room 2, not from the link's.
    let faces = w.asked.lock().expect("one test").faces.clone();
    assert_ne!(faces.len(), 0);
    assert!(faces.iter().all(|(_, room)| *room == Some(RoomKey(2))));
}

/// The homeserver is asked for a message that the device lacks once its
/// tooltip is there, and only where the account says that it may be. What
/// comes is shown.
#[gpui::test]
fn a_message_is_asked_for_only_where_it_may_be(cx: &mut TestAppContext) {
    for asks in [true, false] {
        let mut cx = cx.clone();
        let html = format!("see {} there", link(MESSAGE, "this message"));
        let mut w = Window::new(&mut cx, asks, &html);
        w.point_at(0);
        assert!(w.turns().is_empty(), "the pointer only passes");
        w.rest();
        assert!(w.drawn("link-tip-message"));
        w.cx.executor().advance_clock(Duration::from_secs(6));
        w.draw();
        let expected: &[u64] = if asks { &[7] } else { &[] };
        assert_eq!(w.turns(), expected, "asks: {asks}");

        *w.message.lock().expect("one test") = ReplyPreview {
            quoted: Some(Quoted {
                number: 7,
                stage: Stage::Readable,
            }),
            shown: QuoteShown::Own,
            sender_name: "Dave".to_owned(),
            text: Some(QuoteText::Said("what it says".to_owned())),
            ..ReplyPreview::default()
        };
        let looks = w.looks().len();
        w.workspace
            .update(w.cx, |ws, cx| ws.linked_changed(0, RoomKey(1), cx));
        w.draw();
        assert_eq!(w.looks().len(), looks, "another room's change");
        w.workspace
            .update(w.cx, |ws, cx| ws.linked_changed(0, RoomKey(2), cx));
        w.draw();
        assert_eq!(w.looks().len(), looks + 1);
        assert!(w.drawn("link-tip-message"));
    }
}

/// A change that comes before the first answer is not lost: the answer may
/// have been read before it.
#[gpui::test]
fn a_change_before_the_first_answer_is_read(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, true, "text");
    w.workspace.update(w.cx, |ws, cx| {
        ws.look_at_link(at(MESSAGE), cx);
        ws.linked_changed(0, RoomKey(2), cx);
    });
    w.draw();
    assert_eq!(w.looks().len(), 2);
}

/// Neither the pointer nor the card says anything of a link that a spoiler
/// hides (B38).
#[gpui::test]
fn a_hidden_link_is_not_looked_at(cx: &mut TestAppContext) {
    let html = format!("<span data-mx-spoiler=\"\">{}</span>", link(MIKA, "who"));
    let mut w = Window::new(cx, true, &html);
    w.cx.dispatch_action(ShowLinks);
    w.draw();
    assert_eq!(w.listed().len(), 0);
    assert_eq!(w.looks().len(), 0);
    w.cx.dispatch_action(ShowLinks);
    // Where the link is once it is revealed, a pointer finds nothing before.
    w.cx.dispatch_action(ToggleSpoilers::default());
    w.draw();
    let id = w.link_id(0);
    let at = w.middle_of(&id);
    w.cx.dispatch_action(ToggleSpoilers::default());
    w.draw();
    w.move_to(at);
    w.rest();
    assert!(!w.drawn("link-tip-person"));
    assert_eq!(w.looks().len(), 0);
    w.cx.dispatch_action(ToggleSpoilers::default());
    w.draw();
    w.cx.dispatch_action(ShowLinks);
    w.draw();
    assert_eq!(w.listed(), ["1"]);
    assert_eq!(w.looks().len(), 1);
}

/// The card has every link once, looks at those that name a person or a
/// message, and closes by the same action.
#[gpui::test]
fn the_card_shows_what_each_link_names(cx: &mut TestAppContext) {
    let html = [
        link(MIKA, "one"),
        link(PAGE, "two"),
        link(MESSAGE, "three"),
        link(PAGE, "again"),
    ]
    .join(", ");
    let mut w = Window::new(cx, false, &html);
    w.cx.dispatch_action(ShowLinks);
    w.draw();
    assert_eq!(w.listed(), ["1", "2", "3"]);
    let mut looks = w.looks();
    looks.sort();
    assert_eq!(
        looks,
        [(MESSAGE.to_owned(), false), (MIKA.to_owned(), false)],
        "each once"
    );
    assert!(w.drawn("link-tip-person") && w.drawn("link-tip-message"));
    w.cx.dispatch_action(ShowLinks);
    w.draw();
    assert_eq!(w.listed().len(), 0);
}

/// A click on a mention, `timeline::OpenLink` and an entry of the card show
/// the person, as a click on a sender does, and ask about no chat (D714).
#[gpui::test]
fn a_followed_link_to_a_person_shows_their_profile(cx: &mut TestAppContext) {
    type Follow = fn(&mut Window<'_>);
    let ways: [(&str, Follow); 3] = [
        ("a click", |w| {
            let id = w.link_id(0);
            let at = w.middle_of(&id);
            w.cx.simulate_click(at, gpui::Modifiers::default());
        }),
        ("the action", |w| {
            w.cx.dispatch_action(OpenLink::default());
        }),
        ("the card", |w| {
            w.cx.dispatch_action(ShowLinks);
            w.draw();
            let id = format!("kyubi.panel.timeline.{}.links.1", w.panel);
            let at = w.middle_of(&id);
            w.cx.simulate_click(at, gpui::Modifiers::default());
        }),
    ];
    for (way, follow) in ways {
        let mut cx = cx.clone();
        let mut w = Window::new(&mut cx, true, &format!("ask {}", link(MIKA, "@Mika")));
        follow(&mut w);
        w.draw();
        let mika = PersonIn {
            room: RoomKey(1),
            user: UserKey(3),
        };
        let shown = w.workspace.update(w.cx, |ws, _| {
            assert!(ws.timeline_ui.values().all(|ui| ui.link.is_none()), "{way}");
            ws.panel_kind(ws.layout.focused_panel())
        });
        assert_eq!(shown, PanelKind::Person(0, mika), "{way}");
        let asked = w.asked.lock().expect("one test");
        assert_eq!(asked.people, [(mika, Cause::Opened)], "{way}");
        assert_eq!(asked.opened, 0, "{way}: no chat is looked for");
    }
}

/// A topic's link shows whom it names as a message's does, and a click on it
/// shows them, from a view that has no messages too (D950).
#[gpui::test]
fn a_topics_link_to_a_person_shows_them(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, true, "nothing");
    let topic = topics::formatted("ask Mika", &format!("ask {}", link(MIKA, "@Mika")));
    w.cx.dispatch_action(crate::workspace::room_info_actions::Open);
    topics::read(&w.workspace, w.cx, Some(topic), false);
    w.draw();
    let panel = w
        .workspace
        .update(w.cx, |ws, _| ws.layout.focused_panel().raw());
    let at = w.middle_of(&format!("kyubi.panel.room_info.{panel}.topic_text.link.0"));
    w.move_to(at);
    w.rest();
    assert_eq!(w.looks(), [(MIKA.to_owned(), false)]);
    assert!(w.drawn("link-tip-person"));
    w.cx.simulate_click(at, gpui::Modifiers::default());
    w.draw();
    let shown = w
        .workspace
        .update(w.cx, |ws, _| ws.panel_kind(ws.layout.focused_panel()));
    let mika = PersonIn {
        room: RoomKey(1),
        user: UserKey(3),
    };
    assert_eq!(shown, PanelKind::Person(0, mika));
}

/// A link that ruma takes for no user says so and opens nothing.
#[gpui::test]
fn a_link_to_nobody_says_so(cx: &mut TestAppContext) {
    let html = link("https://matrix.to/#/@nobody:example.org", "@Nobody");
    let mut w = Window::new(cx, true, &html);
    w.cx.dispatch_action(OpenLink::default());
    w.draw();
    let (shown, said) = w.workspace.update(w.cx, |ws, _| {
        let shown = ws.panel_kind(ws.layout.focused_panel());
        (shown, ws.status.clone())
    });
    assert_eq!(shown, PanelKind::Timeline(0, RoomKey(1)));
    let said = said.expect("a reason");
    assert_eq!(said, "Refused: the link's identifier is not valid".into());
}

/// A link in a message that only another account's keys decrypted is looked
/// at as one, so that its account asks nobody (EG-30).
#[gpui::test]
fn a_link_that_another_account_decrypted_says_so(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, true, "text");
    let mut row = linked_row(5, MIKA);
    row.pool = Some(RowPool::Shown {
        by: AcctId::new_random(),
        room: RoomKey(4),
        shield: Shield::None,
    });
    let values = [row].into_iter().collect();
    feed(&w.workspace, w.cx, vec![VectorDiff::Reset { values }]);
    w.draw();
    w.point_at(0);
    assert_eq!(w.looks(), [(MIKA.to_owned(), true)]);
    w.cx.dispatch_action(ShowLinks);
    w.draw();
    assert_eq!(w.looks(), [(MIKA.to_owned(), true)]);
}

/// Whether the homeserver may be asked is read again once a setting has
/// changed: an answer from before says nothing any more, not even one that
/// was on its way (B726).
#[gpui::test]
fn a_change_of_the_settings_drops_what_links_were_said_to_name(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, true, &link(MIKA, "who"));
    let acct = w.workspace.read_with(w.cx, |ws, _| ws.accounts[0].acct);
    settings(w.cx, "looks", acct, NetworkPolicy::Direct, false);
    w.cx.dispatch_action(ShowLinks);
    w.draw();
    assert_eq!(w.looks().len(), 1);
    w.workspace.update(w.cx, Workspace::refresh_markers);
    w.draw();
    assert_eq!(w.looks().len(), 2, "the card asks again");
    w.workspace.update(w.cx, |ws, cx| {
        ws.look_at_link(at(MIKA), cx);
        ws.refresh_markers(cx);
    });
    w.draw();
    assert_eq!(w.looks().len(), 4, "and does not take the late answer");
}

/// A message can hold any number of links. The card lists so many, counts the
/// others, and has each looked at once (B725: from 257 links on, it asked
/// again at every frame). More links only cost time, and CI runs this with
/// 50 seeds.
#[gpui::test]
fn a_message_of_many_links_is_looked_at_once(cx: &mut TestAppContext) {
    let people = 0..300;
    let html: Vec<String> = people
        .map(|n| link(&format!("https://matrix.to/#/@p{n}:example.org"), "x"))
        .collect();
    let mut w = Window::new(cx, true, &html.join(" "));
    w.cx.dispatch_action(ShowLinks);
    for _ in 0..5 {
        w.draw();
    }
    assert_eq!(w.looks().len(), 50);
    assert!(w.listed().len() <= 50);
}

/// Changes that come while the account has yet to answer make one more
/// question, however many they are.
#[gpui::test]
fn one_question_a_link_is_out(cx: &mut TestAppContext) {
    let mut w = Window::new(cx, true, "text");
    w.workspace.update(w.cx, |ws, cx| {
        for _ in 0..100 {
            ws.look_at_link(at(MESSAGE), cx);
            ws.linked_changed(0, RoomKey(2), cx);
        }
    });
    assert_eq!(w.looks().len(), 1);
    w.draw();
    assert_eq!(w.looks().len(), 2);
}
