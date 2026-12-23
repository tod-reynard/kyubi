// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pinned events in a timeline panel
//! ([features-and-mscs.md, Pinned events](../../../../docs/features-and-mscs.md#pinned-events);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#timelineevent)).
//!
//! The pinned-events list is a part of the timeline panel above its rows,
//! like the view-source part below them: `timeline::ShowPinned` shows or
//! hides it, and `timeline::NextPinned` and `PrevPinned` move its selection.
//! It is offered where the pins module is active for the panel's account
//! as a whole, by the core's account-level resolution, so it opens for
//! anyone who can read the room. The actor streams the list
//! (`kyubi_matrix::account::pins`).
//!
//! `pins::Pin` and `pins::Unpin` are the module's actions; their handlers,
//! installed only where the core resolves the module active for the room
//! (the user may send `m.room.pinned_events`, GT-6), hand
//! `HostRequest::PinSelected` and `UnpinSelected` to [`Workspace::pin_request`].
//! Unpin takes the list's selected entry while the list is shown with one,
//! else the timeline's selected row; pin takes the timeline's selected row.
//!
//! A pinned event's row carries the mark (`TimelineRow::pinned`, from the
//! room's pinned events), shown and read as "pinned". `timeline::GoToPinned`
//! (`g p`) selects the list's selected entry in the timeline's rows, which
//! the actor finds by its event (`PinCommand::Locate`); an event the
//! timeline has not loaded opens in an event panel beside it
//! (`focused.rs`, D68), and the timeline keeps its place.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, div,
};
use kyubi_core::navigator::Step;
use kyubi_feature_api::host::HostError;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::focused::FocusTarget;

use kyubi_matrix::account::pins::{PinChange, PinCommand, PinEvent, locate_reply, pin_reply};
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, TimelineRow};

use super::page_turns::AskedBy;
use super::row_actions::Act;
use super::staged::InPlace as _;
use super::{PanelKind, Workspace, move_in};
use crate::a11y::Pressable as _;
use crate::live_region;
use crate::snapshot::{PinnedEntrySnap, PinnedSnap};
use crate::theme::scaled;

/// The ID of the module whose resolution enables the list and the actions.
const MODULE: &str = "pins";

/// The list's actions: core timeline actions, offered where the module is
/// active for the panel's account.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    gpui::actions!(
        timeline,
        [
            /// Show or hide the room's pinned events above the timeline.
            ShowPinned,
            /// Select the next pinned event of the shown list.
            NextPinned,
            /// Select the previous pinned event of the shown list.
            PrevPinned,
            /// Select the shown list's selected pinned event in the
            /// timeline.
            GoToPinned,
        ]
    );

    /// Select an entry of the focused timeline's shown pinned-events list
    /// by its row's interned key, as in its `.pinned.entry.<k>` ID. What
    /// selecting an entry through the accessibility tree does.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = timeline)]
    pub struct SelectPinned {
        /// The entry's interned row key.
        pub entry: u64,
    }
}

/// One panel's shown list.
struct PinnedPanel {
    account: usize,
    room: RoomKey,
    selected: Option<RowKey>,
}

/// The shown pinned-events lists and their rows.
#[derive(Default)]
pub(super) struct PinsUi {
    /// The panels that show their room's list, by `PanelId`.
    panels: HashMap<u64, PinnedPanel>,
    /// The rows of each (account, room) list the actor streams.
    lists: HashMap<(usize, RoomKey), Vec<TimelineRow>>,
}

impl PinsUi {
    /// Takes a pins event from account `account`'s actor.
    pub(super) fn apply(&mut self, account: usize, event: PinEvent) {
        match event {
            PinEvent::List { room, rows } => {
                // A list no panel shows any more is not kept.
                if self
                    .panels
                    .values()
                    .any(|p| p.account == account && p.room == room)
                {
                    self.lists.insert((account, room), rows);
                }
            }
        }
    }

    fn rows(&self, account: usize, room: RoomKey) -> &[TimelineRow] {
        self.lists.get(&(account, room)).map_or(&[], Vec::as_slice)
    }
}

/// A pinned entry's label: who wrote it, and what it shows.
fn entry_label(row: &TimelineRow) -> String {
    format!(
        "{}, {}",
        crate::accounts::sender_label(row),
        entry_text(row)
    )
}

/// What a pinned row shows, as one line.
fn entry_text(row: &TimelineRow) -> String {
    match &row.content {
        RowContent::Message { body } => super::rich_rows::plain_body(row, body),
        RowContent::Undecryptable => super::row_actions::undecryptable_text(row),
        _ => "An event kyubi does not show here".to_owned(),
    }
}

impl Workspace {
    /// Whether the pins module is active for account `account` as a whole.
    fn pins_active(&self, account: usize) -> bool {
        self.features.account_active(account, MODULE) == Some(true)
    }

    /// Whether `timeline::ShowPinned` shows or hides the focused timeline's
    /// list.
    pub(super) fn pins_offered(&self) -> bool {
        let panel = self.layout.focused_panel();
        self.pins.panels.contains_key(&panel.raw())
            || matches!(self.panel_kind(panel),
                PanelKind::Timeline(account, _) if self.pins_active(account))
    }

    /// Whether the focused panel's list is shown with entries to select.
    pub(super) fn pins_listed(&self) -> bool {
        let shown = self.pins.panels.get(&self.layout.focused_panel().raw());
        shown.is_some_and(|s| !self.pins.rows(s.account, s.room).is_empty())
    }

    /// Whether an entry of the focused panel's list is selected.
    pub(super) fn pin_selected(&self) -> bool {
        let shown = self.pins.panels.get(&self.layout.focused_panel().raw());
        shown.is_some_and(|s| s.selected.is_some())
    }

    /// Shows or hides the focused timeline panel's pinned-events list.
    pub(super) fn toggle_pinned(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            self.status = Some("Refused: pinned events show in a timeline".into());
            cx.notify();
            return;
        };
        if self.pins.panels.remove(&panel.raw()).is_none() {
            if !self.pins_active(account) {
                self.status = Some("Refused: pinned events are off for this account".into());
                cx.notify();
                return;
            }
            self.pins.panels.insert(
                panel.raw(),
                PinnedPanel {
                    account,
                    room,
                    selected: None,
                },
            );
            if let Some(model) = self.accounts.get(account) {
                let _sent = model
                    .handle
                    .command(Command::Pins(PinCommand::OpenList { room }));
            }
        } else {
            self.close_unshown_lists();
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Moves the selection of the focused panel's shown list, where the
    /// core says (NV-1 to NV-5).
    pub(super) fn step_pinned(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let Some(shown) = self.pins.panels.get(&panel) else {
            return;
        };
        let keys: Vec<RowKey> = self
            .pins
            .rows(shown.account, shown.room)
            .iter()
            .map(|r| r.key)
            .collect();
        let at = shown
            .selected
            .and_then(|s| keys.iter().position(|k| *k == s));
        let next = move_in(at, keys.len(), step).and_then(|i| keys.get(i).copied());
        if let Some(shown) = self.pins.panels.get_mut(&panel) {
            shown.selected = next;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `timeline::SelectPinned`: selects entry `entry` of the focused
    /// panel's shown list, if it lists one, as `]` and `[` move the
    /// selection.
    pub(super) fn select_pinned(&mut self, entry: u64, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let listed = self.pins.panels.get(&panel).is_some_and(|shown| {
            self.pins
                .rows(shown.account, shown.room)
                .iter()
                .any(|r| r.key.0 == entry)
        });
        match self.pins.panels.get_mut(&panel) {
            Some(shown) if listed => {
                shown.selected = Some(RowKey(entry));
                self.status = None;
            }
            _ => self.status = Some("Refused: the pinned events list no such entry".into()),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `timeline::GoToPinned`: selects, among the focused timeline's rows,
    /// the event of its shown list's selected entry. The actor says which
    /// row shows it; one the timeline has not loaded opens in an event
    /// panel from the timeline (D68), and the timeline's selection stays.
    pub(super) fn go_to_pinned(&mut self, window: &mut gpui::Window, cx: &mut Context<'_, Self>) {
        let from = self.layout.focused_panel();
        let panel = from.raw();
        let Some(shown) = self.pins.panels.get(&panel) else {
            self.status = Some("Refused: show the pinned events first (space o p)".into());
            cx.notify();
            return;
        };
        let Some(entry) = shown.selected else {
            self.status = Some("Refused: nothing is selected".into());
            cx.notify();
            return;
        };
        let (account, room) = (shown.account, shown.room);
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (done, answer) = locate_reply();
        if model
            .handle
            .command(Command::Pins(PinCommand::Locate { room, entry, done }))
            .is_err()
        {
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        let at = self.panel_at(from);
        cx.spawn_in(window, async move |this, cx| {
            let found = answer.await.ok().flatten();
            let _updated = this.in_place(cx, |this, window, cx| {
                if !this.still_shows(at, cx) {
                    return;
                }
                if let Some(row) = found {
                    // Selected where the core finds its row, and scrolled
                    // into view wherever it stands in the list.
                    this.status = if this.select_key(from, row, AskedBy::Later, cx) {
                        None
                    } else {
                        Some("Refused: the timeline lists no such row".into())
                    };
                } else {
                    let target = FocusTarget::Pinned(entry);
                    this.open_focused(from, account, room, target, window, cx);
                }

                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows `rows` as panel `panel`'s pinned-events list of (`account`,
    /// `room`), with `selected` selected, as the actor's list would.
    #[cfg(test)]
    pub(super) fn show_pinned_list(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        rows: Vec<TimelineRow>,
        selected: Option<RowKey>,
    ) {
        self.pins.panels.insert(
            panel,
            PinnedPanel {
                account,
                room,
                selected,
            },
        );
        self.pins.lists.insert((account, room), rows);
    }

    /// Forgets the lists of panels that are gone, and closes in the actor
    /// every list no panel shows. `live` lists the open panels' raw IDs.
    pub(super) fn keep_pinned(&mut self, live: &[u64]) {
        let before = self.pins.panels.len();
        self.pins.panels.retain(|raw, _| live.contains(raw));
        if self.pins.panels.len() != before {
            self.close_unshown_lists();
        }
    }

    fn close_unshown_lists(&mut self) {
        let shown: Vec<(usize, RoomKey)> = self
            .pins
            .panels
            .values()
            .map(|p| (p.account, p.room))
            .collect();
        let gone: Vec<(usize, RoomKey)> = self
            .pins
            .lists
            .keys()
            .filter(|k| !shown.contains(k))
            .copied()
            .collect();
        for (account, room) in gone {
            self.pins.lists.remove(&(account, room));
            if let Some(model) = self.accounts.get(account) {
                let _sent = model
                    .handle
                    .command(Command::Pins(PinCommand::CloseList { room }));
            }
        }
    }

    /// Carries out `pins::Pin` (`pin`) or `pins::Unpin` for `panel`, a
    /// timeline of `room` through account `account`.
    pub(super) fn pin_request(
        &mut self,
        pin: bool,
        panel: u64,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let listed = if pin {
            None
        } else {
            self.pins.panels.get(&panel).and_then(|p| p.selected)
        };
        let row = listed
            .or_else(|| self.timeline_ui.get(&panel).and_then(|u| u.selected))
            .ok_or(HostError::NothingSelected)?;
        // A row of the timeline that the key pool decrypted asks first
        // (D56): the core decides, and the panel's confirmation carries the
        // pin as it carries a reply. An entry of the pinned list has no such
        // row here; the actor asks the core again either way.
        let act = if pin { Act::Pin } else { Act::Unpin };
        let live = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
            .and_then(|rows| rows.iter().find(|r| r.key == row).cloned());
        if let Some(live) = live
            && self.asks_first(panel, &act, &live)
        {
            self.data_revision += 1;
            cx.notify();
            return Ok(());
        }
        self.send_pin(pin, account, room, row, false, cx)
    }

    /// Sends the pin or unpin of `row` through account `account`, and
    /// reports its answer. `confirmed` says the user confirmed acting on a
    /// row the key pool decrypted.
    pub(super) fn send_pin(
        &mut self,
        pin: bool,
        account: usize,
        room: RoomKey,
        row: RowKey,
        confirmed: bool,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let model = self.accounts.get(account).ok_or(HostError::NotHere)?;
        let (done, answer) = pin_reply();
        let command = if pin {
            PinCommand::Pin {
                room,
                row,
                confirmed,
                done,
            }
        } else {
            PinCommand::Unpin {
                room,
                row,
                confirmed,
                done,
            }
        };
        model
            .handle
            .command(Command::Pins(command))
            .map_err(|_gone| HostError::NotHere)?;
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                // What was done is a notice; only a refusal is a status, which
                // the automation endpoint reports as a refusal.
                let done = match (pin, &outcome) {
                    (true, Ok(Ok(PinChange::Changed))) => Some("Pinned"),
                    (true, Ok(Ok(PinChange::Unchanged))) => Some("Already pinned"),
                    (false, Ok(Ok(PinChange::Changed))) => Some("Unpinned"),
                    (false, Ok(Ok(PinChange::Unchanged))) => Some("Not pinned"),
                    _ => None,
                };
                match (done, outcome) {
                    (Some(text), _) => {
                        this.status = None;
                        this.notice = Some(text.into());
                    }
                    (None, Ok(Err(e))) => this.status = Some(format!("Refused: {e}").into()),
                    (None, _) => this.status = Some("Refused: the account has stopped".into()),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// The panel's pinned-events list, while it is shown: a `List` of
    /// `ListItem`s, one per pinned event, the selected one marked.
    pub(super) fn render_pinned(&self, p: u64, room_name: &str) -> Option<AnyElement> {
        let shown = self.pins.panels.get(&p)?;
        let t = &self.tokens;
        let rows = self.pins.rows(shown.account, shown.room);
        let count = rows.len();
        let entries: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(at, r)| {
                let selected = shown.selected == Some(r.key);
                let text = entry_text(r);
                div()
                    .id(SharedString::from(format!("pinned-{p}-{}", r.key.0)))
                    .role(Role::ListItem)
                    .aria_label(entry_label(r))
                    .aria_selected(selected)
                    .aria_position_in_set(at + 1)
                    .aria_size_of_set(count)
                    .selectable(
                        format!("kyubi.panel.timeline.{p}.pinned.entry.{}", r.key.0),
                        Some(p),
                        Box::new(actions::SelectPinned { entry: r.key.0 }),
                    )
                    .flex()
                    .flex_row()
                    .gap_2()
                    .when(selected, |d| d.bg(t.selection))
                    .child(
                        div()
                            .text_color(t.hashed(r.face.seed))
                            // A user ID for want of a name is drawn as one
                            // (D123).
                            .child(super::id_draw::name_or_id(&r.sender_name, r.named_by_id())),
                    )
                    .child(crate::emoji::text(text))
                    .into_any_element()
            })
            .collect();
        let label = format!("Pinned events in {room_name}");
        // The panel's focus stays on the messages while `]` and `[` go
        // through this list, so what they chose is spoken instead.
        let chosen = rows.iter().position(|r| shown.selected == Some(r.key));
        let chosen = chosen.filter(|_| self.layout.focused_panel().raw() == p);
        let chosen = chosen.and_then(|at| Some((at, entry_label(rows.get(at)?))));
        let chosen = chosen.and_then(|(at, name)| {
            live_region::selection(
                "kyubi.panel.timeline.pinned.selection",
                Some(&name),
                at,
                count,
            )
        });
        Some(
            div()
                .id(SharedString::from(format!("pinned-{p}")))
                .role(Role::List)
                .aria_label(label.clone())
                .accessibility_id(format!("kyubi.panel.timeline.{p}.pinned"))
                .border_b_1()
                .border_color(t.divider)
                .px(scaled(14.))
                .py(scaled(7.))
                .flex()
                .flex_col()
                .child(div().text_color(t.text_muted).child(if count == 0 {
                    "No pinned events".to_owned()
                } else {
                    format!("Pinned ({count}) · ] / [: select · g p: go to · space p u: unpin")
                }))
                .children(entries)
                .children(chosen)
                .into_any_element(),
        )
    }

    /// The panel's shown list, for its snapshot.
    pub(super) fn pinned_snap(&self, p: u64) -> Option<PinnedSnap> {
        let shown = self.pins.panels.get(&p)?;
        Some(PinnedSnap {
            entries: self
                .pins
                .rows(shown.account, shown.room)
                .iter()
                .map(|r| PinnedEntrySnap {
                    key: r.key.0,
                    sender: r.sender.map(|s| s.0),
                    text: entry_text(r),
                })
                .collect(),
            selected: shown.selected.map(|k| k.0),
        })
    }
}

#[cfg(test)]
impl PinsUi {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("PinsUi.panels", self.panels.keys().copied().collect())]
    }
}
