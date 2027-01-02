// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the thread panel (`threads.rs`) and of the automatic
//! receipts the workspace sends (`receipts.rs`), with fake accounts that
//! record the commands they are sent: `threads::NextUnread` and
//! `PrevUnread` from a thread panel, carried out when the room's thread
//! list arrives; the thread panel's list, which follows its thread's rows
//! through the core's calls and reports a real `at_tail`; the held-send
//! dialog for a reply to a root the key pool shows (KS-24, D46), from a
//! thread panel opened other than from the root's row; and the workspace
//! itself driven through focus moves, a preview, the navigator and the
//! window's activation, with the read permits each account's actor is
//! handed counted.

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{
    Context, Entity, Focusable as _, ListOffset, TestAppContext, VisualTestContext, Window, px,
};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::send::{ReceiptKind, TypingEnd, receipt_check, typing_end};
use kyubi_core::thread_rules::{Subscription, UnreadCounts};
use kyubi_feature_api::host::HostRequest;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::receipts::ReceiptCommand;
use kyubi_matrix::account::rows::{
    Person, QuoteShown, QuoteText, ReplyPreview, RoomEntry, RoomKey, RootSummary, RowKey, RowPool,
    RowThread, TimelineRow, UserKey,
};
use kyubi_matrix::account::threads::{
    Counts, ListUpdate, Paging, ThreadCommand, ThreadEntry, ThreadError, ThreadEvent, ThreadInfo,
    ThreadKey,
};
use kyubi_matrix::account::unread::{ReceiptAnswer, ReceiptAt, UnreadCommand};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;

use super::super::send_as::SEND_WAITS;
use super::super::status::StatusLine;
use super::super::threads::{KEPT_FOR_DRAFT, POOLED_THREAD_REPLY};
use super::super::{PanelKind, Workspace};
use super::{message_row, workspace, workspace_of};
use crate::accounts::send_as;
use crate::snapshot::ModelSnap;

/// What a fake actor heard, written out: `open_list r`, `open r t`,
/// `close r t`, `read r t` (a read permit, `t` 0 for the main timeline),
/// `typing r`, `stop_typing`.
type Heard = Arc<Mutex<Vec<String>>>;

/// The thread replies a fake actor was sent: the body, whether it carried
/// the confirmation `writing.composer.confirm_send` asks for, and whether it
/// carried the confirmation of a reply to a pooled root.
type Replies = Arc<Mutex<Vec<(String, bool, bool)>>>;

/// An actor that records the thread and receipt commands it is sent.
/// With `pooled_root` it refuses a thread reply that does not carry the
/// confirmation of a reply to a pooled root (`NeedsConfirmation`); with
/// `asks_send` it then answers an unconfirmed one `ConfirmSend`
/// (`writing.composer.confirm_send` is `always`), in the actor's order.
struct Recording {
    acct: AcctId,
    heard: Heard,
    replies: Replies,
    asks_send: bool,
    pooled_root: bool,
}

impl Recording {
    fn start(asks_send: bool, pooled_root: bool) -> (Arc<dyn AccountHandle>, Heard, Replies) {
        let heard = Heard::default();
        let replies = Replies::default();
        let handle: Arc<dyn AccountHandle> = Arc::new(Self {
            acct: AcctId::new_random(),
            heard: Arc::clone(&heard),
            replies: Arc::clone(&replies),
            asks_send,
            pooled_root,
        });
        (handle, heard, replies)
    }

    fn note(&self, what: String) {
        if let Ok(mut heard) = self.heard.lock() {
            heard.push(what);
        }
    }
}

impl AccountHandle for Recording {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Threads(ThreadCommand::OpenList { room }) => {
                self.note(format!("open_list {}", room.0));
            }
            Command::Threads(ThreadCommand::Open { room, thread }) => {
                self.note(format!("open {} {}", room.0, thread.0));
            }
            Command::Threads(ThreadCommand::Close { room, thread }) => {
                self.note(format!("close {} {}", room.0, thread.0));
            }
            Command::Threads(ThreadCommand::Send {
                send_as,
                body,
                confirmed,
                done,
                ..
            }) => {
                let send_confirmed = send_as.confirmed_for == Some(self.acct);
                if let Ok(mut replies) = self.replies.lock() {
                    replies.push((body.text, send_confirmed, confirmed));
                }
                let answer = if self.pooled_root && !confirmed {
                    Err(ThreadError::NeedsConfirmation)
                } else if self.asks_send && !send_confirmed {
                    Err(ThreadError::SendAs(SendError::ConfirmSend))
                } else {
                    Ok(())
                };
                let _answered = done.send(answer);
            }
            Command::Unread(UnreadCommand::Receipt { done, .. }) => {
                let _answered = done.send(ReceiptAnswer {
                    at: ReceiptAt::Never,
                    newest: None,
                });
            }
            Command::Receipts(ReceiptCommand::Permitted(permit)) => {
                let acct = kyubi_core::key_pool::AcctId::new(self.acct.as_u128());
                match receipt_check(permit, acct) {
                    None => {
                        self.note("another account's permit".to_owned());
                    }
                    Some(own) if own.kind() == ReceiptKind::Read => {
                        self.note(format!("read {} {}", own.room(), own.thread().unwrap_or(0)));
                    }
                    Some(own) => {
                        self.note(format!("typing {}", own.room()));
                    }
                }
            }
            Command::Receipts(ReceiptCommand::StopTyping(stop)) => {
                let acct = kyubi_core::key_pool::AcctId::new(self.acct.as_u128());
                match typing_end(Some(1), stop, acct) {
                    TypingEnd::End => self.note("stop_typing".to_owned()),
                    _ => self.note("another account's stop".to_owned()),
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

/// What the fake heard, of the commands that start with `prefix`.
fn heard(heard: &Heard, prefix: &str) -> Vec<String> {
    heard.lock().map_or_else(
        |_| Vec::new(),
        |h| {
            h.iter()
                .filter(|s| s.starts_with(prefix))
                .cloned()
                .collect()
        },
    )
}

/// The thread replies the fake was sent.
fn replies(replies: &Replies) -> Vec<(String, bool, bool)> {
    replies.lock().map_or_else(|_| Vec::new(), |r| r.clone())
}

fn counts(messages: u64) -> Counts {
    Counts {
        unread: UnreadCounts {
            messages,
            notifications: 0,
            mentions: 0,
        },
        everyone: 0,
    }
}

/// A listed thread with `messages` unread, which the user took part in,
/// so the core's badge counts them (TH-2, TH-5).
pub(super) fn entry(thread: u64, messages: u64) -> ThreadEntry {
    ThreadEntry {
        thread: ThreadKey(thread),
        root: Person {
            user: UserKey(9),
            name: "Carol".to_owned(),
            id: Some("@carol:example.org".to_owned()),
            face: Face::default(),
        },
        root_body: format!("root {thread}"),
        latest: None,
        replies: 1,
        last_activity: 0,
        info: ThreadInfo {
            subscription: Subscription::Unavailable,
            participated: true,
            mentioned: false,
            counts: counts(messages),
        },
    }
}

/// Room 1's timeline opened and a thread panel of thread `thread` opened
/// from it, as the thread list opens one; the thread panel is focused.
fn open_thread_panel(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    thread: u64,
) -> PanelId {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(thread), window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let kind = cx.update(|_, cx| workspace.read(cx).panel_kind(panel));
    assert_eq!(kind, PanelKind::Thread(0, RoomKey(1), ThreadKey(thread)));
    panel
}

/// An actor's event for account 0's threads, as the window's drain hands
/// it over, then a frame.
fn thread_event(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, event: ThreadEvent) {
    workspace.update(cx, |ws, cx| {
        ws.threads.apply(0, event);
        ws.data_revision += 1;
        cx.notify();
    });
    cx.run_until_parked();
}

/// D709: a reply that came in an hour after it was sent, in a live
/// connection, is marked as late in a thread's panel too.
#[gpui::test]
fn a_reply_that_came_late_is_marked(cx: &mut TestAppContext) {
    let (handle, _heard, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open_thread_panel(&workspace, cx, 7);
    let values = [1, 2].map(|key| {
        let mut row = message_row(key, false);
        row.time = Some(1_766_000_000_000 + key);
        row
    });
    let rows = ThreadEvent::Timeline {
        room: RoomKey(1),
        thread: ThreadKey(7),
        diffs: vec![VectorDiff::Reset {
            values: values.into_iter().collect(),
        }],
    };
    thread_event(&workspace, cx, rows);
    super::row_notes::an_hour_late(&workspace, cx, 2, 1_766_000_000_000);
    let late = |cx: &mut VisualTestContext, key: u64| {
        let selector = format!("row-{}-{key}-late", panel.raw());
        cx.debug_bounds(selector.leak()).is_some()
    };
    assert!(late(cx, 2) && !late(cx, 1));
}

/// What the focused panel is.
fn focused_kind(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelKind {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    })
}

/// `threads::NextUnread` from a thread panel whose room's thread list is
/// not loaded asks for the list through the panel's own account and waits
/// for it: when the first page has ended, the move is carried out by
/// itself, to the thread the core's `next_unread` finds (TH-13), shown in
/// the panel's place. `threads::PrevUnread` from there, with the list loaded,
/// moves at once. A move waiting while the user focuses another panel is
/// dropped when the list arrives, and so is one whose list failed.
#[gpui::test]
fn the_next_unread_move_is_carried_out_when_the_list_arrives(cx: &mut TestAppContext) {
    let (handle, heard_by, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    open_thread_panel(&workspace, cx, 2);
    let ask = |cx: &mut VisualTestContext, request: HostRequest| {
        let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
        let answer = workspace.update_in(cx, |ws, window, cx| {
            ws.host_request(request, panel.raw(), window, cx)
        });
        cx.run_until_parked();
        answer
    };

    ask(cx, HostRequest::NextUnreadThread).expect("the move is taken");
    assert_eq!(
        heard(&heard_by, "open_list"),
        ["open_list 1"],
        "the list is asked for"
    );
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Thread(0, RoomKey(1), ThreadKey(2)),
        "the move waits for the list"
    );

    // The actor's order: its list forwarder sends what the list holds,
    // empty, then `Loading`, the first page's entries, and the `Idle` that
    // ends the page.
    for update in [
        ListUpdate::Entries(vec![VectorDiff::Reset {
            values: eyeball_im::Vector::new(),
        }]),
        ListUpdate::Paging(Paging::Loading),
        ListUpdate::Entries(vec![VectorDiff::Append {
            values: [entry(1, 0), entry(2, 3), entry(3, 0), entry(4, 2)]
                .into_iter()
                .collect(),
        }]),
    ] {
        thread_event(
            &workspace,
            cx,
            ThreadEvent::List {
                room: RoomKey(1),
                update,
            },
        );
        assert_eq!(
            focused_kind(&workspace, cx),
            PanelKind::Thread(0, RoomKey(1), ThreadKey(2)),
            "no move before the page has ended"
        );
    }
    let notice = cx.update(|_, cx| workspace.read(cx).notice.clone());
    assert_eq!(
        notice.as_deref(),
        Some("Loading the room's threads"),
        "nothing said before the page has ended"
    );

    // The first page, threads 1 (read), 2 (this one), 3 (read) and 4, ends.
    thread_event(
        &workspace,
        cx,
        ThreadEvent::List {
            room: RoomKey(1),
            update: ListUpdate::Paging(Paging::Idle { end: true }),
        },
    );
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Thread(0, RoomKey(1), ThreadKey(4)),
        "the move is carried out once the list is there"
    );
    assert!(
        heard(&heard_by, "open ").contains(&"open 1 4".to_owned()),
        "the panel's own account streams the thread it found"
    );

    ask(cx, HostRequest::PrevUnreadThread).expect("the move is taken");
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Thread(0, RoomKey(1), ThreadKey(2)),
        "with the list loaded the move is made at once"
    );
    assert_eq!(
        heard(&heard_by, "open_list"),
        ["open_list 1"],
        "no second list"
    );

    // Room 2: the move waits, and the user focuses the room's timeline.
    workspace.update(cx, |ws, _| {
        if let Some(model) = ws.accounts.get_mut(0) {
            model.rooms.push_back(RoomEntry {
                membership: kyubi_matrix::account::rows::Membership::Joined,
                messages: 0,
                notifications: 0,
                room: RoomKey(2),
                name: "random".to_owned(),
                direct: false,
                highlights: 0,
                everyone: 0,
                silent: 0,
                space: false,
                encrypted: true,
                topic: None,
                face: Face::default(),
                address: "#room:example.org".to_owned(),
                direct_with: Vec::new(),
                latest: None,
            });
        }
    });
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(2), OpenKind::Target, window, cx);
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(2), ThreadKey(5), window, cx);
    });
    cx.run_until_parked();
    ask(cx, HostRequest::NextUnreadThread).expect("the move is taken");
    assert_eq!(
        heard(&heard_by, "open_list"),
        ["open_list 1", "open_list 2"]
    );
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(2), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Timeline(0, RoomKey(2))
    );
    thread_event(
        &workspace,
        cx,
        ThreadEvent::List {
            room: RoomKey(2),
            update: ListUpdate::Entries(vec![VectorDiff::Reset {
                values: [entry(5, 1), entry(6, 1)].into_iter().collect(),
            }]),
        },
    );
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Timeline(0, RoomKey(2)),
        "focus stays where the user put it"
    );
    let shown = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .map(|p| ws.panel_kind(p))
            .filter(|k| matches!(k, PanelKind::Thread(_, RoomKey(2), _)))
            .collect::<Vec<_>>()
    });
    assert_eq!(
        shown,
        [PanelKind::Thread(0, RoomKey(2), ThreadKey(5))],
        "the waiting move was dropped, not carried out"
    );
}

/// The wait ends with the first page: the actor sends a page's entries
/// before the `Idle` that ends it, so a list still empty then has no other
/// thread. The move is dropped and says so, and a thread listed later
/// moves nothing.
#[gpui::test]
fn an_empty_finished_list_drops_the_waiting_move(cx: &mut TestAppContext) {
    let (handle, _heard_by, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open_thread_panel(&workspace, cx, 2);
    workspace
        .update_in(cx, |ws, window, cx| {
            ws.host_request(HostRequest::NextUnreadThread, panel.raw(), window, cx)
        })
        .expect("the move is taken");
    cx.run_until_parked();
    for update in [
        ListUpdate::Entries(vec![VectorDiff::Reset {
            values: eyeball_im::Vector::new(),
        }]),
        ListUpdate::Paging(Paging::Loading),
    ] {
        thread_event(
            &workspace,
            cx,
            ThreadEvent::List {
                room: RoomKey(1),
                update,
            },
        );
    }
    let waits = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).threads.unread_waits(panel.raw()))
    };
    assert!(waits(cx), "the move waits while the page loads");
    thread_event(
        &workspace,
        cx,
        ThreadEvent::List {
            room: RoomKey(1),
            update: ListUpdate::Paging(Paging::Idle { end: true }),
        },
    );
    let notice = cx.update(|_, cx| workspace.read(cx).notice.clone());
    assert_eq!(notice.as_deref(), Some("No other unread thread"));
    assert!(!waits(cx), "the wait ended with the page");
    thread_event(
        &workspace,
        cx,
        ThreadEvent::List {
            room: RoomKey(1),
            update: ListUpdate::Entries(vec![VectorDiff::Append {
                values: [entry(2, 3), entry(4, 2)].into_iter().collect(),
            }]),
        },
    );
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Thread(0, RoomKey(1), ThreadKey(2)),
        "a thread listed later moves nothing"
    );
}

/// A list that fails before any page of it started, as the actor answers
/// for a room it does not know, drops the waiting move, and the notice
/// says why (bug B324).
#[gpui::test]
fn a_list_that_fails_at_once_drops_the_waiting_move(cx: &mut TestAppContext) {
    let (handle, _heard_by, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open_thread_panel(&workspace, cx, 2);
    workspace
        .update_in(cx, |ws, window, cx| {
            ws.host_request(HostRequest::NextUnreadThread, panel.raw(), window, cx)
        })
        .expect("the move is taken");
    cx.run_until_parked();
    thread_event(
        &workspace,
        cx,
        ThreadEvent::List {
            room: RoomKey(1),
            update: ListUpdate::Failed,
        },
    );
    let (notice, waits) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (ws.notice.clone(), ws.threads.unread_waits(panel.raw()))
    });
    assert_eq!(
        notice,
        Some(StatusLine::failed("The room's threads could not be loaded"))
    );
    assert!(!waits, "the move was dropped");
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Thread(0, RoomKey(1), ThreadKey(2))
    );
}

/// The next press after a list the actor could not open asks for the list
/// again: no page of the refused one will ever end.
#[gpui::test]
fn a_press_after_a_refused_list_asks_again(cx: &mut TestAppContext) {
    let (handle, heard_by, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open_thread_panel(&workspace, cx, 2);
    for asked in 1..=2 {
        workspace
            .update_in(cx, |ws, window, cx| {
                ws.host_request(HostRequest::NextUnreadThread, panel.raw(), window, cx)
            })
            .expect("the move is taken");
        cx.run_until_parked();
        assert_eq!(heard(&heard_by, "open_list").len(), asked);
        list_update(&workspace, cx, ListUpdate::Failed);
    }
}

/// Room 1's thread list takes `update` from the actor.
fn list_update(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, update: ListUpdate) {
    let room = RoomKey(1);
    thread_event(workspace, cx, ThreadEvent::List { room, update });
}

/// A list asked for again is a new one: once the user opens the room's
/// thread list, a move pressed in the thread panel waits for the new list's
/// first page, also when the old list's `Idle` comes late (TH-15).
#[gpui::test]
fn a_list_asked_for_again_is_waited_for(cx: &mut TestAppContext) {
    let (handle, heard_by, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open_thread_panel(&workspace, cx, 2);
    let page = || {
        ListUpdate::Entries(vec![VectorDiff::Append {
            values: [entry(2, 3), entry(4, 2)].into_iter().collect(),
        }])
    };
    let empty = || {
        ListUpdate::Entries(vec![VectorDiff::Reset {
            values: eyeball_im::Vector::new(),
        }])
    };
    let idle = || ListUpdate::Paging(Paging::Idle { end: true });
    for update in [ListUpdate::Opened, empty(), page(), idle()] {
        list_update(&workspace, cx, update);
    }
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread_list(panel, 0, RoomKey(1), window, cx);
        ws.activate_panel(panel.raw(), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(heard(&heard_by, "open_list"), ["open_list 1"]);
    for update in [
        idle(),
        ListUpdate::Opened,
        empty(),
        ListUpdate::Paging(Paging::Loading),
    ] {
        list_update(&workspace, cx, update);
    }
    workspace
        .update_in(cx, |ws, window, cx| {
            ws.host_request(HostRequest::NextUnreadThread, panel.raw(), window, cx)
        })
        .expect("the move is taken");
    cx.run_until_parked();
    let waits = cx.update(|_, cx| workspace.read(cx).threads.unread_waits(panel.raw()));
    assert!(waits, "the new list has no page yet");
    for update in [page(), idle()] {
        list_update(&workspace, cx, update);
    }
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Thread(0, RoomKey(1), ThreadKey(4))
    );
}

/// A draft typed in the thread panel's composer while the move waits keeps
/// the panel: the move would drop the draft with the panel, so it is
/// dropped instead, and the notice says why.
#[gpui::test]
fn a_draft_typed_while_waiting_keeps_the_panel(cx: &mut TestAppContext) {
    let (workspace, panel, cx) = waits_with(cx, |ws, panel, window, cx| {
        let composer = ws.thread_composer(panel).expect("a composer");
        composer.update(cx, |state, cx| state.set_value("half a reply", window, cx));
    });
    let draft = cx.update(|_, cx| {
        let composer = workspace.read(cx).thread_composer(panel);
        composer.map(|composer| composer.read(cx).value().to_string())
    });
    assert_eq!(draft.as_deref(), Some("half a reply"), "the draft is kept");
}

/// So does a file under review there.
#[gpui::test]
fn a_file_attached_while_waiting_keeps_the_panel(cx: &mut TestAppContext) {
    let (workspace, panel, cx) = waits_with(cx, |ws, panel, window, cx| {
        ws.open_review(panel.raw(), vec![1], "fox.jpg".to_owned(), window, cx);
    });
    let kept = |ws: &Workspace, _: &gpui::App| ws.review_dialogs.dialogs.contains_key(&panel.raw());
    assert!(workspace.read_with(cx, kept));
}

/// A move to the next unread thread waits for the list while `write` leaves
/// something unsent in the thread's panel, which then stays. Gives the panel.
fn waits_with(
    cx: &mut TestAppContext,
    write: impl FnOnce(&mut Workspace, PanelId, &mut Window, &mut Context<'_, Workspace>),
) -> (Entity<Workspace>, PanelId, &mut VisualTestContext) {
    let (handle, heard_by, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open_thread_panel(&workspace, cx, 2);
    workspace
        .update_in(cx, |ws, window, cx| {
            ws.host_request(HostRequest::NextUnreadThread, panel.raw(), window, cx)
        })
        .expect("the move is taken");
    cx.run_until_parked();
    thread_event(
        &workspace,
        cx,
        ThreadEvent::List {
            room: RoomKey(1),
            update: ListUpdate::Paging(Paging::Loading),
        },
    );
    workspace.update_in(cx, |ws, window, cx| write(ws, panel, window, cx));
    cx.run_until_parked();
    for update in [
        ListUpdate::Entries(vec![VectorDiff::Reset {
            values: [entry(2, 3), entry(4, 2)].into_iter().collect(),
        }]),
        ListUpdate::Paging(Paging::Idle { end: true }),
    ] {
        thread_event(
            &workspace,
            cx,
            ThreadEvent::List {
                room: RoomKey(1),
                update,
            },
        );
    }
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Thread(0, RoomKey(1), ThreadKey(2)),
        "the panel with the draft stays"
    );
    assert!(
        !heard(&heard_by, "open ").contains(&"open 1 4".to_owned()),
        "the unread thread is not opened"
    );
    let (notice, waits) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (ws.notice.clone(), ws.threads.unread_waits(panel.raw()))
    });
    assert_eq!(notice.as_deref(), Some(KEPT_FOR_DRAFT));
    assert!(!waits, "the move was dropped");
    (workspace, panel, cx)
}

/// The composer of a thread is left as a room's (D863): by `escape` for the
/// newest message on screen, with nothing scrolled, and by `ctrl-up` for the
/// newest there is; `g b` goes back to the one selected before.
#[gpui::test]
fn a_threads_composer_is_left_as_a_rooms(cx: &mut TestAppContext) {
    let (handle, _heard, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open_thread_panel(&workspace, cx, 7);
    let rows = ThreadEvent::Timeline {
        room: RoomKey(1),
        thread: ThreadKey(7),
        diffs: vec![VectorDiff::Reset {
            values: (1..=300).map(|k| message_row(k, false)).collect(),
        }],
    };
    thread_event(&workspace, cx, rows);
    let press = |cx: &mut VisualTestContext, keys: &str| {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    };
    let selected = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).threads.selected_row(panel.raw()))
            .map(|row| row.0)
    };
    let write = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, Workspace::focus_composer);
        cx.run_until_parked();
    };
    let top = |cx: &mut VisualTestContext| {
        let list = cx.update(|_, cx| workspace.read(cx).threads.list_of(panel.raw()).cloned());
        let top = list.expect("the thread's list").logical_scroll_top();
        (top.item_ix, top.offset_in_item)
    };
    let mac = crate::keymap::host_os() == gpui::OperatingSystem::Mac;
    let up = if mac { "ctrl-alt-up" } else { "ctrl-up" };

    write(cx);
    press(cx, "escape");
    assert_eq!(
        selected(cx),
        Some(300),
        "at the end the newest is on screen"
    );
    workspace
        .update_in(cx, |ws, window, cx| {
            ws.host_request(HostRequest::SelectThreadRoot, panel.raw(), window, cx)
        })
        .expect("the root is selected");
    cx.run_until_parked();
    write(cx);
    let before = top(cx);
    press(cx, "escape");
    let seen = selected(cx).expect("a message is selected");
    assert!((2..100).contains(&seen), "{seen}");
    assert_eq!(top(cx), before, "nothing scrolls");
    press(cx, "g b");
    assert_eq!(selected(cx), Some(1));
    write(cx);
    press(cx, up);
    assert_eq!(selected(cx), Some(300));
    press(cx, up);
    assert_eq!(selected(cx), Some(299), "and from there by one");
    press(cx, "g b");
    assert_eq!(selected(cx), Some(1));
}

/// With motion a thread's messages slide where the keys lead, and follow
/// the newest from the end of the slide on (D1040).
#[gpui::test]
fn a_threads_messages_are_slid_to(cx: &mut TestAppContext) {
    let (handle, _heard, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    cx.simulate_resize(gpui::size(px(1200.), px(420.)));
    let panel = open_thread_panel(&workspace, cx, 7);
    let rows = ThreadEvent::Timeline {
        room: RoomKey(1),
        thread: ThreadKey(7),
        diffs: vec![VectorDiff::Reset {
            values: (1..=300).map(|k| message_row(k, false)).collect(),
        }],
    };
    thread_event(&workspace, cx, rows);
    let mac = crate::keymap::host_os() == gpui::OperatingSystem::Mac;
    let up = if mac { "ctrl-alt-up" } else { "ctrl-up" };
    workspace.update_in(cx, Workspace::focus_composer);
    cx.run_until_parked();
    cx.update(|_, cx| crate::os_window::pretend_less_motion(false, cx));
    let at_tail = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |ws, _| ws.threads.at_tail(panel.raw()))
    };
    let press = |cx: &mut VisualTestContext, key: &str| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        let on_its_way = !at_tail(cx);
        (on_its_way, super::smooth::frames(&workspace, cx))
    };
    let slid: usize = (0..20).map(|_| press(cx, up).1).sum();
    assert!(slid > 5, "the keys left the view: {slid}");
    assert!(!at_tail(cx));
    // From the composer the key leads to the newest message (D863).
    workspace.update_in(cx, Workspace::focus_composer);
    let (on_its_way, slid) = press(cx, up);
    assert!(on_its_way && slid > 5, "{slid}");
    assert!(at_tail(cx));
}

/// In the `vim` preset a thread's composer is the last lines of its
/// messages, as a room's (D566): `k` leads out over its first line, and the
/// next row after the newest is the composer, in Normal.
#[gpui::test]
fn a_threads_composer_is_its_last_lines(cx: &mut TestAppContext) {
    let (handle, _heard, _replies) = Recording::start(false, false);
    let (workspace, cx) = super::workspace_in(cx, vec![handle], KeymapPreset::Vim);
    let panel = open_thread_panel(&workspace, cx, 7);
    let rows = ThreadEvent::Timeline {
        room: RoomKey(1),
        thread: ThreadKey(7),
        diffs: vec![VectorDiff::Reset {
            values: (1..=5).map(|k| message_row(k, false)).collect(),
        }],
    };
    thread_event(&workspace, cx, rows);
    workspace.update_in(cx, Workspace::focus_composer);
    cx.run_until_parked();
    let state = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let ws = workspace.read(cx);
            let composer = ws.thread_composer(panel).expect("a composer");
            let writes = composer.read(cx).focus_handle(cx).is_focused(window);
            let row = ws.threads.selected_row(panel.raw()).map(|row| row.0);
            (writes, row)
        })
    };
    let next = |cx: &mut VisualTestContext| {
        workspace
            .update_in(cx, |ws, window, cx| {
                ws.host_request(HostRequest::SelectNextThread, panel.raw(), window, cx)
            })
            .expect("the move is taken");
        cx.run_until_parked();
    };
    cx.simulate_input("one");
    cx.simulate_keystrokes("escape 2 k");
    cx.run_until_parked();
    assert_eq!(state(cx), (false, Some(4)));
    next(cx);
    assert_eq!(state(cx), (false, Some(5)));
    next(cx);
    assert_eq!(state(cx), (true, Some(5)));
    cx.simulate_input("x");
    let draft = cx.update(|_, cx| {
        let composer = workspace.read(cx).thread_composer(panel);
        composer.expect("a composer").read(cx).value().to_string()
    });
    assert_eq!(draft, "on", "a letter is a command");
}

/// A thread panel draws its rows through a list that follows its thread's
/// mirror through the core's calls, and reports whether it shows its
/// newest row from that list: following its tail it does, and the focused
/// panel's account is handed a read permit naming the thread; scrolled up
/// it does not, so a new row asks for none, until the list follows its
/// tail again. A move of the selection to the root reveals it and stops
/// following. A diff that does not fit is reported and opens the thread
/// again.
#[gpui::test]
fn the_thread_panels_list_reports_its_tail(cx: &mut TestAppContext) {
    let (handle, heard_by, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    // The rows are there in the frame the panel is first drawn in: a
    // focused panel with no row yet is handed a read permit of its own
    // (SA-13 notes the newest row, here none), which this test does not
    // count.
    let panel = workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
        ws.threads.apply(
            0,
            ThreadEvent::Timeline {
                room: RoomKey(1),
                thread: ThreadKey(7),
                diffs: vec![VectorDiff::Reset {
                    values: (1..=300).map(|k| message_row(k, false)).collect(),
                }],
            },
        );
        ws.data_revision += 1;
        cx.notify();
        ws.layout.focused_panel()
    });
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| workspace.read(cx).panel_kind(panel)),
        PanelKind::Thread(0, RoomKey(1), ThreadKey(7))
    );
    let state = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            (
                ws.threads
                    .list_of(panel.raw())
                    .map(gpui::ListState::item_count),
                ws.threads.at_tail(panel.raw()),
            )
        })
    };
    assert_eq!(
        state(cx),
        (Some(300), true),
        "one item a row, following its tail"
    );
    assert_eq!(
        heard(&heard_by, "read"),
        ["read 1 7"],
        "at its tail, the focused thread panel's newest row is read"
    );

    // Scrolled up: a new row asks for no receipt.
    cx.update(|_, cx| {
        if let Some(list) = workspace.read(cx).threads.list_of(panel.raw()) {
            list.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
        }
    });
    workspace.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(state(cx), (Some(300), false), "scrolled up");
    thread_event(
        &workspace,
        cx,
        ThreadEvent::Timeline {
            room: RoomKey(1),
            thread: ThreadKey(7),
            diffs: vec![VectorDiff::PushBack {
                value: message_row(301, false),
            }],
        },
    );
    assert_eq!(state(cx), (Some(301), false));
    assert_eq!(
        heard(&heard_by, "read"),
        ["read 1 7"],
        "nothing read off the tail"
    );

    // Back at the tail: the new row is read.
    cx.update(|_, cx| {
        if let Some(list) = workspace.read(cx).threads.list_of(panel.raw()) {
            list.set_follow_mode(gpui::FollowMode::Tail);
        }
    });
    workspace.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(state(cx), (Some(301), true));
    assert_eq!(heard(&heard_by, "read"), ["read 1 7", "read 1 7"]);

    // The root selected: revealed, and the list stops following.
    workspace
        .update_in(cx, |ws, window, cx| {
            ws.host_request(HostRequest::SelectThreadRoot, panel.raw(), window, cx)
        })
        .expect("the root is selected");
    cx.run_until_parked();
    let selected = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(panel, cx) {
            Some(ModelSnap::Thread { selected, .. }) => selected,
            _ => None,
        }
    });
    assert_eq!(selected, Some(1));
    assert_eq!(state(cx), (Some(301), false), "the list left its tail");

    // A diff that does not fit changes neither the rows nor the list, and
    // the thread is opened again.
    let opened = heard(&heard_by, "open ").len();
    thread_event(
        &workspace,
        cx,
        ThreadEvent::Timeline {
            room: RoomKey(1),
            thread: ThreadKey(7),
            diffs: vec![VectorDiff::Remove { index: 999 }],
        },
    );
    assert_eq!(state(cx).0, Some(301));
    let status = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert!(status.is_some_and(|s| s.contains("out of step")));
    assert_eq!(heard(&heard_by, "open ").len(), opened + 1, "opened again");
}

/// What the focused thread panel waits to send, from its snapshot: the
/// send's name and the dialog's text.
fn waiting(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<(String, String)> {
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

/// Account 0's room 1 with thread 7's root among its loaded rows, which
/// the key pool shows from account 1's keys.
fn pooled_root(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update(cx, |ws, _| {
        let by = ws.accounts.get(1).map(|m| m.acct);
        let mut root = message_row(1, false);
        root.pool = by.map(|by| RowPool::Shown {
            by,
            room: RoomKey(1),
            shield: kyubi_matrix::account::rows::Shield::None,
        });
        root.thread = Some(RowThread::Root(Arc::new(RootSummary {
            thread: ThreadKey(7),
            replies: 1,
            latest: None,
            info: None,
        })));
        if let Some(model) = ws.accounts.get_mut(0) {
            model
                .timelines
                .insert(RoomKey(1), [root].into_iter().collect());
        }
    });
}

/// Sends `body` from thread panel `panel`, unconfirmed.
fn reply(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, panel: PanelId, body: &str) {
    let body = body.to_owned();
    workspace.update_in(cx, |ws, window, cx| {
        ws.dispatch_thread_send(panel, body.into(), false, window, cx);
    });
    cx.run_until_parked();
}

/// A thread panel opened other than from its root's row carries no
/// confirmation for a pooled root. A reply the actor refuses for it
/// (KS-24) waits behind the panel's dialog, which names the account whose
/// keys decrypted the root and the one the reply goes out as (D46);
/// `send_as::Confirm` sends that reply again confirmed. A send that
/// arrives while it waits is refused (SA-15), and the next reply asks
/// again; `send_as::Cancel` drops it unsent.
#[gpui::test]
fn a_reply_to_a_pooled_root_waits_for_its_confirmation(cx: &mut TestAppContext) {
    let (handle, _heard, sent) = Recording::start(false, true);
    let (other, _, _) = Recording::start(false, false);
    let (workspace, cx) = workspace_of(cx, vec![handle, other]);
    pooled_root(&workspace, cx);
    let panel = open_thread_panel(&workspace, cx, 7);

    reply(&workspace, cx, panel, "first");
    let (what, text) = waiting(&workspace, cx).expect("the reply waits");
    assert_eq!(what, POOLED_THREAD_REPLY);
    assert!(
        text.contains("Account 2"),
        "names the decrypting account: {text}"
    );
    assert!(text.contains("Account 1"), "and the one replying: {text}");

    reply(&workspace, cx, panel, "second");
    let status = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert_eq!(status.as_deref(), Some(SEND_WAITS), "the reason");
    let (what, _) = waiting(&workspace, cx).expect("still waits");
    assert_eq!(what, POOLED_THREAD_REPLY, "the reply that waited stays");

    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    assert_eq!(waiting(&workspace, cx), None, "answered");
    assert_eq!(
        replies(&sent),
        [
            ("first".to_owned(), false, false),
            ("second".to_owned(), false, false),
            ("first".to_owned(), false, true),
        ],
        "the confirmation sends the reply that waited, confirmed"
    );

    reply(&workspace, cx, panel, "third");
    let (what, _) = waiting(&workspace, cx).expect("the next reply asks again");
    assert_eq!(what, POOLED_THREAD_REPLY);
    cx.dispatch_action(send_as::Cancel);
    cx.run_until_parked();
    assert_eq!(waiting(&workspace, cx), None, "dropped");
    assert_eq!(replies(&sent).len(), 4, "the cancelled reply is not sent");
}

/// Under `writing.composer.confirm_send = always` a reply to a pooled root asks
/// twice, in the actor's order: first about the pooled root, then the
/// send-as confirmation. The second resend carries both answers, so
/// neither question comes again.
#[gpui::test]
fn a_reply_to_a_pooled_root_asks_before_the_send_as_check(cx: &mut TestAppContext) {
    let (handle, _heard, sent) = Recording::start(true, true);
    let (other, _, _) = Recording::start(false, false);
    let (workspace, cx) = workspace_of(cx, vec![handle, other]);
    pooled_root(&workspace, cx);
    let panel = open_thread_panel(&workspace, cx, 7);

    reply(&workspace, cx, panel, "a");
    let (what, _) = waiting(&workspace, cx).expect("the pooled root asks");
    assert_eq!(what, POOLED_THREAD_REPLY);
    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    let (what, _) = waiting(&workspace, cx).expect("then the send-as check asks");
    assert_eq!(what, "thread_reply");
    cx.dispatch_action(send_as::Confirm);
    cx.run_until_parked();
    assert_eq!(waiting(&workspace, cx), None, "answered");
    assert_eq!(
        replies(&sent),
        [
            ("a".to_owned(), false, false),
            ("a".to_owned(), false, true),
            ("a".to_owned(), true, true),
        ]
    );
}

/// The workspace itself decides when each account's actor is handed a read
/// permit, through the core's watch (SA-13): the focused timeline's account
/// gets one, once; the navigator taking focus, and a preview opened from
/// it, hand none, and the previewed panel's account gets nothing; focus
/// back on the timeline asks again; while the window is inactive a new row
/// asks nothing, and its activation asks again; and another account's
/// panel, focused, hands its own account the permit.
#[gpui::test]
fn the_workspace_hands_read_permits_only_for_the_focused_panel(cx: &mut TestAppContext) {
    let (first, first_heard, _) = Recording::start(false, false);
    let (second, second_heard, _) = Recording::start(false, false);
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    workspace.update(cx, |ws, _| {
        for model in &mut ws.accounts {
            model
                .timelines
                .insert(RoomKey(1), (1..=3).map(|k| message_row(k, false)).collect());
        }
    });
    let reads = |h: &Heard| heard(h, "read");

    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        reads(&first_heard),
        ["read 1 0"],
        "the focused timeline's account"
    );
    workspace.update(cx, |ws, cx| {
        ws.data_revision += 1;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(reads(&first_heard), ["read 1 0"], "asked once");

    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::Navigator, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::View(crate::views::ViewKind::Navigator)
    );
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(1, RoomKey(1), OpenKind::Preview, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::View(crate::views::ViewKind::Navigator),
        "a preview takes no focus"
    );
    assert_eq!(
        reads(&first_heard),
        ["read 1 0"],
        "nothing from the navigator"
    );
    let (previewed, status) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let previewed = ws
            .layout
            .panels()
            .into_iter()
            .any(|p| ws.panel_kind(p) == PanelKind::Timeline(1, RoomKey(1)));
        (previewed, ws.status.clone())
    });
    assert!(previewed, "the preview is open");
    assert_eq!(status, None, "and opened without a refusal");
    assert!(reads(&second_heard).is_empty(), "nothing for the preview");

    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Timeline(0, RoomKey(1))
    );
    assert_eq!(
        reads(&first_heard),
        ["read 1 0", "read 1 0"],
        "focus back on the timeline asks again"
    );

    cx.deactivate_window();
    super::feed(
        &workspace,
        cx,
        vec![VectorDiff::PushBack {
            value: message_row(4, false),
        }],
    );
    assert_eq!(
        reads(&first_heard).len(),
        2,
        "nothing while the window is inactive"
    );
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(reads(&first_heard).len(), 3, "the activation asks again");

    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(1, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Timeline(1, RoomKey(1))
    );
    assert_eq!(
        reads(&second_heard),
        ["read 1 0"],
        "its own account's permit"
    );
    assert_eq!(
        reads(&first_heard).len(),
        3,
        "and none for the other account"
    );
}

/// The absolute selects the two views' accessibility Click handlers
/// dispatch: `thread::SelectRow` selects a row the thread panel lists, by
/// key, and refuses one it does not list; `thread_list::Select` selects a
/// thread the list's filter shows. A focused thread panel gives the
/// announcer its room, as a timeline panel of the room does.
#[gpui::test]
fn thread_rows_and_entries_are_selected_by_key(cx: &mut TestAppContext) {
    use super::super::threads::actions::{Select, SelectRow};
    let (handle, _heard_by, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open_thread_panel(&workspace, cx, 2);
    thread_event(
        &workspace,
        cx,
        ThreadEvent::Timeline {
            room: RoomKey(1),
            thread: ThreadKey(2),
            diffs: vec![VectorDiff::Reset {
                values: (1..=3).map(|k| message_row(k, false)).collect(),
            }],
        },
    );
    let selected = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(
                    ModelSnap::Thread { selected, .. } | ModelSnap::ThreadList { selected, .. },
                ) => selected,
                _ => None,
            }
        })
    };
    let refused = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .status
                .as_ref()
                .is_some_and(|s| s.starts_with("Refused"))
        })
    };
    let focus = cx.update(|_, cx| workspace.read(cx).announce_focus());
    assert_eq!(
        focus.map(|f| (f.account, f.room)),
        Some((1, Some(1))),
        "the thread panel's room is the announcer's focus"
    );

    cx.dispatch_action(SelectRow { row: 2 });
    cx.run_until_parked();
    assert_eq!(selected(cx), Some(2));
    assert!(!refused(cx));
    cx.dispatch_action(SelectRow { row: 99 });
    cx.run_until_parked();
    // What a press or a script does next is for the row it named (B615).
    assert_eq!(selected(cx), None, "no row 99");
    assert!(refused(cx));

    workspace
        .update_in(cx, |ws, window, cx| {
            ws.host_request(HostRequest::OpenThreadList, panel.raw(), window, cx)
        })
        .expect("the thread list opens");
    cx.run_until_parked();
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::ThreadList(0, RoomKey(1))
    );
    thread_event(
        &workspace,
        cx,
        ThreadEvent::List {
            room: RoomKey(1),
            update: ListUpdate::Entries(vec![VectorDiff::Reset {
                values: [entry(1, 0), entry(2, 3), entry(3, 0)]
                    .into_iter()
                    .collect(),
            }]),
        },
    );
    cx.dispatch_action(Select { thread: 3 });
    cx.run_until_parked();
    assert_eq!(selected(cx), Some(3));
    cx.dispatch_action(Select { thread: 9 });
    cx.run_until_parked();
    assert_eq!(selected(cx), Some(3), "no thread 9");
    assert!(refused(cx));
}

/// A thread list longer than its panel scrolls: a selection moved to an
/// entry past the end brings it into view, and one moved back the first
/// (B155).
#[gpui::test]
fn a_long_thread_list_shows_the_selected_entry(cx: &mut TestAppContext) {
    use super::super::threads::actions::Select;
    let (handle, _heard_by, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open_thread_panel(&workspace, cx, 2);
    workspace
        .update_in(cx, |ws, window, cx| {
            ws.host_request(HostRequest::OpenThreadList, panel.raw(), window, cx)
        })
        .expect("the thread list opens");
    let values = (1..=200).map(|thread| entry(thread, 0)).collect();
    thread_event(
        &workspace,
        cx,
        ThreadEvent::List {
            room: RoomKey(1),
            update: ListUpdate::Entries(vec![VectorDiff::Reset { values }]),
        },
    );
    for thread in [200, 1, 120] {
        cx.dispatch_action(Select { thread });
        cx.run_until_parked();
        let (entry, window) = cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let end = format!(".entry.{thread}");
            let drawn = crate::a11y::Pressables::drawn(window, cx);
            let entry = drawn.iter().find(|d| d.id.ends_with(&end));
            let entry = entry.expect("the entry is drawn").bounds;
            (entry, window.viewport_size())
        });
        assert!(
            entry.top() >= px(0.) && entry.bottom() <= window.height,
            "thread {thread} is at {entry:?} in a window {window:?}"
        );
    }
}

/// Typing in a room asks for a typing notice through the focused panel's
/// account, and the end of the notice goes to that same account when focus
/// moves to the room through another one, whose draft was not touched.
#[gpui::test]
fn a_typing_notice_ends_in_the_account_that_started_it(cx: &mut TestAppContext) {
    let (first, first_heard, _) = Recording::start(false, false);
    let (second, second_heard, _) = Recording::start(false, false);
    let (workspace, cx) = workspace_of(cx, vec![first, second]);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let open = |cx: &mut VisualTestContext, account| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(account, RoomKey(1), OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
    };
    open(cx, 1);
    workspace.update_in(cx, Workspace::focus_composer);
    cx.run_until_parked();
    cx.simulate_input("a");
    cx.run_until_parked();
    assert_eq!(heard(&second_heard, "typing"), ["typing 1"]);
    assert!(heard(&second_heard, "stop_typing").is_empty(), "still on");

    open(cx, 0);
    assert_eq!(heard(&second_heard, "stop_typing"), ["stop_typing"]);
    for heard_by in [&first_heard, &second_heard] {
        assert_eq!(heard(heard_by, "another account's"), [""; 0]);
    }
    assert!(heard(&first_heard, "typing").is_empty(), "nothing typed");
    assert_eq!(heard(&first_heard, "stop_typing"), [""; 0]);
}

/// A click on a listed thread opens it, and one on a thread that has
/// left the list since it was drawn opens none, not the thread selected
/// before (B210). An entry's label names whoever started the thread, never
/// by a user ID (B211).
#[gpui::test]
fn a_click_opens_a_listed_thread_and_its_label_names_no_user_id(cx: &mut TestAppContext) {
    use super::super::threads_view::entry_label;
    let (handle, _heard_by, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open_thread_panel(&workspace, cx, 2);
    workspace
        .update_in(cx, |ws, window, cx| {
            ws.host_request(HostRequest::OpenThreadList, panel.raw(), window, cx)
        })
        .expect("the thread list opens");
    let mut nameless = entry(3, 0);
    nameless.root.name = "@carol:example.org".to_owned();
    nameless.root.id = None;
    assert!(
        entry_label(&entry(1, 0), RoomMentions::Mention, false)
            .starts_with("Carol: root 1, 1 reply")
    );
    let label = entry_label(&nameless, RoomMentions::Mention, false);
    assert!(!label.contains('@') && !label.contains("example.org"));
    let list = |threads: Vec<ThreadEntry>| ThreadEvent::List {
        room: RoomKey(1),
        update: ListUpdate::Entries(vec![VectorDiff::Reset {
            values: threads.into_iter().collect(),
        }]),
    };
    let entries = vec![entry(1, 0), entry(2, 3), nameless];
    thread_event(&workspace, cx, list(entries.clone()));
    let drawn = |cx: &mut VisualTestContext, end: &str| {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let drawn = crate::a11y::Pressables::drawn(window, cx);
            let entry = drawn.into_iter().find(|d| d.id.ends_with(end));
            entry.expect("the entry is drawn")
        })
    };
    cx.dispatch_action(super::super::threads::actions::Select { thread: 1 });
    cx.run_until_parked();
    let stale = drawn(cx, ".entry.3");
    thread_event(&workspace, cx, list(entries[..2].to_vec()));
    cx.update(|window, cx| (stale.press)(&gpui::ClickEvent::default(), window, cx));
    cx.run_until_parked();
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::ThreadList(0, RoomKey(1))
    );

    thread_event(&workspace, cx, list(entries));
    let at = drawn(cx, ".entry.3").bounds.center();
    cx.simulate_click(at, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        focused_kind(&workspace, cx),
        PanelKind::Thread(0, RoomKey(1), ThreadKey(3))
    );
}

/// A latest reply of several lines is one line under its root (D1250), as
/// high as one that has one line, and inside the frame around it.
#[gpui::test]
fn a_latest_reply_of_several_lines_is_one_line(cx: &mut TestAppContext) {
    let (handle, _heard, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let p = workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        ws.layout.focused_panel().raw()
    });
    let mut line = |text: &str| {
        let mut root = message_row(1, false);
        root.thread = Some(RowThread::Root(Arc::new(RootSummary {
            thread: ThreadKey(7),
            replies: 2,
            latest: Some(ReplyPreview {
                shown: QuoteShown::Own,
                sender_name: "Dave".to_owned(),
                text: Some(QuoteText::Said(text.to_owned())),
                ..ReplyPreview::default()
            }),
            info: None,
        })));
        workspace.update(cx, |ws, cx| {
            let values = std::iter::once(root).collect();
            let model = ws.accounts.get_mut(0).expect("the account");
            let batch = model.apply_timeline(RoomKey(1), vec![VectorDiff::Reset { values }], &[]);
            ws.timeline_batch(0, RoomKey(1), &batch, cx);
        });
        cx.run_until_parked();
        let bounds = |selector: String, cx: &mut VisualTestContext| {
            cx.debug_bounds(selector.leak()).expect("it is drawn")
        };
        let latest = bounds(format!("thread-{p}-1-latest"), cx);
        let row = bounds(format!("row-{p}-1-frame"), cx);
        assert!(latest.bottom() <= row.bottom(), "{latest:?} in {row:?}");
        latest.size.height
    };
    let one = line("a reply");
    assert_eq!(line("a reply\n\nwith more\nand more"), one);
}

/// The row selected in a thread panel stays selected as rows come and go,
/// and the nearest row left is selected once it is gone, as on a timeline
/// panel (TL-8 to TL-10; B479). A row chosen before the thread's rows came
/// waits for them.
#[gpui::test]
fn the_selection_goes_to_the_nearest_row_left(cx: &mut TestAppContext) {
    let (handle, _heard_by, _replies) = Recording::start(false, false);
    let (workspace, cx) = workspace(cx, handle);
    let panel = open_thread_panel(&workspace, cx, 7).raw();
    let after = |cx: &mut VisualTestContext, diff: VectorDiff<TimelineRow>| {
        workspace.update(cx, |ws, cx| {
            let event = ThreadEvent::Timeline {
                room: RoomKey(1),
                thread: ThreadKey(7),
                diffs: vec![diff],
            };
            ws.account_event(0, AccountEvent::Threads(event), cx);
        });
        cx.run_until_parked();
        cx.update(|_, cx| workspace.read(cx).threads.selected_row(panel))
            .map(|row| row.0)
    };
    workspace.update(cx, |ws, _| ws.threads.select(panel, RowKey(5)));
    let rows = VectorDiff::Reset {
        values: (1..=8).map(|k| message_row(k, false)).collect(),
    };
    assert_eq!(after(cx, rows), Some(5), "its rows came");
    assert_eq!(
        after(cx, VectorDiff::PopFront),
        Some(5),
        "an older row went"
    );
    assert_eq!(after(cx, VectorDiff::Remove { index: 3 }), Some(6));
    assert_eq!(after(cx, VectorDiff::Truncate { length: 3 }), Some(4));
    assert_eq!(after(cx, VectorDiff::Clear), None, "none is left");
}
