// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The source panel
//! ([features-and-mscs.md, The generic fallback and view source](../../../../docs/features-and-mscs.md#the-generic-fallback-and-view-source)):
//! a timeline row's original JSON, its latest edit's JSON if any, and how
//! it was encrypted, read-only, in a panel of its own.
//!
//! `timeline::ViewSource` (`g s`) on a timeline panel opens the selected
//! row's source panel with the layout core's `open(from, facts,
//! OpenKind::Target)` (D8, D17), which places it, or focuses the one that
//! is open. The panel's context is its own, interned for (account, room,
//! row). It shows the row as the account's mirror of the room's timeline
//! holds it, and once the mirror no longer holds the row (the room's last
//! timeline panel closed, or a rebuilt timeline has no row for its event)
//! the source it took when it opened. A rebuild gives the rows new keys,
//! and the panel moves to the row that stands for its event (`carry`). `timeline::CopySource` (`g c`, or the panel's
//! button) copies it, from the source panel or, on a timeline panel, the
//! selected row's.
//!
//! The JSON holds Matrix identifiers, so it is drawn as text with no role
//! or label: the accessibility tree, the snapshot and the logs never hold
//! it. The snapshot says which row it is, by its interned key, and how it
//! was encrypted. A source longer than the panel scrolls: by a line with
//! `source::ScrollDown` and `source::ScrollUp` (`j` and `k`, `down` and
//! `up`), and to its start or end with `source::ScrollToTop` and
//! `source::ScrollToBottom` (`g g` and `home`, `shift-g` and `end`). Each
//! panel keeps its own scroll position; the step is pixel arithmetic
//! clamped to what the panel drew (EX-1). The paging keys are not bound
//! here, as on a timeline ([Q272](../../../../docs/open-questions.md#for-the-user)).

use std::collections::HashMap;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, point,
    px,
};
use kyubi_core::layout::{AcctRef, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelRole};
use kyubi_matrix::account::rows::{RoomKey, RowKey, RowSource, Shield, TimelineRow};

use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::accounts::Reader;
use crate::clipboard;
use crate::snapshot::ModelSnap;

/// The source panel's view name, in snapshots and accessibility IDs.
pub(super) const SOURCE_VIEW: &str = "source";

/// The source panel's key context.
pub(super) const SOURCE_CONTEXT: &str = "EventSource";

/// The source panel's scrolling actions (D25).
pub mod actions {
    gpui::actions!(
        source,
        [
            /// Scroll the focused source panel down by a line.
            ScrollDown,
            /// Scroll the focused source panel up by a line.
            ScrollUp,
            /// Scroll the focused source panel to its start.
            ScrollToTop,
            /// Scroll the focused source panel to its end.
            ScrollToBottom,
        ]
    );
}

/// How a source panel is scrolled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scroll {
    /// A line down.
    Down,
    /// A line up.
    Up,
    /// To the start.
    Top,
    /// To the end.
    Bottom,
}

/// What a source panel shows: a row of (account, room).
struct Shown {
    account: usize,
    room: RoomKey,
    row: RowKey,
    /// The row's source as the panel took it when it opened, for when the
    /// account's mirror no longer holds the row.
    taken: Option<Arc<RowSource>>,
}

/// The workspace's source panels, by their context key.
#[derive(Default)]
pub(super) struct SourceUi {
    contexts: HashMap<u64, Shown>,
    /// Each open source panel's scroll position, by (panel, context key):
    /// a panel number a loaded workspace gives another source starts at
    /// the top.
    scrolls: HashMap<(u64, u64), ScrollHandle>,
}

impl SourceUi {
    /// What a context key names, if it is a source panel's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.contexts
            .get(&context)
            .map(|s| PanelKind::Source(s.account, s.room, context))
    }

    /// Moves the source panels that show a row of (`account`, `room`) to
    /// the row that now stands for its event, where `carried` names one
    /// (by the old key, the new): a timeline built again gives its rows new
    /// keys. A panel whose row has none keeps the source it took.
    pub(super) fn carry(&mut self, account: usize, room: RoomKey, carried: &HashMap<u64, u64>) {
        for shown in self.contexts.values_mut() {
            if shown.account == account
                && shown.room == room
                && let Some(to) = carried.get(&shown.row.0)
            {
                shown.row = RowKey(*to);
            }
        }
    }

    /// The scroll position of source panel `panel` of context `context`,
    /// once the panel was reconciled.
    pub(super) fn scroll_of(&self, panel: u64, context: u64) -> Option<&ScrollHandle> {
        self.scrolls.get(&(panel, context))
    }

    /// Drops what the source panels of a removed account took: they then
    /// show that the account holds no source.
    pub(super) fn forget_account(&mut self, account: usize) {
        for shown in self.contexts.values_mut() {
            if shown.account == account {
                shown.taken = None;
            }
        }
    }
}

/// A JSON text, indented when it parses.
fn pretty(json: &str) -> String {
    serde_json::from_str::<serde_json::Value>(json)
        .and_then(|v| serde_json::to_string_pretty(&v))
        .unwrap_or_else(|_| json.to_owned())
}

/// The source text the panel shows and copies: the original event's JSON
/// and the latest edit's, if any.
pub(super) fn source_text(source: &RowSource) -> String {
    let mut text = match source.original.as_deref() {
        Some(json) => pretty(json),
        None => "(a local echo: the server has not sent the event back yet)".to_owned(),
    };
    if let Some(edit) = source.latest_edit.as_deref() {
        text.push_str("\n\nLatest edit:\n");
        text.push_str(&pretty(edit));
    }
    text
}

/// How a row was encrypted, as the panel says it.
fn encryption_text(source: &RowSource) -> String {
    let shield = match source.shield {
        Shield::None => "no shield".to_owned(),
        Shield::Grey(code) => format!("grey shield: {code}"),
        Shield::Red(code) => format!("red shield: {code}"),
    };
    let sent = if source.encrypted {
        "Encrypted"
    } else {
        "Not encrypted"
    };
    format!("{sent}, {shield}")
}

/// What a source panel says when it holds no source for its row.
const NOT_HELD: &str = "This row's source is not held by this account";

impl Workspace {
    /// The context key of the source panel of (account, room, row),
    /// interned on first use; `taken` replaces what it took before.
    fn source_context(
        &mut self,
        (account, room, row): (usize, RoomKey, RowKey),
        taken: Option<Arc<RowSource>>,
    ) -> ContextKey {
        if let Some((key, shown)) = self
            .source
            .contexts
            .iter_mut()
            .find(|(_, s)| (s.account, s.room, s.row) == (account, room, row))
        {
            shown.taken = taken;
            return ContextKey::new(*key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.source.contexts.insert(
            key,
            Shown {
                account,
                room,
                row,
                taken,
            },
        );
        ContextKey::new(key)
    }

    /// Row `row` of (`account`, `room`) as the account's mirror holds it,
    /// if it holds the row.
    fn mirrored_row(&self, account: usize, room: RoomKey, row: RowKey) -> Option<&TimelineRow> {
        self.accounts
            .get(account)?
            .timelines
            .get(&room)?
            .iter()
            .find(|r| r.key == row)
    }

    /// What source panel `context` shows: its row's source as the
    /// account's mirror holds it, or else what the panel took when it
    /// opened.
    fn shown_source(&self, context: u64) -> Option<Arc<RowSource>> {
        let shown = self.source.contexts.get(&context)?;
        if self
            .accounts
            .get(shown.account)
            .is_none_or(|model| model.removed)
        {
            return None;
        }
        match self.mirrored_row(shown.account, shown.room, shown.row) {
            Some(row) => row.source.clone(),
            None => shown.taken.clone(),
        }
    }

    /// Gives each open source panel a scroll position and drops those of
    /// the panels that closed.
    pub(super) fn reconcile_source(&mut self) {
        let open: Vec<(u64, u64)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Source(_, _, context) => Some((p.raw(), context)),
                _ => None,
            })
            .collect();
        self.source.scrolls.retain(|key, _| open.contains(key));
        for key in open {
            self.source.scrolls.entry(key).or_default();
        }
    }

    /// `source::ScrollDown`, `ScrollUp`, `ScrollToTop` and
    /// `ScrollToBottom`: scrolls the focused source panel by a line of the
    /// window's text, or to its start or end, within what it drew last.
    pub(super) fn scroll_source(
        &mut self,
        by: Scroll,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let PanelKind::Source(_, _, context) = self.panel_kind(panel) else {
            self.refuse("Refused: the focused panel shows no source", cx);
            return;
        };
        let Some(handle) = self.source.scroll_of(panel.raw(), context) else {
            return;
        };
        // The offset is how far the text is moved up, as a negative
        // number, down to the negative of the furthest it can move.
        let end = -handle.max_offset().y;
        let now = handle.offset();
        let y = match by {
            Scroll::Down => now.y - window.line_height(),
            Scroll::Up => now.y + window.line_height(),
            Scroll::Top => px(0.),
            Scroll::Bottom => end,
        };
        handle.set_offset(point(now.x, y.clamp(end.min(px(0.)), px(0.))));
        self.status = None;
        cx.notify();
    }

    /// `timeline::ViewSource`: opens the source panel of the focused
    /// timeline panel's selected row where the layout core's open rules
    /// place it, or focuses the one that is open.
    pub(super) fn view_source(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let from = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(from) else {
            self.refuse("Refused: view the source from a room's timeline", cx);
            return;
        };
        let Some(row) = self.timeline_ui.get(&from.raw()).and_then(|u| u.selected) else {
            self.refuse("Refused: no row selected", cx);
            return;
        };
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let taken = self
            .mirrored_row(account, room, row)
            .and_then(|r| r.source.clone());
        let context = self.source_context((account, room, row), taken);
        let facts = PanelFacts {
            context,
            role: PanelRole::Other,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        self.status = None;
        self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
    }

    /// `timeline::CopySource`: copies the focused source panel's source,
    /// or on a timeline panel its selected row's, to the clipboard.
    pub(super) fn copy_source(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let source = match self.panel_kind(panel) {
            PanelKind::Source(_, _, context) => self.shown_source(context),
            PanelKind::Timeline(account, room) => self
                .timeline_ui
                .get(&panel.raw())
                .and_then(|u| u.selected)
                .and_then(|row| self.mirrored_row(account, room, row))
                .and_then(|r| r.source.clone()),
            _ => None,
        };
        let Some(source) = source else {
            self.refuse("Refused: no source to copy", cx);
            return;
        };
        self.status = Some(StatusLine::copied(
            "Source",
            clipboard::copy(&source_text(&source), cx),
        ));
        cx.notify();
    }

    /// The tab title and accessible label of a source panel of (`account`,
    /// `room`).
    pub(super) fn source_title(&self, reader: Reader, account: usize, room: RoomKey) -> String {
        self.accounts.get(account).map_or_else(
            || "Source".to_owned(),
            |a| format!("Source in {} - {}", a.room_name(room), a.name(reader)),
        )
    }

    /// A source panel's view model: which row it shows and how it was
    /// encrypted, never the JSON.
    pub(super) fn source_model(&self, context: u64) -> Option<ModelSnap> {
        let shown = self.source.contexts.get(&context)?;
        let model = self.accounts.get(shown.account)?;
        let source = self.shown_source(context);
        let (shield, shield_code) = match source.as_deref().map(|s| s.shield) {
            None | Some(Shield::None) => ("none", None),
            Some(Shield::Grey(code)) => ("grey", Some(code)),
            Some(Shield::Red(code)) => ("red", Some(code)),
        };
        Some(ModelSnap::Source {
            account: shown.account + 1,
            account_label: model.label.clone(),
            room: shown.room.0,
            room_name: model.room_name(shown.room),
            row: shown.row.0,
            held: source.is_some(),
            loaded: self
                .mirrored_row(shown.account, shown.room, shown.row)
                .is_some(),
            local_echo: source.as_deref().is_some_and(|s| s.original.is_none()),
            edited: source.as_deref().is_some_and(|s| s.latest_edit.is_some()),
            encrypted: source.as_deref().is_some_and(|s| s.encrypted),
            shield,
            shield_code,
        })
    }

    /// Draws source panel `p` of context `context`: how the row was
    /// encrypted, its JSON as text that carries no role or label, and the
    /// copy button.
    pub(super) fn render_source_panel(&self, p: u64, context: u64) -> AnyElement {
        let t = &self.tokens;
        let (encryption, text) = match self.shown_source(context).as_deref() {
            Some(source) => (encryption_text(source), source_text(source)),
            None => (NOT_HELD.to_owned(), String::new()),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .gap_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                div()
                    .id(SharedString::from(format!("source-encryption-{p}")))
                    .role(Role::Paragraph)
                    .aria_label(encryption.clone())
                    .accessibility_id(format!("kyubi.panel.{SOURCE_VIEW}.{p}.encryption"))
                    .text_color(t.text_muted)
                    .child(encryption),
            )
            .child(
                div()
                    .id(SharedString::from(format!("source-copy-{p}")))
                    .role(Role::Button)
                    .aria_label("Copy source")
                    .when_some(
                        self.frame_keys.copy_source(p),
                        gpui::StatefulInteractiveElement::aria_keyshortcuts,
                    )
                    .on_a11y_action(gpui::AccessibleAction::Click, |_, window, cx| {
                        window.dispatch_action(Box::new(crate::accounts::CopySource), cx);
                    })
                    .cursor_pointer()
                    .text_color(t.accent)
                    .pressable(
                        format!("kyubi.panel.{SOURCE_VIEW}.{p}.copy"),
                        |_, window, cx| {
                            window.dispatch_action(Box::new(crate::accounts::CopySource), cx);
                        },
                    )
                    .child("g c: copy source"),
            )
            // The JSON itself: text with no role or label, so neither the
            // accessibility tree nor a snapshot holds it, in a column that
            // scrolls by key.
            .when(!text.is_empty(), |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("source-json-{p}")))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .when_some(self.source.scroll_of(p, context), |d, handle| {
                            d.track_scroll(handle)
                        })
                        .text_sm()
                        .child(text),
                )
            })
            .into_any_element()
    }
}
