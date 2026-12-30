// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tooltip of a shortened time, which gives it whole (D702): the
//! weekday, the date, the time to the second and the offset from UTC, after
//! what was done then. `timeline::ShowRowNotes` says the same of the
//! selected message.

use gpui::prelude::*;
use gpui::{Div, SharedString, Stateful};

use super::labels;
use super::navigator_view::tip;

/// What a message's time is the time of: its sender's server set it.
pub(super) const SENT: &str = "Sent";

/// "Sent Wednesday 2026-12-23 10:19:05 UTC+09:00", for `did` "Sent".
pub(super) fn said(did: &str, ms: u64) -> Option<String> {
    labels::whole(ms).map(|whole| format!("{did} {whole}"))
}

/// `d`, which draws `ms` short, with the tooltip that gives it whole. `id`
/// is its own in the window.
pub(super) fn timed(
    d: Div,
    id: impl Into<SharedString>,
    did: &str,
    ms: Option<u64>,
) -> Stateful<Div> {
    d.id(id.into())
        .when_some(ms.and_then(|ms| said(did, ms)), |d, said| {
            d.tooltip(tip(said))
        })
}
