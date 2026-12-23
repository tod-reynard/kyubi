// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The form that adds an account
//! ([accounts-and-crypto.md, Adding an account](../../../../docs/accounts-and-crypto.md#adding-an-account);
//! [ui-and-keyboard.md, Views](../../../../docs/ui-and-keyboard.md#views)).
//!
//! `account_manager::Add` (the navigator's `+`, and `a` in the account
//! manager) opens it in an account manager panel, and so does opening the
//! account manager while there is no account. It has a field for the
//! username, which is the whole user ID (`@name:example.org`), and a masked
//! one for the password. The homeserver is the one the username names, and
//! the login must give that user: the account that is added is the one that
//! was typed (`LoginError::OtherUser`). A field for the homeserver's address
//! is shown on demand (`add_account::ToggleHomeserver`, `alt-h`) and after a
//! try that found no server, for a server whose name does not lead to it.
//! `tab`
//! and `shift-tab` move between them (`add_account::NextField`,
//! `PrevField`), `enter` goes on to the next field and in the last one logs
//! in (`add_account::Submit`), and `escape` closes the form
//! (`add_account::Cancel`).
//!
//! Nothing is sent before `Submit`, discovery included. The account
//! connects directly, and the form says so before it is sent: the manager
//! can add no other kind yet (TODO.md). The password leaves the field as
//! the login starts, whatever comes of it. The form logs nothing that was
//! typed, the accessibility tree reads no value from any field, and the
//! snapshot says only how long the username and the address are and whether
//! there is a password. A login goes on when its form or panel is gone; its outcome
//! reaches only the form that sent it ([`FormRef`]), never a later one in
//! the same panel.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, AppContext as _, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use gpui_base::input::{Input, InputAccessibility, InputState};
use kyubi_core::ids::UserId;
use kyubi_core::navigator::Step;
use kyubi_matrix::account::manager::AddFailure;

use super::key_tip::Words;
use super::timeline_view::click_all;
use super::{Workspace, move_in};
use crate::a11y::Pressable as _;
use crate::accounts::AddPassword;
use crate::theme::{RADIUS_CONTROL, scaled};
use crate::views::ViewKind;

/// The form's actions, and the one that opens it.
pub mod actions {
    gpui::actions!(
        account_manager,
        [
            /// Add an account: opens the form for its username and password.
            Add,
        ]
    );
    gpui::actions!(
        add_account,
        [
            /// Go to the form's next field.
            NextField,
            /// Go to the form's previous field.
            PrevField,
            /// Show or hide the field for the homeserver's address, for a
            /// server that is not found by the name in the username.
            ToggleHomeserver,
            /// Log in with what the form holds, and add the account.
            Submit,
            /// Close the form without adding an account.
            Cancel,
        ]
    );
}

/// How the account will reach its server, said before anything is sent.
const ROUTE: &str = "This account will connect directly: the servers it contacts see this \
     computer's IP address. Accounts over Tor or a proxy cannot be added here yet.";

/// One of the form's actions, as [`Workspace::add_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AddAct {
    Next,
    Prev,
    ToggleHomeserver,
    Submit,
    Cancel,
}

/// Why the form is still open after a try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Problem {
    /// A field is empty; nothing was sent.
    Empty,
    /// The username is no whole user ID; nothing was sent.
    Username,
    /// The login did not add an account.
    Failed(AddFailure),
}

impl Problem {
    fn name(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Username => "username",
            Self::Failed(failure) => failure.name(),
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Empty => "Fill in the username and the password.",
            Self::Username => "Enter the whole username, such as @name:example.org.",
            Self::Failed(failure) => match failure {
                AddFailure::Address => {
                    "That is not a homeserver: enter a server name such as example.org, or its \
                     https address."
                }
                AddFailure::NotAllowed => {
                    "That homeserver cannot be used: it needs an https address, and an onion \
                     service needs Tor."
                }
                AddFailure::NoServer => {
                    "No Matrix homeserver was found there. If its address differs from the name \
                     in the username, enter it as the homeserver address."
                }
                AddFailure::NoSlidingSync => {
                    "That homeserver does not support simplified sliding sync, which is needed \
                     to read rooms."
                }
                AddFailure::TorRequired => {
                    "The setting network.require_tor is on, and this account would not use Tor. \
                     Nothing was sent."
                }
                AddFailure::Credentials => "The homeserver refused the username or the password.",
                AddFailure::TooManyTries => {
                    "The homeserver wants a pause before another try. Wait a few minutes."
                }
                AddFailure::NoPasswordLogin => {
                    "The homeserver did not take the login: it may not offer password login."
                }
                AddFailure::Closed => "The homeserver has closed or locked this user's account.",
                AddFailure::Login => "The homeserver did not complete the login. Try again later.",
                AddFailure::Unclear => {
                    "No answer to the login came back, and the homeserver may have accepted it. \
                     Before another try, look in another client for a new device of this user \
                     and sign it out."
                }
                AddFailure::OtherUser => {
                    "The homeserver logged in another user than the one entered, so this device \
                     was signed out again. No account was added."
                }
                AddFailure::OtherUserSignedIn => {
                    "The homeserver logged in another user than the one entered and did not take \
                     the logout. No account was added here, but the other user's account lists a \
                     new device: sign it out there."
                }
                AddFailure::SignedIn => {
                    "The homeserver accepted the login, but the account could not be set up \
                     here. The log says which step failed. Before another try, sign the new \
                     device out in another client."
                }
                AddFailure::Local => {
                    "The account could not be set up on this computer. The log says which step \
                     failed."
                }
            },
        }
    }
}

/// One form that was opened: what a login that is out keeps of it. Panel
/// numbers are given again after a layout change, and a form can be closed
/// and opened again in one panel, so the number alone is not enough.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FormRef {
    panel: u64,
    id: u64,
}

/// One panel's open form.
pub(super) struct AddForm {
    /// Which of the window's forms it is.
    id: u64,
    user: Entity<InputState>,
    /// The homeserver's address, while its field is shown.
    homeserver: Option<Entity<InputState>>,
    password: Entity<InputState>,
    /// Whether its login is out.
    sending: bool,
    problem: Option<Problem>,
}

impl AddForm {
    /// The fields, top to bottom.
    fn fields(&self) -> Vec<&Entity<InputState>> {
        std::iter::once(&self.user)
            .chain(&self.homeserver)
            .chain(std::iter::once(&self.password))
            .collect()
    }
}

/// The field for the homeserver's address in panel `panel`'s form.
fn homeserver_field(
    panel: u64,
    window: &mut Window,
    cx: &mut Context<'_, Workspace>,
) -> Entity<InputState> {
    field(
        ("Homeserver address", "https://matrix.example.org"),
        format!("kyubi.panel.account_manager.{panel}.add.homeserver"),
        false,
        window,
        cx,
    )
}

/// The account manager panels' forms.
#[derive(Default)]
pub(super) struct AddForms {
    /// The open forms, by `PanelId`.
    open: HashMap<u64, AddForm>,
    /// How many the window has opened: the last one's `id`.
    opened: u64,
}

impl AddForms {
    /// The form `form` names, while it is still open.
    fn get_mut(&mut self, form: FormRef) -> Option<&mut AddForm> {
        self.open.get_mut(&form.panel).filter(|f| f.id == form.id)
    }
}

/// An open form, without its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddSnap {
    /// How many characters the username field holds.
    pub user_chars: usize,
    /// How many characters the field for the homeserver's address holds,
    /// while it is shown.
    pub homeserver_chars: Option<usize>,
    /// Whether the password field holds anything.
    pub password: bool,
    /// Whether the login is out.
    pub sending: bool,
    /// Why the last try added no account.
    pub problem: Option<&'static str>,
}

/// A field of the form, named under the panel's `accessibility_id`. No
/// field's value is exposed: the username and the address are identifiers.
fn field(
    (label, placeholder): (&'static str, &'static str),
    id: String,
    masked: bool,
    window: &mut Window,
    cx: &mut Context<'_, Workspace>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx)
            .placeholder(placeholder)
            .masked(masked);
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some(label.into()))
                .with_accessibility_id(Some(id.into()))
                .with_value_exposed(false),
        );
        state
    })
}

/// The server part of a whole user ID, as the core splits it (ID-5), or
/// nothing when `user` is none.
fn server_of(user: &str) -> Option<String> {
    let id = UserId::parse(user).ok()?;
    id.as_str().get(id.colon() + 1..).map(str::to_owned)
}

impl Workspace {
    /// `workspace::OpenAccountManager`: the account manager, and with no
    /// account to manage, its form. While the accounts of the registry are
    /// still being listed there may be some, so no form opens.
    pub(super) fn open_account_manager(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_in_preview(ViewKind::AccountManager.facts(), window, cx);
        if self.no_account() {
            self.open_add_form(window, cx);
        }
    }

    /// `account_manager::Add`: the account manager with its form open and
    /// the first field focused.
    pub(super) fn add_account(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_in_preview(ViewKind::AccountManager.facts(), window, cx);
        self.open_add_form(window, cx);
    }

    /// Opens the focused account manager's form and focuses it. One that is
    /// open already keeps what was typed.
    fn open_add_form(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        if self.removing(panel) || self.renaming(panel) {
            self.status = Some("Refused: close the open dialog first (escape)".into());
            cx.notify();
            return;
        }
        let AddForms { open, opened } = &mut self.adding;
        let form = open.entry(panel).or_insert_with(|| {
            *opened += 1;
            let base = format!("kyubi.panel.account_manager.{panel}.add");
            let user = field(
                ("Username", "@name:example.org"),
                format!("{base}.user"),
                false,
                window,
                cx,
            );
            let password = field(
                ("Password", ""),
                format!("{base}.password"),
                true,
                window,
                cx,
            );
            AddForm {
                id: *opened,
                user,
                homeserver: None,
                password,
                sending: false,
                problem: None,
            }
        });
        let handle = form.user.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether account manager `panel` holds its form open: its key context
    /// then says `adding`.
    pub(super) fn adding_account(&self, panel: u64) -> bool {
        self.adding.open.contains_key(&panel)
    }

    /// Carries out one of the form's actions on the focused panel's form.
    pub(super) fn add_step(
        &mut self,
        act: AddAct,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        let Some(form) = self.adding.open.get_mut(&panel) else {
            return;
        };
        match act {
            AddAct::Next | AddAct::Prev => {
                let fields = form.fields();
                let at = fields
                    .iter()
                    .position(|f| f.read(cx).focus_handle(cx).is_focused(window));
                let step = if act == AddAct::Next {
                    Step::Next
                } else {
                    Step::Prev
                };
                if let Some(field) = move_in(at, fields.len(), step).and_then(|i| fields.get(i)) {
                    let handle = field.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                }
                return;
            }
            AddAct::ToggleHomeserver => {
                // Focus follows the field: into it as it appears, and to the
                // username rather than nowhere as it goes.
                let field = match form.homeserver.take() {
                    Some(_hidden) => form.user.clone(),
                    None => form
                        .homeserver
                        .insert(homeserver_field(panel, window, cx))
                        .clone(),
                };
                let handle = field.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
            AddAct::Submit => {
                if form.sending {
                    self.status = Some("Refused: the login is running".into());
                    cx.notify();
                    return;
                }
                let user = form.user.read(cx).value().trim().to_owned();
                let password = form.password.read(cx).value().to_string();
                let address = form
                    .homeserver
                    .as_ref()
                    .map(|field| field.read(cx).value().trim().to_owned())
                    .filter(|address| !address.is_empty());
                if user.is_empty() || password.is_empty() {
                    form.problem = Some(Problem::Empty);
                } else if let Some(server) = server_of(&user) {
                    form.problem = None;
                    let field = form.password.clone();
                    field.update(cx, |state, cx| state.set_value("", window, cx));
                    let login = AddPassword {
                        homeserver: address.unwrap_or(server),
                        user,
                        password,
                    };
                    let asked = FormRef { panel, id: form.id };
                    let sending = self.log_in(&login, Some(asked), window, cx);
                    if let Some(form) = self.adding.get_mut(asked) {
                        form.sending = sending;
                    }
                } else {
                    form.problem = Some(Problem::Username);
                }
            }
            AddAct::Cancel => {
                if form.sending {
                    self.status = Some("Refused: the login is running".into());
                    cx.notify();
                    return;
                }
                let field = form.password.clone();
                field.update(cx, |state, cx| state.set_value("", window, cx));
                self.adding.open.remove(&panel);
                self.sync_focus(window, cx);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The login of `form` added account `index`. While the form is still
    /// open, it closes, its account manager selects the account, the
    /// navigator browses it, and focus stays
    /// in the panel the form was in; otherwise the user has gone on to
    /// something else, and only the status line tells.
    pub(super) fn account_added(
        &mut self,
        form: FormRef,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.notice = Some("Account added".into());
        if self.adding.get_mut(form).is_none() {
            return;
        }
        self.adding.open.remove(&form.panel);
        self.select_in_manager(form.panel, index);
        self.browse_account(index, cx);
        if self.layout.focused_panel().raw() == form.panel {
            self.sync_focus(window, cx);
        }
    }

    /// The login of `form` added no account: the form says why, with all
    /// but the password kept, if it is still open. When no server was found
    /// it also shows the field for the server's address; focus stays where
    /// it is.
    pub(super) fn account_not_added(
        &mut self,
        asked: FormRef,
        failure: AddFailure,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(form) = self.adding.get_mut(asked) else {
            return;
        };
        form.sending = false;
        form.problem = Some(Problem::Failed(failure));
        if failure == AddFailure::NoServer && form.homeserver.is_none() {
            form.homeserver = Some(homeserver_field(asked.panel, window, cx));
        }
    }

    /// Forgets the forms of panels that are gone. `live` lists the open
    /// panels' raw IDs. A login that is out goes on.
    pub(super) fn keep_add_forms(&mut self, live: &[u64]) {
        self.adding.open.retain(|raw, _| live.contains(raw));
    }

    /// A button with a word on it, in an account manager, a verification
    /// panel or the navigator: `strong` for the one that carries on.
    pub(super) fn text_button(
        &self,
        panel: u64,
        accessibility_id: String,
        label: &'static str,
        strong: bool,
        action: Box<dyn Action>,
    ) -> AnyElement {
        self.text_button_for(panel, accessibility_id, label, strong, vec![action])
    }

    /// [`Self::text_button`] for a button that stands for several actions,
    /// dispatched in order: one that selects what the next one acts on.
    pub(super) fn text_button_for(
        &self,
        panel: u64,
        accessibility_id: String,
        label: &'static str,
        strong: bool,
        actions: Vec<Box<dyn Action>>,
    ) -> AnyElement {
        let own = self.focus_handles.get(&panel).cloned();
        let places = own.into_iter().collect();
        self.text_button_in(panel, places, accessibility_id, label, strong, actions)
    }

    /// [`Self::text_button_for`] whose key is looked for in `places`, such as
    /// a dialog's field.
    pub(super) fn text_button_in(
        &self,
        panel: u64,
        places: Vec<FocusHandle>,
        accessibility_id: String,
        label: &'static str,
        strong: bool,
        actions: Vec<Box<dyn Action>>,
    ) -> AnyElement {
        let t = &self.tokens;
        let named = actions.last().map(|action| action.boxed_clone());
        let tip = self.key_tip_in(Words::OnButton(label.into()), places, move |_| {
            named.iter().map(|action| action.boxed_clone()).collect()
        });
        div()
            .id(SharedString::from(accessibility_id.clone()))
            .role(Role::Button)
            .aria_label(label)
            .pressable(accessibility_id, click_all(panel, actions))
            .tooltip(tip)
            .cursor_pointer()
            .flex_none()
            .px(scaled(12.))
            .py(scaled(5.))
            .rounded(RADIUS_CONTROL)
            .border_1()
            .border_color(if strong { t.accent } else { t.divider })
            .bg(t.surface_raised)
            .hover(|d| d.border_color(t.border))
            .text_size(scaled(12.5))
            .when(strong, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
            .child(label)
            .into_any_element()
    }

    /// One field of a form under its label, in key context `context`.
    pub(super) fn add_field(
        &self,
        label: &'static str,
        context: &'static str,
        field: &Entity<InputState>,
    ) -> gpui::Div {
        let t = &self.tokens;
        div()
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .child(
                div()
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(label),
            )
            .child(
                div()
                    .key_context(context)
                    .h(scaled(30.))
                    .px(scaled(8.))
                    .flex()
                    .items_center()
                    .rounded(RADIUS_CONTROL)
                    .border_1()
                    .border_color(t.divider)
                    .bg(t.background)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(Input::new(field)),
                    ),
            )
    }

    /// Account manager `p`'s form, while it is open.
    pub(super) fn render_add_form(&self, p: u64) -> Option<AnyElement> {
        let form = self.adding.open.get(&p)?;
        let t = &self.tokens;
        let title = "Add an account";
        let base = format!("kyubi.panel.account_manager.{p}.add");
        let problem = form.problem.map(|problem| {
            let text = problem.text();
            div()
                .id(SharedString::from(format!("add-problem-{p}")))
                .role(Role::Alert)
                .aria_label(text)
                .accessibility_id(format!("{base}.problem"))
                .text_color(t.warning)
                .child(text)
        });
        // A login outlives its form: one whose form was closed, or another
        // panel's, is told here, so nobody sends it twice.
        let other = (self.pending_logins > usize::from(form.sending)).then(|| {
            let text = "Another login is still running.";
            div()
                .id(SharedString::from(format!("add-other-{p}")))
                .role(Role::Status)
                .aria_label(text)
                .accessibility_id(format!("{base}.other_login"))
                .text_color(t.text_muted)
                .child(text)
        });
        Some(
            div()
                .id(SharedString::from(format!("add-form-{p}")))
                .role(Role::Dialog)
                .aria_label(title)
                .accessibility_id(base.clone())
                .key_context("AddAccount")
                .max_w(scaled(420.))
                .flex()
                .flex_col()
                .gap(scaled(12.))
                .child(
                    div()
                        .text_size(scaled(16.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(self.add_field("Username", "AddAccountField", &form.user))
                .children(
                    form.homeserver
                        .as_ref()
                        .map(|f| self.add_field("Homeserver address", "AddAccountField", f)),
                )
                .child(self.add_field("Password", "AddAccountPassword", &form.password))
                .child(
                    div()
                        .id(SharedString::from(format!("add-route-{p}")))
                        .role(Role::Paragraph)
                        .aria_label(ROUTE)
                        .accessibility_id(format!("{base}.route"))
                        .text_size(scaled(12.))
                        .text_color(t.text_muted)
                        .child(ROUTE),
                )
                .children(other)
                .children(problem)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(8.))
                        .map(|d| {
                            if form.sending {
                                d.child(
                                    div()
                                        .id(SharedString::from(format!("add-sending-{p}")))
                                        .role(Role::Status)
                                        .aria_label("Logging in")
                                        .text_color(t.text_muted)
                                        .child("Logging in…"),
                                )
                            } else {
                                d.child(self.text_button(
                                    p,
                                    format!("{base}.submit"),
                                    "Log in",
                                    true,
                                    Box::new(actions::Submit),
                                ))
                                .child(self.text_button(
                                    p,
                                    format!("{base}.cancel"),
                                    "Cancel",
                                    false,
                                    Box::new(actions::Cancel),
                                ))
                                .child(self.text_button(
                                    p,
                                    format!("{base}.toggle_homeserver"),
                                    if form.homeserver.is_some() {
                                        "Find the server by name"
                                    } else {
                                        "Enter the server's address"
                                    },
                                    false,
                                    Box::new(actions::ToggleHomeserver),
                                ))
                            }
                        }),
                )
                .into_any_element(),
        )
    }

    /// Account manager `p`'s form, for its snapshot.
    pub(super) fn add_snap(&self, p: u64, cx: &gpui::App) -> Option<AddSnap> {
        let form = self.adding.open.get(&p)?;
        let chars = |field: &Entity<InputState>| field.read(cx).value().chars().count();
        Some(AddSnap {
            user_chars: chars(&form.user),
            homeserver_chars: form.homeserver.as_ref().map(chars),
            password: chars(&form.password) > 0,
            sending: form.sending,
            problem: form.problem.map(Problem::name),
        })
    }

    /// The fields of account manager `panel`'s form, for a view test.
    #[cfg(test)]
    pub(super) fn add_fields(&self, panel: u64) -> Option<Vec<Entity<InputState>>> {
        self.adding
            .open
            .get(&panel)
            .map(|f| f.fields().into_iter().cloned().collect())
    }

    /// Account manager `panel`'s form as a login that is out holds it, for
    /// a view test.
    #[cfg(test)]
    pub(super) fn add_sent(&mut self, panel: u64) -> Option<FormRef> {
        let form = self.adding.open.get_mut(&panel)?;
        form.sending = true;
        Some(FormRef { panel, id: form.id })
    }
}

#[cfg(test)]
impl AddForms {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("AddForms.open", self.open.keys().copied().collect())]
    }
}
