// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The crate's one trusted module: what its verified island assumes about
//! the metadata parsers, whose tags become the core's finding kinds
//! (docs/verification.md, Verified islands and section 42). Every
//! `assume_specification`, `external_body`, `external_type_specification`,
//! `external_trait_specification`, axiom and `assume` in the crate lives
//! here, each sourced from the locked library, exercised by a test and
//! listed in docs/verification.md, What kyubi trusts.
//!
//! It is empty: the island's items wait for the user's review, and each
//! addition needs that review, which its commit records.
