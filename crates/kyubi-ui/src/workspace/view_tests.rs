// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a whole workspace under GPUI's test platform, with fake
//! accounts whose actors answer as a test says: the confirmation
//! `writing.composer.confirm_send` asks for (`send_as.rs`), drawn and answered
//! through the real actions and the semantic snapshot; a space browser's
//! marks of which local accounts joined each row (`space_edit.rs`, SH-7);
//! the pinned mark on a row and `timeline::GoToPinned` (`pins.rs`); the
//! report dialog (`reporting.rs`), sent and cancelled through its
//! actions; a send refused while another waits behind a panel's
//! confirmation (SA-15, D70); what `spaces::Open` and `spaces::Join`
//! do on a browser's row (SH-15); a slash command typed in a timeline
//! panel's or a thread panel's composer (`slash.rs`); the pooled-row
//! confirmation for a pin, an unpin and a report (D56); the draft and
//! reply target a send waiting for its confirmation keeps; and the timeline
//! panel's list (verification.md §36): the selection across a splice, and a
//! request for older rows, one at a time, with its answer reported; and the
//! navigator's tab strip, which holds through a replacement of the spaces
//! in two batches (RL-20).

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::{AcctRef, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelRole};
use kyubi_matrix::account::actor::{
    AccountEvent, AccountHandle, ActorGone, Command, SendError, Tab,
};
use kyubi_matrix::account::attachments::RoomAttachments;
use kyubi_matrix::account::device::{RemoveNameCommand, RenameCommand, rename_step};
use kyubi_matrix::account::rows::{Keys, RoomEntry, RoomKey, SpaceTab};
use kyubi_matrix::account::spaces::{
    JoinRule, JoinedRoom, Membership, Paging, SpaceChild, SpaceRef,
};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadError};
use kyubi_matrix::storage::AcctId;

use super::account_manager::RenameSnap;
use super::drafts::ReplyTo;
use super::page_turns::AskedBy;
use super::send_as::{PendingSend, SEND_WAITS};
use super::sight::UNSEEN;
use super::space_browser::BrowserUi;
use super::{PanelKind, Workspace};
use crate::accounts::{AccountModel, Marker, send_as};
use crate::snapshot::ModelSnap;

/// Whether these tests run on macOS, where some chords are others.
pub(super) const MAC: bool = cfg!(target_os = "macos");
/// From the composer to the newest message, and to the one before (D860).
pub(super) const MESSAGES: &str = if MAC { "ctrl-alt-up" } else { "ctrl-up" };
/// The bell of a reply (D695), in the composer.
pub(super) const BELL: &str = if MAC { "ctrl-alt-i" } else { "alt-i" };
/// To the message a reply answers (D1251), in the composer.
pub(super) const ANSWERED: &str = if MAC { "ctrl-alt-o" } else { "alt-o" };

/// What a fake actor saw of each message it was asked to send: its body
/// and the account its confirmation named.
type Sent = Arc<Mutex<Vec<(String, Option<AcctId>)>>>;

/// An actor whose `writing.composer.confirm_send` is `always` (SA-6): it answers an
/// unconfirmed message, reply or thread reply `ConfirmSend`, and queues one
/// confirmed for itself.
struct Asking {
    acct: AcctId,
    sent: Sent,
}

impl AccountHandle for Asking {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let (send_as, body, thread_done, done) = match command {
            Command::SendText {
                send_as,
                body,
                done,
                ..
            }
            | Command::SendReply {
                send_as,
                body,
                done,
                ..
            } => (send_as, body, None, Some(done)),
            Command::Threads(ThreadCommand::Send {
                send_as,
                body,
                done,
                ..
            }) => (send_as, body, Some(done), None),
            _ => return Ok(()),
        };
        if let Ok(mut sent) = self.sent.lock() {
            sent.push((body.text, send_as.confirmed_for));
        }
        let confirmed = send_as.confirmed_for == Some(self.acct);
        if let Some(done) = done {
            let answer = if confirmed {
                Ok(())
            } else {
                Err(SendError::ConfirmSend)
            };
            let _answered = done.send(answer);
        }
        if let Some(done) = thread_done {
            let answer = if confirmed {
                Ok(())
            } else {
                Err(ThreadError::SendAs(SendError::ConfirmSend))
            };
            let _answered = done.send(answer);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// An actor that reports a fixed set of joined rooms (`Command::JoinedRooms`)
/// and takes every other command.
struct Joined {
    acct: AcctId,
    rooms: Vec<JoinedRoom>,
}

impl AccountHandle for Joined {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::JoinedRooms { done } = command {
            let _answered = done.send(self.rooms.clone());
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// An account model of `handle`, labelled `Account <n>`, that has joined
/// room 1, `general`.
pub(super) fn model(handle: Arc<dyn AccountHandle>, order: u32) -> AccountModel {
    let mut model = AccountModel {
        removed: false,
        policy: kyubi_core::egress::NetworkPolicy::Direct,
        acct: handle.acct(),
        handle,
        label: format!("Account {}", order + 1),
        profile: "default".to_owned(),
        marker: Marker::default(),
        navigator: kyubi_settings::groups::Navigator::default(),
        space_orders: std::collections::HashMap::new(),
        levels: std::collections::HashMap::new(),
        ordinary_everyone: std::collections::HashSet::new(),
        muted_by_level: false,
        silenced: std::collections::HashSet::new(),
        heard: crate::heard::HeardNotes::default(),
        homeserver: "https://hs.invalid".to_owned(),
        state: kyubi_matrix::account::actor::AccountState::Syncing,
        rooms: eyeball_im::Vector::new(),
        timelines: std::collections::HashMap::new(),
        typing: std::collections::HashMap::new(),
        redact_rights: std::collections::HashMap::new(),
        held: std::collections::HashMap::new(),
        identities: std::collections::HashMap::new(),
        spaces: eyeball_im::Vector::new(),
        strip: eyeball_im::Vector::new(),
        space_moves: 0,
        outside_spaces: Vec::new(),
        order,
        tab_rooms: eyeball_im::Vector::new(),
        out: Vec::new(),
        deleted: Vec::new(),
        tab_rooms_for: None,
        space_children: Vec::new(),
        told: crate::accounts::Told::default(),
        own_profile: None,
        most_used: Vec::new(),
        gone: Vec::new(),
        user_id: None,
    };
    model.rooms.push_back(RoomEntry {
        membership: kyubi_matrix::account::rows::Membership::Joined,
        messages: 0,
        notifications: 0,
        room: RoomKey(1),
        name: "general".to_owned(),
        direct: false,
        highlights: 0,
        everyone: 0,
        silent: 0,
        space: false,
        encrypted: true,
        topic: None,
        face: kyubi_matrix::account::avatars::Face::default(),
        address: "#room:example.org".to_owned(),
        direct_with: Vec::new(),
        latest: None,
    });
    model
}

/// A workspace in a test window, with one account of `handle` that has
/// joined room 1, `general`.
pub(super) fn workspace(
    cx: &mut TestAppContext,
    handle: Arc<dyn AccountHandle>,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    workspace_of(cx, vec![handle])
}

/// A workspace in a test window, with an account of each handle, in
/// order.
pub(super) fn workspace_of(
    cx: &mut TestAppContext,
    handles: Vec<Arc<dyn AccountHandle>>,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    workspace_in(cx, handles, kyubi_settings::groups::KeymapPreset::Kyubi)
}

/// As [`workspace_of`], in the `vim` preset, whose `space` sequences reach
/// what the test is about.
pub(super) fn vim_workspace_of(
    cx: &mut TestAppContext,
    handles: Vec<Arc<dyn AccountHandle>>,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    workspace_in(cx, handles, kyubi_settings::groups::KeymapPreset::Vim)
}

/// As [`vim_workspace_of`], with one account.
pub(super) fn vim_workspace(
    cx: &mut TestAppContext,
    handle: Arc<dyn AccountHandle>,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    vim_workspace_of(cx, vec![handle])
}

/// A workspace in a test window, with keymap preset `preset` bound and an
/// account of each handle, in order.
pub(super) fn workspace_in(
    cx: &mut TestAppContext,
    handles: Vec<Arc<dyn AccountHandle>>,
    preset: impl Into<kyubi_settings::groups::Keymap>,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::keymap::keep_libraries(cx);
        crate::keymap::bind_preset(cx, preset);
        // A test looks at where a scroll ends; `smooth` looks at the way.
        crate::os_window::pretend_less_motion(true, cx);
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    workspace.update(cx, |ws, _| {
        for (order, handle) in (0..).zip(handles) {
            ws.accounts.push(model(handle, order));
        }
    });
    cx.run_until_parked();
    super::contract_tests::hold(&workspace, cx);
    (workspace, cx)
}

/// The focused panel's `send_as` confirmation in the snapshot: what is
/// waiting, and the text that names the account.
fn waiting(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<(String, String)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        match ws.panel_model(panel, cx) {
            Some(ModelSnap::Timeline {
                send_as: Some(s), ..
            }) => Some((s.send.to_owned(), s.text)),
            _ => None,
        }
    })
}

/// A message the actor asks about waits in its timeline panel behind the
/// dialog that names the account; `send_as::Confirm` sends it again confirmed for the panel's account,
/// and `send_as::Cancel` drops a second one without sending it.
#[gpui::test]
fn the_send_as_dialog_holds_a_message_until_it_is_answered(cx: &mut TestAppContext) {
    let acct = AcctId::new_random();
    let sent = Sent::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Asking {
        acct,
        sent: Arc::clone(&sent),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());

    workspace.update_in(cx, |ws, window, cx| {
        let pending = PendingSend::Text {
            body: "hello".into(),
            reply: None,
        };
        ws.dispatch_send(panel, 0, RoomKey(1), pending, false, window, cx);
    });
    cx.run_until_parked();
    let (send, text) = waiting(&workspace, cx).expect("the dialog waits");
    assert_eq!(send, "message");
    assert!(text.contains("Account 1"), "{text}");

    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    assert_eq!(waiting(&workspace, cx), None, "answered");

    workspace.update_in(cx, |ws, window, cx| {
        let pending = PendingSend::Text {
            body: "second".into(),
            reply: None,
        };
        ws.dispatch_send(panel, 0, RoomKey(1), pending, false, window, cx);
    });
    cx.run_until_parked();
    assert!(waiting(&workspace, cx).is_some());
    cx.dispatch_action(send_as::Cancel);
    cx.run_until_parked();
    assert_eq!(waiting(&workspace, cx), None, "dropped");

    let sends = sent.lock().map_or_else(|_| Vec::new(), |s| s.clone());
    assert_eq!(
        sends,
        [
            ("hello".to_owned(), None),
            ("hello".to_owned(), Some(acct)),
            ("second".to_owned(), None),
        ],
        "the confirmed send names the panel's account; the cancelled one is not sent again"
    );
}

/// A space browser's row is marked with the local accounts that have
/// joined its room, from each account's own joined set, compared across
/// accounts by the room's handle: the first row only by the second
/// account, though the browser browses as the first (SH-7).
#[gpui::test]
fn a_browser_row_marks_the_accounts_that_joined_it(cx: &mut TestAppContext) {
    let keys = Keys::default();
    let lobby = keys.room("!lobby:example.org".try_into().expect("a room ID"));
    let office = keys.room("!office:example.org".try_into().expect("a room ID"));
    let handle = |room| SpaceRef::of(&keys, room).expect("an interned room");
    let joined = |room| JoinedRoom {
        handle: handle(room),
        room,
        name: String::new(),
        is_space: false,
    };
    let first: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: vec![joined(office)],
    });
    let second: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: vec![joined(lobby), joined(office)],
    });
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    let child = |room, name: &str| SpaceChild {
        room,
        handle: handle(room),
        face: kyubi_matrix::account::avatars::Face::default(),
        name: name.to_owned(),
        topic: None,
        members: 2,
        join_rule: JoinRule::Public,
        is_space: false,
        membership: Membership::None,
        suggested: false,
    };
    let mut rows = eyeball_im::Vector::new();
    rows.push_back(child(lobby, "lobby"));
    rows.push_back(child(office, "office"));
    workspace.update_in(cx, |ws, window, cx| {
        ws.browsers.insert(
            900,
            BrowserUi {
                account: 0,
                space: 901,
                room: None,
                handle: None,
                name: "team".to_owned(),
                rows,
                paging: Paging::Idle { end: true },
                waiting: 0,
                selection: 0,
                confirm: None,
                preview: None,
                leave: None,
                edit: None,
                expanded: Vec::new(),
            },
        );
        // A panel shows it, as a browser opened from the navigator is.
        let facts = PanelFacts {
            context: ContextKey::new(900),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(1)),
            per_room: true,
        };
        let from = ws.layout.focused_panel();
        ws.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        ws.refresh_joined(cx);
    });
    cx.run_until_parked();
    let marks = cx.update(|_, cx| match workspace.read(cx).browser_model(900, cx) {
        Some(ModelSnap::SpaceBrowser { entries, .. }) => entries
            .iter()
            .map(|e| (e.name.clone(), e.joined_by.clone()))
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    });
    assert_eq!(
        marks,
        [
            ("lobby".to_owned(), vec![2]),
            ("office".to_owned(), vec![1, 2]),
        ]
    );
}

/// NP-4: an account the core refused by `network.tor.required` says so in
/// the status line, rather than only showing nothing.
#[gpui::test]
fn an_account_refused_for_tor_says_why(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: Vec::new(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let (events, received) = tokio::sync::mpsc::unbounded_channel();
    events
        .send(AccountEvent::TorRequired)
        .expect("the receiver is held");
    drop(events);
    workspace.update(cx, |_, cx| {
        cx.spawn(async move |this, cx| super::drain_events(&this, cx, 0, received).await)
            .detach();
    });
    cx.run_until_parked();
    let status = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert_eq!(status.as_deref(), Some(super::TOR_REQUIRED));
}

/// The focused timelines a fake actor was asked to open: room, target and
/// number.
type Focuses = Arc<Mutex<Vec<(RoomKey, kyubi_matrix::account::focused::FocusTarget, u64)>>>;

/// An actor that finds every pinned-list entry at row 7 of the live
/// timeline, except entry 901, which it has not loaded, and records each
/// event-focused timeline it is asked to open.
struct Locating {
    acct: AcctId,
    focuses: Focuses,
}

impl AccountHandle for Locating {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        use kyubi_matrix::account::focused::FocusCommand;
        match command {
            Command::Pins(kyubi_matrix::account::pins::PinCommand::Locate {
                entry, done, ..
            }) => {
                let found = (entry != kyubi_matrix::account::rows::RowKey(901))
                    .then_some(kyubi_matrix::account::rows::RowKey(7));
                let _answered = done.send(found);
            }
            Command::Focus(FocusCommand::Open {
                room,
                target,
                focus,
            }) => {
                if let Ok(mut focuses) = self.focuses.lock() {
                    focuses.push((room, target, focus));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A message row with `key`, pinned or not.
pub(super) fn message_row(key: u64, pinned: bool) -> kyubi_matrix::account::rows::TimelineRow {
    use kyubi_matrix::account::rows::{RowContent, RowKey, SendState, SentAs, TimelineRow};
    TimelineRow {
        time: None,
        key: RowKey(key),
        sender: None,
        sender_name: "Carol".to_owned(),
        sender_id: None,
        own: false,
        send_state: SendState::Remote,
        content: RowContent::Message {
            body: format!("message {key}"),
            sent_as: SentAs::Text,
        },
        pool: None,
        source: None,
        pooled_html: None,
        fallback: None,
        poll: None,
        thread: None,
        pinned,
        face: kyubi_matrix::account::avatars::Face::default(),
        mention: false,
        everyone: false,
        edited: false,
        reply: None,
        reactions: Vec::new(),
        readers: Vec::new(),
    }
}

/// A change of the room by a state event of `event_type`.
pub(super) fn change(
    event_type: &str,
    what: kyubi_matrix::account::changes::What,
) -> kyubi_matrix::account::rows::RowContent {
    kyubi_matrix::account::rows::RowContent::Change(Arc::new(
        kyubi_matrix::account::changes::Change {
            event_type: event_type.into(),
            known: crate::change_kinds::CHANGE_KINDS
                .iter()
                .any(|kind| kind.event_type == event_type),
            what,
            guarded: false,
        },
    ))
}

/// The resolution of a module that is active.
pub(super) fn active() -> kyubi_core::gate::Resolution {
    use kyubi_core::gate::{GateReason, Resolution, ServerTier};
    Resolution {
        active: true,
        tier: ServerTier::Spec,
        reason: GateReason::Active(ServerTier::Spec),
    }
}

/// A pinned event's row carries the mark into the snapshot, and
/// `timeline::GoToPinned` selects the list's selected entry among the
/// timeline's rows where the actor finds it loaded. Where it does not, the
/// event opens in an event panel from the timeline (D68): the actor is
/// asked for the focused timeline of that entry, the panel shows the rows
/// it sends with the event selected, and the timeline panel stays with its
/// selection.
#[gpui::test]
fn a_pinned_row_is_marked_and_the_list_goes_to_it(cx: &mut TestAppContext) {
    use kyubi_matrix::account::focused::FocusTarget;
    use kyubi_matrix::account::rows::RowKey;
    let focuses = Focuses::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Locating {
        acct: AcctId::new_random(),
        focuses: Arc::clone(&focuses),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    feed(
        &workspace,
        cx,
        vec![VectorDiff::Reset {
            values: [message_row(6, false), message_row(7, true)]
                .into_iter()
                .collect(),
        }],
    );
    workspace.update(cx, |ws, _| {
        ws.features.set_account_resolutions(
            0,
            kyubi_matrix::account::facts::ServerFactsData::none(
                kyubi_core::egress::NetworkPolicy::Direct,
            ),
            vec![(kyubi_feature_api::ModuleId::new("pins"), active())],
        );
        ws.show_pinned_list(
            panel,
            0,
            RoomKey(1),
            vec![message_row(900, true), message_row(901, true)],
            Some(RowKey(900)),
        );
    });
    cx.run_until_parked();
    let marks = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline { rows, .. }) => {
                rows.iter().map(|r| (r.key, r.pinned)).collect::<Vec<_>>()
            }
            _ => Vec::new(),
        }
    });
    assert_eq!(marks, [(6, false), (7, true)]);

    cx.dispatch_action(super::pins::actions::GoToPinned);
    cx.run_until_parked();
    let selected = cx.update(|_, cx| {
        workspace
            .read(cx)
            .timeline_ui
            .get(&panel)
            .and_then(|u| u.selected)
    });
    assert_eq!(selected, Some(RowKey(7)), "the entry's event, selected");

    workspace.update(cx, |ws, _| {
        ws.show_pinned_list(
            panel,
            0,
            RoomKey(1),
            vec![message_row(900, true), message_row(901, true)],
            Some(RowKey(901)),
        );
    });
    cx.dispatch_action(super::pins::actions::GoToPinned);
    cx.run_until_parked();
    let asked = focuses.lock().map_or_else(|_| Vec::new(), |f| f.clone());
    assert_eq!(asked.len(), 1, "one focused timeline asked for");
    let (room, target, focus) = *asked.first().expect("a focused timeline asked for");
    assert_eq!(
        (room, target),
        (RoomKey(1), FocusTarget::Pinned(RowKey(901)))
    );
    let opened = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let focused = ws.layout.focused_panel();
        (
            ws.panel_kind(focused),
            ws.layout.panels().iter().any(|p| p.raw() == panel),
        )
    });
    assert_eq!(
        opened,
        (PanelKind::Event(0, RoomKey(1), focus), true),
        "the event panel is focused and the timeline panel stays"
    );
    let kept = cx.update(|_, cx| {
        workspace
            .read(cx)
            .timeline_ui
            .get(&panel)
            .and_then(|u| u.selected)
    });
    assert_eq!(kept, Some(RowKey(7)), "the timeline keeps its selection");

    workspace.update(cx, |ws, _| {
        ws.show_focused_rows(
            focus,
            0,
            vec![message_row(50, false), message_row(51, true)],
            Some(RowKey(51)),
        );
    });
    let model = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Event {
                opened_from,
                state,
                rows,
                target,
                ..
            }) => Some((
                opened_from,
                state,
                rows.iter().map(|r| r.key).collect::<Vec<_>>(),
                target,
            )),
            _ => None,
        }
    });
    assert_eq!(
        model,
        Some(("pinned", "shown", vec![50, 51], Some(51))),
        "the panel's rows, its event selected"
    );
}

/// What a fake actor saw of each report: what it named, the reason and the
/// room.
type Reports = Arc<Mutex<Vec<(kyubi_matrix::account::reporting::Subject, String, RoomKey)>>>;

/// An actor that takes every report.
struct Reporting {
    acct: AcctId,
    seen: Reports,
}

impl AccountHandle for Reporting {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Report(report) = command {
            if let Ok(mut seen) = self.seen.lock() {
                seen.push((report.subject, report.reason, report.room));
            }
            let _answered = report.done.send(Ok(()));
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The report dialog: `report_dialog::Send` sends the reason typed
/// through the panel's account and says so, and closes the dialog;
/// `report_dialog::Cancel` closes a second one without sending.
#[gpui::test]
fn the_report_dialog_sends_through_the_panels_account(cx: &mut TestAppContext) {
    use kyubi_matrix::account::reporting::Subject;

    use super::reporting::actions as report;
    let seen = Reports::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Reporting {
        acct: AcctId::new_random(),
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let open = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_report_dialog(Subject::Room, panel, 0, RoomKey(1), false, window, cx);
        });
        cx.run_until_parked();
    };
    let dialog =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).report_snap(panel, cx));
    open(cx);
    workspace.update_in(cx, |ws, window, cx| {
        if let Some(input) = ws.reason_input(panel) {
            input.update(cx, |state, cx| state.set_value("spam", window, cx));
        }
    });
    assert_eq!(
        dialog(cx).map(|d| (d.subject, d.reason_chars)),
        Some(("room", 4))
    );
    cx.dispatch_action(report::Send);
    cx.run_until_parked();
    assert_eq!(dialog(cx), None, "the dialog closed");
    let notice = cx.update(|_, cx| workspace.read(cx).notice.clone());
    assert_eq!(notice.as_deref(), Some("Report sent to your homeserver"));

    open(cx);
    cx.dispatch_action(report::Cancel);
    cx.run_until_parked();
    assert_eq!(dialog(cx), None, "cancelled");
    let sent = seen.lock().map_or_else(|_| Vec::new(), |s| s.clone());
    assert_eq!(
        sent,
        [(Subject::Room, "spam".to_owned(), RoomKey(1))],
        "one report, the first"
    );
}

/// `reporting::ReportRoom` in the navigator reports its selected room
/// through the browsed account (D11): the dialog opens in the navigator
/// panel, its snapshot gives it, and `report_dialog::Send` sends the
/// reason with the selected room, not the first.
#[gpui::test]
fn the_navigator_reports_its_selected_room(cx: &mut TestAppContext) {
    use kyubi_feature_api::host::HostRequest;
    use kyubi_matrix::account::reporting::Subject;

    use super::reporting::actions as report;
    let seen = Reports::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Reporting {
        acct: AcctId::new_random(),
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    let navigator = workspace.update_in(cx, |ws, window, cx| {
        let tab = ws.nav.tab;
        if let Some(model) = ws.accounts.get_mut(0) {
            for (key, name) in [(1, "general"), (2, "random")] {
                model.tab_rooms.push_back(RoomEntry {
                    membership: kyubi_matrix::account::rows::Membership::Joined,
                    messages: 0,
                    notifications: 0,
                    room: RoomKey(key),
                    name: name.to_owned(),
                    direct: false,
                    highlights: 0,
                    everyone: 0,
                    silent: 0,
                    space: false,
                    encrypted: true,
                    topic: None,
                    face: kyubi_matrix::account::avatars::Face::default(),
                    address: "#room:example.org".to_owned(),
                    direct_with: Vec::new(),
                    latest: None,
                });
            }
            model.tab_rooms_for = Some(tab);
        }
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
        ws.nav.selection = 1;
        let panel = ws.layout.focused_panel().raw();
        ws.host_request(HostRequest::ReportRoom, panel, window, cx)
            .map(|()| panel)
    });
    let navigator = navigator.expect("the navigator takes the request");
    cx.run_until_parked();
    let dialog = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Navigator { report, .. }) => report,
                _ => None,
            }
        })
    };
    assert_eq!(
        dialog(cx).map(|d| (d.subject, d.row, d.reason_chars)),
        Some(("room", None, 0)),
        "the dialog is the navigator's"
    );
    workspace.update_in(cx, |ws, window, cx| {
        if let Some(input) = ws.reason_input(navigator) {
            input.update(cx, |state, cx| state.set_value("abuse", window, cx));
        }
    });
    cx.dispatch_action(report::Send);
    cx.run_until_parked();
    assert_eq!(dialog(cx), None, "the dialog closed");
    let sent = seen.lock().map_or_else(|_| Vec::new(), |s| s.clone());
    assert_eq!(
        sent,
        [(Subject::Room, "abuse".to_owned(), RoomKey(2))],
        "the selected room, through the browsed account"
    );
}

/// A module's send held in a thread panel, such as a vote on a poll in the
/// thread that `writing.composer.confirm_send` asks about, waits behind the thread
/// panel's own confirmation, which names its account: `send_as::Confirm`
/// has the module send it again, and `send_as::Cancel` drops a second one
/// unsent (TODO.md, the polls module).
#[gpui::test]
fn a_thread_panel_holds_a_modules_send_until_it_is_answered(cx: &mut TestAppContext) {
    use std::cell::Cell;
    use std::rc::Rc;

    use kyubi_feature_api::host::HeldSend;
    use kyubi_matrix::account::threads::ThreadKey;

    let handle: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: Vec::new(),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    let thread_waiting = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Thread {
                    send_as: Some(s), ..
                }) => Some((s.send.to_owned(), s.text)),
                Some(ModelSnap::Thread { .. }) => None,
                _ => Some(("not a thread panel".to_owned(), String::new())),
            }
        })
    };
    assert_eq!(thread_waiting(&workspace, cx), None, "a thread panel");

    let resent = Rc::new(Cell::new(0));
    let hold =
        |workspace: &Entity<Workspace>, cx: &mut VisualTestContext, resent: &Rc<Cell<u32>>| {
            let resent = Rc::clone(resent);
            workspace.update_in(cx, |ws, window, cx| {
                let panel = ws.layout.focused_panel().raw();
                let held = HeldSend {
                    kind: "poll_response",
                    resend: Box::new(move |_, _| resent.set(resent.get() + 1)),
                };
                ws.hold_module_send(panel, held, window, cx)
            })
        };
    hold(&workspace, cx, &resent).expect("a thread panel holds a module's send");
    cx.run_until_parked();
    let (send, text) = thread_waiting(&workspace, cx).expect("the dialog waits");
    assert_eq!(send, "poll_response");
    assert!(text.contains("Account 1"), "{text}");
    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    assert_eq!(thread_waiting(&workspace, cx), None, "answered");
    assert_eq!(resent.get(), 1, "the module sent it again");

    hold(&workspace, cx, &resent).expect("held again");
    cx.run_until_parked();
    assert!(thread_waiting(&workspace, cx).is_some());
    cx.dispatch_action(send_as::Cancel);
    cx.run_until_parked();
    assert_eq!(thread_waiting(&workspace, cx), None, "dropped");
    assert_eq!(resent.get(), 1, "the cancelled one is not sent");
}

/// What a fake actor saw of each thread reply: whether it carried the
/// user's confirmation for a pooled root.
type ThreadSends = Arc<Mutex<Vec<bool>>>;

/// An actor whose every row resolves to thread 7, and which records each
/// thread reply's confirmation and queues it.
struct Threaded {
    acct: AcctId,
    resolved: Arc<Mutex<u32>>,
    sends: ThreadSends,
}

impl AccountHandle for Threaded {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};
        match command {
            Command::Threads(ThreadCommand::Resolve { done, .. }) => {
                if let Ok(mut resolved) = self.resolved.lock() {
                    *resolved += 1;
                }
                let _answered = done.send(Some(ThreadKey(7)));
            }
            Command::Threads(ThreadCommand::Send {
                confirmed, done, ..
            }) => {
                if let Ok(mut sends) = self.sends.lock() {
                    sends.push(confirmed);
                }
                let _answered = done.send(Ok(()));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// `threads::Open` on a row the key pool shows from another account's keys
/// asks first through the timeline panel's pooled-row confirmation (KS-24,
/// D46) instead of refusing: nothing is resolved until
/// `pooled_row::Continue`, which opens the thread, and the thread panel's
/// reply then carries the confirmation.
#[gpui::test]
fn opening_a_thread_on_a_pooled_row_asks_first(cx: &mut TestAppContext) {
    use kyubi_feature_api::host::HostRequest;
    use kyubi_matrix::account::rows::{RowKey, RowPool};

    use crate::accounts::pooled_row;
    let resolved = Arc::new(Mutex::new(0));
    let sends = ThreadSends::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Threaded {
        acct: AcctId::new_random(),
        resolved: Arc::clone(&resolved),
        sends: Arc::clone(&sends),
    });
    let (workspace, cx) = workspace(cx, handle);
    let timeline = workspace.update_in(cx, |ws, window, cx| {
        let mut pooled = message_row(1, false);
        pooled.pool = Some(RowPool::Shown {
            by: AcctId::new_random(),
            room: RoomKey(1),
            shield: kyubi_matrix::account::rows::Shield::None,
        });
        if let Some(model) = ws.accounts.get_mut(0) {
            model
                .timelines
                .insert(RoomKey(1), [pooled].into_iter().collect());
        }
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let panel = ws.layout.focused_panel().raw();
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(1));
        panel
    });
    cx.run_until_parked();
    let request = workspace.update_in(cx, |ws, window, cx| {
        ws.host_request(HostRequest::OpenThread, timeline, window, cx)
    });
    request.expect("the request is taken, not refused");
    cx.run_until_parked();
    let confirm = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline { confirm, .. }) => confirm.map(|c| (c.action, c.row)),
            _ => None,
        }
    });
    assert_eq!(confirm, Some(("open_thread", 1)), "the panel asks first");
    assert_eq!(resolved.lock().map_or(0, |r| *r), 0, "nothing resolved yet");

    cx.dispatch_action(pooled_row::Continue);
    cx.run_until_parked();
    assert_eq!(resolved.lock().map_or(0, |r| *r), 1, "resolved once");
    let thread_panel = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        matches!(ws.panel_kind(panel), PanelKind::Thread(..)).then_some(panel)
    });
    let thread_panel = thread_panel.expect("the thread panel opened and is focused");
    workspace.update_in(cx, |ws, window, cx| {
        ws.dispatch_thread_send(thread_panel, "a reply".into(), false, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        sends.lock().map_or_else(|_| Vec::new(), |s| s.clone()),
        [true],
        "the reply carries the confirmation"
    );
}

/// A timed "do not disturb" (`notifications::DoNotDisturb { minutes }`)
/// holds while the core's `dnd_holds` says so (NT-17) and ends by itself:
/// after four of its five minutes it still holds; once they have passed
/// it no longer does, and the process's timer ends the session toggle. One
/// of no minutes is refused, and the untimed one stays until it is turned
/// off.
#[gpui::test]
fn a_timed_do_not_disturb_ends_by_itself(cx: &mut TestAppContext) {
    use std::time::Duration;

    use kyubi_settings::schema::FileFormat;
    use kyubi_settings::store::{Options, Settings};

    use super::notifier::{do_not_disturb, end_if_over};
    use crate::settings::SettingsGlobal;

    let dir = std::env::temp_dir().join(format!("kyubi-dnd-timed-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the config directory");
    std::fs::write(dir.join("settings.jsonc"), "{}").expect("the user file");
    let settings = Settings::load(Options {
        config: dir.clone(),
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts();
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let handle: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: Vec::new(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let holds = |cx: &mut VisualTestContext| cx.update(|_, cx| do_not_disturb(cx));
    let toggled = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            cx.global::<SettingsGlobal>()
                .0
                .session_toggle("notifications.messages.enabled")
                .is_some()
        })
    };

    workspace.update(cx, |ws, cx| ws.toggle_do_not_disturb(Some(5), cx));
    assert!(holds(cx) && toggled(cx), "on for five minutes");
    cx.executor().advance_clock(Duration::from_mins(4));
    assert!(holds(cx), "four minutes in, it holds");
    assert!(!cx.update(|_, cx| end_if_over(cx)), "and is not ended");
    cx.executor().advance_clock(Duration::from_secs(61));
    assert!(!holds(cx), "past its five minutes it no longer holds");
    cx.run_until_parked();
    assert!(!toggled(cx), "the timer ended the session toggle");

    workspace.update(cx, |ws, cx| ws.toggle_do_not_disturb(Some(0), cx));
    assert!(!holds(cx) && !toggled(cx), "no minutes: nothing set");
    let status = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert!(
        status.is_some_and(|s| s.starts_with("Refused")),
        "and refused"
    );

    workspace.update(cx, |ws, cx| ws.toggle_do_not_disturb(None, cx));
    cx.executor().advance_clock(Duration::from_hours(24));
    cx.run_until_parked();
    assert!(holds(cx) && toggled(cx), "untimed, it holds a day later");
    workspace.update(cx, |ws, cx| ws.toggle_do_not_disturb(None, cx));
    assert!(!holds(cx) && !toggled(cx), "and ends when turned off");
    let _clean = std::fs::remove_dir_all(&dir);
}

/// The notification path asks the core's `dnd_holds` (NT-17), not the
/// session toggle: while a timed "do not disturb" holds, the notifier
/// passes it as `do_not_disturb` and posts nothing for an event whose
/// settings read on; once its minute is over, before the process's timer
/// has ticked (the test drops the timer), the toggle is still set, and `end_dnd_if_over`, which the
/// loop serving the actors' settings lookups calls before each lookup,
/// ends it, so `notifications.messages.enabled` reads on again; the status line
/// says that it ended; and the same event posts.
#[gpui::test]
fn a_timed_do_not_disturb_ends_before_a_lookup_and_says_so(cx: &mut TestAppContext) {
    use std::time::Duration;

    use kyubi_core::notify::{AccountNames, ContentLevel, NotifySettings, SharedEvent};
    use kyubi_matrix::account::notify::NotifyFacts;
    use kyubi_settings::schema::FileFormat;
    use kyubi_settings::store::{Options, Settings};

    use super::notifier::{do_not_disturb, stop_dnd_timer};
    use crate::settings::SettingsGlobal;

    let dir = std::env::temp_dir().join(format!("kyubi-dnd-lookup-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the config directory");
    std::fs::write(dir.join("settings.jsonc"), "{}").expect("the user file");
    let settings = Settings::load(Options {
        config: dir.clone(),
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts();
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(settings));
        crate::notify::init(cx, crate::notify::Delivery::Withheld);
    });
    let handle: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: Vec::new(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let holds = |cx: &mut VisualTestContext| cx.update(|_, cx| do_not_disturb(cx));
    let toggled = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            cx.global::<SettingsGlobal>()
                .0
                .session_toggle("notifications.messages.enabled")
                .is_some()
        })
    };
    let enabled = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            cx.global::<SettingsGlobal>()
                .0
                .stack(&kyubi_settings::store::Context::Window { profile: "default" })
                .and_then(|stack| stack.group::<kyubi_settings::groups::Notifications>())
                .map(|group| group.enabled)
                .ok()
        })
    };
    // An event whose settings the actor read with notifications on.
    let facts = |event: u64| NotifyFacts {
        room: RoomKey(1),
        event: SharedEvent { room: 1, id: event },
        at: 0,
        root: None,
        in_thread: None,
        read: false,
        sender: 500,
        encrypted: false,
        push_notify: true,
        loud: false,
        push_highlight: false,
        everyone: false,
        thread: None,
        sender_name: "a sender".to_owned(),
        sender_named: true,
        room_name: String::new(),
        body: "a message".to_owned(),
        html: None,
        settings: NotifySettings {
            enabled: true,
            content: ContentLevel::Generic,
            images: false,
            show_account: true,
            from_own_accounts: false,
            encrypted_text: false,
            show_room: false,
            do_not_disturb: false,
        },
        own: vec![900],
        hours: super::quiet::NO_HOURS,
    };
    let label = |_: usize| AccountNames {
        drawn: None,
        label: Some("Account 1".to_owned()),
    };
    let post = |cx: &mut VisualTestContext, event: u64| {
        workspace.update(cx, |ws, cx| {
            let facts = facts(event);
            let quiet = ws.quiet_facts(0, facts.room, facts.hours, cx);
            let posted = ws
                .notifier
                .post((1, 0), 0, &facts, (&quiet, UNSEEN), &label, cx);
            posted.is_some_and(|posted| posted.is_ok())
        })
    };

    workspace.update(cx, |ws, cx| ws.toggle_do_not_disturb(Some(1), cx));
    assert!(holds(cx) && toggled(cx), "on for a minute");
    assert!(!post(cx, 1), "nothing is posted while it holds");

    // The test clock runs a timer that comes due while it advances, so the
    // timer goes: what follows is the time before its next tick.
    cx.update(|_, cx| stop_dnd_timer(cx));
    cx.executor().advance_clock(Duration::from_secs(61));
    assert!(!holds(cx), "past its minute it no longer holds");
    assert!(toggled(cx), "the timer has not ticked yet");
    assert_eq!(enabled(cx), Some(false), "the toggle still reads off");
    assert!(
        cx.update(|_, cx| super::end_dnd_if_over(cx)),
        "none left to watch"
    );
    assert!(!toggled(cx), "the lookup's call ended the toggle");
    assert_eq!(enabled(cx), Some(true), "and notifications read on again");
    let notice = cx.update(|_, cx| workspace.read(cx).notice.clone());
    assert_eq!(
        notice.as_deref(),
        Some("Do not disturb: ended after 1 min"),
        "the status line says so"
    );
    assert!(post(cx, 2), "and the event is shown");
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).notice.clone())
            .as_deref(),
        Some("Do not disturb: ended after 1 min"),
        "the timer's tick ends nothing more"
    );
    let _clean = std::fs::remove_dir_all(&dir);
}

/// An actor that takes every report; the test hands the members view its
/// room's members (`members_two`).
struct Membered {
    acct: AcctId,
    seen: Reports,
}

impl AccountHandle for Membered {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Report(report) = command {
            if let Ok(mut seen) = self.seen.lock() {
                seen.push((report.subject, report.reason, report.room));
            }
            let _answered = report.done.send(Ok(()));
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// An empty composer says whether the message will be encrypted, as which
/// user it goes out and to which room, by identifiers that no other account
/// or room shares (D92).
#[gpui::test]
fn the_composers_hint_names_the_user_and_the_room(cx: &mut TestAppContext) {
    use kyubi_matrix::account::avatars::{Face, Profile};

    use super::Workspace;
    let (workspace, cx) = workspace(
        cx,
        Arc::new(Membered {
            acct: AcctId::new_random(),
            seen: Reports::default(),
        }),
    );
    workspace.update(cx, |ws, _| {
        let Some(model) = ws.accounts.get_mut(0) else {
            return;
        };
        model.own_profile = Some(Profile {
            display_name: Some("Ada".to_owned()),
            user_id: "@ada:example.org".to_owned(),
            face: Face::default(),
        });
        assert_eq!(
            Workspace::composer_hint(model, RoomKey(1)),
            "Send encrypted as @ada:example.org to #room:example.org"
        );
        if let Some(entry) = model.rooms.get_mut(0) {
            entry.encrypted = false;
            entry.address = "!id:example.org".to_owned();
        }
        assert_eq!(
            Workspace::composer_hint(model, RoomKey(1)),
            "Send unencrypted as @ada:example.org to !id:example.org"
        );
        let logged = format!("{:?} {:?}", model.rooms, model.own_profile);
        assert!(!logged.contains("example.org"), "{logged}");
    });
}

/// An account is drawn by its user ID as soon as its session is read, and
/// by its label while it is not; what the accessibility tree and snapshots
/// carry names it by its label alone (D96).
#[gpui::test]
fn an_account_is_drawn_by_its_user_id_and_labelled_without_it(cx: &mut TestAppContext) {
    use crate::accounts::{Reader, Text};
    let (workspace, cx) = workspace(
        cx,
        Arc::new(Membered {
            acct: AcctId::new_random(),
            seen: Reports::default(),
        }),
    );
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let titles = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel();
            Text::new(|reader| ws.title_for(reader, panel))
        })
    };
    let before = titles(cx);
    assert_eq!(before.drawn, "general - Account 1");
    assert_eq!(before.label, before.drawn);

    workspace.update(cx, |ws, cx| {
        let model = ws.accounts.get_mut(0).expect("the account");
        model.user_id = Some("@ada:example.org".to_owned());
        assert_eq!(model.shown_name(), "@ada:example.org");
        assert_eq!(model.name(Reader::Tree), "Account 1");
        cx.notify();
    });
    cx.run_until_parked();
    let after = titles(cx);
    assert_eq!(after.drawn, "general - @ada:example.org");
    assert_eq!(after.label, before.label);
    let snapshot = cx.update(|_, cx| format!("{:?}", workspace.read(cx).snapshot(cx)));
    assert!(!snapshot.contains("@ada"), "{snapshot}");
}

/// The member list room 1's actor sends: this account and another joined
/// member without a display name.
pub(super) fn members_two() -> kyubi_matrix::account::members::MembersEvent {
    use kyubi_matrix::account::members::{Member, MembersEvent, Membership, Power, Rest, Role};
    use kyubi_matrix::account::rows::UserKey;
    let joined = |user, display_name: Option<&str>, own| Member {
        user: UserKey(user),
        display_name: display_name.map(ToOwned::to_owned),
        user_id: format!("@user{user}:example.org"),
        own,
        membership: Membership::Joined,
        power: Power::Level(0),
        listed: false,
        role: Role::User,
        reason: None,
        face: kyubi_matrix::account::avatars::Face::default(),
    };
    MembersEvent::List {
        room: RoomKey(1),
        outcome: Ok(vec![joined(41, Some("Me"), true), joined(42, None, false)]),
        rest: Rest::Nothing,
        rights: None,
    }
}

/// `timeline::OpenMembers` opens the room's members view from its
/// timeline, through the panel's account: the members arrive from the
/// panel's actor by key, a member without a display name is said to have
/// none, and no user ID is in the model. `members::SelectNext` selects the
/// second member, and `reporting::ReportUser` there (the host's
/// `ReportSelectedSender`) opens the report dialog in the members panel,
/// which `report_dialog::Send` sends through the panel's account, naming
/// the member by key.
#[gpui::test]
fn the_members_view_lists_the_room_and_reports_a_member(cx: &mut TestAppContext) {
    use kyubi_feature_api::host::HostRequest;
    use kyubi_matrix::account::reporting::Subject;
    use kyubi_matrix::account::rows::UserKey;

    use super::members::actions as members;
    use super::reporting::actions as report;
    use crate::snapshot::MemberSnap;
    let seen = Reports::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Membered {
        acct: AcctId::new_random(),
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(members::OpenMembers);
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        ws.members_event(0, members_two(), cx);
    });
    cx.run_until_parked();
    let view = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Members {
                    state,
                    members,
                    selected,
                    report,
                    ..
                }) => Some((state, members, selected, report)),
                _ => None,
            }
        })
    };
    let (state, listed, selected, dialog) = view(cx).expect("the members view is focused");
    assert_eq!(state, "shown");
    assert_eq!(
        listed,
        [
            MemberSnap {
                user: 41,
                display_name: Some("Me".to_owned()),
                own: true,
                membership: "joined",
                power: Some(0),
                role: "user",
                marked: false,
            },
            MemberSnap {
                user: 42,
                display_name: None,
                own: false,
                membership: "joined",
                power: Some(0),
                role: "user",
                marked: false,
            },
        ]
    );
    assert_eq!((selected, dialog), (None, None));

    cx.dispatch_action(members::SelectNext);
    cx.dispatch_action(members::SelectNext);
    cx.run_until_parked();
    let (_, _, selected, _) = view(cx).expect("still the members view");
    assert_eq!(selected, Some(42), "the second member");

    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let opened = workspace.update_in(cx, |ws, window, cx| {
        ws.host_request(HostRequest::ReportSelectedSender, panel, window, cx)
    });
    opened.expect("the members view takes the report");
    cx.run_until_parked();
    let (_, _, _, dialog) = view(cx).expect("still the members view");
    assert_eq!(
        dialog.map(|d| (d.subject, d.row)),
        Some(("user", None)),
        "the dialog is the members view's"
    );
    workspace.update_in(cx, |ws, window, cx| {
        if let Some(input) = ws.reason_input(panel) {
            input.update(cx, |state, cx| state.set_value("harassment", window, cx));
        }
    });
    cx.dispatch_action(report::Send);
    cx.run_until_parked();
    let sent = seen.lock().map_or_else(|_| Vec::new(), |s| s.clone());
    assert_eq!(
        sent,
        [(
            Subject::Member(UserKey(42)),
            "harassment".to_owned(),
            RoomKey(1)
        )],
        "the selected member, by key, through the panel's account"
    );
}

/// The `send_as` confirmation of the focused thread panel in the snapshot:
/// what is waiting and the text that names the account; `None` while
/// nothing waits.
fn thread_waiting(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<(String, String)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Thread {
                send_as: Some(s), ..
            }) => Some((s.send.to_owned(), s.text)),
            _ => None,
        }
    })
}

/// While a reply waits behind a timeline panel's confirmation, a second
/// send that has to wait is refused (SA-15, D70): the status line says
/// why, the reply and its target stay behind the dialog, and the refused
/// reply keeps its own target. `send_as::Confirm` then sends the reply
/// that waited.
#[gpui::test]
fn a_send_while_a_reply_waits_is_refused_and_the_reply_stays(cx: &mut TestAppContext) {
    use kyubi_matrix::account::rows::RowKey;
    use kyubi_matrix::account::send_as::Target;

    let acct = AcctId::new_random();
    let sent = Sent::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Asking {
        acct,
        sent: Arc::clone(&sent),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let target = Target {
        acct,
        room: RoomKey(1),
    };
    let reply = |body: &str, row: u64| PendingSend::Text {
        body: body.into(),
        reply: Some(ReplyTo::of(row, target)),
    };
    let send = |cx: &mut VisualTestContext, pending: PendingSend| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.dispatch_send(panel, 0, RoomKey(1), pending, false, window, cx);
        });
        cx.run_until_parked();
    };

    send(cx, reply("first", 5));
    let (what, _) = waiting(&workspace, cx).expect("the reply waits");
    assert_eq!(what, "reply");

    // As the composer sends it: its target stays there meanwhile.
    workspace.update(cx, |ws, _| {
        let ui = ws.timeline_ui.entry(panel).or_default();
        ui.reply_to = Some(ReplyTo::of(6, target));
    });
    send(cx, reply("second", 6));
    let (status, waits, reply_to) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let ui = ws.timeline_ui.get(&panel);
        let waits = match ui.and_then(|u| u.send_confirm.as_ref()) {
            Some(PendingSend::Text {
                body,
                reply: Some(reply),
            }) => Some((body.clone(), reply.row)),
            _ => None,
        };
        let reply_to = ui.and_then(|u| u.reply_to.as_ref()).map(|reply| reply.row);
        (ws.status.clone(), waits, reply_to)
    });
    assert_eq!(status.as_deref(), Some(SEND_WAITS), "the reason");
    assert_eq!(
        waits,
        Some(("first".into(), RowKey(5))),
        "the reply that waited stays, with its target"
    );
    assert_eq!(
        reply_to,
        Some(RowKey(6)),
        "the refused reply keeps its target"
    );
    assert!(waiting(&workspace, cx).is_some(), "the dialog stays");

    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    assert_eq!(waiting(&workspace, cx), None, "answered");
    let sends = sent.lock().map_or_else(|_| Vec::new(), |s| s.clone());
    assert_eq!(
        sends,
        [
            ("first".to_owned(), None),
            ("second".to_owned(), None),
            ("first".to_owned(), Some(acct)),
        ],
        "the confirmation sends the reply that waited, and the refused one is not sent again"
    );
}

/// While a thread reply waits behind a thread panel's confirmation, a
/// second thread reply that has to wait is refused with the reason in the
/// status line, and so is a module's send, which the host answers with
/// `HostError::SendWaits` and does not keep (SA-15, D70). `send_as::Confirm`
/// then sends the reply that waited.
#[gpui::test]
fn a_send_while_a_thread_reply_waits_is_refused(cx: &mut TestAppContext) {
    use std::cell::Cell;
    use std::rc::Rc;

    use kyubi_feature_api::host::{HeldSend, HostError};
    use kyubi_matrix::account::threads::ThreadKey;

    let acct = AcctId::new_random();
    let sent = Sent::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Asking {
        acct,
        sent: Arc::clone(&sent),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    let thread = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let send = |cx: &mut VisualTestContext, body: &str| {
        let body = body.to_owned();
        workspace.update_in(cx, |ws, window, cx| {
            ws.dispatch_thread_send(thread, body.into(), false, window, cx);
        });
        cx.run_until_parked();
    };

    send(cx, "first");
    let (what, text) = thread_waiting(&workspace, cx).expect("the reply waits");
    assert_eq!(what, "thread_reply");
    assert!(text.contains("Account 1"), "{text}");

    send(cx, "second");
    let status = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert_eq!(status.as_deref(), Some(SEND_WAITS), "the reason");
    assert!(thread_waiting(&workspace, cx).is_some(), "the dialog stays");

    let resent = Rc::new(Cell::new(0_u32));
    let module = Rc::clone(&resent);
    let held = workspace.update_in(cx, |ws, window, cx| {
        let held = HeldSend {
            kind: "poll_response",
            resend: Box::new(move |_, _| module.set(module.get() + 1)),
        };
        ws.status = None;
        let answer = ws.hold_module_send(thread.raw(), held, window, cx);
        (answer, ws.status.clone())
    });
    assert_eq!(
        held,
        (Err(HostError::SendWaits), Some(SEND_WAITS.into())),
        "the module's send is refused, with the reason"
    );
    let (what, _) = thread_waiting(&workspace, cx).expect("still waits");
    assert_eq!(what, "thread_reply", "the reply still waits");

    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    assert_eq!(thread_waiting(&workspace, cx), None, "answered");
    assert_eq!(resent.get(), 0, "the refused module's send is never sent");
    let sends = sent.lock().map_or_else(|_| Vec::new(), |s| s.clone());
    assert_eq!(
        sends,
        [
            ("first".to_owned(), None),
            ("second".to_owned(), None),
            ("first".to_owned(), Some(acct)),
        ],
        "the confirmation sends the reply that waited"
    );
}

/// `spaces::Open` and `spaces::Join` on a browser's row do what the core's
/// `open_answer` and `join_answer` say (SH-15): a subspace goes to a
/// browser of its own (which this test build, without the spaces module,
/// refuses for that reason), a joined room opens its timeline through the
/// browser's account, a room the account has not joined asks to join, a
/// joined room is not joined again, and with no row nothing is done.
#[gpui::test]
fn open_and_join_do_what_the_core_answers(cx: &mut TestAppContext) {
    use kyubi_feature_api::host::{HostError, HostRequest};

    let keys = Keys::default();
    let room_of = |id: &str| keys.room(id.try_into().expect("a room ID"));
    let sub = room_of("!sub:example.org");
    let joined = room_of("!joined:example.org");
    let invited = room_of("!invited:example.org");
    let banned = room_of("!banned:example.org");
    let knocked = room_of("!knocked:example.org");
    let handle: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: Vec::new(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let child = |room, is_space, membership| SpaceChild {
        room,
        handle: SpaceRef::of(&keys, room).expect("an interned room"),
        face: kyubi_matrix::account::avatars::Face::default(),
        name: String::new(),
        topic: None,
        members: 1,
        join_rule: JoinRule::Public,
        is_space,
        membership,
        suggested: false,
    };
    let mut rows = eyeball_im::Vector::new();
    rows.push_back(child(sub, true, Membership::None));
    rows.push_back(child(joined, false, Membership::Joined));
    rows.push_back(child(invited, false, Membership::Invited));
    rows.push_back(child(banned, false, Membership::Banned));
    rows.push_back(child(knocked, false, Membership::Knocked));
    let browser = workspace.update_in(cx, |ws, window, cx| {
        ws.browsers.insert(
            900,
            BrowserUi {
                account: 0,
                space: 901,
                room: None,
                handle: None,
                name: "team".to_owned(),
                rows,
                paging: Paging::Idle { end: true },
                waiting: 0,
                selection: 0,
                confirm: None,
                preview: None,
                leave: None,
                edit: None,
                expanded: Vec::new(),
            },
        );
        let facts = PanelFacts {
            context: ContextKey::new(900),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(1)),
            per_room: true,
        };
        let from = ws.layout.focused_panel();
        ws.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        ws.layout.focused_panel().raw()
    });
    cx.run_until_parked();
    // Each request on the row at `selection`: its answer, the status line,
    // the room the browser asks to join, and what the focused panel shows.
    let ask = |cx: &mut VisualTestContext, request: HostRequest, selection: usize| {
        let answer = workspace.update_in(cx, |ws, window, cx| {
            if let Some(ui) = ws.browsers.get_mut(&900) {
                ui.selection = selection;
                ui.confirm = None;
            }
            ws.host_request(request, browser, window, cx)
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            (
                answer,
                ws.status.as_deref().map(str::to_owned),
                ws.browsers.get(&900).and_then(|ui| ui.confirm),
                ws.panel_kind(ws.layout.focused_panel()),
            )
        })
    };
    let in_browser = PanelKind::SpaceBrowser(900);

    assert_eq!(
        ask(cx, HostRequest::OpenSpaceChild, 0),
        (
            Err(HostError::NotHere),
            Some("Refused: the spaces module is not in this build".to_owned()),
            None,
            in_browser,
        ),
        "a subspace goes to a browser of its own"
    );
    assert_eq!(
        ask(cx, HostRequest::OpenSpaceChild, 2),
        (Ok(()), None, Some(invited), in_browser),
        "a room not joined asks to join"
    );
    assert_eq!(
        ask(cx, HostRequest::JoinSpaceChild, 1),
        (
            Err(HostError::NotHere),
            Some("Refused: the account has joined it already".to_owned()),
            None,
            in_browser,
        ),
        "a joined room is not joined again"
    );
    assert_eq!(
        ask(cx, HostRequest::JoinSpaceChild, 2),
        (Ok(()), None, Some(invited), in_browser),
        "a room not joined asks to join"
    );
    assert_eq!(
        ask(cx, HostRequest::JoinSpaceChild, 3),
        (
            Ok(()),
            Some("Refused: this account is banned from the room".to_owned()),
            None,
            in_browser,
        ),
        "a banned account joins nothing"
    );

    let kept = workspace.update(cx, |ws, _| {
        ws.browsers
            .get_mut(&900)
            .map(|ui| std::mem::take(&mut ui.rows))
    });
    for request in [HostRequest::OpenSpaceChild, HostRequest::JoinSpaceChild] {
        assert_eq!(
            ask(cx, request, 0),
            (
                Err(HostError::NothingSelected),
                Some("Refused: select a room first".to_owned()),
                None,
                in_browser,
            ),
            "with no row, nothing is done"
        );
    }
    workspace.update(cx, |ws, _| {
        if let (Some(ui), Some(rows)) = (ws.browsers.get_mut(&900), kept) {
            ui.rows = rows;
        }
    });

    // Last, as the timeline takes the focus from the browser.
    assert_eq!(
        ask(cx, HostRequest::OpenSpaceChild, 1),
        (Ok(()), None, None, PanelKind::Timeline(0, joined)),
        "a joined room opens its timeline through the browser's account"
    );
    assert_eq!(
        ask(cx, HostRequest::JoinSpaceChild, 4),
        (Ok(()), None, None, PanelKind::Timeline(0, knocked)),
        "a request that waits is shown, not sent again"
    );
}

/// Asking to join a room, and the requests of others
/// (`view_tests/knocking.rs`, D740 to D742).
mod invited;
mod knocking;

/// The members view's own tests (`view_tests/members.rs`).
mod members;

/// The question before people are acted on, and the Manage view
/// (`view_tests/moderation.rs`).
mod moderation;

/// The navigator's tree, filter and reveal, the avatars and the member
/// sidebar (`view_tests/navigator.rs`).
pub(super) mod navigator;

/// The navigator that shows the open room by itself, and the selection that
/// stays on its room (`navigator.rs`).
mod follow;
mod latest_tips;
mod space_rows;

/// Identity colours: each element's switch, the focused panel's border,
/// round avatars and the rails' choices without a ring, and an account's
/// colours in every order of its facts (`view_tests/identity.rs`, D116,
/// D117, D127).
mod identity;

/// Changes of the room in a timeline (`view_tests/changes.rs`, D1030,
/// D1031).
mod changes;

/// What those lines name: their colours, and what a press opens
/// (`view_tests/change_lines.rs`, D1406 to D1408).
mod change_lines;

/// Somebody's changed identity, said over the composer
/// (`view_tests/changed_identity.rs`, D870, D871).
mod changed_identity;

/// The link opener's tests (`view_tests/links.rs`).
mod links;

/// The panel at a link, which asks for a browser
/// (`view_tests/link_panel.rs`, D900).
mod link_panel;

/// The question about a long message, and `/paste`
/// (`view_tests/long_messages.rs`, D670).
mod long_messages;

/// Links to a setting (`view_tests/setting_links.rs`, D710).
mod setting_links;

/// What a link names (`view_tests/link_tips.rs`, D713).
mod link_tips;

/// What is marked by what is on screen and what was used last: docks'
/// buttons, dimmed panels, the keys' row, fields and the way back
/// (`view_tests/marks.rs`, D491, D493 to D495).
mod marks;

/// Addresses, actions and emoji alone in a message
/// (`view_tests/message_text.rs`, D266).
mod message_text;

/// A read-only room's notice and the question before a paste as another
/// account (`view_tests/wrong_account.rs`, D350, D351).
mod wrong_account;

/// The same question, tested from D351 alone: every paste, and every way a
/// paste or a copy is made (`view_tests/wrong_account_pastes.rs`).
mod wrong_account_pastes;

/// Links, spoilers and `details` in thread and event panels
/// (`view_tests/panel_links.rs`).
mod panel_links;

/// What the status line says of a copy that was made, refused or never
/// answered for (`view_tests/copies.rs`).
mod action_answers;
mod copies;

/// A row's rich text: the background parse and the spoilers
/// (`view_tests/rich.rs`).
pub(super) mod rich;

/// Pasting formatted text into a composer (D1331).
mod rich_paste;

/// The previews of images in messages (`view_tests/previews.rs`, D190).
mod previews;

/// Drawings in messages (`view_tests/drawings.rs`, D932, D933).
mod drawings;

/// Saving a message's file, and the media viewer (D300, D301).
mod media;
mod player;
/// Text files on their cards and in the media viewer (D570, D571).
pub(super) mod text_files;

/// What the files of messages give away (D580 to D582).
mod file_facts;

/// Animated pictures as they play (`view_tests/motions.rs`, D750).
mod motions;

/// Files pasted, dropped and reviewed (`view_tests/attaching.rs`).
mod attaching;

/// The source panel, and a fallback row's formatted text
/// (`view_tests/source.rs`).
mod source;

/// The source panel's scrolling, a fallback row's spoilers, and a thread
/// panel's parse of a fallback row (`view_tests/module_ui.rs`).
mod module_ui;

/// The label data: a row's time and a room entry's badge
/// (`view_tests/labels.rs`).
mod labels;

/// The space browser's nested rows, offer and room picker
/// (`view_tests/spaces.rs`).
mod spaces;

/// The thread panel's list, moves and held reply, and the receipts the
/// workspace hands out (`view_tests/threads.rs`).
mod threads;

/// The members or the threads at a timeline's side (`room_sidebar.rs`).
mod room_sidebar;

/// Reactions to a thread's messages (`thread_reactions.rs`).
mod thread_paging;
mod thread_reactions;

/// The event panel's "in thread" link, reopening, pool marks and paging
/// (`view_tests/focused.rs`).
mod focused;

/// Answers that open something and come once the user is elsewhere
/// (`view_tests/late_answers.rs`).
mod late_answers;

/// The Labs view (`view_tests/features.rs`).
pub(super) mod features;

/// What is left of a feature module that is not active.
mod switches;

/// The fetching of old messages among the tasks
/// (`view_tests/fetching.rs`, D683).
mod fetching;
/// The inbox (`view_tests/inbox.rs`, D430).
mod inbox;
mod tasks;
mod uploads;
mod watched;

/// The 2D profile network map (`view_tests/network_map.rs`, D1070).
mod network_map;
mod network_map_controls;
mod network_map_filter;
mod network_members;
/// The privacy dashboard (`view_tests/privacy.rs`, D590 to D593).
mod privacy;

/// The log viewer: its filter, copies, revealed values and session filter
/// (`view_tests/log_view.rs`, D108).
mod log_view;
/// The new-tab panel and what the split keys open (`view_tests/new_tab.rs`).
mod new_tab;
mod settings;
/// The status bar (`view_tests/status_bar.rs`, D420).
mod status_bar;

/// The rails being arranged (`view_tests/rails.rs`, D940, D941).
mod rails;
/// What notifies of messages on screen (`view_tests/sight.rs`, D508).
mod sight;

/// A space's own room order (`view_tests/space_order.rs`, D450).
mod space_order;

/// The person view (`view_tests/person.rs`, D440).
pub(super) mod person;

/// What it takes from the profile's other accounts
/// (`view_tests/shared_rooms.rs`, D442, D443).
mod shared_rooms;

/// Blocking one device of a person.
mod device_blocks;

/// The search view and the room info view.
mod search;
mod search_history;

/// A room's topic: its card, its formatting and its field
/// (`view_tests/topics.rs`, D950).
mod topics;

/// The quick switcher (`view_tests/switcher.rs`, D370).
mod switcher;

/// The absolute selects of pinned-events entries and event panel rows
/// (`view_tests/selects.rs`).
mod selects;

/// A timeline built again keeps its place, and hint mode reads the focused
/// panel's alphabet (`view_tests/rebuild.rs`).
mod rebuild;

/// The composer's key bindings over gpui-base's input, and what GPUI does
/// with an unmatched pending sequence in a text input, Q44 and Q109
/// (`view_tests/composer.rs`).
mod composer;

/// How a timeline panel looks: hover, width, selection, a second panel on a
/// room, the composer and the room avatars on tabs
/// (`view_tests/timeline_look.rs`).
mod timeline_look;

/// A timeline row's notes as icons before its time, the time last in
/// every row kind (D138) (`view_tests/row_notes.rs`).
pub(super) mod row_notes;

/// Forwarding a message to another room (D252) (`view_tests/forward.rs`).
mod forward;

/// Forwarding a message to several rooms (D235).
mod forward_several;

/// Editing and deleting messages from a timeline and a thread panel (D250)
/// (`view_tests/message_edit.rs`).
mod message_edit;

/// One draft per room or thread, in every panel and across restarts (D412)
/// (`view_tests/drafts.rs`).
mod drafts;

/// The buttons of bots under their messages (`buttons.rs`, `button_form.rs`).
mod bot_buttons;
/// The commands of a room's bots (`bot_commands.rs`, `to_bot.rs`).
mod bot_commands;
/// The tag of a bot and what is said while it prepares a reply
/// (`bot_marks.rs`, `typing.rs`).
mod bot_marks;

/// The message a reply answers, over the composer (`answered.rs`, D1251).
mod answered;
/// The bell on a reply (`reply_bell.rs`, D695).
mod reply_bell;

/// The slash commands (`slash.rs`, `room_commands.rs`, `command_line.rs`).
pub(super) mod commands;
/// The completion menu and the emoji picker, with a fake account that says
/// whom it may mention (`view_tests/completion.rs`).
mod completion;

/// Custom emoji and stickers (`custom_emoji.rs`, `stickers.rs`).
mod custom_emoji;

/// The people who have read up to a row, at its end (D185), and those who
/// type, above the composer (D186) (`view_tests/readers.rs`).
mod readers;
mod require_tor;

/// What the announcer says of a failed send and of a lost Tor connection
/// (`view_tests/announcements.rs`).
mod announcements;

/// The rows on screen as the timeline's list drew them, and when the
/// panels step the paging watch (`view_tests/paging.rs`).
mod paging;

/// The turns several accounts' requests for older rows take
/// (`view_tests/page_turns.rs`).
mod outages;
mod page_turns;

/// How the wheel and a jump to a message glide (`view_tests/smooth.rs`).
mod smooth;

// The messages that replies answer (`quotes.rs`), in their own file.
mod quotes;

// Asking the key backup for a message's key (`key_lookup.rs`).
mod key_lookup;

/// Sending to several rooms: the picker, the question, the run and what a
/// failed send leaves (`view_tests/broadcast.rs`).
mod broadcast;

/// Reading a room before joining it (`room_preview.rs`).
mod room_preview;
/// Emoji typed in the fields.
mod typed_emoji;

/// Opening at the first unread message, and the ways through a room (`reading.rs`).
mod reading;

/// Vim's modes in the composers (`view_tests/vim.rs`).
mod vim;

/// Selecting several members, by mouse and by key (`view_tests/ticks.rs`).
mod ticks;

/// Selecting several messages and acting on them
/// (`view_tests/several_messages.rs`, D1011).
mod several_messages;

/// Acting on a thread's messages as on a room's
/// (`view_tests/thread_messages.rs`, D1436 to D1438).
mod thread_messages;

/// What leads into the composer and out of it in the `standard` preset
/// (`into_composer.rs`).
mod standard;

/// Selecting rooms and spaces in the navigator, and leaving several.
mod nav_ticks;

/// A feature module the slash-command test registers, which no build
/// links: `/probe <n>` dispatches `kyubi_probe::Probe`, whose handler
/// records where it ran and what the view host says of the panel's place.
mod probe {
    use std::cell::RefCell;

    use gpui::{App, Window};
    use kyubi_core::command::Follows;
    use kyubi_core::egress::Transport;
    use kyubi_feature_api::actions::{ActionCx, ActionRegistry, PaletteEntry};
    use kyubi_feature_api::command_line::Parsed;
    use kyubi_feature_api::composer::{ArgError, CommandSpec, SlashCommand};
    use kyubi_feature_api::gate::{
        DestinationClass, EgressNeed, Gate, Maturity, ServerRequirement, TransportNeeds,
    };
    use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo};
    use kyubi_matrix::account::rows::{RoomKey, RowKey};
    use kyubi_matrix::account::threads::ThreadKey;

    pub(super) const ID: ModuleId = ModuleId::new("kyubi_probe");

    /// Record where the probe ran.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain values"
    )]
    #[action(namespace = kyubi_probe)]
    pub(super) struct Probe {
        pub(super) n: u64,
    }

    /// Where a probe ran: the panel, its room, the view host's selection and
    /// thread for it, and the probe's number.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) struct Probed {
        pub(super) panel: u64,
        pub(super) room: Option<RoomKey>,
        pub(super) selected: Option<RowKey>,
        pub(super) thread: Option<ThreadKey>,
        pub(super) n: u64,
    }

    thread_local! {
        /// Every probe that ran on this test's thread.
        pub(super) static PROBED: RefCell<Vec<Probed>> = const { RefCell::new(Vec::new()) };
    }

    fn parse(given: &Parsed) -> Result<Box<dyn gpui::Action>, ArgError> {
        given
            .rest
            .text
            .trim()
            .parse()
            .map(|n| Box::new(Probe { n }) as Box<dyn gpui::Action>)
            .map_err(|_unparsed| ArgError("a number is needed"))
    }

    static COMMANDS: [SlashCommand; 1] = [SlashCommand {
        spec: CommandSpec {
            name: "probe",
            summary: "Record where the probe ran",
            follows: Follows::Message { needed: true },
            rest: "<n>",
            ..CommandSpec::PLAIN
        },
        keeps_draft: false,
        parse,
    }];

    static INFO: ModuleInfo = ModuleInfo {
        title: "Probe",
        description: "A module the slash-command test registers.",
        mscs: &[],
        docs: "adding-a-module",
    };

    static GATE: Gate = Gate {
        maturity: Maturity::Accepted,
        server: ServerRequirement::ClientOnly { stable_since: None },
        capability: None,
        transport: TransportNeeds::HttpOnly,
        egress: &[EgressNeed {
            destination: DestinationClass::Homeserver,
            transport: Transport::Tcp,
            switch: None,
        }],
        room: None,
    };

    /// The module.
    pub(super) struct ProbeModule;

    impl FeatureModule for ProbeModule {
        fn id(&self) -> ModuleId {
            ID
        }

        fn info(&self) -> &ModuleInfo {
            &INFO
        }

        fn gate(&self) -> &Gate {
            &GATE
        }

        fn actions(&self, reg: &mut ActionRegistry) {
            reg.register::<Probe>(
                PaletteEntry {
                    title: "Probe",
                    description: "Record where the probe ran",
                    category: "Test",
                    when: "Timeline || ThreadPanel",
                },
                |action: &Probe, cx: &ActionCx, window: &mut Window, app: &mut App| {
                    let place = kyubi_feature_api::host::place(cx, window, app).unwrap_or_default();
                    PROBED.with(|p| {
                        p.borrow_mut().push(Probed {
                            panel: cx.panel,
                            room: cx.room,
                            selected: place.selected,
                            thread: place.thread,
                            n: action.n,
                        });
                    });
                },
            );
        }

        fn composer_commands(&self) -> &'static [SlashCommand] {
            &COMMANDS
        }
    }

    pub(super) static PROBE_MODULE: ProbeModule = ProbeModule;
}

/// What a fake actor saw of each message and thread reply: its body, and
/// the thread for a reply.
type Bodies = Arc<Mutex<Vec<(String, Option<kyubi_matrix::account::threads::ThreadKey>)>>>;

/// An actor that queues every message and thread reply, recording each.
struct Queuing {
    acct: AcctId,
    bodies: Bodies,
}

impl AccountHandle for Queuing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::SendText { body, done, .. } => {
                if let Ok(mut bodies) = self.bodies.lock() {
                    bodies.push((body.text, None));
                }
                let _answered = done.send(Ok(()));
            }
            Command::Threads(ThreadCommand::Send {
                body, thread, done, ..
            }) => {
                if let Ok(mut bodies) = self.bodies.lock() {
                    bodies.push((body.text, Some(thread)));
                }
                let _answered = done.send(Ok(()));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A slash command typed in either composer runs and is never sent
/// (`slash.rs`): `/probe <n>` in a timeline panel's composer and in a
/// thread panel's dispatches the module's action from the composer, which
/// reaches the handler on the panel around it with the panel's room, and
/// the view host's place gives the timeline's selected row and the thread
/// panel's thread; the draft is cleared. Bad arguments, an unknown name
/// and a module inactive in the room are refused in the status line and
/// keep the draft. An escaped draft (`//`) is sent from its second byte,
/// and the queued message clears it.
#[gpui::test]
fn a_slash_command_runs_from_either_composer(cx: &mut TestAppContext) {
    use kyubi_core::gate::{GateReason, Resolution, ServerTier};
    use kyubi_feature_api::FeatureModule;
    use kyubi_feature_api::registry::Modules;
    use kyubi_matrix::account::rows::RowKey;
    use kyubi_matrix::account::threads::ThreadKey;

    use self::probe::{PROBE_MODULE, PROBED, Probed};

    cx.update(|cx| {
        crate::features::install(
            Modules::freeze([&PROBE_MODULE as &'static dyn FeatureModule]),
            cx,
        );
    });
    let bodies = Bodies::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Queuing {
        acct: AcctId::new_random(),
        bodies: Arc::clone(&bodies),
    });
    let (workspace, cx) = workspace(cx, handle);
    let resolve = |cx: &mut VisualTestContext, active: bool| {
        let resolution = Resolution {
            active,
            tier: ServerTier::Unstable,
            reason: if active {
                GateReason::Active(ServerTier::Unstable)
            } else {
                GateReason::Flag
            },
        };
        workspace.update(cx, |ws, cx| {
            ws.features
                .set_room_resolutions(0, RoomKey(1), vec![(probe::ID, resolution)]);
            cx.notify();
        });
        cx.run_until_parked();
    };
    // The room's resolutions are set once a panel shows it: the gate drops
    // those of a room no panel shows (GT-14).
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    resolve(cx, true);
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(timeline.raw()).or_default().selected = Some(RowKey(5));
    });
    // Sends `text` from the composer of `panel` (a thread panel's when
    // `thread`); gives back the draft left, the status line, and the
    // probes that ran.
    let send = |cx: &mut VisualTestContext, panel: super::PanelId, thread: bool, text: &str| {
        workspace.update(cx, |ws, _| ws.status = None);
        type_and_send(&workspace, cx, panel, thread, text);
        let status = cx.update(|_, cx| workspace.read(cx).status.as_deref().map(str::to_owned));
        (
            draft(&workspace, cx, panel, thread),
            status,
            PROBED.with(|p| p.borrow_mut().drain(..).collect::<Vec<_>>()),
        )
    };

    assert_eq!(
        send(cx, timeline, false, "/probe 4"),
        (
            String::new(),
            None,
            vec![Probed {
                panel: timeline.raw(),
                room: Some(RoomKey(1)),
                selected: Some(RowKey(5)),
                thread: None,
                n: 4,
            }]
        ),
        "the timeline's command runs on its panel and clears the draft"
    );
    assert_eq!(
        send(cx, timeline, false, "/probe four"),
        (
            "/probe four".to_owned(),
            Some("Refused: /probe: a number is needed".to_owned()),
            Vec::new()
        ),
        "bad arguments keep the draft"
    );
    assert_eq!(
        send(cx, timeline, false, "//probe 4"),
        (String::new(), None, Vec::new()),
        "an escaped draft is sent, and the queued message clears it"
    );

    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(timeline, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    let thread = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    assert!(
        cx.update(|_, cx| matches!(workspace.read(cx).panel_kind(thread), PanelKind::Thread(..))),
        "the thread panel is focused"
    );
    assert_eq!(
        send(cx, thread, true, "/probe 6"),
        (
            String::new(),
            None,
            vec![Probed {
                panel: thread.raw(),
                room: Some(RoomKey(1)),
                selected: None,
                thread: Some(ThreadKey(7)),
                n: 6,
            }]
        ),
        "the thread composer asks the split, and the command runs on the thread panel"
    );
    assert_eq!(
        send(cx, thread, true, "/nope"),
        (
            "/nope".to_owned(),
            Some(
                "Refused: there is no command /nope. Start with // to send a message that begins \
                 with a slash"
                    .to_owned()
            ),
            Vec::new()
        ),
        "an unknown name keeps the draft"
    );
    assert_eq!(
        send(cx, thread, true, "//hi"),
        (String::new(), None, Vec::new()),
        "an escaped thread reply is sent, and the queued reply clears it"
    );

    resolve(cx, false);
    assert_eq!(
        send(cx, thread, true, "/probe 1"),
        (
            "/probe 1".to_owned(),
            Some("/probe is not available in this room".to_owned()),
            Vec::new()
        ),
        "an inactive module's command is not run"
    );

    let sent = bodies.lock().map_or_else(|_| Vec::new(), |b| b.clone());
    assert_eq!(
        sent,
        [
            ("/probe 4".to_owned(), None),
            ("/hi".to_owned(), Some(ThreadKey(7))),
        ],
        "only the escaped drafts were sent, each from its second byte"
    );
}

/// What a fake actor saw of each pin, unpin and report: what it was, the
/// row or what the report named, and whether it carried the user's
/// confirmation for a pooled row.
#[derive(Clone, Debug, PartialEq)]
enum RowCommand {
    Pin(u64, bool),
    PinAll(Vec<u64>, bool),
    Unpin(u64, bool),
    Report(kyubi_matrix::account::reporting::Subject, bool),
}

/// An actor that takes every pin, unpin and report, recording each.
struct RowActing {
    acct: AcctId,
    seen: Arc<Mutex<Vec<RowCommand>>>,
}

impl AccountHandle for RowActing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        use kyubi_matrix::account::pins::{PinChange, PinCommand};
        let seen = match command {
            Command::Pins(PinCommand::Pin {
                rows,
                confirmed,
                done,
                ..
            }) => {
                let _answered = done.send(Ok(PinChange::Changed));
                match rows.as_slice() {
                    [row] => RowCommand::Pin(row.0, confirmed),
                    _ => RowCommand::PinAll(rows.iter().map(|row| row.0).collect(), confirmed),
                }
            }
            Command::Pins(PinCommand::Unpin {
                rows,
                confirmed,
                done,
                ..
            }) => {
                let _answered = done.send(Ok(PinChange::Changed));
                RowCommand::Unpin(rows.first().expect("a row is unpinned").0, confirmed)
            }
            Command::Report(report) => {
                let _answered = report.done.send(Ok(()));
                RowCommand::Report(report.subject, report.confirmed)
            }
            _ => return Ok(()),
        };
        if let Ok(mut all) = self.seen.lock() {
            all.push(seen);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// `pins::Pin`, `pins::Unpin` and `reporting::ReportEvent` (the modules'
/// `PinSelected`, `UnpinSelected` and `ReportSelectedEvent` requests) on a
/// row the key pool shows from another account's keys ask first through
/// the timeline panel's pooled-row confirmation (KS-24, D56): the actor is
/// asked nothing until `pooled_row::Continue`, and then the pin, the unpin
/// and the report each carry the confirmation, the report once its dialog
/// is sent. The same actions on the account's own row go out at once
/// without it, and an entry of the shown pinned-events list unpins without
/// the question. Each pin and unpin is told as a notice.
#[gpui::test]
fn pin_unpin_and_report_on_a_pooled_row_ask_first(cx: &mut TestAppContext) {
    use kyubi_feature_api::host::HostRequest;
    use kyubi_matrix::account::reporting::Subject;
    use kyubi_matrix::account::rows::{RowKey, RowPool};

    use super::reporting::actions as report;
    use crate::accounts::pooled_row;

    let seen: Arc<Mutex<Vec<RowCommand>>> = Arc::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(RowActing {
        acct: AcctId::new_random(),
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    let panel = workspace.update_in(cx, |ws, window, cx| {
        let mut pooled = message_row(1, false);
        pooled.pool = Some(RowPool::Shown {
            by: AcctId::new_random(),
            room: RoomKey(1),
            shield: kyubi_matrix::account::rows::Shield::None,
        });
        if let Some(model) = ws.accounts.get_mut(0) {
            model.timelines.insert(
                RoomKey(1),
                [pooled, message_row(2, false)].into_iter().collect(),
            );
        }
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        ws.layout.focused_panel().raw()
    });
    cx.run_until_parked();
    let taken = || {
        seen.lock()
            .map_or_else(|_| Vec::new(), |mut s| s.drain(..).collect::<Vec<_>>())
    };
    // `request` on row `row`: the panel's confirmation it shows, if any.
    let ask = |cx: &mut VisualTestContext, request: HostRequest, row: u64| {
        let answer = workspace.update_in(cx, |ws, window, cx| {
            ws.notice = None;
            ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(row));
            ws.host_request(request, panel, window, cx)
        });
        answer.expect("the request is taken");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Timeline { confirm, .. }) => confirm.map(|c| (c.action, c.row)),
                _ => None,
            }
        })
    };
    let notice = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).notice.as_deref().map(str::to_owned))
    };

    assert_eq!(
        ask(cx, HostRequest::PinSelected, 1),
        Some(("pin", 1)),
        "a pin on a pooled row asks"
    );
    assert!(taken().is_empty(), "nothing pinned yet");
    cx.dispatch_action(pooled_row::Continue);
    cx.run_until_parked();
    assert_eq!(taken(), [RowCommand::Pin(1, true)]);
    assert_eq!(notice(cx).as_deref(), Some("Pinned"));

    assert_eq!(
        ask(cx, HostRequest::UnpinSelected, 1),
        Some(("unpin", 1)),
        "an unpin of a pooled row asks"
    );
    assert!(taken().is_empty(), "nothing unpinned yet");
    cx.dispatch_action(pooled_row::Continue);
    cx.run_until_parked();
    assert_eq!(taken(), [RowCommand::Unpin(1, true)]);
    assert_eq!(notice(cx).as_deref(), Some("Unpinned"));

    assert_eq!(
        ask(cx, HostRequest::PinSelected, 2),
        None,
        "the account's own row does not ask"
    );
    assert_eq!(taken(), [RowCommand::Pin(2, false)]);
    assert_eq!(notice(cx).as_deref(), Some("Pinned"));

    workspace.update(cx, |ws, _| {
        ws.show_pinned_list(
            panel,
            0,
            RoomKey(1),
            vec![message_row(900, true)],
            Some(RowKey(900)),
        );
    });
    assert_eq!(
        ask(cx, HostRequest::UnpinSelected, 1),
        None,
        "the list's selected entry is unpinned without the question"
    );
    assert_eq!(taken(), [RowCommand::Unpin(900, false)]);
    assert_eq!(notice(cx).as_deref(), Some("Unpinned"));

    assert_eq!(
        ask(cx, HostRequest::ReportSelectedEvent, 1),
        Some(("report", 1)),
        "a report of a pooled row asks before its dialog opens"
    );
    let dialog =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).report_snap(panel, cx));
    assert_eq!(dialog(cx), None, "no dialog yet");
    cx.dispatch_action(pooled_row::Continue);
    cx.run_until_parked();
    assert!(dialog(cx).is_some(), "the dialog opened");
    assert!(
        taken().is_empty(),
        "nothing reported before the dialog is sent"
    );
    cx.dispatch_action(report::Send);
    cx.run_until_parked();
    assert_eq!(
        taken(),
        [RowCommand::Report(Subject::Event(RowKey(1)), true)],
        "the report carries the confirmation"
    );
}

/// Types `text` into the composer of `panel`, a thread panel's when
/// `thread`, focuses it and sends it with `composer::Send`.
fn type_and_send(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: super::PanelId,
    thread: bool,
    text: &str,
) {
    use gpui::Focusable as _;
    let text = text.to_owned();
    workspace.update_in(cx, |ws, window, cx| {
        let composer = if thread {
            ws.thread_composer(panel)
        } else {
            ws.composers.get(&panel.raw()).cloned()
        };
        let composer = composer.expect("a composer");
        composer.update(cx, |state, cx| state.set_value(text, window, cx));
        let focus = composer.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(crate::accounts::composer::Send::default());
    cx.run_until_parked();
}

/// The text in the composer of `panel`, a thread panel's when `thread`.
fn draft(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: super::PanelId,
    thread: bool,
) -> String {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let composer = if thread {
            ws.thread_composer(panel)
        } else {
            ws.composers.get(&panel.raw()).cloned()
        };
        composer.map_or_else(String::new, |c| c.read(cx).value().to_string())
    })
}

/// A reply typed in a timeline panel's composer that the actor asks about
/// waits behind the dialog with its draft still in the composer;
/// `send_as::Cancel` drops it and sets its reply target again, and the
/// draft stays; sent again and confirmed, it goes out confirmed for the
/// panel's account and the queued reply clears the draft. A thread panel's
/// reply does the same behind the thread panel's own dialog.
#[gpui::test]
fn the_send_as_dialog_keeps_the_draft_and_the_reply_target(cx: &mut TestAppContext) {
    use kyubi_matrix::account::rows::RowKey;
    use kyubi_matrix::account::send_as::Target;
    use kyubi_matrix::account::threads::ThreadKey;

    let acct = AcctId::new_random();
    let sent = Sent::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Asking {
        acct,
        sent: Arc::clone(&sent),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let timeline = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let target = Target {
        acct,
        room: RoomKey(1),
    };
    let reply_to = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .timeline_ui
                .get(&timeline.raw())
                .and_then(|u| u.reply_to.as_ref())
                .map(|reply| reply.row)
        })
    };
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(timeline.raw()).or_default().reply_to = Some(ReplyTo::of(5, target));
    });

    type_and_send(&workspace, cx, timeline, false, "hello");
    let (what, _) = waiting(&workspace, cx).expect("the reply waits");
    assert_eq!(what, "reply");
    assert_eq!(
        draft(&workspace, cx, timeline, false),
        "hello",
        "the draft stays"
    );
    assert_eq!(reply_to(cx), Some(RowKey(5)), "with what it answers");

    cx.dispatch_action(send_as::Cancel);
    cx.run_until_parked();
    assert_eq!(waiting(&workspace, cx), None, "dropped");
    assert_eq!(
        draft(&workspace, cx, timeline, false),
        "hello",
        "the draft stays"
    );
    assert_eq!(reply_to(cx), Some(RowKey(5)), "the reply's target stays");

    type_and_send(&workspace, cx, timeline, false, "hello");
    assert!(waiting(&workspace, cx).is_some(), "asked again");
    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    assert_eq!(waiting(&workspace, cx), None, "answered");
    assert_eq!(
        draft(&workspace, cx, timeline, false),
        "",
        "the queued reply clears the draft"
    );
    assert_eq!(reply_to(cx), None, "the target went with the reply");

    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(timeline, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    let thread = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    type_and_send(&workspace, cx, thread, true, "in the thread");
    let (what, text) = thread_waiting(&workspace, cx).expect("the thread reply waits");
    assert_eq!(what, "thread_reply");
    assert!(text.contains("Account 1"), "{text}");
    assert_eq!(draft(&workspace, cx, thread, true), "in the thread");
    cx.dispatch_action(send_as::Cancel);
    cx.run_until_parked();
    assert_eq!(thread_waiting(&workspace, cx), None, "dropped");
    assert_eq!(
        draft(&workspace, cx, thread, true),
        "in the thread",
        "the draft stays"
    );

    type_and_send(&workspace, cx, thread, true, "in the thread");
    assert!(thread_waiting(&workspace, cx).is_some(), "asked again");
    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    assert_eq!(thread_waiting(&workspace, cx), None, "answered");
    assert_eq!(
        draft(&workspace, cx, thread, true),
        "",
        "the queued thread reply clears the draft"
    );

    let sends = sent.lock().map_or_else(|_| Vec::new(), |s| s.clone());
    let unconfirmed = |body: &str| (body.to_owned(), None);
    assert_eq!(
        sends,
        [
            unconfirmed("hello"),
            unconfirmed("hello"),
            ("hello".to_owned(), Some(acct)),
            unconfirmed("in the thread"),
            unconfirmed("in the thread"),
            ("in the thread".to_owned(), Some(acct)),
        ],
        "each confirmed send names the panel's account; the cancelled ones are not sent again"
    );
}

/// Sends `diffs` of room 1's timeline through account 0's mirror and the
/// lists of the panels that show it, as one batch from the actor would.
pub(super) fn feed(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    diffs: Vec<VectorDiff<kyubi_matrix::account::rows::TimelineRow>>,
) {
    workspace.update(cx, |ws, cx| {
        let batch = ws
            .accounts
            .get_mut(0)
            .map(|m| m.apply_timeline(RoomKey(1), diffs, &[]));
        if let Some(batch) = batch {
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
        }
    });
    cx.run_until_parked();
}

/// How a fake actor answers one request for older rows.
type Answer = Box<dyn FnOnce(kyubi_matrix::account::actor::PageAnswer) + Send>;

/// The requests for older rows a fake actor holds, unanswered, by room.
type Pages = Arc<Mutex<Vec<(RoomKey, Answer)>>>;

/// An actor that holds every request for older rows for the test to
/// answer, and counts the timelines it is asked to open.
struct PageHolding {
    acct: AcctId,
    pages: Pages,
    opened: Arc<Mutex<usize>>,
}

impl AccountHandle for PageHolding {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Paginate { room, done }
            | Command::Threads(ThreadCommand::Page { room, done, .. }) => {
                let answer: Answer = Box::new(move |outcome| {
                    let _answered = done.send(outcome);
                });
                if let Ok(mut pages) = self.pages.lock() {
                    pages.push((room, answer));
                }
            }
            Command::OpenTimeline { .. } => {
                if let Ok(mut opened) = self.opened.lock() {
                    *opened += 1;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A workspace with one account of a [`PageHolding`] actor and room 1's
/// timeline open and focused, with message rows `keys` from one reset.
fn paging_timeline(
    cx: &mut TestAppContext,
    keys: std::ops::RangeInclusive<u64>,
) -> (
    Entity<Workspace>,
    &mut VisualTestContext,
    u64,
    Pages,
    Arc<Mutex<usize>>,
) {
    let pages = Pages::default();
    let opened = Arc::new(Mutex::new(0));
    let handle: Arc<dyn AccountHandle> = Arc::new(PageHolding {
        acct: AcctId::new_random(),
        pages: Arc::clone(&pages),
        opened: Arc::clone(&opened),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    feed(
        &workspace,
        cx,
        vec![VectorDiff::Reset {
            values: keys.map(|k| message_row(k, false)).collect(),
        }],
    );
    (workspace, cx, panel, pages, opened)
}

/// The selected key of timeline panel `panel`, and how many items its list
/// holds.
fn selected_and_items(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    panel: u64,
) -> (Option<u64>, Option<usize>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (
            ws.timeline_ui
                .get(&panel)
                .and_then(|u| u.selected)
                .map(|k| k.0),
            ws.lists.list(panel).map(gpui::ListState::item_count),
        )
    })
}

/// The panel's list follows its mirror through the core's calls, and the
/// selection follows its row across a splice (TL-1, TL-2, TL-8 to TL-10):
/// `j` from no selection goes to the oldest row on screen, the first of the
/// five, which all fit it (TL-18, D82); rows put in
/// before the selected row and a set of it keep it selected; the selected
/// row removed gives the selection to the row after it, and the newest row
/// removed to the row before it. A diff that does not fit (TL-3) changes
/// neither the mirror nor the list, is reported, and opens the timeline
/// again.
#[gpui::test]
fn the_selection_follows_its_row_across_a_splice(cx: &mut TestAppContext) {
    use kyubi_matrix::account::rows::RowKey;
    let (workspace, cx, panel, _pages, opened) = paging_timeline(cx, 1..=5);
    assert_eq!(selected_and_items(&workspace, cx, panel), (None, Some(5)));

    cx.dispatch_action(crate::accounts::SelectNextRow);
    cx.run_until_parked();
    assert_eq!(
        selected_and_items(&workspace, cx, panel).0,
        Some(1),
        "j from no selection goes to the oldest row on screen"
    );

    workspace.update(cx, |ws, cx| {
        let focused = ws.layout.focused_panel();
        assert!(ws.select_key(focused, RowKey(3), AskedBy::Press, cx));
    });
    feed(
        &workspace,
        cx,
        vec![
            VectorDiff::Insert {
                index: 0,
                value: message_row(10, false),
            },
            VectorDiff::PushFront {
                value: message_row(11, false),
            },
            VectorDiff::Set {
                index: 4,
                value: message_row(3, true),
            },
        ],
    );
    assert_eq!(
        selected_and_items(&workspace, cx, panel),
        (Some(3), Some(7)),
        "rows put in before it and a set of it keep the row selected"
    );

    // The rows are 11, 10, 1, 2, 3, 4, 5: the selected row 3 is removed.
    feed(&workspace, cx, vec![VectorDiff::Remove { index: 4 }]);
    assert_eq!(
        selected_and_items(&workspace, cx, panel),
        (Some(4), Some(6)),
        "the row after it takes the selection"
    );

    cx.dispatch_action(crate::accounts::SelectNewestRow);
    cx.run_until_parked();
    feed(&workspace, cx, vec![VectorDiff::PopBack]);
    assert_eq!(
        selected_and_items(&workspace, cx, panel),
        (Some(4), Some(5)),
        "the newest row removed gives the selection to the row before it"
    );

    let opened_before = opened.lock().map_or(0, |o| *o);
    feed(&workspace, cx, vec![VectorDiff::Remove { index: 99 }]);
    let (status, rows) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (
            ws.status.clone(),
            ws.accounts
                .first()
                .and_then(|m| m.timelines.get(&RoomKey(1)))
                .map(eyeball_im::Vector::len),
        )
    });
    assert_eq!(
        selected_and_items(&workspace, cx, panel),
        (Some(4), Some(5)),
        "an unfit diff changes neither the list nor the selection"
    );
    assert_eq!(rows, Some(5), "nor the mirror");
    assert!(status.is_some_and(|s| s.contains("out of step")));
    assert_eq!(
        opened.lock().map_or(0, |o| *o),
        opened_before + 1,
        "the timeline is opened again"
    );
}

/// The timeline asks its account's actor for older rows when the core's
/// watch says so (TL-11 to TL-13): `g g` selects the oldest row and sends
/// one request; while it is outstanding no move asks again; a failed
/// answer asks nothing by itself, nor does the frame it draws, and the next
/// move near the start asks again; once an answer says the start is
/// reached, no move asks. A hundred messages, so that the screen at the
/// list's end is far from the start.
#[gpui::test]
fn the_timeline_asks_for_older_rows_one_request_at_a_time(cx: &mut TestAppContext) {
    use kyubi_matrix::account::actor::PageAnswer;
    let (workspace, cx, panel, pages, _opened) = paging_timeline(cx, 1..=100);
    let asked = |pages: &Pages| pages.lock().map_or(0, |p| p.len());
    let answer = |cx: &mut VisualTestContext, pages: &Pages, outcome: PageAnswer| {
        let pending = pages.lock().ok().and_then(|mut p| p.pop());
        let (room, reply) = pending.expect("a request waits");
        assert_eq!(room, RoomKey(1));
        reply(outcome);
        cx.run_until_parked();
    };

    cx.dispatch_action(crate::accounts::SelectNewestRow);
    cx.run_until_parked();
    assert_eq!(asked(&pages), 0, "the newest row is far from the start");

    cx.dispatch_action(crate::accounts::SelectOldestRow);
    cx.run_until_parked();
    assert_eq!(selected_and_items(&workspace, cx, panel).0, Some(1));
    assert_eq!(asked(&pages), 1, "g g asks for older rows");

    cx.dispatch_action(crate::accounts::SelectNextRow);
    cx.run_until_parked();
    assert_eq!(asked(&pages), 1, "one request at a time");

    answer(cx, &pages, PageAnswer::Failed);
    assert_eq!(asked(&pages), 0, "a failed answer asks nothing by itself");

    cx.dispatch_action(crate::accounts::SelectPrevRow);
    cx.run_until_parked();
    assert_eq!(asked(&pages), 1, "the next move near the start asks again");

    answer(
        cx,
        &pages,
        PageAnswer::Loaded {
            reached_start: true,
        },
    );
    feed(
        &workspace,
        cx,
        vec![VectorDiff::PushFront {
            value: message_row(1000, false),
        }],
    );
    cx.dispatch_action(crate::accounts::SelectOldestRow);
    cx.run_until_parked();
    assert_eq!(selected_and_items(&workspace, cx, panel).0, Some(1000));
    assert_eq!(asked(&pages), 0, "nothing is asked past the start");
}

/// The navigator's tabs in the snapshot of the focused panel: each tab's
/// key, name and whether it is selected.
fn nav_tab_snaps(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Vec<(String, String, bool)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Navigator { tabs, .. }) => tabs
                .into_iter()
                .map(|tab| (tab.key, tab.name, tab.selected))
                .collect(),
            _ => Vec::new(),
        }
    })
}

/// One batch of changes to account 1's spaces, taken as the workspace's
/// event loop takes it: applied by the account's model, which steps its
/// strip, then reported to the navigator.
fn spaces_batch_of(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    diffs: Vec<VectorDiff<SpaceTab>>,
) {
    workspace.update(cx, |ws, _| {
        let event = AccountEvent::Spaces(diffs);
        let kinds = super::nav_tab::spaces_batch(&event).expect("a batch of spaces");
        if let Some(model) = ws.accounts.get_mut(0) {
            model.apply(event);
        }
        ws.spaces_changed(0, &kinds);
    });
    cx.run_until_parked();
}

fn space_tab(key: u64, name: &str) -> SpaceTab {
    SpaceTab {
        space: RoomKey(key),
        name: name.to_owned(),
        face: kyubi_matrix::account::avatars::Face::default(),
    }
}

/// The SDK replaces an account's spaces with a clear and an append, which
/// may come in two batches (RL-20): between them the navigator's tab strip,
/// as the snapshot gives it, holds the tabs and names it showed, with the
/// browsed space's tab still selected, while the account's mirror is empty.
/// Once the append arrives the strip shows the new list.
#[gpui::test]
fn the_tab_strip_holds_through_a_replacement_in_two_batches(cx: &mut TestAppContext) {
    let handle: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: Vec::new(),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
    });
    cx.run_until_parked();
    spaces_batch_of(
        &workspace,
        cx,
        vec![VectorDiff::Reset {
            values: [space_tab(7, "Seven"), space_tab(8, "Eight")]
                .into_iter()
                .collect(),
        }],
    );
    workspace.update(cx, |ws, _| ws.nav.tab = Tab::Space(RoomKey(7)));
    let tab = |key: &str, name: &str, chosen: bool| (key.to_owned(), name.to_owned(), chosen);
    let outside = tab("outside", "Rooms outside spaces", false);
    let direct = tab("direct", "Direct messages", false);
    let before = vec![
        outside.clone(),
        direct.clone(),
        tab("7", "Seven", true),
        tab("8", "Eight", false),
    ];
    assert_eq!(nav_tab_snaps(&workspace, cx), before);

    spaces_batch_of(&workspace, cx, vec![VectorDiff::Clear]);
    let mirror_empty = cx.update(|_, cx| {
        workspace
            .read(cx)
            .accounts
            .first()
            .is_some_and(|m| m.spaces.is_empty())
    });
    assert!(mirror_empty, "the mirror is cleared between the batches");
    assert_eq!(
        nav_tab_snaps(&workspace, cx),
        before,
        "the strip holds between the clear and the append"
    );

    spaces_batch_of(
        &workspace,
        cx,
        vec![VectorDiff::Append {
            values: [
                space_tab(8, "Eight"),
                space_tab(7, "Seven"),
                space_tab(9, "Nine"),
            ]
            .into_iter()
            .collect(),
        }],
    );
    assert_eq!(
        nav_tab_snaps(&workspace, cx),
        vec![
            outside,
            direct,
            tab("8", "Eight", false),
            tab("7", "Seven", true),
            tab("9", "Nine", false),
        ],
        "the append shows the new list"
    );
}

/// What a fake actor saw of each rename it was asked for: the name and
/// whether the user confirmed it.
type Renames = Arc<Mutex<Vec<(String, bool)>>>;

/// An actor whose account's localpart is `alice`: it flags an unconfirmed
/// name that holds it, as the real actor's check does, and renames
/// anything else.
struct Renaming {
    acct: AcctId,
    seen: Renames,
}

impl AccountHandle for Renaming {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::RenameDevice(rename) = command {
            if let Ok(mut seen) = self.seen.lock() {
                seen.push((rename.ask.name().to_owned(), rename.ask.confirmed()));
            }
            let avoid = ["alice".to_owned()];
            let answer = rename_step(rename.ask, self.acct, &avoid).map(|_| ());
            let _answered = rename.done.send(answer);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// Clicks the middle of the one drawn element whose accessibility ID ends
/// with `end`.
pub(super) fn click(cx: &mut VisualTestContext, end: &str) {
    let at = cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let drawn = crate::a11y::Pressables::drawn(window, cx);
        let mut found = drawn.into_iter().filter(|d| d.id.ends_with(end));
        let one = found.next().unwrap_or_else(|| panic!("{end} is drawn"));
        assert!(found.next().is_none(), "one element is {end}");
        one.bounds.center()
    });
    cx.simulate_click(at, gpui::Modifiers::default());
    cx.run_until_parked();
}

/// The focused account manager's rename dialog in the snapshot.
fn rename_snap(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<RenameSnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::AccountManager(manager)) => manager.rename,
            _ => None,
        }
    })
}

/// Puts `name` in the focused account manager's rename field.
fn type_name(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, name: &str) {
    workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel().raw();
        if let Some(field) = ws.rename_field(panel) {
            field.update(cx, |state, cx| state.set_value(name.to_owned(), window, cx));
        }
    });
    cx.run_until_parked();
}

/// The accounts panel and its rename dialog need no keys: each step has a
/// button, and each button shows the key that does the same while the
/// panel has the focus (D261).
#[gpui::test]
fn a_device_is_renamed_by_clicks_alone(cx: &mut TestAppContext) {
    let seen = Renames::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Renaming {
        acct: AcctId::new_random(),
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::AccountManager, window, cx);
    });
    cx.run_until_parked();
    let stage = |cx: &mut VisualTestContext| rename_snap(&workspace, cx).map(|s| s.stage);
    click(cx, ".account.rename");
    assert_eq!(stage(cx), Some("warning"));
    let keys = |cx: &mut VisualTestContext, name: &str| {
        // The keys are read from the last frame, for the next.
        for _ in 0..2 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        cx.update(|_, cx| workspace.read(cx).frame_keys.answer(name))
    };
    assert_eq!(
        keys(cx, "device_rename::Continue").as_deref(),
        Some("enter")
    );
    assert_eq!(
        keys(cx, "device_rename::Submit"),
        None,
        "nothing to send yet"
    );
    click(cx, ".rename.cancel");
    assert_eq!(stage(cx), None);

    click(cx, ".account.rename");
    click(cx, ".rename.continue");
    click(cx, ".rename.generate");
    let named = rename_snap(&workspace, cx).expect("the dialog is open");
    assert_eq!(named.stage, "naming");
    assert!(named.name_chars > 0, "a name was suggested");
    assert_eq!(keys(cx, "device_rename::Submit").as_deref(), Some("enter"));
    type_name(&workspace, cx, "alice-laptop");
    click(cx, ".rename.submit");
    assert_eq!(stage(cx), Some("flagged"));
    click(cx, ".rename.anyway");
    assert_eq!(stage(cx), None, "renamed: the dialog closed");
    let sent = seen.lock().map_or_else(|_| Vec::new(), |s| s.clone());
    assert_eq!(sent.last(), Some(&("alice-laptop".to_owned(), true)));
}

/// The rename dialog shows the warning that device names are public and
/// takes no name before the user goes on past it. A name that holds the
/// account's localpart is flagged and not sent again until the user says
/// so with `device_rename::SendAnyway` on that same name: submitting it
/// again, or sending another name anyway, asks the actor without the
/// user's say each time, and only the say on the asked name goes
/// confirmed. A rename the actor takes closes the dialog.
#[gpui::test]
fn a_flagged_device_name_is_not_sent_without_the_users_say(cx: &mut TestAppContext) {
    use super::account_manager::{manager_actions as manager, rename_actions as rename};

    let seen = Renames::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Renaming {
        acct: AcctId::new_random(),
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::AccountManager, window, cx);
    });
    cx.run_until_parked();
    let renames = || seen.lock().map_or_else(|_| Vec::new(), |s| s.clone());

    // An only account needs no selecting.
    let selected = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::AccountManager(manager)) => manager.selected,
            _ => None,
        }
    });
    assert_eq!(selected, Some(1));
    cx.dispatch_action(manager::RenameDevice);
    cx.run_until_parked();
    let warning = rename_snap(&workspace, cx).expect("the dialog is open");
    assert_eq!((warning.account, warning.stage), (1, "warning"));

    // No name is taken, or sent, before the warning is passed.
    cx.dispatch_action(rename::Submit);
    cx.dispatch_action(rename::SendAnyway);
    cx.run_until_parked();
    assert_eq!(renames(), Vec::new(), "nothing is sent from the warning");
    assert_eq!(
        rename_snap(&workspace, cx).map(|s| s.stage),
        Some("warning")
    );

    cx.dispatch_action(rename::Continue);
    cx.run_until_parked();
    assert_eq!(rename_snap(&workspace, cx).map(|s| s.stage), Some("naming"));
    type_name(&workspace, cx, "alice-laptop");
    cx.dispatch_action(rename::Submit);
    cx.run_until_parked();
    let flagged = rename_snap(&workspace, cx).expect("the dialog stays open");
    assert_eq!(
        (flagged.stage, flagged.flagged, flagged.name_chars),
        ("flagged", Some("localpart"), 12)
    );

    // Submitting it again is not the user's say.
    cx.dispatch_action(rename::Submit);
    cx.run_until_parked();
    // Nor is sending a changed name anyway.
    type_name(&workspace, cx, "alice-desktop");
    cx.dispatch_action(rename::SendAnyway);
    cx.run_until_parked();
    assert_eq!(
        renames(),
        vec![
            ("alice-laptop".to_owned(), false),
            ("alice-laptop".to_owned(), false),
            ("alice-desktop".to_owned(), false),
        ],
        "a flagged name is never sent confirmed without the say"
    );
    assert_eq!(
        rename_snap(&workspace, cx).map(|s| s.stage),
        Some("flagged")
    );

    // The say, on the name it asked about.
    cx.dispatch_action(rename::SendAnyway);
    cx.run_until_parked();
    assert_eq!(renames().last(), Some(&("alice-desktop".to_owned(), true)));
    assert_eq!(
        rename_snap(&workspace, cx),
        None,
        "renamed: the dialog closed"
    );
}

/// An actor that keeps each rename it is asked for, to answer it later.
#[derive(Clone)]
struct LateRenames {
    acct: AcctId,
    kept: Arc<Mutex<Vec<RenameCommand>>>,
}

impl AccountHandle for LateRenames {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let (Command::RenameDevice(rename), Ok(mut kept)) = (command, self.kept.lock()) {
            kept.push(rename);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// B62: the answer to a rename reaches the dialog that asked for it alone. A
/// dialog opened after that one was cancelled is neither closed nor flagged
/// by it, though it waits for an answer of its own.
#[gpui::test]
fn a_late_answer_leaves_a_later_rename_dialog_alone(cx: &mut TestAppContext) {
    use super::account_manager::{manager_actions as manager, rename_actions as rename};

    let actor = LateRenames {
        acct: AcctId::new_random(),
        kept: Arc::default(),
    };
    // The actor's check flags a name that holds this.
    let answer = |cx: &mut VisualTestContext, holds: &str| {
        let first = actor.kept.lock().expect("no test panics").remove(0);
        let answer = rename_step(first.ask, actor.acct, &[holds.to_owned()]).map(|_| ());
        first.done.send(answer).expect("the window waits");
        cx.run_until_parked();
    };
    let (workspace, cx) = workspace(cx, Arc::new(actor.clone()));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::AccountManager, window, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(manager::SelectNext);
    let ask = |cx: &mut VisualTestContext, name: &str| {
        cx.dispatch_action(manager::RenameDevice);
        cx.dispatch_action(rename::Continue);
        cx.run_until_parked();
        type_name(&workspace, cx, name);
        cx.dispatch_action(rename::Submit);
        cx.run_until_parked();
    };
    let stage = |cx: &mut VisualTestContext| rename_snap(&workspace, cx).map(|s| s.stage);

    for name in ["first", "second", "third"] {
        ask(cx, name);
        assert_eq!(stage(cx), Some("sending"));
        if name != "third" {
            cx.dispatch_action(rename::Cancel);
            cx.run_until_parked();
        }
    }
    answer(cx, "first");
    assert_eq!(stage(cx), Some("sending"), "the first was flagged");
    answer(cx, "");
    assert_eq!(stage(cx), Some("sending"), "the second was renamed");
    answer(cx, "third");
    assert_eq!(stage(cx), Some("flagged"), "its own answer");
}

/// An actor that keeps what it is asked for of a device's name.
#[derive(Clone)]
struct Removing {
    acct: AcctId,
    removals: Arc<Mutex<Vec<RemoveNameCommand>>>,
    renames: Arc<Mutex<Vec<RenameCommand>>>,
}

impl AccountHandle for Removing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match (command, self.removals.lock(), self.renames.lock()) {
            (Command::RemoveDeviceName(c), Ok(mut removals), _) => removals.push(c),
            (Command::RenameDevice(c), _, Ok(mut renames)) => renames.push(c),
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A device's name is taken away by an empty field and `enter`, or by the
/// button, and in both only after the question is answered (D545): neither
/// `enter` again nor a held key answers it, and going back or a removal that
/// came to nothing leaves the text typed before.
#[gpui::test]
fn a_devices_name_is_taken_away_after_a_question(cx: &mut TestAppContext) {
    use kyubi_core::device_name::RemovalOutcome;

    let actor = Removing {
        acct: AcctId::new_random(),
        removals: Arc::default(),
        renames: Arc::default(),
    };
    let removals = || actor.removals.lock().expect("no panic").len();
    let answer = |cx: &mut VisualTestContext, outcome: RemovalOutcome| {
        let asked = actor.removals.lock().expect("no panic").remove(0);
        assert_eq!(asked.device, None, "this device");
        asked.done.send(outcome).expect("the window waits");
        cx.run_until_parked();
    };
    let (workspace, cx) = workspace(cx, Arc::new(actor.clone()));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::AccountManager, window, cx);
    });
    cx.run_until_parked();
    let stage = |cx: &mut VisualTestContext| rename_snap(&workspace, cx).map(|s| s.stage);
    let said = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let text = |line: &super::status::StatusLine| line.text().to_string();
            (ws.notice.as_ref().map(text), ws.status.as_ref().map(text))
        })
    };

    // By keys alone: an empty field and `enter`.
    cx.simulate_keystrokes("r enter enter");
    assert_eq!(stage(cx), Some("question"));
    cx.simulate_keystrokes("enter enter");
    assert_eq!((stage(cx), removals()), (Some("question"), 0));
    cx.simulate_keystrokes("escape ctrl-enter ctrl-enter");
    assert_eq!((stage(cx), removals()), (Some("question"), 0));
    cx.simulate_keystrokes("escape");
    assert_eq!(stage(cx), Some("naming"), "back at the field");
    // The field has the keys again.
    cx.simulate_keystrokes("enter");
    assert_eq!(stage(cx), Some("question"));
    cx.simulate_keystrokes("alt-enter");
    assert_eq!((stage(cx), removals()), (Some("removing"), 1));
    cx.simulate_keystrokes("alt-enter");
    assert_eq!(removals(), 1, "asked once");
    answer(cx, RemovalOutcome::EmptyName { already: false });
    assert_eq!(stage(cx), None);
    let (notice, _) = said(cx);
    assert!(notice.is_some_and(|text| text.contains("blank")));

    // By clicks alone, with a name in the field, which stays.
    click(cx, ".account.rename");
    click(cx, ".rename.continue");
    type_name(&workspace, cx, "quiet-otter");
    click(cx, ".rename.remove");
    assert_eq!(stage(cx), Some("question"));
    click(cx, ".rename.cancel");
    assert_eq!(stage(cx), Some("naming"));
    click(cx, ".rename.remove");
    click(cx, ".rename.confirm");
    assert_eq!((stage(cx), removals()), (Some("removing"), 1));
    answer(cx, RemovalOutcome::StillNamed);
    let kept = rename_snap(&workspace, cx).expect("the dialog stays");
    assert_eq!((kept.stage, kept.name_chars), ("naming", 11));
    let (_, failed) = said(cx);
    assert!(failed.is_some_and(|text| text.contains("Try again")));

    // The answer of a dialog that was closed leaves a later one alone.
    cx.simulate_keystrokes("alt-r alt-enter escape");
    assert_eq!((stage(cx), removals()), (None, 1));
    cx.simulate_keystrokes("r enter alt-r alt-enter");
    answer(cx, RemovalOutcome::NoName { already: false });
    assert_eq!((stage(cx), removals()), (Some("removing"), 1));
    answer(cx, RemovalOutcome::NoName { already: true });
    assert_eq!(stage(cx), None);
    assert!(actor.renames.lock().expect("no panic").is_empty());
}

/// `device_rename::Generate` offers a name from the verified generator,
/// which the actor takes at once; `Cancel` closes the dialog and sends
/// nothing.
#[gpui::test]
fn a_generated_device_name_is_sent_and_cancel_sends_nothing(cx: &mut TestAppContext) {
    use super::account_manager::{manager_actions as manager, rename_actions as rename};

    let seen = Renames::default();
    let handle: Arc<dyn AccountHandle> = Arc::new(Renaming {
        acct: AcctId::new_random(),
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::AccountManager, window, cx);
    });
    cx.run_until_parked();
    let renames = || seen.lock().map_or_else(|_| Vec::new(), |s| s.clone());

    cx.dispatch_action(manager::SelectNext);
    cx.dispatch_action(manager::RenameDevice);
    cx.dispatch_action(rename::Cancel);
    cx.run_until_parked();
    assert_eq!(rename_snap(&workspace, cx), None);
    assert_eq!(renames(), Vec::new(), "nothing is sent");

    cx.dispatch_action(manager::RenameDevice);
    cx.dispatch_action(rename::Continue);
    cx.run_until_parked();
    cx.dispatch_action(rename::Generate);
    cx.run_until_parked();
    let offered = rename_snap(&workspace, cx).map_or(0, |s| s.name_chars);
    assert!(
        (7..=19).contains(&offered),
        "a generated name: {offered} chars"
    );
    cx.dispatch_action(rename::Submit);
    cx.run_until_parked();
    let sent = renames();
    assert_eq!(sent.len(), 1);
    assert!(
        sent.iter()
            .all(|(name, confirmed)| !confirmed && name.chars().count() == offered)
    );
    assert_eq!(
        rename_snap(&workspace, cx),
        None,
        "renamed: the dialog closed"
    );
}

/// The SHA-256 of the small text file [`note`].
const NOTE_HASH: [u8; 32] = [
    212, 124, 216, 9, 181, 90, 203, 185, 31, 39, 246, 129, 128, 54, 125, 15, 223, 105, 151, 172,
    176, 150, 146, 189, 35, 65, 252, 108, 68, 7, 218, 138,
];

/// A small text file as the processing step leaves it.
fn note() -> kyubi_media::Prepared {
    let step = kyubi_matrix::account::attachments::settings(
        RoomAttachments::DEFAULTS,
        None,
        kyubi_core::egress::NetworkPolicy::Direct,
    );
    kyubi_media::Prepared::new(b"A note.\n".to_vec(), &step).expect("it needs no step")
}

/// [`note`] called `name`, for a [`Review`] made by hand.
///
/// [`Review`]: kyubi_matrix::account::attachments::Review
fn reviewed(name: &str) -> kyubi_matrix::account::attachments::Reviewed {
    kyubi_matrix::account::attachments::Reviewed::new(name, [0; 32], note())
}

/// What a fake actor saw of attachment commands: the original names and
/// original-quality flags it was asked to prepare, and the sends.
#[derive(Default)]
struct Attachments {
    prepared: Mutex<Vec<(String, Option<bool>)>>,
    sent: Mutex<Vec<kyubi_matrix::account::attachments::AttachmentSend>>,
    discarded: Mutex<Vec<u64>>,
}

/// An actor that answers a prepare with a JPEG in which a place and a
/// device were found, or with one whose parse failed, and queues every
/// attachment send.
struct Reviewing {
    acct: AcctId,
    parse_ok: bool,
    /// The room's attachment settings the actor reports.
    room: RoomAttachments,
    /// Whether a send that the user has not confirmed is refused until they
    /// do.
    asks: bool,
    seen: Arc<Attachments>,
}

impl AccountHandle for Reviewing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        use kyubi_core::attachment::{Finding, FindingKind, MimeKey, Sniffed, Stem};
        use kyubi_matrix::account::attachments::{Done, Drawn, Review};
        use kyubi_matrix::account::previews::PreviewPixels;
        let room = self.room;
        match command {
            Command::PrepareAttachment {
                attachment,
                original_quality,
                done,
                ..
            } => {
                if let Ok(mut prepared) = self.seen.prepared.lock() {
                    prepared.push((attachment.name.clone(), original_quality));
                }
                let review = Review {
                    item: 77,
                    sniffed: Sniffed {
                        stem: Stem::Image,
                        mime: Some(MimeKey::Jpeg),
                    },
                    done: if self.parse_ok {
                        Done::Ask
                    } else {
                        Done::Refused
                    },
                    findings: if self.parse_ok {
                        vec![
                            Finding {
                                id: 0,
                                kind: FindingKind::Location,
                            },
                            Finding {
                                id: 1,
                                kind: FindingKind::Device,
                            },
                        ]
                    } else {
                        Vec::new()
                    },
                    parse_ok: self.parse_ok,
                    len: attachment.bytes.len(),
                    dimensions: self.parse_ok.then_some((1200, 800)),
                    animated: false,
                    picture: self.parse_ok.then(|| {
                        Arc::new(PreviewPixels {
                            width: 3,
                            height: 2,
                            rgba: vec![255; 24],
                            moves: None,
                        })
                    }),
                    svg: None,
                    mime_type: "image/jpeg",
                    original_quality: original_quality.unwrap_or(room.original_quality),
                    room,
                    drawn: Drawn::draw(),
                    reviewed: reviewed(&attachment.name),
                };
                let _answered = done.send(Ok(review));
            }
            Command::SendAttachment {
                send_as,
                send,
                done,
                ..
            } => {
                if let Ok(mut sent) = self.seen.sent.lock() {
                    sent.push(send);
                }
                let _answered = done.send(if self.asks && send_as.confirmed_for.is_none() {
                    Err(SendError::ConfirmSend)
                } else {
                    Ok(())
                });
            }
            Command::DiscardAttachment { item } => {
                if let Ok(mut discarded) = self.seen.discarded.lock() {
                    discarded.push(item);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The review dialog shows the name the core's `outbound_name` gives for its
/// inputs (AT-7), and sends what the user chose through its actions: the
/// caption, the way the file is named and the confirmation of every finding. Asking for original quality
/// runs the step again with the item discarded first. The snapshot gives
/// the neutral name only, never the original one.
#[gpui::test]
fn the_review_dialog_shows_the_cores_names_and_sends_the_choice(cx: &mut TestAppContext) {
    use super::attachment_review::actions as review;
    use kyubi_core::attachment::{MimeKey, NameMode, Naming, Sniffed, Stem, outbound_name};
    let original = "IMG_20010203_040506.jpg";
    let sniffed = Sniffed {
        stem: Stem::Image,
        mime: Some(MimeKey::Jpeg),
    };
    let seen = Arc::new(Attachments::default());
    let handle: Arc<dyn AccountHandle> = Arc::new(Reviewing {
        acct: AcctId::new_random(),
        parse_ok: true,
        room: RoomAttachments::DEFAULTS,
        asks: false,
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_review(
            panel,
            vec![0xff, 0xd8, 0xff, 0xd9],
            original.to_owned(),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    let shown =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).review_shown(panel));
    let snap =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).review_snap(panel, cx));

    assert_eq!(
        shown(cx),
        Some(outbound_name(Naming::Neutral, sniffed)),
        "the core's name, before any choice"
    );
    let first = snap(cx).expect("the dialog is open");
    assert_eq!(first.stage, "ready");
    assert_eq!(first.findings, ["location", "device"]);
    assert_eq!(first.name.as_deref(), Some("image.jpg"));
    assert_eq!((first.confirmed, first.naming), (false, "neutral"));

    cx.dispatch_action(review::ToggleOriginalQuality);
    cx.run_until_parked();
    assert_eq!(
        *seen.prepared.lock().expect("prepared"),
        [
            (original.to_owned(), None),
            (original.to_owned(), Some(true))
        ],
        "the first run takes the room's setting, and original quality runs the step again"
    );
    assert_eq!(*seen.discarded.lock().expect("discarded"), [77]);

    workspace.update_in(cx, |ws, window, cx| {
        let draft = ws.review_dialogs.dialogs.get(&panel).expect("the dialog");
        let caption = draft.caption.clone();
        caption.update(cx, |state, cx| state.set_value("Holiday", window, cx));
    });
    cx.dispatch_action(review::NameOriginal);
    cx.dispatch_action(review::ConfirmFindings);
    cx.run_until_parked();
    assert_eq!(
        shown(cx),
        Some(outbound_name(Naming::Original(original), sniffed)),
        "the core's name, with the name kept"
    );
    let chosen = snap(cx).expect("the dialog is open");
    assert_eq!(
        chosen.name, None,
        "a kept original name is not in the snapshot"
    );
    assert!(chosen.confirmed && chosen.original_quality);
    assert_eq!(chosen.naming, "original");
    assert_eq!(chosen.caption_chars, 7);

    cx.dispatch_action(review::Send);
    cx.run_until_parked();
    {
        let sent = seen.sent.lock().expect("sent");
        let send = sent.first().expect("one send");
        assert_eq!(sent.len(), 1);
        assert_eq!(send.item, 77);
        assert_eq!(send.caption.as_deref(), Some("Holiday"));
        assert_eq!(send.name, NameMode::Original);
        assert_eq!(send.confirmed, [0, 1]);
    }
    assert_eq!(snap(cx), None, "queued: the dialog closed");
}

/// Where the room asks before each send, the question about an attachment
/// has the keys although the dialog is still open: `enter` sends, and
/// `escape` drops the question and not the file.
#[gpui::test]
fn the_question_before_an_attachment_is_answered_by_key(cx: &mut TestAppContext) {
    use super::attachment_review::actions as review;
    let seen = Arc::new(Attachments::default());
    let handle: Arc<dyn AccountHandle> = Arc::new(Reviewing {
        acct: AcctId::new_random(),
        parse_ok: true,
        room: RoomAttachments::DEFAULTS,
        asks: true,
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_review(panel, vec![0xff, 0xd8], "a.jpg".to_owned(), window, cx);
    });
    cx.run_until_parked();
    let state = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let ui = ws.timeline_ui.get(&panel);
            let asked = ui.is_some_and(|ui| ui.send_confirm.is_some());
            (asked, ws.review_snap(panel, cx).is_some())
        })
    };
    let sends = || seen.sent.lock().expect("sent").len();
    cx.dispatch_action(review::ConfirmFindings);
    cx.simulate_input("Holiday");
    cx.simulate_keystrokes("ctrl-enter");
    cx.run_until_parked();
    assert_eq!((state(cx), sends()), ((true, true), 1), "it asks");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!((state(cx), sends()), ((false, true), 1), "the file stays");

    cx.dispatch_action(review::Send);
    cx.run_until_parked();
    assert_eq!((state(cx), sends()), ((true, true), 2));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!((state(cx), sends()), ((false, false), 3), "sent");
    let sent = seen.sent.lock().expect("sent");
    assert_eq!(
        sent.last().and_then(|s| s.caption.as_deref()),
        Some("Holiday")
    );
}

/// The dialog's choices start from the room's
/// `privacy.attachments.original_quality` and `.filename_mode` as the
/// actor read them, and the user's choice, once made, is sent as such.
#[gpui::test]
fn the_review_dialog_starts_from_the_rooms_attachment_settings(cx: &mut TestAppContext) {
    use super::attachment_review::actions as review;
    let seen = Arc::new(Attachments::default());
    let handle: Arc<dyn AccountHandle> = Arc::new(Reviewing {
        acct: AcctId::new_random(),
        parse_ok: true,
        room: RoomAttachments {
            original_quality: true,
            filename_mode: kyubi_core::attachment::NameMode::Hash,
            ..RoomAttachments::DEFAULTS
        },
        asks: false,
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_review(
            panel,
            vec![0xff, 0xd8, 0xff, 0xd9],
            "IMG_1.jpg".to_owned(),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    let snap =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).review_snap(panel, cx));
    let first = snap(cx).expect("the dialog is open");
    assert_eq!(
        (first.original_quality, first.naming),
        (true, "hash"),
        "both start as the room's settings say"
    );

    cx.dispatch_action(review::ToggleOriginalQuality);
    cx.run_until_parked();
    cx.dispatch_action(review::NameByType);
    cx.run_until_parked();
    assert_eq!(
        *seen.prepared.lock().expect("prepared"),
        [
            ("IMG_1.jpg".to_owned(), None),
            ("IMG_1.jpg".to_owned(), Some(false))
        ],
        "the user's choice replaces the room's setting"
    );
    let chosen = snap(cx).expect("the dialog is open");
    assert_eq!((chosen.original_quality, chosen.naming), (false, "neutral"));
}

/// An item whose parse failed has nothing to confirm and is never sent:
/// the dialog stays and says so (Q141, read fail closed).
#[gpui::test]
fn a_failed_parse_is_not_sent(cx: &mut TestAppContext) {
    use super::attachment_review::actions as review;
    let seen = Arc::new(Attachments::default());
    let handle: Arc<dyn AccountHandle> = Arc::new(Reviewing {
        acct: AcctId::new_random(),
        parse_ok: false,
        room: RoomAttachments::DEFAULTS,
        asks: false,
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_review(
            panel,
            b"not a file kyubi reads".to_vec(),
            String::new(),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    cx.dispatch_action(review::ConfirmFindings);
    cx.dispatch_action(review::Send);
    cx.run_until_parked();
    assert!(
        seen.sent.lock().expect("sent").is_empty(),
        "nothing was sent"
    );
    let snap = cx.update(|_, cx| workspace.read(cx).review_snap(panel, cx));
    let snap = snap.expect("the dialog stays");
    assert!(!snap.parse_ok);
    assert_eq!(snap.done, Some("refused"));
    cx.dispatch_action(review::Cancel);
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).review_snap(panel, cx)),
        None
    );
    assert_eq!(*seen.discarded.lock().expect("discarded"), [77]);
}
