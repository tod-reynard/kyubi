// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The protocol's JSON Schema, pinned as an insta snapshot
//! (testing-and-automation.md, 6. Snapshot tests). Both sides of the
//! automation socket share these types, so a change here is a protocol
//! change: the snapshot's diff shows it beside `PROTOCOL_VERSION`, which the
//! same change bumps.

use kyubi_automation_proto::{Discovery, PROTOCOL_VERSION, Request, Response};

#[test]
fn the_protocol_schema_is_pinned_with_its_version() {
    let schema = serde_json::json!({
        "protocol_version": PROTOCOL_VERSION,
        "discovery": schemars::schema_for!(Discovery),
        "request": schemars::schema_for!(Request),
        "response": schemars::schema_for!(Response),
    });
    insta::assert_json_snapshot!(schema);
}
