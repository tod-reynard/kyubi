// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the lines of a room's changes name
//! (`workspace/change_lines.rs`, D1406 to D1408): a name has its colour when
//! the setting says so, a press or the keys open what it is, with the account
//! of its panel, and nothing is asked about a room before that.

use std::sync::{Arc, Mutex, PoisonError};

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::event_lines::LinkDeed;
use kyubi_core::inbox::removal::How;
use kyubi_core::room_preview::Says;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::changes::{PinNamed, RoomNamed, What};
use kyubi_matrix::account::links::LinkCommand;
use kyubi_matrix::account::room_info::RoomInfoCommand;
use kyubi_matrix::account::room_preview::{
    Found, PreviewCommand, PreviewOf, PreviewOutcome, PreviewState, RoomAbout,
};
use kyubi_matrix::account::rows::{
    Membership, RoomEntry, RoomKey, RowContent, Shield, TimelineRow,
};
use kyubi_matrix::account::spaces::JoinRule;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::ChangeNames;
use serde_json::json;
use tokio::sync::oneshot;

use super::super::rich_rows::actions::OpenLink;
use super::super::room_info::actions as info;
use super::super::{PanelKind, Workspace};
use super::changes::{done, draw, keys};
use super::inbox::put_out::out;
use super::room_preview::{entry, list};
use super::row_notes::shielded;
use super::source::{shown_by, status};
use super::{click, message_row};
use crate::a11y::Pressables;
use crate::accounts::ShowRowNotes;
use crate::snapshot::ModelSnap;

const HERE: RoomKey = RoomKey(1);
const HOUSE: RoomKey = RoomKey(2);
const INVITED: RoomKey = RoomKey(3);
/// One the account knows nothing of.
const FAR: RoomKey = RoomKey(7);

type Opening = (u64, String, oneshot::Sender<PreviewOutcome<Found>>);

/// What the account was asked that says who or where it is about.
#[derive(Default)]
struct Asked {
    said: Vec<String>,
    previews: Vec<Opening>,
}

struct Keeping {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

impl AccountHandle for Keeping {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        match command {
            Command::Links(LinkCommand::Person { href, .. }) => {
                asked.said.push(format!("person {href}"));
            }
            Command::Links(LinkCommand::Open { href, .. }) => {
                asked.said.push(format!("open {href}"));
            }
            Command::RoomInfo(RoomInfoCommand::Open { room }) if room != HERE => {
                asked.said.push(format!("info {}", room.0));
            }
            Command::RoomPreview(PreviewCommand::Open {
                preview,
                of: PreviewOf::Link(href),
                done,
            }) => asked.previews.push((preview, href, done)),
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn named(room: RoomKey) -> RoomNamed {
    RoomNamed {
        room,
        id: format!("!r{}:example.org", room.0).into(),
        href: href(room).into(),
        seed: room.0 * 1000,
    }
}

fn href(room: RoomKey) -> String {
    format!(
        "https://matrix.to/#/!r{}:example.org?via=example.org",
        room.0
    )
}

/// Row `key`: P1 puts the room in the space `space`.
fn put(key: u64, space: RoomKey) -> TimelineRow {
    let what = What::Link {
        room: Some(named(space)),
        deed: LinkDeed::Added,
    };
    let json = json!({"content": {"via": ["example.org"]}});
    done(key, 1, "m.space.parent", what, &json)
}

fn rooms() -> Vec<RoomEntry> {
    let space = |room, membership, name: &str| RoomEntry {
        space: true,
        name: name.to_owned(),
        ..entry(room, membership)
    };
    vec![
        entry(HERE, Membership::Joined),
        space(HOUSE, Membership::Joined, "House"),
        space(INVITED, Membership::Invited, "Guests"),
    ]
}

/// Room 1 with `rows`, each with a message after it, so that none folds.
fn window(
    cx: &mut TestAppContext,
    rows: Vec<TimelineRow>,
) -> (Entity<Workspace>, &mut VisualTestContext, Arc<Mutex<Asked>>) {
    let asked = Arc::<Mutex<Asked>>::default();
    let handle = Arc::new(Keeping {
        acct: AcctId::new_random(),
        asked: Arc::clone(&asked),
    });
    let rows = rows
        .into_iter()
        .zip(100..)
        .flat_map(|(row, key)| [row, message_row(key, false)])
        .collect();
    let (workspace, cx, _) = shown_by(cx, handle, rows);
    list(&workspace, cx, rooms());
    draw(cx);
    (workspace, cx, asked)
}

fn said(asked: &Arc<Mutex<Asked>>) -> Vec<String> {
    std::mem::take(&mut asked.lock().expect("nobody panicked").said)
}

/// What the focused panel says of row `key`.
fn text(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, key: u64) -> String {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws
            .layout
            .panels()
            .into_iter()
            .find(|panel| matches!(ws.panel_kind(*panel), PanelKind::Timeline(..)));
        match ws.panel_model(panel.expect("a timeline"), cx) {
            Some(ModelSnap::Timeline { rows, .. }) => rows
                .into_iter()
                .find(|row| row.key == key)
                .and_then(|row| row.text)
                .expect("a line"),
            _ => panic!("a timeline"),
        }
    })
}

fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelKind {
    workspace.update(cx, |ws, _| ws.panel_kind(ws.layout.focused_panel()))
}

/// A space that the account is in goes by its name, and a press on it opens
/// its information, where a button and a key lead on to it.
#[gpui::test]
fn a_joined_space_opens_its_information(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = window(cx, vec![put(6, HOUSE)]);
    assert_eq!(
        text(&workspace, cx, 6),
        "P1 put the room in the space House"
    );
    click(cx, ".row.6.link.1");
    draw(cx);
    assert_eq!(focused(&workspace, cx), PanelKind::RoomInfo(0, HOUSE));
    assert_eq!(said(&asked), ["info 2"]);
    cx.dispatch_action(info::GoTo);
    assert_eq!(status(&workspace, cx), None);
}

/// An invitation has its page, where it is answered.
#[gpui::test]
fn an_invitation_opens_its_page(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = window(cx, vec![put(6, INVITED)]);
    assert_eq!(
        text(&workspace, cx, 6),
        "P1 put the room in the space Guests"
    );
    click(cx, ".row.6.link.1");
    assert_eq!(focused(&workspace, cx), PanelKind::Timeline(0, INVITED));
    assert_eq!(said(&asked), [""; 0]);
}

/// A space that the account knows nothing of is said to be unknown, and no
/// server is asked before a press. That opens a preview, which has the way
/// in, and the line says what the preview told.
#[gpui::test]
fn an_unknown_space_opens_a_preview(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = window(cx, vec![put(6, FAR)]);
    assert_eq!(
        text(&workspace, cx, 6),
        "P1 put the room in an unknown space"
    );
    assert!(asked.lock().expect("ok").previews.is_empty());
    click(cx, ".row.6.link.1");
    let (number, of, done) = {
        let mut asked = asked.lock().expect("ok");
        asked.previews.pop().expect("a preview is asked for")
    };
    assert_eq!(of, href(FAR));
    let found = Found {
        room: FAR,
        joined: false,
    };
    done.send(Ok(found)).expect("somebody waits");
    cx.run_until_parked();
    let about = RoomAbout {
        name: Some("Harbour".to_owned()),
        topic: None,
        members: 3,
        join_rule: JoinRule::Public,
        space: true,
        encrypted: false,
        face: kyubi_matrix::account::avatars::Face::default(),
    };
    workspace.update(cx, |ws, cx| {
        let state = PreviewState {
            preview: number,
            about: Some(about),
            says: Says::MembersOnly,
            asking: None,
            older: false,
            failed: None,
        };
        ws.account_event(0, AccountEvent::RoomPreview(state), cx);
    });
    draw(cx);
    assert_eq!(focused(&workspace, cx), PanelKind::Event(0, FAR, number));
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree = tree.expect("a tree");
    assert!(tree.contains("Space \u{b7} 3 members"), "{tree}");
    assert!(!tree.contains("Only members can read"), "{tree}");
    cx.update(|window, cx| {
        let drawn = Pressables::drawn(window, cx);
        assert!(drawn.iter().any(|d| d.id.ends_with(".preview.join")));
    });
    assert_eq!(
        text(&workspace, cx, 6),
        "P1 put the room in the space Harbour"
    );
}

/// A preview that comes late takes the keys from nobody who went on: its
/// next key could be the one that joins.
#[gpui::test]
fn a_late_preview_leaves_who_went_on_alone(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = window(cx, vec![put(6, FAR)]);
    for went_on in ["a", "shift-g k k"] {
        keys(cx, "escape");
        click(cx, ".row.6.link.1");
        let (_, _, done) = {
            let mut asked = asked.lock().expect("ok");
            asked.previews.pop().expect("a preview is asked for")
        };
        keys(cx, went_on);
        let found = Found {
            room: FAR,
            joined: false,
        };
        done.send(Ok(found)).expect("somebody waits");
        cx.run_until_parked();
        assert_eq!(
            focused(&workspace, cx),
            PanelKind::Timeline(0, HERE),
            "after {went_on}"
        );
    }
}

/// A space that the account was put out of goes by its name, as a space, and
/// one of a ban that names none is unknown, not called by the words that stand
/// for a name.
#[gpui::test]
fn what_one_was_put_out_of_is_named_as_it_was(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx, vec![put(6, FAR), put(7, RoomKey(8))]);
    let mut space = out(FAR.0, How::Banned, None, None);
    space.room.space = true;
    space.room.name = "Harbour".to_owned();
    let mut nameless = out(8, How::Banned, None, None);
    (nameless.named, nameless.quiet) = (false, true);
    workspace.update(cx, |ws, _| {
        let model = ws.accounts.first_mut().expect("an account");
        model.out = vec![space, nameless];
    });
    assert_eq!(
        text(&workspace, cx, 6),
        "P1 put the room in the space Harbour"
    );
    assert_eq!(
        text(&workspace, cx, 7),
        "P1 put the room in an unknown space"
    );
}

/// A person opens as a link to them does, and a pinned message as a link to
/// it, by a press and by the action that the keys and `kyubi-ctl` have.
#[gpui::test]
fn people_and_messages_open_as_links(cx: &mut TestAppContext) {
    let pin = PinNamed {
        id: "$tea".into(),
        href: Some("https://matrix.to/#/!r1:example.org/$tea".into()),
    };
    let what = What::Pins(Some((vec![pin], Vec::new())));
    let json = json!({
        "content": {"pinned": ["$tea"]},
        "unsigned": {"prev_content": {"pinned": []}},
    });
    let (workspace, cx, asked) = window(cx, vec![done(6, 1, "m.room.pinned_events", what, &json)]);
    assert_eq!(text(&workspace, cx, 6), "P1 pinned a message");
    click(cx, ".row.6.link.0");
    assert_eq!(said(&asked), ["person https://matrix.to/#/@p1:example.org"]);
    let open = |link| OpenLink {
        panel: None,
        row: Some(6),
        link,
        ask: false,
    };
    cx.dispatch_action(open(1));
    let message = "open https://matrix.to/#/!r1:example.org/$tea";
    assert_eq!(said(&asked), [message]);
    cx.dispatch_action(open(2));
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the line names nothing there")
    );
    // What differs names it a second time, by its ID.
    keys(cx, "escape shift-g k g d");
    click(cx, ".row.6.link.2");
    assert_eq!(said(&asked), [message]);
}

/// The keys list what the selected line names, each once, and no label has an
/// identifier (D92).
#[gpui::test]
fn the_keys_list_what_a_line_names(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = window(cx, vec![put(6, FAR)]);
    keys(cx, "escape shift-g k g k");
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree = tree.expect("a tree");
    assert!(tree.contains("Named in this line"), "{tree}");
    assert!(tree.contains("Space that this account is not in"), "{tree}");
    assert!(!tree.contains("example.org"), "{tree}");
    click(cx, ".links.2");
    assert_eq!(asked.lock().expect("ok").previews.len(), 1);
    assert_eq!(
        text(&workspace, cx, 6),
        "P1 put the room in an unknown space"
    );
}

/// The names of a line have their colours while the pointer or the selection
/// is on it, always, or never, as the setting says.
#[gpui::test]
fn names_have_their_colours_as_the_setting_says(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx, vec![put(6, HOUSE), put(7, HOUSE)]);
    let panel = workspace.update(cx, |ws, _| ws.layout.focused_panel().raw());
    let set = |cx: &mut VisualTestContext, when| {
        workspace.update(cx, |ws, cx| {
            ws.identity_colours.change_names = when;
            cx.notify();
        });
        draw(cx);
    };
    let coloured = |cx: &mut VisualTestContext| {
        [6, 7].map(|key| {
            let id = format!("names-{panel}-{key}-0-coloured");
            cx.debug_bounds(id.leak()).is_some()
        })
    };
    let point_at = |cx: &mut VisualTestContext, key: u64| {
        let id = format!("row-{panel}-{key}-frame");
        let at = cx.debug_bounds(id.leak()).expect("a row");
        cx.simulate_mouse_move(at.center(), None, Modifiers::default());
        draw(cx);
        draw(cx);
    };
    keys(cx, "escape");
    point_at(cx, 101);
    assert_eq!(coloured(cx), [false, false]);
    point_at(cx, 6);
    assert_eq!(coloured(cx), [true, false]);
    point_at(cx, 101);
    assert_eq!(coloured(cx), [false, false]);
    keys(cx, "shift-g k");
    assert_eq!(coloured(cx), [false, true], "the keys count as the pointer");
    set(cx, ChangeNames::Always);
    assert_eq!(coloured(cx), [true, true]);
    set(cx, ChangeNames::Never);
    point_at(cx, 6);
    assert_eq!(coloured(cx), [false, false]);
}

/// A change sent in the clear has the red shield only where its kind is
/// encrypted in the room (D1409). Folded ones have that of the worst.
#[gpui::test]
fn only_a_change_that_should_be_encrypted_has_a_shield(cx: &mut TestAppContext) {
    let clear = |key, guarded| {
        let mut row = put(key, HOUSE);
        row.source = Some(shielded(Shield::Red("sent in clear")));
        let RowContent::Change(change) = &mut row.content else {
            panic!("a change");
        };
        Arc::make_mut(change).guarded = guarded;
        row
    };
    let (workspace, cx, _) = window(cx, vec![clear(6, true), clear(7, false)]);
    let panel = workspace.update(cx, |ws, _| ws.layout.focused_panel().raw());
    let shield = |cx: &mut VisualTestContext, key: u64| {
        let id = format!("row-{panel}-{key}-shield");
        cx.debug_bounds(id.leak()).is_some()
    };
    assert!(shield(cx, 6));
    assert!(!shield(cx, 7));
    let notes = |cx: &mut VisualTestContext| {
        cx.dispatch_action(ShowRowNotes);
        status(&workspace, cx).expect("the notes are said")
    };
    keys(cx, "escape shift-g k");
    assert!(!notes(cx).contains("Notes:"));
    keys(cx, "k k");
    assert!(notes(cx).contains("Notes:"));

    let handle = Arc::new(Keeping {
        acct: AcctId::new_random(),
        asked: Arc::default(),
    });
    // What has no line between them gives the run nothing.
    let mut undrawn = clear(9, true);
    undrawn.content = RowContent::Other;
    let rows = vec![clear(4, false), undrawn, clear(5, false)];
    let (workspace, cx, panel) = shown_by(cx, Arc::clone(&handle) as _, rows);
    list(&workspace, cx, rooms());
    draw(cx);
    let id = format!("row-{panel}-4-shield");
    assert!(cx.debug_bounds(id.leak()).is_none());

    let rows = vec![clear(6, false), clear(7, true), clear(8, false)];
    let (workspace, cx, panel) = shown_by(cx, handle, rows);
    list(&workspace, cx, rooms());
    draw(cx);
    let marked = |cx: &mut VisualTestContext| {
        let all = (6..=8).filter(|key| {
            let id = format!("row-{panel}-{key}-shield");
            cx.debug_bounds(id.leak()).is_some()
        });
        all.collect::<Vec<u64>>()
    };
    assert_eq!(marked(cx).len(), 1, "one line, one shield");
    keys(cx, "escape shift-g z a");
    assert_eq!(marked(cx), [7]);
}
