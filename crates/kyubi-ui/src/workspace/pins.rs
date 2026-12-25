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
//!
//! How the list looks, and what a click on it does, is D262.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled, Window, div,
};
use kyubi_core::navigator::Step;
use kyubi_feature_api::host::HostError;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::focused::FocusTarget;

use kyubi_matrix::account::pins::{PinChange, PinCommand, PinEvent, locate_reply, pin_reply};
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, TimelineRow};

use super::identity::Element;
use super::key_tip::Words;
use super::page_turns::AskedBy;
use super::row_actions::Act;
use super::staged::InPlace as _;
use super::{PanelKind, Workspace, labels, move_in};
use crate::a11y::{self, Pressable as _};
use crate::assets::{Icon, MONO, icon};
use crate::live_region;
use crate::scroll::scrolled;
use crate::snapshot::{PinnedEntrySnap, PinnedSnap};
use crate::theme::{RADIUS_CONTROL, scaled};

/// The ID of the module whose resolution enables the list and the actions.
const MODULE: &str = "pins";

/// The module's action that takes a pin off, by name: its crate is no
/// dependency of this one.
const UNPIN: &str = "pins::Unpin";

/// How tall the list grows before it scrolls, in design pixels: seven
/// entries and a part of the eighth, which shows that there are more.
const LIST_HEIGHT: f32 = 230.;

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
            /// Show or hide the room's pinned messages above the timeline.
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
        RowContent::Message { body, .. } => {
            super::rich_rows::as_said(row, super::rich_rows::plain_body(row, body))
        }
        RowContent::Undecryptable => super::row_actions::undecryptable_text(row),
        _ => "A message Kyubi does not show here".to_owned(),
    }
}

impl Workspace {
    /// Whether pinned messages are shown in `room` through account
    /// `account`: its list, its button and the marks on its rows. Needs no
    /// power to pin; the module's switch set off for the room alone takes
    /// them away (SW-2, D650).
    pub(super) fn pins_shown(&self, account: usize, room: RoomKey) -> bool {
        self.features.offered(account, room, MODULE)
    }

    /// Whether the room whose messages panel `p` shows says which of them
    /// are pinned.
    pub(super) fn pins_shown_in(&self, p: u64) -> bool {
        self.panel_numbered(p)
            .and_then(|panel| self.message_panel(panel))
            .is_some_and(|at| self.pins_shown(at.account, at.room))
    }

    /// Closes the lists of rooms where pinned messages are shown no more:
    /// their switch was set off while the list was open.
    pub(super) fn close_pins_off(&mut self) {
        let before = self.pins.panels.len();
        let features = &self.features;
        self.pins
            .panels
            .retain(|_, shown| features.offered(shown.account, shown.room, MODULE));
        if self.pins.panels.len() != before {
            self.close_unshown_lists();
            self.data_revision += 1;
        }
    }

    /// Whether `timeline::ShowPinned` shows or hides the focused timeline's
    /// list.
    pub(super) fn pins_offered(&self) -> bool {
        let panel = self.layout.focused_panel();
        self.pins.panels.contains_key(&panel.raw())
            || matches!(self.panel_kind(panel),
                PanelKind::Timeline(account, room) if self.pins_shown(account, room))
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
            self.status = Some("Refused: pinned messages show in a room's timeline".into());
            cx.notify();
            return;
        };
        if self.pins.panels.remove(&panel.raw()).is_none() {
            if !self.pins_shown(account, room) {
                self.status = Some("Refused: pinned messages are off here".into());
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
    /// selection. Says whether it does.
    pub(super) fn select_pinned(&mut self, entry: u64, cx: &mut Context<'_, Self>) -> bool {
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
            _ => self.status = Some("Refused: that message is not among the pinned ones".into()),
        }
        self.data_revision += 1;
        cx.notify();
        listed
    }

    /// Leaves no entry of panel `panel`'s shown list selected: a row of its
    /// timeline was chosen instead, and what follows acts on that.
    pub(super) fn leave_pinned(&mut self, panel: kyubi_core::layout::PanelId) {
        if let Some(shown) = self.pins.panels.get_mut(&panel.raw()) {
            shown.selected = None;
        }
    }

    /// `timeline::GoToPinned`: selects, among the focused timeline's rows,
    /// the event of its shown list's selected entry. The actor says which
    /// row shows it; one the timeline has not loaded opens in an event
    /// panel from the timeline (D68), and the timeline's selection stays.
    pub(super) fn go_to_pinned(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let from = self.layout.focused_panel();
        let panel = from.raw();
        let Some(shown) = self.pins.panels.get(&panel) else {
            self.status = Some("Refused: show the pinned messages first (space o p)".into());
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
        let asked = self.asked_at(from);
        cx.spawn_in(window, async move |this, cx| {
            let found = answer.await.ok().flatten();
            let _updated = this.in_place(cx, |this, window, cx| {
                if !this.still_asking(asked) {
                    return;
                }
                if let Some(row) = found {
                    // Selected where the core finds its row, and scrolled
                    // into view wherever it stands in the list.
                    this.status = if this.select_key(from, row, AskedBy::Later, cx) {
                        None
                    } else {
                        Some("Refused: that message is not here any more".into())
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

    /// Asks account `account`'s actor, which is another than before, for the
    /// lists shown of it.
    pub(super) fn pins_again(&self, account: usize) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        for shown in self.pins.panels.values().filter(|p| p.account == account) {
            let _sent = model
                .handle
                .command(Command::Pins(PinCommand::OpenList { room: shown.room }));
        }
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

    /// A press on entry `entry` of panel `panel`'s shown list: selects it
    /// and goes to it, as `timeline::GoToPinned` does, or takes its pin off
    /// with `unpin`. An entry the list no longer shows does nothing, since
    /// the selection would be another event, which the press did not
    /// choose.
    fn press_pinned(
        &mut self,
        panel: u64,
        entry: RowKey,
        unpin: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.activate_panel(panel, window, cx);
        if self.layout.focused_panel().raw() != panel || !self.select_pinned(entry.0, cx) {
            return;
        }
        if unpin {
            // By name, so that the module's gate holds for it.
            if let Ok(action) = cx.build_action(UNPIN, None) {
                window.dispatch_action(action, cx);
            }
        } else {
            self.go_to_pinned(window, cx);
        }
    }

    /// The button of a timeline's header that shows and hides its pinned
    /// events, where pinned messages are shown.
    pub(super) fn pins_button(
        &self,
        p: u64,
        (account, room): (usize, RoomKey),
    ) -> Option<Stateful<Div>> {
        self.pins_shown(account, room).then(|| {
            let shown = self.pins.panels.contains_key(&p);
            self.icon_button(
                format!("kyubi.panel.timeline.{p}.pins"),
                Icon::Pin,
                "Pinned messages",
                shown,
                Some(p),
                Box::new(actions::ShowPinned),
            )
            .aria_toggled(shown.into())
        })
    }

    /// The panel's pinned-events list, while it is shown: its title with a
    /// button that hides it, over a `List` of `ListItem`s, one per pinned
    /// event, the selected one marked.
    pub(super) fn render_pinned(
        &self,
        p: u64,
        room_name: &str,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let shown = self.pins.panels.get(&p)?;
        let t = &self.tokens;
        let rows = self.pins.rows(shown.account, shown.room);
        let selected = shown
            .selected
            .and_then(|key| rows.iter().position(|r| r.key == key));
        let entries: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(at, r)| self.pinned_entry(p, shown, r, (at, rows.len()), cx))
            .collect();
        let head = div()
            .flex_none()
            .h(scaled(34.))
            .pl(scaled(14.))
            .pr(scaled(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(7.))
            .child(icon(Icon::Pin, 13.).text_color(t.text_muted))
            .child(
                div()
                    .text_size(scaled(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Pinned messages"),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .when(!rows.is_empty(), |d| d.child(rows.len().to_string())),
            )
            .child(self.icon_button(
                format!("kyubi.panel.timeline.{p}.pinned.hide"),
                Icon::Close,
                "Hide the pinned messages",
                false,
                Some(p),
                Box::new(actions::ShowPinned),
            ));
        let list = div()
            .id(SharedString::from(format!("pinned-{p}")))
            .role(Role::List)
            .aria_label(format!("Pinned messages in {room_name}"))
            .accessibility_id(format!("kyubi.panel.timeline.{p}.pinned"))
            .flex()
            .flex_col()
            .pb(scaled(6.))
            .when(rows.is_empty(), |d| {
                d.child(
                    div()
                        .px(scaled(14.))
                        .text_size(scaled(12.5))
                        .text_color(t.text_muted)
                        .child("Nothing is pinned here yet. Right-click a message to pin it."),
                )
            })
            .children(entries);
        // The panel's focus stays on the messages while `]` and `[` go
        // through this list, so what they chose is spoken instead.
        let chosen = rows
            .iter()
            .position(|r| shown.selected == Some(r.key))
            .filter(|_| self.layout.focused_panel().raw() == p)
            .and_then(|at| {
                live_region::selection(
                    "kyubi.panel.timeline.pinned.selection",
                    Some(&entry_label(rows.get(at)?)),
                    at,
                    rows.len(),
                )
            });
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .border_b_1()
                .border_color(t.divider)
                .child(head)
                .child(
                    scrolled(
                        format!("pinned-{p}-scroll"),
                        div().flex().flex_col().min_h_0().max_h(scaled(LIST_HEIGHT)),
                        list,
                    )
                    .follow(selected),
                )
                .children(chosen)
                .into_any_element(),
        )
    }

    /// One pinned event: who sent it, its text on one line, and when. A
    /// click goes to it in the timeline; the accessibility tree's press
    /// selects it, as every list's does. The button at its end, drawn while
    /// the pointer is on the entry or it is selected, takes its pin off.
    fn pinned_entry(
        &self,
        p: u64,
        shown: &PinnedPanel,
        r: &TimelineRow,
        (at, count): (usize, usize),
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let key = r.key;
        let selected = shown.selected == Some(key);
        let text = entry_text(r);
        let press = |unpin: bool| {
            let me = cx.weak_entity();
            // Hint mode presses from inside an update of the workspace, so
            // the press waits for its end.
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                let me = me.clone();
                window.defer(cx, move |window, cx| {
                    let _gone = me.update(cx, |ws, cx| ws.press_pinned(p, key, unpin, window, cx));
                });
            }
        };
        let group = SharedString::from(format!("pinned-{p}-{}", key.0));
        let unpin = div()
            .id(SharedString::from(format!("pinned-{p}-{}-unpin", key.0)))
            .role(Role::Button)
            .aria_label("Unpin")
            .debug_selector(|| format!("pinned-{p}-{}-unpin", key.0))
            .tooltip(
                self.key_tip_for(Words::say("Unpin"), Some(p), |cx| {
                    cx.build_action(UNPIN, None).into_iter().collect()
                })
                .alone(),
            )
            .pressable(
                format!("kyubi.panel.timeline.{p}.pinned.entry.{}.unpin", key.0),
                press(true),
            )
            .cursor_pointer()
            .flex_none()
            .size(scaled(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .hover(|d| d.bg(t.hover))
            .when(!selected, |d| {
                d.invisible().group_hover(group.clone(), Styled::visible)
            })
            .child(icon(Icon::Unpin, 13.).text_color(t.text_muted));
        let name = self
            .identity(Element::TimelineNames, r.face.seed)
            .unwrap_or(t.text);
        div()
            .id(group.clone())
            .group(group)
            .role(Role::ListItem)
            .aria_label(format!("{}, {text}", crate::accounts::sender_label(r)))
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(count)
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                a11y::select_handler(Some(p), Box::new(actions::SelectPinned { entry: key.0 })),
            )
            .pressable(
                format!("kyubi.panel.timeline.{p}.pinned.entry.{}", key.0),
                press(false),
            )
            .debug_selector(|| format!("pinned-{p}-{}", key.0))
            .cursor_pointer()
            .flex_none()
            .h(scaled(30.))
            .mx(scaled(8.))
            .px(scaled(6.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .text_size(scaled(12.5))
            .rounded(RADIUS_CONTROL)
            .when(selected, |d| d.bg(t.selection))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .child(self.person_avatar(
                shown.account,
                shown.room,
                r.face,
                &r.sender_name,
                20.,
                Some(Element::TimelineAvatars),
            ))
            .child(
                div()
                    .flex_none()
                    .max_w(scaled(160.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(name)
                    // A user ID for want of a name is drawn as one (D123).
                    .child(super::id_draw::name_or_id(&r.sender_name, r.named_by_id())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(crate::emoji::text(text.replace('\n', " "))),
            )
            .children(r.time.and_then(labels::moment).map(|time| {
                div()
                    .flex_none()
                    .font_family(MONO)
                    .text_size(scaled(10.5))
                    .text_color(t.text_muted)
                    .child(time)
            }))
            .child(unpin)
            .into_any_element()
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
