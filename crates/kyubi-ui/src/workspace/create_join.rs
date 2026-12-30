// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The navigator's dialog that creates a room or a space, or opens an
//! address ([D177](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Navigator](../../../../docs/ui-and-keyboard.md#navigator)).
//!
//! `navigator::OpenCreateJoin` (the `+` under the spaces) opens it in place
//! of the room tree, for the account the navigator browses, which it names.
//! It has three pages, each with one field: a new room, a new space, and an
//! address. `tab` and `shift-tab` go between the pages, `secondary-e` turns a new
//! room's encryption off and on, `secondary-shift-e` that of its name and
//! topic where `labs.encrypted_state` offers it (D1093), `enter` does what
//! the page's button says, and `escape` closes the dialog. Browsing another account or space closes
//! it too.
//!
//! Nothing is sent before `create_join::Submit`. A creation is the actor's
//! (`kyubi_matrix::account::new_room`, inventory row 49). An address goes
//! the way of a link in a message (LA-8 to LA-10), read by the core's
//! parser alone ([`address_link`]); the dialog is the question LA-9 asks,
//! so the link is sent as confirmed, and the button says what it will do.
//!
//! What was created or joined opens, and the navigator shows it once the
//! account lists it (`Workspace::settle_arrival`). An outcome reaches only
//! the dialog that sent it; when that one is closed, the status line tells.
//! The dialog logs nothing that was typed, the accessibility tree reads no
//! value from its fields, and the snapshot says only how long they are.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use kyubi_core::ids::{MatrixUri, UriKind};
use kyubi_core::layout::OpenKind;
use kyubi_core::navigator::Step;
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::knocking::Place;
use kyubi_matrix::account::links::{LinkCommand, LinkError, LinkOutcome, LinkTarget, link_reply};
use kyubi_matrix::account::new_room::{
    CreateError, CreateOutcome, CreateRoom, Created, Encrypts, NewRoomKind, create_reply,
};
use kyubi_matrix::account::reach::OwnAsked;
use kyubi_matrix::account::read_only::HeldBack;
use kyubi_matrix::account::rows::RoomKey;

use super::knocking::{From, Wish};
use super::link_opener::linked_user;
use super::navigator_view::id_wrap;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{Workspace, id_draw, move_in};
use crate::a11y::{self, Pressable as _};
use crate::features::account_switch;
use crate::scroll::scrolled;
use crate::theme::{RADIUS_CONTROL, scaled, spaced};
use crate::views::ViewKind;

/// What the user is told where a new room's encrypted name didn't go out.
const UNNAMED: &str = "The room was created, but its name could not be sent encrypted, so it \
                       has none yet. Give it one under Manage.";

/// The setting that offers to encrypt a room's name and topic.
pub(super) const ENCRYPTED_STATE: &str = "labs.encrypted_state";

/// The dialog's actions, and the one that opens it.
pub mod actions {
    gpui::actions!(
        navigator,
        [
            /// Create a room or a space, or join one by its address, with
            /// the account the navigator browses.
            OpenCreateJoin,
        ]
    );
    gpui::actions!(
        create_join,
        [
            /// Go to the dialog's next page: a new room, a new space, an
            /// address.
            NextPage,
            /// Go to the dialog's previous page.
            PrevPage,
            /// Turn encryption off for the new room, or on again.
            ToggleEncryption,
            /// Encrypt the new room's name and topic too, or not, where
            /// `labs.encrypted_state` offers it.
            ToggleStateEncryption,
            /// Create the room or the space, join the room, or start the
            /// chat: what the page's button says.
            Submit,
            /// Close the dialog. What was sent already goes on.
            Cancel,
        ]
    );

    /// Go to one page of the dialog.
    #[expect(
        clippy::unsafe_derive_deserialize,
        reason = "gpui's Action derive adds the unsafe code; the type holds plain data"
    )]
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = create_join)]
    pub struct ShowPage {
        /// `room`, `space` or `address`.
        pub page: super::Page,
    }
}

/// What a dialog created or joined, on its way into the navigator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Arriving {
    /// The account that has it.
    account: usize,
    /// The room or the space.
    room: RoomKey,
    /// Whether it was made as a space.
    space: bool,
    /// Whether the navigator showed it as a room already.
    shown: bool,
}

impl Arriving {
    /// What just came, not shown yet.
    pub(super) fn new(account: usize, room: RoomKey, space: bool) -> Self {
        Self {
            account,
            room,
            space,
            shown: false,
        }
    }
}

/// A page of the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Page {
    /// A new room.
    Room,
    /// A new space.
    Space,
    /// The address of a room or a user.
    Address,
}

impl Page {
    const ALL: [Self; 3] = [Self::Room, Self::Space, Self::Address];

    fn key(self) -> &'static str {
        match self {
            Self::Room => "room",
            Self::Space => "space",
            Self::Address => "address",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Room => "New room",
            Self::Space => "New space",
            Self::Address => "Join",
        }
    }
}

/// One of the dialog's actions, as [`Workspace::create_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CreateAct {
    Move(Step),
    Show(Page),
    ToggleEncryption,
    ToggleStateEncryption,
    Submit,
    Cancel,
}

/// Why the dialog is still open after a try.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Problem {
    /// The name is empty; nothing was sent.
    Empty,
    /// The address is none the core's parser reads; nothing was sent.
    Address,
    /// The account's actor is gone; nothing was sent.
    Stopped,
    /// The creation failed, or may have.
    Create(CreateError),
    /// The join or the chat failed.
    Link(SharedString),
    /// The address names another of the user's own accounts, which the
    /// button starts a chat with when it is pressed again (D821).
    Own {
        /// The address it was asked of.
        address: String,
        asked: OwnAsked,
    },
}

impl Problem {
    fn name(&self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Address => "address",
            Self::Stopped => "stopped",
            Self::Create(error) => error.name(),
            Self::Link(_) => "link",
            Self::Own { .. } => "own_account",
        }
    }

    fn text(&self) -> SharedString {
        match self {
            Self::Empty => "Enter a name.".into(),
            Self::Address => "Enter an address such as #room:example.org or \
                              @name:example.org, or a matrix.to link."
                .into(),
            Self::Stopped => "The account is not connected. Nothing was sent.".into(),
            // The dialog names the accounts (`own_text`).
            Self::Own { .. } => "This is another account of yours. Nothing was sent.".into(),
            Self::Create(error) => match error {
                CreateError::Request => "The request could not be written. Nothing was sent.",
                CreateError::NotAllowed => "The homeserver does not let this account create it.",
                CreateError::TooManyTries => {
                    "The homeserver wants a pause before another try. Wait a few minutes."
                }
                CreateError::Refused => "The homeserver refused to create it.",
                CreateError::Unclear => {
                    "No answer came back, and the homeserver may have created it. Look for \
                     it in the room list before another try."
                }
                CreateError::HeldBack(HeldBack::ReadOnly) => {
                    "This account is read-only (composer.read_only). Nothing was sent."
                }
                CreateError::HeldBack(HeldBack::Unread) => {
                    "Whether this account is read-only could not be read. Nothing was sent."
                }
                // Of a message into a room that is there.
                CreateError::HeldBack(
                    HeldBack::IdentityBroken
                    | HeldBack::VerificationLapsed
                    | HeldBack::IdentityUnread
                    | HeldBack::IdentityMoved,
                ) => "Nothing was sent.",
            }
            .into(),
            Self::Link(text) => text.clone(),
        }
    }
}

/// The open dialog.
pub(super) struct CreateJoin {
    /// Which of the window's dialogs it is, so that an outcome never
    /// reaches a later one.
    pub(super) id: u64,
    /// The navigator it is drawn in.
    panel: u64,
    /// The account it acts through: the one browsed when it opened.
    account: usize,
    page: Page,
    /// The name of the new room or space.
    name: Entity<InputState>,
    address: Entity<InputState>,
    encrypted: bool,
    /// Whether the user wants the room's name and topic encrypted too.
    encrypted_state: bool,
    sending: bool,
    problem: Option<Problem>,
    /// The button's word follows the address as it is typed.
    _changes: Subscription,
}

impl CreateJoin {
    fn field(&self) -> &Entity<InputState> {
        match self.page {
            Page::Room | Page::Space => &self.name,
            Page::Address => &self.address,
        }
    }

    /// What the user agrees to by asking for `typed` again: what the dialog
    /// said of an account of theirs at that address.
    fn agrees(&self, typed: &str) -> Option<OwnAsked> {
        match self.problem.as_ref()? {
            Problem::Own { address, asked } if address == typed => Some(*asked),
            _ => None,
        }
    }
}

/// The dialog, without its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateJoinSnap {
    /// `room`, `space` or `address`.
    pub page: &'static str,
    /// How many characters the page's field holds.
    pub chars: usize,
    /// Whether a new room will be encrypted.
    pub encrypted: bool,
    /// Whether its name and topic will be too, where that is offered.
    pub encrypted_state: Option<bool>,
    /// The word on the button.
    pub submit: &'static str,
    /// Whether what was asked is out.
    pub sending: bool,
    /// Why the last try did nothing, or may have done something.
    pub problem: Option<&'static str>,
}

/// The Matrix link of what the user typed as an address. An identifier
/// becomes the `matrix.to` link that names it, with the characters that end
/// or escape a part of a link escaped; anything else is taken for a link.
/// Whether it names anything is the core's parser's answer (ID-9, ID-12).
pub(super) fn address_link(typed: &str) -> String {
    let typed = typed.trim();
    if !typed.starts_with(['#', '@', '!']) {
        return typed.to_owned();
    }
    let mut link = "https://matrix.to/#/".to_owned();
    for c in typed.chars() {
        match c {
            '%' => link.push_str("%25"),
            '/' => link.push_str("%2F"),
            '?' => link.push_str("%3F"),
            c => link.push(c),
        }
    }
    link
}

/// The word on the button of the address page.
fn address_verb(typed: &str) -> &'static str {
    match MatrixUri::parse_link(&address_link(typed)).map(|uri| uri.kind()) {
        Some(UriKind::User) => "Start a chat",
        _ => "Join",
    }
}

/// A field of the dialog. No value is exposed: a name is the user's text,
/// and an address an identifier.
fn field(
    (label, placeholder): (&'static str, &'static str),
    id: String,
    window: &mut Window,
    cx: &mut Context<'_, Workspace>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx).placeholder(placeholder);
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some(label.into()))
                .with_accessibility_id(Some(id.into()))
                .with_value_exposed(false),
        );
        state
    })
}

impl Workspace {
    /// `navigator::OpenCreateJoin`: the navigator with the dialog open and
    /// its field focused. One that is open already keeps what was typed.
    pub(super) fn open_create_join(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let account = self.nav.account;
        if self.accounts.get(account).is_none_or(|m| m.removed) {
            self.status = Some("Refused: there is no account to create or join with".into());
            cx.notify();
            return;
        }
        self.open_view(ViewKind::Navigator, window, cx);
        if self.navigator.create.is_none() {
            let panel = self.layout.focused_panel().raw();
            let base = format!("kyubi.panel.navigator.{panel}.create_join");
            let name = field(("Name", "Name"), format!("{base}.name"), window, cx);
            let address = field(
                ("Address", "#room:example.org"),
                format!("{base}.address"),
                window,
                cx,
            );
            let changes = cx.subscribe(&address, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.data_revision += 1;
                    cx.notify();
                }
            });
            self.navigator.dialogs += 1;
            self.navigator.create = Some(CreateJoin {
                id: self.navigator.dialogs,
                panel,
                account,
                page: Page::Room,
                name,
                address,
                encrypted: true,
                encrypted_state: false,
                sending: false,
                problem: None,
                _changes: changes,
            });
        }
        self.status = None;
        self.data_revision += 1;
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// Whether the navigator shows the dialog in place of its tree.
    pub(super) fn creating(&self) -> bool {
        self.navigator.create.is_some()
    }

    /// Closes the dialog because the user browses something else; the next
    /// frame gives the navigator its keys back.
    pub(super) fn drop_create_join(&mut self) {
        self.navigator.arriving = None;
        self.navigator.refocus |= self.navigator.create.take().is_some();
    }

    /// Forgets the dialog of a navigator that is gone. `live` lists the
    /// open panels' raw IDs. What was sent goes on.
    pub(super) fn keep_create_join(&mut self, live: &[u64]) {
        let gone = |dialog: &CreateJoin| !live.contains(&dialog.panel);
        if self.navigator.create.as_ref().is_some_and(gone) {
            self.navigator.create = None;
        }
    }

    /// The dialog's field, which has the keys while the navigator has them.
    pub(super) fn create_focus(&self, cx: &App) -> Option<FocusHandle> {
        let dialog = self.navigator.create.as_ref()?;
        Some(dialog.field().read(cx).focus_handle(cx))
    }

    /// Carries out one of the dialog's actions.
    pub(super) fn create_step(
        &mut self,
        act: CreateAct,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(dialog) = self.navigator.create.as_mut() else {
            return;
        };
        let page = match act {
            CreateAct::Submit => {
                self.submit_create(window, cx);
                return;
            }
            CreateAct::Cancel => {
                self.navigator.create = None;
                None
            }
            CreateAct::ToggleEncryption => {
                if dialog.page == Page::Room && !dialog.sending {
                    dialog.encrypted = !dialog.encrypted;
                }
                None
            }
            CreateAct::ToggleStateEncryption => {
                let offered = self.offers_encrypted_state(cx).is_some();
                if let Some(dialog) = self.navigator.create.as_mut()
                    && offered
                    && !dialog.sending
                {
                    dialog.encrypted_state = !dialog.encrypted_state;
                }
                None
            }
            CreateAct::Show(page) => Some(page),
            CreateAct::Move(step) => {
                let at = Page::ALL.iter().position(|p| *p == dialog.page);
                move_in(at, Page::ALL.len(), step).and_then(|to| Page::ALL.get(to).copied())
            }
        };
        if let (Some(page), Some(dialog)) = (page, self.navigator.create.as_mut())
            && page != dialog.page
            && !dialog.sending
        {
            dialog.page = page;
            dialog.problem = None;
        }
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `create_join::Submit`: checks what the page holds and sends it.
    fn submit_create(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(dialog) = self.navigator.create.as_ref() else {
            return;
        };
        if dialog.sending {
            self.status = Some("Refused: the last request is still running".into());
            cx.notify();
            return;
        }
        let text = dialog.field().read(cx).value().trim().to_owned();
        let problem = match dialog.page {
            Page::Room | Page::Space if text.is_empty() => Some(Problem::Empty),
            Page::Room => {
                let encrypts = match (dialog.encrypted, self.offers_encrypted_state(cx)) {
                    (false, _) => Encrypts::Nothing,
                    (true, Some(true)) => Encrypts::MessagesAndState,
                    (true, _) => Encrypts::Messages,
                };
                self.send_create(text, NewRoomKind::Room { encrypts }, window, cx)
            }
            Page::Space => self.send_create(text, NewRoomKind::Space, window, cx),
            Page::Address => self.send_address(&text, window, cx),
        };
        if let Some(dialog) = self.navigator.create.as_mut() {
            dialog.sending = problem.is_none();
            dialog.problem = problem;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Asks the dialog's account to create a room. Gives why nothing was
    /// sent.
    fn send_create(
        &self,
        name: String,
        kind: NewRoomKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Problem> {
        let dialog = self.navigator.create.as_ref()?;
        let (account, id) = (dialog.account, dialog.id);
        let (done, answer) = create_reply();
        let command = Command::CreateRoom(CreateRoom { name, kind, done });
        if !self.send_from_dialog(account, command) {
            return Some(Problem::Stopped);
        }
        cx.spawn_in(window, async move |this, cx| {
            let outcome: Option<CreateOutcome> = answer.await.ok();
            let _updated = this.in_place(cx, |this, window, cx| {
                match outcome {
                    Some(Ok(Created { room, named })) => {
                        let space = kind == NewRoomKind::Space;
                        let arriving = Arriving::new(account, room, space);
                        if this.create_done(id, arriving, window, cx) && !space {
                            this.open_room(account, room, OpenKind::Target, window, cx);
                        }
                        if !named {
                            this.status = Some(StatusLine::failed(UNNAMED));
                        }
                    }
                    Some(Err(error)) => this.create_failed(id, Problem::Create(error)),
                    // The actor took the command and stopped before it
                    // answered: the request may have gone out.
                    None => this.create_failed(id, Problem::Create(CreateError::Unclear)),
                }
                cx.notify();
            });
        })
        .detach();
        None
    }

    /// Opens what the address names through the dialog's account, joining
    /// it or starting the chat where the account has none. Gives why
    /// nothing was sent.
    fn send_address(
        &self,
        typed: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Problem> {
        let dialog = self.navigator.create.as_ref()?;
        let (account, id) = (dialog.account, dialog.id);
        let href = address_link(typed);
        if MatrixUri::parse_link(&href).is_none() {
            return Some(Problem::Address);
        }
        let own = dialog.agrees(typed);
        let address = typed.to_owned();
        let panel = dialog.panel;
        let (done, answer) = link_reply();
        let command = Command::Links(LinkCommand::Open {
            href: href.clone(),
            // The dialog's button is the question (LA-9).
            confirmed: true,
            reason: None,
            own,
            done,
        });
        if !self.send_from_dialog(account, command) {
            return Some(Problem::Stopped);
        }
        cx.spawn_in(window, async move |this, cx| {
            let outcome: Option<LinkOutcome> = answer.await.ok();
            let _updated = this.in_place(cx, |this, window, cx| {
                match outcome {
                    Some(Ok(LinkTarget::Room { room, event })) => {
                        let arriving = Arriving::new(account, room, false);
                        if this.create_done(id, arriving, window, cx) {
                            this.open_room(account, room, OpenKind::Target, window, cx);
                            this.go_to_linked(account, room, event, window, cx);
                        }
                    }
                    // An account of the user's own is asked about where the
                    // dialog is still there to ask in; nothing was sent.
                    Some(Ok(LinkTarget::AskChat { own: Some(asked) })) => {
                        let open = this.navigator.create.as_ref();
                        if open.is_some_and(|d| d.id == id) {
                            this.create_failed(id, Problem::Own { address, asked });
                        }
                    }
                    // The core asks nothing else of a confirmed link (LA-9).
                    Some(Ok(LinkTarget::AskJoin | LinkTarget::AskChat { own: None })) => {
                        this.create_failed(id, Problem::Link("Nothing was opened.".into()));
                    }
                    // It may be a room that takes requests to join.
                    Some(Err(LinkError::JoinForbidden)) => {
                        let wish = Wish {
                            panel,
                            account,
                            place: Place::Link(href),
                            join_refused: true,
                            reason: String::new(),
                            from: From::Dialog(id),
                        };
                        this.ask_to_knock(wish, window, cx);
                    }
                    Some(Err(error)) => {
                        let text = sentence(&error.to_string());
                        this.create_failed(id, Problem::Link(text));
                    }
                    None => this.create_failed(
                        id,
                        Problem::Link(
                            "The account stopped before it answered. Look for the room in \
                             the list before another try."
                                .into(),
                        ),
                    ),
                }
                cx.notify();
            });
        })
        .detach();
        None
    }

    /// Gives `command` to `account`'s actor; whether it took it.
    fn send_from_dialog(&self, account: usize, command: Command) -> bool {
        self.accounts
            .get(account)
            .filter(|m| !m.removed)
            .is_some_and(|m| m.handle.command(command).is_ok())
    }

    /// The room's address in the open dialog, as a link, with the dialog's
    /// account and number; none on another page, for an address that names
    /// no room, or while the dialog waits.
    pub(super) fn create_address(&self, cx: &App) -> Option<(usize, u64, String)> {
        let dialog = self.navigator.create.as_ref()?;
        if dialog.page != Page::Address || dialog.sending {
            return None;
        }
        let href = super::room_preview::room_href(&dialog.address.read(cx).value())?;
        Some((dialog.account, dialog.id, href))
    }

    /// Whether dialog `id` waits for the homeserver, on behalf of a preview.
    pub(super) fn set_dialog_waiting(&mut self, id: u64, waits: bool) {
        if let Some(dialog) = self.navigator.create.as_mut().filter(|d| d.id == id) {
            dialog.sending = waits;
            dialog.problem = None;
        }
    }

    /// Dialog `id` asked for a preview, and it did not come.
    pub(super) fn preview_failed_in_dialog(&mut self, id: u64, why: &str) {
        self.create_failed(id, Problem::Link(sentence(why)));
    }

    /// Closes dialog `id`, whose preview opens. Whether it was still there.
    pub(super) fn close_create_dialog(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let open = self.navigator.create.as_ref().is_some_and(|d| d.id == id);
        if open {
            self.navigator.create = None;
            self.sync_focus(window, cx);
        }
        open
    }

    /// What dialog `id` asked for is there: the dialog closes, if it is
    /// still open, and the navigator shows the room once its account lists
    /// it, while the user has not gone on to browse something else. Whether
    /// the room may open and take the focus: only while the dialog is still
    /// open and has the keys, since focus moves only on what the user does
    /// (D11). Otherwise the status line says that the room is there.
    fn create_done(
        &mut self,
        id: u64,
        arriving: Arriving,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        self.data_revision += 1;
        let open = self.navigator.create.as_ref().is_some_and(|d| d.id == id);
        let watched = open
            && matches!(
                self.panel_kind(self.layout.focused_panel()),
                super::PanelKind::View(ViewKind::Navigator)
            );
        self.status = (!watched)
            .then(|| "What you asked for in the navigator is done: it is in the room list".into());
        if open {
            self.navigator.create = None;
            self.clear_nav_filter(window, cx);
            self.navigator.arriving = Some(arriving);
            self.sync_focus(window, cx);
            self.settle_arrival(cx);
        }
        watched
    }

    /// What dialog `id` asked for did not come: the dialog says why, or the
    /// status line where it is closed.
    pub(super) fn create_failed(&mut self, id: u64, problem: Problem) {
        self.data_revision += 1;
        match self.navigator.create.as_mut().filter(|d| d.id == id) {
            Some(dialog) => {
                dialog.sending = false;
                dialog.problem = Some(problem);
            }
            None => self.status = Some(StatusLine::failed(problem.text())),
        }
    }

    /// Shows a room that was created or joined from the dialog, once the
    /// browsed account lists it: a top-level space by its tab, any other
    /// where it stands. The list has a new room before a sync says that it
    /// is a space, so one made as a space waits for that, and what an
    /// address named is shown as a room and goes to its tab if it turns out
    /// to be a space.
    pub(super) fn settle_arrival(&mut self, cx: &mut Context<'_, Self>) {
        let Some(arriving) = self.navigator.arriving else {
            return;
        };
        let Arriving { account, room, .. } = arriving;
        let Some(model) = self
            .accounts
            .get(account)
            .filter(|_| account == self.nav.account)
        else {
            self.navigator.arriving = None;
            return;
        };
        let Some(entry) = model.rooms.iter().find(|e| e.room == room) else {
            return;
        };
        if entry.space {
            // A space gets its tab or its parent in a batch of its own.
            if model.strip.iter().any(|s| s.space == room) {
                self.browse_tab(Tab::Space(room), cx);
            } else if model
                .space_children
                .iter()
                .any(|s| s.children.contains(&room.0))
            {
                self.show_in_navigator(account, room, cx);
            } else {
                return;
            }
        } else {
            if !arriving.space && !arriving.shown {
                self.show_in_navigator(account, room, cx);
                self.navigator.arriving = Some(Arriving {
                    shown: true,
                    ..arriving
                });
            }
            return;
        }
        self.navigator.arriving = None;
    }

    /// The dialog of navigator `p`, while it is open.
    pub(super) fn render_create_join(&self, p: u64, cx: &App) -> Option<AnyElement> {
        let dialog = self.navigator.create.as_ref()?;
        let t = &self.tokens;
        let base = format!("kyubi.panel.navigator.{p}.create_join");
        let label = "Create or join";
        let who = self
            .accounts
            .get(dialog.account)
            .map(|a| id_draw::name_or_id(a.drawn_name(), a.drawn_id().is_some()));
        let mut at = 0;
        let pages = Page::ALL.map(|page| {
            at += 1;
            self.render_page_tab(p, page, (at, Page::ALL.len()), page == dialog.page)
        });
        let what = match dialog.page {
            Page::Room | Page::Space => "Name",
            Page::Address => "Address of a room, a space or a person",
        };
        let encryption = (dialog.page == Page::Room).then(|| {
            self.render_box(
                format!("{base}.encrypted"),
                "Encrypt its messages",
                dialog.encrypted,
                Box::new(actions::ToggleEncryption),
            )
        });
        let state_encryption = self.offers_encrypted_state(cx).map(|chosen| {
            self.render_box(
                format!("{base}.encrypted_state"),
                "Encrypt its name and topic too",
                chosen,
                Box::new(actions::ToggleStateEncryption),
            )
        });
        let notes = self.create_notes(dialog, cx).into_iter().map(|text| {
            div()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(text)
        });
        // The question about an own account goes once its address does.
        let typed = dialog.address.read(cx).value();
        let shown = dialog.problem.as_ref().filter(|problem| match problem {
            Problem::Own { address, .. } => address == typed.trim(),
            _ => true,
        });
        let problem = shown.map(|problem| {
            let (text, ids) = match problem {
                Problem::Own { address, asked } => {
                    let link = address_link(address);
                    let other = linked_user(&link);
                    let text = self.own_text(dialog.account, *asked, other.as_deref());
                    let ids = self.own_ids(dialog.account, other.as_deref());
                    (text, ids.into_iter().map(str::to_owned).collect())
                }
                _ => (problem.text().to_string().into(), Vec::new()),
            };
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            div()
                .id(SharedString::from(format!("create-problem-{p}")))
                .role(Role::Alert)
                .aria_label(text.label)
                .accessibility_id(format!("{base}.problem"))
                .text_size(scaled(12.))
                .text_color(t.warning)
                .child(id_wrap(
                    &text.drawn,
                    &ids,
                    &format!("create-problem-{p}-text"),
                ))
        });
        let form = div()
            .id(SharedString::from(format!("create-join-{p}")))
            .role(Role::Dialog)
            .aria_label(label)
            .accessibility_id(base.clone())
            .key_context("CreateJoin")
            .p(scaled(11.))
            .flex()
            .flex_col()
            .gap(scaled(11.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(scaled(14.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .children(who.map(|who| {
                        div()
                            .flex()
                            .flex_row()
                            .gap(scaled(4.))
                            .min_w_0()
                            .text_size(scaled(12.))
                            .text_color(t.text_muted)
                            .child("as")
                            .child(div().min_w_0().truncate().child(who))
                    })),
            )
            .child(
                div()
                    .id(SharedString::from(format!("create-pages-{p}")))
                    .role(Role::TabList)
                    .aria_label("What to do")
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(4.))
                    .children(pages),
            )
            .child(self.add_field(what, "CreateJoinField", dialog.field()))
            .children(encryption)
            .children(state_encryption)
            .children(notes)
            .children(problem)
            .child(self.render_create_buttons(p, &base, dialog, cx));
        let frame = div().flex_1().min_h_0();
        Some(scrolled(format!("create-join-{p}-scroll"), frame, form).into_any_element())
    }

    /// One page's tab.
    fn render_page_tab(
        &self,
        p: u64,
        page: Page,
        (at, of): (usize, usize),
        chosen: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let key = page.key();
        div()
            .id(SharedString::from(format!("create-page-{p}-{key}")))
            .role(Role::Tab)
            .aria_label(page.title())
            .aria_selected(chosen)
            .aria_position_in_set(at)
            .aria_size_of_set(of)
            .pressable(
                format!("kyubi.panel.navigator.{p}.create_join.page.{key}"),
                a11y::click_handler(None, Box::new(actions::ShowPage { page })),
            )
            .cursor_pointer()
            .px(scaled(8.))
            .py(spaced(4.))
            .rounded(RADIUS_CONTROL)
            .text_size(scaled(12.))
            .text_color(if chosen { t.text } else { t.text_muted })
            .when(chosen, |d| d.bg(t.selection))
            .when(!chosen, |d| d.hover(|d| d.bg(t.hover)))
            .child(page.title())
            .into_any_element()
    }

    /// Whether a new room's name and topic are to be encrypted; `None` where
    /// that isn't offered: on the other pages, in a room whose messages
    /// aren't, and while the account has `labs.encrypted_state` off.
    fn offers_encrypted_state(&self, cx: &App) -> Option<bool> {
        let dialog = self.navigator.create.as_ref()?;
        let acct = self.accounts.get(dialog.account)?.acct.to_string();
        let room = dialog.page == Page::Room && dialog.encrypted;
        let offered = room && account_switch(ENCRYPTED_STATE, &acct, cx);
        offered.then_some(dialog.encrypted_state)
    }

    /// A box that says what of a new room is encrypted.
    fn render_box(
        &self,
        id: String,
        label: &'static str,
        chosen: bool,
        action: Box<dyn gpui::Action>,
    ) -> AnyElement {
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::CheckBox)
            .aria_label(label)
            .aria_toggled(chosen.into())
            .pressable(id, a11y::click_handler(None, action))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .text_size(scaled(12.5))
            .child(self.tick_mark(chosen))
            .child(label)
            .into_any_element()
    }

    /// What the user should know before the button is pressed.
    fn create_notes(&self, dialog: &CreateJoin, cx: &App) -> Vec<&'static str> {
        let mut notes = Vec::new();
        match dialog.page {
            Page::Room => {
                notes.push(if self.offers_encrypted_state(cx) == Some(true) {
                    "Only people who are invited can join. The homeservers can't read the \
                     room's name and topic. They still see its members, who changed what kind \
                     of thing and when, and its picture. Most other Matrix apps show the room \
                     without a name, and so does an invitation to it. This can't be undone."
                } else if dialog.encrypted {
                    "Only people who are invited can join. The room's name is not encrypted: \
                     the members' homeservers can read it. Encryption cannot be turned off \
                     later."
                } else {
                    "Only people who are invited can join. The room's name and its messages \
                     are not encrypted: the members' homeservers can read them."
                });
                if matches!(self.nav.tab, Tab::Space(_)) {
                    notes.push(
                        "It is listed under Rooms outside spaces, not in the space shown here.",
                    );
                }
            }
            Page::Space => {
                notes.push(
                    "Only people who are invited can join. The space's name is not encrypted: \
                     the members' homeservers can read it.",
                );
                if matches!(self.nav.tab, Tab::Space(_)) {
                    notes.push("It becomes a space of its own, not part of the one shown here.");
                }
            }
            Page::Address => {
                notes.push(match address_verb(&dialog.address.read(cx).value()) {
                    "Start a chat" => {
                        "This invites the person to an encrypted chat, unless you have one \
                             with them already."
                    }
                    _ => "Its members and their homeservers will see that this account joined.",
                });
            }
        }
        notes
    }

    /// The button that carries on, and the one that closes the dialog.
    fn render_create_buttons(
        &self,
        p: u64,
        base: &str,
        dialog: &CreateJoin,
        cx: &App,
    ) -> gpui::Div {
        let t = &self.tokens;
        let row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.));
        let row = if dialog.sending {
            let text = "Waiting for the homeserver…";
            row.child(
                div()
                    .id(SharedString::from(format!("create-sending-{p}")))
                    .role(Role::Status)
                    .aria_label(text)
                    .accessibility_id(format!("{base}.sending"))
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(text),
            )
        } else {
            row.child(self.text_button(
                p,
                format!("{base}.submit"),
                submit_word(dialog, cx),
                true,
                Box::new(actions::Submit),
            ))
            .when(self.create_address(cx).is_some(), |row| {
                row.child(self.text_button(
                    p,
                    format!("{base}.preview"),
                    "Preview",
                    false,
                    Box::new(super::room_preview::actions::Open),
                ))
            })
        };
        row.child(self.text_button(
            p,
            format!("{base}.cancel"),
            if dialog.sending { "Close" } else { "Cancel" },
            false,
            Box::new(actions::Cancel),
        ))
    }

    /// The dialog, for the navigator's snapshot.
    pub(super) fn create_snap(&self, cx: &App) -> Option<CreateJoinSnap> {
        let dialog = self.navigator.create.as_ref()?;
        Some(CreateJoinSnap {
            page: dialog.page.key(),
            chars: dialog.field().read(cx).value().chars().count(),
            encrypted: dialog.page == Page::Room && dialog.encrypted,
            encrypted_state: self.offers_encrypted_state(cx),
            submit: submit_word(dialog, cx),
            sending: dialog.sending,
            problem: dialog.problem.as_ref().map(Problem::name),
        })
    }

    /// The dialog's field, for a view test.
    #[cfg(test)]
    pub(super) fn create_field(&self) -> Option<Entity<InputState>> {
        self.navigator.create.as_ref().map(|d| d.field().clone())
    }
}

/// The word on the button of the dialog's page.
fn submit_word(dialog: &CreateJoin, cx: &App) -> &'static str {
    match dialog.page {
        Page::Room => "Create room",
        Page::Space => "Create space",
        Page::Address => {
            let typed = dialog.address.read(cx).value();
            if dialog.agrees(typed.trim()).is_some() {
                "Chat with my account"
            } else {
                address_verb(&typed)
            }
        }
    }
}

/// `text`, which starts with a small letter, as a sentence.
pub(super) fn sentence(text: &str) -> SharedString {
    let mut chars = text.chars();
    let first: String = chars
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .collect();
    format!("{first}{}.", chars.as_str()).into()
}

#[cfg(test)]
mod tests {
    use kyubi_core::ids::{MatrixUri, UriKind};

    use super::{address_link, address_verb};

    /// What the core's parser reads an address as.
    fn named(typed: &str) -> Option<(UriKind, String)> {
        let uri = MatrixUri::parse_link(&address_link(typed))?;
        let id = String::from_utf8(uri.id().to_vec()).ok()?;
        Some((uri.kind(), id))
    }

    #[test]
    fn an_identifier_and_its_link_name_the_same() {
        for (typed, kind, id) in [
            ("#room:example.org", UriKind::RoomAlias, "#room:example.org"),
            ("  @a:example.org\n", UriKind::User, "@a:example.org"),
            ("!r:example.org", UriKind::RoomId, "!r:example.org"),
            (
                "#a/b?c%d:example.org",
                UriKind::RoomAlias,
                "#a/b?c%d:example.org",
            ),
            (
                "https://matrix.to/#/#room:example.org",
                UriKind::RoomAlias,
                "#room:example.org",
            ),
            ("matrix:u/a:example.org", UriKind::User, "@a:example.org"),
        ] {
            assert!(named(typed) == Some((kind, id.to_owned())), "{typed}");
        }
    }

    #[test]
    fn what_is_no_address_names_nothing() {
        for typed in [
            "",
            "#",
            "room",
            "example.org",
            "#room",
            "https://example.org/#room:x.org",
        ] {
            assert!(named(typed).is_none(), "{typed}");
        }
    }

    #[test]
    fn the_button_says_what_the_address_does() {
        assert_eq!(address_verb("@a:example.org"), "Start a chat");
        assert_eq!(address_verb("#a:example.org"), "Join");
        assert_eq!(address_verb(""), "Join");
    }
}
