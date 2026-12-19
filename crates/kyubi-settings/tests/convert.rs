// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Conversion to the core's types. A value of the wrong shape for its
//! safety order counts as the least safe in `kyubi-core`, so a
//! security-ordered setting whose values converted to another shape would
//! let an untrusted layer replace them. These tests check the shapes, and
//! that conversion loses nothing.

use kyubi_core::settings::{CondSet, SafeOrder, Value as CoreValue};
use kyubi_settings::convert::{
    ConvertError, condition_names, conditions, from_core, meta, to_core,
};
use kyubi_settings::{Registry, SafeOrderDecl};
use serde_json::{Value, json};

fn registry() -> Registry {
    Registry::collect().expect("the registered groups should form a registry")
}

/// Whether a core value has the shape its order expects.
fn has_shape(order: SafeOrder, value: &CoreValue) -> bool {
    matches!(
        (order, value),
        (SafeOrder::Bool(_), CoreValue::Bool(_))
            | (SafeOrder::Enum, CoreValue::Enum(_))
            | (SafeOrder::Lower | SafeOrder::Higher, CoreValue::Int(_))
            | (SafeOrder::Subset | SafeOrder::Superset, CoreValue::List(_))
    )
}

#[test]
fn every_security_ordered_default_and_variant_has_its_orders_shape() {
    for setting in registry().settings() {
        let converted = meta(setting).expect("the metadata converts");
        let Some(order) = converted.order else {
            continue;
        };
        assert!(
            has_shape(order, &converted.default),
            "{}: the default has the wrong shape",
            setting.key
        );
        if let Some(SafeOrderDecl::Variants(list)) = setting.safe_order {
            for (i, variant) in list().expect("variants serialize").iter().enumerate() {
                let core = to_core(setting, variant).expect("a variant converts");
                assert!(
                    matches!(core, CoreValue::Enum(at) if usize::from(at) == i),
                    "{}: variant {i} is not at its position",
                    setting.key
                );
            }
        }
    }
}

#[test]
fn every_default_survives_the_round_trip() {
    for setting in registry().settings() {
        let default = (setting.default_value)().expect("the default serializes");
        let core = to_core(setting, &default).expect("the default converts");
        assert_eq!(
            from_core(setting, &core).expect("it converts back"),
            default,
            "{}",
            setting.key
        );
    }
}

#[test]
fn values_keep_their_shape_and_text() {
    let registry = registry();
    let visibility = registry
        .get("timeline.event_visibility")
        .expect("registered");
    for value in [
        json!({}),
        json!({ "m.room.member": "hidden", "org.example.x": "shown" }),
    ] {
        let core = to_core(visibility, &value).expect("converts");
        assert_eq!(from_core(visibility, &core).expect("back"), value);
    }
    let unstrippable = registry
        .get("privacy.attachments.unstrippable")
        .expect("registered");
    assert!(matches!(
        to_core(unstrippable, &json!("refuse")),
        Ok(CoreValue::Enum(0))
    ));
    assert_eq!(
        to_core(unstrippable, &json!("maybe")).err(),
        Some(ConvertError::UnknownVariant)
    );
    let filter = registry.get("log.filter").expect("registered");
    assert_eq!(
        to_core(filter, &Value::Null).err(),
        Some(ConvertError::Unrepresentable)
    );
    assert_eq!(
        to_core(filter, &json!(1.5)).err(),
        Some(ConvertError::Unrepresentable)
    );
}

#[test]
fn condition_names_convert_both_ways() {
    let names = vec!["dm".to_owned(), "thread".to_owned()];
    let set = conditions(&names).expect("known names");
    assert!(set.dm && set.thread && !set.public);
    assert_eq!(condition_names(set), ["dm", "thread"]);
    assert!(conditions(&["unknown".to_owned()]).is_none());
}

/// Every one of the 128 condition sets, written as its names and read back,
/// is the set it was, and its names come out sorted.
#[test]
fn every_condition_set_reads_back() {
    for bits in 0_u8..128 {
        let on = |bit: u8| bits & (1 << bit) != 0;
        let set = CondSet {
            dm: on(0),
            encrypted: on(1),
            favourite: on(2),
            invite: on(3),
            low_priority: on(4),
            public: on(5),
            thread: on(6),
        };
        let names = condition_names(set);
        assert!(names.is_sorted(), "names of set {bits:#09b}");
        let owned: Vec<String> = names.into_iter().map(str::to_owned).collect();
        assert!(conditions(&owned) == Some(set), "set {bits:#09b}");
    }
}
