// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The event panel
//! ([D68](../../../../docs/architecture.md#decision-records)): an event a
//! timeline panel has not loaded, shown with its context in a panel of its
//! own, so the timeline keeps its live tail and its context.
//!
//! `timeline::GoToPinned` on a pinned-events entry, and the "in thread"
//! link (`timeline::SelectThreadRoot`), select the event among the
//! timeline's rows when it is loaded; when it is not they open an event
//! panel from the timeline panel with the layout core's
//! `open(from, facts, OpenKind::Target)` (D8, D17), which places it. The
//! panel's context is its own, interned like a thread's, and its key is
//! also the number the account's actor knows the focused timeline by
//! (`kyubi_matrix::account::focused`). The panel names its event by what
//! the timeline held, a pinned entry or a thread, never by an event ID.
//!
//! The panel is read-only: it draws the rows the actor sends with the
//! focused event selected, and has no composer, no row actions and no
//! read receipts (`receipts.rs` reports only timeline and thread panels).
//! Closing it closes the actor's timeline at the next reconcile.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::layout::{
    AcctRef, ContextKey, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole,
};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::focused::{FocusCommand, FocusEvent, FocusTarget};
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, SendState, TimelineRow};

use super::{PanelKind, Workspace};
use crate::snapshot::{ModelSnap, RowSnap};

/// The view name of the event panel, for its accessibility IDs and key
/// context.
pub(super) const EVENT_VIEW: &str = "event";

/// Where an event panel's timeline stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Loading {
    /// Asked for, nothing back yet.
    Asked,
    /// Rows arrived.
    Shown,
    /// The actor could not open it.
    Failed,
}

impl Loading {
    fn name(self) -> &'static str {
        match self {
            Self::Asked => "loading",
            Self::Shown => "shown",
            Self::Failed => "failed",
        }
    }
}

/// One event panel's context and what the actor sent for it.
struct FocusedPanel {
    account: usize,
    room: RoomKey,
    target: FocusTarget,
    rows: Vec<TimelineRow>,
    /// The focused event's row, once loaded.
    at: Option<RowKey>,
    loading: Loading,
}

/// The workspace's event panels, by their context key, which is also the
/// actor's number for the focused timeline.
#[derive(Default)]
pub(super) struct FocusedUi {
    contexts: HashMap<u64, FocusedPanel>,
}

impl FocusedUi {
    /// What a context key names, if it is an event panel's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.contexts
            .get(&context)
            .map(|f| PanelKind::Event(f.account, f.room, context))
    }

    /// Takes an actor's focus event for account `index`.
    pub(super) fn apply(&mut self, index: usize, event: FocusEvent) {
        match event {
            FocusEvent::Rows {
                focus,
                rows,
                target,
            } => {
                if let Some(panel) = self.contexts.get_mut(&focus)
                    && panel.account == index
                {
                    panel.rows = rows;
                    panel.at = target;
                    panel.loading = Loading::Shown;
                }
            }
            FocusEvent::Failed { focus } => {
                if let Some(panel) = self.contexts.get_mut(&focus)
                    && panel.account == index
                {
                    panel.loading = Loading::Failed;
                }
            }
        }
    }
}

/// What a row says in the event panel.
fn row_text(row: &TimelineRow) -> String {
    match &row.content {
        RowContent::Message { body } => body.clone(),
        RowContent::Undecryptable => super::row_actions::UNDECRYPTABLE_TEXT.to_owned(),
        _ => "An event this panel does not draw".to_owned(),
    }
}

impl Workspace {
    /// Opens an event panel on `target` of (`account`, `room`) from the
    /// timeline panel `from`, where the layout core's open rules place it
    /// (D8, D17, D68), and asks the account's actor, and no other (D11),
    /// for the focused timeline. A target an event panel shows already is
    /// focused there and not asked for again, unless it failed.
    pub(super) fn open_focused(
        &mut self,
        from: PanelId,
        account: usize,
        room: RoomKey,
        target: FocusTarget,
        window: &mut Window,
        cx: &mut gpui::Context<'_, Self>,
    ) {
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let existing = self
            .focused
            .contexts
            .iter()
            .find(|(_, f)| f.account == account && f.room == room && f.target == target)
            .map(|(key, f)| (*key, f.loading));
        let (key, ask) = if let Some((key, loading)) = existing {
            (key, loading == Loading::Failed)
        } else {
            let key = self.next_context;
            self.next_context += 1;
            self.focused.contexts.insert(
                key,
                FocusedPanel {
                    account,
                    room,
                    target,
                    rows: Vec::new(),
                    at: None,
                    loading: Loading::Asked,
                },
            );
            (key, true)
        };
        let facts = PanelFacts {
            context: ContextKey::new(key),
            role: PanelRole::Timeline,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        if ask && let Some(model) = self.accounts.get(account) {
            if let Some(panel) = self.focused.contexts.get_mut(&key) {
                panel.loading = Loading::Asked;
            }
            let sent = model.handle.command(Command::Focus(FocusCommand::Open {
                room,
                target,
                focus: key,
            }));
            if sent.is_err() {
                self.status = Some("Refused: the account has stopped".into());
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Forgets the event panels no panel shows any more, and has their
    /// accounts' actors close the focused timelines.
    pub(super) fn reconcile_focused(&mut self) {
        let shown: Vec<u64> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| self.layout.facts(p).map(|f| f.context.raw()))
            .collect();
        let closed: Vec<(u64, usize)> = self
            .focused
            .contexts
            .iter()
            .filter(|(key, _)| !shown.contains(key))
            .map(|(key, f)| (*key, f.account))
            .collect();
        for (key, account) in closed {
            self.focused.contexts.remove(&key);
            if let Some(model) = self.accounts.get(account) {
                let _sent = model
                    .handle
                    .command(Command::Focus(FocusCommand::Close { focus: key }));
            }
        }
    }

    /// An event panel's tab title.
    pub(super) fn focused_title(&self, account: usize, room: RoomKey) -> String {
        self.accounts.get(account).map_or_else(
            || "Event".to_owned(),
            |a| format!("Event in {} - {}", a.room_name(room), a.label),
        )
    }

    /// Draws an event panel: its state, then its rows with the focused
    /// event selected.
    pub(super) fn render_focused(&self, panel: PanelId, focus: u64) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let Some(focused) = self.focused.contexts.get(&focus) else {
            return div().into_any_element();
        };
        let state = match focused.loading {
            Loading::Asked => Some("Loading the event and its context"),
            Loading::Failed => Some("The event could not be loaded"),
            Loading::Shown if focused.at.is_none() => Some("The event is not among the rows"),
            Loading::Shown => None,
        };
        let rows = focused.rows.iter().map(|row| {
            let key = row.key.0;
            let selected = focused.at == Some(row.key);
            let text = row_text(row);
            let label = format!("{}: {text}", row.sender_name);
            div()
                .id(SharedString::from(format!("event-{p}-row-{key}")))
                .role(Role::ListItem)
                .aria_label(label)
                .aria_selected(selected)
                .accessibility_id(format!("kyubi.panel.{EVENT_VIEW}.{p}.row.{key}"))
                .px_1()
                .rounded_sm()
                .when(selected, |d| d.bg(t.accent_bg).text_color(t.fg))
                .child(
                    div()
                        .text_sm()
                        .text_color(t.muted)
                        .child(row.sender_name.clone()),
                )
                .child(text)
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .flex_grow(1.)
            .min_h_0()
            .when_some(state, |d, state| {
                d.child(
                    div()
                        .id(SharedString::from(format!("event-{p}-state")))
                        .role(Role::Status)
                        .aria_label(state)
                        .accessibility_id(format!("kyubi.panel.{EVENT_VIEW}.{p}.state"))
                        .text_sm()
                        .text_color(t.muted)
                        .child(state),
                )
            })
            .child(
                div()
                    .id(SharedString::from(format!("event-{p}-rows")))
                    .role(Role::List)
                    .aria_label("The event and its context")
                    .accessibility_id(format!("kyubi.panel.{EVENT_VIEW}.{p}.rows"))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_grow(1.)
                    .overflow_hidden()
                    .children(rows),
            )
            .into_any_element()
    }

    /// An event panel's view model.
    pub(super) fn focused_model(&self, focus: u64) -> Option<ModelSnap> {
        let focused = self.focused.contexts.get(&focus)?;
        let model = self.accounts.get(focused.account)?;
        let rows = focused
            .rows
            .iter()
            .map(|r| RowSnap {
                key: r.key.0,
                sender: r.sender.map(|s| s.0),
                own: r.own,
                state: match r.send_state {
                    SendState::Remote => "remote",
                    SendState::Sending => "sending",
                    SendState::Sent => "sent",
                    SendState::Failed(_) => "failed",
                },
                failure: match r.send_state {
                    SendState::Failed(failure) => Some(failure.name()),
                    _ => None,
                },
                text: match &r.content {
                    RowContent::Message { body } => Some(body.clone()),
                    _ => None,
                },
                undecryptable: r.content == RowContent::Undecryptable,
                pinned: r.pinned,
                pool: None,
                thread: None,
            })
            .collect();
        Some(ModelSnap::Event {
            account: focused.account + 1,
            account_label: model.label.clone(),
            room: focused.room.0,
            room_name: model.room_name(focused.room),
            opened_from: match focused.target {
                FocusTarget::Pinned(_) => "pinned",
                FocusTarget::Thread(_) => "thread",
                FocusTarget::Link(_) => "link",
            },
            state: focused.loading.name(),
            rows,
            target: focused.at.map(|k| k.0),
        })
    }

    /// Shows `rows` as event panel `focus`'s, with `at` the focused event,
    /// as the actor would send them.
    #[cfg(test)]
    pub(super) fn show_focused_rows(
        &mut self,
        focus: u64,
        account: usize,
        rows: Vec<TimelineRow>,
        at: Option<RowKey>,
    ) {
        self.focused.apply(
            account,
            FocusEvent::Rows {
                focus,
                rows,
                target: at,
            },
        );
    }
}
