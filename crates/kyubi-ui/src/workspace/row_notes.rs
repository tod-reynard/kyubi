// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A timeline row's notes (D138): what is said of the row besides its
//! sender and time, each drawn as a small symbolic icon. The notes, in
//! their order: the SDK's shield (D135), edited, pinned, the key pool's
//! (D46), and the send state of a local echo. Each has the place of what
//! it speaks of ([`placed`], D703): the message, its sending or its
//! encryption. Each icon is a `Status` node of its own, labelled with
//! its kind and never a Matrix identifier, and its tooltip gives the note's
//! whole text, with an identifier in it in the monospace face, escaped
//! (D123, D124). `timeline::ShowRowNotes` says the selected row's notes in
//! the status line.

use std::cell::RefCell;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, Display, Div, Element, ElementId,
    GlobalElementId, InspectorElementId, LayoutId, Pixels, Position, Role, SharedString, Size,
    Style, TextLayout, Window, div, point, size,
};
use kyubi_matrix::account::rows::{RowContent, RowKey, RowPool, SendState, TimelineRow};

use super::head_line::HeadText;
use super::id_draw::{self, Drawn};
use super::navigator_view::id_ranges;
use super::timeline_view::row_side;
use super::trust_mark::{self, Level};
use super::whole_time;
use super::{Workspace, row_actions};
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::theme::{Mark, Tokens, fonts, mark_icon, scaled};

/// The size of a note's icon, in design pixels.
const MARK: f32 = 11.;

/// The gap before a note after a text, in design pixels.
const ABOUT_GAP: f32 = 6.;

/// The gap between two of a row's marks, and between them and what stands
/// beside them.
pub(super) const MARK_GAP: f32 = 8.;

/// A place as wide as `notes` icons and then `time` are in a row's head,
/// with nothing drawn in it: what floats over the head stands beside this,
/// so that it neither covers a mark nor takes the pointer from it.
pub(super) fn marks_apart(notes: usize, time: Option<String>) -> Div {
    let (_, _, size) = HeadText::Time.face();
    div()
        .invisible()
        .flex_none()
        .flex()
        .flex_row()
        .gap_x(scaled(MARK_GAP))
        .font_family(fonts::code())
        .text_size(scaled(size))
        .children((0..notes).map(|_| div().flex_none().w(scaled(MARK))))
        .children(time.map(|time| div().flex_none().child(time)))
}

/// What a note says of its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The SDK's shield, red or grey, with the words for its code.
    Shield(Level, &'static str),
    /// The message was edited.
    Edited,
    /// The room's pinned events hold it.
    Pinned,
    /// Another account of the profile decrypted it with its keys (D46).
    Pool,
    /// Its file gives something away, as a moderator asked to be told
    /// (D582).
    Exposed,
    /// The local echo is being sent.
    Sending,
    /// The local echo was not sent, and why.
    NotSent(&'static str),
    /// It arrived long after it was sent (D701).
    Late,
}

impl Kind {
    /// The note's name in its accessibility ID (`.row.<k>.<name>`) and its
    /// debug selector. The shared-key badge and the send state keep the
    /// names they had as text (ui-and-keyboard.md, Accessibility).
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Shield(..) => "shield",
            Self::Edited => "edited",
            Self::Pinned => "pinned",
            Self::Pool => "badge",
            Self::Exposed => "exposes",
            Self::Sending | Self::NotSent(_) => "send",
            Self::Late => "late",
        }
    }

    /// The icon that stands for the note.
    pub(super) const fn icon(self) -> Icon {
        match self {
            Self::Shield(..) => Icon::ShieldWarning,
            Self::Edited => Icon::Pencil,
            Self::Pinned => Icon::Pin,
            Self::Pool => Icon::Key,
            Self::Exposed => Icon::Eye,
            Self::Sending => Icon::Clock,
            Self::NotSent(_) => Icon::Warning,
            Self::Late => Icon::Late,
        }
    }

    /// The icon's accessibility label: the note's kind, in words that hold
    /// no identifier.
    pub(super) fn label(self) -> String {
        match self {
            Self::Shield(_, words) => format!("warning: {words}"),
            Self::Edited => "edited".to_owned(),
            Self::Pinned => "pinned".to_owned(),
            Self::Pool => "decrypted with another account's keys".to_owned(),
            Self::Exposed => "its file holds metadata".to_owned(),
            Self::Sending => "sending".to_owned(),
            Self::NotSent(why) => format!("not sent: {why}"),
            Self::Late => "arrived late".to_owned(),
        }
    }

    /// The icon as it is drawn. A security note keeps a colour that is seen
    /// at a glance and is Kyubi's own in every theme (D885): the red shield
    /// that of what is broken, the key pool's and a file's that of what needs
    /// care. Every other note is muted.
    fn drawn(self, t: &Tokens) -> AnyElement {
        let mark = match self {
            Self::Shield(Level::Red, _) => Mark::Broken,
            Self::Pool | Self::Exposed => Mark::Careful,
            _ => {
                return icon(self.icon(), MARK)
                    .text_color(t.text_muted)
                    .into_any_element();
            }
        };
        mark_icon(t, self.icon(), MARK, mark, &t.row_grounds())
    }
}

/// The shield of `level` with a small key on its corner: a message with a
/// shield that another account's keys decrypted (D1430). The shield is drawn
/// as it is alone, in its size and colour, and the key in its own.
fn shield_and_key(t: &Tokens, level: Level) -> AnyElement {
    // Their files are drawn on a grid of 30 units, on which the shield has
    // the 24 it has alone.
    const SIZE: f32 = MARK * 30. / 24.;
    let shield = match level {
        Level::Red => mark_icon(t, Icon::ShieldWithKey, SIZE, Mark::Broken, &t.row_grounds()),
        Level::Grey => icon(Icon::ShieldWithKey, SIZE)
            .text_color(t.text_muted)
            .into_any_element(),
    };
    let key = mark_icon(t, Icon::KeyOfShield, SIZE, Mark::Careful, &t.row_grounds());
    // It takes the shield's place, so that shields stand under each other.
    div()
        .relative()
        .flex_none()
        .size(scaled(MARK))
        .debug_selector(|| "shield-and-key".to_owned())
        .child(div().absolute().top_0().left_0().child(shield))
        .child(div().absolute().top_0().left_0().child(key))
        .into_any_element()
}

/// A row's notes where they are drawn (D703).
#[derive(Default)]
pub(super) struct Placed {
    /// What is said of the message itself: after its text.
    pub(super) about: Vec<Note>,
    /// That it arrived late: before its time.
    pub(super) late: Option<Note>,
    /// How far the sending is: where the readers stand once it is sent.
    pub(super) sending: Vec<Note>,
    /// What is said of its encryption: in a column of its own at the row's
    /// right edge.
    pub(super) lock: Option<Note>,
}

/// Where each of a row's `notes` is drawn. The key pool's note goes into the
/// shield, where a row has both, since they have one place.
pub(super) fn placed(notes: Vec<Note>) -> Placed {
    let mut at = Placed::default();
    for note in notes {
        match (note.kind, &mut at.lock) {
            (Kind::Edited | Kind::Pinned | Kind::Exposed, _) => at.about.push(note),
            (Kind::Sending | Kind::NotSent(_), _) => at.sending.push(note),
            (Kind::Late, _) => at.late = Some(note),
            (Kind::Shield(..) | Kind::Pool, Some(lock)) => {
                lock.text = format!("{}\n{}", lock.text, note.text);
                lock.ids.extend(note.ids);
                lock.also = Some(note.kind);
            }
            (Kind::Shield(..) | Kind::Pool, lock) => *lock = Some(note),
        }
    }
    at
}

/// The right side of a row, with the `note` of its encryption in its middle
/// or empty: as wide on every row, so that they stand under each other, and
/// as wide as the left one (D1430).
pub(super) fn lock_side(note: Option<AnyElement>) -> Div {
    div()
        .flex_none()
        .w(scaled(row_side()))
        .flex()
        .justify_center()
        .children(note)
}

/// How wide the marks of `sending` are beside a row's readers, with the gap
/// after each, in design pixels.
pub(super) fn sending_width(sending: usize) -> f32 {
    f32::from(u8::try_from(sending).unwrap_or(u8::MAX)) * (MARK + MARK_GAP)
}

/// How wide the `notes` after a text are, with the gap before each, in
/// design pixels.
pub(super) fn about_width(notes: usize) -> f32 {
    f32::from(u8::try_from(notes).unwrap_or(u8::MAX)) * (MARK + ABOUT_GAP)
}

/// `body` with the notes `about` it after the last word of its text, whose
/// layout is `end`. A body that ends with something else, as a picture, has
/// them beside it at its foot.
pub(super) fn after_text(body: AnyElement, end: Option<TextLayout>, about: Vec<AnyElement>) -> Div {
    let wide = about_width(about.len());
    let about = div()
        .flex()
        .flex_row()
        .gap_x(scaled(ABOUT_GAP))
        .children(about);
    match end {
        Some(end) => div()
            .relative()
            // Its lines leave them their place, wherever the last one ends.
            .pr(scaled(wide))
            .child(body)
            .child(AtEnd {
                end,
                child: about.into_any_element(),
            }),
        None => div()
            .flex()
            .flex_row()
            .items_end()
            .gap_x(scaled(ABOUT_GAP))
            .child(div().flex_initial().min_w_0().child(body))
            .child(about.flex_none()),
    }
}

/// `child` after the last word of the text laid out in `end`, and in the
/// middle of its last line. It is prepainted after the text, takes no space,
/// and is drawn over what is there.
struct AtEnd {
    end: TextLayout,
    child: AnyElement,
}

/// A line under the text laid out in `end`, `line` high and empty, where the
/// last line of the text leaves less than `room` free, and nothing where it
/// leaves that much, both in design pixels. It is laid out after the text.
pub(super) struct RoomAtEnd {
    pub(super) end: TextLayout,
    pub(super) room: f32,
    pub(super) line: f32,
}

impl Element for RoomAtEnd {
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
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, ()) {
        let rem = window.rem_size();
        let end = self.end.clone();
        let room = scaled(self.room).to_pixels(rem);
        let line = scaled(self.line).to_pixels(rem);
        let lay = move |known: Size<Option<Pixels>>, free: Size<AvailableSpace>| {
            let width = known.width.or(match free.width {
                AvailableSpace::Definite(width) => Some(width),
                AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
            });
            let full = width.is_some_and(|width| last_width(&end) + room > width);
            size(Pixels::ZERO, if full { line } else { Pixels::ZERO })
        };
        let id = window
            .request_measured_layout(Style::default(), move |known, free, _, _| lay(known, free));
        (id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        (): &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
}

/// How wide the last of the lines is that the end of a text was wrapped
/// into.
fn last_width(end: &TextLayout) -> Pixels {
    end.line_layouts()
        .last()
        .map_or_else(Pixels::default, |line| {
            let from = line.wrap_boundaries.last().and_then(|at| {
                let run = line.unwrapped_layout.runs.get(at.run_ix)?;
                Some(run.glyphs.get(at.glyph_ix)?.position.x)
            });
            line.unwrapped_layout.width - from.unwrap_or_default()
        })
}

impl Element for AtEnd {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child = self.child.request_layout(window, cx);
        let style = Style {
            position: Position::Absolute,
            display: Display::Flex,
            ..Style::default()
        };
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        let size = window.layout_bounds(*child).size;
        let (text, line) = (self.end.bounds(), self.end.line_height());
        let gap = scaled(ABOUT_GAP).to_pixels(window.rem_size());
        let origin = point(
            text.left() + last_width(&self.end) + gap,
            text.bottom() - (line + size.height) / 2.,
        );
        let origin = point(origin.x.round(), origin.y.round());
        window.with_element_offset(origin - bounds.origin, |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _child: &mut LayoutId,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// The text that ends the body of the row drawn last, if one does: the
/// panel, the row and the text's layout.
pub(super) type TextEnd = RefCell<Option<((u64, RowKey), TextLayout)>>;

/// One note of a row: its kind, its whole text and the identifiers the
/// text names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Note {
    pub(super) kind: Kind,
    /// What the tooltip and the status line say.
    pub(super) text: String,
    /// The identifiers in `text`, drawn in the monospace face (D123).
    pub(super) ids: Vec<String>,
    /// The kind of a second note its text holds too ([`placed`]).
    pub(super) also: Option<Kind>,
}

impl Note {
    fn plain(kind: Kind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            ids: Vec::new(),
            also: None,
        }
    }

    /// Its icon's accessibility label.
    fn label(&self) -> String {
        match self.also {
            Some(also) => format!("{}, {}", self.kind.label(), also.label()),
            None => self.kind.label(),
        }
    }

    /// The note's tooltip as drawn: its text, each identifier in it in
    /// the monospace face and escaped (D123, D124), then a line naming
    /// each escaped character (D130).
    pub(super) fn tip(&self) -> Drawn {
        let ids: Vec<&str> = self.ids.iter().map(String::as_str).collect();
        id_draw::tip_text(&self.text, &id_ranges(&self.text, &ids))
    }

    /// Whether it is a red shield.
    pub(super) const fn is_broken(&self) -> bool {
        matches!(self.kind, Kind::Shield(Level::Red, _))
    }

    /// The note's icon in row `key` of panel `p` of `view`, in the middle of
    /// a line of `high` design pixels.
    pub(super) fn element(
        &self,
        (view, p, key): (&str, u64, u64),
        high: f32,
        ws: &Workspace,
    ) -> AnyElement {
        let name = self.kind.name();
        div()
            .id(SharedString::from(format!("{name}-{p}-{key}")))
            .role(Role::Status)
            .aria_label(self.label())
            .accessibility_id(format!("kyubi.panel.{view}.{p}.row.{key}.{name}"))
            .tooltip(ws.drawn_tip(self.tip()))
            .flex_none()
            .h(scaled(high))
            .flex()
            .items_center()
            .debug_selector(move || format!("row-{p}-{key}-{name}"))
            .child(match (self.kind, self.also) {
                (Kind::Shield(level, _), Some(Kind::Pool)) => shield_and_key(&ws.tokens, level),
                (kind, _) => kind.drawn(&ws.tokens),
            })
            .into_any_element()
    }
}

/// When the message was sent, whole (D702), then the notes' texts as the
/// status line says them, and then who has read up to the row (D185), or the
/// words for a row without any of them.
pub(super) fn said(sent: Option<String>, notes: &[Note], readers: Option<String>) -> String {
    let texts: Vec<&str> = notes.iter().map(|n| n.text.as_str()).collect();
    let notes = (!texts.is_empty()).then(|| format!("Notes: {}", texts.join("; ")));
    let all: Vec<String> = [sent, notes, readers].into_iter().flatten().collect();
    if all.is_empty() {
        return "The selected row has no notes".to_owned();
    }
    all.join(". ")
}

impl Workspace {
    /// The notes of row `r` of panel `p`, in the order the status line says
    /// them ([`placed`] has the drawn one). The key pool's names the
    /// decrypting account for `reader`: by its drawn name in a tooltip, by
    /// its label in the status line, which the accessibility tree reads too.
    /// `late` says whether it is marked as late (D701), which depends on the
    /// messages above it.
    pub(super) fn row_notes(
        &self,
        p: u64,
        reader: Reader,
        r: &TimelineRow,
        late: bool,
    ) -> Vec<Note> {
        let at = self
            .panel_numbered(p)
            .and_then(|panel| self.message_panel(panel));
        let mut notes = Vec::new();
        if late {
            // The status line has said the time before the notes.
            let came = at.and_then(|at| self.arrived.received(at.account, r));
            let words = match (came, reader) {
                (Some(_), Reader::Tree) => "Arrived late".to_owned(),
                (Some(came), Reader::Eye) => format!("Arrived late. {came}"),
                (None, _) => "Arrived late: it was sent before the messages above it".to_owned(),
            };
            notes.push(Note::plain(Kind::Late, words));
        }
        // Of a change whose kind is never encrypted there, that says nothing
        // (D1409).
        let says = match &r.content {
            RowContent::Change(change) => change.guarded,
            _ => true,
        };
        if says
            && let Some((level, words)) = trust_mark::of(r)
            && let Some((text, id)) = trust_mark::said(r, reader)
        {
            // A name or a user ID that comes first stays as it is written.
            let shared = r.source.as_deref().is_some_and(|s| s.shared.is_some());
            let named = shared && level == Level::Grey;
            notes.push(Note {
                kind: Kind::Shield(level, words),
                text: if named {
                    text
                } else {
                    trust_mark::capitalised(&text)
                },
                ids: id.into_iter().collect(),
                also: None,
            });
        }
        if r.edited {
            notes.push(Note::plain(Kind::Edited, "Edited"));
        }
        if r.pinned {
            notes.push(Note::plain(Kind::Pinned, "Pinned in this room"));
        }
        if let Some(RowPool::Shown { by, .. }) = r.pool {
            let (_, name) = self.decrypter(reader, by);
            let id = match reader {
                Reader::Eye => self
                    .accounts
                    .iter()
                    .find(|a| !a.removed && a.acct == by)
                    .and_then(|a| a.drawn_id())
                    .map(str::to_owned),
                Reader::Tree => None,
            };
            notes.push(Note {
                kind: Kind::Pool,
                text: row_actions::badge_text(&name),
                ids: id.into_iter().collect(),
                also: None,
            });
        }
        if let Some(kinds) = at.and_then(|at| self.marked_kinds((at.account, at.room), r)) {
            notes.push(Note::plain(
                Kind::Exposed,
                format!("Its file holds metadata that the room can read: {kinds}"),
            ));
        }
        match r.send_state {
            SendState::Sending => notes.push(Note::plain(Kind::Sending, "Sending")),
            SendState::Failed(failure) => notes.push(Note::plain(
                Kind::NotSent(failure.text()),
                format!("Not sent: {}", failure.text()),
            )),
            _ => {}
        }
        if let Some((text, failed)) = super::unsent::change_note(r) {
            let kind = failed.map_or(Kind::Sending, |why| Kind::NotSent(why.text()));
            notes.push(Note::plain(kind, trust_mark::capitalised(&text)));
        }
        notes
    }

    /// Notes that the text laid out in `end` ends the body of row `key` in
    /// panel `p`, or that no text does.
    pub(super) fn body_ends(&self, at: (u64, RowKey), end: Option<TextLayout>) {
        *self.text_end.borrow_mut() = end.map(|end| (at, end));
    }

    /// The text that ends the body of row `at`, which was just drawn.
    pub(super) fn body_end(&self, at: (u64, RowKey)) -> Option<TextLayout> {
        let (of, end) = self.text_end.borrow_mut().take()?;
        (of == at).then_some(end)
    }

    /// `timeline::ShowRowNotes`: says in the status line when the selected
    /// row was sent and its notes, as their tooltips do, and its readers.
    pub(super) fn show_row_notes(&mut self, cx: &mut Context<'_, Self>) {
        let Some((_, row)) = self.chosen_in_focus(cx) else {
            return;
        };
        let readers = self.readers_said(self.layout.focused_panel(), row.key, cx);
        let sent = row
            .time
            .and_then(|at| whole_time::said(whole_time::SENT, at));
        let received = self
            .message_panel(self.layout.focused_panel())
            .and_then(|at| self.arrived.received(at.account, &row));
        let times: Vec<String> = [sent, received].into_iter().flatten().collect();
        let sent = (!times.is_empty()).then(|| times.join(". "));
        let panel = self.layout.focused_panel().raw();
        let late = self.lists.late(panel, row.key);
        let notes = self.row_notes(panel, Reader::Tree, &row, late);
        self.status = Some(said(sent, &notes, readers).into());
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Note, said};
    use crate::workspace::trust_mark::Level;

    /// No note's label holds an identifier, whatever the text holds.
    #[test]
    fn a_note_s_label_names_its_kind() {
        for (kind, label) in [
            (
                Kind::Shield(Level::Red, "not encrypted"),
                "warning: not encrypted",
            ),
            (Kind::Edited, "edited"),
            (Kind::Pinned, "pinned"),
            (Kind::Pool, "decrypted with another account's keys"),
            (Kind::Exposed, "its file holds metadata"),
            (Kind::Sending, "sending"),
            (Kind::NotSent("too large"), "not sent: too large"),
            (Kind::Late, "arrived late"),
        ] {
            assert_eq!(kind.label(), label);
        }
    }

    #[test]
    fn the_status_line_says_every_note_in_order() {
        let notes = [
            Note::plain(Kind::Edited, "Edited"),
            Note::plain(Kind::Pinned, "Pinned in this room"),
        ];
        let line = "Notes: Edited; Pinned in this room";
        assert_eq!(said(None, &notes, None), line);
        assert_eq!(said(None, &[], None), "The selected row has no notes");
        let readers = || Some("Read by Carol".to_owned());
        assert_eq!(said(None, &[], readers()), "Read by Carol");
        let sent = Some("Sent on Monday".to_owned());
        assert_eq!(
            said(sent, &notes, readers()),
            format!("Sent on Monday. {line}. Read by Carol")
        );
    }
}
