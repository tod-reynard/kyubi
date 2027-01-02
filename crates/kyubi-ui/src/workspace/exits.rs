// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! VPN exits in the forms that connect an account and on its page
//! ([D1390](../../../../docs/architecture.md#decision-records)).
//!
//! A form that offers a proxy can fill its address in with an exit drawn
//! from a kept list (`exits_sheet.rs`), and then says which exit that is.
//! The exit belongs to the address: once the user types another one, the
//! account has a proxy of its own like any other. An account that has an
//! exit gets another one of the same list on its page.
//!
//! The core draws (`kyubi_core::vpn_exits`), and no exit is given to two
//! accounts. Which exit it is is drawn for the user alone: it is in no
//! snapshot and no log.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    Window, div,
};
use gpui_base::input::InputState;
use kyubi_core::egress::NetworkPolicy as Policy;
use kyubi_core::vpn_exits::{ExitChange, FetchLists, Rules};
use kyubi_matrix::account::exits::NoExits;
use kyubi_matrix::account::manager::Manager;
use kyubi_matrix::storage::NetworkPolicy;
use kyubi_matrix::storage::exits::{
    ExitMark, ExitSettings, ExitSource, ListFacts, Seeker, country,
};
use kyubi_settings::groups::{self, CountryCode, VpnExits};
use kyubi_settings::store::{Context as Scope, Place, Settings};

use super::Workspace;
use super::exits_sheet::actions::{Open, PickIvpn, PickMullvad, PickOwn};
use super::questions::Answer;
use super::staged::InPlace as _;
use super::status::StatusLine;
use crate::accounts::AccountsGlobal;
use crate::settings::SettingsGlobal;
use crate::theme::scaled;

/// What the page and the forms say of whom an exit of `list` hides what
/// from.
pub(super) const fn what_it_hides(list: ExitSource) -> &'static str {
    match list {
        ExitSource::Mullvad | ExitSource::Ivpn => {
            "The homeserver sees this exit's IP address, and Kyubi gives it to no other account. \
             Your VPN provider can still see that all accounts on its exits are one customer's."
        }
        ExitSource::Own => {
            "The homeserver sees this exit's IP address, and Kyubi gives it to no other account. \
             Whoever runs the proxies on your list can still see that the accounts on them belong \
             together."
        }
    }
}

/// What they say of an exit of `list` that is not reached.
pub(super) const fn what_it_needs(list: ExitSource) -> &'static str {
    match list {
        ExitSource::Mullvad | ExitSource::Ivpn => {
            "It works only while the VPN is on. Without the VPN the account does not connect."
        }
        ExitSource::Own => {
            "When this proxy doesn't answer, the account does not connect. One inside a VPN answers \
             only while the VPN is on."
        }
    }
}

/// Whether the way to `exit` lies inside a VPN for certain, so that the
/// forms need not warn of it. Nobody knows that of a list of the user's own.
pub(super) fn lies_inside(exit: Option<&ExitMark>) -> bool {
    exit.is_some_and(|mark| mark.list != ExitSource::Own)
}

/// What a form says that is sent before its exit is there.
pub(super) const STILL_PICKING: &str = "Wait until the exit is picked";

/// What the status line says where no exit is left.
const NONE_LEFT: &str = "No exit: the list has none left that no other account uses and that \
     fits the countries in your settings";

/// What the window knows of VPN exits.
#[derive(Default)]
pub(super) struct ExitsUi {
    /// The account manager panels that show the sheet.
    pub(super) open: HashSet<u64>,
    /// The lists that are kept, once they were read.
    pub(super) lists: Option<Vec<ListFacts>>,
    /// What is being done to the lists.
    pub(super) busy: Option<Busy>,
    /// What the last of that failed at.
    pub(super) failed: Option<(ExitSource, NoExits)>,
    /// The system's dialog for a file.
    pub(super) choosing: Option<Task<()>>,
    /// The accounts another exit is being drawn for.
    drawing: HashSet<usize>,
    /// Answers that are out.
    pending: usize,
}

/// What is being done to the lists. One thing at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Busy {
    /// One is being fetched.
    Fetching(ExitSource),
    /// A file is being read, or a list forgotten.
    Changing,
}

impl ExitsUi {
    /// How many answers are waited for, for the idle signal.
    pub(super) const fn pending(&self) -> usize {
        self.pending
    }

    /// The lists an exit can be drawn from.
    pub(super) fn kept(&self) -> impl Iterator<Item = ExitSource> + '_ {
        self.lists.iter().flatten().map(|list| list.source)
    }

    /// What is known of `source`'s list, while it is kept.
    pub(super) fn facts(&self, source: ExitSource) -> Option<ListFacts> {
        let lists = self.lists.iter().flatten();
        lists.copied().find(|list| list.source == source)
    }

    /// Forgets what panels that are gone had open.
    pub(super) fn keep(&mut self, live: &[u64]) {
        self.open.retain(|raw| live.contains(raw));
    }

    /// The panels this keeps state for, for the workspace walk's check that
    /// each names a live panel.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("ExitsUi.open", self.open.iter().copied().collect())]
    }
}

/// An exit that is held for somebody, and let go of with this.
struct Held {
    manager: Arc<Manager>,
    seeker: Seeker,
    lets_go: bool,
}

impl Held {
    const fn new(manager: Arc<Manager>, seeker: Seeker) -> Self {
        Self {
            manager,
            seeker,
            lets_go: true,
        }
    }

    /// Leaves the hold to another that stands for it, or to the account's
    /// entry in the registry, which ends it once it is written.
    fn leave(mut self) {
        self.lets_go = false;
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if self.lets_go {
            self.manager.release_exit(self.seeker);
        }
    }
}

/// What a form keeps of the exit it filled its address in with.
pub(super) struct FormExit {
    seeker: Seeker,
    /// The exit and its address. It counts while the field has that
    /// address.
    picked: Option<(String, ExitMark)>,
    held: Option<Held>,
    /// Whether one is being drawn.
    drawing: bool,
    /// Why the last press gave none.
    pub(super) none: Option<SharedString>,
}

impl FormExit {
    /// For a form of `seeker`, whose account is connected by `now`.
    pub(super) fn new(seeker: Seeker, now: Option<&NetworkPolicy>) -> Self {
        let picked = now.and_then(|network| match network {
            NetworkPolicy::Proxy {
                url,
                exit: Some(exit),
            } => Some((url.clone(), exit.clone())),
            _ => None,
        });
        Self {
            seeker,
            picked,
            held: None,
            drawing: false,
            none: None,
        }
    }

    /// The exit at `address`, where that is the one that was picked.
    pub(super) fn at(&self, address: &str) -> Option<&ExitMark> {
        let (url, exit) = self.picked.as_ref()?;
        (url == address).then_some(exit)
    }

    /// `network`, named as the exit that was picked where it is that one.
    pub(super) fn named(&self, network: NetworkPolicy) -> NetworkPolicy {
        match network {
            NetworkPolicy::Proxy { url, exit: None } => {
                let exit = self.at(&url).cloned();
                NetworkPolicy::Proxy { url, exit }
            }
            other => other,
        }
    }

    /// Whom it is drawn for.
    pub(super) const fn seeker(&self) -> Seeker {
        self.seeker
    }

    /// Whether one is being drawn.
    pub(super) const fn drawing(&self) -> bool {
        self.drawing
    }

    /// Leaves the exit to the account the form connects to `network`, whose
    /// registry entry takes it over. An exit that is not what the form said
    /// in the end is let go of.
    pub(super) fn hand_over(&mut self, network: &NetworkPolicy) {
        if network.exit().is_some()
            && let Some(held) = self.held.take()
        {
            held.leave();
        }
    }
}

/// The value of `key` as one account or window has it; none where it cannot
/// be read, or only stands in for one that cannot (D147).
fn exits_of<T>(
    settings: &Settings,
    scope: &Scope<'_>,
    keys: &[&str],
    take: impl FnOnce(VpnExits) -> T,
) -> Option<T> {
    let stack = settings.stack(scope).ok()?;
    for key in keys {
        // A list of countries has no safest value to stand in for it.
        if stack.is_lost(key) || stack.inspect(key).ok()?.stands_in() {
            return None;
        }
    }
    stack.group::<VpnExits>().ok().map(take)
}

fn rules_in(settings: &Settings, scope: &Scope<'_>) -> Rules {
    let keys = [
        "network.vpn_exits.countries",
        "network.vpn_exits.avoid_countries",
        "network.vpn_exits.different_countries",
    ];
    let codes = |list: &[CountryCode]| -> Option<Vec<_>> {
        list.iter().map(|code| country(Some(&code.0))).collect()
    };
    exits_of(settings, scope, &keys, |group| {
        Some(Rules::Read {
            only: codes(&group.countries)?,
            never: codes(&group.avoid_countries)?,
            different: group.different_countries,
        })
    })
    .flatten()
    .unwrap_or(Rules::Unread)
}

/// What `settings` say of account `acct`'s VPN exit now. What cannot be read
/// draws none and changes none (VX-5, VX-8).
#[must_use]
pub fn exit_settings(settings: &Settings, acct: &str) -> ExitSettings {
    let scope = Scope::Account {
        account: acct,
        place: Place::Account,
    };
    let keys = ["network.vpn_exits.change"];
    ExitSettings {
        rules: rules_in(settings, &scope),
        change: match exits_of(settings, &scope, &keys, |group| group.change) {
            Some(groups::ExitChange::ByHand) => ExitChange::ByHand,
            Some(groups::ExitChange::WhenConnecting) => ExitChange::WhenConnecting,
            None => ExitChange::Unread,
        },
    }
}

impl Workspace {
    /// The exit of the form that is open in account manager `panel`.
    fn form_exit(&mut self, panel: u64) -> Option<&mut FormExit> {
        if let Some(form) = self.account_page.connecting.get_mut(&panel) {
            return Some(&mut form.exit);
        }
        self.adding.exit_mut(panel)
    }

    /// The field of that form for a proxy's address.
    pub(super) fn exit_field(&self, panel: u64) -> Option<Entity<InputState>> {
        let connecting = self.account_page.connecting.get(&panel);
        connecting
            .and_then(|form| form.endpoint(Policy::Proxy))
            .or_else(|| self.adding.get(panel)?.endpoint(Policy::Proxy))
            .cloned()
    }

    /// Whether the form in `panel` is at the choice of a proxy now, so that
    /// an exit can be drawn for it.
    fn offers_exits(&self, panel: u64, cx: &App) -> bool {
        if self.exits.open.contains(&panel) {
            return false;
        }
        if let Some(form) = self.account_page.connecting.get(&panel) {
            return form.chosen() == Policy::Proxy;
        }
        let form = self.adding.get(panel).filter(|f| f.sending.is_none());
        form.is_some_and(|form| self.connection(form, cx).1 == Policy::Proxy)
    }

    /// What a form at the choice of a proxy has below the address: the exit
    /// that is there, and the buttons that draw one. `exit` is the form's,
    /// and `address` what its field holds.
    pub(super) fn render_exit_choice(
        &self,
        p: u64,
        base: &str,
        (exit, address): (&FormExit, &str),
    ) -> Vec<AnyElement> {
        let note = |name: &str, role, text: SharedString| {
            self.form_note(
                format!("{base}-exit-{name}"),
                format!("{base}.exit.{name}"),
                role,
                text,
            )
        };
        let mut shown = Vec::new();
        let at = exit.at(address);
        if let Some(mark) = at {
            // Where an account leaves from is no business of what reads the
            // window's tree, so the role's label says only that it is one.
            shown.push(self.exit_line(base, mark));
            let (hides, needs) = (what_it_hides(mark.list), what_it_needs(mark.list));
            shown.push(note("hides", Role::Note, hides.into()));
            shown.push(note("needs_vpn", Role::Note, needs.into()));
        }
        if exit.drawing {
            shown.push(note("drawing", Role::Status, "Picking an exit…".into()));
        }
        if let Some(why) = &exit.none {
            shown.push(note("none", Role::Alert, why.clone()));
        }
        let kept: Vec<ExitSource> = self.exits.kept().collect();
        let mut answers: Vec<Answer> = kept
            .iter()
            .map(|source| {
                let again = at.is_some_and(|mark| mark.list == *source);
                let words = pick_words(*source, again).to_owned();
                match source {
                    ExitSource::Mullvad => Answer::plain("mullvad", words, PickMullvad),
                    ExitSource::Ivpn => Answer::plain("ivpn", words, PickIvpn),
                    ExitSource::Own => Answer::plain("own", words, PickOwn),
                }
            })
            .collect();
        answers.push(Answer::plain(
            "lists",
            if kept.is_empty() {
                "Use a VPN exit…"
            } else {
                "Lists of VPN exits…"
            }
            .to_owned(),
            Open,
        ));
        shown.push(
            self.answers(p, &format!("{base}.exit"), answers, &[])
                .into_any_element(),
        );
        shown
    }

    /// The line that names an exit, for the eye alone.
    pub(super) fn exit_line(&self, base: &str, mark: &ExitMark) -> AnyElement {
        let t = &self.tokens;
        div()
            .id(SharedString::from(format!("{base}-exit-name")))
            .role(Role::Paragraph)
            .aria_label("A VPN exit of its own")
            .accessibility_id(format!("{base}.exit.name"))
            .text_size(scaled(12.5))
            .text_color(t.text)
            .child(format!("VPN exit: {}", mark.words()))
            .into_any_element()
    }

    /// Whether this window may ask a provider for its list.
    pub(super) fn may_fetch_exits(&self, cx: &App) -> FetchLists {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return FetchLists::Unread;
        };
        let scope = Scope::Window {
            profile: self.window_profile(),
        };
        let keys = ["network.vpn_exits.fetch_lists"];
        match exits_of(&settings.0, &scope, &keys, |group| group.fetch_lists) {
            Some(groups::ExitListFetch::Never) => FetchLists::Never,
            Some(groups::ExitListFetch::WhenAsked) => FetchLists::WhenAsked,
            None => FetchLists::Unread,
        }
    }

    /// What decides which exit `seeker` may have.
    fn exit_rules(&self, seeker: Seeker, cx: &App) -> Rules {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return Rules::Unread;
        };
        match seeker {
            Seeker::Account(acct) => exit_settings(&settings.0, &acct.to_string()).rules,
            Seeker::Form(_) => rules_in(
                &settings.0,
                &Scope::Window {
                    profile: self.window_profile(),
                },
            ),
        }
    }

    /// The exit account `index` has now, and the name for it.
    pub(super) fn exit_of(&self, index: usize, cx: &App) -> Option<ExitMark> {
        let model = self.accounts.get(index).filter(|a| !a.removed)?;
        if model.policy != Policy::Proxy {
            return None;
        }
        let manager = &cx.try_global::<AccountsGlobal>()?.0;
        manager.network_of(model.acct)?.exit().cloned()
    }

    /// Reads which lists are kept. Another window may have changed them, so
    /// each form and sheet asks as it opens.
    pub(super) fn read_exit_lists(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(manager) = cx.try_global::<AccountsGlobal>() else {
            self.exits.lists = Some(Vec::new());
            return;
        };
        let answer = manager.0.exit_lists();
        self.exits.pending += 1;
        cx.spawn_in(window, async move |this, cx| {
            let lists = answer.await;
            let _gone = this.in_place(cx, |this, _, cx| {
                this.exits.pending = this.exits.pending.saturating_sub(1);
                match lists {
                    // What something newer said stays.
                    Ok(Ok(lists)) if this.exits.busy.is_none() => this.exits.lists = Some(lists),
                    Ok(Ok(_)) => {}
                    Ok(Err(_)) | Err(_) => {
                        this.exits.lists.get_or_insert_default();
                        this.status = Some(StatusLine::failed(
                            "The lists of VPN exits could not be read",
                        ));
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Waits for what becomes of the lists, which `busy` says is being done
    /// to that of `source`.
    pub(super) fn await_exit_lists(
        &mut self,
        (source, busy): (ExitSource, Busy),
        answer: tokio::sync::oneshot::Receiver<Result<Vec<ListFacts>, NoExits>>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.exits.busy = Some(busy);
        self.exits.failed = None;
        self.exits.pending += 1;
        cx.spawn_in(window, async move |this, cx| {
            let lists = answer.await.unwrap_or(Err(NoExits::NotKept));
            let _gone = this.in_place(cx, |this, _, cx| {
                this.exits.pending = this.exits.pending.saturating_sub(1);
                this.exits.busy = None;
                match lists {
                    Ok(lists) => this.exits.lists = Some(lists),
                    Err(why) => this.exits.failed = Some((source, why)),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// `vpn_exits::PickMullvad` and the like: draws an exit of `from` for the
    /// form that is open in the focused account manager. Without that list,
    /// the sheet opens that gets it.
    pub(super) fn pick_exit(
        &mut self,
        from: ExitSource,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        if !self.offers_exits(panel, cx) {
            self.status =
                Some("Refused: open the form that connects an account, and choose Proxy".into());
            cx.notify();
            return;
        }
        if self.exits.facts(from).is_none() {
            self.open_exits(window, cx);
            return;
        }
        let Some(form) = self.form_exit(panel).filter(|form| !form.drawing) else {
            return;
        };
        let seeker = form.seeker;
        let Some(manager) = cx
            .try_global::<AccountsGlobal>()
            .map(|global| Arc::clone(&global.0))
        else {
            return;
        };
        let answer = manager.draw_exit(from, seeker, self.exit_rules(seeker, cx));
        if let Some(form) = self.form_exit(panel) {
            form.drawing = true;
            form.none = None;
        }
        self.exits.pending += 1;
        cx.spawn_in(window, async move |this, cx| {
            let drawn = answer.await.unwrap_or(Err(NoExits::NotKept));
            let held = Held::new(manager, seeker);
            let _gone = this.in_place(cx, |this, window, cx| {
                this.exits.pending = this.exits.pending.saturating_sub(1);
                this.exit_drawn(panel, held, drawn, window, cx);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        self.data_revision += 1;
        cx.notify();
    }

    /// Fills the form of `panel` in with what was drawn for it. A form that
    /// was closed meanwhile lets go of it, as `held` is dropped.
    fn exit_drawn(
        &mut self,
        panel: u64,
        held: Held,
        drawn: Result<Option<NetworkPolicy>, NoExits>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let form = self.form_exit(panel);
        let Some(form) = form.filter(|form| form.seeker == held.seeker) else {
            return;
        };
        form.drawing = false;
        let (url, exit) = match drawn {
            Ok(Some(NetworkPolicy::Proxy {
                url,
                exit: Some(exit),
            })) => (url, exit),
            Ok(_) => {
                form.none = Some(NONE_LEFT.into());
                // What was held for the form before is held on.
                held.leave();
                return;
            }
            Err(_) => {
                form.none = Some("The lists of VPN exits could not be read".into());
                held.leave();
                return;
            }
        };
        form.picked = Some((url.clone(), exit));
        if form.held.is_none() {
            form.held = Some(held);
        } else {
            // One hold per form: it covers whatever was drawn last.
            held.leave();
        }
        if let Some(field) = self.exit_field(panel) {
            field.update(cx, |state, cx| state.set_value(url, window, cx));
        }
    }

    /// `account::NewExit`: another exit for the account that `number` means,
    /// of the list its exit is from.
    pub(super) fn new_exit(
        &mut self,
        number: Option<usize>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Err(why) = self.draw_new_exit(number, window, cx) {
            self.status = Some(why.into());
        }
        cx.notify();
    }

    fn draw_new_exit(
        &mut self,
        number: Option<usize>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), SharedString> {
        let index = self.account_meant(number)?;
        let exit = self
            .exit_of(index, cx)
            .ok_or("Refused: this account has no VPN exit. Change its connection to pick one")?;
        if self.account_changes(index) || self.exits.drawing.contains(&index) {
            return Err("Refused: another change to this account is not finished".into());
        }
        let acct = self
            .accounts
            .get(index)
            .map(|model| model.acct)
            .ok_or("Refused: no such account")?;
        let manager = cx
            .try_global::<AccountsGlobal>()
            .map(|global| Arc::clone(&global.0))
            .ok_or("Refused: no account manager in this build")?;
        let seeker = Seeker::Account(acct);
        let answer = manager.draw_exit(exit.list, seeker, self.exit_rules(seeker, cx));
        self.exits.drawing.insert(index);
        self.exits.pending += 1;
        cx.spawn_in(window, async move |this, cx| {
            let drawn = answer.await.unwrap_or(Err(NoExits::NotKept));
            let mut held = Some(Held::new(manager, seeker));
            let _gone = this.in_place(cx, |this, _, cx| {
                this.exits.pending = this.exits.pending.saturating_sub(1);
                this.exits.drawing.remove(&index);
                let same = this.accounts.get(index).is_some_and(|m| m.acct == acct);
                let done = match drawn {
                    _ if !same => Ok(()),
                    Ok(Some(network)) => this.reroute(index, Some(network), cx).inspect(|()| {
                        if let Some(held) = held.take() {
                            held.leave();
                        }
                    }),
                    Ok(None) => Err(NONE_LEFT.into()),
                    Err(_) => Err("The lists of VPN exits could not be read".into()),
                };
                if let Err(why) = done {
                    this.status = Some(StatusLine::failed(why));
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// The accounts that have a VPN exit, by their number from 1.
    pub(super) fn accounts_with_exits(&self, cx: &App) -> Vec<usize> {
        let all = 0..self.accounts.len();
        all.filter(|index| self.exit_of(*index, cx).is_some())
            .map(|index| index + 1)
            .collect()
    }
}

/// The words of the button that draws from `source`'s list, `again` where the
/// form has an exit of it.
pub(super) fn pick_words(source: ExitSource, again: bool) -> &'static str {
    match (source, again) {
        (_, true) => "Another exit",
        (ExitSource::Mullvad, false) => "Use a Mullvad exit",
        (ExitSource::Ivpn, false) => "Use an IVPN exit",
        (ExitSource::Own, false) => "Use an exit of my own list",
    }
}
