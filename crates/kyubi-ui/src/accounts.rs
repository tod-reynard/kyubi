// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The UI's mirror of each account: its state, its room-list entries, its
//! space tabs and the browsed tab's rooms, and the rows of its open
//! timelines, kept up to date from the actor's events
//! ([architecture.md](../../docs/architecture.md#runtimes-and-threads)).
//! Views reach an account only through its `AccountHandle`; nothing here
//! holds a client, a tokio handle or an SDK stream.
//!
//! Also the actions of the views that show accounts: the account manager's
//! password login, the navigator's rail, tabs, selection and open
//! (D38), the timeline's composer.

#![expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; these argument structs hold plain strings"
)]

use std::collections::HashMap;
use std::sync::Arc;

use eyeball_im::Vector;
use gpui::{Action, actions};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, Tab};
use kyubi_matrix::account::manager::Manager;
use kyubi_matrix::account::rows::{RoomEntry, RoomKey, SpaceTab, TimelineRow};
use kyubi_matrix::storage::AcctId;
use schemars::JsonSchema;
use serde::Deserialize;

/// The account manager `kyubi` hands the UI at startup, as a GPUI global.
pub struct AccountsGlobal(pub Arc<Manager>);

impl gpui::Global for AccountsGlobal {}

/// Log in to an account with a password, as the account manager's form
/// does (accounts-and-crypto.md, Adding an account). `kyubi-ctl fixture
/// login` dispatches it with a fixture user's credentials.
#[derive(Clone, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = account_manager)]
pub struct AddPassword {
    /// The homeserver URL.
    pub homeserver: String,
    /// The user name or user ID.
    pub user: String,
    /// The password.
    pub password: String,
}

impl std::fmt::Debug for AddPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AddPassword").finish_non_exhaustive()
    }
}

actions!(
    timeline,
    [
        /// Move focus into the timeline's composer.
        FocusComposer,
    ]
);

/// The composer's actions. A module of their own, beside `timeline`.
pub mod composer {
    gpui::actions!(
        composer,
        [
            /// Send the draft through the panel's account.
            Send,
            /// Leave the composer and focus the timeline.
            Leave,
        ]
    );
}

/// The navigator's actions (D38;
/// [ui-and-keyboard.md](../../docs/ui-and-keyboard.md#navigator)). Each
/// acts through the browsed account only.
pub mod navigator {
    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        navigator,
        [
            /// Select the next room of the room tree.
            SelectNext,
            /// Select the previous room of the room tree.
            SelectPrev,
            /// Browse the next account on the account rail.
            NextAccount,
            /// Browse the previous account on the account rail.
            PrevAccount,
            /// Show the next space tab's rooms.
            NextTab,
            /// Show the previous space tab's rooms.
            PrevTab,
            /// Open the selected room's timeline, through the browsed
            /// account, in the navigator's target.
            Open,
            /// Open the selected room in a new group right of the target.
            OpenRight,
            /// Open the selected room in a new group below the target.
            OpenBelow,
        ]
    );

    /// Browse one account of the rail, by its position from 1.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct BrowseAccount {
        /// The account's position on the rail, from 1 (its `acct:<n>`).
        pub account: usize,
    }
}

/// One account as the UI mirrors it.
pub struct AccountModel {
    /// The account's `acct-id`.
    pub acct: AcctId,
    /// The route to the actor.
    pub handle: Arc<dyn AccountHandle>,
    /// The label the registry gave it ("Account N"), shown in its marker.
    pub label: String,
    /// The homeserver it was added on, for the automation endpoint's
    /// fixture-session check.
    pub homeserver: String,
    /// The latest state.
    pub state: AccountState,
    /// The room-list entries, in the actor's order.
    pub rooms: Vector<RoomEntry>,
    /// The rows of each open timeline.
    pub timelines: HashMap<RoomKey, Vector<TimelineRow>>,
    /// Its top-level joined spaces: the navigator's space tabs.
    pub spaces: Vector<SpaceTab>,
    /// The rooms of the tab the actor last sent changes for.
    pub tab_rooms: Vector<RoomEntry>,
    /// Which tab [`Self::tab_rooms`] belongs to; none before the first.
    pub tab_rooms_for: Option<Tab>,
}

impl AccountModel {
    /// Applies one event from the actor.
    pub fn apply(&mut self, event: AccountEvent) {
        match event {
            AccountEvent::State(state) => self.state = state,
            AccountEvent::Rooms(diffs) => {
                for diff in diffs {
                    diff.apply(&mut self.rooms);
                }
            }
            AccountEvent::Spaces(diffs) => {
                for diff in diffs {
                    diff.apply(&mut self.spaces);
                }
            }
            AccountEvent::TabRooms { tab, diffs } => {
                // Every batch applies, so the mirror stays in step with the
                // actor's list; which tab it belongs to is noted beside it.
                for diff in diffs {
                    diff.apply(&mut self.tab_rooms);
                }
                self.tab_rooms_for = Some(tab);
            }
            AccountEvent::Timeline { room, diffs } => {
                let rows = self.timelines.entry(room).or_default();
                for diff in diffs {
                    diff.apply(rows);
                }
            }
        }
    }

    /// The display name of a room the account lists.
    pub fn room_name(&self, room: RoomKey) -> String {
        self.rooms
            .iter()
            .find(|e| e.room == room)
            .map_or_else(String::new, |e| e.name.clone())
    }
}

/// The state as snapshots and the account manager name it.
pub fn state_name(state: AccountState) -> &'static str {
    state.name()
}
