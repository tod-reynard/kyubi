// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the form for a new account (`add_account.rs`) is drawn, and the
//! button and the field other dialogs share with it.
//!
//! The form has two faces: its fields, and, once the server gave the page
//! of a login through the browser, that page's address with what may be
//! done with it. The address is drawn as text with no role or label, as a
//! link's question draws its link: it names the homeserver.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, Entity, FocusHandle, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, div,
};
use gpui_base::input::{Input, InputState};
use kyubi_core::add_account::{HeldAs, HopWarnings, PageStep};
use kyubi_core::egress::NetworkPolicy;
use kyubi_matrix::account::advice::Offer;
use kyubi_matrix::account::manager::AddFailure;
use kyubi_matrix::account::tor_service::TorStatus;

use super::Workspace;
use super::add_account::{
    AddForm, CONNECTIONS, LoginPage, Problem, Sending, actions, connection_arg, connection_name,
    left_text,
};
use super::badges::Badged as _;
use super::key_tip::{ButtonLook as _, Words};
use super::timeline_view::click_all;
use crate::a11y::Pressable as _;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced};

/// A connection's name on its button.
pub(super) fn connection_label(policy: NetworkPolicy) -> &'static str {
    match policy {
        NetworkPolicy::Direct => "Direct",
        NetworkPolicy::Tor => "Tor",
        NetworkPolicy::TorExternal => "Your own Tor",
        NetworkPolicy::Proxy => "Proxy",
    }
}

/// How the account will reach its server, said before anything is sent.
pub(super) fn route(policy: NetworkPolicy) -> &'static str {
    match policy {
        NetworkPolicy::Direct => {
            "The servers this account contacts see this computer's IP address."
        }
        NetworkPolicy::Tor => {
            "Kyubi starts its own Tor, and this account uses nothing else. The first connection \
             can take a minute."
        }
        NetworkPolicy::TorExternal => {
            "This account goes through the Tor you run at this address, and nothing else."
        }
        NetworkPolicy::Proxy => {
            "This account goes through this proxy, and nothing else. Servers see the proxy's \
             address, and the proxy sees which servers you use."
        }
    }
}

/// What the form says of the login page, by what may be done with it.
fn page_words(step: PageStep) -> &'static str {
    match step {
        PageStep::Open => {
            "Log in on your server's page. It sees the address, cookies and other traits of the \
             browser you open it in: copy the link to use another one."
        }
        PageStep::AskFirst => {
            "Log in on your server's page. Your browser does not use this account's proxy: if \
             you open the page there, the server sees this computer's IP address. Copy the link \
             into a browser that uses the proxy to avoid that."
        }
        PageStep::ShowOnly {
            new_identity: false,
        } => {
            "Log in on your server's page. This account uses Tor, so Kyubi does not open the \
             page: copy the link into Tor Browser."
        }
        PageStep::ShowOnly { new_identity: true } => {
            "Log in on your server's page. This account uses Tor, so Kyubi does not open the \
             page: copy the link into Tor Browser. Choose New Identity there first, so that this \
             login shares nothing with your other accounts."
        }
        PageStep::Refuse => "The server gave no web page to log in on. Cancel the login.",
    }
}

/// What a form warns of about the address the account connects through, each
/// with its name in the accessible tree.
pub(super) fn hop_notes(
    warned: Option<HopWarnings>,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    [
        (
            warned.is_some_and(|w| w.resolves_name),
            "resolves_name",
            "This computer looks that name up outside the connection, so its DNS server learns \
             it. An IP address avoids that.",
        ),
        (
            warned.is_some_and(|w| w.clear_hop),
            "clear_hop",
            "The way to that address is not encrypted: the networks in between can see which \
             homeserver you use.",
        ),
    ]
    .into_iter()
    .filter(|(warned, ..)| *warned)
    .map(|(_, name, text)| (name, text))
}

/// The label of the address `policy` connects through.
pub(super) const fn endpoint_label(policy: NetworkPolicy) -> &'static str {
    match policy {
        NetworkPolicy::Proxy => "Address of the proxy",
        _ => "Address of your Tor",
    }
}

/// What the form says of the way back from the browser.
const WAY_BACK: &str = "Kyubi goes on by itself once you are done there. If the browser ends at a \
     page that does not load, as Tor Browser does, copy that page's whole address and paste it \
     here.";

/// What the form says while Tor is on its way.
fn tor_words(status: Option<&TorStatus>) -> String {
    match status {
        None
        | Some(TorStatus::Waiting {
            percent: None,
            blocked: false,
        }) => "Starting Tor…".to_owned(),
        Some(TorStatus::Waiting {
            percent,
            blocked: true,
        }) => format!(
            "Tor seems to be blocked on this network ({}%). Bridges in the setting \
             network.tor.bridges may help.",
            percent.unwrap_or(0)
        ),
        Some(TorStatus::Waiting {
            percent: Some(percent),
            blocked: false,
        }) => {
            format!("Connecting to Tor: {percent}%")
        }
        Some(TorStatus::Ready { .. }) => "Logging in over Tor…".to_owned(),
        Some(TorStatus::GaveUp { .. }) => "Tor did not start.".to_owned(),
    }
}

impl Workspace {
    /// A button with a word on it, in an account manager, a verification
    /// panel or the navigator: `strong` for the one that carries on.
    pub(super) fn text_button(
        &self,
        panel: u64,
        accessibility_id: String,
        label: impl Into<SharedString>,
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
        label: impl Into<SharedString>,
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
        label: impl Into<SharedString>,
        strong: bool,
        actions: Vec<Box<dyn Action>>,
    ) -> AnyElement {
        self.plain_text_button(panel, places, accessibility_id, label, strong, actions)
            .into_any_element()
    }

    /// The button of [`Self::text_button_in`], to be added to.
    pub(super) fn plain_text_button(
        &self,
        panel: u64,
        places: Vec<FocusHandle>,
        accessibility_id: String,
        label: impl Into<SharedString>,
        strong: bool,
        actions: Vec<Box<dyn Action>>,
    ) -> gpui::Stateful<gpui::Div> {
        let named = actions.last().map(|action| action.boxed_clone());
        let press = click_all(panel, actions);
        self.plain_button_pressed(places, accessibility_id, label, strong, named, press)
    }

    /// [`Self::text_button_in`] with a press of its own, which runs `named`.
    pub(super) fn text_button_pressed(
        &self,
        places: Vec<FocusHandle>,
        accessibility_id: String,
        label: impl Into<SharedString>,
        strong: bool,
        named: Option<Box<dyn Action>>,
        press: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut App) + 'static,
    ) -> AnyElement {
        self.plain_button_pressed(places, accessibility_id, label, strong, named, press)
            .into_any_element()
    }

    fn plain_button_pressed(
        &self,
        places: Vec<FocusHandle>,
        accessibility_id: String,
        label: impl Into<SharedString>,
        strong: bool,
        named: Option<Box<dyn Action>>,
        press: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut App) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let t = &self.tokens;
        let label = label.into();
        let tip = self.badge_tip_in(Words::OnButton(label.clone()), places, move |_| {
            named.iter().map(|action| action.boxed_clone()).collect()
        });
        div()
            .id(SharedString::from(accessibility_id.clone()))
            .role(Role::Button)
            .aria_label(label.clone())
            .pressable(accessibility_id, press)
            .key_tipped(tip)
            .cursor_pointer()
            .flex_none()
            .px(scaled(12.))
            .py(spaced(5.))
            .rounded(RADIUS_CONTROL)
            .button_look(t, strong)
            .child(label)
    }

    /// One field of a form under its label, in key context `context`.
    pub(super) fn add_field(
        &self,
        label: impl Into<SharedString>,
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
                    .child(label.into()),
            )
            .child(
                div()
                    .key_context(context)
                    .relative()
                    .child(crate::a11y::field_border(field, t))
                    .h(scaled(30.))
                    .px(scaled(8.))
                    .flex()
                    .items_center()
                    .rounded(RADIUS_CONTROL)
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

    /// A line of the form that says something, under `accessibility_id`.
    pub(super) fn form_note(
        &self,
        id: String,
        accessibility_id: String,
        role: Role,
        text: impl Into<SharedString>,
    ) -> AnyElement {
        let t = &self.tokens;
        let text = text.into();
        div()
            .id(SharedString::from(id))
            .role(role)
            .aria_label(text.clone())
            .accessibility_id(accessibility_id)
            .text_size(scaled(12.))
            .text_color(if role == Role::Alert {
                t.warning
            } else {
                t.text_muted
            })
            .child(text)
            .into_any_element()
    }

    /// Account manager `p`'s form, while it is open.
    pub(super) fn render_add_form(&self, p: u64, cx: &App) -> Option<AnyElement> {
        let form = self.adding.get(p)?;
        let title = "Add an account";
        let base = format!("kyubi.panel.account_manager.{p}.add");
        let shell = div()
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
            );
        let shell = match form
            .sending
            .as_ref()
            .and_then(|s| Some((s, s.page.as_ref()?)))
        {
            Some((sending, page)) => self.login_page_face(shell, p, &base, form, sending, page),
            None => self.fields_face(shell, p, &base, form, cx),
        };
        Some(shell.into_any_element())
    }

    /// The form's fields, its warnings and its buttons.
    fn fields_face(
        &self,
        shell: gpui::Stateful<gpui::Div>,
        p: u64,
        base: &str,
        form: &AddForm,
        cx: &App,
    ) -> gpui::Stateful<gpui::Div> {
        let (offer, policy) = self.connection(form, cx);
        let sending = form.sending.as_ref();
        let mut said = 0_usize;
        let mut note = |name: &str, role: Role, text: SharedString| {
            said += 1;
            self.form_note(
                format!("add-note-{p}-{said}"),
                format!("{base}.{name}"),
                role,
                text,
            )
        };
        let signed_in = match self.signed_in_as(form, cx) {
            Some(HeldAs::At(_)) => {
                Some("This user is logged in here already. Logging in again adds a second device.")
            }
            Some(HeldAs::CannotTell) => Some(
                "This user may be logged in here already: not every account here could be read.",
            ),
            Some(HeldAs::NotHeld) | None => None,
        }
        .map(|text| note("signed_in", Role::Note, text.into()));
        let warnings: Vec<AnyElement> = hop_notes(Self::endpoint_warnings(form, policy, cx))
            .map(|(name, text)| note(name, Role::Alert, text.into()))
            .collect();
        // A login outlives its form: one whose form was closed, or another
        // panel's, is told here, so nobody sends it twice.
        let other = (self.pending_logins > usize::from(sending.is_some())).then(|| {
            note(
                "other_login",
                Role::Status,
                "Another login is still running.".into(),
            )
        });
        let problem = Self::shown_problem(form, policy, cx);
        let asks = problem == Some(Problem::Failed(AddFailure::NeedsOAuth)) && sending.is_none();
        let told = problem.map(|problem| note("problem", Role::Alert, problem.text().into()));
        let left = left_text(form.left).map(|text| note("left", Role::Alert, text.into()));
        // A VPN exit says more of itself than any proxy.
        let route = form
            .exit(policy, cx)
            .is_none()
            .then(|| note("route", Role::Paragraph, route(policy).into()));
        let field = |label, field| self.add_field(label, "AddAccountField", field);
        shell
            .child(field("Username", &form.user))
            .children(signed_in)
            .children(
                form.homeserver
                    .as_ref()
                    .map(|f| field("Homeserver address", f)),
            )
            .when(sending.is_none(), |d| {
                d.child(self.homeserver_toggle(p, base, form.homeserver.is_some()))
            })
            .child(self.add_field("Password", "AddAccountPassword", &form.password))
            .child(self.connection_row(
                p,
                base,
                (offer, policy),
                |policy| {
                    Box::new(actions::UseConnection {
                        connection: connection_arg(policy),
                    })
                },
                || Box::new(actions::NextConnection),
            ))
            .children(
                form.endpoint(policy)
                    .map(|f| self.add_field(endpoint_label(policy), "AddAccountPassword", f)),
            )
            .children(route)
            .children(warnings)
            .children(
                (policy == NetworkPolicy::Proxy && sending.is_none())
                    .then(|| {
                        let address = form.endpoint_text(policy, cx);
                        self.render_exit_choice(p, base, (&form.exit, &address))
                    })
                    .into_iter()
                    .flatten(),
            )
            .children(other)
            .children(told)
            .children(left)
            .child(match sending {
                Some(sending) => self.running_buttons(p, base, policy, sending, cx),
                None => self.login_buttons(p, base, asks),
            })
    }

    /// The quiet button that shows or hides the homeserver's address.
    fn homeserver_toggle(&self, p: u64, base: &str, shown: bool) -> gpui::Div {
        let t = &self.tokens;
        let label = if shown {
            "Find the server by the username"
        } else {
            "The server has another address"
        };
        let tip = self.badge_tip_for(Words::OnButton(label.into()), Some(p), |_| {
            vec![Box::new(actions::ToggleHomeserver) as Box<dyn Action>]
        });
        div().flex().flex_row().child(
            div()
                .id(SharedString::from(format!("add-toggle-homeserver-{p}")))
                .role(Role::Button)
                .aria_label(label)
                .pressable(
                    format!("{base}.toggle_homeserver"),
                    click_all(p, vec![Box::new(actions::ToggleHomeserver)]),
                )
                .key_tipped(tip)
                .cursor_pointer()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .underline()
                .hover(|d| d.text_color(t.text))
                .child(label),
        )
    }

    /// The connections the account may have, as buttons that do `pick`;
    /// `next` is the action whose key goes through them.
    pub(super) fn connection_row(
        &self,
        p: u64,
        base: &str,
        (offer, chosen): (Offer, NetworkPolicy),
        pick: fn(NetworkPolicy) -> Box<dyn Action>,
        next: fn() -> Box<dyn Action>,
    ) -> gpui::Div {
        let t = &self.tokens;
        let label = "Connection";
        let choices = CONNECTIONS
            .into_iter()
            .filter(|policy| offer.allows(*policy))
            .map(|policy| {
                let name = connection_name(policy);
                let text = connection_label(policy);
                let tip = self.badge_tip_for(
                    Words::OnButton("Next connection".into()),
                    Some(p),
                    move |_| vec![next()],
                );
                div()
                    .id(SharedString::from(format!("{base}-connection-{name}")))
                    .role(Role::RadioButton)
                    .aria_label(text)
                    .aria_toggled((policy == chosen).into())
                    .pressable(
                        format!("{base}.connection.{name}"),
                        click_all(p, vec![pick(policy)]),
                    )
                    .key_tipped(tip)
                    .cursor_pointer()
                    .px(scaled(10.))
                    .py(spaced(4.))
                    .rounded(RADIUS_CONTROL)
                    .border(OUTLINE)
                    .text_size(scaled(12.5))
                    .map(|d| {
                        if policy == chosen {
                            d.border_color(t.accent).bg(t.selection)
                        } else {
                            d.border_color(t.divider)
                                .text_color(t.text_muted)
                                .hover(|d| d.bg(t.hover))
                        }
                    })
                    .child(text)
            });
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
                    .id(SharedString::from(format!("{base}-connections")))
                    .role(Role::RadioGroup)
                    .aria_label(label)
                    .accessibility_id(format!("{base}.connection"))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(6.))
                    .children(choices),
            )
    }

    /// The row the form's buttons stand in.
    pub(super) fn button_row() -> gpui::Div {
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.))
    }

    /// The form's buttons while no login is out. `asks` says that the
    /// question about OAuth waits for an answer.
    fn login_buttons(&self, p: u64, base: &str, asks: bool) -> gpui::Div {
        let button = |name: &str, label, strong, action| {
            self.text_button(p, format!("{base}.{name}"), label, strong, action)
        };
        let browser = if asks {
            button(
                "use_oauth",
                "Use OAuth anyway",
                false,
                Box::new(actions::UseOAuth) as Box<dyn Action>,
            )
        } else {
            button(
                "submit_browser",
                "Log in with the browser",
                false,
                Box::new(actions::SubmitBrowser),
            )
        };
        Self::button_row()
            .child(button("submit", "Log in", true, Box::new(actions::Submit)))
            .child(browser)
            .child(button("cancel", "Cancel", false, Box::new(actions::Cancel)))
    }

    /// How the login that is out is doing, and the button that stops it.
    fn running_buttons(
        &self,
        p: u64,
        base: &str,
        policy: NetworkPolicy,
        sending: &Sending,
        cx: &App,
    ) -> gpui::Div {
        let text: SharedString = if sending.kept {
            "Logged in. Setting the account up…".into()
        } else if sending.stopping {
            "Stopping the login…".into()
        } else if policy == NetworkPolicy::Tor {
            tor_words(self.tor_status(cx).as_ref()).into()
        } else {
            "Logging in…".into()
        };
        Self::button_row()
            .child(self.form_note(
                format!("add-sending-{p}"),
                format!("{base}.sending"),
                Role::Status,
                text,
            ))
            .when(!sending.stopping && !sending.kept, |d| {
                d.child(self.text_button(
                    p,
                    format!("{base}.cancel"),
                    "Stop",
                    false,
                    Box::new(actions::Cancel),
                ))
            })
    }

    /// The server's login page: its address, what may be done with it, and
    /// the way back for a browser that cannot reach kyubi.
    fn login_page_face(
        &self,
        shell: gpui::Stateful<gpui::Div>,
        p: u64,
        base: &str,
        form: &AddForm,
        sending: &Sending,
        page: &LoginPage,
    ) -> gpui::Stateful<gpui::Div> {
        let t = &self.tokens;
        let button = |name: &str, label, strong, action: Box<dyn Action>| {
            self.text_button(p, format!("{base}.{name}"), label, strong, action)
        };
        let opens = matches!(page.step, PageStep::Open | PageStep::AskFirst);
        let copies = page.step != PageStep::Refuse;
        let role = if opens && page.step == PageStep::Open {
            Role::Paragraph
        } else {
            Role::Alert
        };
        let not_an_answer = page.not_an_answer.then(|| {
            self.form_note(
                format!("add-not-an-answer-{p}"),
                format!("{base}.not_an_answer"),
                Role::Alert,
                "That is not the address this login ends at. Copy the whole address, from http \
                 to its end.",
            )
        });
        shell
            .child(self.form_note(
                format!("add-page-{p}"),
                format!("{base}.page"),
                role,
                page_words(page.step),
            ))
            .when(copies, |d| {
                d.child(
                    div()
                        .p(scaled(8.))
                        .rounded(RADIUS_CONTROL)
                        .border(OUTLINE)
                        .border_color(t.divider)
                        .bg(t.background)
                        .text_size(scaled(12.))
                        .truncate()
                        .child(crate::emoji::text(&page.address)),
                )
                .child(
                    Self::button_row()
                        .when(opens, |d| {
                            d.child(button(
                                "open_page",
                                "Open in browser",
                                true,
                                Box::new(actions::OpenPage),
                            ))
                        })
                        .child(button(
                            "copy_page",
                            "Copy link",
                            !opens,
                            Box::new(actions::CopyPage),
                        )),
                )
                .child(self.form_note(
                    format!("add-way-back-{p}"),
                    format!("{base}.way_back"),
                    Role::Paragraph,
                    WAY_BACK,
                ))
                .child(self.add_field(
                    "Address the browser ended at",
                    "AddAccountAnswer",
                    &form.answer,
                ))
                .children(not_an_answer)
            })
            .child(
                Self::button_row()
                    .when(copies && !sending.stopping, |d| {
                        d.child(button(
                            "answer",
                            "Continue",
                            false,
                            Box::new(actions::Answer),
                        ))
                    })
                    .when(sending.stopping, |d| {
                        d.child(self.form_note(
                            format!("add-stopping-{p}"),
                            format!("{base}.sending"),
                            Role::Status,
                            "Stopping the login…",
                        ))
                    })
                    .child(button("cancel", "Cancel", false, Box::new(actions::Cancel))),
            )
    }
}
