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

use gpui::{Context, Window};
use kyubi_core::layout::{
    Axis, Layout, LayoutDesc, NodeDesc, NodeRef, PanelDesc, ProfileRef, Region, RegionDesc,
    Visibility, WEIGHT_TOTAL,
};

use super::send_as::PendingSend;
use super::{PanelKind, Workspace};
use crate::palette::Listing;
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

    /// The preset of a name.
    pub(crate) fn from_name(name: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.name() == name)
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

impl Workspace {
    /// `workspace::OpenLayout`: with a name, replaces the workspace with
    /// that preset; without one, lists the layouts in the palette.
    pub(super) fn open_layout(
        &mut self,
        name: Option<&str>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(name) = name else {
            self.open_palette_with(Some(LAYOUT_QUERY), Listing::Actions, window, cx);
            return;
        };
        // Named layouts are files that nothing reads yet (TODO.md,
        // Workspace, "Named layouts"), so a name that is no preset is
        // refused.
        let Some(preset) = Preset::from_name(name) else {
            self.status = Some("Refused: no layout has that name".into());
            cx.notify();
            return;
        };
        self.apply_preset(preset, window, cx);
    }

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
            Ok(layout) => self.replace_layout(layout, window, cx),
            Err(err) => {
                self.status = Some(format!("Refused: {err:?}").into());
                cx.notify();
            }
        }
    }

    /// Swaps in a loaded workspace. Its panels are numbered afresh (LT-12),
    /// so no panel number of the old workspace means anything in it: the
    /// state the shell keeps by panel number is dropped, except that the
    /// focused timeline's composer, selection, and open edit or deletion go
    /// to the panel the core carried it into, so its draft survives.
    pub(super) fn replace_layout(
        &mut self,
        layout: Layout,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let old = self.layout.focused_panel();
        let carried = match self.panel_kind(old) {
            PanelKind::Timeline(..) => self.layout.facts(old).map(|facts| {
                (
                    facts,
                    self.composers.remove(&old.raw()),
                    self.timeline_ui.remove(&old.raw()),
                    self.edits.take(old.raw()),
                )
            }),
            _ => None,
        };
        self.layout = layout;
        // A loaded workspace has no jump list yet. Focusing its focused group
        // again changes nothing else and records the room it shows, so that
        // back leads there (LT-35, D205).
        let focus = self.layout.focus();
        let _live = self.layout.focus_group(focus);
        self.forget_panels(cx);
        let now = self.layout.focused_panel();
        if let Some((facts, composer, ui, edits)) = carried
            && self.layout.facts(now) == Some(facts)
        {
            if let Some(composer) = composer {
                self.composers.insert(now.raw(), composer);
            }
            if let Some(mut ui) = ui {
                if let Some(PendingSend::Change { at, .. }) = &mut ui.send_confirm {
                    at.panel = now;
                }
                self.timeline_ui.insert(now.raw(), ui);
            }
            self.edits.put(now, edits, cx);
        }
        self.layout_changed(cx);
        self.status = None;
        self.notice = None;
        self.reconcile_composers(window, cx);
        self.sync_focus(window, cx);
        cx.notify();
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
        self.new_tabs.forget_panels();
        self.editors.clear();
        self.lists.forget_panels();
        self.threads.forget_panels();
        self.members.forget_panels();
        self.manage.forget_panels();
        self.end_searches(|_| false);
        self.receipts.forget_panels();
        self.keep_pinned(&none);
        self.keep_reports(&none);
        self.keep_poll_dialogs(&none);
        self.text_dialogs.keep(&none);
        self.keep_review_dialogs(&none);
        self.keep_manager(&none);
        self.keep_add_forms(&none);
        self.keep_removal(&none);
        self.data_revision += 1;
        cx.notify();
    }
}

/// The palette query that `workspace::OpenLayout` without a name opens the
/// palette with: it lists the layouts first.
const LAYOUT_QUERY: &str = "workspace::OpenLayout";
