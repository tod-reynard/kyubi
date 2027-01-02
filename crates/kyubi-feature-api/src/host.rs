// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bridge from a module's action handlers to the views `kyubi-ui`
//! hosts for it
//! ([features-and-mscs.md, Shape of a feature module](../../../docs/features-and-mscs.md#shape-of-a-feature-module)).
//!
//! A view that needs `kyubi-ui`'s timeline, composer or list components,
//! such as the thread panel, the thread list and the space browser, or
//! that opens a panel, is hosted in `kyubi-ui`,
//! and the module never reaches `kyubi-ui`'s internals. The module's action
//! handler, installed only where its gate is open, turns its action into a
//! [`HostRequest`] and passes it with its [`ActionCx`] to [`request`]. The
//! host carries it out as layout edits and account commands for the
//! panel the handler ran on: the panel names the account, the room and the
//! selected row, so the account is never a "current account" (D11).
//!
//! `kyubi-ui` installs the host as the [`ViewHostGlobal`] global. The
//! requests are typed rather than strings, so a misspelt request does not
//! compile; a module that needs another one adds its variant here.

use std::rc::Rc;

use gpui::{App, Global, Window};
use kyubi_core::broadcast::Relations;
use kyubi_matrix::account::rows::RowKey;
use kyubi_matrix::account::threads::ThreadKey;

use crate::actions::ActionCx;

/// What a module's handler asks of a hosted view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostRequest {
    /// Open the thread of the panel's selected event, or start one on it,
    /// in the timeline's thread place (`threads::Open`). In a thread list,
    /// open the selected thread.
    OpenThread,
    /// Focus the thread panel's composer (`threads::ReplyInThread`).
    ReplyInThread,
    /// Close the thread panel and focus its parent timeline
    /// (`threads::Close`).
    CloseThread,
    /// Subscribe to or unsubscribe from the panel's thread, or the thread
    /// list's selected thread (`threads::ToggleSubscription`).
    ToggleThreadSubscription,
    /// Select the next thread with something unread in the thread list,
    /// or open it from a thread panel (`threads::NextUnread`).
    NextUnreadThread,
    /// As [`Self::NextUnreadThread`], backwards (`threads::PrevUnread`).
    PrevUnreadThread,
    /// Open the thread selected in the threads at a timeline's side where
    /// `messages.threads.open_in` does not say: in a tab for a split, or in a split
    /// for a tab (`threads::OpenOther`).
    OpenThreadElsewhere,
    /// Open the room's thread list in a panel of its own
    /// (`threads::OpenList`).
    OpenThreadList,
    /// Show the room's threads at the timeline's side, in place of its
    /// members, or hide them (`threads::ToggleList`).
    ToggleThreadSidebar,
    /// Put the keys in the threads at the timeline's side, showing them if
    /// they are hidden (`threads::FocusList`).
    FocusThreadSidebar,
    /// Select the thread's root in a thread panel (`threads::SelectRoot`).
    SelectThreadRoot,
    /// Focus the parent room's timeline panel, opening it if closed
    /// (`threads::FocusParent`).
    FocusParentTimeline,
    /// Send a read receipt for the panel's thread, or the thread list's
    /// selected thread (`threads::MarkRead`).
    MarkThreadRead,
    /// Toggle the thread list's filter between every thread and the
    /// user's own (`threads::ToggleFilter`).
    ToggleThreadFilter,
    /// Load the thread list's next page (`threads::LoadMore`).
    LoadMoreThreads,
    /// Select the next thread of the thread list, or the next row of a
    /// thread panel (`threads::SelectNext`).
    SelectNextThread,
    /// As [`Self::SelectNextThread`], backwards (`threads::SelectPrev`).
    SelectPrevThread,
    /// Pin the timeline's selected row (`pins::Pin`).
    PinSelected,
    /// Unpin the selected entry of the timeline's pinned-events list, or
    /// else its selected row (`pins::Unpin`).
    UnpinSelected,
    /// Open the report dialog for the panel's room
    /// (`reporting::ReportRoom`).
    ReportRoom,
    /// Open the report dialog for the timeline's selected row
    /// (`reporting::ReportEvent`).
    ReportSelectedEvent,
    /// Open the report dialog for the sender of the timeline's selected
    /// row (`reporting::ReportUser`).
    ReportSelectedSender,
    /// Open the space browser of the navigator's space tab, through the
    /// browsed account, or of the subspace selected in a space browser,
    /// through that browser's account (`spaces::OpenBrowser`).
    OpenSpaceBrowser,
    /// Select the space browser's next child; reaching the last loads the
    /// next page (`spaces::SelectNext`).
    SelectNextSpaceChild,
    /// As [`Self::SelectNextSpaceChild`], backwards (`spaces::SelectPrev`).
    SelectPrevSpaceChild,
    /// Open the space browser's selected child: a joined room's timeline,
    /// a subspace's own browser, or the join question for an unjoined room
    /// (`spaces::Open`).
    OpenSpaceChild,
    /// Load the next page of the space's hierarchy (`spaces::LoadMore`).
    LoadMoreSpaceChildren,
    /// Ask to join the selected child through the panel's account
    /// (`spaces::Join`).
    JoinSpaceChild,
    /// Join the child the browser asked about (`spaces::ConfirmJoin`).
    ConfirmJoinSpaceChild,
    /// Do not join it (`spaces::CancelJoin`).
    CancelJoinSpaceChild,
    /// Browse the space as the next account of the rail
    /// (`spaces::NextAccount`).
    BrowseSpaceAsNext,
    /// As [`Self::BrowseSpaceAsNext`], backwards (`spaces::PrevAccount`).
    BrowseSpaceAsPrev,
    /// Show a summary of the space browser's selected child, through the
    /// panel's account (`spaces::Preview`).
    PreviewSpaceChild,
    /// Close the summary (`spaces::ClosePreview`).
    CloseSpacePreview,
    /// Ask to leave the browser's space, listing the rooms under it the
    /// panel's account has joined, to leave with it or not
    /// (`spaces::Leave`).
    LeaveSpace,
    /// Choose, or no longer choose, the leave question's selected room to
    /// leave with the space (`spaces::ToggleLeaveRoom`).
    ToggleLeaveRoom,
    /// Leave the space and the chosen rooms (`spaces::ConfirmLeave`).
    ConfirmLeaveSpace,
    /// Do not leave (`spaces::CancelLeave`).
    CancelLeaveSpace,
    /// Ask to add a room to the browser's space, through a local account
    /// the core lets edit it (`spaces::AddChild`, D63).
    AddSpaceChild,
    /// Ask to remove the browser's selected child from its space, through
    /// a local account the core lets edit it (`spaces::RemoveChild`).
    RemoveSpaceChild,
    /// Offer the next account the core lets edit the space
    /// (`spaces::NextEditor`).
    NextSpaceEditor,
    /// Also make the browser's space the home space of the room to add, or
    /// not (`spaces::ToggleHomeSpace`).
    ToggleHomeSpace,
    /// Go on with the edit: choose the room to add, add it, or remove the
    /// child (`spaces::ConfirmEdit`).
    ConfirmSpaceEdit,
    /// Do not edit the space (`spaces::CancelEdit`).
    CancelSpaceEdit,
    /// Show the selected subspace's children in place, under it, paged
    /// through the panel's account (`spaces::Expand`).
    ExpandSpaceChild,
    /// Stop showing the selected subspace's children in place, or, on a
    /// child shown in place, its parent's (`spaces::Collapse`).
    CollapseSpaceChild,
    /// Open the dialog that drafts a new poll in the panel's room
    /// (`polls::Create` given no question).
    OpenPollDialog,
}

/// Why a request was not carried out. The messages name no identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HostError {
    /// No view host is installed: a build without `kyubi-ui`, or a test.
    #[error("no view host is installed")]
    NoHost,
    /// The panel does not take this request.
    #[error("this panel does not take that request")]
    NotHere,
    /// The panel has nothing selected for the request.
    #[error("nothing is selected")]
    NothingSelected,
    /// The request acts on a row another account's keys decrypted, which
    /// asks the user first (D46), and the view offers no confirmation for it.
    #[error("that row was decrypted with another account's keys")]
    NeedsConfirmation,
    /// The request waits on a decision not built yet.
    #[error("this is not built yet")]
    NotBuilt,
    /// Another send waits behind the panel's confirmation, so the send
    /// handed to it is refused and not held (D70).
    #[error("another send waits for confirmation in this panel")]
    SendWaits,
}

/// A module's send that `writing.composer.confirm_send` asks the user about
/// (the actor answered `SendError::ConfirmSend`). The host keeps it in
/// the panel the action ran in, behind the confirmation dialog that names
/// the panel's account (`send_as::Confirm`, `send_as::Cancel`), as it keeps
/// a timeline's own sends. On the confirmation it calls `resend`, which
/// sends the command again carrying the user's confirmation for that
/// account; on a cancel it drops it.
pub struct HeldSend {
    /// What is held, as the dialog and the snapshot name it: `poll`,
    /// `poll_response` or `poll_end`.
    pub kind: &'static str,
    /// Sends it again with the confirmation.
    pub resend: Resend,
}

/// What sends a held send again, with the user's confirmation.
pub type Resend = Box<dyn FnOnce(&mut Window, &mut App)>;

impl std::fmt::Debug for HeldSend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeldSend")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Where a module's action runs: what the panel has selected, and the
/// thread a thread panel shows. A module's handler reads it for an action
/// that acts on the selected row when it names none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PanelPlace {
    /// The panel's selected row, by its interned key.
    pub selected: Option<RowKey>,
    /// The thread of a thread panel; `None` in a room's timeline.
    pub thread: Option<ThreadKey>,
}

/// One message for several rooms, as `broadcast::Open` asks the host to
/// begin it (D132). `Debug` prints no text.
#[derive(Clone, PartialEq, Eq)]
pub struct Broadcast {
    /// The message; the panel's draft where there is none.
    pub text: Option<String>,
    /// The open panels it goes to without the picker; the picker opens where
    /// there are none.
    pub to: Option<Relations>,
}

impl std::fmt::Debug for Broadcast {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Broadcast")
            .field("text", &self.text.is_some())
            .field("picks", &self.to.is_none())
            .finish()
    }
}

/// The views `kyubi-ui` hosts for modules.
pub trait ViewHost {
    /// Carries out `request` for the panel `cx` names.
    ///
    /// # Errors
    ///
    /// [`HostError`] when the panel does not take the request.
    fn request(
        &self,
        request: HostRequest,
        cx: &ActionCx,
        window: &mut Window,
        app: &mut App,
    ) -> Result<(), HostError>;

    /// Keeps `held` in the panel `cx` names, behind the confirmation of a
    /// send.
    ///
    /// # Errors
    ///
    /// [`HostError::NotHere`] when the panel shows no such confirmation,
    /// which is what a host without one answers, and
    /// [`HostError::SendWaits`] when another send waits there already: the
    /// host refuses `held` and does not keep it (D70).
    fn hold_send(
        &self,
        held: HeldSend,
        cx: &ActionCx,
        window: &mut Window,
        app: &mut App,
    ) -> Result<(), HostError> {
        let _unused = (held, cx, window, app);
        Err(HostError::NotHere)
    }

    /// Begins a broadcast from the panel the second argument names: opens
    /// the picker of its rooms, or sends it to the open panels it names,
    /// asking first where the user is to be asked (D132).
    ///
    /// # Errors
    ///
    /// [`HostError::NotHere`] when the panel has no composer, which is what
    /// a host without the picker answers.
    fn broadcast(
        &self,
        _broadcast: Broadcast,
        _cx: &ActionCx,
        _window: &mut Window,
        _app: &mut App,
    ) -> Result<(), HostError> {
        Err(HostError::NotHere)
    }

    /// The selection and thread of the panel `cx` names.
    ///
    /// # Errors
    ///
    /// [`HostError::NotHere`] when the panel has no rows, which is what a
    /// host without panels answers.
    fn place(&self, _cx: &ActionCx, _window: &Window, _app: &App) -> Result<PanelPlace, HostError> {
        Err(HostError::NotHere)
    }

    /// Shows `text` in the status line of the panel's window: why an
    /// action the module ran did nothing. The text names no identifier.
    ///
    /// # Errors
    ///
    /// [`HostError::NotHere`] where the host has no status line.
    fn tell(
        &self,
        text: String,
        _cx: &ActionCx,
        _window: &mut Window,
        _app: &mut App,
    ) -> Result<(), HostError> {
        drop(text);
        Err(HostError::NotHere)
    }
}

/// The installed view host.
fn installed(app: &App) -> Result<Rc<dyn ViewHost>, HostError> {
    app.try_global::<ViewHostGlobal>()
        .map(|g| Rc::clone(&g.0))
        .ok_or(HostError::NoHost)
}

/// The selection and thread of the panel `cx` names, from the installed
/// view host.
///
/// # Errors
///
/// [`HostError::NoHost`] without one, else the host's answer.
pub fn place(cx: &ActionCx, window: &Window, app: &App) -> Result<PanelPlace, HostError> {
    installed(app)?.place(cx, window, app)
}

/// Shows `text` in the status line, through the installed view host.
///
/// # Errors
///
/// [`HostError::NoHost`] without one, else the host's answer.
pub fn tell(
    text: String,
    cx: &ActionCx,
    window: &mut Window,
    app: &mut App,
) -> Result<(), HostError> {
    installed(app)?.tell(text, cx, window, app)
}

/// The installed view host, as a GPUI global.
pub struct ViewHostGlobal(pub Rc<dyn ViewHost>);

impl Global for ViewHostGlobal {}

/// Passes `request` to the installed view host.
///
/// # Errors
///
/// [`HostError::NoHost`] without one, else the host's answer.
pub fn request(
    request: HostRequest,
    cx: &ActionCx,
    window: &mut Window,
    app: &mut App,
) -> Result<(), HostError> {
    let host = app
        .try_global::<ViewHostGlobal>()
        .map(|g| Rc::clone(&g.0))
        .ok_or(HostError::NoHost)?;
    host.request(request, cx, window, app)
}

/// Passes `held` to the installed view host, to wait for the user's
/// confirmation in the panel `cx` names.
///
/// # Errors
///
/// [`HostError::NoHost`] without one, else the host's answer.
pub fn hold_send(
    held: HeldSend,
    cx: &ActionCx,
    window: &mut Window,
    app: &mut App,
) -> Result<(), HostError> {
    let host = app
        .try_global::<ViewHostGlobal>()
        .map(|g| Rc::clone(&g.0))
        .ok_or(HostError::NoHost)?;
    host.hold_send(held, cx, window, app)
}

/// Passes `broadcast` to the installed view host.
///
/// # Errors
///
/// [`HostError::NoHost`] without one, else the host's answer.
pub fn broadcast(
    broadcast: Broadcast,
    cx: &ActionCx,
    window: &mut Window,
    app: &mut App,
) -> Result<(), HostError> {
    installed(app)?.broadcast(broadcast, cx, window, app)
}
