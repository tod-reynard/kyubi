// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What draws a timeline row: a module's renderer or the generic fallback
//! ([features-and-mscs.md, Renderer registry](../../../docs/features-and-mscs.md#renderer-registry);
//! [The generic fallback](../../../docs/features-and-mscs.md#the-generic-fallback-and-view-source)).
//!
//! Every decision is `kyubi_core::renderer`'s (D15, RN-1 to RN-11): the key
//! a row is looked up by (`renderer_key`), whether its holder draws it
//! (`render_with`, asked before the renderer is called and again when it
//! reports a parse failure), which row of the fallback's table applies
//! (`fallback_row`), and that an event whose module is not active leaves a
//! row under every setting (`kyubi_core::switch::fallback_setting`, SW-4). This module converts the row and the registry into
//! the core's inputs and hands back the answer; `kyubi-ui` draws it.

use kyubi_core::gate::{GateReason, Resolution};
use kyubi_core::renderer::{
    FallbackFacts, FallbackReason, FallbackRow, Holder, Rendering, RowShape, UnsupportedEvents,
    fallback_row, render_with, renderer_key,
};
use kyubi_core::switch::fallback_setting;
use kyubi_matrix::account::rows::{FallbackText, RowContent, TimelineRow};

use crate::registry::Modules;
use crate::render::RendererEntry;
use crate::{ItemName, ModuleId};

/// The note the fallback adds when a renderer could not parse its row.
pub const PARSE_NOTE: &str = "could not parse";

/// What draws a row the core timeline does not draw itself.
#[derive(Clone, Copy)]
pub enum Choice<'a> {
    /// The renderer that holds the row's key: call it with the module's
    /// resolution, and ask [`parse_failed`] if it reports a parse failure.
    Renderer {
        /// The renderer.
        entry: &'a RendererEntry,
        /// Its module's resolution for the row's context.
        resolution: Resolution,
    },
    /// The generic fallback.
    Fallback(Fallback),
}

impl std::fmt::Debug for Choice<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Renderer { entry, .. } => f.debug_tuple("Renderer").field(entry).finish(),
            Self::Fallback(fallback) => f.debug_tuple("Fallback").field(fallback).finish(),
        }
    }
}

/// Why a module that would draw an event does not, in the row's context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Absent {
    /// Its switch is off there.
    Off,
    /// Nothing is resolved there yet.
    NotYet,
    /// The server, the network policy or the room does not allow it.
    Unavailable,
}

/// An event of a kind Kyubi knows, whose module is not active: what its
/// kind is called, and why the module does not draw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    /// What the module calls the events it draws.
    pub name: ItemName,
    /// Why it does not draw this one.
    pub absent: Absent,
}

/// The generic fallback's row for an event, with its note.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fallback {
    /// The row of the fallback's table.
    pub row: FallbackRow,
    /// The note, after a failed parse.
    pub note: Option<&'static str>,
    /// What the event is, when a module that is not active here knows it.
    pub known: Option<Known>,
}

impl std::fmt::Debug for Fallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let row = match self.row {
            FallbackRow::Body => "body",
            FallbackRow::Text(_) => "text",
            FallbackRow::MessageStub => "message_stub",
            FallbackRow::StateStub => "state_stub",
            FallbackRow::Hidden => "hidden",
        };
        f.debug_struct("Fallback")
            .field("row", &row)
            .field("note", &self.note)
            .field("known", &self.known)
            .finish()
    }
}

/// The shape and strings of a dispatched row, as
/// `kyubi_core::renderer::renderer_key` takes them: content kind, event
/// type, `msgtype`. `None` for a row the core timeline draws.
fn shape(content: &RowContent) -> Option<(RowShape, &str, &str, &str)> {
    Some(match content {
        RowContent::Typed { kind } => (RowShape::Typed, kind.name(), "", ""),
        RowContent::OtherMessageLike { event_type } => {
            (RowShape::OtherMessageLike, "", event_type.as_str(), "")
        }
        RowContent::Change(change) if !change.known => {
            (RowShape::OtherState, "", &*change.event_type, "")
        }
        RowContent::UnknownMsgType { msgtype, .. } => (
            RowShape::UnknownMsgType,
            "",
            "m.room.message",
            msgtype.as_str(),
        ),
        RowContent::Message { .. }
        | RowContent::Undecryptable
        | RowContent::Other
        | RowContent::Change(_)
        | RowContent::Virtual(_) => return None,
    })
}

/// The facts of a row for `fallback_row`, from what the actor extracted.
/// An `m.room.message` with an unknown `msgtype` carries its `body` in its
/// content even when its JSON is not held (a local echo).
pub fn fallback_facts(row: &TimelineRow) -> FallbackFacts {
    let extracted = row.fallback.as_deref();
    let empty = FallbackText::default();
    let text = extracted.unwrap_or(&empty);
    FallbackFacts {
        state: matches!(row.content, RowContent::Change(_)),
        replaces: text.replaces,
        has_body: text.body.is_some() || matches!(row.content, RowContent::UnknownMsgType { .. }),
        text: text.text.iter().map(|(plain, _)| *plain).collect(),
    }
}

/// The fallback's row for `row`, for `reason`, under the resolved
/// `messages.timeline.unsupported_events`, which hides no event whose module is only
/// inactive (SW-4, SW-5). Only a failed parse adds the note (RN-3).
pub fn fallback(row: &TimelineRow, reason: FallbackReason, setting: UnsupportedEvents) -> Fallback {
    Fallback {
        row: fallback_row(&fallback_facts(row), fallback_setting(reason, setting)),
        note: (reason == FallbackReason::ParseFailed).then_some(PARSE_NOTE),
        known: None,
    }
}

/// What draws a row after its renderer reported that it could not parse
/// it: the core asked again with the failure (RN-2, RN-3).
pub fn parse_failed(
    row: &TimelineRow,
    resolution: Resolution,
    setting: UnsupportedEvents,
) -> Fallback {
    let holder = Holder::Module {
        active: resolution.active,
    };
    let reason = match render_with(holder, true) {
        Rendering::Fallback(reason) => reason,
        // The core never answers a failed parse with the renderer (RN-2).
        Rendering::Renderer => FallbackReason::ParseFailed,
    };
    fallback(row, reason, setting)
}

impl Modules {
    /// The renderer that holds a key, with its module's resolution in the
    /// row's context, as `render_with` takes it. A module whose resolution
    /// the list lacks is inactive there.
    fn holder(
        &self,
        key: kyubi_core::renderer::RendererKey<'_>,
        resolutions: &[(ModuleId, Resolution)],
    ) -> (Holder, Option<(&RendererEntry, Option<Resolution>)>) {
        let found = self
            .renderers()
            .iter()
            .find(|r| r.key.slot() == key.slot && r.key.name() == key.name);
        match found {
            None => (Holder::None, None),
            Some(entry) => {
                let resolution = resolutions
                    .iter()
                    .find(|(id, _)| *id == entry.module)
                    .map(|(_, r)| *r);
                let active = resolution.is_some_and(|r| r.active);
                (Holder::Module { active }, Some((entry, resolution)))
            }
        }
    }

    /// What an event is that module `id` would draw where it were active,
    /// from the module's resolution in the row's context.
    fn known(&self, id: ModuleId, resolution: Option<Resolution>) -> Option<Known> {
        let name = self.get(id.as_str())?.module.item_name()?;
        let absent = match resolution.map(|r| r.reason) {
            None => Absent::NotYet,
            Some(GateReason::Flag) => Absent::Off,
            Some(_) => Absent::Unavailable,
        };
        Some(Known { name, absent })
    }

    /// What draws `row` in a context with these resolutions: `None` when
    /// the core timeline draws it, else the renderer the core chose or the
    /// fallback's row. A row the key pool shows is the fallback's whatever
    /// module holds its key: a module acts on an event through the account's
    /// own client, which could not decrypt this one.
    pub fn choose(
        &self,
        row: &TimelineRow,
        resolutions: &[(ModuleId, Resolution)],
        setting: UnsupportedEvents,
    ) -> Option<Choice<'_>> {
        let (shape, content_kind, event_type, msgtype) = shape(&row.content)?;
        let key = renderer_key(shape, content_kind, event_type, msgtype);
        let (holder, found) = if row.pool.is_some() {
            (Holder::None, None)
        } else {
            self.holder(key, resolutions)
        };
        Some(match (render_with(holder, false), found) {
            (Rendering::Renderer, Some((entry, Some(resolution)))) => {
                Choice::Renderer { entry, resolution }
            }
            (Rendering::Fallback(reason), found) => Choice::Fallback(Fallback {
                known: found.and_then(|(entry, resolution)| self.known(entry.module, resolution)),
                ..fallback(row, reason, setting)
            }),
            // A module renderer draws only with its module's resolution,
            // which `render_with` was told is active.
            (Rendering::Renderer, _) => {
                Choice::Fallback(fallback(row, FallbackReason::Inactive, setting))
            }
        })
    }
}
