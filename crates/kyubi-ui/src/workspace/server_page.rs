// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The homeserver's own account page, for an account that was logged in
//! with OAuth ([D543, D544](../../../../docs/architecture.md#decision-records)).
//!
//! Such an account's devices are signed out, and the account deactivated,
//! only on that page. Its address is asked for when the user wants to go
//! there. What may be done with it is the core's `login_page`, as for a
//! page to log in on: an account that uses Tor never opens it from here.
//! The address names the homeserver, so it is drawn as text and is in no
//! role, label, snapshot or log.

use gpui::{
    AnyElement, Context, IntoElement as _, ParentElement as _, Role, SharedString, Styled as _,
    Window, div,
};
use kyubi_core::add_account::PageStep;
use kyubi_core::egress::PanelPolicy;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::devices::{DevicesCommand, PageFor, page_step};
use tokio::sync::oneshot;

use super::questions::Answer;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{Workspace, link_opener};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled};

/// Where a panel is with the server's page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum ServerPage {
    /// It was not asked for.
    #[default]
    NotAsked,
    /// The account was asked where it is, under this number.
    Asking(u64),
    /// The server names none.
    None,
    /// The server did not answer.
    Failed,
    /// It is there.
    At {
        /// Its address, for the browser, the clipboard and the text drawn.
        address: String,
    },
}

/// Which part of an account's page shows the server's page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PagePlace {
    /// The list of devices.
    Devices,
    /// The question about deactivating the account.
    Deed,
}

impl PagePlace {
    const fn purpose(self) -> PageFor {
        match self {
            Self::Devices => PageFor::Devices,
            Self::Deed => PageFor::Deactivation,
        }
    }
}

/// The step's name in snapshots.
pub(super) const fn step_name(step: PageStep) -> &'static str {
    match step {
        PageStep::Open => "open",
        PageStep::AskFirst => "ask_first",
        PageStep::ShowOnly { .. } => "show_only",
        PageStep::Refuse => "refuse",
    }
}

/// What is said of the page, by what may be done with it.
const fn page_words(step: PageStep) -> &'static str {
    match step {
        PageStep::Open => {
            "It sees the address, cookies and other traits of the browser you open it in: copy \
             the link to use another one."
        }
        PageStep::AskFirst => {
            "Your browser does not use this account's proxy: if you open the page there, the \
             server sees this computer's IP address. Copy the link into a browser that uses the \
             proxy to avoid that."
        }
        PageStep::ShowOnly {
            new_identity: false,
        } => {
            "This account uses Tor, so Kyubi does not open the page: copy the link into Tor \
             Browser."
        }
        PageStep::ShowOnly { new_identity: true } => {
            "This account uses Tor, so Kyubi does not open the page: copy the link into Tor \
             Browser. Choose New Identity there first, so that this visit shares nothing with \
             your other accounts."
        }
        PageStep::Refuse => "The address the server gave is no web page.",
    }
}

impl Workspace {
    fn server_page(&self, panel: u64, place: PagePlace) -> Option<(usize, &ServerPage)> {
        match place {
            PagePlace::Devices => {
                let sheet = self.account_page.devices.get(&panel)?;
                Some((sheet.account, &sheet.page))
            }
            PagePlace::Deed => {
                let deed = self.account_page.deeds.get(&panel)?;
                Some((deed.account, &deed.page))
            }
        }
    }

    fn server_page_mut(&mut self, panel: u64, place: PagePlace) -> Option<&mut ServerPage> {
        match place {
            PagePlace::Devices => Some(&mut self.account_page.devices.get_mut(&panel)?.page),
            PagePlace::Deed => Some(&mut self.account_page.deeds.get_mut(&panel)?.page),
        }
    }

    /// What may be done with the server's page of account `account` at
    /// `address`, with the connection and `network.tor.required` as they
    /// stand. Where they are not known it is only shown.
    fn page_step_of(&self, account: usize, address: &str, cx: &gpui::App) -> PageStep {
        let (policy, require_tor) = match self.panel_policy(account, cx) {
            PanelPolicy::Known {
                policy,
                require_tor,
            } => (policy, require_tor),
            PanelPolicy::Unknown => (kyubi_core::egress::NetworkPolicy::Tor, true),
        };
        page_step(address, policy, require_tor)
    }

    /// Asks where the server's page is, for `place` in panel `panel`.
    pub(super) fn ask_server_page(
        &mut self,
        panel: u64,
        place: PagePlace,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((account, page)) = self.server_page(panel, place) else {
            return;
        };
        if matches!(page, ServerPage::Asking(_)) {
            return;
        }
        let (done, answer) = oneshot::channel();
        let command = Command::Devices(DevicesCommand::Page {
            page: place.purpose(),
            done,
        });
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|model| model.handle.command(command).is_ok());
        let asked = self.account_page.ask();
        if let Some(page) = self.server_page_mut(panel, place) {
            *page = if sent {
                ServerPage::Asking(asked)
            } else {
                ServerPage::Failed
            };
        }
        self.data_revision += 1;
        cx.notify();
        if !sent {
            return;
        }
        self.account_page.pending += 1;
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _updated = this.in_place(cx, |this, _, cx| {
                this.account_page.pending = this.account_page.pending.saturating_sub(1);
                if let Some(page) = this
                    .server_page_mut(panel, place)
                    .filter(|page| **page == ServerPage::Asking(asked))
                {
                    *page = match answer {
                        Ok(Ok(Some(address))) => ServerPage::At { address },
                        Ok(Ok(None)) => ServerPage::None,
                        Ok(Err(_)) | Err(_) => ServerPage::Failed,
                    };
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Hands the server's page to the system's browser, where the core lets
    /// this account.
    pub(super) fn open_server_page(
        &mut self,
        panel: u64,
        place: PagePlace,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((account, ServerPage::At { address })) = self.server_page(panel, place) else {
            self.status = Some("Refused: no page of the homeserver is shown".into());
            cx.notify();
            return;
        };
        let said = match self.page_step_of(account, address, cx) {
            PageStep::Open | PageStep::AskFirst => {
                link_opener::open_in_browser(address, self.panel_policy(account, cx), cx)
            }
            PageStep::ShowOnly { .. } | PageStep::Refuse => {
                Err("Refused: this account does not open pages in the browser; copy the link")
            }
        };
        self.status = Some(match said {
            Ok(()) => "The homeserver's page opened in the browser".into(),
            Err(why) => why.into(),
        });
        cx.notify();
    }

    /// Copies the address of the server's page.
    pub(super) fn copy_server_page(
        &mut self,
        panel: u64,
        place: PagePlace,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((account, ServerPage::At { address })) = self.server_page(panel, place) else {
            self.status = Some("Refused: no page of the homeserver is shown".into());
            cx.notify();
            return;
        };
        if self.page_step_of(account, address, cx) == PageStep::Refuse {
            self.status = Some("Refused: that is no web page".into());
            cx.notify();
            return;
        }
        let (address, from) = (address.clone(), self.origin(account));
        self.status = Some(StatusLine::copied(
            "Link",
            crate::clipboard::copy(&address, from.as_ref(), cx),
        ));
        cx.notify();
    }

    /// What `place` of panel `p` says of the server's page, under `base`,
    /// and the answers that go with it.
    pub(super) fn render_server_page(
        &self,
        p: u64,
        base: &str,
        place: PagePlace,
        open: Answer,
        copy: Answer,
        cx: &gpui::App,
    ) -> Option<AnyElement> {
        let t = &self.tokens;
        let (account, page) = self.server_page(p, place)?;
        let note = |role, text: &'static str| {
            self.form_note(
                format!("{base}-page"),
                format!("{base}.page"),
                role,
                SharedString::from(text),
            )
        };
        match page {
            ServerPage::NotAsked => None,
            ServerPage::Asking(_) => Some(note(Role::Status, "Asking for the server's page…")),
            ServerPage::None => Some(note(
                Role::Alert,
                "The homeserver does not say where its account page is. Look on its website.",
            )),
            ServerPage::Failed => Some(note(
                Role::Alert,
                "The homeserver did not say where its account page is. Try again later.",
            )),
            ServerPage::At { address } => {
                let step = self.page_step_of(account, address, cx);
                let opens = matches!(step, PageStep::Open | PageStep::AskFirst);
                let role = if step == PageStep::Open {
                    Role::Paragraph
                } else {
                    Role::Alert
                };
                let mut answers = Vec::new();
                if opens {
                    answers.push(open);
                }
                if step != PageStep::Refuse {
                    answers.push(copy);
                }
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(scaled(8.))
                        .child(note(role, page_words(step)))
                        .child(
                            div()
                                .p(scaled(8.))
                                .rounded(RADIUS_CONTROL)
                                .border(OUTLINE)
                                .border_color(t.divider)
                                .bg(t.background)
                                .text_size(scaled(12.))
                                .truncate()
                                .child(crate::emoji::text(address)),
                        )
                        .child(self.answers(p, base, answers, &[]))
                        .into_any_element(),
                )
            }
        }
    }

    /// The server's page of `place` in panel `p`, for the snapshot.
    pub(super) fn server_page_snap(
        &self,
        p: u64,
        place: PagePlace,
        cx: &gpui::App,
    ) -> Option<&'static str> {
        let (account, page) = self.server_page(p, place)?;
        match page {
            ServerPage::NotAsked => None,
            ServerPage::Asking(_) => Some("asking"),
            ServerPage::None => Some("none"),
            ServerPage::Failed => Some("failed"),
            ServerPage::At { address } => Some(step_name(self.page_step_of(account, address, cx))),
        }
    }
}
