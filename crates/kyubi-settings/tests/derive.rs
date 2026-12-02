// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `#[derive(Setting)]` generates for a fixture group: titles from doc
//! headings, the content twin, deprecation, and registration.

use kyubi_settings::{Registry, Setting};
use serde_json::json;

/// # Fixture group
/// Settings that exist only in this test.
#[derive(Setting, Debug, Default)]
#[setting(group = "fixture.derive", order = 5)]
pub(crate) struct Fixture {
    /// # Speed limit
    /// How fast, in `units`.
    #[setting(max_scope = "profile", safe = "lower", tags = ["security"], order = 2)]
    pub speed: u32,

    /// The old name of the speed.
    #[deprecated(note = "use fixture.derive.speed")]
    #[setting(renamed_to = "fixture.derive.speed")]
    pub velocity: u32,
}

#[test]
fn metadata_comes_from_docs_and_attributes() {
    let group = <Fixture as Setting>::GROUP;
    assert_eq!(group.prefix, "fixture.derive");
    assert_eq!(group.title, "Fixture group");
    assert_eq!(group.description, "Settings that exist only in this test.");
    let [speed, velocity] = group.metas else {
        panic!("two settings expected");
    };
    assert_eq!(speed.key, "fixture.derive.speed");
    assert_eq!(speed.title, "Speed limit");
    assert_eq!(speed.description, "How fast, in `units`.");
    assert_eq!(speed.order, 2);
    assert_eq!(velocity.title, "Velocity");
    assert_eq!(velocity.order, 1);
    let dep = velocity.deprecated.expect("deprecated");
    assert_eq!(dep.message, "use fixture.derive.speed");
    assert_eq!(dep.renamed_to, Some("fixture.derive.speed"));
}

#[test]
fn the_group_registers_and_the_twin_holds_optional_values() {
    let registry = Registry::collect().expect("registry");
    assert!(registry.get("fixture.derive.speed").is_some());
    let twin = FixtureContent {
        speed: Some(3),
        ..FixtureContent::default()
    };
    assert_eq!(twin.speed, Some(3));
    let value: FixtureContent =
        serde_json::from_value(json!({ "speed": 4 })).expect("the twin deserializes");
    assert_eq!(value.speed, Some(4));
    assert!(registry.is_key_or_prefix("fixture"));
    assert!(registry.is_key_or_prefix("fixture.derive"));
    assert!(!registry.is_key_or_prefix("fixture.deriv"));
}
