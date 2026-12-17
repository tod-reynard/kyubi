// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Serves the account actors' room-scope settings lookups
//! ([D54](../../../docs/architecture.md#decision-records)) on the GPUI main
//! thread, where the one settings store lives. Each lookup carries the
//! room's ID, condition facts and space graph, which the actor read; the
//! store and the core's resolver answer with values only, and the actor
//! reports them to `kyubi-ui` by `RoomKey`. The room ID stays between the
//! actor and this loop: `kyubi-ui` never holds one.
//!
//! Before it resolves a lookup, the loop ends a timed "do not disturb" that
//! the core's `dnd_holds` says no longer holds
//! (`kyubi_ui::workspace::end_dnd_if_over`, NT-17), so a notification's
//! settings are never read through a toggle whose minutes are over.

use gpui::{App, AsyncApp};
use kyubi_matrix::account::room_settings::RoomLookup;
use tokio::sync::mpsc;

/// Answers every lookup that arrives on `lookups` against the window's
/// settings store, until the route closes. A lookup before the store is
/// installed resolves nothing.
pub(crate) fn serve(mut lookups: mpsc::UnboundedReceiver<RoomLookup>, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(lookup) = lookups.recv().await {
            let values = cx.update(|cx| {
                let _none_left = kyubi_ui::workspace::end_dnd_if_over(cx);
                cx.try_global::<kyubi_ui::settings::SettingsGlobal>()
                    .map_or_else(
                        || vec![None; lookup.keys.len()],
                        |settings| match &lookup.room_id {
                            Some(room) => settings.0.room_values(
                                &lookup.account,
                                room.as_str(),
                                lookup.facts,
                                &lookup.graph,
                                &lookup.keys,
                            ),
                            None => settings.0.account_values(&lookup.account, &lookup.keys),
                        },
                    )
            });
            // The actor may have stopped meanwhile.
            let _gone = lookup.reply.send(values);
        }
    })
    .detach();
}
