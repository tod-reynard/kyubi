// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Tor circuits an account's connections use, drawn on its page in the
//! account manager ([D1350](../../../../docs/architecture.md#decision-records)).
//!
//! Kyubi's own Tor is asked, in its own memory, and nobody else. It is asked
//! again every few seconds while the page is on screen in the window in
//! front; the core says when, what the page says, and which stops a circuit
//! has (`kyubi_core::tor_circuit`, component 227). The country and the network
//! of a relay come from the tables that ship with kyubi.
//!
//! A relay's address and network are drawn once the user presses them, and
//! hidden again when the window loses the focus or the page is left. What is
//! drawn without a press is `privacy.tor_circuit`. None of it is logged, and
//! neither the snapshot nor the accessibility tree has an address.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, Context, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    Window, div,
};
use kyubi_core::account_state::AccountState;
use kyubi_core::tor_circuit::{self, Answer, Said, StopKind};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::tor_service::Hop;
use kyubi_matrix::networks;
use kyubi_settings::groups::{self, TorCircuit as Shown};
use kyubi_settings::store::{Context as Scope, Place};
use tokio::sync::oneshot;

use super::account_page::{actions, over_tor};
use super::privacy_view::AddressChip;
use super::{PanelKind, Workspace};
use crate::settings::SettingsGlobal;
use crate::theme::{MARK, scaled};
use crate::views::ViewKind;

/// How often the page looks whether it is time to ask again, or an answer
/// has become too old to show.
const LOOK: Duration = Duration::from_secs(1);

/// What the page says where the account goes through the user's own Tor.
const UNSEEN: &str = "Kyubi cannot show the circuit: the Tor you run tells it only through its \
     control port, which Kyubi does not use.";

/// What it says while the account has no connection to draw.
const NOT_CONNECTED: &str = "There is no Tor circuit, because the account is not connected.";

/// What it says instead while Tor is not ready.
const WAITS: &str = "The Tor circuit is shown here once Tor is ready.";

/// What it says until the first answer.
const ASKING: &str = "Asking Kyubi's Tor which circuit is in use…";

/// What it says instead while another window is in front.
const BEHIND: &str = "The Tor circuit is shown while this window is in front.";

/// What it says where no connection of the account is open.
const NONE_IN_USE: &str = "No Tor circuit is in use right now.";

/// What it says of a circuit whose hops make no sense.
const NO_PICTURE: &str = "This circuit cannot be drawn.";

/// One hop of a circuit in use, with what the tables say of it.
#[derive(Clone, PartialEq, Eq)]
struct Drawn {
    hop: tor_circuit::Hop,
    addresses: Vec<String>,
    /// The country, and who owns the network; of the first address.
    country: Option<String>,
    network: Option<String>,
}

/// The last answer about an account.
struct Kept {
    run: u64,
    /// When its question left.
    left: Instant,
    circuits: Vec<Vec<Drawn>>,
}

/// The last question about an account.
struct Question {
    run: u64,
    left: Instant,
    /// Whether it has no answer yet.
    out: bool,
    /// Waits for the answer. Dropped with the question, so that nobody
    /// waits for one that no longer counts.
    _answer: Task<()>,
}

/// The circuits this window knows, by the window's index of the account.
#[derive(Default)]
pub(super) struct Circuits {
    kept: HashMap<usize, Kept>,
    asked: HashMap<usize, Question>,
    /// Whether the user has the addresses of an account shown or hidden,
    /// where that is not what the setting says.
    pressed: HashMap<usize, bool>,
    /// What the last frame said of each account.
    said: HashMap<usize, Said>,
    /// Looks at the time while a page is on screen.
    look: Option<Task<()>>,
}

impl Circuits {
    /// Account `index` left the window.
    pub(super) fn forget_account(&mut self, index: usize) {
        self.kept.remove(&index);
        self.asked.remove(&index);
        self.pressed.remove(&index);
        self.said.remove(&index);
    }
}

/// What a page shows of the circuits, for its snapshot: no address, no
/// country and no network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CircuitSnap {
    /// `unseen`, `not_connected`, `asking`, `none_in_use` or `circuits`.
    pub says: &'static str,
    /// What the stops of each circuit are, from this computer on. One that
    /// cannot be drawn has none.
    pub circuits: Vec<Vec<&'static str>>,
    /// Whether the addresses are drawn.
    pub addresses: bool,
}

/// The name of a stop for the snapshot, and its words for the page.
const fn stop_words(kind: StopKind) -> (&'static str, &'static str) {
    match kind {
        StopKind::Computer => ("computer", "This computer"),
        StopKind::Entry => ("entry", "Entry relay"),
        StopKind::Bridge => ("bridge", "Your bridge"),
        StopKind::Middle => ("middle", "Middle relay"),
        StopKind::Meeting => ("meeting", "Meeting point"),
        StopKind::Exit => ("exit", "Exit relay"),
        StopKind::OnionRelays => ("onion_relays", "Relays the homeserver chose"),
        StopKind::Homeserver { onion: true } => {
            ("onion_homeserver", "Homeserver, an onion service")
        }
        StopKind::Homeserver { onion: false } => {
            ("homeserver", "Homeserver, or another server it names")
        }
    }
}

/// What a stop says beside its name, where it is no relay with a country.
const fn stop_note(kind: StopKind) -> Option<&'static str> {
    match kind {
        StopKind::Bridge => Some("its address is not shown"),
        StopKind::OnionRelays => Some("nobody here can see them"),
        _ => None,
    }
}

/// The milliseconds from `then` to `now`.
fn ms_since(then: Instant, now: Instant) -> u64 {
    u64::try_from(now.saturating_duration_since(then).as_millis()).unwrap_or(u64::MAX)
}

/// The circuits as they are drawn. Looks relays up in the tables, which
/// blocks, unless `before` has them all.
fn drawn(circuits: Vec<Vec<Hop>>, before: &[Drawn]) -> Vec<Vec<Drawn>> {
    let mut all: Vec<Vec<Drawn>> = circuits
        .into_iter()
        .map(|hops| {
            hops.into_iter()
                .map(|hop| {
                    let (hop, addresses) = match hop {
                        Hop::Relay { addresses } => (tor_circuit::Hop::Relay, addresses),
                        Hop::Bridge => (tor_circuit::Hop::Bridge, Vec::new()),
                        Hop::Onion => (tor_circuit::Hop::Onion, Vec::new()),
                    };
                    Drawn {
                        hop,
                        addresses: addresses.iter().map(ToString::to_string).collect(),
                        country: None,
                        network: None,
                    }
                })
                .collect()
        })
        .collect();
    let mut new: Vec<&mut Drawn> = Vec::new();
    for hop in all.iter_mut().flatten().filter(|h| !h.addresses.is_empty()) {
        match before.iter().find(|old| old.addresses == hop.addresses) {
            Some(old) => hop.clone_from(old),
            None => new.push(hop),
        }
    }
    if !new.is_empty() {
        let seen: Vec<String> = new
            .iter()
            .filter_map(|h| h.addresses.first().cloned())
            .collect();
        let seen: Vec<&str> = seen.iter().map(String::as_str).collect();
        for (hop, origin) in new.into_iter().zip(networks::origins(&seen)) {
            hop.country = origin.as_ref().and_then(networks::Origin::country);
            hop.network = origin.and_then(|origin| origin.name);
        }
    }
    all
}

impl Workspace {
    /// The accounts whose page is on screen in this window.
    fn pages_on_screen(&self) -> Vec<usize> {
        // Another profile may have the window.
        if !self.shown {
            return Vec::new();
        }
        let mut shown: Vec<usize> = self
            .layout
            .panels()
            .into_iter()
            .filter(|p| self.panel_kind(*p) == PanelKind::View(ViewKind::AccountManager))
            .filter(|p| self.on_screen(*p))
            .map(|p| p.raw())
            .filter(|p| !self.manager_asks(*p) && !self.listing_devices(*p))
            .filter_map(|p| self.manager_selection(p))
            .collect();
        shown.sort_unstable();
        shown.dedup();
        shown
    }

    /// What the page of account `index` says of its circuits.
    fn circuits_said(&self, index: usize, cx: &App) -> Said {
        let Some(model) = self.accounts.get(index).filter(|a| !a.removed) else {
            return Said::Nothing;
        };
        let now = cx.background_executor().now();
        let kept = self.account_page.circuits.kept.get(&index);
        let answer = kept.map(|kept| Answer {
            run: kept.run,
            circuits: kept.circuits.len(),
            age_ms: ms_since(kept.left, now),
        });
        tor_circuit::said(
            model.policy,
            model.state,
            self.reroutes.unsettled(index),
            self.reroutes.run_of(index),
            answer,
        )
    }

    /// Asks about the circuits of the pages on screen where it is time, and
    /// forgets those of the others. Runs with every frame, so it asks for
    /// none itself.
    pub(super) fn reconcile_circuits(&mut self, cx: &mut Context<'_, Self>) {
        let pages = self.pages_on_screen();
        let circuits = &mut self.account_page.circuits;
        circuits.kept.retain(|index, _| pages.contains(index));
        circuits.asked.retain(|index, _| pages.contains(index));
        circuits.pressed.retain(|index, _| pages.contains(index));
        circuits.said.clear();
        let now = cx.background_executor().now();
        let mut looks = false;
        for index in pages {
            let says = self.circuits_said(index, cx);
            self.account_page.circuits.said.insert(index, says);
            looks |= matches!(says, Said::Asking | Said::NoneInUse | Said::Circuits);
            let run = self.reroutes.run_of(index);
            let asked = self.account_page.circuits.asked.get(&index);
            let asked = asked.filter(|asked| asked.run == run);
            let since = asked.map(|asked| ms_since(asked.left, now));
            let out = asked.is_some_and(|asked| asked.out);
            if tor_circuit::asks_now(says, self.rests.is_active(), since, out) {
                self.ask_circuits(index, run, now, cx);
            }
        }
        let look = &mut self.account_page.circuits.look;
        if !looks {
            *look = None;
        } else if look.is_none() && !cfg!(test) {
            // GPUI's test clock runs every timer that comes due while it
            // advances, so a view test draws a frame instead.
            *look = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(LOOK).await;
                    if this.update(cx, Self::look_at_circuits).is_err() {
                        break;
                    }
                }
            }));
        }
    }

    /// Asks again where it is time, and draws anew what now says something
    /// else, such as an answer that has become too old.
    pub(super) fn look_at_circuits(&mut self, cx: &mut Context<'_, Self>) {
        let before = self.account_page.circuits.said.clone();
        self.reconcile_circuits(cx);
        if self.account_page.circuits.said != before {
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Asks kyubi's Tor which circuits account `index` uses.
    fn ask_circuits(&mut self, index: usize, run: u64, left: Instant, cx: &Context<'_, Self>) {
        let Some(model) = self.accounts.get(index) else {
            return;
        };
        let (done, answer) = oneshot::channel();
        // An actor that is gone drops the question, which is an answer too:
        // nothing of the account is connected.
        let _gone = model.handle.command(Command::TorCircuits { done });
        let circuits = &mut self.account_page.circuits;
        let before: Vec<Drawn> = circuits.kept.get(&index).map_or_else(Vec::new, |kept| {
            kept.circuits.iter().flatten().cloned().collect()
        });
        let waits = cx.spawn(async move |this, cx| {
            let hops = answer.await.unwrap_or_default();
            let found = cx
                .background_executor()
                .spawn(async move { drawn(hops, &before) });
            let circuits = found.await;
            let _closed = this.update(cx, |ws, cx| {
                ws.circuits_answered(index, circuits, cx);
            });
        });
        let question = Question {
            run,
            left,
            out: true,
            _answer: waits,
        };
        circuits.asked.insert(index, question);
    }

    /// Takes the answer to the last question about account `index`.
    fn circuits_answered(
        &mut self,
        index: usize,
        circuits: Vec<Vec<Drawn>>,
        cx: &mut Context<'_, Self>,
    ) {
        let says = self.circuits_said(index, cx);
        let all = &mut self.account_page.circuits;
        let Some(asked) = all.asked.get_mut(&index) else {
            return;
        };
        asked.out = false;
        let kept = Kept {
            run: asked.run,
            left: asked.left,
            circuits,
        };
        let old = all.kept.insert(index, kept);
        let same = old.is_some_and(|old| {
            all.kept
                .get(&index)
                .is_some_and(|k| k.circuits == old.circuits)
        });
        if !same || self.circuits_said(index, cx) != says {
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// The window came to the front or left it. Addresses that the user had
    /// shown are hidden then, and what they had hidden stays so.
    pub(super) fn circuits_window(&mut self, cx: &mut Context<'_, Self>) {
        if !self.rests.is_active() {
            self.account_page
                .circuits
                .pressed
                .retain(|_, shown| !*shown);
        }
        if !self.account_page.circuits.said.is_empty() {
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// What `privacy.tor_circuit` says for account `index`. One that cannot
    /// be read hides the most.
    fn circuit_setting(&self, index: usize, cx: &App) -> Shown {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return Shown::default();
        };
        let Some(model) = self.accounts.get(index) else {
            return Shown::Hidden;
        };
        let acct = model.acct.to_string();
        let scope = Scope::Account {
            account: &acct,
            place: Place::Account,
        };
        let stack = settings.0.stack(&scope);
        let group = stack.and_then(|stack| stack.group::<groups::Privacy>());
        group.map_or(Shown::Hidden, |privacy| privacy.tor_circuit)
    }

    /// Whether the addresses of account `index`'s relays are drawn.
    fn shows_relays(&self, index: usize, cx: &App) -> bool {
        let pressed = self.account_page.circuits.pressed.get(&index);
        let set = || self.circuit_setting(index, cx) == Shown::Addresses;
        pressed.copied().unwrap_or_else(set)
    }

    /// The account whose relays `account_manager` panel `p` has addresses of.
    pub(super) fn relays_on_page(&self, p: u64, cx: &App) -> Option<usize> {
        let index = self.manager_selection(p)?;
        let known = self.account_page.circuits.kept.get(&index)?;
        let mut hops = known.circuits.iter().flatten();
        (self.circuits_said(index, cx) == Said::Circuits
            && self.account_page.circuits.said.contains_key(&index)
            && hops.any(|hop| !hop.addresses.is_empty()))
        .then_some(index)
    }

    /// `account::ToggleCircuitAddresses`.
    pub(super) fn toggle_circuit_addresses(&mut self, cx: &mut Context<'_, Self>) {
        let page = self.focused_manager();
        let Some(index) = page.and_then(|p| self.relays_on_page(p, cx)) else {
            self.status = Some("Refused: no relay of a Tor circuit is shown here".into());
            cx.notify();
            return;
        };
        let shown = self.shows_relays(index, cx);
        self.account_page.circuits.pressed.insert(index, !shown);
        self.data_revision += 1;
        cx.notify();
    }

    /// `account::TorCircuit`: the page of an account that goes through Tor,
    /// which has its circuit.
    pub(super) fn open_circuit(
        &mut self,
        number: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let account = self.account_meant(number);
        let direct = |index: usize| {
            let model = self.accounts.get(index);
            !model.is_some_and(|model| over_tor(model.policy))
        };
        if account.is_ok_and(direct) {
            self.status = Some("Refused: this account does not go through Tor".into());
            cx.notify();
            return;
        }
        let _page = self.open_page(number, window, cx);
    }

    /// The circuits of account `index` for the snapshot; none for one that
    /// does not go through Tor.
    pub(super) fn circuit_snap(&self, index: usize, cx: &App) -> Option<CircuitSnap> {
        let says = self.circuits_said(index, cx);
        let name = match says {
            Said::Nothing => return None,
            Said::Unseen => "unseen",
            Said::NotConnected => "not_connected",
            Said::Asking => "asking",
            Said::NoneInUse => "none_in_use",
            Said::Circuits => "circuits",
        };
        let kept = self.account_page.circuits.kept.get(&index);
        let circuits = kept.filter(|_| says == Said::Circuits).map(|kept| {
            let each = kept.circuits.iter();
            each.map(|hops| {
                let stops = tor_circuit::stops(&kinds(hops)).unwrap_or_default();
                stops.iter().map(|stop| stop_words(stop.kind).0).collect()
            })
            .collect()
        });
        Some(CircuitSnap {
            says: name,
            circuits: circuits.unwrap_or_default(),
            addresses: self.shows_relays(index, cx),
        })
    }

    /// The circuits of account `index` on the page of account manager `p`,
    /// or what is to be said instead; nothing where it does not go through
    /// Tor.
    pub(super) fn render_circuits(
        &self,
        p: u64,
        base: &str,
        index: usize,
        cx: &App,
    ) -> Option<AnyElement> {
        let words = match self.circuits_said(index, cx) {
            Said::Nothing => return None,
            Said::Unseen => UNSEEN,
            Said::NotConnected => {
                let model = self.accounts.get(index);
                if model.is_some_and(|model| model.state == AccountState::WaitingForTor) {
                    WAITS
                } else {
                    NOT_CONNECTED
                }
            }
            Said::Asking if self.rests.is_active() => ASKING,
            Said::Asking => BEHIND,
            Said::NoneInUse => NONE_IN_USE,
            Said::Circuits => {
                let kept = self.account_page.circuits.kept.get(&index)?;
                let of = kept.circuits.len();
                let each = kept.circuits.iter().enumerate();
                let drawn = each.map(|(place, hops)| {
                    self.render_circuit(p, base, index, (place + 1, of), hops, cx)
                });
                return Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(scaled(10.))
                        .children(drawn)
                        .into_any_element(),
                );
            }
        };
        Some(self.circuit_note(base, "circuits", words))
    }

    fn circuit_note(&self, base: &str, name: &str, words: &'static str) -> AnyElement {
        self.form_note(
            format!("{base}-connection-{name}"),
            format!("{base}.connection.{name}"),
            Role::Paragraph,
            words,
        )
    }

    /// One circuit: a heading, and its stops under each other on a line.
    fn render_circuit(
        &self,
        p: u64,
        base: &str,
        index: usize,
        (place, of): (usize, usize),
        hops: &[Drawn],
        cx: &App,
    ) -> AnyElement {
        let id = format!("{base}.connection.circuit.{place}");
        let title = match (place, of) {
            (_, 1) => "Tor circuit in use".to_owned(),
            (1, _) => format!("Tor circuit in use, 1 of {of}, the newest"),
            _ => format!("Tor circuit in use, {place} of {of}"),
        };
        let stops = tor_circuit::stops(&kinds(hops));
        let picture = stops.map_or_else(
            || self.circuit_note(base, &format!("circuit.{place}.none"), NO_PICTURE),
            |stops| {
                let last = stops.len();
                let rows = stops.iter().enumerate().map(|(at, stop)| {
                    let hop = stop.hop.and_then(|hop| hops.get(hop));
                    let ends = (at == 0, at + 1 == last);
                    self.render_stop(
                        p,
                        (format!("{id}.stop.{}", at + 1), ends),
                        index,
                        stop.kind,
                        hop,
                        cx,
                    )
                });
                div()
                    .id(SharedString::from(format!("{id}.stops")))
                    .role(Role::List)
                    .aria_label(title.clone())
                    .accessibility_id(format!("{id}.stops"))
                    .flex()
                    .flex_col()
                    .children(rows)
                    .into_any_element()
            },
        );
        div()
            .flex()
            .flex_col()
            .gap(scaled(2.))
            .child(
                div()
                    .text_size(scaled(12.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(title),
            )
            .child(picture)
            .into_any_element()
    }

    /// One stop: its dot on the line, what it is, and for a relay where it
    /// stands and its address. `ends` is whether it is the first and the
    /// last.
    fn render_stop(
        &self,
        p: u64,
        (id, ends): (String, (bool, bool)),
        index: usize,
        kind: StopKind,
        hop: Option<&Drawn>,
        cx: &App,
    ) -> AnyElement {
        let t = &self.tokens;
        let relay = hop.filter(|hop| !hop.addresses.is_empty());
        let shown = self.shows_relays(index, cx);
        let name = stop_words(kind).1;
        let beside = match relay {
            Some(hop) => (shown || self.circuit_setting(index, cx) != Shown::Hidden).then(|| {
                let country = hop.country.clone();
                country.unwrap_or_else(|| "country not known".to_owned())
            }),
            None => stop_note(kind).map(str::to_owned),
        };
        let label = match &beside {
            Some(beside) => format!("{name}, {beside}"),
            None => name.to_owned(),
        };
        let chip = relay.map(|hop| {
            let mut text = hop.addresses.join(", ");
            if let Some(network) = &hop.network {
                text.push_str(" · ");
                text.push_str(network);
            }
            let toggle: Box<dyn Action> = Box::new(actions::ToggleCircuitAddresses);
            self.address_chip(
                p,
                AddressChip {
                    id: format!("{id}.address"),
                    shown: shown.then_some(text),
                    show: (
                        "Show the IP addresses",
                        "Show the IP addresses and networks of the relays",
                    ),
                    hide: (
                        "Hide the IP addresses",
                        "Hide the IP addresses and networks of the relays",
                    ),
                },
                vec![toggle.boxed_clone()],
                toggle,
            )
        });
        let line = |gone: bool| {
            div()
                .flex_1()
                .w(gpui::px(1.))
                .when(!gone, |d| d.bg(t.text_muted))
        };
        let end = ends.0 || ends.1;
        let rail = div()
            .flex_none()
            .w(scaled(12.))
            .flex()
            .flex_col()
            .items_center()
            .child(line(ends.0))
            .child(
                div()
                    .flex_none()
                    .size(scaled(8.))
                    .rounded_full()
                    .border(MARK)
                    .border_color(t.text_muted)
                    .when(end, |d| d.bg(t.text_muted)),
            )
            .child(line(ends.1));
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::ListItem)
            .aria_label(label)
            .accessibility_id(id)
            .flex()
            .flex_row()
            .items_stretch()
            .gap(scaled(8.))
            .min_h(scaled(26.))
            .text_size(scaled(12.))
            .child(rail)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_x(scaled(8.))
                    .child(div().min_w(scaled(76.)).child(name))
                    .children(beside.map(|beside| {
                        div()
                            .when(relay.is_some(), |d| d.min_w(scaled(84.)))
                            .text_color(t.text_muted)
                            .child(beside)
                    }))
                    .children(chip),
            )
            .into_any_element()
    }
}

/// What the hops are, as the core takes them.
fn kinds(hops: &[Drawn]) -> Vec<tor_circuit::Hop> {
    hops.iter().map(|hop| hop.hop).collect()
}
