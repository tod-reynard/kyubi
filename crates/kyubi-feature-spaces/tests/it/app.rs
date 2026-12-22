// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The module inside GPUI: every default binding builds against the
//! registered actions and parses, so none is dropped into
//! `BindingFailures` at startup; each action's handler hands the view host
//! its own request for the panel it ran on, with the panel's account; and
//! only the action that opens a browser is meant for the navigator.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Action, App, Context, FocusHandle, InteractiveElement as _, IntoElement, KeyContext,
    ParentElement as _, Render, TestAppContext, Window, div,
};
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_feature_api::FeatureModule as _;
use kyubi_feature_api::actions::ActionCx;
use kyubi_feature_api::host::{HostError, HostRequest, ViewHost, ViewHostGlobal};
use kyubi_feature_api::registry::Modules;
use kyubi_feature_spaces::{
    AddChild, CancelEdit, CancelJoin, CancelLeave, ClosePreview, Collapse, ConfirmEdit,
    ConfirmJoin, ConfirmLeave, Expand, ID, Join, Leave, LoadMore, NextAccount, NextEditor, Open,
    OpenBrowser, PrevAccount, Preview, RemoveChild, SelectNext, SelectPrev, Spaces,
    ToggleHomeSpace, ToggleLeaveRoom,
};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::storage::AcctId;

#[gpui::test]
fn every_default_binding_loads(cx: &mut TestAppContext) {
    cx.update(|cx| {
        for spec in Spaces.keybindings() {
            if let Err(e) = spec.load(cx) {
                unreachable!("{} in {} did not load: {e}", spec.keystrokes, spec.context);
            }
        }
    });
}

/// An account that takes every command and does nothing.
struct FakeAccount;

impl AccountHandle for FakeAccount {
    fn acct(&self) -> AcctId {
        AcctId::new_random()
    }

    fn command(&self, _command: Command) -> Result<(), ActorGone> {
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A view host that records each request with the panel it was for.
#[derive(Default)]
struct Recorder(RefCell<Vec<(HostRequest, u64, bool)>>);

impl ViewHost for Recorder {
    fn request(
        &self,
        request: HostRequest,
        cx: &ActionCx,
        _window: &mut Window,
        _app: &mut App,
    ) -> Result<(), HostError> {
        self.0
            .borrow_mut()
            .push((request, cx.panel, cx.room.is_none()));
        Ok(())
    }
}

struct Browser {
    focus: FocusHandle,
}

impl Render for Browser {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        let modules = Modules::freeze([&Spaces as &'static dyn kyubi_feature_api::FeatureModule]);
        let account: Arc<dyn AccountHandle> = Arc::new(FakeAccount);
        let active = Resolution {
            active: true,
            tier: ServerTier::Spec,
            reason: GateReason::Active(ServerTier::Spec),
        };
        let body = div()
            .id("browser")
            .key_context("Navigation SpaceBrowser")
            .track_focus(&self.focus);
        modules
            .install_actions(body, &[(ID, active)], &account, None, 7)
            .child("browser")
    }
}

/// Each action on a browser panel hands the host its own request, for
/// the panel it ran on and with no room: the browser's context is an
/// account and a space.
#[gpui::test]
fn each_action_hands_the_host_its_request(cx: &mut TestAppContext) {
    let recorder = Rc::new(Recorder::default());
    let host = Rc::clone(&recorder);
    cx.update(|cx| cx.set_global(ViewHostGlobal(host as Rc<dyn ViewHost>)));
    let (_view, cx) = cx.add_window_view(|window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Browser { focus }
    });
    cx.run_until_parked();
    let sent: [(Box<dyn Action>, HostRequest); 24] = [
        (Box::new(OpenBrowser), HostRequest::OpenSpaceBrowser),
        (Box::new(SelectNext), HostRequest::SelectNextSpaceChild),
        (Box::new(SelectPrev), HostRequest::SelectPrevSpaceChild),
        (Box::new(Open), HostRequest::OpenSpaceChild),
        (Box::new(LoadMore), HostRequest::LoadMoreSpaceChildren),
        (Box::new(Join), HostRequest::JoinSpaceChild),
        (Box::new(ConfirmJoin), HostRequest::ConfirmJoinSpaceChild),
        (Box::new(CancelJoin), HostRequest::CancelJoinSpaceChild),
        (Box::new(NextAccount), HostRequest::BrowseSpaceAsNext),
        (Box::new(PrevAccount), HostRequest::BrowseSpaceAsPrev),
        (Box::new(Preview), HostRequest::PreviewSpaceChild),
        (Box::new(ClosePreview), HostRequest::CloseSpacePreview),
        (Box::new(Leave), HostRequest::LeaveSpace),
        (Box::new(ToggleLeaveRoom), HostRequest::ToggleLeaveRoom),
        (Box::new(ConfirmLeave), HostRequest::ConfirmLeaveSpace),
        (Box::new(CancelLeave), HostRequest::CancelLeaveSpace),
        (Box::new(AddChild), HostRequest::AddSpaceChild),
        (Box::new(RemoveChild), HostRequest::RemoveSpaceChild),
        (Box::new(NextEditor), HostRequest::NextSpaceEditor),
        (Box::new(ConfirmEdit), HostRequest::ConfirmSpaceEdit),
        (Box::new(CancelEdit), HostRequest::CancelSpaceEdit),
        (Box::new(Expand), HostRequest::ExpandSpaceChild),
        (Box::new(Collapse), HostRequest::CollapseSpaceChild),
        (Box::new(ToggleHomeSpace), HostRequest::ToggleHomeSpace),
    ];
    for (action, _) in &sent {
        cx.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
    }
    let got = recorder.0.borrow().clone();
    let want: Vec<_> = sent.iter().map(|(_, r)| (*r, 7, true)).collect();
    assert_eq!(got, want);
}

/// On the navigator, whose key context is `Navigation Navigator`, only
/// `spaces::OpenBrowser` is meant for the panel, so `kyubi-ui` installs
/// that one alone there; on a browser every action is, the answers to a
/// question only while the browser asks it.
#[test]
fn only_the_opening_action_is_meant_for_the_navigator() {
    let modules = Modules::freeze([&Spaces as &'static dyn kyubi_feature_api::FeatureModule]);
    let navigator = KeyContext::parse("Navigation Navigator").expect("a key context");
    let browser = KeyContext::parse("Navigation SpaceBrowser").expect("a key context");
    let timeline = KeyContext::parse("Timeline").expect("a key context");
    let on_navigator: Vec<&str> = modules
        .actions()
        .iter()
        .filter(|a| a.meant_for(&navigator))
        .map(|a| a.name)
        .collect();
    assert_eq!(on_navigator, ["spaces::OpenBrowser"]);
    let answers: Vec<&str> = modules
        .actions()
        .iter()
        .filter(|a| !a.meant_for(&browser))
        .map(|a| a.name)
        .collect();
    assert_eq!(
        answers,
        [
            "spaces::ConfirmJoin",
            "spaces::CancelJoin",
            "spaces::ClosePreview",
            "spaces::ToggleLeaveRoom",
            "spaces::ConfirmLeave",
            "spaces::CancelLeave",
            "spaces::NextEditor",
            "spaces::ConfirmEdit",
            "spaces::CancelEdit",
            "spaces::ToggleHomeSpace"
        ]
    );
    let asking =
        KeyContext::parse("Navigation SpaceBrowser confirming previewing leaving editing home")
            .expect("a key context");
    assert!(modules.actions().iter().all(|a| a.meant_for(&asking)));
    assert!(!modules.actions().iter().any(|a| a.meant_for(&timeline)));
}
