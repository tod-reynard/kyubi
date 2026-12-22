// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The space lists the navigator's tabs filter rooms by, while the SDK
//! replaces them.
//!
//! matrix-sdk-ui replaces its space filters with a clear and an append
//! (0.20.0, `spaces/mod.rs`, `update_space_state_if_needed`), which two
//! batches may carry. Between them the lists are empty, and a tab filtered
//! by them would list every space's rooms, or none (bug B321). Whether a
//! batch leaves the lists in that state is the core's `strip_after`
//! (RL-20), which holds the tab strip over the same split.

use eyeball_im::{Vector, VectorDiff};
use kyubi_core::room_list::{StripStep, strip_after};

use super::diff_kind;

/// The SDK's space lists, and those the tabs filter by.
pub(super) struct SpaceLists<T: Clone> {
    /// The lists as the SDK has sent them.
    sent: Vector<T>,
    /// The lists as they were when they were last whole.
    whole: Vector<T>,
}

impl<T: Clone> SpaceLists<T> {
    /// The lists the SDK starts with.
    pub(super) fn new(initial: Vector<T>) -> Self {
        Self {
            whole: initial.clone(),
            sent: initial,
        }
    }

    /// The lists the tabs filter by.
    pub(super) const fn whole(&self) -> &Vector<T> {
        &self.whole
    }

    /// Takes a batch of changes. Whether the lists the tabs filter by are
    /// new.
    pub(super) fn take(&mut self, batch: Vec<VectorDiff<T>>) -> bool {
        let kinds: Vec<_> = batch.iter().map(diff_kind).collect();
        for diff in batch {
            diff.apply(&mut self.sent);
        }
        match strip_after(&kinds) {
            StripStep::Hold => false,
            StripStep::Show => {
                self.whole = self.sent.clone();
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn append(values: &[u32]) -> VectorDiff<u32> {
        VectorDiff::Append {
            values: values.iter().copied().collect(),
        }
    }

    /// A replacement split over two batches shows the old lists until the
    /// new ones are there; one in a single batch, and a plain change, show
    /// at once.
    #[test]
    fn the_tabs_keep_their_lists_while_these_are_replaced() {
        let mut lists = SpaceLists::new([1, 2].into_iter().collect());
        assert!(!lists.take(vec![VectorDiff::Clear]));
        assert_eq!(lists.whole().iter().copied().collect::<Vec<_>>(), [1, 2]);
        assert!(lists.take(vec![append(&[3])]));
        assert_eq!(lists.whole().iter().copied().collect::<Vec<_>>(), [3]);
        assert!(lists.take(vec![VectorDiff::Clear, append(&[4, 5])]));
        assert_eq!(lists.whole().iter().copied().collect::<Vec<_>>(), [4, 5]);
        assert!(lists.take(vec![VectorDiff::PopBack]));
        assert_eq!(lists.whole().iter().copied().collect::<Vec<_>>(), [4]);
    }
}
