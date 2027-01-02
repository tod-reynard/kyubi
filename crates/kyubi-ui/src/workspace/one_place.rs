// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `interface.tabs.keep_previews` (D960): whether using a preview makes it a tab
//! (D99), or only asking for one does. With the second, whatever opens a
//! room without asking for a tab opens it as the preview, and what was not
//! finished in a panel that makes way for another waits for the next panel
//! of the same room or account
//! ([ui-and-keyboard.md, Preview panels](../../../../docs/ui-and-keyboard.md#preview-panels)).
//! A room then has one view beside it, whose place the next one takes
//! (D961).
//!
//! A draft needs none of this: it is its room's, whichever panel shows it
//! (D412).

use gpui::{App, Context, Window};
use kyubi_core::layout::{OpenKind, PanelFacts, PanelId, Settled, SidePlace};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::Setting;
use kyubi_settings::groups::{KeepPreviews, Tabs};

use super::message_edit::Of;
use super::page_turns::AskedBy;
use super::row_actions::TimelineUi;
use super::{PanelKind, Workspace};
use crate::settings::SettingsGlobal;
use crate::views::ViewKind;

/// What is not finished in a panel, and would end with it.
enum Unfinished {
    /// An edit of a message, by what it is among.
    Edit(Of),
    /// Changes of a room's settings that are not saved.
    Changes,
    /// A recovery key, which is shown once, by the account's index.
    Key(usize),
}

/// The panels that would make way for others, before an edit of the layout.
pub(super) struct Leaving {
    /// Each of them, with what is not finished in it.
    panels: Vec<(PanelId, Option<Unfinished>)>,
    /// Where only asking makes a tab, each room with the view beside it.
    views: Vec<(PanelId, PanelId)>,
}

impl Workspace {
    /// Whether a preview of this window becomes a tab only when the user
    /// asks for it. A setting that cannot be read is its default.
    pub(super) fn tabs_only_when_asked(&self, cx: &App) -> bool {
        self.tab_settings(cx).keep_previews == KeepPreviews::WhenAsked
    }

    /// The window's settings of tabs. Those that cannot be read are their
    /// defaults.
    fn tab_settings(&self, cx: &App) -> Tabs {
        self.profile_group(cx)
    }

    /// A group of settings of the window's profile. Those that cannot be
    /// read are their defaults.
    pub(super) fn profile_group<G: Setting + Default>(&self, cx: &App) -> G {
        let profile = self.window_profile();
        cx.try_global::<SettingsGlobal>()
            .and_then(|settings| {
                settings
                    .0
                    .stack(&kyubi_settings::store::Context::Window { profile })
                    .and_then(|stack| stack.group::<G>())
                    .ok()
            })
            .unwrap_or_default()
    }

    /// The user did something in the panel numbered `raw`, such as writing
    /// in it: a preview becomes an ordinary tab by that (D99), unless
    /// `interface.tabs.keep_previews` says that only asking makes one. A thread that is
    /// used still makes way for the room's next one, whose tab is the same
    /// (`messages.threads.tab_replaces`).
    pub(super) fn keep_used(&mut self, raw: u64, cx: &mut Context<'_, Self>) {
        let preview = self.panel_numbered(raw);
        let preview = preview.is_some_and(|p| self.layout.is_preview(p));
        if preview && !self.tabs_only_when_asked(cx) {
            self.keep_preview(raw, cx);
        }
    }

    /// Goes to (`account`, `room`) for something that asked for the room
    /// and not for a tab, such as a link or a notification: by the core's
    /// rules for where an open lands, or as the preview where only asking
    /// makes a tab. A window without a navigator has no preview. Only the
    /// handler of a key press or a click calls it: the homeserver is asked at
    /// once.
    pub(super) fn show_room(
        &mut self,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.show_room_by(AskedBy::Press, account, room, window, cx);
    }

    /// As [`Self::show_room`], once an answer has come: the homeserver is
    /// asked in the account's turn (`page_turns.rs`).
    pub(super) fn show_room_later(
        &mut self,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.show_room_by(AskedBy::Later, account, room, window, cx);
    }

    fn show_room_by(
        &mut self,
        by: AskedBy,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.tabs_only_when_asked(cx) {
            return self.open_room_by(by, account, room, OpenKind::Target, window, cx);
        }
        let Some(facts) = self.room_facts(account, room) else {
            return cx.notify();
        };
        let context = facts.context;
        self.open_in_preview(facts, window, cx);
        if self.layout.find(context).is_some() {
            self.ask_timeline_by(account, room, by, cx);
        }
    }

    /// What the settings say of tabs may have changed: how panels are drawn
    /// follows it.
    pub(super) fn tabs_changed(&mut self, cx: &mut Context<'_, Self>) {
        let tabs = self.tab_settings(cx);
        if self.tabs != tabs {
            self.tabs = tabs;
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Whether `panel` is a room's view beside it and was not kept: the next
    /// thread takes a thread's place (LT-30), and where only asking makes a
    /// tab the next view of the room takes any's (LT-62).
    fn is_beside_a_room(&self, panel: PanelId) -> bool {
        let mut rooms = self.layout.panels().into_iter();
        rooms.any(|room| self.layout.side_of(room) == Some(panel))
    }

    /// Whether `panel` makes way for another until the user keeps it: a
    /// preview, or a view beside a room.
    pub(super) fn is_not_kept(&self, panel: PanelId) -> bool {
        self.layout.is_preview(panel) || self.is_beside_a_room(panel)
    }

    /// Whether `panel` is shown as one that makes way: a preview, and where
    /// only asking makes a tab a view beside a room too.
    pub(super) fn gives_way(&self, panel: PanelId) -> bool {
        self.layout.is_preview(panel)
            || (self.tabs.keep_previews == KeepPreviews::WhenAsked && self.is_beside_a_room(panel))
    }

    /// Opens a view that belongs beside a room, from panel `from`: by the
    /// core's rules for where an open lands, or, where only asking makes a
    /// tab, in the one place beside the room `from` belongs to (D961),
    /// which `place` says where to make. From the navigator, and with no
    /// room on screen, it is the navigator's preview then. Answers whether
    /// it is open.
    pub(super) fn open_beside(
        &mut self,
        from: PanelId,
        facts: PanelFacts,
        place: SidePlace,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if !self.tabs_only_when_asked(cx) {
            return self
                .edited(window, cx, |l| l.open(from, facts, OpenKind::Target))
                .is_some();
        }
        let navigator = self.layout.find(ViewKind::Navigator.key());
        if self.layout.side_opener(from, navigator).is_none() {
            return self.open_as_preview(facts, window, cx);
        }
        self.edited(window, cx, |l| l.open_side(from, navigator, facts, place))
            .is_some()
    }

    /// Opens `facts`, which shows a room at one of its messages or a space,
    /// from panel `from`: by the core's rules, or as the preview where only
    /// asking makes a tab, as [`Self::show_room`] does. Answers whether it is
    /// open.
    pub(super) fn open_like_a_room(
        &mut self,
        from: PanelId,
        facts: PanelFacts,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if self.tabs_only_when_asked(cx) {
            return self.open_as_preview(facts, window, cx);
        }
        self.edited(window, cx, |l| l.open(from, facts, OpenKind::Target))
            .is_some()
    }

    /// [`Self::open_in_preview`], answering whether it is open.
    fn open_as_preview(
        &mut self,
        facts: PanelFacts,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        self.open_in_preview(facts, window, cx);
        self.layout.find(facts.context).is_some()
    }

    /// Where a thread of `account` goes beside its room: a tab of the room's
    /// own group with `messages.threads.open_in = "tab"`.
    pub(super) fn thread_place(&self, account: usize, cx: &App) -> SidePlace {
        if self.threads_open_in_tab(account, cx) {
            SidePlace::OwnGroup
        } else {
            SidePlace::Beside
        }
    }

    /// The place beside a room for what back, or forward, leads to, when
    /// only asking makes a tab and it is a view that belongs there. A room, a
    /// space and anything else take the preview's place (D205).
    pub(super) fn place_of_jump(&self, back: bool, cx: &App) -> Option<SidePlace> {
        if !self.tabs_only_when_asked(cx) {
            return None;
        }
        match self.context_kind(self.layout.jump_target(back)?.context) {
            PanelKind::Thread(account, ..) => Some(self.thread_place(account, cx)),
            PanelKind::ThreadList(..)
            | PanelKind::Members(..)
            | PanelKind::Search(..)
            | PanelKind::RoomInfo(..)
            | PanelKind::Person(..)
            | PanelKind::Source(..) => Some(SidePlace::Beside),
            _ => None,
        }
    }

    /// The panels that would make way, for [`Self::settle_views`] and
    /// [`Self::set_aside`] once the layout was edited: what a panel shows
    /// cannot be asked when it is gone.
    pub(super) fn leaving(&self, cx: &App) -> Leaving {
        let mut panels = self.layout.panels();
        panels.sort_unstable_by_key(PanelId::raw);
        let beside = |room: &PanelId| Some((*room, self.layout.side_of(*room)?));
        let views: Vec<_> = panels.iter().filter_map(beside).collect();
        let with = panels
            .into_iter()
            .filter(|p| self.layout.is_preview(*p) || views.iter().any(|(_, view)| view == p))
            .map(|panel| (panel, self.unfinished_in(panel, cx)))
            .collect();
        Leaving {
            panels: with,
            views: if self.tabs_only_when_asked(cx) {
                views
            } else {
                Vec::new()
            },
        }
    }

    fn unfinished_in(&self, panel: PanelId, cx: &App) -> Option<Unfinished> {
        let raw = panel.raw();
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) if self.is_editing(raw) => {
                Some(Unfinished::Edit((account, room, None)))
            }
            PanelKind::Thread(account, room, thread) if self.is_editing(raw) => {
                Some(Unfinished::Edit((account, room, Some(thread))))
            }
            PanelKind::Manage(..) if self.manage.is_changed(raw, cx) => Some(Unfinished::Changes),
            PanelKind::Verification(account) => Some(Unfinished::Key(account)),
            _ => None,
        }
    }

    /// Settles each view of `before` whose room the edit took away, as the
    /// core decides: it is the navigator's preview from then on, or closes
    /// with its room, in one step to undo with the edit (LT-63). Answers the
    /// views that closed.
    pub(super) fn settle_views(&mut self, before: &Leaving) -> Vec<PanelId> {
        let navigator = self.layout.find(ViewKind::Navigator.key());
        let mut closed = Vec::new();
        for (room, view) in &before.views {
            // Refused only once no panel can be made any more.
            if self.layout.settle_side(*room, *view, navigator) == Ok(Settled::Closed) {
                closed.push(*view);
            }
        }
        closed
    }

    /// Keeps what is not finished in each panel of `before` whose place
    /// another took, and in the views that `closed` with their room. One
    /// that the user closed is not kept: the close ends it, as it does a
    /// tab's.
    pub(super) fn set_aside(
        &mut self,
        before: &Leaving,
        closed: &[PanelId],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let now = self.layout.panels();
        let replaced = now.iter().any(|p| {
            self.is_not_kept(*p) && !before.panels.iter().any(|(earlier, _)| earlier == p)
        });
        for (panel, unfinished) in &before.panels {
            if now.contains(panel) || !(replaced || closed.contains(panel)) {
                continue;
            }
            match unfinished {
                Some(Unfinished::Edit(of)) => {
                    // The draft that waits behind the edit is its room's.
                    self.absorb_drafts(cx);
                    let raw = panel.raw();
                    let composer = match of.2 {
                        None => self.composers.remove(&raw),
                        Some(_) => self.threads.take_composer(raw),
                    };
                    if let Some(composer) = composer {
                        self.edits.set_aside(raw, composer);
                    }
                    self.edit_goes_on(*of, window, cx);
                }
                Some(Unfinished::Changes) => self.manage.set_aside(panel.raw()),
                Some(Unfinished::Key(account)) => self.key_waits(*account),
                None => {}
            }
        }
    }

    /// Has another panel that shows the messages of `of` already go on with
    /// the edit set aside there, since a click on the room leads to that
    /// one. A panel with an edit or a question of its own keeps it, and the
    /// edit waits.
    fn edit_goes_on(&mut self, of: Of, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (account, room, thread) = of;
        let free = self.layout.panels().into_iter().find_map(|p| {
            let raw = p.raw();
            let at = self
                .messages_at(p)
                .filter(|at| (at.account, at.room, at.thread) == (account, room, thread))?;
            let idle = match thread {
                None => self.timeline_ui.get(&raw).is_none_or(TimelineUi::is_idle),
                Some(_) => !self.threads.waits(raw),
            };
            let composer = self.composer_at(at)?;
            (idle && !self.is_editing(raw)).then_some((p, composer))
        });
        if let Some((panel, composer)) = free
            && let Some(from) = self.edits.bring_back(of, panel)
        {
            let text = self.draft_in(&from, account, cx);
            self.put_draft(&composer, account, &text, window, cx);
        }
    }
}
