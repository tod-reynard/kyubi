// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The crate's one trusted module. It is expected to stay empty
//! (docs/verification.md, One trusted module per verified crate). Every
//! `assume_specification`, `external_body`, `external_type_specification`,
//! axiom and `assume` in the crate would live here, and each addition needs
//! the user's review, which its commit records.
