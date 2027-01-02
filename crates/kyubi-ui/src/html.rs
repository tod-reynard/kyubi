// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The HTML parser behind the rich text the window draws. It is
//! `kyubi-matrix`'s, whose message search reads a formatted body too.

pub use kyubi_matrix::html::{collapse_white_space, tokens, tokens_within};

/// The bodies its tests and the window's both parse.
#[cfg(test)]
#[path = "../../kyubi-matrix/src/html/corpus.rs"]
pub(crate) mod corpus;
