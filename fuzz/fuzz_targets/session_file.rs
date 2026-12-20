// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The plaintext of `session/windows.enc`, the windows' saved layouts
//! (D110, D118), as a start of the default profile reads it
//! (docs/testing-and-automation.md, 8. Fuzzing): kyubi-ui's parser and its
//! converter to the core's description, then the core's checked loader,
//! `restore_session_within`. The parser's source is included from kyubi-ui
//! rather than depended on, because kyubi-ui pulls in GPUI. The target
//! asserts no panic; that a parsed file is written and read back unchanged,
//! with one entry of the profile, the fields this build does not read and
//! the other profiles' entries kept (their values compared by key, as a
//! float may move by its last bit); and that each loaded workspace
//! describes itself, goes back to the file form, and is written as a file
//! that parses to that form.

#![no_main]

use kyubi_core::layout::{
    AccountHome, AcctRef, ContextKey, Layout, PanelAccounts, PanelFacts, PanelRole, ProfileRef,
};
use libfuzzer_sys::fuzz_target;

#[path = "../../crates/kyubi-ui/src/workspace/session_file.rs"]
mod session_file;

use session_file::{
    Contexts, LinksFile, Loaded, NodeFile, NodePath, OtherWindows, PanelFile, RegionFile,
    RegionName, RegionsFile, RoleFile, TabsFile, VisibilityFile, WindowFile, WindowsFile,
};

/// Three views: the start panel, a navigator, and a timeline of the one
/// account at home, which is the panel's context when the file names a
/// room. Any other view cannot be shown, so the converter lists it, with
/// the role it was written with or its marks need, as the shell does.
struct Views;

const START: u64 = 1;
const NAVIGATOR: u64 = 2;
const TIMELINE: u64 = 3;

impl Contexts for Views {
    fn name(&mut self, facts: &PanelFacts) -> PanelFile {
        let view = match facts.context.raw() {
            START => "start",
            NAVIGATOR => "navigator",
            TIMELINE => "timeline",
            _ => "unknown",
        };
        PanelFile {
            view: view.to_owned(),
            account: matches!(facts.accounts, PanelAccounts::One(_)).then(|| "acct".to_owned()),
            room: facts
                .per_room
                .then(|| session_file::Id("!room:hs.test".to_owned())),
            ..PanelFile::default()
        }
    }

    fn facts(&mut self, panel: &PanelFile, used_as: Option<PanelRole>) -> Loaded {
        let (context, role) = match panel.view.as_str() {
            "start" => (START, PanelRole::Start),
            "navigator" => (NAVIGATOR, PanelRole::Navigation),
            "timeline" if panel.account.is_some() && panel.room.is_some() => {
                (TIMELINE, PanelRole::Timeline)
            }
            _ => {
                let role = match panel.role.map(RoleFile::role).or(used_as) {
                    Some(PanelRole::Start) | None => PanelRole::Other,
                    Some(role) => role,
                };
                return Loaded::Unavailable(session_file::unavailable_facts(
                    role,
                    panel.room.is_some(),
                ));
            }
        };
        Loaded::Shown(PanelFacts {
            context: ContextKey::new(context),
            role,
            accounts: if context == TIMELINE {
                PanelAccounts::One(AcctRef::new(1))
            } else {
                PanelAccounts::NoAccount
            },
            per_room: context == TIMELINE,
        })
    }
}

/// The loader's fallback: the start panel alone in the centre, the docks
/// empty, made through the file form so that it needs no other source.
fn fallback() -> kyubi_core::layout::LayoutDesc {
    let empty = || RegionFile {
        visibility: VisibilityFile::Hidden,
        size: 20,
        root: None,
    };
    let start = WindowFile {
        profile: None,
        regions: RegionsFile {
            centre: RegionFile {
                visibility: VisibilityFile::Shown,
                size: 0,
                root: Some(NodeFile::Tabs(TabsFile {
                    active: 0,
                    collapsed: false,
                    panels: vec![PanelFile {
                        view: "start".to_owned(),
                        ..PanelFile::default()
                    }],
                })),
            },
            left: empty(),
            right: empty(),
            bottom: empty(),
        },
        links: LinksFile::default(),
        focus: NodePath(RegionName::Centre, Vec::new()),
        mru: None,
        navigator: Vec::new(),
    };
    session_file::to_desc(&start, &mut Views).0
}

/// `w` with the value of every field it does not read made null: what a
/// write and a read keep exactly.
fn keys_only(w: &WindowFile) -> WindowFile {
    fn node(n: &mut NodeFile) {
        match n {
            NodeFile::Split(split) => split.children.iter_mut().for_each(|c| node(&mut c.node)),
            NodeFile::Tabs(tabs) => {
                for panel in &mut tabs.panels {
                    panel
                        .rest
                        .0
                        .values_mut()
                        .for_each(|v| *v = serde_json::Value::Null);
                }
            }
        }
    }
    let mut w = w.clone();
    for region in [
        &mut w.regions.centre,
        &mut w.regions.left,
        &mut w.regions.right,
        &mut w.regions.bottom,
    ] {
        if let Some(root) = &mut region.root {
            node(root);
        }
    }
    w
}

fuzz_target!(|data: &[u8]| {
    let Ok((Some(first), others)) = session_file::parse_profile(data, None) else {
        return;
    };
    let bytes = session_file::write_profile(&first, &others).expect("a parsed file is written");
    let (again, kept) = session_file::parse_profile(&bytes, None).expect("a written file parses");
    let again = again.expect("with its profile's entry");
    assert_eq!(
        keys_only(&again),
        keys_only(&first),
        "a written file reads back as it was"
    );
    assert_eq!(kept.duplicates(), 0, "one entry of the profile is written");
    assert_eq!(
        kept.joined(&again).map(|all| all.len()).ok(),
        others.joined(&first).map(|all| all.len()).ok(),
        "the other profiles' entries are kept"
    );
    let homes = [AccountHome {
        account: AcctRef::new(1),
        profile: ProfileRef::new(0),
    }];
    let fallback = fallback();
    let (desc, unavailable) = session_file::to_desc(&first, &mut Views);
    let (layout, _report) = Layout::restore_session_within(
        &desc,
        &fallback,
        ContextKey::new(START),
        ProfileRef::new(0),
        &homes,
        &unavailable,
    );
    let described = layout
        .describe()
        .expect("a loaded workspace describes itself");
    let written = session_file::to_file(&described, first.profile.clone(), &mut Views)
        .expect("a description goes to the file form");
    let bytes = session_file::write_profile(&written, &others).expect("a window is written");
    let (read, _) = session_file::parse_profile(&bytes, None).expect("the written file parses");
    assert_eq!(read.as_ref(), Some(&written), "and reads back as written");
    let alone = session_file::write_profile(&written, &OtherWindows::default())
        .expect("a window is written alone");
    assert_eq!(
        serde_json::from_slice::<WindowsFile>(&alone).ok(),
        Some(WindowsFile {
            version: session_file::VERSION,
            windows: vec![written],
        }),
        "a window written alone is a whole file of the form"
    );
});
