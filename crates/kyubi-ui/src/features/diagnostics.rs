// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Labs view: for each account, the experiments, which have a switch
//! (D651), and then what depends on the server alone: every linked module
//! with its account-level resolution, the `GateReason` in words, and the status
//! word each of its services reported last
//! ([features-and-mscs.md, The gate](../../../docs/features-and-mscs.md#the-gate)).
//!
//! The view reads what [`super::FeatureState`] keeps and decides nothing:
//! the resolution is the core's `resolve` answer, and the words here name
//! its variants. It sends no command when it opens and holds no selection,
//! so `features::Open` is all it does (D25). Room-level resolutions are
//! not shown: they exist only for the rooms a panel shows.

use gpui::{
    AnyElement, Div, FontWeight, IntoElement as _, ParentElement as _, Role, SharedString,
    Stateful, Styled as _, div, prelude::*,
};
use kyubi_core::gate::{GateReason, Resolution, ServerTier};

use super::FeatureLine;
use crate::theme::{OUTLINE, RADIUS_CONTROL, Tokens, scaled, spaced};

/// What a resolution says, as a code for snapshots: `unresolved` before
/// the account's server facts arrived, the failed check (`flag`,
/// `network_policy`, `server`, `capability`, `room`) when the module is
/// inactive, and the server tier (`spec`, `stable_flag`, `unstable`) when
/// it is active.
pub fn reason_code(resolution: Option<Resolution>) -> &'static str {
    match resolution.map(|r| r.reason) {
        None => "unresolved",
        Some(GateReason::Flag) => "flag",
        Some(GateReason::NetworkPolicy) => "network_policy",
        Some(GateReason::Server) => "server",
        Some(GateReason::Capability) => "capability",
        Some(GateReason::Room) => "room",
        Some(GateReason::Active(ServerTier::Spec)) => "spec",
        Some(GateReason::Active(ServerTier::StableFlag)) => "stable_flag",
        Some(GateReason::Active(ServerTier::Unstable)) => "unstable",
        Some(GateReason::Active(ServerTier::Unsupported)) => "unsupported",
    }
}

/// What a resolution says, in words, for module `id`: whether the module is
/// on, and why.
pub fn reason_text(id: &str, resolution: Option<Resolution>) -> (&'static str, String) {
    let Some(reason) = resolution.map(|r| r.reason) else {
        return (
            "Waiting",
            "The server has not said yet what it supports".to_owned(),
        );
    };
    let (on, why) = match reason {
        GateReason::Flag => {
            return ("Off", format!("Turned off in the settings (labs.{id})"));
        }
        GateReason::NetworkPolicy => ("Off", "It cannot go over this account's connection"),
        GateReason::Server => ("Off", "The server does not support it"),
        GateReason::Capability => ("Off", "The server does not allow it to this account"),
        GateReason::Room => ("Off", "This room does not have it"),
        GateReason::Active(ServerTier::Spec) => ("On", "Part of the Matrix version the server has"),
        GateReason::Active(ServerTier::StableFlag) => ("On", "The server says it supports it"),
        GateReason::Active(ServerTier::Unstable) => ("On", "Uses provisional Matrix names"),
        GateReason::Active(ServerTier::Unsupported) => ("On", ""),
    };
    (on, why.to_owned())
}

/// One account as the view draws it.
pub struct AccountLines<'a> {
    /// The account's position, from 1.
    pub account: usize,
    /// Its name for accessible labels.
    pub label: &'a str,
    /// Its name to draw (D96).
    pub drawn: &'a str,
    /// Whether `drawn` is its user ID, drawn in the monospace face (D123).
    pub drawn_is_id: bool,
    /// Its modules' lines.
    pub lines: Vec<FeatureLine>,
}

/// The widest the view's text runs, in design pixels.
const WIDTH: f32 = 720.;

/// How wide the modules' names stand, so that what follows them lines up.
const NAMES: f32 = 150.;

/// How wide the word for a module's state stands.
const STATES: f32 = 62.;

/// What stands in the place of an account's experiments where this Kyubi
/// has none.
const NO_EXPERIMENTS: &str = "This version of Kyubi has no experiments.";

/// Draws the view: a heading, then for each account a list of its
/// experiments and a list of its other modules, each module with whether it
/// is on, why, and its services' statuses.
pub fn render(accounts: &[AccountLines<'_>], panel: u64, t: &Tokens) -> AnyElement {
    let p = panel;
    let groups = accounts.iter().map(|a| {
        let n = a.account;
        let (experiments, others): (Vec<_>, Vec<_>) = a.lines.iter().partition(|l| l.switch);
        let list = |name: &'static str, said: String, lines: Vec<&FeatureLine>| {
            let count = lines.len();
            let items = lines.into_iter().enumerate().map(move |(i, line)| {
                render_line(line, (p, n, i), count, t)
                    .when(i > 0, |d| d.border_t(OUTLINE).border_color(t.divider))
            });
            div()
                .id(SharedString::from(format!("features-{name}-{p}-{n}")))
                .role(Role::List)
                .aria_label(said)
                .accessibility_id(format!("kyubi.panel.features.{p}.account.{n}.{name}"))
                .flex()
                .flex_col()
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.divider)
                .bg(t.surface_raised)
                .children(items)
        };
        div()
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .child(
                div()
                    .id(SharedString::from(format!("features-account-{p}-{n}")))
                    .role(Role::Heading)
                    .aria_label(a.label.to_owned())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::workspace::id_draw::name_or_id(
                        a.drawn,
                        a.drawn_is_id,
                    )),
            )
            .child(if experiments.is_empty() {
                div()
                    .text_color(t.text_muted)
                    .child(NO_EXPERIMENTS)
                    .into_any_element()
            } else {
                let said = format!("Experiments of {}", a.label);
                list("experiments", said, experiments).into_any_element()
            })
            .when(!others.is_empty(), |d| {
                d.child(
                    div()
                        .pt(scaled(6.))
                        .text_color(t.text_muted)
                        .child("Finished features. Whether they work depends on the server."),
                )
                .child(list(
                    "finished",
                    format!("Features of {}", a.label),
                    others,
                ))
            })
    });
    div()
        .flex()
        .flex_col()
        .max_w(scaled(WIDTH))
        .gap(scaled(16.))
        .p(scaled(14.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(scaled(3.))
                .child(
                    div()
                        .id(SharedString::from(format!("features-heading-{p}")))
                        .role(Role::Heading)
                        .aria_label("Labs")
                        .text_size(scaled(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Labs"),
                )
                .child(
                    div()
                        .text_color(t.text_muted)
                        .child("Support for proposals that may still change. An experiment is off until you turn it on in the settings."),
                ),
        )
        .children(groups)
        .into_any_element()
}

/// The row of `line`, the `i`th of its list of `count`, of account `n` in
/// panel `p`.
fn render_line(
    line: &FeatureLine,
    (p, n, i): (u64, usize, usize),
    count: usize,
    t: &Tokens,
) -> Stateful<Div> {
    let (state, why) = reason_text(line.module, line.resolution);
    let services: Vec<String> = line
        .services
        .iter()
        .map(|(service, status)| format!("{service}: {status}"))
        .collect();
    let said: Vec<&str> = [line.title, state, &why]
        .into_iter()
        .chain(services.iter().map(String::as_str))
        .filter(|part| !part.is_empty())
        .collect();
    let on = line.resolution.is_some_and(|r| r.active);
    div()
        .id(SharedString::from(format!(
            "feature-{p}-{n}-{}",
            line.module
        )))
        .role(Role::ListItem)
        .aria_label(said.join(", "))
        .aria_position_in_set(i + 1)
        .aria_size_of_set(count)
        .accessibility_id(format!(
            "kyubi.panel.features.{p}.account.{n}.module.{}",
            line.module
        ))
        .px(scaled(12.))
        .py(spaced(8.))
        .flex()
        .flex_row()
        .items_start()
        .child(div().flex_none().w(scaled(NAMES)).child(line.title))
        .child(
            div()
                .flex_none()
                .w(scaled(STATES))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if on { t.text } else { t.text_muted })
                .child(state),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(t.text_muted)
                .child(why)
                .children(
                    services
                        .into_iter()
                        .map(|service| div().text_size(scaled(12.)).child(service)),
                ),
        )
}
