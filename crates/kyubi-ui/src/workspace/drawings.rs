// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Drawings in messages (D932, D933;
//! [ui-and-keyboard.md, Drawings](../../../../docs/ui-and-keyboard.md#drawings)).
//!
//! A code block tagged `svg` is shown as the drawing it is, with its code a
//! press away. `rich_rows.rs` finds the blocks as it reads a body, and
//! `previews.rs` asks the account for each and keeps what came, by the room
//! and the text. What stands in a block's place, what is offered with it and
//! what a press does are the core's answers (`kyubi_core::decoding::code_block`,
//! DS-9 and DS-10): here they are only carried out. Whether the reader asked
//! for the code is each panel's own.
//!
//! What the SVG of an image message and such a block have in common is here
//! too: the white ground, the edge of one that goes on below, and the words
//! about text that is not drawn.

use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Div, Hsla, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, prelude::FluentBuilder as _,
};
use kyubi_core::appearance::ThemeMode;
use kyubi_core::decoding::code_block::{
    BlockFacts, BlockState, KeyPress, Offer, Pressed, Stands, block_shown, key_press, on_white,
    pressed, pressed_by_key,
};
use kyubi_core::layout::PanelId;
use kyubi_decoder::Palette;
use kyubi_matrix::account::drawings::DrawnAs;
use kyubi_matrix::account::previews::PreviewKey;
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};

use super::Workspace;
use super::focused_row::PanelRow;
use super::key_tip::Words;
use super::previews::Place;
use crate::a11y::Pressable as _;
use crate::picture::{Cut, pictured_later};
use crate::theme::{OUTLINE, RADIUS_CONTROL, Tokens, scaled, to_rgb};

/// The tile of a drawing that is waited for, in design pixels. Its size is not
/// known yet, and it is mostly there in less than a tenth of a second.
const TILE: (f32, f32) = (320., 120.);

pub mod actions {
    //! The drawings' action, as the keymap and the palette name it.
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Show the code of a message's drawings, or the drawings again; draw one
    /// that the room's media settings hold back; or try again to draw one that
    /// could not be drawn (D932). With no arguments, all those of the selected
    /// message.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = timeline)]
    pub struct ToggleDrawing {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent. A click names the panel it was in.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
        /// The drawing's place among the message's, from 0, in document
        /// order; all of them when absent.
        #[serde(default)]
        pub drawing: Option<usize>,
    }
}

/// A code block that is drawn (`draws_block`, DS-8).
#[derive(Clone)]
pub(super) struct CodeDrawing {
    /// Its place among the message's.
    pub(super) nth: usize,
    /// What its preview is kept under.
    pub(super) key: PreviewKey,
    /// The code, just as it is shown.
    pub(super) text: Arc<str>,
}

impl CodeDrawing {
    /// The `nth` of a message, whose code is `text`.
    pub(super) fn new(nth: usize, text: &str) -> Self {
        Self {
            nth,
            key: PreviewKey::of_code(text),
            text: Arc::from(text),
        }
    }
}

/// A drawing of a message as a panel has it now.
pub(super) struct Drawn {
    pub(super) drawing: CodeDrawing,
    pub(super) facts: BlockFacts,
}

/// What a press leaves of each drawing that it is for.
type Presses = Vec<(CodeDrawing, Pressed)>;

/// Where a drawing stands: in panel `p`, whose view is named `view`, in the
/// row `key` of a room of an account.
#[derive(Clone, Copy)]
pub(super) struct Where {
    pub(super) view: &'static str,
    pub(super) p: u64,
    pub(super) key: RowKey,
    pub(super) place: (usize, RoomKey),
}

/// The theme's colours by the names a drawing has for them (D933).
pub(super) fn palette(t: &Tokens, mode: ThemeMode) -> Palette {
    let on_surface = |colour: Hsla| {
        let colour = to_rgb(t.surface.blend(colour));
        [colour.red, colour.green, colour.blue]
    };
    Palette {
        dark: mode == ThemeMode::Dark,
        text: on_surface(t.text),
        canvas: on_surface(t.surface),
        gray_text: on_surface(t.text_muted),
        link: on_surface(t.link),
        accent: on_surface(t.accent),
        accent_text: on_surface(t.on_accent),
        button: on_surface(t.surface_raised),
        border: on_surface(t.border),
        mark: on_surface(t.mention_highlight),
    }
}

/// What the control under a block says; none where there is nothing to press.
const fn offer_words(offer: Offer) -> Option<&'static str> {
    match offer {
        Offer::Nothing => None,
        Offer::ShowCode => Some("Show code"),
        Offer::ShowDrawing | Offer::Draw => Some("Show drawing"),
        Offer::DrawAgain => Some("Could not be drawn. Try again"),
    }
}

/// A block's name in a snapshot.
fn state_name(facts: BlockFacts) -> &'static str {
    match (facts.masked, facts.state, block_shown(facts).stands) {
        (true, ..) => "masked",
        (_, BlockState::Held, _) => "held",
        (_, BlockState::Failed, _) => "failed",
        (.., Stands::Code) => "code",
        (_, BlockState::Ready, _) => "shown",
        (_, BlockState::Unasked | BlockState::Asked, _) => "loading",
    }
}

impl Workspace {
    /// Whether white is laid under a drawing, which is made for paper (DS-11).
    pub(super) fn drawing_on_white(&self, drawn: DrawnAs) -> bool {
        on_white(drawn.follows_theme, self.mode == ThemeMode::Dark)
    }

    /// The edge of a drawing that goes on below what is shown, to be laid over
    /// it.
    pub(super) fn drawing_goes_on(&self) -> Div {
        let t = &self.tokens;
        div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .h(scaled(24.))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded_b(RADIUS_CONTROL)
            .border_t(OUTLINE)
            .border_color(t.border)
            .bg(t.surface_raised)
            .text_size(scaled(12.))
            .text_color(t.text_muted)
            .child(div().truncate().child("Goes on. Open to see it all"))
    }

    /// What is said beside a drawing whose text may not all be drawn.
    pub(super) fn drawing_misses_text(&self) -> Div {
        div()
            .text_size(scaled(12.))
            .text_color(self.tokens.text_muted)
            .child("Some text may be missing")
    }

    /// Whether panel `p` shows the code of drawing `nth` of row `key`.
    fn code_asked(&self, p: u64, key: RowKey, nth: usize) -> bool {
        self.timeline_ui
            .get(&p)
            .is_some_and(|ui| ui.codes.contains(&(key, nth)))
    }

    /// What the core goes by for `drawing` in `at`.
    pub(super) fn drawing_facts(
        &self,
        at: Where,
        drawing: &CodeDrawing,
        masked: bool,
    ) -> BlockFacts {
        let (account, room) = at.place;
        BlockFacts {
            masked,
            state: self.previews.code_state((account, room, drawing.key)),
            code_asked: self.code_asked(at.p, at.key, drawing.nth),
        }
    }

    /// The code block `drawing` of `row` in `at`, asked for if it has to be:
    /// the drawing, a tile in its place, or `code`, and under it what the core
    /// offers. `masked` says whether some of it is in a masked spoiler.
    pub(super) fn render_code_drawing(
        &self,
        at: Where,
        row: &TimelineRow,
        (drawing, masked): (&CodeDrawing, bool),
        code: impl FnOnce() -> AnyElement,
    ) -> Div {
        let (account, room) = at.place;
        let place = (account, room, drawing.key);
        // Another account's key opened it, so what it is drawn as goes with it.
        let pooled = row.pooled_html.as_ref().map(Arc::downgrade);
        let facts = self.drawing_facts(at, drawing, masked);
        let facts = self
            .previews
            .draw_code(place, &drawing.text, facts, pooled, self.frames);
        let shown = block_shown(facts);
        let misses = shown.stands == Stands::Drawing
            && self
                .previews
                .drawn_as(place)
                .is_some_and(|drawn| drawn.missing_text);
        let offer =
            offer_words(shown.offer).map(|words| self.render_drawing_offer(at, drawing, words));
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(4.))
            .min_w_0()
            .child(match shown.stands {
                // A column, across which it is stretched.
                Stands::Drawing => div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(self.render_drawing(at, place, drawing.nth))
                    .into_any_element(),
                // As wide as it would be without the control under it.
                Stands::Code => div().w_full().min_w_0().child(code()).into_any_element(),
            })
            .when(offer.is_some() || misses, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(scaled(10.))
                        .children(offer)
                        .when(misses, |d| d.child(self.drawing_misses_text())),
                )
            })
    }

    /// The drawing at `place`, the `nth` of its message, or the tile in its
    /// place.
    fn render_drawing(&self, at: Where, place: Place, nth: usize) -> AnyElement {
        let t = &self.tokens;
        let Where { view, p, key, .. } = at;
        let id = format!("kyubi.panel.{view}.{p}.row.{}.drawing.{nth}", key.0);
        let name = format!("drawing-{p}-{}-{nth}", key.0);
        let picture = self.preview_picture(place);
        let drawn = self.previews.drawn_as(place);
        let size = drawn.and_then(|drawn| drawn.place).map_or(TILE, |place| {
            #[expect(
                clippy::cast_precision_loss,
                reason = "at most 600 logical pixels (DS-13)"
            )]
            (place.width as f32, place.height as f32)
        });
        let frame = div()
            .id(SharedString::from(name.clone()))
            .debug_selector(move || name)
            .role(Role::Image)
            .relative()
            // As wide as its message, up to its place, and as high as that
            // makes it. A width of its own would keep its height where a
            // narrower message shrinks it (B961).
            .max_w(scaled(size.0))
            .flex_none()
            .aspect_ratio(size.0 / size.1)
            .rounded(RADIUS_CONTROL);
        let (Some(picture), Some(drawn)) = (picture, drawn) else {
            return frame
                .aria_label("Drawing, loading")
                .accessibility_id(id)
                .border(OUTLINE)
                .border_color(t.divider)
                .bg(t.code_background)
                .into_any_element();
        };
        let open = super::media::actions::Open {
            panel: Some(p),
            row: Some(key.0),
            drawing: Some(nth),
        };
        frame
            .aria_label("Drawing")
            .when(self.drawing_on_white(drawn), |d| d.bg(gpui::white()))
            .cursor_pointer()
            .pressable(id, move |_, window: &mut Window, cx: &mut App| {
                // The click is the drawing's, and not the row's too.
                cx.stop_propagation();
                window.dispatch_action(Box::new(open.clone()), cx);
            })
            .child(pictured_later(picture, Cut::Rounded(RADIUS_CONTROL)).size_full())
            .when(drawn.cut, |d| d.child(self.drawing_goes_on()))
            .into_any_element()
    }

    /// The control under a block, which says `words`.
    fn render_drawing_offer(
        &self,
        at: Where,
        drawing: &CodeDrawing,
        words: &'static str,
    ) -> AnyElement {
        let t = &self.tokens;
        let Where { view, p, key, .. } = at;
        let nth = drawing.nth;
        let toggle = actions::ToggleDrawing {
            panel: Some(p),
            row: Some(key.0),
            drawing: Some(nth),
        };
        let name = format!("drawing-code-{p}-{}-{nth}", key.0);
        let hover = t.text;
        div()
            .id(SharedString::from(name.clone()))
            .debug_selector(move || name)
            .role(Role::Button)
            .aria_label(words)
            .pressable(
                format!("kyubi.panel.{view}.{p}.row.{}.drawing.{nth}.code", key.0),
                move |_, window: &mut Window, cx: &mut App| {
                    cx.stop_propagation();
                    window.dispatch_action(Box::new(toggle.clone()), cx);
                },
            )
            .tooltip(self.key_tip(
                Words::OnButton(words.into()),
                Some(p),
                Box::new(actions::ToggleDrawing::default()),
            ))
            .cursor_pointer()
            .text_size(scaled(12.))
            .text_color(t.text_muted)
            .hover(move |d| d.text_color(hover))
            .child(words)
            .into_any_element()
    }

    /// The code of drawing `nth` of row `key` in `panel`, unless a spoiler
    /// hides it.
    pub(super) fn drawing_code(&self, panel: PanelId, key: RowKey, nth: usize) -> Option<Arc<str>> {
        let (account, room, rows) = self.message_rows(panel)?;
        let row = rows.iter().find(|row| row.key == key)?;
        let all = self.row_drawings(panel.raw(), (account, room), row, true);
        all.into_iter()
            .find(|drawn| drawn.drawing.nth == nth && !drawn.facts.masked)
            .map(|drawn| drawn.drawing.text)
    }

    /// The first drawing in the text of `row` in `panel` that is opened where
    /// none is named: one that a spoiler does not hide and that did not fail,
    /// since opening it would run its file again.
    pub(super) fn drawing_to_open(
        &self,
        panel: PanelId,
        place: (usize, RoomKey),
        row: &TimelineRow,
    ) -> Option<usize> {
        let all = self.row_drawings(panel.raw(), place, row, true);
        all.iter()
            .find(|drawn| !drawn.facts.masked && drawn.facts.state != BlockState::Failed)
            .map(|drawn| drawn.drawing.nth)
    }

    /// The name of each drawing of row `key` for the snapshot, in document
    /// order.
    pub(super) fn drawing_names(
        &self,
        p: u64,
        place: (usize, RoomKey),
        row: &TimelineRow,
    ) -> Vec<&'static str> {
        let all = self.row_drawings(p, place, row, false).into_iter();
        all.map(|drawn| state_name(drawn.facts)).collect()
    }

    /// `timeline::ToggleDrawing`: shows the code of a message's drawings or
    /// the drawings again, or draws what was not drawn. One block named by its
    /// place takes what stands under it; with none named the core says what
    /// the press does for all of them (DS-10).
    pub(super) fn toggle_drawing(
        &mut self,
        action: &actions::ToggleDrawing,
        cx: &mut Context<'_, Self>,
    ) {
        match self.find_drawings(action) {
            Ok((found, presses)) => {
                let (account, room) = (found.at.account, found.at.room);
                let pooled = self.row_at(found).and_then(|row| row.pooled_html.as_ref());
                let pooled = pooled.map(Arc::downgrade);
                for (drawing, pressed) in presses {
                    let codes = &mut self.timeline_ui.entry(found.at.panel).or_default().codes;
                    if pressed.code_asked {
                        codes.insert((found.row, drawing.nth));
                    } else {
                        codes.remove(&(found.row, drawing.nth));
                    }
                    if pressed.draws {
                        let place = (account, room, drawing.key);
                        self.previews
                            .press_code(place, &drawing.text, pooled.clone());
                    }
                }
                // What is drawn for one panel is drawn for all.
                self.remeasure_rows(account, room, &|row| row.key == found.row);
                self.remeasure_row(found);
                self.status = None;
            }
            Err(why) => self.status = Some(why.into()),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The row `action` names, and what the press leaves of each of its
    /// drawings that it is for.
    pub(super) fn find_drawings(
        &self,
        action: &actions::ToggleDrawing,
    ) -> Result<(PanelRow, Presses), &'static str> {
        const NONE: &str = "Refused: the message has no drawing in its text";
        let found = self.message_row(action.panel, action.row)?;
        let row = self.row_at(found).ok_or(NONE)?;
        let place = (found.at.account, found.at.room);
        let all = self.row_drawings(found.at.panel, place, row, true);
        if all.is_empty() {
            return Err(NONE);
        }
        if all.iter().all(|drawn| drawn.facts.masked) {
            return Err("Refused: a spoiler hides the drawing until it is revealed");
        }
        let presses = if let Some(nth) = action.drawing {
            let drawn = all
                .into_iter()
                .find(|drawn| drawn.drawing.nth == nth)
                .ok_or("Refused: the message has no such drawing")?;
            if drawn.facts.masked {
                return Err("Refused: a spoiler hides the drawing until it is revealed");
            }
            vec![(drawn.drawing, pressed(drawn.facts))]
        } else {
            let facts: Vec<BlockFacts> = all.iter().map(|drawn| drawn.facts).collect();
            let press = key_press(&facts);
            if press == KeyPress::Nothing {
                return Err("Refused: there is nothing to change about the drawing");
            }
            let each = all.into_iter();
            each.map(|drawn| (drawn.drawing, pressed_by_key(drawn.facts, press)))
                .collect()
        };
        Ok((found, presses))
    }
}
