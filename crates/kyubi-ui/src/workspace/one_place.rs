// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `tabs.keep_previews` (D960): whether using a preview makes it a tab
//! (D99), or only asking for one does. With the second, whatever opens a
//! room without asking for a tab opens it as the preview, and what was not
//! finished in a preview that makes way for another waits for the next
//! panel of the same room or account
//! ([ui-and-keyboard.md, Preview panels](../../../../docs/ui-and-keyboard.md#preview-panels)).
//!
//! A draft needs none of this: it is its room's, whichever panel shows it
//! (D412).

use gpui::{App, Context, Window};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::groups::{KeepPreviews, Tabs};

use super::row_actions::TimelineUi;
use super::{PanelKind, Workspace};
use crate::settings::SettingsGlobal;

/// What is not finished in a preview, and would end with its panel.
enum Unfinished {
    /// An edit of a message, by its account's index and its room.
    Edit(usize, RoomKey),
    /// Changes of a room's settings that are not saved.
    Changes,
    /// A recovery key, which is shown once, by the account's index.
    Key(usize),
}

/// The previews before an edit of the layout, each with what is not
/// finished in it.
pub(super) struct Leaving(Vec<(PanelId, Option<Unfinished>)>);

impl Workspace {
    /// Whether a preview of this window becomes a tab only when the user
    /// asks for it. A setting that cannot be read is its default.
    pub(super) fn tabs_only_when_asked(&self, cx: &App) -> bool {
        let profile = self.window_profile();
        cx.try_global::<SettingsGlobal>()
            .and_then(|settings| {
                settings
                    .0
                    .stack(&kyubi_settings::store::Context::Window { profile })
                    .and_then(|stack| stack.group::<Tabs>())
                    .ok()
            })
            .is_some_and(|tabs| tabs.keep_previews == KeepPreviews::WhenAsked)
    }

    /// The user did something in the panel numbered `raw`, such as writing
    /// in it: a preview becomes an ordinary tab by that (D99), unless
    /// `tabs.keep_previews` says that only asking makes one.
    pub(super) fn keep_used(&mut self, raw: u64, cx: &mut Context<'_, Self>) {
        if !self.tabs_only_when_asked(cx) {
            self.keep_preview(raw, cx);
        }
    }

    /// Goes to (`account`, `room`) for something that asked for the room
    /// and not for a tab, such as a link or a notification: by the core's
    /// rules for where an open lands, or as the preview where only asking
    /// makes a tab. A window without a navigator has no preview.
    pub(super) fn show_room(
        &mut self,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.tabs_only_when_asked(cx) {
            return self.open_room(account, room, OpenKind::Target, window, cx);
        }
        let Some(facts) = self.room_facts(account, room) else {
            return cx.notify();
        };
        let context = facts.context;
        self.open_in_preview(facts, window, cx);
        if self.layout.find(context).is_some() {
            self.ask_timeline(account, room, cx);
        }
    }

    /// The previews there are, for [`Self::set_aside`] once the layout was
    /// edited: what a panel shows cannot be asked when it is gone.
    pub(super) fn leaving(&self, cx: &App) -> Leaving {
        let previews = self
            .layout
            .panels()
            .into_iter()
            .filter(|p| self.layout.is_preview(*p));
        let with = previews.map(|panel| {
            let raw = panel.raw();
            let unfinished = match self.panel_kind(panel) {
                PanelKind::Timeline(account, room) if self.is_editing(raw) => {
                    Some(Unfinished::Edit(account, room))
                }
                PanelKind::Manage(..) if self.manage.is_changed(raw, cx) => {
                    Some(Unfinished::Changes)
                }
                PanelKind::Verification(account) => Some(Unfinished::Key(account)),
                _ => None,
            };
            (panel, unfinished)
        });
        Leaving(with.collect())
    }

    /// Keeps what is not finished in each preview of `before` whose place
    /// another preview has taken. One that the user closed is not kept: the
    /// close ends it, as it does a tab's.
    pub(super) fn set_aside(
        &mut self,
        before: &Leaving,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let now = self.layout.panels();
        let replaced = now.iter().any(|p| {
            self.layout.is_preview(*p) && !before.0.iter().any(|(earlier, _)| earlier == p)
        });
        if !replaced {
            return;
        }
        for (panel, unfinished) in &before.0 {
            if now.contains(panel) {
                continue;
            }
            match unfinished {
                Some(Unfinished::Edit(account, room)) => {
                    // The draft that waits behind the edit is its room's.
                    self.absorb_drafts(cx);
                    if let Some(composer) = self.composers.remove(&panel.raw()) {
                        self.edits.set_aside(panel.raw(), composer);
                    }
                    self.edit_goes_on(*account, *room, window, cx);
                }
                Some(Unfinished::Changes) => self.manage.set_aside(panel.raw()),
                Some(Unfinished::Key(account)) => self.key_waits(*account),
                None => {}
            }
        }
    }

    /// Has another panel that shows (`account`, `room`) already go on with
    /// the edit set aside there, since a click on the room leads to that
    /// one. A panel with an edit or a question of its own keeps it, and the
    /// edit waits.
    fn edit_goes_on(
        &mut self,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let free = self.layout.panels().into_iter().find(|p| {
            let raw = p.raw();
            self.panel_kind(*p) == PanelKind::Timeline(account, room)
                && !self.is_editing(raw)
                && self.composers.contains_key(&raw)
                && self.timeline_ui.get(&raw).is_none_or(TimelineUi::is_idle)
        });
        if let Some(panel) = free
            && let Some(from) = self.edits.bring_back(account, room, panel)
            && let Some(composer) = self.composers.get(&panel.raw()).cloned()
        {
            let text = self.draft_in(&from, account, cx);
            self.put_draft(&composer, account, &text, window, cx);
        }
    }
}
