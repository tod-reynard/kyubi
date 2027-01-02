// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Test of `kyubi_core::appearance::use_high_contrast`: whether kyubi uses
//! its high-contrast themes, given the setting `appearance.colours.contrast` and
//! what the operating system reports. It is kept in the shell because the
//! verified core holds no tests. Its author read decision record D401 in
//! architecture.md and not the specification functions, so that it checks
//! the specification apart from whoever wrote it (D77). The sentences of
//! D401 are written out below, and all nine combinations of a setting and a
//! report are compared with them.

use kyubi_core::appearance::{ContrastSetting, OsContrast, use_high_contrast};

/// Every value of a type, from a function that names the one after each.
/// Such a function matches without a wildcard, so a new variant does not
/// compile until it is given a place.
fn every<T: Copy>(first: T, after: fn(T) -> Option<T>) -> Vec<T> {
    std::iter::successors(Some(first), |&value| after(value)).collect()
}

fn setting_after(setting: ContrastSetting) -> Option<ContrastSetting> {
    match setting {
        ContrastSetting::System => Some(ContrastSetting::Normal),
        ContrastSetting::Normal => Some(ContrastSetting::High),
        ContrastSetting::High => None,
    }
}

fn report_after(report: OsContrast) -> Option<OsContrast> {
    match report {
        OsContrast::High => Some(OsContrast::Normal),
        OsContrast::Normal => Some(OsContrast::Unknown),
        OsContrast::Unknown => None,
    }
}

/// One thing D401 says: the cases it speaks of, and whether the
/// high-contrast themes are used in them.
struct Sentence {
    says: &'static str,
    speaks_of: fn(ContrastSetting, OsContrast) -> bool,
    high: bool,
}

/// D401 on the choice of themes. The third entry is the other side of the
/// second: D401 gives `system` one reason to use the high-contrast themes,
/// and a system that reports normal contrast does not give it.
const D401: [Sentence; 5] = [
    Sentence {
        says: "`high` decides alone",
        speaks_of: |setting, _| setting == ContrastSetting::High,
        high: true,
    },
    Sentence {
        says: "`system` uses high contrast when the system reports that the user wants it",
        speaks_of: |setting, os| setting == ContrastSetting::System && os == OsContrast::High,
        high: true,
    },
    Sentence {
        says: "`system` uses high contrast only when the system reports that the user wants it",
        speaks_of: |setting, os| setting == ContrastSetting::System && os == OsContrast::Normal,
        high: false,
    },
    Sentence {
        says: "under `system`, a system that cannot say means normal contrast",
        speaks_of: |setting, os| setting == ContrastSetting::System && os == OsContrast::Unknown,
        high: false,
    },
    Sentence {
        says: "`normal` decides alone",
        speaks_of: |setting, _| setting == ContrastSetting::Normal,
        high: false,
    },
];

#[test]
fn every_setting_and_report_follows_d401() {
    let settings = every(ContrastSetting::System, setting_after);
    let reports = every(OsContrast::High, report_after);
    let mut cases = 0;
    for &setting in &settings {
        for &os in &reports {
            let mut spoken_of = 0;
            for sentence in D401.iter().filter(|s| (s.speaks_of)(setting, os)) {
                assert_eq!(
                    use_high_contrast(setting, os),
                    sentence.high,
                    "setting {setting:?}, system reports {os:?}: {}",
                    sentence.says
                );
                spoken_of += 1;
            }
            assert_eq!(
                spoken_of, 1,
                "setting {setting:?}, system reports {os:?}: one sentence should speak of it"
            );
            cases += 1;
        }
    }
    assert_eq!(cases, 9, "three settings and three reports make nine cases");
}
