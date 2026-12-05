// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A poll send that `composer.confirm_send` asks about: the module carries
//! the actor's answer to the view host, which holds the send behind its
//! confirmation, and the confirmation sends it again carrying the user's
//! confirmation for the panel's account (accounts-and-crypto.md, Never
//! sending from the wrong account). A send the actor takes is not held.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{
    App, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    TestAppContext, Window, div,
};
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_feature_api::actions::ActionCx;
use kyubi_feature_api::host::{HeldSend, HostError, HostRequest, ViewHost, ViewHostGlobal};
use kyubi_feature_api::registry::Modules;
use kyubi_feature_polls::{Create, End, ID, Polls, Vote};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::polls::{PollCommand, PollError};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;

/// What the fake actor saw of each poll send: its kind and whether it
/// carried a confirmation, and for which account.
type Seen = Arc<Mutex<Vec<(&'static str, Option<AcctId>)>>>;

/// An actor whose `composer.confirm_send` asks before every send: it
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
            row: 4,
            answer: "a".to_owned(),
        }),
        Box::new(End { row: 4 }),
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
