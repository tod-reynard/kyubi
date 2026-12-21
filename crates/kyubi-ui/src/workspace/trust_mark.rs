// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shield a timeline row's head draws before its time (D135): the
//! shield matrix-sdk-ui gives the event, red or grey, with words for its
//! code. Since D135 an account decrypts from any device by default, so the
//! shield is where a message from a device its owner has not signed says
//! so. Each shield is read one to one from the SDK's; kyubi never hides or
//! downgrades one (accounts-and-crypto.md, Shields).

use gpui::prelude::*;
use gpui::{AnyElement, Hsla, Role, SharedString, div};
use kyubi_matrix::account::rows::{RowPool, Shield, TimelineRow};

use super::head_line;
use super::navigator_view::tip;
use crate::assets::{Icon, icon};
use crate::theme::{Tokens, scaled};

/// How strongly a shield warns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Level {
    /// The SDK's red shield: drawn in the theme's danger colour.
    Red,
    /// The SDK's grey shield: drawn muted.
    Grey,
}

/// The level and words of `r`'s shield, if it has one. The words say what
/// the SDK's code means, for the tooltip and the row's label. A row another
/// account of the profile decrypted has no source of the account's own; its
/// shield is the decrypting account's view of the sender (accounts-and-crypto.md,
/// What a pooled row shows).
pub(super) fn of(r: &TimelineRow) -> Option<(Level, &'static str)> {
    let shield = match (r.pool, r.source.as_deref()) {
        (Some(RowPool::Shown { shield, .. }), _) => shield,
        (_, Some(source)) => source.shield,
        (_, None) => return None,
    };
    let (level, code) = match shield {
        Shield::None => return None,
        Shield::Red(code) => (Level::Red, code),
        Shield::Grey(code) => (Level::Grey, code),
    };
    Some((level, words(code)))
}

/// The words for a shield code as `kyubi-matrix` names it
/// (`rows::shield_code`); a code this list does not know is said as named.
pub(super) fn words(code: &'static str) -> &'static str {
    match code {
        "unsigned device" => "sent from a device its owner has not verified",
        "unknown device" => "sent from a device that is not known",
        "unverified identity" => "the sender's identity is not verified",
        "verification violation" => "the sender's identity changed since it was verified",
        "authenticity not guaranteed" => "the authenticity of this message cannot be guaranteed",
        "mismatched sender" => "the sender is not the owner of the device that encrypted it",
        "sent in clear" => "not encrypted",
        other => other,
    }
}

/// The shield before the time in the head of row `r` in panel `p` of
/// `view`, as a `Status` node of its own (`.row.<k>.shield`), with its
/// words in its tooltip and its label; the row's label says them too.
/// View source (`timeline::ViewSource`) shows the same shield without
/// pointing at it.
pub(super) fn element(view: &str, p: u64, r: &TimelineRow, t: &Tokens) -> Option<AnyElement> {
    let (level, words) = of(r)?;
    let key = r.key.0;
    let colour: Hsla = match level {
        Level::Red => t.danger,
        Level::Grey => t.text_muted,
    };
    Some(
        div()
            .id(SharedString::from(format!("shield-{p}-{key}")))
            .role(Role::Status)
            .aria_label(format!("warning: {words}"))
            .accessibility_id(format!("kyubi.panel.{view}.{p}.row.{key}.shield"))
            .tooltip(tip(capitalised(words)))
            .flex_none()
            .h(scaled(head_line::LINE))
            .flex()
            .items_center()
            .debug_selector(|| format!("row-{p}-{key}-shield"))
            .child(icon(Icon::ShieldWarning, 11.).text_color(colour))
            .into_any_element(),
    )
}

/// `words` with its first letter in capitals, for a tooltip.
fn capitalised(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::{capitalised, words};

    /// Every code `kyubi-matrix` names has words of its own (D135).
    #[test]
    fn every_shield_code_has_words() {
        for code in [
            "unsigned device",
            "unknown device",
            "unverified identity",
            "verification violation",
            "authenticity not guaranteed",
            "mismatched sender",
            "sent in clear",
        ] {
            assert_ne!(words(code), code, "{code}");
        }
        assert_eq!(words("a code added later"), "a code added later");
    }

    #[test]
    fn a_tooltip_starts_with_a_capital() {
        assert_eq!(
            capitalised("sent from a device its owner has not verified"),
            "Sent from a device its owner has not verified"
        );
        assert_eq!(capitalised(""), "");
    }
}
