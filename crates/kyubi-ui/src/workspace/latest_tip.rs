// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! More of a room's latest message than its row in the navigator has room
//! for ([D1404](../../../../docs/architecture.md#decision-records)): the
//! tooltip of the row has its first lines, and a card under the list
//! (`navigator::ShowLatest`) all of the selected room's.
//!
//! Which rows have the tooltip is the setting `interface.navigator.tooltips`, and the
//! core's to decide (`kyubi_core::room_order::tip_shows`, RO-10): by default
//! it puts no message on the screen that the list keeps off it. The card is
//! only there when it is asked for. It is one of the cards of
//! `who_reacted.rs`, so the same keys scroll and close it.
//!
//! Both show what the account holds of the room already (`latest.rs` of
//! `kyubi-matrix`), and a sender's picture only where it is on this
//! computer: resting the pointer on a room asks no server for anything.

use gpui::{
    AnyElement, AnyView, App, AppContext as _, Context, Div, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
};
use gpui_component::tooltip::Tooltip;
use kyubi_core::room_order::{LatestNames, LatestTips, tip_shows};
use kyubi_matrix::account::latest::Latest;
use kyubi_matrix::account::rows::{Person, RoomKey};
use kyubi_settings::groups::RoomTips;

use super::identity::Element;
use super::nav_style::LatestLine;
use super::navigator::NavRow;
use super::navigator_view::Tip;
use super::people::plain_name;
use super::{PanelKind, Workspace, id_draw};
use crate::theme::scaled;
use crate::views::ViewKind;

/// The widest the message is drawn in the tooltip, in design pixels, the
/// most lines of it there, and how much of it is laid out for them, in
/// characters.
const WIDEST: f32 = 380.;
const LINES: usize = 12;
const LONGEST: usize = 1_600;
/// How much of a message the card has, in characters. It scrolls.
const LONGEST_IN_CARD: usize = 8_000;
/// The side of the sender's picture, and the size of the text.
const SENDER: f32 = 20.;
const TEXT: f32 = 13.;

/// The card of the selected room's latest message, while it is open.
pub(super) struct LatestCard {
    /// The room it was last drawn for.
    room: Option<RoomKey>,
    scroll: ScrollHandle,
}

/// The core's name for the setting's value.
const fn tips(setting: RoomTips) -> LatestTips {
    match setting {
        RoomTips::Always => LatestTips::Always,
        RoomTips::AsRows => LatestTips::AsRows,
        RoomTips::Never => LatestTips::Never,
    }
}

impl Workspace {
    /// The latest message of a room or a space of account `account`. What
    /// happened in a space is none: only what somebody wrote there (D454).
    fn latest_message_of(&self, account: usize, room: RoomKey, space: bool) -> Option<&Latest> {
        let model = self.accounts.get(account)?;
        let mut entries = model.tab_rooms.iter().chain(model.rooms.iter());
        let latest = entries.find(|e| e.room == room)?.latest.as_ref()?;
        (!space || latest.kind.written()).then_some(latest)
    }

    /// The tooltip of the navigator's row `row`, where it has one;
    /// `row_shows` is whether the row shows the room's latest message.
    pub(super) fn latest_tip(
        &self,
        row: &NavRow,
        row_shows: bool,
        setting: RoomTips,
        me: &WeakEntity<Self>,
    ) -> Option<impl Fn(&mut Window, &mut App) -> AnyView + 'static + use<>> {
        let (account, room, space) = (self.nav.account, row.room, row.space);
        if !tip_shows(tips(setting), row_shows) {
            return None;
        }
        self.latest_message_of(account, room, space)?;
        let me = me.clone();
        Some(move |window: &mut Window, cx: &mut App| {
            let me = me.clone();
            // Read each time it is drawn, so that it follows a new message.
            let tooltip = Tooltip::element(move |_, cx| {
                let drawn = me.upgrade().and_then(|workspace| {
                    let workspace = workspace.read(cx);
                    let latest = workspace.latest_message_of(account, room, space)?;
                    let line = LatestLine::whole(latest, LONGEST);
                    let text = |text: Div| text.line_clamp(LINES).text_ellipsis();
                    Some(workspace.draw_latest((account, room), latest, line, text))
                });
                div()
                    .debug_selector(|| "latest-tip".to_owned())
                    .p(scaled(4.))
                    .max_w(scaled(WIDEST))
                    .children(drawn)
            })
            .build(window, cx);
            cx.new(|_| Tip(tooltip)).into()
        })
    }

    /// `latest`, which says `line`: who sent it, and under that the text as
    /// `text` lays it out.
    fn draw_latest(
        &self,
        (account, room): (usize, RoomKey),
        latest: &Latest,
        line: LatestLine,
        text: impl FnOnce(Div) -> Div,
    ) -> Div {
        let named = latest.names != LatestNames::Nobody;
        let sender = latest.by.as_ref().filter(|_| named);
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(scaled(4.))
            .text_size(scaled(TEXT))
            .children(sender.map(|by| self.draw_latest_sender((account, room), by)))
            .child(text(div().min_w_0()).child(crate::emoji::text(line.into_text())))
    }

    /// Who sent a latest message, with their picture: by their name, or
    /// else by their user ID, which is only drawn (D92).
    fn draw_latest_sender(&self, at: (usize, RoomKey), by: &Person) -> Div {
        let name = by.display_name().map(plain_name);
        let name = name.filter(|name| !name.is_empty());
        let (name, ids) = match name {
            Some(name) => (name, None),
            None => (by.user_id().to_owned(), Some(0..by.user_id().len())),
        };
        let colour = self.identity(Element::TimelineNames, by.face.seed);
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .min_w_0()
            .child(self.linked_avatar(at, by.face, &by.name, SENDER, false))
            .child(
                div()
                    .flex_initial()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colour.unwrap_or(self.tokens.text))
                    .child(id_draw::styled(
                        id_draw::tip_text(&name, ids.as_slice()),
                        &[],
                    )),
            )
    }

    /// The selected room or space of the navigator, and its latest message.
    fn selected_latest(&self) -> Option<(RoomKey, Option<&Latest>)> {
        let rows = self.nav_rows();
        let row = rows.get(self.nav.selection)?;
        let latest = self.latest_message_of(self.nav.account, row.room, row.space);
        Some((row.room, latest))
    }

    /// Whether the navigator shows the card.
    pub(super) const fn latest_card_open(&self) -> bool {
        self.navigator.latest_card.is_some()
    }

    /// The card's scrolling, where the navigator has the focus and shows it.
    pub(super) fn latest_card_in_focus(&self) -> Option<&ScrollHandle> {
        let card = self.navigator.latest_card.as_ref()?;
        let focused = self.panel_kind(self.layout.focused_panel());
        (focused == PanelKind::View(ViewKind::Navigator)).then_some(&card.scroll)
    }

    /// `navigator::ShowLatest`: shows the selected room's latest message in
    /// a card, which then follows the selection, or closes that.
    pub(super) fn show_latest(&mut self, cx: &mut Context<'_, Self>) {
        if self.navigator.latest_card.take().is_none() {
            let refusal = match self.selected_latest() {
                None => Some("No room is selected"),
                Some((_, None)) => Some("Kyubi has no message of the selected room yet"),
                Some((_, Some(_))) => None,
            };
            if let Some(why) = refusal {
                self.refuse(why, cx);
                return;
            }
            self.navigator.latest_card = Some(LatestCard {
                room: None,
                scroll: ScrollHandle::new(),
            });
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Before a frame: the card of another room than the last begins at the
    /// top.
    pub(super) fn settle_latest_card(&mut self) {
        if self.navigator.latest_card.is_none() {
            return;
        }
        let room = self.selected_latest().map(|(room, _)| room);
        if let Some(card) = self.navigator.latest_card.as_mut()
            && card.room != room
        {
            card.room = room;
            card.scroll = ScrollHandle::new();
        }
    }

    /// The card of navigator `p`, while it is open.
    pub(super) fn render_latest_card(&self, p: u64) -> Option<AnyElement> {
        let card = self.navigator.latest_card.as_ref()?;
        let base = format!("kyubi.panel.navigator.{p}.latest");
        let latest = self
            .selected_latest()
            .and_then(|(room, latest)| Some((room, latest?)));
        let entry = latest.map(|(room, latest)| {
            let line = LatestLine::whole(latest, LONGEST_IN_CARD);
            let id = format!("{base}.message");
            self.draw_latest((self.nav.account, room), latest, line.clone(), |d| d)
                .id(SharedString::from(id.clone()))
                .role(Role::ListItem)
                .aria_label(line.said())
                .accessibility_id(id.clone())
                .debug_selector(|| id)
                .into_any_element()
        });
        let title = if entry.is_some() {
            "Latest message"
        } else {
            "No message yet"
        };
        let entries = entry.into_iter().collect();
        Some(self.card_drawn(p, &base, title, "Latest message", &card.scroll, entries))
    }
}
