// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the panel at a link (`link_panel.rs`, D900 to D902): the
//! browsers it offers and marks, what it warns of, which one gets the link,
//! what "Don't ask again" writes and `link::AskAgain` takes back, and what
//! becomes of a link whose browser does not take it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{BorrowAppContext as _, Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::room_settings::{RoomChange, RoomSettingValues};
use kyubi_matrix::account::rows::{RoomKey, RowPool};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::edit::EditOp;
use kyubi_settings::store::{Context, Place};
use kyubi_settings::write::{Edit, Target};
use serde_json::{Value, json};

use super::super::Workspace;
use super::super::context_menu_tests::{drawn, entries, right_click};
use super::super::link_browsers::{Fake, Known, LinkBrowsers, Program};
use super::super::link_opener::{LINK_WAITS, actions as link};
use super::super::link_panel::settings::{BROWSERS, LEAVE_UNASKED, OPEN_WITH};
use super::super::rich_rows::actions::OpenLink;
use super::click;
use super::links::{linked_row, settings, shown_by};
use super::rich::draw;
use crate::settings::SettingsGlobal;
use crate::snapshot::{LinkAskSnap, LinkBrowserSnap, ModelSnap};

const HREF: &str = "https://example.org/page";
const HOME: &str = "https://example.org/";

/// The browsers of the test's computer, in the order they are found.
pub(super) struct Browsers {
    fox: Arc<Fake>,
    wolf: Arc<Fake>,
    tor: Arc<Fake>,
}

impl Browsers {
    /// Those it has with, or without, a Tor Browser.
    pub(super) fn found(cx: &mut VisualTestContext, with_tor: bool) -> Self {
        let all = Self {
            fox: Arc::default(),
            wolf: Arc::default(),
            tor: Arc::default(),
        };
        let known = |id: &str, name: &str, fake: &Arc<Fake>| Known {
            id: id.to_owned(),
            name: name.to_owned(),
            tor: id == "tor",
            always_private: id == "tor",
            takes_private: id != "tor",
            system: id == "fox",
            icon: None,
            program: Program::Fake(Arc::clone(fake)),
        };
        let mut found = vec![
            known("fox", "Fox", &all.fox),
            known("wolf", "Wolf", &all.wolf),
        ];
        if with_tor {
            found.push(known("tor", "Tor Browser", &all.tor));
        }
        cx.update(|_, cx| cx.set_global(LinkBrowsers::with(found)));
        all
    }

    /// What was opened, by each of them.
    pub(super) fn opened(&self) -> [Vec<(String, bool)>; 3] {
        [&self.fox, &self.wolf, &self.tor].map(|fake| fake.opened.lock().expect("held").clone())
    }

    fn none_opened(&self) -> bool {
        self.opened().iter().all(Vec::is_empty)
    }
}

/// What the account was asked to change for a room.
type Changes = Arc<Mutex<Vec<(String, Value)>>>;

/// An account that keeps the changes of its rooms' settings, and answers
/// that each was made.
struct Changing {
    acct: AcctId,
    changes: Changes,
    /// How often it was asked for its rooms' settings again.
    refreshed: Arc<AtomicUsize>,
}

impl AccountHandle for Changing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::ChangeRoomSettings { changes, done, .. } => {
                if let Ok(mut kept) = self.changes.lock() {
                    let of = |change: RoomChange| (change.key, change.value.unwrap_or_default());
                    kept.extend(changes.into_iter().map(of));
                }
                let _gone = done.send(Ok(()));
            }
            Command::RefreshRoomSettings => {
                self.refreshed.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

struct Test<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    acct: AcctId,
    changes: Changes,
    refreshed: Arc<AtomicUsize>,
    browsers: Browsers,
}

/// Room 1 with one message that links to `href`, of an account under
/// `policy`.
fn test<'a>(cx: &'a mut TestAppContext, name: &str, policy: NetworkPolicy, href: &str) -> Test<'a> {
    let acct = AcctId::new_random();
    settings(cx, name, acct, policy, false);
    // A room's settings are read once modules are there (GT-17).
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let (changes, refreshed) = (Changes::default(), Arc::default());
    let handle = Arc::new(Changing {
        acct,
        changes: Arc::clone(&changes),
        refreshed: Arc::clone(&refreshed),
    });
    let (workspace, cx, _) = shown_by(cx, handle, Some(policy), linked_row(5, href));
    let browsers = Browsers::found(cx, true);
    let mut test = Test {
        workspace,
        cx,
        acct,
        changes,
        refreshed,
        browsers,
    };
    test.settle();
    test
}

impl Test<'_> {
    fn settle(&mut self) {
        draw(self.cx);
        self.cx.run_until_parked();
        draw(self.cx);
    }

    fn run(&mut self, action: impl gpui::Action) {
        self.cx.dispatch_action(action);
        self.settle();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    fn ask(&mut self) {
        self.run(OpenLink::default());
    }

    fn asked(&mut self) -> Option<LinkAskSnap> {
        let ws = self.workspace.clone();
        self.cx.update(|_, cx| {
            let ws = ws.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Timeline { link, .. }) => link,
                _ => None,
            }
        })
    }

    fn panel(&mut self) -> LinkBrowserSnap {
        let asked = self.asked().expect("the panel is open");
        *asked.browser.expect("it is the panel at a link")
    }

    /// The names the panel offers, the marked one with a star.
    fn offers(&mut self) -> Vec<String> {
        let offers = self.panel().offers.into_iter();
        offers
            .map(|offer| offer.name + if offer.marked { "*" } else { "" })
            .collect()
    }

    fn status(&mut self) -> String {
        let ws = self.workspace.clone();
        self.cx.update(|_, cx| {
            let status = ws.read(cx).status.as_ref();
            status.map_or_default(ToString::to_string)
        })
    }

    /// The account says what the settings of room 1 resolve to.
    fn room_has(&mut self, with: &str, leave: &str) {
        let values = || {
            RoomSettingValues(vec![
                (OPEN_WITH.to_owned(), Some(json!(with))),
                (LEAVE_UNASKED.to_owned(), Some(json!(leave))),
            ])
        };
        let event = AccountEvent::RoomSettings {
            room: RoomKey(1),
            values: values(),
            in_thread: values(),
        };
        let acct = self.acct.to_string();
        self.workspace.update(self.cx, |ws, cx| {
            let handle = Arc::clone(&ws.accounts[0].handle);
            ws.features
                .before_event(0, &acct, &handle, AccountState::Syncing, &event, cx);
        });
        self.settle();
    }

    /// What `key` resolves to for the account.
    fn account_has(&mut self, key: &str) -> Value {
        let account = self.acct.to_string();
        self.cx.update(|_, cx| {
            let context = Context::Account {
                account: &account,
                place: Place::Account,
            };
            let settings = &cx.global::<SettingsGlobal>().0;
            let stack = settings.stack(&context).expect("the account's settings");
            stack.inspect(key).expect("the setting").value
        })
    }

    fn profile_has(&mut self, key: &str) -> Value {
        self.cx.update(|_, cx| {
            let context = Context::Window { profile: "default" };
            let settings = &cx.global::<SettingsGlobal>().0;
            let stack = settings.stack(&context).expect("the profile's settings");
            stack.inspect(key).expect("the setting").value
        })
    }

    fn changes(&self) -> Vec<(String, Value)> {
        self.changes.lock().expect("held").clone()
    }

    /// Writes `key` in the settings of the account.
    fn write(&mut self, target: Target, key: &str, value: Value) {
        let edit = Edit {
            target,
            condition: None,
            key: key.to_owned(),
            op: EditOp::Set(value),
        };
        self.cx.update(|_, cx| {
            let written =
                cx.update_global::<SettingsGlobal, _>(|settings, _| settings.0.write(&edit));
            written.expect("written");
        });
        self.settle();
    }

    fn policy(&mut self, policy: NetworkPolicy) {
        self.workspace
            .update(self.cx, |ws, _| ws.accounts[0].policy = policy);
    }
}

fn page(private: bool) -> Vec<(String, bool)> {
    vec![(HREF.to_owned(), private)]
}

/// Under `direct` the panel offers every browser and warns of nothing, and
/// nothing opens before the answer. The snapshot never holds the link, and
/// `enter` opens the marked browser.
#[gpui::test]
fn a_link_waits_for_a_browser(cx: &mut TestAppContext) {
    let mut t = test(cx, "waits", NetworkPolicy::Direct, HREF);
    t.ask();
    assert_eq!(t.offers(), ["Fox*", "Wolf", "Tor Browser"]);
    let panel = t.panel();
    assert_eq!((panel.leaves, panel.doubtful), ("nothing", false));
    assert_eq!(panel.remember, Some(false));
    assert!(t.browsers.none_opened(), "nothing opens before the answer");
    let snap = format!("{:?}", t.asked());
    assert!(!snap.contains("example.org"), "{snap}");

    t.ask();
    assert_eq!(t.status(), LINK_WAITS);
    assert!(t.asked().is_some(), "the panel stays");

    t.keys("enter");
    assert_eq!(t.browsers.opened(), [page(false), vec![], vec![]]);
    assert!(t.asked().is_none());
    assert_eq!(t.status(), "Opened in Fox.");
    assert_eq!(t.cx.opened_url(), None, "the browser itself got it");
}

/// A digit opens its browser, a click does the same, and the one used last
/// is marked next time.
#[gpui::test]
fn a_digit_or_a_click_opens_its_browser(cx: &mut TestAppContext) {
    let mut t = test(cx, "digit", NetworkPolicy::Direct, HREF);
    t.ask();
    t.keys("2");
    assert_eq!(t.browsers.opened(), [vec![], page(false), vec![]]);
    t.ask();
    assert_eq!(t.offers(), ["Fox", "Wolf*", "Tor Browser"]);
    t.keys("9");
    assert!(t.status().starts_with("Refused"));
    assert!(t.asked().is_some());
    click(t.cx, "kyubi.link.browser.3");
    t.settle();
    assert_eq!(t.browsers.opened()[2], page(false));
}

/// The arrow keys move the mark around, and `escape` or a press elsewhere
/// drops the question.
#[gpui::test]
fn the_mark_moves_and_the_panel_closes(cx: &mut TestAppContext) {
    let mut t = test(cx, "moves", NetworkPolicy::Direct, HREF);
    t.ask();
    t.keys("left");
    assert_eq!(t.offers(), ["Fox", "Wolf", "Tor Browser*"]);
    t.keys("right right");
    assert_eq!(t.offers(), ["Fox", "Wolf*", "Tor Browser"]);
    t.keys("escape");
    assert!(t.asked().is_none());
    t.ask();
    assert!(t.asked().is_some());
    t.cx.simulate_click(
        gpui::point(gpui::px(3.), gpui::px(3.)),
        gpui::Modifiers::default(),
    );
    t.settle();
    assert!(t.asked().is_none());
    assert!(t.browsers.none_opened());
    assert!(t.cx.read_from_clipboard().is_none());
}

/// Over Tor the same browsers are offered, with a warning, and Tor Browser
/// is marked. Any of them opens the link: it is the user's choice (D900).
#[gpui::test]
fn over_tor_the_user_is_told_and_not_stopped(cx: &mut TestAppContext) {
    let mut t = test(cx, "tor", NetworkPolicy::Tor, HREF);
    t.ask();
    assert_eq!(t.offers(), ["Fox", "Wolf", "Tor Browser*"]);
    assert_eq!(t.panel().leaves, "tor");
    let text = t.asked().expect("open").text;
    assert!(text.contains("real address"), "{text}");
    t.keys("1");
    assert_eq!(t.browsers.opened(), [page(false), vec![], vec![]]);
    t.ask();
    assert_eq!(t.offers()[2], "Tor Browser*", "whatever was used last");
    t.keys("enter");
    assert_eq!(t.browsers.opened()[2], page(false));
}

/// Without a Tor Browser nothing is marked for an account over Tor, so
/// `enter` alone never leaves it.
#[gpui::test]
fn without_tor_browser_nothing_is_marked(cx: &mut TestAppContext) {
    let mut t = test(cx, "no-tor", NetworkPolicy::Tor, HREF);
    t.browsers = Browsers::found(t.cx, false);
    t.ask();
    assert_eq!(t.offers(), ["Fox", "Wolf"]);
    t.keys("enter");
    assert!(t.status().starts_with("Refused"));
    assert!(t.browsers.none_opened());
    t.keys("right enter");
    assert_eq!(t.browsers.opened()[0], page(false));
}

/// `network.tor.required` counts as Tor, and a policy that is not known does
/// too, in words of its own; a proxy has a warning of its own.
#[gpui::test]
fn each_connection_has_its_warning(cx: &mut TestAppContext) {
    let texts = [
        (Some((NetworkPolicy::Direct, true)), "tor"),
        (None, "tor"),
        (Some((NetworkPolicy::Proxy, false)), "proxy"),
    ]
    .map(|(policy, leaves)| {
        let acct = AcctId::new_random();
        if let Some((policy, require_tor)) = policy {
            settings(cx, "warnings", acct, policy, require_tor);
        } else {
            cx.update(|cx| {
                if cx.has_global::<SettingsGlobal>() {
                    let _gone = cx.remove_global::<SettingsGlobal>();
                }
            });
        }
        let handle = Arc::new(Changing {
            acct,
            changes: Changes::default(),
            refreshed: Arc::default(),
        });
        let row = linked_row(5, HREF);
        let policy = policy.map(|(policy, _)| policy);
        let (workspace, cx, _) = shown_by(cx, handle, policy, row);
        let browsers = Browsers::found(cx, true);
        let mut t = Test {
            workspace,
            cx,
            acct,
            changes: Changes::default(),
            refreshed: Arc::default(),
            browsers,
        };
        t.ask();
        assert_eq!(t.panel().leaves, leaves);
        t.asked().expect("open").text
    });
    assert!(texts[1].contains("cannot tell"), "{}", texts[1]);
    assert!(texts[2].contains("proxy"), "{}", texts[2]);
    assert!(texts[0] != texts[1] && texts[0] != texts[2]);
}

/// `link::Copy` copies the link, by its key and by its button.
#[gpui::test]
fn the_link_can_be_copied_instead(cx: &mut TestAppContext) {
    let mut t = test(cx, "copied", NetworkPolicy::Proxy, HREF);
    t.ask();
    click(t.cx, "kyubi.link.copy");
    t.settle();
    let copied = t.cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some(HREF));
    assert!(t.asked().is_none());
    assert!(t.browsers.none_opened());
}

/// A text that names another site raises doubt: nothing is marked, and it
/// asks even where links open unasked.
#[gpui::test]
fn a_doubtful_link_always_asks(cx: &mut TestAppContext) {
    let html = "<a href=\"https://other.example/\">bank.example</a>";
    let mut t = test(cx, "doubtful", NetworkPolicy::Direct, HREF);
    let row = super::rich::html_row(5, "bank.example", html);
    super::feed(
        &t.workspace,
        t.cx,
        vec![eyeball_im::VectorDiff::Set {
            index: 0,
            value: row,
        }],
    );
    t.room_has("fox", "never");
    t.settle();
    t.ask();
    assert!(t.panel().doubtful);
    assert_eq!(t.offers(), ["Fox", "Wolf", "Tor Browser"]);
    t.keys("enter");
    assert!(t.browsers.none_opened());
}

/// "Don't ask again" writes the browser for the room, and the link opens
/// too. Where the panel warned, the consent goes with it.
#[gpui::test]
fn a_choice_is_remembered_for_the_room(cx: &mut TestAppContext) {
    let mut t = test(cx, "room", NetworkPolicy::Direct, HREF);
    t.room_has("ask", "never");
    t.ask();
    t.keys("a");
    assert_eq!(t.panel().remember, Some(true));
    t.keys("2");
    assert_eq!(t.browsers.opened()[1], page(false));
    assert_eq!(t.changes(), [(OPEN_WITH.to_owned(), json!("wolf"))]);
    assert_eq!(
        t.status(),
        "Opened in Wolf. Links in this room now open there without asking."
    );

    t.policy(NetworkPolicy::Tor);
    t.changes.lock().expect("held").clear();
    t.ask();
    t.keys("a 1");
    let both = [
        (OPEN_WITH.to_owned(), json!("fox")),
        (LEAVE_UNASKED.to_owned(), json!("tor")),
    ];
    assert_eq!(t.changes(), both);
    t.changes.lock().expect("held").clear();
    t.ask();
    t.keys("a 3");
    let with = (OPEN_WITH.to_owned(), json!("tor"));
    assert_eq!(t.changes(), [with], "Tor Browser takes no consent");
}

/// For the account it goes in the account's settings. For the profile it is
/// offered only where nothing is left behind (LB-9).
#[gpui::test]
fn a_choice_is_remembered_more_widely(cx: &mut TestAppContext) {
    let mut t = test(cx, "wide", NetworkPolicy::Proxy, HREF);
    t.room_has("ask", "never");
    t.ask();
    t.keys("a");
    let scope = |t: &mut Test<'_>| {
        t.run(link::NextScope);
        t.panel().scope
    };
    assert_eq!(scope(&mut t), "this account");
    assert_eq!(scope(&mut t), "this room", "never the profile");
    assert_eq!(scope(&mut t), "this account");
    t.keys("1");
    assert_eq!(t.account_has(OPEN_WITH), json!("fox"));
    assert_eq!(t.account_has(LEAVE_UNASKED), json!("proxy"));
    assert_eq!(t.profile_has(OPEN_WITH), json!("ask"));
    let follows = [OPEN_WITH, LEAVE_UNASKED].map(|key| (key.to_owned(), Value::Null));
    assert_eq!(t.changes(), follows, "the room has nothing of its own");
    let refreshed = t.refreshed.load(Ordering::Relaxed);
    assert!(refreshed > 0, "its rooms are to know (B931)");

    t.policy(NetworkPolicy::Direct);
    t.ask();
    t.keys("a");
    assert_eq!(scope(&mut t), "this account");
    assert_eq!(scope(&mut t), "this profile");
    t.keys("2");
    assert_eq!(t.profile_has(OPEN_WITH), json!("wolf"));
    assert_eq!(t.profile_has(LEAVE_UNASKED), json!("never"));
    assert_eq!(
        t.account_has(OPEN_WITH),
        json!("wolf"),
        "what the account had of its own would hide it"
    );
}

/// With a browser set the link opens there unasked, the status line says so,
/// and `link::AskAgain` has the room ask again.
#[gpui::test]
fn a_remembered_browser_opens_unasked(cx: &mut TestAppContext) {
    let mut t = test(cx, "unasked", NetworkPolicy::Direct, HREF);
    t.run(link::AskAgain);
    assert!(t.status().starts_with("Refused"), "it asks already");
    t.room_has("wolf", "never");
    t.ask();
    assert!(t.asked().is_none());
    assert_eq!(t.browsers.opened(), [vec![], page(false), vec![]]);
    assert_eq!(t.status(), "Opened in Wolf without asking.");

    click(t.cx, ".ask_again");
    t.settle();
    let both = [
        (OPEN_WITH.to_owned(), json!("ask")),
        (LEAVE_UNASKED.to_owned(), json!("never")),
    ];
    assert_eq!(t.changes(), both);
    assert!(t.status().contains("ask again"));

    // The panel comes on request, whatever is set.
    t.run(OpenLink {
        ask: true,
        ..OpenLink::default()
    });
    assert!(t.asked().is_some());
}

/// Consent is for what the panel warned of: a browser set for a proxy does
/// not open unasked once the account uses Tor, and one that is gone asks.
#[gpui::test]
fn what_was_agreed_to_has_its_bounds(cx: &mut TestAppContext) {
    let mut t = test(cx, "bounds", NetworkPolicy::Proxy, HREF);
    for (policy, with, leave, opens) in [
        (NetworkPolicy::Proxy, "wolf", "never", false),
        (NetworkPolicy::Proxy, "wolf", "proxy", true),
        (NetworkPolicy::Tor, "wolf", "proxy", false),
        (NetworkPolicy::Tor, "wolf", "tor", true),
        (NetworkPolicy::Tor, "tor", "never", true),
        (NetworkPolicy::Direct, "gone", "tor", false),
    ] {
        t.policy(policy);
        t.room_has(with, leave);
        t.ask();
        assert_eq!(t.asked().is_none(), opens, "{policy:?} {with} {leave}");
        t.run(link::Cancel);
    }
}

/// The account goes over to Tor while the panel is open: what it said is not
/// true any more, so nothing opens and it asks anew.
#[gpui::test]
fn a_changed_connection_asks_anew(cx: &mut TestAppContext) {
    let mut t = test(cx, "changed", NetworkPolicy::Direct, HREF);
    t.ask();
    t.policy(NetworkPolicy::Tor);
    t.keys("1");
    assert!(t.browsers.none_opened());
    assert_eq!(t.panel().leaves, "tor");
    assert!(t.status().contains("choose again"));
    t.keys("1");
    assert_eq!(t.browsers.opened()[0], page(false));
}

/// A Tor Browser that runs without taking links is not started: the link is
/// copied, the panel says so, and leads back to the browsers.
#[gpui::test]
fn a_running_tor_browser_gets_the_link_by_the_clipboard(cx: &mut TestAppContext) {
    let mut t = test(cx, "deaf", NetworkPolicy::Tor, HREF);
    t.browsers.tor.deaf.store(true, Ordering::Relaxed);
    t.ask();
    t.keys("enter");
    assert!(t.browsers.none_opened());
    assert!(t.panel().copied);
    let copied = t.cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some(HREF));
    t.keys("1");
    assert!(t.browsers.none_opened(), "no browser is shown");
    t.keys("backspace");
    assert!(!t.panel().copied);
    t.keys("enter");
    assert!(t.panel().copied);
    t.keys("enter");
    assert!(t.asked().is_none());
}

/// A browser that does not start is named, and nothing is remembered.
#[gpui::test]
fn a_browser_that_does_not_start_is_said(cx: &mut TestAppContext) {
    let mut t = test(cx, "broken", NetworkPolicy::Direct, HREF);
    t.browsers.fox.broken.store(true, Ordering::Relaxed);
    t.ask();
    t.keys("a 1");
    assert!(
        t.status().starts_with("Fox did not start"),
        "{}",
        t.status()
    );
    assert_eq!(t.changes(), []);
    t.ask();
    assert_eq!(t.offers()[0], "Fox*", "it was not used");
}

/// The user's list decides the order, what is offered and which opens a
/// private window; with none left the system's browser is the one.
#[gpui::test]
fn the_list_of_browsers_is_the_users(cx: &mut TestAppContext) {
    let mut t = test(cx, "list", NetworkPolicy::Direct, HREF);
    let write = |t: &mut Test<'_>, list: Value| {
        t.write(Target::Profile("default".to_owned()), BROWSERS, list);
    };
    write(
        &mut t,
        json!([
            { "browser": "wolf", "show": true, "private": true },
            { "browser": "gone", "show": true, "private": false },
            { "browser": "fox", "show": false, "private": false },
        ]),
    );
    t.ask();
    assert_eq!(t.offers(), ["Wolf*", "Tor Browser"]);
    t.keys("1");
    assert_eq!(t.browsers.opened(), [vec![], page(true), vec![]]);

    write(
        &mut t,
        json!([
            { "browser": "wolf", "show": false, "private": false },
            { "browser": "fox", "show": false, "private": false },
            { "browser": "tor", "show": false, "private": false },
        ]),
    );
    t.ask();
    assert_eq!(t.offers(), ["The system\u{2019}s browser*"]);
    t.keys("enter");
    assert_eq!(t.cx.opened_url().as_deref(), Some(HREF));
}

/// A mail link is for the system's program, which is asked about alone and
/// every time.
#[gpui::test]
fn a_mail_link_goes_to_the_systems_program(cx: &mut TestAppContext) {
    let mut t = test(cx, "mail", NetworkPolicy::Tor, "mailto:ann@example.org");
    t.room_has("fox", "tor");
    t.ask();
    let asked = t.asked().expect("open");
    assert_eq!(asked.ask, "program");
    assert!(asked.text.contains("real address"));
    assert_eq!(t.panel().remember, None);
    t.keys("enter");
    assert_eq!(t.cx.opened_url().as_deref(), Some("mailto:ann@example.org"));
    assert!(t.browsers.none_opened());
}

/// Nothing opens a link of a message that only another account could read
/// (D46), also where that became so under the open panel.
#[gpui::test]
fn a_pooled_message_opens_no_link(cx: &mut TestAppContext) {
    let mut t = test(cx, "pooled", NetworkPolicy::Direct, HREF);
    t.ask();
    let mut row = linked_row(5, HREF);
    row.pool = Some(RowPool::Hidden {
        by: AcctId::new_random(),
    });
    super::feed(
        &t.workspace,
        t.cx,
        vec![eyeball_im::VectorDiff::Set {
            index: 0,
            value: row,
        }],
    );
    t.keys("1");
    assert!(t.status().starts_with("Refused"), "{}", t.status());
    assert!(t.browsers.none_opened());
}

/// What is handed over is the address as the URL library writes it.
#[gpui::test]
fn the_address_is_the_one_that_was_read(cx: &mut TestAppContext) {
    let mut t = test(cx, "read", NetworkPolicy::Direct, "HTTPS://Example.ORG");
    t.ask();
    t.keys("1");
    assert_eq!(t.browsers.opened()[0], [(HOME.to_owned(), false)]);
}

/// Consent that was taken back counts no more, also in an account that is
/// paused and so does not say what its rooms' settings are now (B930).
#[gpui::test]
fn consent_taken_back_counts_at_once(cx: &mut TestAppContext) {
    let mut t = test(cx, "stale", NetworkPolicy::Tor, HREF);
    let account = || Target::Account(t.acct.to_string());
    let (with, leave) = (account(), account());
    t.write(with, OPEN_WITH, json!("wolf"));
    t.write(leave, LEAVE_UNASKED, json!("tor"));
    t.room_has("wolf", "tor");
    t.run(link::AskAgain);
    assert_eq!(
        t.status(),
        "Links in this account ask again which browser opens them."
    );
    t.ask();
    assert!(t.browsers.none_opened());
    assert_eq!(t.panel().leaves, "tor");
    t.keys("escape");

    t.room_has("wolf", "tor");
    t.ask();
    assert_eq!(t.browsers.opened()[1], page(false), "as the account says");
}

/// Where the browser set for links takes none, the panel leads to all the
/// others (B934).
#[gpui::test]
fn a_link_that_was_not_taken_can_go_elsewhere(cx: &mut TestAppContext) {
    let mut t = test(cx, "elsewhere", NetworkPolicy::Tor, HREF);
    t.browsers.tor.deaf.store(true, Ordering::Relaxed);
    t.room_has("tor", "never");
    t.ask();
    assert!(t.panel().copied);
    t.keys("backspace");
    assert_eq!(t.offers().len(), 3);
    t.keys("1");
    assert_eq!(t.browsers.opened()[0], page(false));
}

/// The system's browser opens a private window too where the user wants one,
/// which the system itself could not have it do (B935).
#[gpui::test]
fn the_systems_browser_opens_a_private_window(cx: &mut TestAppContext) {
    let mut t = test(cx, "system-private", NetworkPolicy::Direct, HREF);
    let list = json!([{ "browser": "fox", "show": true, "private": true }]);
    t.write(Target::Profile("default".to_owned()), BROWSERS, list);
    t.room_has("system", "never");
    t.ask();
    assert_eq!(t.browsers.opened()[0], page(true));
    assert_eq!(t.cx.opened_url(), None);
}

/// A message that is not loaded any more is not taken for another account's
/// (B936).
#[gpui::test]
fn a_link_opens_after_its_message_left_the_loaded_rows(cx: &mut TestAppContext) {
    let mut t = test(cx, "left", NetworkPolicy::Direct, HREF);
    t.ask();
    super::feed(
        &t.workspace,
        t.cx,
        vec![eyeball_im::VectorDiff::Remove { index: 0 }],
    );
    t.settle();
    t.keys("1");
    assert_eq!(t.browsers.opened()[0], page(false));
}

/// A choice for the account holds in the very room it was made in, whatever
/// that room had of its own.
#[gpui::test]
fn a_choice_for_the_account_holds_in_a_room_with_its_own(cx: &mut TestAppContext) {
    let mut t = test(cx, "own", NetworkPolicy::Proxy, HREF);
    t.room_has("fox", "never");
    t.ask();
    t.keys("a");
    t.run(link::NextScope);
    assert_eq!(t.panel().scope, "this account");
    t.keys("2");
    assert_eq!(t.account_has(OPEN_WITH), json!("wolf"));
    assert_eq!(t.account_has(LEAVE_UNASKED), json!("proxy"));
    let changes = [
        (OPEN_WITH.to_owned(), json!("wolf")),
        (LEAVE_UNASKED.to_owned(), Value::Null),
    ];
    assert_eq!(t.changes(), changes);
}

/// What "Ask again" left in an account's own settings does not outlast a
/// choice for the profile, though it showed no difference to it (B1100).
#[gpui::test]
fn a_choice_for_the_profile_outlasts_ask_again(cx: &mut TestAppContext) {
    let mut t = test(cx, "again", NetworkPolicy::Direct, HREF);
    let account = Target::Account(t.acct.to_string());
    t.write(account, OPEN_WITH, json!("ask"));
    t.room_has("ask", "never");
    t.ask();
    t.keys("a");
    t.run(link::NextScope);
    t.run(link::NextScope);
    assert_eq!(t.panel().scope, "this profile");
    t.keys("2");
    assert_eq!(t.account_has(OPEN_WITH), json!("wolf"));
    assert_eq!(t.changes(), [(OPEN_WITH.to_owned(), Value::Null)]);
}

/// While the connection is not known nothing lasting is agreed to (D904):
/// the link opens, and the next one asks.
#[gpui::test]
fn an_unknown_connection_takes_no_lasting_choice(cx: &mut TestAppContext) {
    let mut t = test(cx, "unknown", NetworkPolicy::Direct, HREF);
    t.workspace.update(t.cx, |ws, _| ws.reroutes.hold(0));
    t.ask();
    assert_eq!(t.panel().leaves, "tor");
    assert_eq!(t.panel().remember, None);
    t.keys("a 1");
    assert_eq!(t.browsers.opened()[0], page(false));
    assert_eq!(t.changes(), []);
}

/// The first link waits until the browsers are known, and is dropped where
/// the user has gone elsewhere by then.
#[gpui::test]
fn the_first_link_waits_for_the_browsers(cx: &mut TestAppContext) {
    let mut t = test(cx, "first", NetworkPolicy::Direct, HREF);
    let waits = |t: &mut Test<'_>| {
        t.cx.update(|_, cx| cx.global_mut::<LinkBrowsers>().look_waits())
    };
    for stays in [true, false] {
        let found = waits(&mut t);
        t.ask();
        assert!(t.asked().is_none(), "nothing is known yet");
        if !stays {
            t.keys("secondary-shift-p");
        }
        found.send(()).expect("a look waits");
        t.settle();
        assert_eq!(t.asked().is_some(), stays);
        t.keys("escape");
    }
    assert!(t.browsers.none_opened());
}

/// The tooltip of the link, which waited when it was clicked, does not cover
/// the panel (B939).
#[gpui::test]
fn no_tooltip_lies_over_the_panel(cx: &mut TestAppContext) {
    let mut t = test(cx, "tooltip", NetworkPolicy::Direct, HREF);
    let at = t.cx.update(|window, cx| {
        let drawn = crate::a11y::Pressables::drawn(window, cx).into_iter();
        let mut links = drawn.filter(|one| one.id.ends_with(".row.5.link.0"));
        links.next().expect("the link is drawn").bounds.center()
    });
    let mut rests = |clicked: bool| {
        let (none, keys) = (None::<gpui::MouseButton>, gpui::Modifiers::default());
        t.cx.simulate_mouse_move(gpui::point(gpui::px(2.), gpui::px(2.)), none, keys);
        t.settle();
        // A real pointer moves more than once over what it stops at.
        for _ in 0..2 {
            t.cx.simulate_mouse_move(at, none, keys);
            t.settle();
        }
        if clicked {
            t.cx.simulate_click(at, keys);
        }
        t.cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        t.settle();
        (t.asked().is_some(), t.cx.debug_bounds("tip").is_some())
    };
    assert_eq!(rests(false), (false, true));
    assert_eq!(rests(true), (true, false));
}

/// A message's menu offers to choose a browser only for a link that one
/// opens.
#[gpui::test]
fn the_menu_offers_browsers_for_web_links_alone(cx: &mut TestAppContext) {
    let mut t = test(cx, "menu", NetworkPolicy::Direct, HREF);
    let matrix = "https://matrix.to/#/!hall:example.org";
    for (href, offered) in [(HREF, true), (matrix, false), ("magnet:?xt=0", false)] {
        super::feed(
            &t.workspace,
            t.cx,
            vec![eyeball_im::VectorDiff::Set {
                index: 0,
                value: linked_row(5, href),
            }],
        );
        t.settle();
        let link = drawn(t.cx, "kyubi.panel.timeline", ".row.5.link.0");
        right_click(t.cx, link);
        t.settle();
        let entries = entries(&t.workspace, t.cx);
        assert!(!entries.is_empty(), "the menu is open");
        assert_eq!(entries.contains(&"open_link_with"), offered, "{href}");
        t.keys("escape");
    }
}
