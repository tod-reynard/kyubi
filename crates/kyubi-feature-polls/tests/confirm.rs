// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A poll send that `writing.composer.confirm_send` asks about: the module carries
//! the actor's answer to the view host, which holds the send behind its
//! confirmation, and the confirmation sends it again carrying the user's
//! confirmation for the panel's account (accounts-and-crypto.md, Never
//! sending from the wrong account). A send the actor takes is not held.
//!
//! The same panel shows the rest of what the module asks of the view host:
//! a vote or end given no row acts on the panel's selected row, in its
//! thread; `polls::Create` given no question asks for the dialog; and a
//! send the actor refuses is told in the status line.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{
    App, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    TestAppContext, Window, div,
};
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_feature_api::actions::ActionCx;
use kyubi_feature_api::host::{
    HeldSend, HostError, HostRequest, PanelPlace, ViewHost, ViewHostGlobal,
};
use kyubi_feature_api::registry::Modules;
use kyubi_feature_polls::{Create, End, ID, Polls, Vote};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::poll_start::AnswerRef;
use kyubi_matrix::account::polls::{PollCommand, PollError};
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;

/// What the fake actor saw of each poll send: its kind and whether it
/// carried a confirmation, and for which account.
type Seen = Arc<Mutex<Vec<(&'static str, Option<AcctId>)>>>;

/// An actor whose `writing.composer.confirm_send` asks before every send: it
/// answers an unconfirmed send `ConfirmSend` and queues a confirmed one,
/// as the core's `send_check` does for `always` (SA-6).
struct Asking {
    acct: AcctId,
    seen: Seen,
}

impl AccountHandle for Asking {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let Command::Polls(command) = command else {
            return Ok(());
        };
        let (kind, send_as, done) = match command {
            PollCommand::Create { send_as, done, .. } => ("create", send_as, done),
            PollCommand::Respond { send_as, done, .. } => ("respond", send_as, done),
            PollCommand::End { send_as, done, .. } => ("end", send_as, done),
            PollCommand::Room { .. } => return Ok(()),
        };
        if let Ok(mut seen) = self.seen.lock() {
            seen.push((kind, send_as.confirmed_for));
        }
        let answer = if send_as.confirmed_for == Some(self.acct) {
            Ok(())
        } else {
            Err(PollError::SendAs(SendError::ConfirmSend))
        };
        let _answered = done.send(answer);
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A view host that holds what it is given, with the panel it was for.
#[derive(Default)]
struct Holder(RefCell<Vec<(HeldSend, u64)>>);

impl ViewHost for Holder {
    fn request(
        &self,
        _request: HostRequest,
        _cx: &ActionCx,
        _window: &mut Window,
        _app: &mut App,
    ) -> Result<(), HostError> {
        Ok(())
    }

    fn hold_send(
        &self,
        held: HeldSend,
        cx: &ActionCx,
        _window: &mut Window,
        _app: &mut App,
    ) -> Result<(), HostError> {
        self.0.borrow_mut().push((held, cx.panel));
        Ok(())
    }
}

/// A timeline panel of (the asking account, room 3), panel 9, with the
/// module's handlers.
struct Panel {
    focus: FocusHandle,
    account: Arc<dyn AccountHandle>,
}

impl Render for Panel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        let modules = Modules::freeze([&Polls as &'static dyn kyubi_feature_api::FeatureModule]);
        let active = Resolution {
            active: true,
            tier: ServerTier::Unstable,
            reason: GateReason::Active(ServerTier::Unstable),
        };
        let body = div()
            .id("timeline")
            .key_context("Timeline")
            .track_focus(&self.focus);
        modules
            .install_actions(body, &[(ID, active)], &self.account, Some(RoomKey(3)), 9)
            .child("timeline")
    }
}

/// Every default binding builds against the registered actions and
/// parses, so none is dropped at startup.
#[gpui::test]
fn every_default_binding_loads(cx: &mut TestAppContext) {
    use kyubi_feature_api::FeatureModule as _;
    cx.update(|cx| {
        for spec in Polls.keybindings() {
            if let Err(e) = spec.load(cx) {
                unreachable!("{} in {} did not load: {e}", spec.keystrokes, spec.context);
            }
        }
    });
}

/// Each poll action the actor answers `ConfirmSend` waits in its panel
/// with the host, named by its kind; the host's confirmation sends it
/// again, confirmed for the panel's account, and that send is not held.
#[gpui::test]
fn a_poll_send_waits_for_the_confirmation_and_goes_out_confirmed(cx: &mut TestAppContext) {
    let acct = AcctId::new_random();
    let seen = Seen::default();
    let holder = Rc::new(Holder::default());
    let host = Rc::clone(&holder);
    cx.update(|cx| cx.set_global(ViewHostGlobal(host as Rc<dyn ViewHost>)));
    let account: Arc<dyn AccountHandle> = Arc::new(Asking {
        acct,
        seen: Arc::clone(&seen),
    });
    let (_view, cx) = cx.add_window_view(|window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Panel { focus, account }
    });
    cx.run_until_parked();
    let actions: [Box<dyn gpui::Action>; 3] = [
        Box::new(Vote {
            row: Some(4),
            answer: Some("a".to_owned()),
            number: None,
        }),
        Box::new(End { row: Some(4) }),
        Box::new(Create {
            question: "Lunch?".to_owned(),
            answers: vec!["Yes".to_owned(), "No".to_owned()],
            undisclosed: false,
            max_selections: 1,
        }),
    ];
    for action in &actions {
        cx.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
    }
    cx.run_until_parked();
    let held: Vec<(&'static str, u64)> = holder
        .0
        .borrow()
        .iter()
        .map(|(h, panel)| (h.kind, *panel))
        .collect();
    assert_eq!(
        held,
        [("poll_response", 9), ("poll_end", 9), ("poll", 9)],
        "each refused send waits in its panel"
    );

    // The confirmation: the host sends each again.
    let waiting: Vec<HeldSend> = holder.0.borrow_mut().drain(..).map(|(h, _)| h).collect();
    for held in waiting {
        cx.update(|window, cx| (held.resend)(window, cx));
    }
    cx.run_until_parked();
    assert!(holder.0.borrow().is_empty(), "a confirmed send is not held");
    let sends = seen.lock().map_or_else(|_| Vec::new(), |s| s.clone());
    assert_eq!(
        sends,
        [
            ("respond", None),
            ("end", None),
            ("create", None),
            ("respond", Some(acct)),
            ("end", Some(acct)),
            ("create", Some(acct)),
        ]
    );
}

/// What a fake actor saw of each send: the row, thread and answer it
/// named.
type Targets = Arc<Mutex<Vec<(RowKey, Option<ThreadKey>, Option<AnswerRef>)>>>;

/// An actor that records each vote and end and refuses it as closed.
struct Refusing {
    acct: AcctId,
    seen: Targets,
}

impl AccountHandle for Refusing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let Command::Polls(command) = command else {
            return Ok(());
        };
        let (seen, done) = match command {
            PollCommand::Respond {
                row,
                thread,
                answer,
                done,
                ..
            } => ((row, thread, Some(answer)), done),
            PollCommand::End {
                row, thread, done, ..
            } => ((row, thread, None), done),
            PollCommand::Create { .. } | PollCommand::Room { .. } => return Ok(()),
        };
        if let Ok(mut all) = self.seen.lock() {
            all.push(seen);
        }
        let _answered = done.send(Err(PollError::Ballot(
            kyubi_core::poll::BallotRefusal::Closed,
        )));
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A view host whose panel is a thread panel with a row selected, and
/// that records the requests and the status lines it is given.
#[derive(Default)]
struct Placing {
    requests: RefCell<Vec<HostRequest>>,
    told: RefCell<Vec<String>>,
}

impl ViewHost for Placing {
    fn request(
        &self,
        request: HostRequest,
        _cx: &ActionCx,
        _window: &mut Window,
        _app: &mut App,
    ) -> Result<(), HostError> {
        self.requests.borrow_mut().push(request);
        Ok(())
    }

    fn place(&self, _cx: &ActionCx, _window: &Window, _app: &App) -> Result<PanelPlace, HostError> {
        Ok(PanelPlace {
            selected: Some(RowKey(6)),
            thread: Some(ThreadKey(2)),
        })
    }

    fn tell(
        &self,
        text: String,
        _cx: &ActionCx,
        _window: &mut Window,
        _app: &mut App,
    ) -> Result<(), HostError> {
        self.told.borrow_mut().push(text);
        Ok(())
    }
}

/// A vote by number and an end given no row act on the panel's selected
/// row in its thread; a vote naming its row keeps it; `polls::Create` with
/// no question asks the host for the dialog and sends nothing; and the
/// actor's refusal reaches the status line.
#[gpui::test]
fn actions_without_a_row_act_on_the_selection(cx: &mut TestAppContext) {
    let seen = Targets::default();
    let host = Rc::new(Placing::default());
    let global = Rc::clone(&host);
    cx.update(|cx| cx.set_global(ViewHostGlobal(global as Rc<dyn ViewHost>)));
    let account: Arc<dyn AccountHandle> = Arc::new(Refusing {
        acct: AcctId::new_random(),
        seen: Arc::clone(&seen),
    });
    let (_view, cx) = cx.add_window_view(|window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Panel { focus, account }
    });
    cx.run_until_parked();
    let actions: [Box<dyn gpui::Action>; 4] = [
        Box::new(Vote {
            number: Some(2),
            ..Vote::default()
        }),
        Box::new(Vote {
            row: Some(4),
            answer: Some("a".to_owned()),
            number: None,
        }),
        Box::new(End::default()),
        Box::new(Create {
            question: String::new(),
            answers: Vec::new(),
            undisclosed: false,
            max_selections: 1,
        }),
    ];
    for action in &actions {
        cx.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
    }
    cx.run_until_parked();
    let sent = seen.lock().map_or_else(|_| Vec::new(), |s| s.clone());
    let thread = Some(ThreadKey(2));
    assert_eq!(
        sent,
        [
            (RowKey(6), thread, Some(AnswerRef::Number(2))),
            (RowKey(4), thread, Some(AnswerRef::Id("a".to_owned()))),
            (RowKey(6), thread, None),
        ]
    );
    assert_eq!(*host.requests.borrow(), [HostRequest::OpenPollDialog]);
    assert_eq!(
        *host.told.borrow(),
        ["Poll not sent: the poll has ended"; 3],
        "each refusal is told"
    );
}

/// An actor whose `writing.composer.confirm_send` asks before every send, and that
/// refuses the confirmed one as the core's `may_end` does an end by a user
/// who may not end the poll.
struct AskingThenRefusing {
    acct: AcctId,
}

impl AccountHandle for AskingThenRefusing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let Command::Polls(PollCommand::End { send_as, done, .. }) = command else {
            return Ok(());
        };
        let answer = if send_as.confirmed_for == Some(self.acct) {
            Err(PollError::NotAllowed)
        } else {
            Err(PollError::SendAs(SendError::ConfirmSend))
        };
        let _answered = done.send(answer);
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A view host that holds what it is given and records the status lines it
/// is told.
#[derive(Default)]
struct HoldingTeller {
    held: RefCell<Vec<HeldSend>>,
    told: RefCell<Vec<String>>,
}

impl ViewHost for HoldingTeller {
    fn request(
        &self,
        _request: HostRequest,
        _cx: &ActionCx,
        _window: &mut Window,
        _app: &mut App,
    ) -> Result<(), HostError> {
        Ok(())
    }

    fn hold_send(
        &self,
        held: HeldSend,
        _cx: &ActionCx,
        _window: &mut Window,
        _app: &mut App,
    ) -> Result<(), HostError> {
        self.held.borrow_mut().push(held);
        Ok(())
    }

    fn tell(
        &self,
        text: String,
        _cx: &ActionCx,
        _window: &mut Window,
        _app: &mut App,
    ) -> Result<(), HostError> {
        self.told.borrow_mut().push(text);
        Ok(())
    }
}

/// A poll send that fails after the user confirmed it is told in the
/// status line, and is not held again: the end waits for the confirmation
/// with nothing told, and its confirmed resend, which the actor refuses,
/// says why.
#[gpui::test]
fn a_poll_send_that_fails_after_the_confirmation_is_told(cx: &mut TestAppContext) {
    let host = Rc::new(HoldingTeller::default());
    let global = Rc::clone(&host);
    cx.update(|cx| cx.set_global(ViewHostGlobal(global as Rc<dyn ViewHost>)));
    let account: Arc<dyn AccountHandle> = Arc::new(AskingThenRefusing {
        acct: AcctId::new_random(),
    });
    let (_view, cx) = cx.add_window_view(|window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Panel { focus, account }
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.dispatch_action(Box::new(End { row: Some(4) }), cx));
    cx.run_until_parked();
    assert!(host.told.borrow().is_empty(), "nothing told while it waits");
    let waiting: Vec<HeldSend> = host.held.borrow_mut().drain(..).collect();
    assert_eq!(
        waiting.iter().map(|h| h.kind).collect::<Vec<_>>(),
        ["poll_end"]
    );
    for held in waiting {
        cx.update(|window, cx| (held.resend)(window, cx));
    }
    cx.run_until_parked();
    assert!(host.held.borrow().is_empty(), "not held again");
    assert_eq!(
        *host.told.borrow(),
        [format!("Poll not sent: {}", PollError::NotAllowed)],
        "the refusal after the confirmation is told"
    );
}
