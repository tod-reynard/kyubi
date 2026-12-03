// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The renderer registry: the map from a [`RendererKey`] to the module
//! function that draws rows with that key
//! ([features-and-mscs.md, Renderer registry](../../../docs/features-and-mscs.md#renderer-registry)).
//!
//! Which key a row gets, and whether it goes to the generic fallback, is a
//! `kyubi-core` decision over the row's content kind, event type and
//! `msgtype` (D15). That decision is not written yet (TODO.md, the
//! renderer-key choice); this module holds the registered entries as a
//! plain list, in registration order, which is what the core's duplicate
//! check and key choice take.

use gpui::{AnyElement, App, Window};
use kyubi_core::gate::Resolution;
use kyubi_matrix::account::rows::TimelineRow;

use crate::ModuleId;
use crate::widgets::WidgetKit;

/// A content kind the SDK already understands, that the core timeline has
/// no renderer for. A module may claim one of these only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContentKind {
    /// matrix-sdk-ui's `MsgLikeKind::Poll`.
    Poll,
    /// matrix-sdk-ui's `MsgLikeKind::LiveLocation`.
    LiveLocation,
    /// matrix-sdk-ui's `MsgLikeKind::Sticker`.
    Sticker,
    /// matrix-sdk-ui's `TimelineItemContent::CallInvite`.
    CallInvite,
    /// matrix-sdk-ui's `TimelineItemContent::RtcNotification`.
    RtcNotification,
}

/// What a renderer is registered under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RendererKey {
    /// A content kind the SDK understands.
    Content(ContentKind),
    /// An event type, stable or unstable name, of a row the SDK keeps as
    /// `Other` or `OtherState`.
    EventType(&'static str),
    /// A `msgtype` of `m.room.message` the core timeline does not know.
    MsgType(&'static str),
}

/// What a renderer drew.
pub enum Rendered {
    /// The row's element.
    Element(AnyElement),
    /// The row goes to the generic fallback; `note` says why, such as
    /// "could not parse". The parse error goes to the debug log without
    /// content.
    Fallback {
        /// The note shown with the fallback row.
        note: Option<&'static str>,
    },
    /// A zero-height row, as for a relation-only event the module applies
    /// itself.
    Hidden,
}

impl std::fmt::Debug for Rendered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Element(_) => f.write_str("Element"),
            Self::Fallback { note } => f.debug_struct("Fallback").field("note", note).finish(),
            Self::Hidden => f.write_str("Hidden"),
        }
    }
}

/// What a renderer reads for one row.
pub struct RenderCx<'a> {
    /// The row.
    pub row: &'a TimelineRow,
    /// The row's latest JSON: the latest edit's, or else the original
    /// event's; `None` for a local echo, which the module renders from the
    /// content it kept by transaction ID.
    pub json: Option<&'a str>,
    /// The module's resolution for the panel's context.
    pub resolution: Resolution,
    /// The widget kit.
    pub widgets: &'a dyn WidgetKit,
}

/// A renderer: draws one row, or sends it to the fallback.
pub type RenderFn = fn(&RenderCx<'_>, &mut Window, &mut App) -> Rendered;

/// One registered renderer.
#[derive(Clone, Copy)]
pub struct RendererEntry {
    /// The module that registered it.
    pub module: ModuleId,
    /// Its key.
    pub key: RendererKey,
    /// The function.
    pub render: RenderFn,
}

impl std::fmt::Debug for RendererEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RendererEntry")
            .field("module", &self.module)
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// What a module's [`crate::FeatureModule::renderers`] fills.
#[derive(Debug)]
pub struct RendererRegistry {
    module: ModuleId,
    entries: Vec<RendererEntry>,
}

impl RendererRegistry {
    /// An empty registry for `module`'s entries.
    pub fn new(module: ModuleId) -> Self {
        Self {
            module,
            entries: Vec::new(),
        }
    }

    /// Registers `render` for rows with `key`.
    pub fn register(&mut self, key: RendererKey, render: RenderFn) {
        self.entries.push(RendererEntry {
            module: self.module,
            key,
            render,
        });
    }

    /// The entries, in registration order.
    pub fn into_entries(self) -> Vec<RendererEntry> {
        self.entries
    }
}
