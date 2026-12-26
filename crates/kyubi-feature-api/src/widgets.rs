// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The widget kit module renderers draw with, beside plain `gpui`
//! elements. `kyubi-feature-api` defines it and `kyubi-ui` implements it,
//! so module crates never import `gpui-component` and a module's rows look
//! like the core timeline's (D2;
//! [features-and-mscs.md, The `FeatureModule` trait](../../../docs/features-and-mscs.md#the-featuremodule-trait)).
//!
//! Every element the kit returns carries its role and label for the
//! accessibility tree (D25). A module passes the `accessibility_id` suffix
//! of its own controls; the kit puts it under the row's id.

use gpui::{AnyElement, SharedString};

/// A button's action: the name of a registered action and its JSON
/// arguments, dispatched like a palette entry (D25: every click is also a
/// named action).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonAction {
    /// The action's name, `<module>::Name`.
    pub action: &'static str,
    /// Its arguments as JSON, for actions with arguments.
    pub args: Option<String>,
}

/// One of several answers a person can choose, as
/// [`WidgetKit::choice`] draws it: a row that fills with its share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// Unique within the row: the end of the `accessibility_id`.
    pub id: &'static str,
    /// The answer's text.
    pub text: SharedString,
    /// What choosing it does, in words, for the accessibility tree; where
    /// it cannot be chosen, what the row shows.
    pub label: SharedString,
    /// What stands at its end, such as a count; none while it is withheld.
    pub detail: Option<SharedString>,
    /// Its share of the whole in percent, where that is shown.
    pub share: Option<u8>,
    /// Whether it is the account's own choice.
    pub chosen: bool,
    /// Whether others can be chosen beside it: its mark is a box then, and
    /// round where one choice takes the place of another.
    pub several: bool,
    /// What a click does, or none where it cannot be chosen.
    pub action: Option<ButtonAction>,
}

/// The drawing kit a renderer receives.
pub trait WidgetKit {
    /// A message bubble around `body`, styled as the core timeline's.
    fn message_bubble(&self, body: AnyElement) -> AnyElement;

    /// The sender line of a row: the sender's display name as the row
    /// carries it.
    fn sender_line(&self, sender: SharedString) -> AnyElement;

    /// A row of reactions: each key with its count, in the order given.
    fn reaction_row(&self, reactions: &[(SharedString, usize)]) -> AnyElement;

    /// A thumbnail of media the module already holds as encoded image
    /// bytes. The kit never fetches: media reaches it as bytes, never as a
    /// URL (architecture, One network constructor).
    fn media_thumbnail(&self, bytes: std::sync::Arc<[u8]>, label: SharedString) -> AnyElement;

    /// A button labelled `label` that dispatches `action`. `id` is unique
    /// within the row and becomes the end of its `accessibility_id`.
    fn button(&self, id: &'static str, label: SharedString, action: ButtonAction) -> AnyElement;

    /// One answer of several, which a click chooses.
    fn choice(&self, choice: Choice) -> AnyElement;
}
