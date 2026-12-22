// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The log redactor: finds the identifiers, secrets and known server names in
//! one value of a log record and replaces each with a placeholder (D22, D33).
//!
//! Component 6 of [verification.md](../../../docs/verification.md),
//! properties LR-1 to LR-13. The logging layer calls [`find`] on each value,
//! computes one [`Tag`] for each span from [`Found::text`], and calls
//! [`apply`], which writes `<kind::tag>` in place of each span. The kinds are
//! `user`, `room`, `alias`, `event`, `mxc`, `secret` and `server`.
//! [`Found::holds_secret`] says whether the value holds a credential, which
//! the layer then keeps in no clear form (D155).
//!
//! The submodules follow the order of D31: `pattern` holds what a match is
//! and the longest match of each kind, `scan` the scan and [`find`], `render`
//! the substitution and [`apply`], and `residue` the proof that nothing
//! `apply` writes is a match again (LR-4).
mod pattern;
mod render;
mod residue;
mod scan;

pub use pattern::{Kind, KnownServers};
pub use render::{MAX_VALUE_BYTES, Tag, TagError, apply};
pub use scan::{Found, SpanModel, find};
