// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The module inside GPUI: every default binding builds against the
//! registered actions and parses, so none is dropped into
//! `BindingFailures` at startup.

use gpui::TestAppContext;
use kyubi_feature_api::FeatureModule as _;
use kyubi_feature_reporting::Reporting;

#[gpui::test]
fn every_default_binding_loads(cx: &mut TestAppContext) {
    cx.update(|cx| {
        for spec in Reporting.keybindings() {
            if let Err(e) = spec.load(cx) {
                unreachable!("{} in {} did not load: {e}", spec.keystrokes, spec.context);
            }
        }
    });
}
