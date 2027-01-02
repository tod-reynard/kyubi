// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of sending to several rooms (`broadcast.rs`,
//! `broadcast_view.rs`) with two fake accounts that answer as the actor
//! does and hold each send until the test ends it: the picker by keyboard
//! alone and by mouse alone, the question that names both accounts, one
//! send at a time within an account, a failed send sent again, a stopped
//! run, the flags that need no picker, a room that stops receiving while
//! the picker is open, and a file sent from its review dialog.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Entity, Focusable as _, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::attachment::NameMode;
use kyubi_core::broadcast::Relations;
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_core::send::PrivacyRead;
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::host::Broadcast;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::attachments::NotSent;
use kyubi_matrix::account::broadcast::{
    BroadcastCommand, BroadcastError, BroadcastOutcome, BroadcastRoom, BroadcastSend, KeptOut,
};
use kyubi_matrix::account::downloads::ReceivedFile;
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};
use kyubi_matrix::account::rows::{Keys, RoomEntry, RoomKey, UserKey};
use kyubi_matrix::account::send_as::Target;
use kyubi_matrix::account::spaces::SpaceRef;
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::broadcast::{BroadcastRunSnap, BroadcastSnap, actions};
use super::super::broadcast_view::calls;
use super::super::draft_text;
use super::super::drafts::ReplyTo;
use super::super::layouts::ROOMS_DROPPED;
use super::super::open_by_mouse_tests::{BACK, FORWARD, side_button};
use super::attaching::picture;
use super::forward::same;
use super::{draft, workspace_of};

/// One fake account: its rooms, and the sends it holds.
pub(super) struct Account {
    acct: AcctId,
    keys: Keys,
    rooms: Mutex<Vec<BroadcastRoom>>,
    pub(super) sends: Mutex<Vec<BroadcastSend>>,
    /// Whether it does not say yet whom a message mentions, and who waits
    /// for it.
    silent: AtomicBool,
    waiting: Mutex<Vec<oneshot::Sender<DraftText>>>,
    /// Whether it is too busy to name its rooms, and who waits for them.
    busy: AtomicBool,
    unnamed: Mutex<Vec<oneshot::Sender<Vec<BroadcastRoom>>>>,
    /// The rooms that ask before a send.
    asks: Mutex<Vec<RoomKey>>,
    /// Whether something is found in the files it is given.
    finds: AtomicBool,
    /// Whether a received file may go as it is, and the rooms it was asked
    /// about last.
    pub(super) shares: AtomicBool,
    pub(super) same_for: Mutex<Vec<(AcctId, RoomKey)>>,
    /// The items it was told to forget.
    forgotten: Mutex<Vec<u64>>,
}

impl Account {
    fn new(rooms: &[&str]) -> Arc<Self> {
        let keys = Keys::default();
        let rooms = rooms
            .iter()
            .map(|name| {
                let id = format!("!{name}:example.org");
                let room = keys.room(id.as_str().try_into().expect("a room ID"));
                BroadcastRoom {
                    handle: SpaceRef::of(&keys, room).expect("an interned room"),
                    room,
                    name: (*name).to_owned(),
                    direct: false,
                    space: false,
                    upgraded: false,
                    encrypted: true,
                    clear: false,
                    may_send_message: true,
                    may_send_encrypted: true,
                    may_notify: true,
                    read_only: false,
                    keep_out: PrivacyRead::Value(false),
                    out_by_space: false,
                }
            })
            .collect();
        Arc::new(Self {
            acct: AcctId::new_random(),
            keys,
            rooms: Mutex::new(rooms),
            sends: Mutex::new(Vec::new()),
            silent: AtomicBool::new(false),
            shares: AtomicBool::new(false),
            same_for: Mutex::new(Vec::new()),
            waiting: Mutex::new(Vec::new()),
            busy: AtomicBool::new(false),
            unnamed: Mutex::new(Vec::new()),
            asks: Mutex::new(Vec::new()),
            finds: AtomicBool::new(false),
            forgotten: Mutex::new(Vec::new()),
        })
    }

    pub(super) fn room(&self, name: &str) -> RoomKey {
        let id = format!("!{name}:example.org");
        self.keys.room(id.as_str().try_into().expect("a room ID"))
    }

    pub(super) fn change(&self, name: &str, change: impl Fn(&mut BroadcastRoom)) {
        let room = self.room(name);
        let mut rooms = self.rooms.lock().expect("the rooms");
        rooms.iter_mut().filter(|r| r.room == room).for_each(change);
    }

    /// The names of the rooms whose send is out.
    pub(super) fn out(&self) -> Vec<String> {
        let rooms = self.rooms.lock().expect("the rooms");
        let sends = self.sends.lock().expect("the sends");
        sends
            .iter()
            .filter_map(|s| rooms.iter().find(|r| r.room == s.room))
            .map(|r| r.name.clone())
            .collect()
    }

    /// The link the account makes for one of its keys. The same key is
    /// somebody else's in another account.
    fn link_to(&self, user: UserKey) -> String {
        format!("https://matrix.to/#/@{}-{}:example.org", self.acct, user.0)
    }

    /// What the one send that is out says.
    fn body(&self) -> DraftText {
        self.sends.lock().expect("the sends")[0].body.clone()
    }

    /// Ends the one send that is out, and gives it back.
    pub(super) fn end(&self, cx: &mut VisualTestContext, sent: bool) -> (String, bool, bool) {
        self.end_with(
            cx,
            if sent {
                Ok(())
            } else {
                Err(BroadcastError::NotSent)
            },
        )
    }

    fn end_with(
        &self,
        cx: &mut VisualTestContext,
        answer: BroadcastOutcome,
    ) -> (String, bool, bool) {
        let send = self.sends.lock().expect("the sends").remove(0);
        let seen = (
            send.body.text.clone(),
            send.send_as.confirmed_for == Some(self.acct),
            send.again,
        );
        let _heard = send.done.send(answer);
        cx.run_until_parked();
        seen
    }
}

impl Account {
    /// Notes the rooms a file is to go to as it is.
    fn asks_for(&self, rooms: &[(AcctId, RoomKey)]) {
        *self.same_for.lock().expect("the rooms") = rooms.to_vec();
    }

    fn forget(&self, item: u64) {
        self.forgotten.lock().expect("the items").push(item);
    }

    /// Answers, late, those that wait for its rooms.
    fn name_rooms(&self, cx: &mut VisualTestContext) {
        self.busy.store(false, Ordering::SeqCst);
        let waiting = std::mem::take(&mut *self.unnamed.lock().expect("who waits"));
        for done in waiting {
            self.take(BroadcastCommand::Rooms { done });
        }
        cx.run_until_parked();
    }

    /// Answers `command`, but keeps a send for the test to answer.
    fn take(&self, command: BroadcastCommand) {
        match command {
            BroadcastCommand::Rooms { done } if self.busy.load(Ordering::SeqCst) => {
                self.unnamed.lock().expect("who waits").push(done);
            }
            BroadcastCommand::Rooms { done } => {
                let _told = done.send(self.rooms.lock().expect("the rooms").clone());
            }
            BroadcastCommand::Quiet { places, done } => {
                let asks = self.asks.lock().expect("the rooms that ask");
                let quiet = places.into_iter().filter(|(r, _)| !asks.contains(r));
                let _told = done.send(quiet.collect());
            }
            BroadcastCommand::Carry { mut draft, done } => {
                if self.silent.load(Ordering::SeqCst) {
                    self.waiting.lock().expect("who waits").push(done);
                    return;
                }
                for mention in &mut draft.mentions {
                    if let MentionTo::User(user) = mention.to {
                        mention.to = MentionTo::Link(self.link_to(user));
                    }
                }
                let _told = done.send(draft);
            }
            BroadcastCommand::Send(send) => {
                self.sends.lock().expect("the sends").push(send);
            }
        }
    }
}

/// The number of every file it is given.
const ITEM: u64 = 7;

/// The route to a fake account.
struct Handle(Arc<Account>);

impl AccountHandle for Handle {
    fn acct(&self) -> AcctId {
        self.0.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Broadcast(command) => self.0.take(command),
            Command::PrepareAttachment {
                attachment, done, ..
            } => {
                let found = self.0.finds.load(Ordering::SeqCst);
                let _answered = done.send(Ok(picture(ITEM, &attachment.name, found)));
            }
            Command::SameFile(ask) if self.0.shares.load(Ordering::SeqCst) => {
                self.0.asks_for(&ask.to);
                let _answered = ask.done.send(Some(same(self.0.acct, "notes.txt")));
            }
            Command::FetchFile { done, .. } => {
                let _answered = done.send(Ok(ReceivedFile::new(b"abc".to_vec(), "notes.txt")));
            }
            Command::DiscardAttachment { item } => {
                self.0.forget(item);
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A window with two accounts, the first writing in its `kitchen`:
/// the first has `kitchen`, `garden` and `lobby`, the second `kitchen` and
/// `attic`.
pub(super) struct Home<'a> {
    pub(super) one: Arc<Account>,
    pub(super) two: Arc<Account>,
    pub(super) workspace: Entity<Workspace>,
    pub(super) panel: PanelId,
    /// An entry of a room list, to fill in.
    pub(super) entry: RoomEntry,
    pub(super) cx: &'a mut VisualTestContext,
}

impl<'a> Home<'a> {
    pub(super) fn new(cx: &'a mut TestAppContext) -> Self {
        let one = Account::new(&["kitchen", "garden", "lobby"]);
        let two = Account::new(&["kitchen", "attic"]);
        let handles: Vec<Arc<dyn AccountHandle>> = vec![
            Arc::new(Handle(Arc::clone(&one))),
            Arc::new(Handle(Arc::clone(&two))),
        ];
        let (workspace, cx) = workspace_of(cx, handles);
        let entry = workspace.read_with(cx, |ws, _| ws.accounts[0].rooms[0].clone());
        workspace.update(cx, |ws, _| {
            for (at, id) in ["@one:example.org", "@two:example.org"].iter().enumerate() {
                ws.accounts[at].rooms.clear();
                ws.accounts[at].user_id = Some((*id).to_owned());
            }
        });
        let panel = workspace.read_with(cx, |ws, _| ws.layout.focused_panel());
        let mut home = Self {
            one,
            two,
            workspace,
            panel,
            entry,
            cx,
        };
        home.panel = home.open(0, "kitchen");
        home
    }

    /// Opens a room's timeline and gives its panel.
    pub(super) fn open(&mut self, account: usize, name: &str) -> PanelId {
        let room = [&self.one, &self.two][account].room(name);
        self.workspace.update_in(self.cx, |ws, window, cx| {
            ws.open_room(account, room, OpenKind::Target, window, cx);
        });
        self.cx.run_until_parked();
        self.workspace
            .read_with(self.cx, |ws, _| ws.layout.focused_panel())
    }

    /// Writes `text` in the first panel's composer and begins to send it to
    /// several rooms.
    fn begin(&mut self, text: &str, to: Option<Relations>) {
        let panel = self.panel;
        let text = text.to_owned();
        self.workspace.update_in(self.cx, |ws, window, cx| {
            ws.activate_panel(panel.raw(), window, cx);
            let composer = ws.composers.get(&panel.raw()).cloned().expect("a composer");
            composer.update(cx, |state, cx| state.set_value(text, window, cx));
            let focus = composer.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            let asked = Broadcast { text: None, to };
            ws.open_broadcast(panel.raw(), asked, window, cx)
                .expect("a panel with a composer");
        });
        self.cx.run_until_parked();
    }

    /// Has the composer of the panel written in, one of account `account`'s,
    /// hold `draft`.
    fn hold(&mut self, account: usize, draft: &DraftText) {
        let panel = self.panel.raw();
        self.workspace.update_in(self.cx, |ws, window, cx| {
            ws.activate_panel(panel, window, cx);
            let composer = ws.composers[&panel].clone();
            ws.put_draft(&composer, account, draft, window, cx);
            cx.notify();
        });
        self.cx.run_until_parked();
        self.workspace.read_with(self.cx, |ws, cx| {
            let held = ws.draft_in(&ws.composers[&panel], account, cx);
            assert_eq!(held, *draft, "a mention, not text");
        });
    }

    /// Begins to send `text`, or what the first panel's composer holds, to
    /// several rooms.
    fn ask(&mut self, text: Option<String>, to: Option<Relations>) {
        let panel = self.panel.raw();
        self.workspace.update_in(self.cx, |ws, window, cx| {
            ws.open_broadcast(panel, Broadcast { text, to }, window, cx)
                .expect("a panel with a composer");
        });
        self.cx.run_until_parked();
    }

    /// Whom the picker or the question says the message notifies.
    fn calls(&mut self) -> Vec<String> {
        self.workspace.read_with(self.cx, |ws, _| {
            calls(ws.broadcasts.flow.as_ref().expect("the picker or question"))
        })
    }

    pub(super) fn snap(&mut self) -> Option<BroadcastSnap> {
        self.workspace
            .read_with(self.cx, |ws, _| ws.broadcast_snap())
    }

    pub(super) fn stage(&mut self) -> Option<&'static str> {
        self.snap()?.flow.map(|f| f.stage)
    }

    pub(super) fn accounts(&mut self) -> Vec<(usize, usize)> {
        self.snap()
            .and_then(|s| s.flow)
            .map_or_else(Vec::new, |f| f.accounts)
    }

    fn run(&mut self) -> Option<BroadcastRunSnap> {
        self.snap()?.run
    }

    pub(super) fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    pub(super) fn click(&mut self, selector: &'static str) {
        let at = self
            .cx
            .debug_bounds(selector)
            .expect("it is drawn")
            .center();
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
    }

    /// Turns the broadcast module on or off in the first panel's room.
    pub(super) fn module(&mut self, active: bool) {
        let room = self.one.room("kitchen");
        let resolution = Resolution {
            active,
            tier: ServerTier::Unstable,
            reason: if active {
                GateReason::Active(ServerTier::Unstable)
            } else {
                GateReason::Flag
            },
        };
        self.workspace.update(self.cx, |ws, cx| {
            let module = (ModuleId::new("broadcast"), resolution);
            ws.features.set_room_resolutions(0, room, vec![module]);
            cx.notify();
        });
        self.cx.run_until_parked();
    }

    /// Gives the first panel a file and writes `caption` under it.
    fn attach(&mut self, caption: &str) {
        let panel = self.panel.raw();
        self.workspace.update_in(self.cx, |ws, window, cx| {
            ws.activate_panel(panel, window, cx);
            ws.open_review(panel, vec![1], "IMG_1.jpg".to_owned(), window, cx);
        });
        self.cx.run_until_parked();
        self.cx.simulate_input(caption);
        self.cx.run_until_parked();
    }

    /// Whether the first panel still shows its file, and whether the keys
    /// are in its caption.
    pub(super) fn dialog(&mut self) -> (bool, bool) {
        let panel = self.panel.raw();
        self.workspace.update_in(self.cx, |ws, window, cx| {
            let open = ws.review_snap(panel, cx).is_some();
            (open, ws.in_caption(panel, window, cx))
        })
    }

    pub(super) fn draft(&mut self) -> String {
        draft(&self.workspace, self.cx, self.panel, false)
    }

    pub(super) fn status(&mut self) -> Option<String> {
        self.workspace
            .read_with(self.cx, |ws, _| ws.status.as_deref().map(str::to_owned))
    }

    /// What the status line says of rooms not reached, naming one.
    fn unsent(&mut self) -> Option<String> {
        self.workspace.read_with(self.cx, |ws, _| {
            ws.broadcasts.unsent.as_ref().map(|u| u.text(1))
        })
    }

    pub(super) fn note(&mut self) -> Option<String> {
        self.workspace.read_with(self.cx, |ws, _| {
            ws.broadcasts.flow.as_ref().and_then(|f| f.note.clone())
        })
    }
}

/// What is said of the people `mentioning` mentions.
const CAROL: &str = "The message mentions one person. A room they are in may notify them; the \
                     others get a link to them.";
const EVERYONE_IN_ONE: &str = "@room may notify everyone in 1 room.";

/// A draft that mentions `to` alone.
fn only(to: MentionTo) -> DraftText {
    DraftText {
        mentions: vec![DraftMention { range: 4..10, to }],
        ..DraftText::from("ask @Carol")
    }
}

/// A draft that mentions a person and the whole room, with a custom emoji.
fn mentioning() -> DraftText {
    let mention = |range, to| DraftMention { range, to };
    DraftText {
        text: "ask @Carol @room :wave:".to_owned(),
        mentions: vec![
            mention(4..10, MentionTo::User(UserKey(1))),
            mention(11..16, MentionTo::Everyone),
            mention(
                17..23,
                MentionTo::Emoji("mxc://example.org/wave".to_owned()),
            ),
        ],
        ..DraftText::default()
    }
}

const OPEN: Relations = Relations {
    group: false,
    shown: false,
    open: true,
};

/// The picker by keyboard alone: it opens with the room written in ticked,
/// `enter` sends nothing, a filter and `tab` tick rooms of both accounts,
/// the question names both, and going back keeps the ticks. Once confirmed
/// each account sends one message at a time, the draft is gone, and the
/// status line says how it went.
#[gpui::test]
fn a_message_goes_to_the_ticked_rooms_of_two_accounts(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.begin("Dinner is ready", None);
    assert_eq!(home.stage(), Some("picking"));
    assert_eq!(home.accounts(), [(1, 1)], "the room written in");
    home.keys("enter");
    assert_eq!(home.stage(), Some("picking"), "enter sends nothing");

    home.cx.simulate_input("gard");
    home.keys("tab");
    assert_eq!(home.accounts(), [(1, 2)]);
    home.keys("backspace backspace backspace backspace");
    home.cx.simulate_input("attic");
    home.keys("alt-a");
    assert_eq!(home.accounts(), [(1, 2), (2, 1)]);

    home.keys("secondary-enter");
    assert_eq!(home.stage(), Some("asking"), "two accounts: it asks");
    assert!(home.one.out().is_empty() && home.two.out().is_empty());
    home.keys("escape");
    assert_eq!(home.stage(), Some("picking"));
    assert_eq!(home.accounts(), [(1, 2), (2, 1)], "the ticks are kept");
    assert_eq!(home.draft(), "Dinner is ready");

    home.keys("secondary-enter");
    home.keys("ctrl-enter");
    assert_eq!(home.stage(), None);
    assert_eq!(home.draft(), "", "the draft went with the run");
    assert_eq!(home.one.out(), ["kitchen"], "one at a time in an account");
    assert_eq!(home.two.out(), ["attic"], "and every account at once");
    let sent = home.one.end(home.cx, true);
    assert_eq!(sent, ("Dinner is ready".to_owned(), true, false));
    assert_eq!(home.one.out(), ["garden"]);
    assert_eq!(
        home.run(),
        Some(BroadcastRunSnap {
            sent: 1,
            failed: 0,
            sending: 2,
            waiting: 0
        })
    );
    home.one.end(home.cx, true);
    home.two.end(home.cx, true);
    assert_eq!(home.snap(), None);
    assert_eq!(home.status().as_deref(), Some("Sent to 3 rooms"));
}

/// A text that does not fit into one message goes to no room, and the
/// picker says what does: a file.
#[gpui::test]
fn a_text_too_long_for_one_message_goes_nowhere(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    // Each quote takes two bytes in an event.
    let text = "\"".repeat(25_000);
    home.begin(&text, None);
    home.keys("secondary-enter");
    assert_eq!(home.stage(), Some("picking"));
    let note = home.note().expect("it says why");
    assert!(
        note.contains("too long") && note.contains("as a file"),
        "{note}"
    );
    assert_eq!(home.one.out(), Vec::<String>::new());
    assert_eq!(home.draft(), text);
}

/// A message with a mention and a custom emoji, broadcast from the composer:
/// it names Carol and the whole room, for rooms of two accounts. Before it
/// goes, the picker and the question say whom it notifies, and the row of a
/// room where the account may not notify everyone says so. Both accounts send
/// a link to Carol, not the first one's key, which is somebody else's in the
/// second; the emoji is its name (D236, D512). The draft leaves every panel
/// of the room for good.
#[gpui::test]
fn a_mention_stays_one_in_the_rooms_of_two_accounts(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.two.change("attic", |r| r.may_notify = false);
    let draft = mentioning();
    home.hold(0, &draft);
    home.ask(None, None);
    assert_eq!(home.calls(), [EVERYONE_IN_ONE, CAROL]);
    home.cx.simulate_input("attic");
    home.keys("tab");
    assert_eq!(home.accounts(), [(1, 1), (2, 1)]);
    assert_eq!(home.calls(), [EVERYONE_IN_ONE, CAROL]);
    let attic = home.two.room("attic");
    let muted = home.workspace.read_with(home.cx, |ws, _| {
        let flow = ws.broadcasts.flow.as_ref().expect("the picker");
        let mutes = flow.targets().iter().filter(|t| flow.mutes_room(**t));
        mutes
            .filter_map(|t| flow.room(*t))
            .map(|(room, _)| room)
            .collect::<Vec<_>>()
    });
    assert_eq!(muted, [attic]);

    home.keys("secondary-enter");
    assert_eq!(home.stage(), Some("asking"));
    assert_eq!(home.calls(), [EVERYONE_IN_ONE, CAROL], "and here again");
    home.keys("ctrl-enter");
    for account in [&home.one, &home.two] {
        let body = account.body();
        assert_eq!(body.text, draft.text);
        let to: Vec<_> = body.mentions.into_iter().map(|m| (m.range, m.to)).collect();
        assert_eq!(
            to,
            [
                (4..10, MentionTo::Link(home.one.link_to(UserKey(1)))),
                (11..16, MentionTo::Everyone),
                (17..23, MentionTo::Nobody),
            ]
        );
    }
    home.one.end(home.cx, true);
    home.two.end(home.cx, true);
    assert_eq!(home.draft(), "");
    home.open(0, "garden");
    home.open(0, "kitchen");
    let shown = home.workspace.read_with(home.cx, |ws, cx| {
        let panel = ws.layout.focused_panel().raw();
        ws.draft_in(&ws.composers[&panel], 0, cx)
    });
    assert_eq!(shown, DraftText::default(), "it does not come back");
}

/// `@room` typed as text is text: it notifies nobody, and nothing says it
/// would.
#[gpui::test]
fn a_typed_room_mention_is_text(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.begin("look, @room", None);
    assert_eq!(home.stage(), Some("picking"));
    assert_eq!(home.calls(), Vec::<String>::new());
}

/// A flag shows no list, so a message that notifies somebody asks first,
/// even through one account; `/broadcast` keeps the mentions of its text.
#[gpui::test]
fn a_flag_asks_before_it_notifies_anyone(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.open(0, "garden");
    let command = "/broadcast --open ";
    let draft = draft_text::behind(command, mentioning());
    home.hold(0, &draft);
    home.ask(Some(mentioning().text), Some(OPEN));
    assert_eq!(home.stage(), Some("asking"));
    assert_eq!(home.accounts(), [(1, 2)]);
    let everyone = "@room may notify everyone in 2 rooms.";
    assert_eq!(home.calls(), [everyone, CAROL]);
    assert_eq!(home.one.out(), Vec::<String>::new());
    home.keys("ctrl-enter");
    let carol = &home.one.body().mentions[0];
    assert_eq!(carol.range, 4..10);
    assert_eq!(carol.to, MentionTo::Link(home.one.link_to(UserKey(1))));
    assert_eq!(home.draft(), "");
}

/// If the account does not say whom the message mentions, nothing goes: its
/// mentions would be names, and notify nobody.
#[gpui::test]
fn a_mention_that_cannot_be_carried_is_not_sent(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.one.silent.store(true, Ordering::SeqCst);
    home.hold(0, &mentioning());
    for stops in [true, false] {
        home.ask(None, None);
        assert_eq!(home.stage(), Some("reading"));
        if stops {
            home.one.waiting.lock().expect("who waits").clear();
        } else {
            home.cx.executor().advance_clock(Duration::from_secs(3));
        }
        home.cx.run_until_parked();
        assert_eq!(home.snap(), None);
        assert_eq!(
            home.status().as_deref(),
            Some("Refused: this account did not say whom the message mentions. Try again")
        );
        assert_eq!(home.draft(), mentioning().text);
    }
    // An answer that comes too late begins nothing.
    let late = home.one.waiting.lock().expect("who waits").pop();
    let _late = late.expect("it waits").send(mentioning());
    home.cx.run_until_parked();
    assert_eq!(home.snap(), None);
    assert!(home.one.out().is_empty() && home.two.out().is_empty());
}

/// A room that was said to stay quiet and that `@room` would notify by now,
/// since its level changed, is asked about: after the picker, though one
/// account alone sends, and after the question, which is asked again. A room
/// that is not notified any more asks nothing (BR-15).
#[gpui::test]
fn a_room_that_would_now_be_notified_is_asked_about(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.open(0, "garden");
    let two = "@room may notify everyone in 2 rooms.";
    let more = Some("@room notifies more rooms than was said before.");
    for to in [None, Some(OPEN)] {
        home.one.change("garden", |r| r.may_notify = false);
        home.hold(0, &only(MentionTo::Everyone));
        home.ask(None, to);
        if to.is_none() {
            home.cx.simulate_input("gard");
            home.keys("tab");
        } else {
            assert_eq!(home.stage(), Some("asking"));
        }
        assert_eq!(home.accounts(), [(1, 2)]);
        assert_eq!(home.calls(), [EVERYONE_IN_ONE]);
        assert_eq!(home.note(), None);

        home.one.change("garden", |r| r.may_notify = true);
        // The list and the question have a chord each, on macOS two.
        home.keys(if to.is_none() {
            "secondary-enter"
        } else {
            "ctrl-enter"
        });
        assert_eq!(home.stage(), Some("asking"));
        assert_eq!(home.calls(), [two]);
        assert_eq!(home.note().as_deref(), more);
        assert!(home.one.out().is_empty(), "nothing went yet");

        home.one.change("kitchen", |r| r.may_notify = false);
        home.keys("ctrl-enter");
        assert_eq!(home.stage(), None, "fewer than was said");
        home.one.end(home.cx, true);
        home.one.end(home.cx, true);
        assert_eq!(home.status().as_deref(), Some("Sent to 2 rooms"));
        home.one.change("kitchen", |r| r.may_notify = true);
    }
}

/// Nothing changed since the picker said whom the message notifies: it goes
/// without a question.
#[gpui::test]
fn what_the_picker_said_is_not_asked_again(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.hold(0, &mentioning());
    home.ask(None, None);
    home.keys("secondary-enter");
    assert_eq!(home.stage(), None);
    assert_eq!(home.one.out(), ["kitchen"]);
}

/// Trying again shows no list, so it asks before it notifies anyone, and
/// sends the same links.
#[gpui::test]
fn trying_again_asks_before_it_notifies_anyone(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    for (to, said) in [
        (MentionTo::User(UserKey(1)), CAROL),
        (MentionTo::Everyone, EVERYONE_IN_ONE),
    ] {
        home.hold(0, &only(to));
        home.ask(None, Some(OPEN));
        assert_eq!(home.stage(), Some("asking"), "a flag asks for either");
        assert_eq!(home.calls(), [said]);
        home.keys("ctrl-enter");
        let first = home.one.body();
        home.one.end(home.cx, false);

        home.cx.dispatch_action(actions::RetryFailed);
        home.cx.run_until_parked();
        assert_eq!(home.stage(), Some("asking"));
        assert_eq!(home.calls(), [said]);
        assert_eq!(home.one.out(), Vec::<String>::new());
        home.keys("ctrl-enter");
        assert_eq!(home.one.body(), first);
        home.one.end(home.cx, true);
    }
}

/// The links are made by the account the message was written in, whose keys
/// they are, also when that is not the first. When it is removed, a message
/// that waits to be sent again keeps the names alone, and asks nothing.
#[gpui::test]
fn the_account_written_in_makes_the_links(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.panel = home.open(1, "attic");
    home.hold(1, &only(MentionTo::User(UserKey(1))));
    home.ask(None, Some(OPEN));
    assert_eq!(home.accounts(), [(1, 1), (2, 1)]);
    home.keys("ctrl-enter");
    let link = MentionTo::Link(home.two.link_to(UserKey(1)));
    for account in [&home.one, &home.two] {
        assert_eq!(account.body().mentions[0].to, link);
    }
    home.one.end(home.cx, false);
    home.two.end(home.cx, true);

    home.workspace
        .update(home.cx, |ws, _| ws.forget_broadcast_account(1));
    home.cx.dispatch_action(actions::RetryFailed);
    home.cx.run_until_parked();
    if home.stage() == Some("asking") {
        // A flag's message goes through another account than it was written
        // in, which asks by itself.
        assert_eq!(home.calls(), Vec::<String>::new());
        home.keys("ctrl-enter");
    }
    let body = home.one.body();
    assert_eq!(body.text, "ask @Carol");
    assert_eq!(body.mentions[0].to, MentionTo::Nobody);
}

/// The picker by mouse alone, and nothing in the snapshot that names a
/// room, an account or the text.
#[gpui::test]
fn the_picker_works_by_mouse_and_its_snapshot_names_nothing(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.begin("Dinner is ready", None);
    let flow = home.snap().and_then(|s| s.flow).expect("the picker");
    let rows: Vec<(&str, usize, &str)> = flow
        .rows
        .iter()
        .map(|r| (r.kind, r.depth, r.checked))
        .collect();
    assert_eq!(
        rows,
        [
            ("window", 0, "all"),
            ("relation", 1, "all"),
            ("relation", 1, "all"),
            ("relation", 1, "all"),
            ("account", 0, "some"),
            ("space", 1, "some"),
            ("room", 2, "none"),
            ("room", 2, "all"),
            ("room", 2, "none"),
            ("account", 0, "none"),
            ("space", 1, "none"),
            ("room", 2, "none"),
            ("room", 2, "none"),
        ]
    );
    let said = format!("{flow:?}");
    for name in ["example", "@", "kitchen", "Dinner", "Account"] {
        assert!(!said.contains(name), "{name} is in the snapshot");
    }
    home.click("broadcast-row-6");
    assert_eq!(home.accounts(), [(1, 2)]);
    home.click("broadcast-send");
    // One account, as the picker showed: nothing is asked.
    assert_eq!(home.stage(), None);
    assert_eq!(home.one.out().len(), 1);
}

/// The keys stay in the filter, so a screen reader is told of each row they
/// reach: its name, its place and whether it is ticked.
#[gpui::test]
fn the_row_the_keys_are_on_is_spoken(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.begin("Hello", None);
    let mut spoken = |keys: &str| {
        home.cx.simulate_keystrokes(keys);
        home.cx.run_until_parked();
        let tree = home
            .cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a screen reader is connected");
        let tree: serde_json::Value = serde_json::from_str(&tree).expect("a tree");
        tree["nodes"]
            .as_object()
            .expect("the nodes")
            .values()
            .filter(|node| node["aria"]["role"] == "Status")
            .filter_map(|node| node["aria"]["label"].as_str())
            .find(|label| label.contains(" of 13; "))
            .map(str::to_owned)
    };
    // The picker opens on the composer's own room, which is ticked.
    let room = spoken("up").expect("a room above it");
    assert!(room.ends_with(", 7 of 13; not ticked"), "{room}");
    let ticked = spoken("tab up").expect("the same room");
    assert_eq!(ticked, room.replace("not ticked", "ticked"));
    let account = spoken("up up").expect("its account");
    assert!(account.ends_with(", 5 of 13; partly ticked"), "{account}");
}

/// A room the account only reads (D350) says so, cannot be ticked, and is
/// left out of what a flag names. One that becomes read-only while the
/// picker is open is unticked before anything goes.
#[gpui::test]
fn a_read_only_room_receives_nothing(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.open(0, "garden");
    home.one.change("garden", |r| r.read_only = true);
    home.begin("Hello", None);
    home.cx.simulate_input("garden");
    home.keys("tab");
    assert_eq!(home.accounts(), [(1, 1)], "the room written in alone");
    let mut said = home.workspace.read_with(home.cx, |ws, _| {
        let flow = ws.broadcasts.flow.as_ref().expect("the picker");
        let rooms = flow.shown.rows.iter().map(|at| &flow.tree.nodes[*at]);
        rooms
            .filter_map(|n| n.own.and_then(|l| flow.barred_text(l)))
            .collect::<Vec<_>>()
    });
    said.dedup();
    assert_eq!(said, ["read-only for this account"], "in each of its rows");

    home.one.change("kitchen", |r| r.read_only = true);
    home.keys("secondary-enter");
    assert_eq!(home.stage(), Some("picking"));
    assert_eq!(home.accounts(), []);
    home.keys("escape");
    home.one.change("kitchen", |r| r.read_only = false);
    home.begin("Hello", Some(OPEN));
    assert_eq!(home.one.out(), ["kitchen"]);
    home.one.end(home.cx, true);
    assert_eq!(
        home.status().as_deref(),
        Some("Sent to 1 room, left out 1 room that cannot receive it")
    );
}

/// Keeps a room out of messages to several rooms.
pub(super) fn keep_out(room: &mut BroadcastRoom) {
    room.keep_out = PrivacyRead::Value(true);
}

/// What the picker says of the rows its filter shows, each text once.
fn barred(home: &mut Home<'_>) -> Vec<&'static str> {
    let mut said = home.workspace.read_with(home.cx, |ws, _| {
        let flow = ws.broadcasts.flow.as_ref().expect("the picker");
        let rooms = flow.shown.rows.iter().map(|at| &flow.tree.nodes[*at]);
        rooms
            .filter_map(|n| n.own.and_then(|l| flow.barred_text(l)))
            .collect::<Vec<_>>()
    });
    said.dedup();
    said
}

/// What the picker or the question says of the rooms passed over.
fn passed(home: &mut Home<'_>) -> Option<String> {
    home.workspace.read_with(home.cx, |ws, _| {
        ws.broadcasts.flow.as_ref().and_then(|f| f.passed_text())
    })
}

const GARDEN_TAKES_NONE: &str = "garden takes no messages to several rooms";

/// A room its settings keep out (D237) cannot be ticked and says why. A
/// tick on several rooms and a flag pass over it, and the picker, the
/// question and the status line name it.
#[gpui::test]
fn a_room_kept_out_is_passed_over_and_named(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.one.change("garden", keep_out);
    home.begin("Hello", None);
    assert_eq!(passed(&mut home), None, "nothing was asked of it");
    home.cx.simulate_input("garden");
    home.keys("tab");
    assert_eq!(home.accounts(), [(1, 1)], "the room written in alone");
    assert_eq!(barred(&mut home), ["kept out by its settings"]);
    home.keys("alt-a");
    assert_eq!(home.accounts(), [(1, 1)]);
    assert_eq!(passed(&mut home).as_deref(), Some(GARDEN_TAKES_NONE));

    // The first account's row ticks the rooms that take the message, and
    // unticks them again.
    home.keys("escape");
    home.begin("Hello", None);
    home.click("broadcast-row-4");
    assert_eq!(home.accounts(), [(1, 2)]);
    let flow = home.snap().and_then(|s| s.flow).expect("the picker");
    assert_eq!((flow.left_out, flow.passed_over), (0, 1));
    home.click("broadcast-row-4");
    assert_eq!((home.accounts(), passed(&mut home)), (vec![], None));
    home.keys("escape");

    // A flag that needs no question, and one that asks.
    home.open(0, "garden");
    home.begin("Hello", Some(OPEN));
    assert_eq!(home.one.out(), ["kitchen"]);
    home.one.end(home.cx, true);
    let said = format!("Sent to 1 room. {GARDEN_TAKES_NONE}");
    assert_eq!(home.status(), Some(said));
    home.open(1, "attic");
    home.begin("Hello", Some(OPEN));
    assert_eq!(home.stage(), Some("asking"));
    assert_eq!(home.accounts(), [(1, 1), (2, 1)]);
    assert_eq!(passed(&mut home).as_deref(), Some(GARDEN_TAKES_NONE));
}

/// The room is out for every account of the profile, whichever of them has
/// the setting (D237), and the row in the other says that it is not its own.
#[gpui::test]
fn one_account_keeps_a_room_out_for_all(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.two.change("kitchen", keep_out);
    let none = "kitchen takes no messages to several rooms";
    for (by_space, why) in [
        (false, "kept out by its settings"),
        (true, "kept out by a space it is in"),
    ] {
        home.two.change("kitchen", |r| r.out_by_space = by_space);
        home.begin("Hello", None);
        assert_eq!(home.accounts(), [], "not even the room written in");
        assert_eq!(passed(&mut home).as_deref(), Some(none));
        home.cx.simulate_input("kitchen");
        home.cx.run_until_parked();
        let said = barred(&mut home);
        let [first, second] = said[..] else {
            panic!("one text for each account: {said:?}");
        };
        assert_eq!(first, "kept out by another account's settings");
        assert_eq!(second, why);
        home.keys("escape");
    }

    home.begin("Hello", Some(OPEN));
    assert_eq!(home.status(), Some(format!("Refused: {none}")));
    assert_eq!(home.draft(), "Hello", "a refused message is kept");
    assert!(home.one.out().is_empty() && home.two.out().is_empty());
}

/// An account that is too busy to name its rooms in time is asked again
/// before anything goes, and what it said late counts. Until it has said
/// which rooms it keeps out, the question comes and says so.
#[gpui::test]
fn an_account_that_answers_late_is_asked_again(cx: &mut TestAppContext) {
    const WAIT: Duration = Duration::from_secs(4);
    const NOTE: &str = "did not answer, so a room kept out there may not be shown as such.";
    let silent = |home: &mut Home<'_>| {
        home.workspace.read_with(home.cx, |ws, _| {
            let flow = ws.broadcasts.flow.as_ref().expect("the flow");
            ws.silent_text(flow)
                .is_some_and(|text| text.ends_with(NOTE))
        })
    };
    let wait = |home: &mut Home<'_>| {
        home.cx.executor().advance_clock(WAIT);
        home.cx.run_until_parked();
    };
    let mut home = Home::new(cx);
    home.two.change("kitchen", keep_out);

    // Asked again at the send, it answers.
    home.two.busy.store(true, Ordering::SeqCst);
    home.begin("Hello", None);
    wait(&mut home);
    assert_eq!(home.accounts(), [(1, 1)], "nothing is known of it yet");
    assert!(silent(&mut home));
    home.two.busy.store(false, Ordering::SeqCst);
    home.keys("secondary-enter");
    assert_eq!((home.stage(), home.accounts()), (Some("picking"), vec![]));
    assert!(!silent(&mut home) && home.one.out().is_empty());
    home.keys("escape");

    // It answers once the others have been waited for, and is too busy at
    // the send.
    home.two.unnamed.lock().expect("who waits").clear();
    home.two.busy.store(true, Ordering::SeqCst);
    home.begin("Hello", None);
    wait(&mut home);
    assert_eq!(home.accounts(), [(1, 1)]);
    home.two.name_rooms(home.cx);
    home.two.busy.store(true, Ordering::SeqCst);
    home.keys("secondary-enter");
    wait(&mut home);
    assert_eq!((home.stage(), home.accounts()), (Some("picking"), vec![]));
    home.keys("escape");

    // It never answers: a flag of one account asks, and says why.
    home.begin("Hello", Some(OPEN));
    wait(&mut home);
    wait(&mut home);
    assert_eq!(home.stage(), Some("asking"));
    assert!(silent(&mut home) && home.one.out().is_empty());
    // It does before the user says yes.
    home.two.busy.store(false, Ordering::SeqCst);
    home.keys("ctrl-enter");
    let none = "Refused: kitchen takes no messages to several rooms";
    assert_eq!(home.status().as_deref(), Some(none));
    assert_eq!(home.one.out(), Vec::<String>::new());
}

/// What an account said before does not count as its answer now: one that
/// stops, or is too busy, when it is asked again could not be read, and one
/// that kept a room out still does.
#[gpui::test]
fn an_account_that_stops_keeps_its_rooms_out(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.open(0, "garden");
    for (keeps, said) in [
        (true, "kept out by another account's settings"),
        (false, "its settings could not be read"),
    ] {
        let read = PrivacyRead::Value(keeps);
        home.two.change("kitchen", |r| r.keep_out = read);
        home.begin("Hello", None);
        home.cx.simulate_input("garden");
        home.keys("tab");
        home.two.busy.store(true, Ordering::SeqCst);
        let kitchen = if keeps { vec![(1, 1)] } else { vec![(1, 2)] };
        assert_eq!(
            home.accounts(),
            kitchen,
            "garden, and the kitchen if it may"
        );
        if keeps {
            // The room both are in is not ticked, so the second is not asked.
            home.workspace.update_in(home.cx, |ws, window, cx| {
                ws.ask_rooms(vec![1], &HashMap::new(), window, cx);
            });
        } else {
            home.keys("secondary-enter");
        }
        home.two.unnamed.lock().expect("who waits").clear();
        home.cx.run_until_parked();
        assert_eq!(home.stage(), Some("picking"));
        assert_eq!(home.accounts(), [(1, 1)], "garden alone");
        home.keys("backspace backspace backspace backspace backspace backspace");
        home.cx.simulate_input("kitchen");
        home.cx.run_until_parked();
        assert_eq!(barred(&mut home), [said]);
        home.two.busy.store(false, Ordering::SeqCst);
        home.keys("escape");
    }
}

/// A removed account keeps no room out any more, and leaves no name of its
/// rooms behind.
#[gpui::test]
fn a_removed_account_keeps_nothing_out(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    for name in ["kitchen", "attic"] {
        home.two.change(name, keep_out);
    }
    home.open(0, "garden");
    home.open(1, "attic");
    home.begin("Hello", Some(OPEN));
    assert_eq!(home.one.out(), ["garden"]);
    home.workspace
        .update(home.cx, |ws, cx| ws.account_removed(1, cx));
    home.one.end(home.cx, true);
    let kitchen = "Sent to 1 room. kitchen takes no messages to several rooms";
    assert_eq!(home.status().as_deref(), Some(kitchen), "not the attic");
}

/// A setting that cannot be read keeps the room out, and says that, also
/// where another account could not read it.
#[gpui::test]
fn a_room_whose_setting_is_unread_is_kept_out(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.one
        .change("garden", |r| r.keep_out = PrivacyRead::Failed);
    home.begin("Hello", None);
    home.cx.simulate_input("garden");
    home.keys("tab");
    assert_eq!(home.accounts(), [(1, 1)]);
    assert_eq!(barred(&mut home), ["its settings could not be read"]);
    home.keys("escape");
    home.two
        .change("kitchen", |r| r.keep_out = PrivacyRead::Failed);
    home.begin("Hello", None);
    assert_eq!(home.accounts(), [], "not even the room written in");
}

/// A setting changed while the picker or the question is open counts, also
/// where another account has it: what was ticked is unticked and named, and
/// nothing goes before the user has sent again or been asked anew.
#[gpui::test]
fn a_room_kept_out_meanwhile_receives_nothing(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.begin("Hello", None);
    home.cx.simulate_input("garden");
    home.keys("tab");
    home.two.change("kitchen", keep_out);
    home.keys("secondary-enter");
    assert_eq!(home.stage(), Some("picking"));
    assert_eq!(home.accounts(), [(1, 1)], "garden alone");
    let none = "kitchen takes no messages to several rooms";
    assert_eq!(passed(&mut home).as_deref(), Some(none));
    assert_eq!(home.one.out(), Vec::<String>::new());
    home.keys("escape");

    home.two
        .change("kitchen", |r| r.keep_out = PrivacyRead::Value(false));
    home.open(0, "garden");
    home.open(1, "attic");
    home.begin("Hello", Some(OPEN));
    assert_eq!((home.stage(), passed(&mut home)), (Some("asking"), None));
    home.one.change("garden", keep_out);
    home.keys("ctrl-enter");
    assert_eq!(home.stage(), Some("asking"), "about what is left");
    assert_eq!(home.accounts(), [(1, 1), (2, 1)]);
    assert_eq!(passed(&mut home).as_deref(), Some(GARDEN_TAKES_NONE));
    assert!(home.one.out().is_empty() && home.two.out().is_empty());
    let flow = home.snap().and_then(|s| s.flow).expect("the question");
    assert_eq!(flow.left_out, 0, "it is named, not counted too");
    home.keys("ctrl-enter");
    assert_eq!(home.one.out(), ["kitchen"]);
    assert_eq!(home.two.out(), ["attic"]);
}

/// The account refuses a room whose setting changed once the message was on
/// its way. It is said so and not tried again, unless the setting could not
/// be read.
#[gpui::test]
fn a_room_the_account_keeps_out_is_not_tried_again(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    for (why, said, again) in [
        (KeptOut::Set, "kept out by its settings", false),
        (KeptOut::Unread, "its settings could not be read", true),
    ] {
        home.begin("Hello", Some(OPEN));
        home.one
            .end_with(home.cx, Err(BroadcastError::KeptOut(why)));
        let text = format!("Not sent to kitchen ({said})");
        assert_eq!(home.unsent(), Some(text));
        home.cx.dispatch_action(actions::RetryFailed);
        home.cx.run_until_parked();
        assert_eq!(!home.one.out().is_empty(), again, "{said}");
        if again {
            home.one.end(home.cx, true);
        } else {
            home.cx.dispatch_action(actions::DismissFailed);
            home.cx.run_until_parked();
        }
        assert_eq!(home.snap(), None);
    }

    // A room that failed for another reason and is kept out by now.
    home.open(1, "attic");
    home.begin("Hello", Some(OPEN));
    home.keys("ctrl-enter");
    home.one.end(home.cx, false);
    home.two.end(home.cx, false);
    home.two.change("attic", keep_out);
    home.cx.dispatch_action(actions::RetryFailed);
    home.cx.run_until_parked();
    assert_eq!(home.one.out(), ["kitchen"]);
    assert_eq!(home.two.out(), Vec::<String>::new());
    home.one.end(home.cx, true);
    assert_eq!(home.status().as_deref(), Some("Sent to 1 room"));
    assert_eq!(
        home.unsent().as_deref(),
        Some("Not sent to attic (kept out by its settings)")
    );
}

/// A failed send does not end the run. What failed is kept, named in the
/// status line, and sent again alone when the user asks.
#[gpui::test]
fn what_failed_is_sent_again_alone(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.open(0, "garden");
    home.begin("Hello", Some(OPEN));
    assert_eq!(home.stage(), None, "one account's open rooms: no question");
    let first = home.one.out();
    home.one.end(home.cx, false);
    home.one.end(home.cx, true);
    assert_eq!(home.status().as_deref(), Some("Sent to 1 of 2 rooms"));
    assert_eq!(home.snap().map(|s| s.unsent), Some(1));

    home.cx.dispatch_action(actions::RetryFailed);
    home.cx.run_until_parked();
    assert_eq!(home.one.out(), first);
    let (_, confirmed, again) = home.one.end(home.cx, true);
    assert!(again && !confirmed);
    assert_eq!(home.snap(), None);
    assert_eq!(home.status().as_deref(), Some("Sent to 1 room"));
}

/// A stopped run ends what is out and begins nothing more; until it has
/// ended, no other starts in the profile.
#[gpui::test]
fn a_stopped_run_begins_no_other_room(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.open(0, "garden");
    home.begin("Hello", Some(OPEN));
    home.begin("Another", Some(OPEN));
    assert_eq!(
        home.status().as_deref(),
        Some("Refused: another message is still being sent to several rooms")
    );
    assert_eq!(home.draft(), "Another", "a refused message is kept");
    home.cx.dispatch_action(actions::Stop);
    home.cx.run_until_parked();
    assert!(home.run().is_some(), "one send is still out");
    home.one.end(home.cx, true);
    assert_eq!(home.one.out(), Vec::<String>::new());
    assert_eq!(home.snap(), None);
    assert_eq!(home.status().as_deref(), Some("Stopped: sent to 1 of 2"));
}

/// A flag whose rooms go through two accounts asks, and `escape` there
/// sends nothing and keeps the draft.
#[gpui::test]
fn a_flag_that_reaches_another_account_asks(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.open(1, "attic");
    home.begin("Hello", Some(OPEN));
    assert_eq!(home.stage(), Some("asking"));
    assert_eq!(home.accounts(), [(1, 1), (2, 1)]);
    home.keys("escape");
    assert_eq!(home.snap(), None);
    assert_eq!(home.draft(), "Hello");
    assert!(home.one.out().is_empty() && home.two.out().is_empty());
}

/// A room that stops receiving while the picker is open is unticked and
/// said, and nothing goes until the user sends again. One that asks before
/// a send is asked about even through one account.
#[gpui::test]
fn a_room_that_changed_is_looked_at_again(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.begin("Hello", None);
    home.cx.simulate_input("lobby");
    home.keys("tab");
    assert_eq!(home.accounts(), [(1, 2)]);
    home.one.change("lobby", |r| r.may_send_encrypted = false);
    home.keys("secondary-enter");
    assert_eq!(home.stage(), Some("picking"));
    assert_eq!(home.accounts(), [(1, 1)]);
    assert!(home.note().is_some_and(|n| n.contains("1 room cannot")));
    assert_eq!(home.one.out(), Vec::<String>::new());

    let kitchen = home.one.room("kitchen");
    home.one.asks.lock().expect("the rooms").push(kitchen);
    home.keys("secondary-enter");
    assert_eq!(home.stage(), Some("asking"));
    home.keys("ctrl-enter");
    let (_, confirmed, _) = home.one.end(home.cx, true);
    assert!(confirmed);
}

/// The keys go back to the composer the message was written in, and what
/// was written meanwhile is not cleared.
#[gpui::test]
fn closing_the_picker_gives_the_keys_back(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.begin("Hello", None);
    home.keys("escape");
    assert_eq!(home.snap(), None);
    home.cx.simulate_input("!");
    home.cx.run_until_parked();
    assert_eq!(home.draft(), "!Hello");
    home.begin("   ", None);
    assert_eq!(home.snap(), None);
    assert_eq!(
        home.status().as_deref(),
        Some("Refused: write the message first")
    );
}

/// The mouse's side buttons lead nowhere under the picker, which has the
/// keys (D205).
#[gpui::test]
fn a_jump_by_mouse_waits_for_the_picker(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    let garden = home.open(0, "garden");
    let focused = |home: &mut Home<'_>| {
        home.workspace
            .read_with(home.cx, |ws, _| ws.layout.focused_panel())
    };
    side_button(home.cx, BACK);
    assert_eq!(focused(&mut home), home.panel, "back in the kitchen");
    home.begin("Hello", None);
    side_button(home.cx, FORWARD);
    assert_eq!(home.stage(), Some("picking"));
    assert_eq!(focused(&mut home), home.panel);
    home.keys("escape");
    side_button(home.cx, FORWARD);
    assert_eq!(focused(&mut home), garden, "and jumps once it is closed");
}

/// Once a question that no picker came before is answered with yes, the
/// keys are the composer's again, and the run can be stopped from there.
#[gpui::test]
fn after_a_flags_question_the_keys_go_back(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.open(0, "garden");
    home.open(1, "attic");
    home.begin("Hello", Some(OPEN));
    assert_eq!(home.stage(), Some("asking"));
    home.keys("ctrl-enter");
    assert_eq!(home.stage(), None);
    assert_eq!(home.run().map(|r| (r.sending, r.waiting)), Some((2, 1)));
    home.cx.simulate_input("next");
    home.cx.run_until_parked();
    assert_eq!(home.draft(), "next", "the composer has the keys");
    home.cx.dispatch_action(actions::Stop);
    home.cx.run_until_parked();
    home.one.end(home.cx, true);
    home.two.end(home.cx, true);
    assert_eq!(home.one.out(), Vec::<String>::new(), "the stop was heard");
    assert_eq!(home.status().as_deref(), Some("Stopped: sent to 2 of 3"));
}

/// Rooms that cannot receive when the others are sent to again stay listed
/// as not reached, with why, until they are or the user dismisses them.
#[gpui::test]
fn a_room_left_out_of_a_retry_is_not_forgotten(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.open(1, "attic");
    home.begin("Hello", Some(OPEN));
    home.keys("ctrl-enter");
    home.one.end(home.cx, false);
    home.two.end(home.cx, false);
    assert_eq!(
        home.unsent().as_deref(),
        Some("Not sent to kitchen and 1 more")
    );

    home.two.change("attic", |r| {
        r.may_send_message = false;
        r.may_send_encrypted = false;
    });
    home.cx.dispatch_action(actions::RetryFailed);
    home.cx.run_until_parked();
    assert_eq!(home.one.out(), ["kitchen"]);
    assert_eq!(home.two.out(), Vec::<String>::new());
    home.one.end(home.cx, true);
    assert_eq!(home.status().as_deref(), Some("Sent to 1 room"));
    assert_eq!(
        home.unsent().as_deref(),
        Some("Not sent to attic (cannot receive it now)")
    );

    home.workspace
        .update(home.cx, |ws, cx| ws.account_removed(1, cx));
    assert_eq!(home.snap(), None, "nothing names a removed account's room");
}

/// What a flag leaves out is still said once the run has ended.
#[gpui::test]
fn what_a_flag_leaves_out_is_said_at_the_end(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.open(0, "garden");
    home.one.change("garden", |r| r.upgraded = true);
    home.begin("Hello", Some(OPEN));
    assert_eq!(home.one.out(), ["kitchen"]);
    home.one.end(home.cx, true);
    assert_eq!(
        home.status().as_deref(),
        Some("Sent to 1 room, left out 1 room that cannot receive it")
    );
}

/// A message that may still go out by itself is not offered to be sent
/// again, or the room could get it twice. One whose account stopped before it
/// answered may be in the queue too.
#[gpui::test]
fn a_message_that_may_still_go_is_not_sent_again(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.begin("Hello", Some(OPEN));
    drop(home.one.sends.lock().expect("the sends").remove(0));
    home.cx.run_until_parked();
    assert_eq!(
        home.unsent().as_deref(),
        Some("Not sent to kitchen (it may still go out)")
    );
    home.cx.dispatch_action(actions::DismissFailed);
    home.cx.run_until_parked();
    home.begin("Hello", Some(OPEN));
    home.one.end_with(home.cx, Err(BroadcastError::StillQueued));
    assert_eq!(
        home.unsent().as_deref(),
        Some("Not sent to kitchen (it may still go out)")
    );
    home.cx.dispatch_action(actions::RetryFailed);
    home.cx.run_until_parked();
    assert_eq!(home.one.out(), Vec::<String>::new());
    assert_eq!(home.snap().map(|s| s.unsent), Some(1));
    home.cx.dispatch_action(actions::DismissFailed);
    home.cx.run_until_parked();
    assert_eq!(home.snap(), None);
}

/// The status bar says how far a message is, and has the button that stops
/// it, also where the user has hidden the bar (D420). What it says of a
/// failure goes with one press.
#[gpui::test]
fn a_hidden_status_bar_still_says_how_far_a_message_is(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.open(0, "garden");
    home.workspace
        .update(home.cx, |ws, _| ws.status_bar.shown = false);
    home.begin("Hello", Some(OPEN));
    assert!(home.cx.debug_bounds("broadcast-status").is_some());
    home.click("broadcast-status-stop");
    home.one.end(home.cx, false);
    assert_eq!(home.snap().map(|s| s.unsent), Some(1));
    assert!(home.status().is_some());
    home.click("broadcast-status-dismiss");
    assert_eq!((home.snap(), home.status()), (None, None));
    assert!(home.cx.debug_bounds("status-bar").is_none());
}

/// One room is held through one account: ticked under the second, it
/// leaves the first.
#[gpui::test]
fn a_room_of_both_accounts_goes_through_the_one_ticked_last(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.begin("Hello", None);
    assert_eq!(home.accounts(), [(1, 1)]);
    home.cx.simulate_input("kitchen");
    home.cx.run_until_parked();
    let flow = home.snap().and_then(|s| s.flow).expect("the picker");
    let last = flow.rows.iter().rposition(|r| r.kind == "room");
    let row = last.expect("the second account's kitchen");
    home.cx.dispatch_action(actions::Press { row, fold: false });
    home.cx.run_until_parked();
    assert_eq!(home.accounts(), [(2, 1)]);
    home.keys("secondary-enter");
    assert_eq!(home.two.out(), ["kitchen"]);
    assert_eq!(home.one.out(), Vec::<String>::new());
}

/// A layout opened while the user is asked which rooms a message goes to
/// ends that, since the panel it was written in is gone: nothing is sent,
/// the status line says so, and the draft goes along with the room.
#[gpui::test]
fn another_layout_ends_a_broadcast_not_started(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.begin("Dinner is ready", None);
    assert_eq!(home.stage(), Some("picking"));
    let layout = crate::actions::OpenLayout {
        name: Some("classic".to_owned()),
        place: None,
    };
    home.workspace.update_in(home.cx, |ws, window, cx| {
        ws.open_layout(&layout, window, cx);
    });
    home.cx.run_until_parked();
    assert_eq!(home.stage(), None);
    assert_eq!(home.status().as_deref(), Some(ROOMS_DROPPED));
    home.panel = home
        .workspace
        .read_with(home.cx, |ws, _| ws.layout.focused_panel());
    assert_eq!(home.draft(), "Dinner is ready");
    assert!(home.one.out().is_empty() && home.two.out().is_empty());
}

/// A file under review goes to rooms of both accounts with its caption: the
/// key opens the list from the caption, closing it leaves the file where it
/// was, and once the user has said yes each account gets the file as it was
/// reviewed. The composer's draft is another message and stays.
#[gpui::test]
fn a_reviewed_file_goes_to_rooms_of_two_accounts(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.module(true);
    home.begin("Dinner is ready", None);
    home.keys("escape");
    home.attach("the menu");
    assert_eq!(home.dialog(), (true, true));

    home.keys("secondary-shift-enter");
    let flow = home.snap().and_then(|s| s.flow).expect("the picker");
    assert_eq!((flow.stage, flow.file), ("picking", true));
    let said = format!("{flow:?}");
    for name in ["menu", "IMG", "image"] {
        assert!(!said.contains(name), "{name} is in the snapshot");
    }
    home.keys("escape");
    assert_eq!(home.dialog(), (true, true), "nothing was lost");
    assert_eq!(home.snap(), None);

    home.two.change("attic", keep_out);
    home.keys("secondary-shift-enter");
    home.cx.simulate_input("attic");
    home.keys("tab");
    assert_eq!(home.accounts(), [(1, 1)], "kept out for a file too");
    home.keys("escape");
    home.two
        .change("attic", |r| r.keep_out = PrivacyRead::Value(false));

    home.keys("secondary-shift-enter");
    home.cx.simulate_input("attic");
    home.keys("tab secondary-enter");
    assert_eq!(home.stage(), Some("asking"));
    assert_eq!(home.accounts(), [(1, 1), (2, 1)]);
    assert_eq!(home.dialog(), (true, false), "nothing went yet");
    home.keys("ctrl-enter");
    assert_eq!(home.dialog(), (false, false));
    assert_eq!(*home.one.forgotten.lock().expect("the items"), [ITEM]);
    for account in [&home.one, &home.two] {
        let sends = account.sends.lock().expect("the sends");
        let [send] = sends.as_slice() else {
            panic!("one send each");
        };
        assert_eq!(send.body.text, "the menu");
        let file = send.file.as_ref().expect("the file");
        assert!(file.name == NameMode::Neutral && file.confirmed.is_empty());
    }
    home.one.end(home.cx, true);
    home.two.end(home.cx, true);
    assert_eq!(home.status().as_deref(), Some("Sent to 2 rooms"));
    assert_eq!(home.draft(), "Dinner is ready");
    // The keys are the panel's again, not the closed dialog's.
    let in_panel = home.workspace.update_in(home.cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel();
        ws.handle_for(panel, cx).contains_focused(window, cx)
    });
    assert!(in_panel);
}

/// The list of rooms says that a file is no reply there, where its dialog
/// called it one, and only there.
#[gpui::test]
fn a_file_for_several_rooms_is_no_reply(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.module(true);
    let (panel, acct) = (home.panel, home.one.acct);
    let room = home.one.room("kitchen");
    for replies in [false, true] {
        home.workspace.update(home.cx, |ws, _| {
            let target = Target { acct, room };
            let reply = replies.then_some(ReplyTo::of(5, target));
            ws.timeline_ui.entry(panel.raw()).or_default().reply_to = reply;
        });
        home.attach("");
        home.keys("secondary-shift-enter");
        let told = home.workspace.read_with(home.cx, |ws, _| {
            ws.broadcasts.flow.as_ref().map(|f| f.was_reply)
        });
        assert_eq!(told, Some(replies));
        home.keys("escape escape");
        assert_eq!(home.dialog(), (false, false));
    }
}

/// What was found in a file is confirmed in its dialog first, and goes with
/// the file. A room whose settings refuse such a file is said so and is not
/// tried again; one the server did not take it for is, with the same file.
#[gpui::test]
fn a_file_that_a_room_refuses_is_said_so(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.one.finds.store(true, Ordering::SeqCst);
    home.attach("");
    home.keys("secondary-shift-enter");
    let off = "Refused: sending to several rooms is off here";
    assert_eq!(home.status().as_deref(), Some(off));
    home.module(true);
    home.keys("secondary-shift-enter");
    let first = "Refused: confirm what was found in the file first";
    assert_eq!(home.status().as_deref(), Some(first));
    assert_eq!(home.snap(), None);

    home.keys("alt-c secondary-shift-enter");
    home.cx.simulate_input("garden");
    home.keys("tab secondary-enter");
    let confirmed = |home: &Home<'_>| {
        let sends = home.one.sends.lock().expect("the sends");
        let file = sends.first().and_then(|s| s.file.as_ref());
        file.map(|f| f.confirmed.clone())
    };
    assert_eq!(confirmed(&home), Some(vec![4]));
    let refused = SendError::NotSent(NotSent::Refused);
    let (body, ..) = home
        .one
        .end_with(home.cx, Err(BroadcastError::Refused(refused)));
    assert_eq!(body, "", "no caption");
    home.one.end(home.cx, false);
    let unsent = home.workspace.read_with(home.cx, |ws, _| {
        ws.broadcasts.unsent.as_ref().map(|u| u.text(2))
    });
    assert_eq!(
        unsent.as_deref(),
        Some("Not sent to kitchen (its settings refuse what was found in the file), garden")
    );
    home.cx.dispatch_action(actions::RetryFailed);
    home.cx.run_until_parked();
    assert_eq!(home.one.out(), ["garden"]);
    assert_eq!(confirmed(&home), Some(vec![4]));
}

/// A file goes to several rooms the way its dialog says. A random name is
/// another in each room, so the question shows none (D583), and a room for
/// which the system gave no random bytes is said so and tried again.
#[gpui::test]
fn a_file_goes_to_several_rooms_under_the_name_chosen(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.module(true);
    for (key, way, shown) in [
        ("alt-4", NameMode::Original, "IMG_1.jpg"),
        (
            "alt-2",
            NameMode::Random,
            "A random name, another in each room",
        ),
    ] {
        home.attach("");
        home.keys(key);
        home.keys("secondary-shift-enter");
        let said = home.workspace.read_with(home.cx, |ws, _| {
            let flow = ws.broadcasts.flow.as_ref().expect("the picker");
            flow.file().expect("its file").name.clone()
        });
        assert_eq!(said, shown);
        home.cx.simulate_input("garden");
        home.keys("tab secondary-enter");
        let chosen = {
            let sends = home.one.sends.lock().expect("the sends");
            let file = sends.first().and_then(|s| s.file.as_ref());
            file.expect("the file").name
        };
        assert_eq!(chosen, way);
        if way == NameMode::Original {
            home.one.end(home.cx, true);
            home.one.end(home.cx, true);
        }
    }
    let nameless = SendError::NotSent(NotSent::NoName);
    let refused = Err(BroadcastError::Refused(nameless));
    home.one.end_with(home.cx, refused);
    home.one.end(home.cx, true);
    let unsent = home.workspace.read_with(home.cx, |ws, _| {
        ws.broadcasts.unsent.as_ref().map(|u| u.text(2))
    });
    assert_eq!(
        unsent.as_deref(),
        Some("Not sent to kitchen (the system gave no random name)")
    );
    home.cx.dispatch_action(actions::RetryFailed);
    home.cx.run_until_parked();
    assert_eq!(home.one.out(), ["kitchen"]);
}
