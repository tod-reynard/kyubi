// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The lists of VPN exits, in the account manager
//! ([D1390, D1391](../../../../docs/architecture.md#decision-records)).
//!
//! The sheet takes the place of what the account manager shows, also of an
//! open form for an account, until `escape` goes back to it. It tells which
//! lists are kept, and gets, loads and forgets them. A provider is asked for
//! its list when the user presses the button that names its server, and at no
//! other time; the request goes through the provider's own VPN or nowhere.
//!
//! Exits are drawn from the lists by the forms and on an account's page
//! (`exits.rs`).

use std::sync::Arc;

use gpui::{
    App, Context, InteractiveElement as _, ParentElement as _, PathPromptOptions, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::vpn_exits::FetchLists;
use kyubi_matrix::account::exits::{NoExits, list_host};
use kyubi_matrix::account::manager::Manager;
use kyubi_matrix::exit_lists::NotTaken;
use kyubi_matrix::storage::exits::{ExitSource, ListFacts};

use super::Workspace;
use super::exits::Busy;
use super::labels::{system_zone, time_text};
use super::questions::Answer;
use crate::accounts::AccountsGlobal;
use crate::theme::scaled;
use crate::views::ViewKind;

/// The actions of the sheet, and those that draw an exit for a form.
pub mod actions {
    gpui::actions!(
        vpn_exits,
        [
            /// Open the lists of VPN exits.
            Open,
            /// Ask Mullvad for the list of its exits, through its VPN.
            FetchMullvad,
            /// Ask IVPN for the list of its exits, through its VPN.
            FetchIvpn,
            /// Take a file as your own list of exits.
            LoadFile,
            /// Forget Mullvad's list, and which of its exits were used.
            /// Accounts that have one of them keep it.
            ForgetMullvad,
            /// Forget IVPN's list, and which of its exits were used.
            /// Accounts that have one of them keep it.
            ForgetIvpn,
            /// Forget your own list, and which of its exits were used.
            /// Accounts that have one of them keep it.
            ForgetOwn,
            /// Fill in a Mullvad exit that no other account has, in the form
            /// that connects an account through a proxy.
            PickMullvad,
            /// Fill in an IVPN exit that no other account has, in the form
            /// that connects an account through a proxy.
            PickIvpn,
            /// Fill in an exit of your own list that no other account has,
            /// in the form that connects an account through a proxy.
            PickOwn,
            /// Go back to what the account manager showed.
            Close,
        ]
    );
}

/// What the sheet says it is for.
const ABOUT: &str = "Mullvad and IVPN run a proxy on each of their servers, which answers only \
     inside their VPN. With the VPN on, each account can leave by another server, so that \
     homeservers do not see one IP address for all of them.";

/// What it says of what an exit does not hide.
const NOT_HIDDEN: &str = "The VPN provider can still see that all these accounts are one \
     customer's, and which homeservers they use. Kyubi cannot change that. Use Tor for an account \
     where it matters.";

/// What it says where the setting forbids a request.
const MAY_NOT: &str = "The setting network.vpn_exits.fetch_lists does not let Kyubi ask for this \
     list. You can load a list from a file.";

/// What it says of a list of the user's own.
const OWN_LIST: &str = "A text file with one exit on each line: its address, and if you like its \
     port, its country and a name, as in 10.124.0.7:1080 SE Stockholm. Only addresses of private \
     networks are taken.";

/// An open sheet. It tells how many exits a list has, and none of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExitsSnap {
    /// The lists that are kept; none until they were read.
    pub lists: Option<Vec<ExitListSnap>>,
    /// `fetching` or `changing`, while something is done to them.
    pub busy: Option<&'static str>,
    /// Why the last of that failed.
    pub problem: Option<&'static str>,
    /// Whether providers may be asked for their lists.
    pub may_fetch: bool,
}

/// A list of an open sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExitListSnap {
    /// `mullvad`, `ivpn` or `own`.
    pub list: &'static str,
    /// How many exits it has.
    pub exits: usize,
    /// How many of them are in service.
    pub up: usize,
    /// In how many countries they stand.
    pub countries: usize,
}

const fn name(source: ExitSource) -> &'static str {
    match source {
        ExitSource::Mullvad => "Mullvad",
        ExitSource::Ivpn => "IVPN",
        ExitSource::Own => "Your own list",
    }
}

fn counted(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// What a kept list holds, and from when it is.
fn facts_words(facts: ListFacts) -> String {
    let exits = counted(facts.exits, "exit", "exits");
    let countries = match facts.countries {
        0 => String::new(),
        n => format!(" in {}", counted(n, "country", "countries")),
    };
    let down = match facts.exits.saturating_sub(facts.up) {
        0 => String::new(),
        n => format!(", {n} out of service"),
    };
    let words = format!("{exits}{countries}{down}");
    match time_text(facts.fetched.saturating_mul(1000), &system_zone()) {
        Some(time) => format!("{words}. From {time}."),
        None => format!("{words}."),
    }
}

/// Why there is no new list of `source`.
fn failure_words(source: ExitSource, why: NoExits) -> String {
    let host = list_host(source).unwrap_or("The server");
    match why {
        NoExits::NotAllowed => "Nothing was sent: your settings do not allow it.".to_owned(),
        NoExits::NoTunnel => format!(
            "Nothing answered inside the VPN. Check that {} is on and connected, then try again. \
             Kyubi does not ask for the list any other way.",
            name(source)
        ),
        NoExits::NoAnswer => format!("{host} did not give its list. Try again later."),
        NoExits::NotTaken(NotTaken::TooLarge) => {
            "That list is too large, so it was not taken.".to_owned()
        }
        NoExits::NotTaken(NotTaken::NothingUsable) => {
            "That list has no exit that can be used, so it was not taken.".to_owned()
        }
        NoExits::NotTaken(NotTaken::Unreadable) => {
            "That is no list of exits Kyubi can read, so it was not taken.".to_owned()
        }
        NoExits::NoFile => "That file could not be read.".to_owned(),
        NoExits::NotKept => "The lists could not be read or saved on this computer. The log says \
             which step failed."
            .to_owned(),
    }
}

impl Workspace {
    /// Whether account manager `panel` shows the sheet: its key context then
    /// says `exits`.
    pub(super) fn exits_shown(&self, panel: u64) -> bool {
        // Any other question than a form for an account lies over it.
        let form = self.adding_account(panel) || self.changing_connection(panel);
        self.exits.open.contains(&panel) && (form || !self.manager_asks(panel))
    }

    /// `vpn_exits::Open`. A form for an account waits behind the sheet, and
    /// any other question is answered first.
    pub(super) fn open_exits(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.focused_manager().is_none() {
            self.open_in_preview(ViewKind::AccountManager.facts(), window, cx);
        }
        let Some(panel) = self.focused_manager() else {
            return;
        };
        let form = self.adding_account(panel) || self.changing_connection(panel);
        if self.manager_asks(panel) && !form {
            self.status = Some("Refused: close the open dialog first (escape)".into());
            cx.notify();
            return;
        }
        if self.palette.is_some() {
            self.close_palette(window, cx);
        }
        self.exits.open.insert(panel);
        self.exits.failed = None;
        self.read_exit_lists(window, cx);
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// The panel whose sheet has the keys, and what keeps the lists, where
    /// nothing is being done to them.
    fn exits_ready(&mut self, cx: &Context<'_, Self>) -> Option<Arc<Manager>> {
        let _panel = self.focused_manager().filter(|p| self.exits_shown(*p))?;
        if self.exits.busy.is_some() {
            self.status = Some("Refused: the last change to the lists is not finished".into());
            return None;
        }
        let manager = cx.try_global::<AccountsGlobal>();
        if manager.is_none() {
            self.status = Some("Refused: no account manager in this build".into());
        }
        manager.map(|global| Arc::clone(&global.0))
    }

    /// `vpn_exits::Fetch`: asks the provider, now and once.
    pub(super) fn fetch_exit_list(
        &mut self,
        source: ExitSource,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(manager) = self.exits_ready(cx) {
            let may = self.may_fetch_exits(cx);
            let answer = manager.fetch_exits(source, may, self.window_profile());
            self.await_exit_lists((source, Busy::Fetching(source)), answer, window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `vpn_exits::Forget`.
    pub(super) fn forget_exit_list(
        &mut self,
        source: ExitSource,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(manager) = self.exits_ready(cx) {
            if self.exits.facts(source).is_some() {
                let answer = manager.forget_exits(source);
                self.await_exit_lists((source, Busy::Changing), answer, window, cx);
            } else {
                self.status = Some("Refused: that list is not kept".into());
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `vpn_exits::LoadFile`: has the user choose a file in the system's own
    /// dialog.
    pub(super) fn choose_exit_list(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if self.exits_ready(cx).is_some() {
            let chosen = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            });
            // Dropped with the window, or when another one is asked for.
            self.exits.choosing = Some(cx.spawn_in(window, async move |this, cx| {
                let path = match chosen.await {
                    Ok(Ok(Some(paths))) => paths.into_iter().next(),
                    _ => None,
                };
                let Some(path) = path else { return };
                let _gone = this.update_in(cx, |this, window, cx| {
                    let manager = cx.try_global::<AccountsGlobal>();
                    if let Some(manager) = manager.filter(|_| this.exits.busy.is_none()) {
                        let answer = manager.0.load_exits(path);
                        let busy = (ExitSource::Own, Busy::Changing);
                        this.await_exit_lists(busy, answer, window, cx);
                    }
                    this.data_revision += 1;
                    cx.notify();
                });
            }));
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `vpn_exits::Close`: back to what the sheet lay over.
    pub(super) fn close_exits(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        if !self.exits.open.remove(&panel) {
            return;
        }
        if self.changing_connection(panel) {
            self.focus_connection(panel, window, cx);
        } else if self.adding_account(panel) {
            self.focus_add_field(panel, window, cx);
        } else {
            self.sync_focus(window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The sheet of account manager `p`, while it is open.
    pub(super) fn render_exits(&self, p: u64, cx: &App) -> Option<Stateful<gpui::Div>> {
        if !self.exits_shown(p) {
            return None;
        }
        let t = &self.tokens;
        let base = format!("kyubi.panel.account_manager.{p}.exits");
        let title = "VPN exits";
        let note = |name: &str, role, text: SharedString| {
            self.form_note(
                format!("{base}-{name}"),
                format!("{base}.{name}"),
                role,
                text,
            )
        };
        let sections = ExitSource::ALL.map(|source| self.exits_section(p, &base, source, cx));
        let close = self.answers(
            p,
            &base,
            vec![Answer::plain("close", "Back".to_owned(), actions::Close)],
            &[],
        );
        Some(
            div()
                .id(SharedString::from(base.clone()))
                .role(Role::Group)
                .aria_label(title)
                .accessibility_id(base.clone())
                .flex()
                .flex_col()
                .gap(scaled(14.))
                .child(
                    div()
                        .id(SharedString::from(format!("{base}-title")))
                        .role(Role::Heading)
                        .aria_label(title)
                        .accessibility_id(format!("{base}.heading"))
                        .text_size(scaled(16.))
                        .text_color(t.text)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(note("about", Role::Paragraph, ABOUT.into()))
                .child(note("not_hidden", Role::Note, NOT_HIDDEN.into()))
                .children(sections)
                .child(close),
        )
    }

    /// What the sheet has of one list.
    fn exits_section(&self, p: u64, base: &str, source: ExitSource, cx: &App) -> gpui::Div {
        let word = source.word();
        let note = |name: &str, role, text: SharedString| {
            self.form_note(
                format!("{base}-{word}-{name}"),
                format!("{base}.{word}.{name}"),
                role,
                text,
            )
        };
        let facts = self.exits.facts(source);
        let host = list_host(source);
        let may = self.may_fetch_exits(cx) == FetchLists::WhenAsked;
        let fetching = self.exits.busy == Some(Busy::Fetching(source));
        let state = match (facts, self.exits.lists.is_some()) {
            (Some(facts), _) => facts_words(facts),
            (None, true) => "No list yet.".to_owned(),
            (None, false) => "Looking for a list…".to_owned(),
        };
        let says: String = match host {
            Some(_) if !may => MAY_NOT.to_owned(),
            Some(host) => format!(
                "{} has to be on. The request goes to {host} through the VPN, and carries nothing \
                 of your accounts.",
                name(source)
            ),
            None => OWN_LIST.to_owned(),
        };
        let failed = self
            .exits
            .failed
            .filter(|(of, _)| *of == source)
            .map(|(_, why)| note("problem", Role::Alert, failure_words(source, why).into()));
        let busy = self.exits.busy.is_some();
        let fetch = |to: &str| {
            let again = if facts.is_some() { " again" } else { "" };
            format!("Get the list{again} from {to}")
        };
        let forget = "Forget the list".to_owned();
        let (get, forget) = match source {
            ExitSource::Mullvad => (
                Answer::plain(
                    "fetch_mullvad",
                    fetch(host.unwrap_or_default()),
                    actions::FetchMullvad,
                )
                .faint(busy || !may),
                Answer::plain("forget_mullvad", forget, actions::ForgetMullvad),
            ),
            ExitSource::Ivpn => (
                Answer::plain(
                    "fetch_ivpn",
                    fetch(host.unwrap_or_default()),
                    actions::FetchIvpn,
                )
                .faint(busy || !may),
                Answer::plain("forget_ivpn", forget, actions::ForgetIvpn),
            ),
            ExitSource::Own => (
                Answer::plain("load_file", "Load a file…".to_owned(), actions::LoadFile)
                    .faint(busy),
                Answer::plain("forget_own", forget, actions::ForgetOwn),
            ),
        };
        let answers = std::iter::once(get)
            .chain(facts.is_some().then_some(forget))
            .collect();
        self.section(
            base,
            word,
            name(source),
            None,
            div()
                .flex()
                .flex_col()
                .gap(scaled(6.))
                .child(note("state", Role::Paragraph, state.into()))
                .child(note("says", Role::Note, says.into()))
                .children(
                    fetching
                        .then(|| note("fetching", Role::Status, "Asking through the VPN…".into())),
                )
                .children(failed)
                .child(self.answers(p, base, answers, &[])),
        )
    }

    /// The sheet of account manager `p`, for the snapshot.
    pub(super) fn exits_snap(&self, p: u64, cx: &App) -> Option<ExitsSnap> {
        self.exits_shown(p).then(|| ExitsSnap {
            lists: self.exits.lists.as_ref().map(|lists| {
                lists
                    .iter()
                    .map(|list| ExitListSnap {
                        list: list.source.word(),
                        exits: list.exits,
                        up: list.up,
                        countries: list.countries,
                    })
                    .collect()
            }),
            busy: self.exits.busy.map(|busy| match busy {
                Busy::Fetching(_) => "fetching",
                Busy::Changing => "changing",
            }),
            problem: self.exits.failed.map(|(_, why)| why.word()),
            may_fetch: self.may_fetch_exits(cx) == FetchLists::WhenAsked,
        })
    }
}
