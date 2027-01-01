// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A line that begins with a name and goes on with a text, each cut where
//! its part of the line ends
//! ([D452](../../../../docs/architecture.md#decision-records)).
//!
//! A flex row cannot do this: it gives a name that is cut all the width it
//! was allowed, and the cut name is narrower than that by up to a few
//! letters, so a gap stands before the text (B395). Here the name is laid
//! out first, and the text begins where its last glyph ends.
//!
//! In the navigator the name is a message's sender, or a space's before the
//! message somebody wrote in it
//! ([D454](../../../../docs/architecture.md#decision-records)).

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Div, Element, ElementId, GlobalElementId,
    InspectorElementId, InteractiveElement as _, IntoElement, LayoutId, Pixels, Rems, Stateful,
    Style, Styled as _, StyledText, TextLayout, TextStyleRefinement, Window, div, point, px,
    relative, size,
};

/// The name at the beginning of a line.
pub(super) struct Sender {
    /// The name, with the text style it is drawn and cut in.
    name: AnyElement,
    laid_out: TextLayout,
    style: TextStyleRefinement,
    /// What the tests call its place.
    probe: String,
}

impl Sender {
    /// `text`, drawn as `draw` makes it.
    pub(super) fn new<E: IntoElement>(
        text: StyledText,
        draw: impl FnOnce(StyledText) -> E,
        style: TextStyleRefinement,
        probe: String,
    ) -> Self {
        Self {
            laid_out: text.layout().clone(),
            name: draw(text).into_any_element(),
            style,
            probe,
        }
    }
}

/// Which part has a line alone that is too narrow for both.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Keeps {
    Name,
    Text,
}

/// The line: `sender` takes at most `most` of its width, and where less than
/// `least` would remain for `text`, only the part that `keeps` names is
/// drawn.
pub(super) struct SenderLine {
    pub(super) sender: Option<Sender>,
    /// The text in the box it is drawn in, which gets its width here.
    pub(super) text: Option<Stateful<Div>>,
    pub(super) most: f32,
    pub(super) least: Rems,
    pub(super) keeps: Keeps,
}

/// What is drawn: the name and the text, unless one is left out.
pub(super) struct Placed {
    sender: Option<Sender>,
    /// The places the tests read, and the text.
    boxes: Vec<AnyElement>,
}

impl Element for SenderLine {
    type RequestLayoutState = ();
    type PrepaintState = Placed;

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
    ) -> (LayoutId, ()) {
        let style = Style {
            size: size(relative(1.).into(), relative(1.).into()),
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Placed {
        let Bounds { origin, size: line } = bounds;
        let within = |width| {
            size(
                AvailableSpace::Definite(width),
                AvailableSpace::Definite(line.height),
            )
        };
        let mut boxes = Vec::new();
        let mut taken = px(0.);
        let least = self.least.to_pixels(window.rem_size());
        let mut text = self.text.take();
        let sender = self.sender.take().and_then(|mut sender| {
            let style = Some(sender.style.clone());
            let mut lay_out = |most: Pixels, window: &mut Window| {
                window.with_text_style(style.clone(), |window| {
                    sender.name.layout_as_root(within(most), window, cx);
                    let lines = sender.laid_out.line_layouts();
                    lines.first().map_or(px(0.), |line| line.width())
                })
            };
            let mut width = lay_out(line.width * self.most, window);
            if width + least > line.width {
                if self.keeps == Keeps::Text {
                    return None;
                }
                text = None;
                width = lay_out(line.width, window);
            }
            window.with_text_style(style, |window| sender.name.prepaint_at(origin, window, cx));
            taken = width;
            let probe = std::mem::take(&mut sender.probe);
            let place = div().w(width).h_full().debug_selector(|| probe);
            boxes.push((origin, place.into_any_element()));
            Some(sender)
        });
        let rest = text.map(|text| {
            let text = text.w(line.width - taken).truncate();
            (point(origin.x + taken, origin.y), text.into_any_element())
        });
        let boxes = boxes.into_iter().chain(rest).map(|(at, mut part)| {
            part.layout_as_root(within(line.width), window, cx);
            part.prepaint_at(at, window, cx);
            part
        });
        Placed {
            sender,
            boxes: boxes.collect(),
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        placed: &mut Placed,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(sender) = &mut placed.sender {
            window.with_text_style(Some(sender.style.clone()), |window| {
                sender.name.paint(window, cx);
            });
        }
        for part in &mut placed.boxes {
            part.paint(window, cx);
        }
    }
}
