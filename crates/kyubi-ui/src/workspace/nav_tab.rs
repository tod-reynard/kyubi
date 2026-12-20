// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The navigator's tab when the browsed account's spaces change
//! ([D38](../../../docs/architecture.md#decision-records);
//! [verification.md §14](../../../docs/verification.md#14-room-list),
//! RL-14 and RL-16).
//!
//! An account's actor sends the changes to its top-level joined spaces in
//! batches. After each batch for the browsed account the workspace asks the
//! core's `kept_tab_after` with the tab it browses, the kinds of the
//! batch's changes and the account's spaces as they are once the batch is
//! applied, and browses a tab only when the answer names one. matrix-sdk-ui
//! replaces the list with a clear and an append, which may come in two
//! batches (0.20.0, `spaces/mod.rs`); the core answers the first with
//! `Wait`, so the navigator does not leave a tab whose space is still
//! there. The tab strip holds over the same batches: each account's model
//! keeps the spaces its strip shows and steps them with the core's
//! `strip_after` (RL-20, `AccountModel::apply`), and the strip, the
//! navigator's snapshot and the space browser read those, while this file
//! passes the mirror to `kept_tab_after`. A restored browsing (D118) asks
//! the core's `kept_tab` whether its space is still one of the tabs.
//! Nothing here decides: the functions convert, ask and carry out the
//! answer (D15).

use kyubi_core::room_list::{self, TabStep, kept_tab, kept_tab_after};
use kyubi_core::timeline::DiffKind;
use kyubi_matrix::account::actor::{AccountEvent, Command, Tab, diff_kind};
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;

/// The kinds of a batch of changes to an account's spaces, in order, when
/// `event` is such a batch.
pub(super) fn spaces_batch(event: &AccountEvent) -> Option<Vec<DiffKind>> {
    match event {
        AccountEvent::Spaces(diffs) => Some(diffs.iter().map(diff_kind).collect()),
        _ => None,
    }
}

/// The tab to browse after a batch of changes to the browsed account's
/// spaces, when the core names one: `current` is the tab browsed and
/// `spaces` the account's spaces once the batch is applied.
pub(super) fn tab_to_browse(current: Tab, batch: &[DiffKind], spaces: &[RoomKey]) -> Option<Tab> {
    let current = match current {
        Tab::Outside => room_list::Tab::Outside,
        Tab::Space(space) => room_list::Tab::Space(space.0),
    };
    let spaces: Vec<u64> = spaces.iter().map(|space| space.0).collect();
    match kept_tab_after(current, batch, &spaces) {
        TabStep::Wait | TabStep::Keep => None,
        TabStep::Browse(room_list::Tab::Outside) => Some(Tab::Outside),
        TabStep::Browse(room_list::Tab::Space(space)) => Some(Tab::Space(RoomKey(space))),
    }
}

/// The tab a restored browsing of `space` browses (D118): the space's tab
/// while it is one of the account's `spaces`, else the pinned tab, as the
/// core's `kept_tab` says (RL-14). A space that became a subspace has a
/// room but no tab.
pub(super) fn kept_space(space: RoomKey, spaces: &[RoomKey]) -> Tab {
    let spaces: Vec<u64> = spaces.iter().map(|space| space.0).collect();
    match kept_tab(room_list::Tab::Space(space.0), &spaces) {
        room_list::Tab::Outside => Tab::Outside,
        room_list::Tab::Space(space) => Tab::Space(RoomKey(space)),
    }
}

impl Workspace {
    /// After a batch of changes to the spaces of account `account` was
    /// applied to its mirror: the navigator, when it browses that account,
    /// browses the tab the core names, if it names one, with the first room
    /// selected, as every change of tab does.
    pub(super) fn spaces_changed(&mut self, account: usize, batch: &[DiffKind]) {
        if self.nav.account != account {
            return;
        }
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let spaces: Vec<RoomKey> = model.spaces.iter().map(|tab| tab.space).collect();
        let Some(tab) = tab_to_browse(self.nav.tab, batch, &spaces) else {
            return;
        };
        let _sent = model.handle.command(Command::BrowseTab { tab });
        self.nav.tab = tab;
        self.nav.selection = 0;
    }
}

#[cfg(test)]
mod tests {
    use eyeball_im::{Vector, VectorDiff};
    use kyubi_matrix::account::rows::SpaceTab;

    use super::*;

    fn space(key: u64) -> SpaceTab {
        SpaceTab {
            space: RoomKey(key),
            name: String::new(),
            face: kyubi_matrix::account::avatars::Face::default(),
        }
    }

    /// Applies one batch to the mirror of an account's spaces, as
    /// `AccountModel::apply` does, and asks for the navigator's tab.
    fn after(current: Tab, mirror: &mut Vector<SpaceTab>, batch: Vec<VectorDiff<SpaceTab>>) -> Tab {
        let kinds = spaces_batch(&AccountEvent::Spaces(batch.clone())).expect("a batch of spaces");
        for diff in batch {
            diff.apply(mirror);
        }
        let spaces: Vec<RoomKey> = mirror.iter().map(|tab| tab.space).collect();
        tab_to_browse(current, &kinds, &spaces).unwrap_or(current)
    }

    fn append(keys: &[u64]) -> VectorDiff<SpaceTab> {
        VectorDiff::Append {
            values: keys.iter().copied().map(space).collect(),
        }
    }

    /// The SDK's replacement of the spaces, a clear and an append, leaves
    /// the navigator on its tab while the tab's space is still joined,
    /// whether the two come in one batch or in two.
    #[test]
    fn a_replacement_in_two_batches_keeps_the_tab() {
        let tab = Tab::Space(RoomKey(7));
        let mut mirror: Vector<SpaceTab> = [space(7), space(8)].into_iter().collect();
        assert_eq!(after(tab, &mut mirror, vec![VectorDiff::Clear]), tab);
        assert!(mirror.is_empty());
        assert_eq!(after(tab, &mut mirror, vec![append(&[8, 7, 9])]), tab);

        let mut mirror: Vector<SpaceTab> = [space(7), space(8)].into_iter().collect();
        let both = vec![VectorDiff::Clear, append(&[7])];
        assert_eq!(after(tab, &mut mirror, both), tab);
    }

    /// When the tab's space is gone after the replacement, the navigator
    /// browses the pinned tab: at the append, not at the clear before it.
    #[test]
    fn a_vanished_space_gives_the_pinned_tab_once_the_append_arrives() {
        let tab = Tab::Space(RoomKey(7));
        let mut mirror: Vector<SpaceTab> = [space(7), space(8)].into_iter().collect();
        assert_eq!(after(tab, &mut mirror, vec![VectorDiff::Clear]), tab);
        assert_eq!(after(tab, &mut mirror, vec![append(&[8])]), Tab::Outside);

        // The account's last space: the SDK's append is empty.
        let mut mirror: Vector<SpaceTab> = [space(7)].into_iter().collect();
        assert_eq!(after(tab, &mut mirror, vec![VectorDiff::Clear]), tab);
        assert_eq!(after(tab, &mut mirror, vec![append(&[])]), Tab::Outside);

        let mut mirror: Vector<SpaceTab> = [space(7), space(8)].into_iter().collect();
        let both = vec![VectorDiff::Clear, append(&[8])];
        assert_eq!(after(tab, &mut mirror, both), Tab::Outside);
    }

    /// The pinned tab is always one of the account's tabs, the first
    /// `Reset` the actor sends decides like any other batch, and a batch
    /// that holds nothing changes nothing.
    #[test]
    fn the_pinned_tab_and_an_empty_batch_stay() {
        let mut mirror: Vector<SpaceTab> = Vector::new();
        let reset = vec![VectorDiff::Reset {
            values: [space(3)].into_iter().collect(),
        }];
        assert_eq!(after(Tab::Outside, &mut mirror, reset), Tab::Outside);
        assert_eq!(
            after(Tab::Space(RoomKey(3)), &mut mirror, Vec::new()),
            Tab::Space(RoomKey(3))
        );
        assert_eq!(
            tab_to_browse(Tab::Space(RoomKey(4)), &[], &[RoomKey(3)]),
            None
        );
        assert_eq!(
            tab_to_browse(Tab::Space(RoomKey(4)), &[DiffKind::Reset], &[RoomKey(3)]),
            Some(Tab::Outside)
        );
    }
}
