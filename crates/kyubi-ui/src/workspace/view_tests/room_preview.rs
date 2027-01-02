// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of reading a room before joining it (`room_preview.rs`,
//! D730, D731), with a fake actor that keeps what it is asked: nothing is
//! asked before `preview::Open`, which each of the four places offers by
//! button and key; the panel opens on the answer and says how the preview
//! stands; older messages are asked for by the user alone; joining puts the
//! room's timeline in its place; and closing it ends it.

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::knocking::WayIn;
use kyubi_core::layout::OpenKind;
use kyubi_core::room_preview::{Act, Request, Says};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::focused::{FocusCommand, FocusEvent};
use kyubi_matrix::account::knocking::{KnockCommand, KnockOutcome, LookOutcome, Looked, Place};
use kyubi_matrix::account::links::{LinkCommand, LinkTarget};
use kyubi_matrix::account::membership::{ChangeMembership, MembershipAsk, MembershipChange};
use kyubi_matrix::account::room_preview::{
    Found, PreviewCommand, PreviewError, PreviewOf, PreviewOutcome, PreviewState, RoomAbout,
};
use kyubi_matrix::account::rows::{Keys, Membership, RoomEntry, RoomKey};
use kyubi_matrix::account::spaces::{self, JoinRule};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;
use tokio::sync::oneshot;

use super::super::create_join::actions as create;
use super::super::link_opener::LinkAsk;
use super::super::messages_at::MessagesAt;
use super::super::one_place_tests::only_when_asked;
use super::super::room_preview::actions as preview;
use super::super::{PanelKind, Workspace};
use super::{click, links, message_row, spaces as browser, workspace_in};
use crate::snapshot::{ModelSnap, RoomPreviewSnap};

/// What a fake account was asked that these tests are about.
enum Asked {
    Open(u64, PreviewOf, oneshot::Sender<PreviewOutcome<Found>>),
    Join(u64, oneshot::Sender<PreviewOutcome<RoomKey>>),
    Change(ChangeMembership),
    /// A look at a room, with whether a join was refused.
    Look(Place, bool, oneshot::Sender<LookOutcome>),
    /// A request to join, with the room it is about and its reason.
    Knock(
        Place,
        Option<RoomKey>,
        String,
        oneshot::Sender<KnockOutcome>,
    ),
    /// Anything else, written out.
    Said(String),
}

type Inbox = Arc<Mutex<Vec<Asked>>>;

struct Keeping {
    acct: AcctId,
    inbox: Inbox,
}

impl AccountHandle for Keeping {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let asked = match command {
            Command::RoomPreview(command) => match command {
                PreviewCommand::Open { preview, of, done } => Asked::Open(preview, of, done),
                PreviewCommand::Join { preview, done } => Asked::Join(preview, done),
                PreviewCommand::Show { preview } => Asked::Said(format!("show {preview}")),
                PreviewCommand::Ask { preview, act } => {
                    Asked::Said(format!("ask {preview} {act:?}"))
                }
                PreviewCommand::Close { preview } => Asked::Said(format!("close {preview}")),
            },
            Command::Focus(FocusCommand::Open { .. }) => Asked::Said("focus open".to_owned()),
            Command::Focus(FocusCommand::Paginate { .. }) => Asked::Said("focus page".to_owned()),
            Command::OpenTimeline { room, .. } => Asked::Said(format!("timeline {}", room.0)),
            Command::ChangeMembership(change) => Asked::Change(change),
            Command::Knock(KnockCommand::Look {
                place,
                join_refused,
                done,
            }) => Asked::Look(place, join_refused, done),
            Command::Knock(KnockCommand::Ask {
                place,
                named,
                reason,
                done,
                ..
            }) => Asked::Knock(place, named, reason, done),
            Command::Links(LinkCommand::Open { done, .. }) => {
                let _answered = done.send(Ok(LinkTarget::AskJoin));
                return Ok(());
            }
            _ => return Ok(()),
        };
        if let Ok(mut inbox) = self.inbox.lock() {
            inbox.push(asked);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

const HOME: RoomKey = RoomKey(1);
const INVITED: RoomKey = RoomKey(2);
/// A room no list of the account has.
const FAR: RoomKey = RoomKey(7);
const HREF: &str = "https://matrix.to/#/%23harbour%3Aexample.org";

pub(super) fn entry(room: RoomKey, membership: Membership) -> RoomEntry {
    RoomEntry {
        messages: 0,
        notifications: 0,
        room,
        name: format!("room {}", room.0),
        direct: false,
        highlights: 0,
        everyone: 0,
        silent: 0,
        membership,
        space: false,
        encrypted: false,
        topic: None,
        face: Face::default(),
        address: "#room:example.org".to_owned(),
        direct_with: Vec::new(),
        latest: None,
    }
}

/// Replaces the account's rooms.
pub(super) fn list(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    rooms: Vec<RoomEntry>,
) {
    let values: eyeball_im::Vector<_> = rooms.into_iter().collect();
    workspace.update(cx, |ws, cx| {
        for event in [
            AccountEvent::Rooms(vec![VectorDiff::Reset {
                values: values.clone(),
            }]),
            AccountEvent::TabRooms {
                tab: Tab::Outside,
                diffs: vec![VectorDiff::Reset { values }],
            },
        ] {
            ws.account_event(0, event, cx);
        }
    });
    cx.run_until_parked();
}

/// A window of one account, in room 1 and invited to room 2, with room 1's
/// timeline open.
fn window(cx: &mut TestAppContext) -> (Entity<Workspace>, Inbox, &mut VisualTestContext) {
    let inbox = Inbox::default();
    let acct = AcctId::new_random();
    links::settings(cx, "previews", acct, NetworkPolicy::Direct, false);
    let handle: Arc<dyn AccountHandle> = Arc::new(Keeping {
        acct,
        inbox: Arc::clone(&inbox),
    });
    let (workspace, cx) = workspace_in(cx, vec![handle], KeymapPreset::Kyubi);
    list(
        &workspace,
        cx,
        vec![
            entry(HOME, Membership::Joined),
            entry(INVITED, Membership::Invited),
        ],
    );
    open_room(&workspace, cx, HOME);
    take(&inbox);
    (workspace, inbox, cx)
}

fn open_room(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, room: RoomKey) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, room, OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
}

fn take(inbox: &Inbox) -> Vec<Asked> {
    inbox
        .lock()
        .map_or_else(|_| Vec::new(), |mut all| std::mem::take(&mut *all))
}

/// What was asked since the last call that has no answer.
fn said(inbox: &Inbox) -> Vec<String> {
    take(inbox)
        .into_iter()
        .map(|asked| match asked {
            Asked::Said(text) => text,
            Asked::Open(..) => "open".to_owned(),
            Asked::Join(..) => "join".to_owned(),
            Asked::Change(_) => "change".to_owned(),
            Asked::Look(..) => "look".to_owned(),
            Asked::Knock(..) => "knock".to_owned(),
        })
        .collect()
}

type Opening = (u64, PreviewOf, oneshot::Sender<PreviewOutcome<Found>>);

/// The one preview asked for since the last call, and nothing beside it.
fn opening(inbox: &Inbox) -> Opening {
    let mut asked = take(inbox);
    assert_eq!(asked.len(), 1, "one thing asked");
    match asked.pop() {
        Some(Asked::Open(number, of, done)) => (number, of, done),
        _ => panic!("a preview is asked for"),
    }
}

fn about(join_rule: JoinRule) -> RoomAbout {
    RoomAbout {
        name: Some("Harbour".to_owned()),
        topic: Some("Boats".to_owned()),
        members: 3,
        join_rule,
        space: false,
        encrypted: false,
        face: Face::default(),
    }
}

fn state(preview: u64, says: Says) -> PreviewState {
    PreviewState {
        preview,
        about: Some(about(JoinRule::Public)),
        says,
        asking: None,
        older: false,
        failed: None,
    }
}

fn tell(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, state: PreviewState) {
    workspace.update(cx, |ws, cx| {
        ws.account_event(0, AccountEvent::RoomPreview(state), cx);
    });
    cx.run_until_parked();
}

/// Answers `asked` with room `room`, not joined, and shows two messages.
fn found(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    asked: Opening,
    room: RoomKey,
) -> u64 {
    let (number, _, done) = asked;
    done.send(Ok(Found {
        room,
        joined: false,
    }))
    .expect("somebody waits");
    cx.run_until_parked();
    tell(workspace, cx, state(number, Says::Shown));
    workspace.update(cx, |ws, cx| {
        ws.account_event(
            0,
            AccountEvent::Focused(FocusEvent::Rows {
                focus: number,
                rows: vec![message_row(10, false), message_row(11, false)],
                target: None,
            }),
            cx,
        );
    });
    cx.run_until_parked();
    number
}

/// The focused preview, with its room's name and how many rows it has.
fn focused(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<(RoomPreviewSnap, String, usize)> {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Event {
                preview: Some(preview),
                room_name,
                rows,
                opened_from: "preview",
                ..
            }) => Some((preview, room_name, rows.len())),
            _ => None,
        }
    })
}

fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    workspace.update(cx, |ws, _| ws.status.as_ref().map(ToString::to_string))
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn kinds(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<PanelKind> {
    workspace.update(cx, |ws, _| {
        let panels = ws.layout.panels();
        panels.into_iter().map(|p| ws.panel_kind(p)).collect()
    })
}

/// An invitation's page asks nothing by itself. `p` asks; the panel opens
/// on the answer with the room's name and the account named, and `a`
/// accepts, after which the timeline has the preview's place.
#[gpui::test]
fn an_invited_room_is_read_and_then_accepted(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    open_room(&workspace, cx, INVITED);
    assert_eq!(said(&inbox), Vec::<String>::new());

    press(cx, "p");
    let asked = opening(&inbox);
    assert_eq!(asked.1, PreviewOf::Room(INVITED));
    assert!(focused(&workspace, cx).is_none(), "nothing opens yet");
    // A second press does not ask twice.
    press(cx, "p");
    assert_eq!(said(&inbox), Vec::<String>::new());

    let number = found(&workspace, cx, asked, INVITED);
    assert_eq!(said(&inbox), [format!("show {number}")]);
    let (snap, name, rows) = focused(&workspace, cx).expect("the preview");
    assert_eq!((name.as_str(), rows), ("Harbour", 2));
    assert_eq!((snap.says, snap.way_in), ("shown", Some("accept")));

    press(cx, "a");
    let mut asked = take(&inbox);
    let Some(Asked::Change(change)) = asked.pop() else {
        panic!("the invitation is answered");
    };
    assert_eq!((change.room, change.ask), (INVITED, MembershipAsk::Accept));
    list(
        &workspace,
        cx,
        vec![
            entry(HOME, Membership::Joined),
            entry(INVITED, Membership::Joined),
        ],
    );
    let _answered = change
        .done
        .send(Ok(MembershipChange::Joined { space: false }));
    cx.run_until_parked();
    assert!(focused(&workspace, cx).is_none());
    workspace.update(cx, |ws, _| {
        let at = ws.panel_kind(ws.layout.focused_panel());
        assert!(matches!(at, PanelKind::Timeline(0, INVITED)));
    });
    assert!(said(&inbox).contains(&format!("close {number}")));
}

/// The question before a link's room is joined has a button for it, which
/// leaves the question where the preview does not come. *Join* in the
/// preview sends one join, and the room takes its place.
#[gpui::test]
fn a_links_room_is_read_and_then_joined(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    let ask = LinkAsk::Join {
        href: HREF.to_owned(),
    };
    let panel = workspace.update(cx, |ws, cx| {
        let panel = ws.layout.focused_panel().raw();
        ws.ask_link(panel, ask, cx);
        panel
    });
    cx.run_until_parked();
    click(cx, ".link.preview");
    let (_, of, done) = opening(&inbox);
    assert_eq!(of, PreviewOf::Link(HREF.to_owned()));
    done.send(Err(PreviewError::NoSuchRoom))
        .expect("waited for");
    cx.run_until_parked();
    assert!(workspace.update(cx, |ws, _| ws.link_asking(panel)));
    let why = status(&workspace, cx).expect("the status line says why");
    assert!(why.contains("knows no such room"), "{why}");
    assert!(!why.contains("harbour"), "no address in the status line");

    press(cx, "p");
    let number = found(&workspace, cx, opening(&inbox), FAR);
    assert!(!workspace.update(cx, |ws, _| ws.link_asking(panel)));
    assert_eq!(said(&inbox), [format!("show {number}")]);

    click(cx, ".preview.join");
    cx.dispatch_action(preview::Join);
    cx.run_until_parked();
    let mut asked = take(&inbox);
    assert_eq!(asked.len(), 1, "one join");
    let Some(Asked::Join(at, done)) = asked.pop() else {
        panic!("a join");
    };
    assert_eq!(at, number);
    done.send(Err(PreviewError::JoinFailed))
        .expect("waited for");
    cx.run_until_parked();
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Not joined: the room could not be joined")
    );

    press(cx, "a");
    let Some(Asked::Join(_, done)) = take(&inbox).pop() else {
        panic!("a second join");
    };
    done.send(Ok(FAR)).expect("waited for");
    cx.run_until_parked();
    assert!(said(&inbox).contains(&"timeline 7".to_owned()));
    let kinds = kinds(&workspace, cx);
    assert!(kinds.iter().all(|k| !matches!(k, PanelKind::Event(..))));
    assert!(
        kinds
            .iter()
            .any(|k| matches!(k, PanelKind::Timeline(0, FAR)))
    );
}

/// Opens the preview of [`HREF`]'s room from a link's question, where
/// `rule` says who may join; gives its number.
fn previewing(
    workspace: &Entity<Workspace>,
    inbox: &Inbox,
    rule: JoinRule,
    cx: &mut VisualTestContext,
) -> u64 {
    workspace.update(cx, |ws, cx| {
        let panel = ws.layout.focused_panel().raw();
        let ask = LinkAsk::Join {
            href: HREF.to_owned(),
        };
        ws.ask_link(panel, ask, cx);
    });
    press(cx, "p");
    let number = found(workspace, cx, opening(inbox), FAR);
    let mut state = state(number, Says::Shown);
    state.about = Some(about(rule));
    tell(workspace, cx, state);
    take(inbox);
    number
}

/// D921: a bot's button sends a command, so in a preview it is off: the
/// account has not joined the room. In the room's own panel it is not.
#[gpui::test]
fn a_bots_buttons_are_off_in_a_preview(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    let joined = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, _| {
            ws.may_press(MessagesAt {
                panel: ws.layout.focused_panel(),
                account: 0,
                room: FAR,
                thread: None,
            })
            .joined
        })
    };
    previewing(&workspace, &inbox, JoinRule::Public, cx);
    assert!(!joined(&workspace, cx));
    press(cx, "a");
    let Some(Asked::Join(_, done)) = take(&inbox).pop() else {
        panic!("a join");
    };
    done.send(Ok(FAR)).expect("waited for");
    cx.run_until_parked();
    assert!(joined(&workspace, cx));
}

/// The one look that waits says that the account can ask; gives what was
/// looked at.
fn looked(inbox: &Inbox, cx: &mut VisualTestContext) -> (Place, bool) {
    let mut asked = take(inbox);
    assert_eq!(asked.len(), 1, "one look and nothing else");
    let Some(Asked::Look(place, refused, done)) = asked.pop() else {
        panic!("a look");
    };
    done.send(Ok(Looked {
        room: Some(FAR),
        name: None,
        way: WayIn::Ask,
    }))
    .expect("the window waits");
    cx.run_until_parked();
    (place, refused)
}

/// Whether the focused panel asks before a request to join.
fn questioned(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel().raw();
        ws.knock_snap(cx).is_some_and(|asks| asks.panel == panel)
    })
}

/// A room that takes requests is asked from its preview, by the button as by
/// `a`: the question is drawn there and its own keys answer it, one request
/// goes out for the room that was read, and then the room's page opens. The
/// preview then leads to the request that waits.
#[gpui::test]
fn a_previewed_room_is_asked_to_join(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    let number = previewing(&workspace, &inbox, JoinRule::Knock, cx);
    press(cx, "a");
    assert_eq!(looked(&inbox, cx), (Place::Preview(number), false));
    assert!(questioned(&workspace, cx));
    // The preview's own action does nothing while the question waits.
    cx.dispatch_action(preview::Join);
    cx.run_until_parked();
    assert!(take(&inbox).is_empty());
    press(cx, "n");
    assert!(!questioned(&workspace, cx));
    assert!(take(&inbox).is_empty(), "nothing goes out");

    click(cx, ".preview.join");
    assert_eq!(looked(&inbox, cx), (Place::Preview(number), false));
    click(cx, ".knock.confirm");
    let mut asked = take(&inbox);
    assert_eq!(asked.len(), 1, "one request");
    let Some(Asked::Knock(place, named, reason, done)) = asked.pop() else {
        panic!("a request to join");
    };
    assert_eq!((place, named), (Place::Preview(number), Some(FAR)));
    assert_eq!(reason, "");
    list(
        &workspace,
        cx,
        vec![
            entry(HOME, Membership::Joined),
            entry(FAR, Membership::Knocked),
        ],
    );
    let (snap, ..) = focused(&workspace, cx).expect("the preview");
    assert_eq!(snap.way_in, Some("waiting"));
    done.send(Ok(FAR)).expect("the window waits");
    cx.run_until_parked();
    let shown = workspace.update(cx, |ws, _| ws.panel_kind(ws.layout.focused_panel()));
    assert!(matches!(shown, PanelKind::Timeline(0, FAR)));
}

/// A join the homeserver forbids leads to the question where the user still
/// is, and to nothing but a word where they went on.
#[gpui::test]
fn a_forbidden_join_of_a_preview_leads_to_the_question(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    let number = previewing(&workspace, &inbox, JoinRule::KnockRestricted, cx);
    let refuse = |cx: &mut VisualTestContext, meanwhile: &dyn Fn(&mut VisualTestContext)| {
        press(cx, "a");
        let Some(Asked::Join(_, done)) = take(&inbox).pop() else {
            panic!("a join");
        };
        meanwhile(cx);
        take(&inbox);
        done.send(Err(PreviewError::JoinForbidden))
            .expect("the window waits");
        cx.run_until_parked();
    };
    refuse(cx, &|_| ());
    assert_eq!(looked(&inbox, cx), (Place::Preview(number), true));
    assert!(questioned(&workspace, cx));
    press(cx, "n");

    refuse(cx, &|cx| open_room(&workspace, cx, HOME));
    assert!(!said(&inbox).iter().any(|what| what == "look"));
    assert!(status(&workspace, cx).is_some_and(|why| why.contains("went on")));
}

/// The dialog that joins a room offers it for an address of a room alone,
/// says in itself why none came, and closes when one opens. One that was
/// closed meanwhile gets nothing.
#[gpui::test]
fn the_join_dialogs_address_is_previewed(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    let write = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str| {
        workspace.update_in(cx, |ws, window, cx| {
            let field = ws.create_field().expect("the dialog is open");
            field.update(cx, |state, cx| state.set_value(text, window, cx));
        });
        cx.run_until_parked();
    };
    cx.dispatch_action(create::OpenCreateJoin);
    press(cx, "tab tab");
    for other in ["", "example.org", "@ada:example.org"] {
        write(&workspace, cx, other);
        press(cx, "alt-p");
        assert_eq!(said(&inbox), Vec::<String>::new(), "{other}");
    }
    write(&workspace, cx, "#harbour:example.org");
    press(cx, "alt-p");
    let (_, of, done) = opening(&inbox);
    assert!(matches!(of, PreviewOf::Link(_)));
    done.send(Err(PreviewError::Failed)).expect("waited for");
    cx.run_until_parked();
    assert!(workspace.update(cx, |ws, _| ws.creating()));

    click(cx, ".create_join.preview");
    let asked = opening(&inbox);
    press(cx, "escape");
    let number = asked.0;
    asked
        .2
        .send(Ok(Found {
            room: FAR,
            joined: false,
        }))
        .expect("waited for");
    cx.run_until_parked();
    assert_eq!(said(&inbox), [format!("close {number}")]);
    assert!(focused(&workspace, cx).is_none());

    cx.dispatch_action(create::OpenCreateJoin);
    press(cx, "tab tab");
    write(&workspace, cx, "#harbour:example.org");
    press(cx, "alt-p");
    found(&workspace, cx, opening(&inbox), FAR);
    assert!(!workspace.update(cx, |ws, _| ws.creating()));
    assert!(focused(&workspace, cx).is_some());
}

/// A room of a space is asked about through the list that holds it.
#[gpui::test]
fn a_room_of_a_space_is_previewed(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    let keys = Keys::default();
    let [team, far] = ["!team:example.org", "!far:example.org"]
        .map(|id| keys.room(id.try_into().expect("a room ID")));
    let rows = [browser::child(
        &keys,
        far,
        "far",
        false,
        spaces::Membership::None,
    )];
    let handle = spaces::SpaceRef::of(&keys, team).expect("interned");
    browser::open_browser(&workspace, cx, (team, handle), rows.into_iter().collect());
    take(&inbox);
    press(cx, "shift-p");
    let asked = opening(&inbox);
    assert_eq!(
        asked.1,
        PreviewOf::Child {
            browser: browser::BROWSER,
            room: far
        }
    );
    found(&workspace, cx, asked, far);
    assert!(focused(&workspace, cx).is_some());
}

/// Older messages are asked for by the user alone, however the selection
/// and the list move, and only while there are any.
#[gpui::test]
fn older_messages_wait_for_the_user(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    open_room(&workspace, cx, INVITED);
    press(cx, "p");
    let number = found(&workspace, cx, opening(&inbox), INVITED);
    press(cx, "g g");
    press(cx, "k");
    press(cx, "b");
    assert_eq!(said(&inbox), [format!("show {number}")]);
    let mut more = state(number, Says::Shown);
    more.older = true;
    tell(&workspace, cx, more.clone());
    press(cx, "g g");
    press(cx, "k");
    assert_eq!(said(&inbox), Vec::<String>::new());
    press(cx, "b");
    assert_eq!(said(&inbox), [format!("ask {number} {:?}", Act::Older)]);
    more.asking = Some(Request::Older);
    tell(&workspace, cx, more.clone());
    press(cx, "b");
    press(cx, "r");
    assert_eq!(said(&inbox), Vec::<String>::new());
    more.asking = None;
    more.failed = Some(Request::Older);
    tell(&workspace, cx, more);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Older messages could not be loaded")
    );
    press(cx, "r");
    assert_eq!(said(&inbox), [format!("ask {number} {:?}", Act::Reload)]);
}

/// Each reason for an empty preview has words of its own, and the way in
/// goes by who may join.
#[gpui::test]
fn an_empty_preview_says_why(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    let href = PreviewOf::Link(HREF.to_owned());
    workspace.update(cx, |ws, cx| {
        let panel = ws.layout.focused_panel().raw();
        let ask = LinkAsk::Join {
            href: HREF.to_owned(),
        };
        ws.ask_link(panel, ask, cx);
    });
    press(cx, "p");
    let asked = opening(&inbox);
    assert_eq!(asked.1, href);
    let number = found(&workspace, cx, asked, FAR);
    let mut words = std::collections::BTreeSet::new();
    for says in [
        Says::MembersOnly,
        Says::NotGiven,
        Says::MessagesFailed,
        Says::SummaryFailed,
        Says::Empty,
        Says::NoneYet,
    ] {
        tell(&workspace, cx, state(number, says));
        let (snap, ..) = focused(&workspace, cx).expect("the preview");
        assert_eq!(snap.way_in, Some("join"), "{says:?}");
        words.insert(snap.says);
    }
    assert_eq!(words.len(), 6);
    for (rule, way) in [
        (JoinRule::Restricted, Some("join")),
        (JoinRule::KnockRestricted, Some("join")),
        (JoinRule::Invite, None),
        (JoinRule::Private, None),
        (JoinRule::Knock, Some("ask")),
    ] {
        let mut state = state(number, Says::MembersOnly);
        state.about = Some(about(rule));
        tell(&workspace, cx, state);
        let (snap, ..) = focused(&workspace, cx).expect("the preview");
        assert_eq!(snap.way_in, way);
    }
    let mut state = state(number, Says::MembersOnly);
    state.about = Some(about(JoinRule::Private));
    tell(&workspace, cx, state);
    take(&inbox);
    cx.dispatch_action(preview::Join);
    cx.run_until_parked();
    assert_eq!(said(&inbox), Vec::<String>::new());
}

/// Closing the panel ends the preview. Opened again it asks anew, for the
/// same room, and says so where that fails.
#[gpui::test]
fn a_closed_preview_ends_and_comes_back_by_asking(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    open_room(&workspace, cx, INVITED);
    press(cx, "p");
    let number = found(&workspace, cx, opening(&inbox), INVITED);
    take(&inbox);
    workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel();
        ws.edit(window, cx, |l| l.close(panel));
    });
    cx.run_until_parked();
    assert_eq!(said(&inbox), [format!("close {number}")]);

    cx.dispatch_action(crate::actions::ReopenClosed);
    cx.run_until_parked();
    let (again, of, done) = opening(&inbox);
    assert!(again == number && of == PreviewOf::Again);
    let (snap, _, rows) = focused(&workspace, cx).expect("the preview");
    assert_eq!((snap.says, rows), ("loading", 0), "nothing of it stayed");
    done.send(Err(PreviewError::Failed)).expect("waited for");
    cx.run_until_parked();
    let (snap, ..) = focused(&workspace, cx).expect("the preview");
    assert_eq!(snap.says, "summary_failed");
    press(cx, "r");
    let (again, of, _) = opening(&inbox);
    assert!(again == number && of == PreviewOf::Again);
}

/// The account's membership decides: a room joined elsewhere meanwhile is
/// gone to, not joined again.
#[gpui::test]
fn a_room_joined_meanwhile_is_gone_to(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    open_room(&workspace, cx, INVITED);
    press(cx, "p");
    found(&workspace, cx, opening(&inbox), INVITED);
    list(&workspace, cx, vec![entry(INVITED, Membership::Joined)]);
    let (snap, ..) = focused(&workspace, cx).expect("the preview");
    assert_eq!(snap.way_in, Some("go"));
    take(&inbox);
    press(cx, "a");
    assert!(said(&inbox).iter().all(|s| s != "join" && s != "change"));
    workspace.update(cx, |ws, _| {
        let at = ws.panel_kind(ws.layout.focused_panel());
        assert!(matches!(at, PanelKind::Timeline(0, INVITED)));
    });
}

/// Where only asking makes a tab (D960), reading a room ahead and going to
/// it makes none: each takes the place of the one before.
#[gpui::test]
fn a_previewed_room_makes_no_tab(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    only_when_asked(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.tabs_changed(cx);
        ws.show_room(0, INVITED, window, cx);
    });
    let tabs = kinds(&workspace, cx).len();
    press(cx, "p");
    found(&workspace, cx, opening(&inbox), INVITED);
    assert_eq!(kinds(&workspace, cx).len(), tabs);
    list(&workspace, cx, vec![entry(INVITED, Membership::Joined)]);
    press(cx, "a");
    let open = kinds(&workspace, cx);
    assert_eq!(open.len(), tabs);
    assert!(
        open.iter()
            .any(|k| matches!(k, PanelKind::Timeline(0, INVITED)))
    );
    assert!(!open.iter().any(|k| matches!(k, PanelKind::Event(..))));
    assert_eq!(status(&workspace, cx), None, "nothing was refused");
}

/// The account's connection was replaced: what was read stays, nothing is
/// asked for it, and only loading again brings the way in back.
#[gpui::test]
fn a_preview_waits_for_the_user_after_a_new_connection(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    open_room(&workspace, cx, INVITED);
    press(cx, "p");
    let number = found(&workspace, cx, opening(&inbox), INVITED);
    // The invitation was taken back, so the way in is the room's own.
    list(&workspace, cx, vec![entry(HOME, Membership::Joined)]);
    let mut shown = state(number, Says::Shown);
    shown.older = true;
    tell(&workspace, cx, shown.clone());
    take(&inbox);

    workspace.update(cx, |ws, cx| {
        ws.focused_again(0);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(said(&inbox), Vec::<String>::new());
    let (preview, _, rows) = focused(&workspace, cx).unwrap();
    assert_eq!(
        (preview.says, preview.older, preview.way_in),
        ("shown", false, None)
    );
    assert_eq!(rows, 2);

    press(cx, "a");
    press(cx, "b");
    assert_eq!(said(&inbox), Vec::<String>::new());

    press(cx, "r");
    let (again, of, done) = opening(&inbox);
    assert_eq!((again, of), (number, PreviewOf::Again));
    done.send(Ok(Found {
        room: INVITED,
        joined: false,
    }))
    .expect("somebody waits");
    cx.run_until_parked();
    assert_eq!(said(&inbox), [format!("show {number}")]);
    tell(&workspace, cx, shown);
    assert_eq!(focused(&workspace, cx).unwrap().0.way_in, Some("join"));
}

/// An answer that comes after the user went on opens nothing and moves
/// nothing, wherever they went: to another room, away from the question that
/// offered it, or into the palette (D11). The next key could be the one that
/// joins.
#[gpui::test]
fn a_late_answer_opens_no_preview(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    let nothing_opens = |cx: &mut VisualTestContext, (number, _, done): Opening| {
        let before = workspace.update(cx, |ws, _| ws.layout.focused_panel());
        take(&inbox);
        done.send(Ok(Found {
            room: FAR,
            joined: false,
        }))
        .expect("somebody waits");
        cx.run_until_parked();
        assert_eq!(said(&inbox), [format!("close {number}")]);
        assert!(focused(&workspace, cx).is_none());
        let after = workspace.update(cx, |ws, _| ws.layout.focused_panel());
        assert_eq!(before, after);
    };

    open_room(&workspace, cx, INVITED);
    press(cx, "p");
    let asked = opening(&inbox);
    open_room(&workspace, cx, HOME);
    nothing_opens(cx, asked);

    let question = |cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, cx| {
            let panel = ws.layout.focused_panel().raw();
            let ask = LinkAsk::Join {
                href: HREF.to_owned(),
            };
            ws.ask_link(panel, ask, cx);
        });
        press(cx, "p");
        opening(&inbox)
    };
    let asked = question(cx);
    press(cx, "escape");
    nothing_opens(cx, asked);

    let asked = question(cx);
    cx.dispatch_action(crate::actions::palette::Open);
    cx.run_until_parked();
    nothing_opens(cx, asked);
}

/// Asking again that comes to nothing leaves what was read, with the way in
/// off until the account's new connection knows the room, and what an
/// earlier ask came to is not taken for the last one's.
#[gpui::test]
fn a_failed_second_load_keeps_what_was_read(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    open_room(&workspace, cx, INVITED);
    press(cx, "p");
    let number = found(&workspace, cx, opening(&inbox), INVITED);
    let cut = |cx: &mut VisualTestContext| {
        workspace.update(cx, |ws, cx| {
            ws.focused_again(0);
            cx.notify();
        });
        cx.run_until_parked();
    };
    cut(cx);
    take(&inbox);

    press(cx, "r");
    let (.., done) = opening(&inbox);
    let (snap, _, rows) = focused(&workspace, cx).unwrap();
    assert_eq!(
        (snap.says, snap.asking, rows),
        ("shown", Some("summary"), 2)
    );
    press(cx, "r");
    assert_eq!(said(&inbox), Vec::<String>::new(), "one at a time");
    done.send(Err(PreviewError::Failed)).expect("waited for");
    cx.run_until_parked();
    let (snap, name, rows) = focused(&workspace, cx).unwrap();
    assert_eq!((snap.says, snap.asking, rows), ("shown", None, 2));
    assert_eq!(name, "Harbour");
    let why = status(&workspace, cx).expect("the status line says so");
    assert!(why.starts_with("Not loaded again"), "{why}");

    // Closed and opened again twice: the first ask ends when the actor
    // starts the second.
    let close_and_open = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, |ws, window, cx| {
            let panel = ws.layout.focused_panel();
            ws.edit(window, cx, |l| l.close(panel));
        });
        cx.dispatch_action(crate::actions::ReopenClosed);
        cx.run_until_parked();
        let asked = take(&inbox).into_iter().find_map(|asked| match asked {
            Asked::Open(_, PreviewOf::Again, done) => Some(done),
            _ => None,
        });
        asked.expect("asked for again")
    };
    let first = close_and_open(cx);
    let second = close_and_open(cx);
    second
        .send(Ok(Found {
            room: INVITED,
            joined: false,
        }))
        .expect("waited for");
    cx.run_until_parked();
    tell(&workspace, cx, state(number, Says::Shown));
    drop(first);
    cx.run_until_parked();
    assert_eq!(focused(&workspace, cx).unwrap().0.says, "shown");
}

/// A preview draws no question, so what asks one is refused there.
#[gpui::test]
fn a_preview_opens_no_question_it_does_not_draw(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    open_room(&workspace, cx, INVITED);
    press(cx, "p");
    found(&workspace, cx, opening(&inbox), INVITED);
    take(&inbox);
    cx.dispatch_action(super::super::membership::actions::DeclineWithReason);
    cx.dispatch_action(super::super::membership::actions::Leave);
    cx.run_until_parked();
    assert_eq!(said(&inbox), Vec::<String>::new());
    workspace.update(cx, |ws, _| {
        let panel = ws.layout.focused_panel().raw();
        assert!(ws.membership.question(panel).is_none());
    });
    assert!(status(&workspace, cx).is_some_and(|why| why.starts_with("Refused")));
}

/// A room the account joined and left again while its preview is open is
/// asked about anew, since the actor's part of that preview has ended.
#[gpui::test]
fn a_room_left_again_can_be_loaded_again(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    open_room(&workspace, cx, INVITED);
    press(cx, "p");
    let number = found(&workspace, cx, opening(&inbox), INVITED);
    tell(&workspace, cx, state(number, Says::Joined));
    list(&workspace, cx, vec![entry(HOME, Membership::Joined)]);
    take(&inbox);
    press(cx, "r");
    let (again, of, _) = opening(&inbox);
    assert_eq!((again, of), (number, PreviewOf::Again));
}

/// A space has no timeline: joined from its preview, none opens.
#[gpui::test]
fn a_joined_space_opens_no_timeline(cx: &mut TestAppContext) {
    let (workspace, inbox, cx) = window(cx);
    workspace.update(cx, |ws, cx| {
        let panel = ws.layout.focused_panel().raw();
        let ask = LinkAsk::Join {
            href: HREF.to_owned(),
        };
        ws.ask_link(panel, ask, cx);
    });
    press(cx, "p");
    let number = found(&workspace, cx, opening(&inbox), FAR);
    let mut space = state(number, Says::Empty);
    space.about = Some(RoomAbout {
        space: true,
        ..about(JoinRule::Public)
    });
    tell(&workspace, cx, space);
    take(&inbox);
    press(cx, "a");
    let Some(Asked::Join(_, done)) = take(&inbox).pop() else {
        panic!("a join");
    };
    done.send(Ok(FAR)).expect("waited for");
    cx.run_until_parked();
    assert!(!said(&inbox).contains(&"timeline 7".to_owned()));
    let kinds = kinds(&workspace, cx);
    assert!(
        kinds
            .iter()
            .all(|kind| !matches!(kind, PanelKind::Event(..) | PanelKind::Timeline(0, FAR)))
    );
}
