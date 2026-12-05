// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The startup check of each module's declaration
//! ([features-and-mscs.md, Flag tier](../../../docs/features-and-mscs.md#flag-tier),
//! [Egress needs](../../../docs/features-and-mscs.md#egress-needs)).
//!
//! [`declaration_of`] converts a module's [`Gate`](crate::gate::Gate) and
//! its `features.<id>` flag's metadata into the core's
//! `ModuleDeclaration`, copying every field and deciding nothing: how a
//! missing flag, an unreadable default and a merge kind are read is the
//! core's `flag_as_read` (RG-12). Then
//! [`Modules::check_declarations`] asks
//! `kyubi_core::registry::check_declaration` for each module (RG-9, RG-10).
//! kyubi refuses to start on any fault.

use std::fmt;

use kyubi_core::registry::{
    DeclarationFaults, DeclaredClass, DeclaredEgress, DeclaredSwitch, FlagDefault, FlagRead,
    Maturity, ModuleDeclaration, RegisteredMerge, check_declaration, flag_as_read, sound,
};
use kyubi_settings::MergeKind;
use serde_json::Value;

use crate::gate::{self, DestinationClass, TransportNeeds};
use crate::registry::Modules;
use crate::{FeatureModule, ModuleId};

/// `module`'s declaration in the core's terms. The switch of an egress
/// entry is `ModuleFlag` when it names the module's own `features.<id>`
/// key. What the module registers of its flag is passed as it is found:
/// the core's `flag_as_read` reads a module with no flag, a default that
/// is no boolean and each merge kind (RG-12).
pub fn declaration_of(module: &dyn FeatureModule) -> ModuleDeclaration {
    let flag_key = module.id().flag_key();
    let gate = module.gate();
    let flag = module
        .settings()
        .iter()
        .flat_map(|group| group.metas.iter())
        .find(|meta| meta.key == flag_key);
    let flag = flag_as_read(flag.map_or(FlagRead::Missing, |meta| FlagRead::Registered {
        default: match (meta.default_value)() {
            Ok(Value::Bool(true)) => FlagDefault::On,
            Ok(Value::Bool(false)) => FlagDefault::Off,
            _ => FlagDefault::Unread,
        },
        merge: match meta.merge {
            MergeKind::Replace => RegisteredMerge::Replace,
            MergeKind::DeepMerge => RegisteredMerge::DeepMerge,
            MergeKind::Union => RegisteredMerge::Union,
            MergeKind::TightenOnly => RegisteredMerge::TightenOnly,
        },
    }));
    ModuleDeclaration {
        maturity: match gate.maturity {
            gate::Maturity::Spec => Maturity::Spec,
            gate::Maturity::Accepted => Maturity::Accepted,
            gate::Maturity::Experimental => Maturity::Experimental,
        },
        transport: match gate.transport {
            TransportNeeds::HttpOnly => kyubi_core::gate::TransportNeeds::HttpOnly,
            TransportNeeds::MediaOutsideHttp => kyubi_core::gate::TransportNeeds::MediaOutsideHttp,
            TransportNeeds::Webview => kyubi_core::gate::TransportNeeds::Webview,
        },
        egress: gate
            .egress
            .iter()
            .map(|need| DeclaredEgress {
                class: match need.destination {
                    DestinationClass::Homeserver => DeclaredClass::Homeserver,
                    DestinationClass::OtherHomeserver => DeclaredClass::OtherHomeserver,
                    DestinationClass::ThirdParty => DeclaredClass::ThirdParty,
                    DestinationClass::OperatingSystem => DeclaredClass::OperatingSystem,
                },
                transport: need.transport,
                switch: match need.switch {
                    None => DeclaredSwitch::None,
                    Some(key) if key == flag_key => DeclaredSwitch::ModuleFlag,
                    Some(_) => DeclaredSwitch::OtherSetting,
                },
            })
            .collect(),
        flag_default_on: flag.default_on,
        flag_merge: flag.merge,
    }
}

/// The rules a declaration breaks, as written-out sentences, in the order
/// of `DeclarationFaults`' fields.
pub fn broken_rules(faults: DeclarationFaults) -> Vec<&'static str> {
    [
        (
            faults.switch_missing,
            "a third-party egress entry has no switch",
        ),
        (
            faults.switch_misplaced,
            "an egress entry that is not third-party has a switch",
        ),
        (
            faults.udp_over_http_only,
            "a UDP egress entry with HTTP-only transport",
        ),
        (
            faults.webview_undeclared,
            "a webview without its flagged third-party TCP and UDP entries",
        ),
        (
            faults.sensitive_flag_on,
            "a flag that is on by default on a module that reaches a third party or needs more than HTTP",
        ),
        (
            faults.sensitive_flag_loose,
            "a flag that is not tighten-only on a module that reaches a third party or needs more than HTTP",
        ),
        (
            faults.experimental_flag_on,
            "an experimental module's flag is on by default",
        ),
    ]
    .into_iter()
    .filter_map(|(broken, rule)| broken.then_some(rule))
    .collect()
}

/// A module whose declaration breaks a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Faulty {
    /// The module.
    pub module: ModuleId,
    /// The rules it breaks.
    pub rules: Vec<&'static str>,
}

/// kyubi does not start: a module's declaration breaks a rule (RG-9,
/// RG-10).
#[derive(Debug, thiserror::Error)]
#[error("feature-module declarations break the rules: {}", list(.0))]
pub struct Undeclared(pub Vec<Faulty>);

fn list(faulty: &[Faulty]) -> String {
    faulty
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

impl fmt::Display for Faulty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.module.as_str(), self.rules.join(", "))
    }
}

impl Modules {
    /// The startup check of every module's declaration: the core's
    /// `check_declaration` for each, refused when any is not `sound`.
    ///
    /// # Errors
    ///
    /// [`Undeclared`], naming each faulty module and the rules it breaks.
    pub fn check_declarations(&self) -> Result<(), Undeclared> {
        let faulty: Vec<Faulty> = self
            .modules()
            .iter()
            .filter_map(|entry| {
                let faults = check_declaration(&declaration_of(entry.module));
                (!sound(faults)).then(|| Faulty {
                    module: entry.id,
                    rules: broken_rules(faults),
                })
            })
            .collect();
        if faulty.is_empty() {
            Ok(())
        } else {
            Err(Undeclared(faulty))
        }
    }
}
