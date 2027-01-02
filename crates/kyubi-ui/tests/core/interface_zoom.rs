// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The test of the interface zoom's steps that does not come from the
//! specification (ZM-1 to ZM-5,
//! [D77](../../../../docs/architecture.md#decision-records)), written by
//! neither Verus role from D170's text: the levels it lists, the nearest
//! one above for a step in and below for a step out, the ends where a zoom
//! stays, and 100 for a reset. The bounds and the default of
//! `appearance.size.zoom` are checked against D170's numbers too.

use std::iter::successors;

use kyubi_core::appearance::{ZoomStep, zoom_after};
use kyubi_settings::groups::Zoom;

/// D170's levels, in its order.
const LEVELS: [u32; 13] = [50, 60, 70, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];

/// The step after `step` in the test's list. A match with no wildcard, so
/// that a step added to the core fails to build here until the list takes
/// it.
fn next_step(step: ZoomStep) -> Option<ZoomStep> {
    match step {
        ZoomStep::In => Some(ZoomStep::Out),
        ZoomStep::Out => Some(ZoomStep::Reset),
        ZoomStep::Reset => None,
    }
}

/// What D170 says a step from `zoom` gives, found by search.
fn expected(zoom: u32, step: ZoomStep) -> u32 {
    match step {
        ZoomStep::In => {
            let above = LEVELS.partition_point(|level| *level <= zoom);
            LEVELS.get(above).copied().unwrap_or(300)
        }
        ZoomStep::Out => {
            let below = LEVELS.partition_point(|level| *level < zoom);
            below.checked_sub(1).map_or(50, |at| LEVELS[at])
        }
        ZoomStep::Reset => 100,
    }
}

#[test]
fn every_step_goes_to_the_nearest_level() {
    for zoom in (0..=400).chain([u32::MAX]) {
        for step in successors(Some(ZoomStep::In), |step| next_step(*step)) {
            assert_eq!(
                zoom_after(zoom, step),
                expected(zoom, step),
                "{step:?} from {zoom}"
            );
        }
    }
}

#[test]
fn stepping_in_from_the_smallest_visits_every_level() {
    let up: Vec<u32> = successors(Some(50), |zoom| {
        let next = zoom_after(*zoom, ZoomStep::In);
        (next != *zoom).then_some(next)
    })
    .take(20)
    .collect();
    assert_eq!(up, LEVELS);
}

#[test]
fn the_setting_takes_50_to_300_and_is_100_by_default() {
    assert_eq!(Zoom::default().get(), 100);
    for value in (0..=400).chain([u32::MAX]) {
        let taken = serde_json::from_value::<Zoom>(serde_json::json!(value)).ok();
        assert_eq!(
            taken.map(Zoom::get),
            (50..=300).contains(&value).then_some(value)
        );
    }
}
