// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The built-in layout presets
//! ([ui-and-keyboard.md, Layout presets and saved layouts](../../../../docs/ui-and-keyboard.md#layout-presets-and-saved-layouts)),
//! as the plain descriptions the core's loader reads, and the workspace's
//! actions that open them. A preset is shape only: it names view kinds,
//! never a room or an account. Every decision about a description (whether
//! it is well formed, which panel is carried into it, what is focused) is
//! the core's `Layout::from_nested` and `Layout::apply_layout` (LT-12,
//! LT-37); the shell builds the description, hands it over and swaps in
//! what comes back.

use std::collections::HashMap;

use gpui::{Context, Entity, Window};
use gpui_base::input::TextareaState;
use kyubi_core::layout::{
    Axis, Layout, LayoutDesc, NodeDesc, NodeRef, PanelDesc, PanelId, ProfileRef, Region,
    RegionDesc, Visibility, WEIGHT_TOTAL,
};

use super::row_actions::TimelineUi;
use super::status::StatusLine;
use super::threads::ThreadState;
use super::{PanelKind, Workspace};
use crate::views::ViewKind;

/// How wide the left dock starts, in em: the space rail and a room tree
/// whose names are not cut short.
pub(super) const NAVIGATOR_EM: u32 = 18;
/// How wide the right dock is when something first moves there, in em.
const RIGHT_EM: u32 = 32;
/// How high the bottom dock is when something first moves there, in lines:
/// the height the log's table is given (D155). At the least height a dock
/// may have, it has room for no record.
const BOTTOM_LINES: u32 = 16;

/// A built-in layout preset.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Preset {
    /// The default: the navigator in the left dock and the start panel in
    /// the centre.
    Classic,
    /// As `classic`, with two centre groups side by side, each starting
    /// with the start panel.
    TwoChats,
}

impl Preset {
    /// Every preset, in the order the palette lists them.
    pub(crate) const ALL: [Preset; 2] = [Preset::Classic, Preset::TwoChats];

    /// The preset's name, as `workspace::OpenLayout` takes it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Preset::Classic => "classic",
            Preset::TwoChats => "two chats",
        }
    }

    /// What the preset says, as the core's loader reads it. Panels are
    /// numbered in table order, centre first, so the centre's start panels
    /// come before the navigator.
    pub(crate) fn desc(self) -> LayoutDesc {
        let centre = match self {
            Preset::Classic => group_region(ViewKind::Start, 0, Visibility::Shown),
            Preset::TwoChats => {
                let half = WEIGHT_TOTAL / 2;
                RegionDesc {
                    nodes: vec![
                        NodeDesc::Split {
                            parent: None,
                            depth: 0,
                            axis: Axis::Horizontal,
                            children: vec![1, 2],
                            weights: vec![half, WEIGHT_TOTAL - half],
                        },
                        tabs(Some(0), 1, 0),
                        tabs(Some(0), 1, 1),
                    ],
                    root: Some(0),
                    panels: vec![panel(ViewKind::Start, 1), panel(ViewKind::Start, 2)],
                    size: 0,
                    visibility: Visibility::Shown,
                }
            }
        };
        LayoutDesc {
            centre,
            left: group_region(ViewKind::Navigator, NAVIGATOR_EM, Visibility::Shown),
            right: empty_dock(RIGHT_EM),
            bottom: empty_dock(BOTTOM_LINES),
            links: Vec::new(),
            // Focus starts on the navigator, to choose a room from; the
            // focus history is the loader's default.
            focus: NodeRef {
                region: Region::Left,
                index: 0,
            },
            mru: None,
        }
    }
}

/// A tab group with one panel, by index in its region's panel table.
fn tabs(parent: Option<usize>, depth: u8, panel: usize) -> NodeDesc {
    NodeDesc::Tabs {
        parent,
        depth,
        panels: vec![panel],
        active: 0,
        collapsed: false,
    }
}

/// A panel of view `kind` in the tab group at index `group`.
fn panel(kind: ViewKind, group: usize) -> PanelDesc {
    PanelDesc {
        facts: kind.facts(),
        group,
        thread_of: None,
        preview_of: None,
    }
}

/// A region whose tree is one tab group holding one panel of `kind`.
fn group_region(kind: ViewKind, size: u32, visibility: Visibility) -> RegionDesc {
    RegionDesc {
        nodes: vec![tabs(None, 0, 0)],
        root: Some(0),
        panels: vec![panel(kind, 0)],
        size,
        visibility,
    }
}

/// A hidden dock with no tree.
fn empty_dock(size: u32) -> RegionDesc {
    RegionDesc {
        nodes: Vec::new(),
        root: None,
        panels: Vec::new(),
        size,
        visibility: Visibility::Hidden,
    }
}

/// The workspace a new window starts with: the `classic` preset, loaded by
/// the core. `Err` only if the preset is not well formed, which
/// `layouts_tests` rules out.
pub(super) fn classic(profile: ProfileRef) -> Result<Layout, kyubi_core::layout::LoadError> {
    Layout::from_nested(&Preset::Classic.desc(), ViewKind::Start.key(), profile)
}

/// What the status line says when a layout ends an edit in a panel it leaves
/// behind.
pub(super) const EDIT_ENDED: &str = "The edit in the layout you left was cancelled";

/// What the status line says when a layout ends a message to several rooms
/// that was not sent yet; its text is still in the composer it came from.
pub(super) const ROOMS_DROPPED: &str =
    "Your message to several rooms was not sent: another layout was opened";

/// What the shell keeps of each timeline and thread panel of a workspace, by
/// panel number: its composer, with the draft in it, its selection, and what
/// it waits for.
#[derive(Default)]
pub(super) struct TimelineState {
    pub(super) composers: HashMap<u64, Entity<TextareaState>>,
    pub(super) ui: HashMap<u64, TimelineUi>,
    pub(super) threads: ThreadState,
}

impl TimelineState {
    /// Keeps the state of the `live` panels alone.
    pub(super) fn keep(&mut self, live: &[u64]) {
        self.composers.retain(|raw, _| live.contains(raw));
        self.ui.retain(|raw, _| live.contains(raw));
        self.threads.keep(live);
    }

    /// Whether panel `now` has nothing that waits for the user, so that
    /// another panel's state may take its place. If it has, each keeps its
    /// own. Both show their room's one draft (D412).
    fn is_free(&self, now: u64) -> bool {
        self.ui.get(&now).is_none_or(TimelineUi::is_idle) && self.threads.is_idle(now)
    }

    /// Takes the state of `left`'s panel `old` over to panel `now`, which
    /// shows the same room or thread and [is free](Self::is_free).
    fn carry(&mut self, left: &mut Self, old: u64, now: PanelId) {
        if let Some(composer) = left.composers.remove(&old) {
            self.composers.insert(now.raw(), composer);
        }
        if let Some(mut ui) = left.ui.remove(&old) {
            if let Some(pending) = &mut ui.send_confirm {
                pending.move_to(now);
            }
            self.ui.insert(now.raw(), ui);
        }
        self.threads.carry(&mut left.threads, old, now);
    }
}

impl Workspace {
    /// Replaces the workspace with `preset` as the core applies it (LT-37):
    /// the room being read is carried into the preset's first centre group.
    /// A refusal keeps the workspace and names the reason.
    pub(super) fn apply_preset(
        &mut self,
        preset: Preset,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // TODO (TODO.md, "The owner's answers to Q145 and Q195 in the core
        // and the shell"): `apply_layout_within` with the registry's rows,
        // once the shell interns profiles; the plain loader is the one
        // every other edit here still uses.
        match self.layout.apply_layout(&preset.desc()) {
            Ok(layout) => self.swap_layout(
                layout,
                TimelineState::default(),
                Err(Vec::new()),
                window,
                cx,
            ),
            Err(err) => {
                self.status = Some(format!("Refused: {err:?}").into());
                cx.notify();
            }
        }
    }

    /// Swaps in a loaded workspace, with the `state` its timelines had, and
    /// answers the one it replaced and the state of its timelines. Panels are
    /// numbered afresh by a load (LT-12), so no panel number of the old
    /// workspace means anything in it: what the shell keeps by panel number is
    /// dropped, except that the focused timeline's composer, selection, and
    /// open edit or deletion go to the panel the core carried it into, so its
    /// draft survives; one that has a draft of its own there keeps it. An edit
    /// in any other panel ends, which puts the draft it had put aside back: a
    /// workspace that is not shown never holds the text of an edit, which it
    /// could give back as a new message.
    pub(super) fn replace_layout(
        &mut self,
        layout: Layout,
        mut state: TimelineState,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> (Layout, TimelineState) {
        self.absorb_drafts(cx);
        // Each with the question about its file, which else would stay with
        // the workspace that is left.
        self.keep_review_dialogs(&[]);
        let old = self.layout.focused_panel();
        let read = self.layout.facts(old).filter(|_| {
            let kind = self.panel_kind(old);
            matches!(kind, PanelKind::Timeline(..) | PanelKind::Thread(..))
        });
        let now = layout.focused_panel();
        let carries = read.is_some() && layout.facts(now) == read && state.is_free(now.raw());
        let mut ended = false;
        for panel in self.edits.open() {
            if !carries || panel != old.raw() {
                self.end_edit(panel, window, cx);
                ended = true;
            }
        }
        let edits = self.edits.take(old.raw());
        let mut left = TimelineState {
            composers: std::mem::take(&mut self.composers),
            ui: std::mem::take(&mut self.timeline_ui),
            threads: self.threads.take_state(),
        };
        let nm_was_open = self.network_map_is_open();
        let replaced = std::mem::replace(&mut self.layout, layout);
        // A loaded workspace has no jump list yet. Focusing its focused group
        // again changes nothing else and records the room it shows, so that
        // back leads there (LT-35, D205).
        let focus = self.layout.focus();
        let _live = self.layout.focus_group(focus);
        let dropped = self.broadcasts.forget_panels();
        self.forget_panels(cx);
        let now = self.layout.focused_panel();
        if carries {
            state.carry(&mut left, old.raw(), now);
            self.edits.put(now, edits, cx);
        }
        self.composers = state.composers;
        self.timeline_ui = state.ui;
        self.threads.put_state(state.threads);
        self.layout_changed(cx);
        if !nm_was_open && self.network_map_is_open() {
            self.on_network_map_opened(cx);
        } else {
            if nm_was_open && !self.network_map_is_open() {
                self.network_map_closed();
            }
            self.sync_network_pulse_watch(cx);
        }
        self.status = if dropped {
            Some(StatusLine::failed(ROOMS_DROPPED))
        } else {
            ended.then(|| EDIT_ENDED.into())
        };
        self.notice = None;
        self.reconcile_composers(window, cx);
        self.sync_focus(window, cx);
        cx.notify();
        (replaced, left)
    }

    /// Drops the state kept by panel number for every panel, so that none
    /// of it attaches to a panel of a newly loaded workspace that reuses
    /// the number. State kept by context key or by account stays.
    fn forget_panels(&mut self, cx: &mut Context<'_, Self>) {
        let none: [u64; 0] = [];
        self.focus_handles.clear();
        self.composers.clear();
        self.timeline_ui.clear();
        self.edits.clear();
        self.drafts.forget_panels();
        self.completion.forget_panels();
        self.new_tabs.forget_panels();
        self.editors.clear();
        self.lists.forget_panels();
        self.readers.forget_panels();
        self.threads.forget_panels();
        self.members.forget_panels();
        self.sidebars.forget_panels();
        self.manage.forget_panels();
        self.topics.forget_panels();
        self.acting.keep(&none);
        self.deleting.keep(&none);
        self.knocking.keep(&none);
        self.share_history.keep(&none);
        self.file_facts.keep(&none);
        self.end_searches(|_| false);
        self.end_landing(cx);
        self.receipts.forget_panels();
        self.keep_pinned(&none);
        self.keep_reports(&none);
        self.keep_poll_dialogs(&none, cx);
        self.keep_button_forms(&none);
        self.text_dialogs.keep(&none);
        self.own_words_dialogs.keep(&none);
        self.keep_review_dialogs(&none);
        self.keep_paste(&[]);
        self.keep_manager(&none);
        self.keep_add_forms(&none);
        self.keep_removal(&none);
        self.keep_invites(&none);
        self.membership.forget_question();
        self.keep_create_join(&none);
        self.log.forget_panels();
        self.quiet.dialog = None;
        self.freeze_reports = None;
        // Its entries act on a row or a panel by number.
        self.menu = None;
        self.data_revision += 1;
        cx.notify();
    }
}
