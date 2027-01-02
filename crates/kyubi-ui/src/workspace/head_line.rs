// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The texts of a timeline row's head and the one baseline they share
//! (D125). GPUI gives the layout engine no text baseline, so a flex row
//! aligned by baseline lines up the bottoms of its items instead; and one
//! text layout cannot hold the name and the smaller user ID, since a text
//! run carries no size of its own (gpui 0.3.0, `TextRun`).
//!
//! GPUI paints a line's baseline below the top of its box by half the
//! line's leading and then the ascent, both of the line as the platform
//! shaped it, which is not the font's metrics: `DirectWrite` counts the line
//! gap into the descent, and a fallback face for one glyph raises the
//! ascent of the whole line. So no offset worked out before layout lands
//! every text on one pixel row. Instead every text of the head stands in a
//! box at the head's top, and [`OnBaseline`] moves its line, once shaped,
//! so that the baseline GPUI paints falls on one device pixel row, the
//! same for every text: the head's top and [`HeadBaseline`] below it,
//! rounded to the device pixel.
//!
//! EX-1 (floating-point pixel geometry): the arithmetic is over pixel
//! lengths in floating point and decides nothing but where text is drawn.

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, FontWeight, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, Pixels, Rems, SharedString, StyledText, TextRun,
    TextStyleRefinement, TextSystem, Window, font, point, px,
};

use crate::emoji::faces::with_emoji;
use crate::theme::{fonts, scaled};

use super::timeline_view::SENDER_AVATAR;

/// The line height of every text in a row's head, in design pixels: the
/// height a 13-pixel name needs (D125).
pub(crate) const LINE: f32 = 18.;

/// A text in a row's head, by the face and size it is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeadText {
    /// The sender's display name.
    Name,
    /// The sender's user ID after the display name, muted and smaller.
    Id,
    /// The user ID of a sender without a display name, in the name's place.
    IdAlone,
    /// The time the message was sent, the head's last text (D138).
    Time,
}

impl HeadText {
    /// Every text of a row's head.
    pub(crate) const ALL: [Self; 4] = [Self::Name, Self::Id, Self::IdAlone, Self::Time];

    /// The face, weight and size, in design pixels, the text is drawn in.
    pub(crate) fn face(self) -> (SharedString, FontWeight, f32) {
        let mono = fonts::code();
        match self {
            Self::Name => (fonts::interface(), FontWeight::SEMIBOLD, 13.),
            Self::Id => (mono, FontWeight::NORMAL, 10.),
            Self::IdAlone => (mono, FontWeight::SEMIBOLD, 12.),
            Self::Time => (mono, FontWeight::NORMAL, 10.5),
        }
    }
}

/// How far below the top of its line box GPUI draws a line's baseline:
/// half the line's leading, then the ascent. `descent` is the distance
/// below the baseline, so not negative (gpui 0.3.0,
/// `text_system/line.rs`, which reads both from the shaped line).
pub(crate) fn baseline(line: f32, ascent: f32, descent: f32) -> f32 {
    (line - ascent - descent) / 2. + ascent
}

/// The baseline of `text` below the top of its line box, in design
/// pixels, from the font's metrics: where the head's baseline is put, not
/// where any line is drawn.
fn baseline_of(system: &TextSystem, text: HeadText) -> f32 {
    let (family, weight, size) = text.face();
    let id = system.resolve_font(&gpui::Font {
        weight,
        ..font(family)
    });
    let size = px(size);
    let depth = |p: Pixels| f32::from(p).abs();
    baseline(
        LINE,
        f32::from(system.ascent(id, size)),
        depth(system.descent(id, size)),
    )
}

/// The baseline every text of a row's head stands on, below the head's
/// top: the lowest of the faces' own, so that no text is drawn above its
/// box (D125).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HeadBaseline(f32);

impl Default for HeadBaseline {
    fn default() -> Self {
        Self(LINE * 0.75)
    }
}

impl HeadBaseline {
    /// The baseline for the faces `system` holds.
    pub(crate) fn measure(system: &TextSystem) -> Self {
        Self(
            HeadText::ALL
                .map(|text| baseline_of(system, text))
                .into_iter()
                .fold(0., f32::max),
        )
    }

    /// The baseline below the head's top, scaled with the window's text.
    pub(crate) const fn below_top(self) -> Rems {
        scaled(self.0)
    }
}

/// How wide the margin beside a message's text is, in design pixels: as an
/// avatar, or as the time of a message without a head where the code font
/// makes that wider (bug B1772). It is one width on every message, so that
/// their texts start under each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SenderMargin(f32);

impl Default for SenderMargin {
    fn default() -> Self {
        Self(SENDER_AVATAR)
    }
}

impl SenderMargin {
    /// The margin for the faces `system` holds.
    pub(crate) fn measure(system: &TextSystem) -> Self {
        let (family, weight, size) = HeadText::Time.face();
        let id = system.resolve_font(&gpui::Font {
            weight,
            ..font(family)
        });
        let wide = |c: char| {
            system
                .advance(id, px(size), c)
                .map_or(0., |advance| f32::from(advance.width))
        };
        // Hours and minutes: a day stands only on a message with a head.
        let digit = ('0'..='9').map(wide).fold(0., f32::max);
        Self(SENDER_AVATAR.max((4. * digit + wide(':')).ceil()))
    }

    /// The margin in design pixels.
    pub(crate) const fn width(self) -> f32 {
        self.0
    }
}

/// An element built once the width a text of the head is shaped to is
/// known: at layout time, from GPUI's own shaping of the text in its face
/// at the window's text size. The width is in design pixels, as `scaled`
/// takes them. A sender line takes its display name's least width from it,
/// so a name narrower than the least is never padded to it (bug B86).
pub(crate) struct Shaped {
    text: SharedString,
    face: HeadText,
    build: Option<Box<dyn FnOnce(f32) -> AnyElement>>,
}

/// The element `build` makes of `text`'s shaped width in `face`, in design
/// pixels.
pub(crate) fn shaped(
    text: impl Into<SharedString>,
    face: HeadText,
    build: impl FnOnce(f32) -> AnyElement + 'static,
) -> Shaped {
    Shaped {
        text: text.into(),
        face,
        build: Some(Box::new(build)),
    }
}

impl Element for Shaped {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let (family, weight, size) = self.face.face();
        let rem = window.rem_size();
        let run = TextRun {
            len: self.text.len(),
            font: with_emoji(gpui::Font {
                weight,
                ..font(family)
            }),
            color: Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let width = window
            .text_system()
            .shape_line(self.text.clone(), scaled(size).to_pixels(rem), &[run], None)
            .width;
        // EX-1: pixels back to the design pixels `scaled` takes.
        let design = f32::from(width) / f32::from(rem).max(1.) * 16.;
        let mut element = self
            .build
            .take()
            .map_or_else(|| gpui::Empty.into_any_element(), |build| build(design));
        (element.request_layout(window, cx), element)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut Self::RequestLayoutState,
        (): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

/// A one-line text whose baseline GPUI paints at `baseline` below the top
/// of its box, rounded to the device pixel: the line is laid out and cut
/// as the text alone would be, and moved only when it is painted.
pub(crate) struct OnBaseline {
    text: StyledText,
    /// The baseline below the top of the box, or for `None` the baseline
    /// of a line in the text style the text stands in ([`line_baseline`]).
    baseline: Option<Rems>,
    /// Whether the text is all in the monospace face and may be cut short
    /// ([`OnBaseline::cut_as_mono`]).
    mono: bool,
    /// The name the test build records the painted baseline under.
    #[cfg(test)]
    probe: Option<String>,
}

/// `text` with its baseline at `baseline` below the top of its box. `probe`
/// names it for the tests, which read the device row its baseline is
/// painted on; other builds drop it.
pub(crate) fn on_baseline(
    text: StyledText,
    baseline: Rems,
    #[cfg_attr(not(test), expect(unused_variables, reason = "only tests read probes"))]
    probe: impl FnOnce() -> String,
) -> OnBaseline {
    OnBaseline {
        text,
        baseline: Some(baseline),
        mono: false,
        #[cfg(test)]
        probe: Some(probe()),
    }
}

/// `text` with its baseline where a line of the text style it stands in
/// has it ([`line_baseline`]), so texts in the sans and the monospace face
/// that stand side by side in boxes of one line's height share one device
/// pixel row: the pieces of a text whose identifiers wrap whole (D130).
pub(crate) fn on_line_baseline(
    text: StyledText,
    #[cfg_attr(not(test), expect(unused_variables, reason = "only tests read probes"))]
    probe: impl FnOnce() -> String,
) -> OnBaseline {
    OnBaseline {
        text,
        baseline: None,
        mono: false,
        #[cfg(test)]
        probe: Some(probe()),
    }
}

/// The baseline of a line in the text style `window` holds, below the
/// line's top: the lower of the style's own face and the monospace face,
/// at the style's size and line height, from the fonts' metrics, as
/// [`HeadBaseline`] takes the head's.
fn line_baseline(window: &Window) -> Pixels {
    let style = window.text_style();
    let rem = window.rem_size();
    let size = style.font_size.to_pixels(rem);
    let line = f32::from(style.line_height_in_pixels(rem));
    let own = style.font();
    let mono = gpui::Font {
        family: fonts::code(),
        ..own.clone()
    };
    let system = window.text_system();
    let lowest = [own, mono]
        .iter()
        .map(|face| {
            let id = system.resolve_font(face);
            baseline(
                line,
                f32::from(system.ascent(id, size)),
                f32::from(system.descent(id, size)).abs(),
            )
        })
        .fold(0., f32::max);
    px(lowest)
}

impl OnBaseline {
    /// For a text that is all in the monospace face. GPUI looks for the
    /// place to cut a line in the face around the text, not the text's own:
    /// in a narrower one the text seems to fit, gets no ellipsis and loses
    /// its last characters at the edge (B499). The baseline stays the one
    /// of the face around it.
    pub(crate) const fn cut_as_mono(mut self) -> Self {
        self.mono = true;
        self
    }

    /// Where GPUI draws the baseline of the laid-out line below the top it
    /// is painted from, as `text_system/line.rs` does: from the shaped
    /// line's own ascent and descent. `None` before layout or for no line.
    fn drawn_baseline(&self) -> Option<Pixels> {
        let layout = self.text.layout();
        let line = layout.line_layouts().into_iter().next()?;
        let shaped = &line.unwrapped_layout;
        let line_height = layout.line_height();
        Some((line_height - shaped.ascent - shaped.descent) / 2. + shaped.ascent)
    }
}

/// The device row GPUI paints a glyph whose baseline is at `y` on: it
/// rounds half toward zero (gpui 0.3.0, `Window::paint_glyph`).
#[cfg(test)]
pub(crate) fn device_row(y: Pixels, scale_factor: f32) -> f32 {
    let at = f32::from(y) * scale_factor;
    (at.abs() - 0.5).ceil().copysign(at)
}

impl Element for OnBaseline {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let face = self.mono.then(|| TextStyleRefinement {
            font_family: Some(fonts::code()),
            ..TextStyleRefinement::default()
        });
        window.with_text_style(face, |window| {
            self.text.request_layout(id, inspector_id, window, cx)
        })
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let moved = self.drawn_baseline().map_or(bounds, |drawn| {
            let scale = window.scale_factor();
            let below = self.baseline.map_or_else(
                || line_baseline(window),
                |baseline| baseline.to_pixels(window.rem_size()),
            );
            let wanted = bounds.origin.y + below;
            // The device row the baseline is to fall on, back in logical
            // pixels; the line's top is moved so its own baseline lands
            // there, whatever its ascent.
            let row = px((f32::from(wanted) * scale).round() / scale);
            Bounds {
                origin: point(bounds.origin.x, row - drawn),
                size: bounds.size,
            }
        });
        self.text
            .prepaint(id, inspector_id, moved, request_layout, window, cx);
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        #[cfg(test)]
        if let (Some(probe), Some(drawn)) = (&self.probe, self.drawn_baseline()) {
            let top = self.text.layout().bounds().origin.y;
            let row = device_row(top + drawn, window.scale_factor());
            probes::record(probe, row, self.text.layout().text());
        }
        self.text.paint(
            id,
            inspector_id,
            bounds,
            request_layout,
            prepaint,
            window,
            cx,
        );
    }
}

/// The device rows the last frames painted each probed baseline on, for
/// the tests: read from the laid-out line GPUI paints, not from the row
/// [`OnBaseline`] asked for.
#[cfg(test)]
pub(crate) mod probes {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static ROWS: RefCell<HashMap<String, f32>> = RefCell::new(HashMap::new());
        static TEXTS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    }

    /// Records the device row `probe`'s baseline was painted on, and its
    /// text as it was cut.
    pub(crate) fn record(probe: &str, row: f32, text: String) {
        ROWS.with(|rows| rows.borrow_mut().insert(probe.to_owned(), row));
        TEXTS.with(|texts| texts.borrow_mut().insert(probe.to_owned(), text));
    }

    /// The text last painted for `probe`, with the ellipsis where it was
    /// cut short.
    pub(crate) fn text(probe: &str) -> Option<String> {
        TEXTS.with(|texts| texts.borrow().get(probe).cloned())
    }

    /// The device row `probe`'s baseline was last painted on.
    pub(crate) fn row(probe: &str) -> Option<f32> {
        ROWS.with(|rows| rows.borrow().get(probe).copied())
    }

    /// Forgets every recorded row, before a frame is drawn afresh.
    pub(crate) fn clear() {
        ROWS.with(|rows| rows.borrow_mut().clear());
        TEXTS.with(|texts| texts.borrow_mut().clear());
    }
}
