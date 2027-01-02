// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The crate's integration tests in one binary, one module per file in
//! `tests/` ([testing-and-automation.md, Layout](../../../../docs/testing-and-automation.md#3-unit-and-integration-tests)):
//! each test binary links the crate and its dependencies again, which costs
//! disk and link time.

#[path = "../animation.rs"]
#[expect(clippy::disallowed_methods, reason = "the tests parse files they made")]
mod animation;
#[path = "../attachment.rs"]
mod attachment;
#[path = "../cleaned.rs"]
mod cleaned;
#[path = "../corpus.rs"]
mod corpus;
#[path = "../found.rs"]
mod found;
#[path = "../pipeline.rs"]
#[expect(clippy::disallowed_methods, reason = "the tests parse files they made")]
mod pipeline;
#[path = "../processing.rs"]
mod processing;
#[path = "../reencode.rs"]
mod reencode;
#[path = "../saved.rs"]
mod saved;
#[path = "../svg.rs"]
#[expect(
    clippy::disallowed_methods,
    reason = "the tests read pictures they made"
)]
mod svg;
#[path = "../svg_kept.rs"]
mod svg_kept;
#[path = "../svg_seeds.rs"]
mod svg_seeds;
#[path = "../traces.rs"]
#[expect(clippy::disallowed_methods, reason = "the tests parse files they made")]
mod traces;
#[path = "../written.rs"]
mod written;
