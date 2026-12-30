// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings resolver: one effective value for a setting in a context,
//! from the values its scopes hold (docs/verification.md, component 2; D9).
//!
//! `kyubi-settings` parses the files, validates them and converts them into
//! the plain data of this module. The module decides: which layers apply and
//! in what order, which may set a setting, which are trusted, and what the
//! fold of configuration.md makes of them. Properties SR-0 to SR-27.
//!
//! What the shell builds:
//!
//! - a [`Value`] for each parsed value: a boolean, an integer, a variant of
//!   an enumeration by its position, text, a list, or a map as its entries
//!   in order;
//! - a [`Layer`] for each file section, with its [`LayerKey`] (scope, chain
//!   position, conditions, source), the room ID of its table for a space or
//!   room layer, its `settings_parent` pin, and its entries;
//! - a [`SettingMeta`] for the setting asked about;
//! - the context's [`Facts`], which the condition blocks read;
//! - a [`SpaceGraph`] of the raw space facts, from which [`space_chain`]
//!   selects the context's [`SpaceChain`];
//! - [`ProfileDecl`]s, from which [`profile_chain`] computes the profile
//!   chain.
//!
//! [`LayerStack::new`] takes the layers in any order and the chain, checks
//! them, sorts them and derives each layer's trust. [`resolve`] and
//! [`inspect`] fold a stack for one key. [`permits`] is the one answer to
//! "may this layer set this key". [`edited`] and [`expected_after`] apply an
//! edit, and [`edit_block`] says whether it goes to a section's plain values or
//! to its block for this system. [`derived_policy`] computes the policy layer
//! no file holds. [`unread_value`] is what a layer counts as holding for a
//! setting that could not be read there, and [`base_unread`] says whether a
//! profile chain lost a base (D147).
//!
//! The submodules follow the order of D31: `value` and `order` hold the
//! values and their safety orders; `layer` the layers, conditions and
//! `permits`; `chain` and `profile` the two chains; `fold` the resolution
//! fold as a specification; `stack` the checked stack; `resolve` the two
//! public folds; `edit`, `derived`, `sync` and `media` the decisions beside
//! the fold; `props` the lemmas that compare two folds; and `unread` what
//! stands in for what could not be read.
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]

mod chain;
mod derived;
mod edit;
mod fold;
mod layer;
mod media;
mod order;
mod paths;
mod profile;
mod props;
mod resolve;
mod seqs;
mod stack;
mod sync;
mod unread;
mod value;

pub use chain::{
    ChainModel, Hop, HopModel, ParentEvent, ParentModel, RoomFacts, RoomModel, SpaceChain,
    SpaceGraph, StartKind, space_chain,
};
pub use derived::{CALLS, REQUIRE_TOR, derived_policy};
pub use edit::{EditError, EditModel, EditOp, edit_block, edited, expected_after};
pub use fold::{LayerReport, Placed, ResolvedModel, Role, Step, StepKind, Trace, Trust, VState};
pub use layer::{
    CondSet, Facts, Ignored, JoinRule, Layer, LayerKey, LayerModel, Membership, MergeKind,
    MetaModel, Permit, Scope, ScopeSet, SettingMeta, Source, block_applies, block_never_holds,
    permits,
};
pub use media::{
    Autoload, InviteAvatars, MediaPreviews, RawModel, RawSetting, effective_autoload,
    homeserver_invite_avatars, homeserver_previews,
};
// The meet of SR-19, which `egress`'s media decision states its own rule
// with (EG-24).
#[cfg(verus_only)]
pub use media::spec_effective_autoload;
pub use order::SafeOrder;
// SR-3's order, by which the privacy audit compares a value with its
// default (PD-8).
#[cfg(verus_only)]
pub use order::at_least_as_safe;
pub use profile::{
    DEFAULT_PROFILE, ProfileCut, ProfileDecl, ProfileModel, ProfilePick, base_unread, pick_profile,
    profile_chain, profile_chain_cut,
};
pub use resolve::{Inspection, Resolved, inspect, resolve};
// Byte-string equality, shared with the modules that compare text as its
// UTF-8 bytes (`ctl`).
pub(crate) use seqs::{bytes_copy, bytes_eq};
pub use stack::{LayerStack, StackError};
pub use sync::{PAD_BLOCK, SyncMerge, SyncMode, may_upload, padded_size, sync_merge};
pub use unread::unread_value;
pub use value::{Value, ValueModel};
// The system a context's `os` names (D530), the keymap's own type.
pub use crate::keys::System;
