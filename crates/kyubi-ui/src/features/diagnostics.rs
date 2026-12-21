// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Features view: for each account, every linked module with its
//! account-level resolution, the `GateReason` in words, and the status
//! word each of its services reported last
//! ([features-and-mscs.md, The gate](../../../docs/features-and-mscs.md#the-gate)).
//!
//! The view reads what [`super::FeatureState`] keeps and decides nothing:
//! the resolution is the core's `resolve` answer, and the words here name
//! its variants. It sends no command when it opens and holds no selection,
//! so `features::Open` is all it does (D25). Room-level resolutions are
//! not shown: they exist only for the rooms a panel shows.

use gpui::{
    AnyElement, IntoElement as _, ParentElement as _, Role, SharedString, Styled as _, div,
    prelude::*,
};
use kyubi_core::gate::{GateReason, Resolution, ServerTier};

use super::FeatureLine;
use crate::theme::Tokens;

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

/// What a resolution says, in words, for module `id`.
pub fn reason_text(id: &str, resolution: Option<Resolution>) -> String {
    match resolution.map(|r| r.reason) {
        None => "not resolved yet: the server's facts have not arrived".to_owned(),
        Some(GateReason::Flag) => format!("inactive: features.{id} is off"),
        Some(GateReason::NetworkPolicy) => {
            "inactive: the account's network policy does not allow the module's transport"
                .to_owned()
        }
        Some(GateReason::Server) => {
            "inactive: the server supports none of the module's identifiers".to_owned()
        }
        Some(GateReason::Capability) => {
            "inactive: the server turns the module's capability off".to_owned()
        }
        Some(GateReason::Room) => "inactive: the module's room check does not hold".to_owned(),
        Some(GateReason::Active(ServerTier::Spec)) => {
            "active: in a spec version the server supports".to_owned()
        }
        Some(GateReason::Active(ServerTier::StableFlag)) => {
            "active: the server advertises the stable flag".to_owned()
        }
        Some(GateReason::Active(ServerTier::Unstable)) => {
            "active: unstable identifiers, advertised by the server or client-only".to_owned()
        }
        Some(GateReason::Active(ServerTier::Unsupported)) => "active".to_owned(),
    }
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

/// Draws the view: a heading, then for each account a list of its
/// modules, each with the reason in words and its services' statuses.
pub fn render(accounts: &[AccountLines<'_>], panel: u64, t: &Tokens) -> AnyElement {
    let p = panel;
    let groups = accounts.iter().map(|a| {
        let n = a.account;
        let count = a.lines.len();
        let items = a.lines.iter().enumerate().map(|(i, line)| {
            let reason = reason_text(line.module, line.resolution);
            let services: Vec<String> = line
                .services
                .iter()
                .map(|(service, status)| format!("{service}: {status}"))
                .collect();
            let label = if services.is_empty() {
                format!("{}, {reason}", line.title)
            } else {
                format!("{}, {reason}; {}", line.title, services.join(", "))
            };
            div()
                .id(SharedString::from(format!("feature-{p}-{n}-{i}")))
                .role(Role::ListItem)
                .aria_label(label)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .accessibility_id(format!(
                    "kyubi.panel.features.{p}.account.{n}.module.{}",
                    line.module
                ))
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(line.title)
                        .child(div().text_color(t.text_muted).child(reason)),
                )
                .children(services.into_iter().map(|s| {
                    div()
                        .pl_4()
                        .text_xs()
                        .text_color(t.text_muted)
                        .child(format!("service {s}"))
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .id(SharedString::from(format!("features-account-{p}-{n}")))
                    .role(Role::Heading)
                    .aria_label(a.label.to_owned())
                    .text_color(t.text)
                    .child(crate::workspace::id_draw::name_or_id(
                        a.drawn,
                        a.drawn_is_id,
                    )),
            )
            .child(
                div()
                    .id(SharedString::from(format!("features-list-{p}-{n}")))
                    .role(Role::List)
                    .aria_label(format!("Feature modules of {}", a.label))
                    .accessibility_id(format!("kyubi.panel.features.{p}.account.{n}"))
                    .flex()
                    .flex_col()
                    .children(items),
            )
    });
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .id(SharedString::from(format!("features-heading-{p}")))
                .role(Role::Heading)
                .aria_label("Feature modules")
                .text_lg()
                .child("Feature modules"),
        )
        .children(groups)
        .into_any_element()
}
