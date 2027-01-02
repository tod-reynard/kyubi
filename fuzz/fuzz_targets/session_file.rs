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
//! that parses to that form, the window's geometry with it (D121). A
//! window's saved geometry is placed among two displays by kyubi-ui's
//! `window_place`, also included: kept as saved, or moved within the main
//! display and no larger than it. The layouts the profile keeps under a name
//! (D480) go through the same loader, and once an account leaves, none of
//! them names it.

#![no_main]

use kyubi_core::layout::{
    AccountHome, AcctRef, ContextKey, Layout, PanelAccounts, PanelFacts, PanelRole, ProfileRef,
};
use libfuzzer_sys::fuzz_target;

#[expect(
    dead_code,
    reason = "the workspace's own calls on saved layouts are not fuzzed here"
)]
#[path = "../../crates/kyubi-ui/src/workspace/session_file.rs"]
mod session_file;
#[path = "../../crates/kyubi-ui/src/workspace/window_place.rs"]
mod window_place;

use session_file::{
    Contexts, Dismissals, Homes, KeptTasks, LastShown, LinksFile, Loaded, NodeFile, NodePath,
    OwnWords, PanelFile, RegionFile, RegionName, RegionsFile, RoleFile, SavedLayouts, TabsFile,
    VisibilityFile, WindowFile, Windows, WindowsFile,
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
        window: None,
        layouts: SavedLayouts::default(),
        dismissed: Dismissals::default(),
        link_browser: None,
        tasks: KeptTasks::default(),
        homes: Homes::default(),
        own_words: OwnWords::default(),
    };
    session_file::to_desc(&start, &mut Views).0
}

/// Whether `inner` lies wholly within `outer`.
fn within(outer: window_place::Rect, inner: window_place::Rect) -> bool {
    let right = |r: window_place::Rect| i64::from(r.x) + i64::from(r.width);
    let bottom = |r: window_place::Rect| i64::from(r.y) + i64::from(r.height);
    inner.x >= outer.x
        && inner.y >= outer.y
        && right(inner) <= right(outer)
        && bottom(inner) <= bottom(outer)
}

/// Where a window of the saved geometry `g` opens among two displays, for
/// each main and named display (D121): its saved bounds kept, or moved to
/// lie within the main display, no larger than it or than they were.
fn placed_within_a_display(g: &session_file::GeometryFile) {
    use window_place::{Grab, Rect, place};
    let saved = Rect {
        x: g.x,
        y: g.y,
        width: g.width,
        height: g.height,
    };
    let displays = [
        Rect {
            x: 0,
            y: 0,
            width: 1600,
            height: 900,
        },
        Rect {
            x: 1600,
            y: -200,
            width: 1280,
            height: 1000,
        },
    ];
    let grab = Grab {
        width: 120,
        height: 36,
    };
    for main in 0..3 {
        for named in [None, Some(0), Some(1), Some(5)] {
            let Some(p) = place(saved, &displays, main, named, grab) else {
                assert!(saved.width < grab.width || saved.height < grab.height);
                continue;
            };
            let on = displays[p.display];
            if p.moved {
                assert_eq!(p.display, if main < displays.len() { main } else { 0 });
                assert!(within(on, p.rect), "a moved window lies within its display");
                assert!(p.rect.width <= saved.width && p.rect.height <= saved.height);
            } else {
                assert_eq!(p.rect, saved, "a kept window keeps its bounds");
            }
        }
    }
}

/// The layouts of the profile's entry (D480): each one this build reads
/// loads or is replaced, and describes itself; a list that lost an account
/// names it nowhere, has the names it had, and has nothing more to lose.
fn kept_layouts(first: &WindowFile, homes: &[AccountHome]) {
    let layouts = &first.layouts;
    let names = layouts.names();
    for at in 0..names.len() {
        let Some(kept) = layouts.layout(at) else {
            continue;
        };
        assert_eq!(kept.name, names[at]);
        let (desc, unavailable) = session_file::to_desc(&kept.window(), &mut Views);
        let (layout, _report) = Layout::restore_session_within(
            &desc,
            &fallback(),
            ContextKey::new(START),
            ProfileRef::new(0),
            homes,
            &unavailable,
        );
        let described = layout.describe().expect("a loaded layout describes itself");
        session_file::to_file(&described, None, &mut Views).expect("and goes to the file form");
    }
    let gone = |acct: &str| acct == "acct";
    // The shell's own way to take the panels out needs GPUI's crate; one
    // that gives the layout back unchanged leaves the name alone.
    let mut left = layouts.clone();
    left.drop_accounts(&gone, &Some);
    assert!(!left.drop_accounts(&gone, &Some), "the account is gone");
    assert_eq!(left.names(), names, "each layout keeps its name");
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
    // The file as the process holds it (D240): the profile's entry is put
    // back in its place, and the profile shown last is kept.
    let mut held = Windows::parse(data);
    assert!(
        held.profiles()
            .iter()
            .any(|name| name == session_file::DEFAULT_PROFILE)
    );
    assert_eq!(held.geometry(None), first.window);
    held.put(&first).expect("a parsed entry is put back");
    let bytes = held.bytes().expect("a parsed file is written");
    let last = Windows::parse(&bytes).last;
    assert_eq!(last, held.last, "the profile shown last is kept");
    held.last = LastShown::Profile(session_file::DEFAULT_PROFILE.to_owned());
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
    kept_layouts(&first, &homes);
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
    let mut written = session_file::to_file(&described, first.profile.clone(), &mut Views)
        .expect("a description goes to the file form");
    // The window's geometry is the shell's, beside the layout (D121).
    written.window.clone_from(&first.window);
    if let Some(geometry) = &first.window {
        placed_within_a_display(geometry);
    }
    held.put(&written).expect("a window is put in its place");
    let bytes = held.bytes().expect("a window is written");
    let (read, _) = session_file::parse_profile(&bytes, None).expect("the written file parses");
    assert_eq!(read.as_ref(), Some(&written), "and reads back as written");
    let mut alone = Windows::default();
    alone.put(&written).expect("a window is put in no file");
    let alone = alone.bytes().expect("a window is written alone");
    assert_eq!(
        serde_json::from_slice::<WindowsFile>(&alone).ok(),
        Some(WindowsFile {
            version: session_file::VERSION,
            windows: vec![written],
        }),
        "a window written alone is a whole file of the form"
    );
});
