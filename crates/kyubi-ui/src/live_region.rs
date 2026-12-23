// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A live region: text a screen reader speaks when it changes, without the
//! focus moving to it
//! ([ui-and-keyboard.md, Accessibility](../../../docs/ui-and-keyboard.md#accessibility)).
//!
//! GPUI has no live-region API (Q66), so [`LiveRegion`] is kyubi's own
//! element on GPUI's two accessibility hooks: role `Status`, AccessKit's
//! `live` polite or assertive, and the text as both label and value.
//!
//! Two things in the window speak through one: the announcer
//! (`workspace/announcer.rs`), and [`selection`], which says what the arrow
//! keys chose in a list that is steered from a text field. GPUI lets an
//! element claim the focus of the element the keys are in only from inside
//! it (`aria_active_descendant`), and such a list stands beside the field,
//! so without this a reader said nothing as the choice moved (B341).

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, FocusHandle, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Role, SharedString, Styled, Window, div,
};

/// What every other text ends in for the accessibility tree, so that the
/// same words said again are a change: the platforms' adapters tell a
/// screen reader of changes alone, so "Message not sent" twice in a row was
/// spoken once (B340). Nobody hears a no-break space.
const AGAIN: char = '\u{a0}';

/// A `Status` node whose text a screen reader speaks when it changes,
/// politely or at once.
pub struct LiveRegion {
    /// Its `accessibility_id`.
    id: &'static str,
    /// Its label while it has said nothing: a `Status` node always has one.
    empty: &'static str,
    text: SharedString,
    assertive: bool,
    again: bool,
    /// The field that must hold the focus for the region to be there.
    field: Option<FocusHandle>,
    /// Whether that field did not hold it when the frame was laid out.
    absent: bool,
}

impl LiveRegion {
    /// A region that says `text`. It draws nothing: what a screen reader is
    /// told, a sighted user sees where it happened (D420).
    pub fn new(id: &'static str, empty: &'static str, text: SharedString) -> Self {
        Self {
            id,
            empty,
            text,
            assertive: false,
            again: false,
            field: None,
            absent: false,
        }
    }

    /// Whether the reader stops what it says for this.
    #[must_use]
    pub fn assertive(mut self, assertive: bool) -> Self {
        self.assertive = assertive;
        self
    }

    /// Turned over with each text by a caller that may say the same one
    /// twice.
    #[must_use]
    pub fn again(mut self, again: bool) -> Self {
        self.again = again;
        self
    }

    /// There only while the focus is in `field`, for a list that has a
    /// focus of its own too, whose chosen entry is then the focused one.
    #[must_use]
    pub fn typing_in(mut self, field: FocusHandle) -> Self {
        self.field = Some(field);
        self
    }

    /// The text the accessibility tree carries.
    fn spoken(&self) -> String {
        let mut spoken = self.text.to_string();
        if self.again && !spoken.is_empty() {
            spoken.push(AGAIN);
        }
        spoken
    }
}

/// What the arrow keys chose in a list steered from a text field: the
/// entry's name, then its place among `count` counted from 1. Its place is
/// spoken because two entries may share a name, and because a reader says
/// it of a focused option too.
///
/// Assertive, so that holding an arrow key says the entry it stops on and
/// not each one it passed. Nothing for an empty list.
pub fn selection(
    id: &'static str,
    name: Option<&str>,
    at: usize,
    count: usize,
) -> Option<LiveRegion> {
    let name = name?;
    Some(LiveRegion {
        id,
        empty: "Selection",
        text: format!("{name}, {} of {count}", at.saturating_add(1)).into(),
        assertive: true,
        again: false,
        field: None,
        absent: false,
    })
}

impl LiveRegion {
    /// What the chosen entry of [`selection`] is, said after its place:
    /// a list whose entries are ticked says whether this one is.
    #[must_use]
    pub fn stating(mut self, state: &str) -> Self {
        self.text = format!("{}; {state}", self.text).into();
        self
    }
}

impl Element for LiveRegion {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Name(self.id.into()))
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        self.absent = self.field.as_ref().is_some_and(|f| !f.is_focused(window));
        // Takes no room and no gap of the column it stands in.
        let mut inner = div().absolute().size_0().into_any_element();
        let layout = inner.request_layout(window, cx);
        (layout, inner)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        inner: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        inner.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        inner: &mut AnyElement,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        inner.paint(window, cx);
    }

    fn a11y_role(&self) -> Option<Role> {
        (!self.absent).then_some(Role::Status)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        // A reader speaks a live region's changes, not its first state.
        if self.text.is_empty() {
            node.set_label(self.empty.to_owned());
        } else {
            node.set_label(self.spoken());
        }
        node.set_value(self.spoken());
        node.set_live(if self.assertive {
            accesskit::Live::Assertive
        } else {
            accesskit::Live::Polite
        });
        node.set_author_id(self.id.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::{LiveRegion, selection};

    /// The label and the value a region writes, and how it is spoken.
    fn written(region: &LiveRegion) -> (Option<String>, Option<String>, Option<accesskit::Live>) {
        let mut node = accesskit::Node::new(accesskit::Role::Status);
        gpui::Element::write_a11y_info(region, &mut node);
        (
            node.label().map(str::to_owned),
            node.value().map(str::to_owned),
            node.live(),
        )
    }

    /// The same words said twice are two texts to the accessibility tree,
    /// which tells a screen reader of changes alone (B340), and they sound
    /// the same.
    #[test]
    fn the_same_words_again_are_a_change() {
        let said = |again| {
            written(
                &LiveRegion::new(
                    "kyubi.announcer",
                    "Announcements",
                    "Message not sent".into(),
                )
                .again(again),
            )
        };
        let (first, second) = (said(false), said(true));
        assert_ne!(first.0, second.0);
        assert_ne!(first.1, second.1);
        for (label, value, _) in [first, second] {
            assert_eq!(label, value);
            assert_eq!(label.as_deref().map(str::trim), Some("Message not sent"));
        }
    }

    /// A region that has said nothing has its name for a label and an empty
    /// value, whichever turn it is.
    #[test]
    fn a_silent_region_has_a_name() {
        for again in [false, true] {
            let region =
                LiveRegion::new("kyubi.announcer", "Announcements", "".into()).again(again);
            assert_eq!(
                written(&region),
                (
                    Some("Announcements".to_owned()),
                    Some(String::new()),
                    Some(accesskit::Live::Polite)
                )
            );
        }
    }

    /// The choice is spoken with its place, at once, and an empty list has
    /// none.
    #[test]
    fn a_choice_is_spoken_with_its_place() {
        let chosen = selection("kyubi.palette.selection", Some("Find a room"), 2, 40)
            .map(|region| written(&region));
        assert_eq!(
            chosen,
            Some((
                Some("Find a room, 3 of 40".to_owned()),
                Some("Find a room, 3 of 40".to_owned()),
                Some(accesskit::Live::Assertive)
            ))
        );
        assert!(selection("kyubi.palette.selection", None, 0, 0).is_none());
        let ticked = selection("kyubi.broadcast.selection", Some("Garden"), 0, 2)
            .map(|region| written(&region.stating("ticked")).0);
        assert_eq!(ticked, Some(Some("Garden, 1 of 2; ticked".to_owned())));
    }
}
