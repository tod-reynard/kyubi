// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the user can see when a message comes
//! ([D508](../../../../docs/architecture.md#decision-records);
//! [verification.md §101](../../../../docs/verification.md#101-quiet-and-its-reasons)).
//!
//! A message that is on screen already needs no notification. This file
//! tells the core what the window knows: its panels that list messages, and
//! when it was last touched. Whether that shows the message is the core's
//! `on_screen` (QT-13), and what follows its `unless_seen` (QT-14), which
//! the notifier asks.

use gpui::App;
use kyubi_core::quiet::on_screen::{PanelFacts, Place, ScreenFacts, on_screen};
use kyubi_matrix::account::notify::NotifyFacts;
use kyubi_settings::groups;
use kyubi_settings::store::{Context, Place as SettingPlace};

use super::timeline_view::THREADS;
use super::{PanelKind, Workspace};
use crate::settings::SettingsGlobal;

/// Whether a message is on screen already, and whether it is to be notified
/// all the same.
#[derive(Clone, Copy)]
pub(super) struct Sight {
    pub(super) seen: bool,
    /// `notifications.messages.when_on_screen` of the account.
    pub(super) anyway: bool,
}

/// A message that nothing shows.
#[cfg(test)]
pub(super) const UNSEEN: Sight = Sight {
    seen: false,
    anyway: false,
};

impl Workspace {
    /// Whether the message account `account` was told of is on screen.
    pub(super) fn sight_of(&self, account: usize, facts: &NotifyFacts, cx: &App) -> Sight {
        let place = Place {
            room: facts.event.room,
            root: facts.in_thread.map(|root| root.id),
        };
        Sight {
            seen: on_screen(place, &self.screen_facts()),
            anyway: self.notifies_on_screen(account, cx),
        }
    }

    /// What the window knows of itself and of the user.
    fn screen_facts(&self) -> ScreenFacts {
        let panels = self.layout.panels().into_iter();
        ScreenFacts {
            active: self.rests.is_active(),
            profile_shown: self.shown,
            idle_ms: self.touched.ago_ms(),
            panels: panels.filter_map(|p| self.lists_messages(p)).collect(),
        }
    }

    /// What `panel` shows of messages; none for one that lists no room's or
    /// thread's newest ones, or whose room has no number for the profile.
    fn lists_messages(&self, panel: kyubi_core::layout::PanelId) -> Option<PanelFacts> {
        let p = panel.raw();
        let (account, room, thread) = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => (account, room, None),
            PanelKind::Thread(account, room, thread) => (account, room, Some(thread)),
            _ => return None,
        };
        let handle = &self.accounts.get(account)?.handle;
        let root = match thread {
            Some(thread) => Some(handle.shared_root(thread)?),
            None => None,
        };
        Some(PanelFacts {
            place: Place {
                room: handle.shared_room(room)?,
                root,
            },
            // Until it is known, a reply counts as seen in its thread alone.
            apart: self.features.account_active(account, THREADS) != Some(false),
            in_front: self.on_screen(panel),
            covered: self.covered || self.has_over(p) || self.sidebar_covers(p),
            at_newest: if thread.is_some() {
                self.threads.at_tail(p)
            } else {
                self.shows_newest(p)
            },
        })
    }

    /// `notifications.messages.when_on_screen` of account `account`; its default where
    /// it cannot be read.
    fn notifies_on_screen(&self, account: usize, cx: &App) -> bool {
        let (Some(model), Some(settings)) = (
            self.accounts.get(account),
            cx.try_global::<SettingsGlobal>(),
        ) else {
            return false;
        };
        let acct = model.acct.to_string();
        settings
            .0
            .stack(&Context::Account {
                account: &acct,
                place: SettingPlace::Account,
            })
            .and_then(|stack| stack.group::<groups::Notifications>())
            .is_ok_and(|group| group.when_on_screen)
    }
}
