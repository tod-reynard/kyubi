// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A timeline row's notes (D138): what its head says of the row besides
//! its sender and time, each drawn as a small symbolic icon before the
//! time, which always comes last. The notes, in their order: the SDK's
//! shield (D135), edited, pinned, the key pool's (D46), and the send state
//! of a local echo. Each icon is a `Status` node of its own, labelled with
//! its kind and never a Matrix identifier, and its tooltip gives the note's
//! whole text, with an identifier in it in the monospace face, escaped
//! (D123, D124). `timeline::ShowRowNotes` says the selected row's notes in
//! the status line.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Role, SharedString, div};
use kyubi_matrix::account::rows::{RowPool, SendState, TimelineRow};

use super::head_line::HeadText;
use super::id_draw::{self, Drawn};
use super::navigator_view::{drawn_tip, id_ranges};
use super::trust_mark::{self, Level};
use super::{Workspace, head_line, row_actions};
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::theme::{Mark, Tokens, fonts, mark_icon, scaled};

/// The size of a note's icon, in design pixels.
const MARK: f32 = 11.;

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

/// One note of a row: its kind, its whole text and the identifiers the
/// text names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Note {
    pub(super) kind: Kind,
    /// What the tooltip and the status line say.
    pub(super) text: String,
    /// The identifiers in `text`, drawn in the monospace face (D123).
    pub(super) ids: Vec<String>,
}

impl Note {
    fn plain(kind: Kind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            ids: Vec::new(),
        }
    }

    /// The note's tooltip as drawn: its text, each identifier in it in
    /// the monospace face and escaped (D123, D124), then a line naming
    /// each escaped character (D130).
    pub(super) fn tip(&self) -> Drawn {
        let ids: Vec<&str> = self.ids.iter().map(String::as_str).collect();
        id_draw::tip_text(&self.text, &id_ranges(&self.text, &ids))
    }

    /// The note's icon in the head of row `key` in panel `p` of `view`.
    pub(super) fn element(&self, view: &str, p: u64, key: u64, t: &Tokens) -> AnyElement {
        let name = self.kind.name();
        div()
            .id(SharedString::from(format!("{name}-{p}-{key}")))
            .role(Role::Status)
            .aria_label(self.kind.label())
            .accessibility_id(format!("kyubi.panel.{view}.{p}.row.{key}.{name}"))
            .tooltip(drawn_tip(self.tip()))
            .flex_none()
            .h(scaled(head_line::LINE))
            .flex()
            .items_center()
            .debug_selector(move || format!("row-{p}-{key}-{name}"))
            .child(self.kind.drawn(t))
            .into_any_element()
    }
}

/// The notes' texts as the status line says them, and then who has read up
/// to the row (D185), or the words for a row without any of either.
pub(super) fn said(notes: &[Note], readers: Option<String>) -> String {
    let texts: Vec<&str> = notes.iter().map(|n| n.text.as_str()).collect();
    let notes = (!texts.is_empty()).then(|| format!("Notes: {}", texts.join("; ")));
    match (notes, readers) {
        (None, None) => "The selected row has no notes".to_owned(),
        (Some(said), None) | (None, Some(said)) => said,
        (Some(notes), Some(readers)) => format!("{notes}. {readers}"),
    }
}

impl Workspace {
    /// The notes of row `r` of panel `p`, in the order its head draws them. The key
    /// pool's names the decrypting account for `reader`: by its drawn name
    /// in a tooltip, by its label in the status line, which the
    /// accessibility tree reads too.
    pub(super) fn row_notes(&self, p: u64, reader: Reader, r: &TimelineRow) -> Vec<Note> {
        let mut notes = Vec::new();
        if let Some((level, words)) = trust_mark::of(r) {
            notes.push(Note::plain(
                Kind::Shield(level, words),
                trust_mark::capitalised(words),
            ));
        }
        if r.edited {
            notes.push(Note::plain(Kind::Edited, "Edited"));
        }
        if r.pinned && self.pins_shown_in(p) {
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
            });
        }
        let at = self
            .panel_numbered(p)
            .and_then(|panel| self.message_panel(panel));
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

    /// `timeline::ShowRowNotes`: says the selected row's notes in the
    /// status line, as their tooltips do, and its readers.
    pub(super) fn show_row_notes(&mut self, cx: &mut Context<'_, Self>) {
        let Some(row) = self.chosen_row(cx) else {
            return;
        };
        let readers = self.readers_said(self.layout.focused_panel(), row.key, cx);
        let panel = self.layout.focused_panel().raw();
        let notes = self.row_notes(panel, Reader::Tree, &row);
        self.status = Some(said(&notes, readers).into());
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
        assert_eq!(said(&notes, None), line);
        assert_eq!(said(&[], None), "The selected row has no notes");
        let readers = || Some("Read by Carol".to_owned());
        assert_eq!(said(&[], readers()), "Read by Carol");
        assert_eq!(said(&notes, readers()), format!("{line}. Read by Carol"));
    }
}
