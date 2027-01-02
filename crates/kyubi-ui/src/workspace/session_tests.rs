// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the saved layout (D110): the file form round-trips every view
//! kind, previews, thread marks, links and the fields it does not read; a
//! description goes to the file and back unchanged; a path that names
//! nothing becomes an index the core refuses; the parser takes any bytes
//! without a panic; and a window restores what another showed: the panels
//! whose account is gone dropped by the core, every room panel waiting for
//! its own account's answer, shown or closed as it comes without moving
//! focus, and saved again with what it was restored from. Placeholders of
//! one room share a key, a short answer leaves the rest waiting, threads
//! wait for the threads feature, every panel keeps the fields this build
//! does not read, and a file read through the manager is restored, set
//! aside or not, and saved at an edit, at close and at quit. Each profile
//! reads and writes its own entry, the others written back as read, and a
//! switch saves one profile's entry and restores another's (D118); a
//! timeline's member list, the navigator's folds and browsed space, and
//! the docks' visibility come back with the layout. The fixes of the D118
//! review: an entry that does not parse keeps the others; a switch sets
//! the file aside as a start does, and carries no unknown fields across;
//! a fold, a browse or a member list schedules a save; a restored browsing
//! of an account gone, or of a space that is no tab, browses nothing of
//! it; and another profile's account keeps its navigator out of the entry.
//! The window's size, place and state (D121): saved per profile, a
//! minimized window saving what it had before, an old file without them
//! still loading, a window opening where its profile saved it or centred
//! on the main display when no display shows it, and an automation window
//! keeping the default size and the saved geometry as read. Every
//! identifier, size and place is synthetic.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::address_facts::HomeNetworks;
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_core::layout::{
    Layout, LinkDesc, NodeDesc, NodeRef, OpenKind, PanelDesc, PanelFacts, PanelRef, PanelRole,
    Region, SessionCase, Visibility, WEIGHT_TOTAL,
};
use kyubi_core::network::Environment;
use kyubi_core::person::Cause;
use kyubi_core::room_sidebar::SidebarList;
use kyubi_core::timeline::DiffKind;
use kyubi_feature_api::ModuleId;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::account::manager::{Manager, WindowsRead};
use kyubi_matrix::account::person::{PersonCommand, PersonIn};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::account::saved::{Found, Names, SavedCommand, SavedId};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::{AccountBook, AcctId, FileStore, SecretStore, registry};
use proptest::prelude::*;

use super::layouts::Preset;
use super::session::{DEBOUNCE, FindAsk, FoundCounts, Restored};
use super::session_file::{
    self, AxisFile, ChildFile, Contexts, Dismissals, Extra, FilterFile, GeometryFile, Homes, Id,
    KeptTasks, LinksFile, Loaded, NavFile, NodeFile, NodePath, OwnWords, PanelFile, PanelPath,
    ParseError, RegionFile, RegionName, RegionsFile, SavedLayouts, SplitFile, TabsFile, TargetFile,
    VisibilityFile, WindowFile, WindowStateFile, WindowsFile, unavailable_facts,
};
use super::session_plan::{Held, ROOM_SETTINGS_VIEW, Saving};
use super::stage_tests::{Config, connect, show, staged};
use super::view_tests::workspace_of;
use super::window_geometry;
use super::window_place::Rect;
use super::{PanelKind, SettingsOf, Workspace};
use crate::accounts::AccountsGlobal;
use crate::views::ViewKind;

/// Names and resolves the single-context views alone, as a window with
/// no account does; any other view is listed for the core to drop, with
/// the role its marks need.
struct Views;

impl Contexts for Views {
    fn name(&mut self, facts: &PanelFacts) -> PanelFile {
        PanelFile {
            view: ViewKind::from_key(facts.context)
                .map_or("unknown", ViewKind::name)
                .to_owned(),
            ..PanelFile::default()
        }
    }

    fn facts(&mut self, panel: &PanelFile, used_as: Option<PanelRole>) -> Loaded {
        ViewKind::from_name(&panel.view).map_or_else(
            || {
                Loaded::Unavailable(unavailable_facts(
                    used_as.unwrap_or(PanelRole::Other),
                    false,
                ))
            },
            |kind| Loaded::Shown(kind.facts()),
        )
    }
}

fn panel(view: &str) -> PanelFile {
    PanelFile {
        view: view.to_owned(),
        ..PanelFile::default()
    }
}

fn with_room(view: &str, account: &str, room: &str) -> PanelFile {
    PanelFile {
        account: Some(account.to_owned()),
        room: Some(Id(room.to_owned())),
        ..panel(view)
    }
}

fn tabs(panels: Vec<PanelFile>) -> NodeFile {
    NodeFile::Tabs(TabsFile {
        active: 0,
        collapsed: false,
        panels,
    })
}

fn hidden() -> RegionFile {
    RegionFile {
        visibility: VisibilityFile::Hidden,
        size: 30,
        root: None,
    }
}

const ACCT: &str = "acct-00000000-0000-4000-8000-000000000001";

/// A window with every view kind, a preview, a thread mark, both kinds of
/// link, a split, a collapsed group, a hidden dock and a focus history.
/// The start panel is alone in its group, as the core requires (WF-10).
fn every_kind() -> WindowFile {
    let centre = NodeFile::Split(SplitFile {
        axis: AxisFile::Horizontal,
        children: vec![
            ChildFile {
                weight: 2000,
                node: tabs(vec![panel("start")]),
            },
            ChildFile {
                weight: 4000,
                node: tabs(vec![
                    PanelFile {
                        members: true,
                        ..with_room("timeline", ACCT, "!a:hs.test")
                    },
                    PanelFile {
                        threads: true,
                        preview_of: Some(PanelPath(RegionName::Left, vec![], 0)),
                        ..with_room("timeline", ACCT, "!b:hs.test")
                    },
                ]),
            },
            ChildFile {
                weight: 4000,
                node: NodeFile::Tabs(TabsFile {
                    active: 1,
                    collapsed: true,
                    panels: vec![
                        PanelFile {
                            thread: Some(Id("$root:hs.test".to_owned())),
                            opened_by: Some(PanelPath(RegionName::Centre, vec![1], 0)),
                            ..with_room("thread", ACCT, "!a:hs.test")
                        },
                        with_room("thread_list", ACCT, "!a:hs.test"),
                        with_room("members", ACCT, "!a:hs.test"),
                    ],
                }),
            },
        ],
    });
    let account = |view: &str| PanelFile {
        account: Some(ACCT.to_owned()),
        ..panel(view)
    };
    WindowFile {
        profile: Some("work".to_owned()),
        regions: RegionsFile {
            centre: RegionFile {
                visibility: VisibilityFile::Shown,
                size: 0,
                root: Some(centre),
            },
            left: RegionFile {
                visibility: VisibilityFile::Shown,
                size: 18,
                root: Some(tabs(vec![panel("navigator")])),
            },
            right: RegionFile {
                visibility: VisibilityFile::AutoHide,
                size: 30,
                root: Some(tabs(vec![
                    panel("account_manager"),
                    panel("settings"),
                    account("settings"),
                    account("verification"),
                    panel("log"),
                    panel("features"),
                ])),
            },
            bottom: RegionFile {
                visibility: VisibilityFile::Hidden,
                size: 12,
                root: Some(tabs(vec![
                    panel("space_browser"),
                    account("event"),
                    account("source"),
                ])),
            },
        },
        links: LinksFile {
            filters: vec![FilterFile {
                driver: PanelPath(RegionName::Left, vec![], 0),
                driven: PanelPath(RegionName::Centre, vec![2], 1),
            }],
            targets: vec![TargetFile {
                from: PanelPath(RegionName::Left, vec![], 0),
                to: NodePath(RegionName::Centre, vec![1]),
            }],
        },
        focus: NodePath(RegionName::Centre, vec![0]),
        mru: Some(vec![
            NodePath(RegionName::Centre, vec![0]),
            NodePath(RegionName::Left, vec![]),
        ]),
        navigator: vec![NavFile {
            account: ACCT.to_owned(),
            folded: vec![Id("!s:hs.test".to_owned())],
            browsed: true,
            space: Some(Id("!t:hs.test".to_owned())),
            direct: false,
        }],
        window: Some(GeometryFile {
            state: WindowStateFile::Maximized,
            x: -24,
            y: 48,
            width: 1111,
            height: 777,
            display: Some(DISPLAY.to_owned()),
        }),
        layouts: SavedLayouts::default(),
        dismissed: Dismissals::default(),
        link_browser: None,
        tasks: KeptTasks::default(),
        homes: Homes::default(),
        own_words: OwnWords::default(),
    }
}

/// A synthetic display name.
const DISPLAY: &str = "00000000-0000-4000-8000-0000000000d1";

/// Every view kind, the marks, the links, the focus history and the
/// window's geometry are written and read back as they were; the form is
/// nested and names its marks by path; the plaintext holds the IDs and the
/// geometry, which `Debug` never shows.
#[test]
fn every_view_kind_round_trips_through_the_file() {
    let file = WindowsFile {
        version: session_file::VERSION,
        windows: vec![every_kind()],
    };
    let bytes = session_file::write(&file).expect("written");
    let text = String::from_utf8(bytes.clone()).expect("utf-8");
    for key in [
        "\"split\"",
        "\"tabs\"",
        "\"preview_of\":[\"left\",[],0]",
        "\"opened_by\":[\"centre\",[1],0]",
        "\"collapsed\":true",
        "\"auto_hide\"",
        "\"!a:hs.test\"",
        "\"members\":true",
        "\"threads\":true",
        "\"folded\":[\"!s:hs.test\"]",
        "\"browsed\":true",
        "\"window\":{\"state\":\"maximized\",\"x\":-24,\"y\":48,\"width\":1111,\"height\":777",
    ] {
        assert!(text.contains(key), "{key} in the file");
    }
    assert_eq!(session_file::parse(&bytes), Ok(file.clone()));
    let debug = format!("{file:?}");
    assert!(!debug.contains("hs.test"), "Debug shows no ID");
    assert!(
        !debug.contains("1111") && !debug.contains(DISPLAY),
        "Debug shows no geometry"
    );
}

/// A panel's fields this build does not read are written back as they
/// were, and so are the other profiles' entries; `Debug` shows neither.
#[test]
fn what_this_build_does_not_read_is_written_back() {
    let bytes = br#"{"version":1,"windows":[
        {"regions":{
            "centre":{"visibility":"shown","size":0,"root":{"tabs":{"active":0,"panels":[
                {"view":"poll_board","role":"navigation","board":"!p:hs.test","columns":[1,2]}
            ]}}},
            "left":{"visibility":"hidden","size":20},
            "right":{"visibility":"hidden","size":20},
            "bottom":{"visibility":"hidden","size":12}},
         "focus":["centre",[]]},
        {"profile":"work","later":"!second:hs.test"}
    ]}"#;
    let (first, others) = session_file::parse_profile(bytes, None).expect("parsed");
    let first = first.expect("a window");
    let Some(NodeFile::Tabs(group)) = &first.regions.centre.root else {
        panic!("a group");
    };
    let poll = &group.panels[0];
    assert_eq!(poll.rest.0.len(), 2);
    assert!(!format!("{poll:?}").contains("hs.test"));
    assert_eq!(others.duplicates(), 0);
    let mut held = session_file::Windows::parse(bytes);
    held.put(&first).expect("put back");
    let written = held.bytes().expect("written");
    let value: serde_json::Value = serde_json::from_slice(&written).expect("json");
    let entry = &value["windows"][0]["regions"]["centre"]["root"]["tabs"]["panels"][0];
    assert_eq!(entry["board"], "!p:hs.test");
    assert_eq!(entry["columns"], serde_json::json!([1, 2]));
    assert_eq!(entry["role"], "navigation");
    assert_eq!(
        value["windows"][1],
        serde_json::json!({"profile": "work", "later": "!second:hs.test"})
    );
    let (none, others) =
        session_file::parse_profile(br#"{"version":1,"windows":[]}"#, None).expect("parsed");
    assert_eq!((none, others.duplicates()), (None, 0));
}

/// A file of another version, or bytes that are not the form, are refused
/// with an error that names no part of them.
#[test]
fn the_parser_refuses_what_is_not_the_form() {
    assert_eq!(
        session_file::parse(br#"{"version":2,"windows":[]}"#),
        Err(ParseError::Version)
    );
    assert_eq!(
        session_file::parse_profile(br#"{"version":2,"windows":[]}"#, None)
            .map(|(w, _)| w)
            .map_err(|e| e.error),
        Err(ParseError::Version)
    );
    for bad in [
        &b""[..],
        b"{",
        b"[]",
        b"{\"version\":1}",
        b"{\"version\":1,\"windows\":[{\"regions\":{}}]}",
        b"\xff\xfe",
    ] {
        assert_eq!(session_file::parse(bad), Err(ParseError::Form));
        assert_eq!(
            session_file::parse_profile(bad, None)
                .map(|(w, _)| w)
                .map_err(|e| e.error),
            Err(ParseError::Form)
        );
    }
    let secret = br#"{"version":"!secret:hs.test","windows":[]}"#;
    let err = session_file::parse(secret).expect_err("refused");
    assert!(!err.to_string().contains("secret"));
    assert!(!format!("{err:?}").contains("secret"));
}

/// A description goes to the file and back unchanged: both presets, and
/// one with a preview mark, a thread mark and both kinds of link.
#[test]
fn a_description_goes_to_the_file_and_back() {
    let mut marked = Preset::TwoChats.desc();
    marked.centre.panels = vec![
        PanelDesc {
            facts: ViewKind::Start.facts(),
            group: 1,
            thread_of: None,
            preview_of: None,
        },
        PanelDesc {
            facts: ViewKind::Log.facts(),
            group: 1,
            thread_of: None,
            preview_of: Some(PanelRef {
                region: Region::Left,
                index: 0,
            }),
        },
        PanelDesc {
            facts: ViewKind::Features.facts(),
            group: 2,
            thread_of: Some(PanelRef {
                region: Region::Centre,
                index: 0,
            }),
            preview_of: None,
        },
    ];
    marked.centre.nodes[1] = NodeDesc::Tabs {
        parent: Some(0),
        depth: 1,
        panels: vec![0, 1],
        active: 1,
        collapsed: false,
    };
    marked.centre.nodes[2] = NodeDesc::Tabs {
        parent: Some(0),
        depth: 1,
        panels: vec![2],
        active: 0,
        collapsed: true,
    };
    marked.links = vec![
        LinkDesc::Target {
            from: PanelRef {
                region: Region::Left,
                index: 0,
            },
            to: NodeRef {
                region: Region::Centre,
                index: 2,
            },
        },
        LinkDesc::Filter {
            from: PanelRef {
                region: Region::Left,
                index: 0,
            },
            to: PanelRef {
                region: Region::Centre,
                index: 2,
            },
        },
    ];
    marked.mru = Some(vec![
        NodeRef {
            region: Region::Left,
            index: 0,
        },
        NodeRef {
            region: Region::Centre,
            index: 1,
        },
    ]);
    for desc in [Preset::Classic.desc(), Preset::TwoChats.desc(), marked] {
        let written = session_file::to_file(&desc, None, &mut Views).expect("a tree");
        let (back, unavailable) = session_file::to_desc(&written, &mut Views);
        assert_eq!(unavailable, Vec::<PanelRef>::new());
        let again = session_file::to_file(&back, None, &mut Views).expect("a tree");
        assert_eq!(written, again);
    }
}

/// A path that names nothing becomes an index past its region's table,
/// which the core's loader refuses; nothing is repaired here.
#[test]
fn a_path_that_names_nothing_is_left_to_the_core() {
    let mut window = every_kind();
    window.focus = NodePath(RegionName::Centre, vec![7, 7]);
    window.links.filters[0].driven = PanelPath(RegionName::Right, vec![], 99);
    let (desc, _) = session_file::to_desc(&window, &mut Views);
    assert_eq!(desc.focus.index, usize::MAX);
    assert!(
        matches!(desc.links.first(), Some(LinkDesc::Filter { to, .. }) if to.index == usize::MAX)
    );
}

/// A panel the shell cannot show is listed as unavailable, in place, with
/// the role its marks and links need, so the description stays well formed
/// and the core takes the session as written and drops exactly those
/// panels, rather than replacing their region.
#[test]
fn an_unavailable_panel_keeps_the_role_its_marks_need() {
    let window = every_kind();
    let (desc, unavailable) = session_file::to_desc(&window, &mut Views);
    let name = |r: Region| match r {
        Region::Centre => "centre",
        Region::Left => "left",
        Region::Right => "right",
        Region::Bottom => "bottom",
    };
    let names: Vec<(&str, usize)> = unavailable
        .iter()
        .map(|p| (name(p.region), p.index))
        .collect();
    assert_eq!(
        names,
        [
            ("centre", 1),
            ("centre", 2),
            ("centre", 3),
            ("centre", 4),
            ("centre", 5),
            ("right", 3),
            ("bottom", 0),
            ("bottom", 1),
            ("bottom", 2),
        ]
    );
    assert_eq!(desc.centre.panels[0].facts, ViewKind::Start.facts());
    // The timeline a thread panel was opened from is a timeline.
    assert!(matches!(
        desc.centre.panels[1].facts.role,
        PanelRole::Timeline
    ));
    assert!(desc.centre.panels[2].preview_of.is_some());
    assert!(desc.centre.panels[3].thread_of.is_some());
    let (_, report) = Layout::restore_session_within(
        &desc,
        &Preset::Classic.desc(),
        ViewKind::Start.key(),
        kyubi_core::layout::ProfileRef::new(0),
        &[],
        &unavailable,
    );
    assert_eq!(report.case, SessionCase::AsWritten);
    assert_eq!(report.dropped.panels, unavailable.len());
}

fn region_name() -> impl Strategy<Value = RegionName> {
    prop_oneof![
        Just(RegionName::Centre),
        Just(RegionName::Left),
        Just(RegionName::Right),
        Just(RegionName::Bottom),
    ]
}

fn panel_path() -> impl Strategy<Value = PanelPath> {
    (
        region_name(),
        prop::collection::vec(0usize..3, 0..3),
        0usize..3,
    )
        .prop_map(|(r, path, tab)| PanelPath(r, path, tab))
}

fn node_path() -> impl Strategy<Value = NodePath> {
    (region_name(), prop::collection::vec(0usize..3, 0..3)).prop_map(|(r, path)| NodePath(r, path))
}

fn panel_file() -> impl Strategy<Value = PanelFile> {
    (
        prop_oneof![
            Just("start"),
            Just("navigator"),
            Just("log"),
            Just("timeline"),
            Just("nonsense")
        ],
        proptest::option::of(Just(ACCT.to_owned())),
        proptest::option::of("[!a-z:.]{0,12}".prop_map(Id)),
        proptest::option::of(panel_path()),
        proptest::option::of(panel_path()),
        proptest::option::of("[a-z]{1,6}"),
        [any::<bool>(), any::<bool>(), any::<bool>()],
    )
        .prop_map(
            |(view, account, room, opened_by, preview_of, extra, [members, threads, pinned])| {
                let mut rest = Extra::default();
                if let Some(key) = extra {
                    rest.0
                        .insert(format!("x_{key}"), serde_json::Value::from(key));
                }
                PanelFile {
                    view: view.to_owned(),
                    role: None,
                    account,
                    room,
                    thread: None,
                    user: None,
                    opened_by,
                    preview_of,
                    members,
                    threads,
                    pinned,
                    rest,
                }
            },
        )
}

fn node_file() -> impl Strategy<Value = NodeFile> {
    let leaf = (
        prop::collection::vec(panel_file(), 0..3),
        0usize..3,
        any::<bool>(),
    )
        .prop_map(|(panels, active, collapsed)| {
            NodeFile::Tabs(TabsFile {
                active,
                collapsed,
                panels,
            })
        });
    leaf.prop_recursive(4, 24, 3, |inner| {
        (
            prop_oneof![Just(AxisFile::Horizontal), Just(AxisFile::Vertical)],
            prop::collection::vec((0u32..12_000, inner), 0..4),
        )
            .prop_map(|(axis, children)| {
                NodeFile::Split(SplitFile {
                    axis,
                    children: children
                        .into_iter()
                        .map(|(weight, node)| ChildFile { weight, node })
                        .collect(),
                })
            })
    })
}

fn region_file() -> impl Strategy<Value = RegionFile> {
    (
        prop_oneof![
            Just(VisibilityFile::Shown),
            Just(VisibilityFile::Hidden),
            Just(VisibilityFile::AutoHide)
        ],
        0u32..200,
        proptest::option::of(node_file()),
    )
        .prop_map(|(visibility, size, root)| RegionFile {
            visibility,
            size,
            root,
        })
}

fn window_file() -> impl Strategy<Value = WindowFile> {
    (
        (region_file(), region_file(), region_file(), region_file()),
        prop::collection::vec((panel_path(), panel_path()), 0..3),
        prop::collection::vec((panel_path(), node_path()), 0..3),
        node_path(),
        proptest::option::of(prop::collection::vec(node_path(), 0..4)),
        prop::collection::vec(any::<u32>(), 0..4),
    )
        .prop_map(
            |((centre, left, right, bottom), filters, targets, focus, mru, homes)| WindowFile {
                profile: None,
                regions: RegionsFile {
                    centre,
                    left,
                    right,
                    bottom,
                },
                links: LinksFile {
                    filters: filters
                        .into_iter()
                        .map(|(driver, driven)| FilterFile { driver, driven })
                        .collect(),
                    targets: targets
                        .into_iter()
                        .map(|(from, to)| TargetFile { from, to })
                        .collect(),
                },
                focus,
                mru,
                navigator: Vec::new(),
                window: None,
                layouts: SavedLayouts::default(),
                dismissed: Dismissals::default(),
                link_browser: None,
                tasks: KeptTasks::default(),
                homes: Homes::of(&HomeNetworks::restored(&homes)),
                own_words: OwnWords::default(),
            },
        )
}

/// A list of home networks that is damaged or too long never costs the window
/// its layout, and what is good of it is kept (D982).
#[test]
fn damaged_home_networks_keep_the_layout() {
    use serde_json::json;

    let many: Vec<u32> = (1..=17).collect();
    for (homes, kept) in [
        (json!("64500"), vec![]),
        (json!({ "64500": true }), vec![]),
        (json!(null), vec![]),
        (
            json!([-1, 64500, 4_294_967_296_u64, "64501", 1.5]),
            vec![64500],
        ),
        (json!([64500, 64501, 64500]), vec![64500, 64501]),
        (json!(many), many[..16].to_vec()),
    ] {
        let whole = entry_of(None, "Rooms");
        let mut value = serde_json::to_value(&whole).expect("it is written");
        value["homes"] = homes;
        let read: WindowFile = serde_json::from_value(value).expect("it is read");
        assert_eq!(read.regions, whole.regions);
        assert_eq!(read.homes.networks().numbers(), kept);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Any file reads back as written, its unknown fields with it, and
    /// whatever it holds, the description it makes is taken by the core's
    /// loader without a panic.
    #[test]
    fn any_file_round_trips_and_loads(window in window_file()) {
        let file = WindowsFile { version: session_file::VERSION, windows: vec![window] };
        let bytes = session_file::write(&file).expect("written");
        prop_assert_eq!(session_file::parse(&bytes), Ok(file.clone()));
        let (desc, unavailable) = session_file::to_desc(&file.windows[0], &mut Views);
        let _loaded = Layout::restore_session_within(
            &desc,
            &Preset::Classic.desc(),
            ViewKind::Start.key(),
            kyubi_core::layout::ProfileRef::new(0),
            &[],
            &unavailable,
        );
    }

    /// Any bytes, and any valid file cut short, are parsed without a panic.
    #[test]
    fn any_bytes_parse_without_a_panic(
        bytes in prop::collection::vec(any::<u8>(), 0..256),
        cut in 0usize..400,
    ) {
        let _parsed = session_file::parse(&bytes);
        let _own = session_file::parse_profile(&bytes, None);
        let _work = session_file::parse_profile(&bytes, Some("work"));
        let whole = session_file::write(&WindowsFile {
            version: session_file::VERSION,
            windows: vec![every_kind()],
        })
        .expect("written");
        let _cut = session_file::parse(whole.get(..cut.min(whole.len())).unwrap_or_default());
    }
}

/// A fake actor that answers nothing.
struct Quiet(AcctId);

impl AccountHandle for Quiet {
    fn acct(&self) -> AcctId {
        self.0
    }

    fn command(&self, _command: Command) -> Result<(), ActorGone> {
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

pub(super) fn quiet(acct: AcctId) -> Arc<dyn AccountHandle> {
    Arc::new(Quiet(acct))
}

/// A fake actor that answers a restore's question from the rooms it has,
/// by ID and key, and counts the questions; it names those rooms for a
/// save.
struct Answering {
    acct: AcctId,
    has: Vec<(&'static str, RoomKey)>,
    asked: AtomicUsize,
}

impl AccountHandle for Answering {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Saved(SavedCommand::Find {
                rooms,
                threads,
                people,
                done,
            }) => {
                self.asked.fetch_add(1, Ordering::Relaxed);
                let rooms = rooms
                    .iter()
                    .map(|id| {
                        self.has
                            .iter()
                            .find(|(have, _)| *have == id.as_str())
                            .map(|(_, key)| *key)
                    })
                    .collect();
                let threads = threads.iter().map(|_| None).collect();
                let _answered = done.send(Found {
                    rooms,
                    threads,
                    people: people.iter().map(|_| None).collect(),
                });
            }
            Command::Saved(SavedCommand::Name {
                rooms,
                threads,
                people,
                done,
            }) => {
                let rooms = rooms
                    .iter()
                    .map(|room| {
                        self.has
                            .iter()
                            .find(|(_, key)| key == room)
                            .map(|(id, _)| SavedId::new((*id).to_owned()))
                    })
                    .collect();
                let threads = threads.iter().map(|_| None).collect();
                let _answered = done.send(Names {
                    rooms,
                    threads,
                    people: people.iter().map(|_| None).collect(),
                });
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The panels of a workspace, by view name and whether each is a
/// preview, sorted.
fn shown(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<(&'static str, bool)> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let mut shown: Vec<_> = ws
            .layout
            .panels()
            .into_iter()
            .map(|p| (ws.panel_view_name(p), ws.layout.is_preview(p)))
            .collect();
        shown.sort_unstable();
        shown
    })
}

/// What each panel of a workspace shows, in panel order.
fn kinds(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<PanelKind> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .map(|p| ws.panel_kind(p))
            .collect()
    })
}

/// How many panels of `kinds` are placeholders.
fn placeholders(kinds: &[PanelKind]) -> usize {
    kinds
        .iter()
        .filter(|k| matches!(k, PanelKind::Kept(_)))
        .count()
}

/// A window with a timeline of the first account's room, a preview of
/// the second's, the first account's settings and the second's
/// verification panel; the first room is named `!a:hs.test` and the
/// second `!b:hs.test` by their actors. Answers its saved window.
fn saved_window(
    cx: &mut TestAppContext,
    a: AcctId,
    b: AcctId,
) -> (WindowFile, Vec<(&'static str, bool)>) {
    let (workspace, cx) = workspace_of(cx, vec![quiet(a), quiet(b)]);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        ws.preview_room(1, RoomKey(1), false, window, cx);
        let from = ws.layout.focused_panel();
        let settings = ws.settings_facts(SettingsOf::Window).expect("facts");
        ws.edit(window, cx, |l| l.open(from, settings, OpenKind::Target));
        let from = ws.layout.focused_panel();
        let verification = ws.verification_facts(1).expect("facts");
        ws.edit(window, cx, |l| l.open(from, verification, OpenKind::Target));
        ws.session.named(
            0,
            &[RoomKey(1)],
            &[],
            &[],
            Names {
                rooms: vec![Some(SavedId::new("!a:hs.test".to_owned()))],
                threads: Vec::new(),
                people: Vec::new(),
            },
        );
        ws.session.named(
            1,
            &[RoomKey(1)],
            &[],
            &[],
            Names {
                rooms: vec![Some(SavedId::new("!b:hs.test".to_owned()))],
                threads: Vec::new(),
                people: Vec::new(),
            },
        );
    });
    cx.run_until_parked();
    let before = shown(&workspace, cx);
    let (file, panels, unnamed) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    assert_eq!((panels, unnamed), (before.len(), 0));
    let window = file.windows.into_iter().next().expect("one window");
    (window, before)
}

/// The key every user ID an account is asked about has.
const PERSON: u64 = 41;

/// Account `account`'s question in `ws`, with the answer that it has the
/// rooms of `has` and no other.
fn answer(ws: &Workspace, account: usize, has: &[(&str, RoomKey)]) -> (FindAsk, Found) {
    let ask = ws
        .find_asks()
        .into_iter()
        .find(|a| a.account == account)
        .expect("asked");
    let rooms = ask
        .rooms
        .iter()
        .map(|id| {
            has.iter()
                .find(|(have, _)| *have == id.as_str())
                .map(|(_, key)| *key)
        })
        .collect();
    let threads = ask.threads.iter().map(|_| None).collect();
    let people = ask.people.iter().map(|_| Some(UserKey(PERSON))).collect();
    let found = Found {
        rooms,
        threads,
        people,
    };
    (ask, found)
}

/// The room IDs a window file names, sorted.
fn room_ids(w: &WindowFile) -> Vec<String> {
    let mut ids = Vec::new();
    for region in [
        &w.regions.centre,
        &w.regions.left,
        &w.regions.right,
        &w.regions.bottom,
    ] {
        let mut stack: Vec<&NodeFile> = region.root.iter().collect();
        while let Some(node) = stack.pop() {
            match node {
                NodeFile::Split(split) => stack.extend(split.children.iter().map(|c| &c.node)),
                NodeFile::Tabs(tabs) => ids.extend(
                    tabs.panels
                        .iter()
                        .filter_map(|p| p.room.as_ref().map(|r| r.0.clone())),
                ),
            }
        }
    }
    ids.sort();
    ids
}

/// A window restores what another showed: every room panel waits for its
/// own account, each account's answer shows its panels under the same
/// panels, with nothing asked of the core and focus where it was, and the
/// preview is still a preview of the navigator, each through its own
/// account found by `acct-id`, whatever place the account has now.
#[gpui::test]
fn a_restored_window_shows_what_was_on_screen(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let (window, before) = saved_window(cx, a, b);
    // The accounts come back in the other order.
    let (workspace, cx) = workspace_of(cx, vec![quiet(b), quiet(a)]);
    let restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    cx.run_until_parked();
    assert_eq!(restored.case, SessionCase::AsWritten);
    assert!(restored.as_written());
    assert_eq!((restored.unavailable, restored.dropped_panels), (0, 0));
    assert_eq!(restored.waiting, 2);
    assert_eq!(placeholders(&kinds(&workspace, cx)), 2);

    // The second account here, the saved first, answers alone.
    let (focus, panels, revision) = workspace.update(cx, |ws, _| {
        (ws.layout.focus(), ws.layout.panels(), ws.revision)
    });
    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(ws, 1, &[("!a:hs.test", RoomKey(7))]);
        ws.account_found(&ask, &found, window_, cx)
    });
    assert_eq!((counts.revived, counts.closed), (1, 0));
    let after = workspace.update(cx, |ws, _| {
        (ws.layout.focus(), ws.layout.panels(), ws.revision)
    });
    assert_eq!(after, (focus, panels, revision), "nothing moved");
    let now = kinds(&workspace, cx);
    assert!(now.contains(&PanelKind::Timeline(1, RoomKey(7))));
    assert!(now.contains(&PanelKind::Settings(SettingsOf::Window)));
    assert!(now.contains(&PanelKind::Verification(0)));
    // The other account has not answered: its preview still waits.
    assert_eq!(placeholders(&now), 1);

    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(ws, 0, &[("!b:hs.test", RoomKey(8))]);
        ws.account_found(&ask, &found, window_, cx)
    });
    assert_eq!(counts.revived, 1);
    cx.run_until_parked();
    assert!(kinds(&workspace, cx).contains(&PanelKind::Timeline(0, RoomKey(8))));
    assert_eq!(shown(&workspace, cx), before);
}

/// Whether a person was opened or asked about, who, and why.
type Asked = (&'static str, PersonIn, Cause);

/// An actor that records why it is asked to follow whom.
struct Following {
    acct: AcctId,
    heard: Arc<std::sync::Mutex<Vec<Asked>>>,
}

impl AccountHandle for Following {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let said = match command {
            Command::Person(PersonCommand::Open { person, cause }) => ("open", person, cause),
            Command::Person(PersonCommand::Ask { person, cause }) => ("ask", person, cause),
            _ => return Ok(()),
        };
        if let Ok(mut heard) = self.heard.lock() {
            heard.push(said);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A person view comes back with its window, found again by the user ID the
/// sealed file has, and the account is told that it was restored, on which
/// it asks the homeserver nothing (D441). A save before the account answered
/// keeps the user ID. Opened by the user before the account has read the
/// person, it asks once.
#[gpui::test]
fn a_restored_person_view_asks_the_server_nothing(cx: &mut TestAppContext) {
    let acct = AcctId::new_random();
    let person = PersonIn {
        room: RoomKey(1),
        user: UserKey(5),
    };
    let (file, cx) = {
        let (workspace, cx) = workspace_of(cx, vec![quiet(acct)]);
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, person.room, OpenKind::Target, window, cx);
            let open = (Some(ws.layout.focused_panel().raw()), Some(person.user.0));
            ws.open_person(open, false, window, cx);
            let names = Names {
                rooms: vec![Some(SavedId::new("!a:hs.test".to_owned()))],
                threads: Vec::new(),
                people: vec![Some(SavedId::new("@p:hs.test".to_owned()))],
            };
            ws.session
                .named(0, &[person.room], &[], &[person.user], names);
        });
        cx.run_until_parked();
        let (file, _, unnamed) = cx
            .update(|_, cx| workspace.read(cx).session_file())
            .expect("a save");
        assert_eq!(unnamed, 0);
        (file, cx)
    };
    let saved = |file: &WindowFile| serde_json::to_string(file).expect("it serializes");
    let window = file.windows.into_iter().next().expect("one window");
    assert_eq!(saved(&window).matches("@p:hs.test").count(), 1);

    let heard = Arc::default();
    let actor = Arc::new(Following {
        acct,
        heard: Arc::clone(&heard),
    });
    let (workspace, cx) = workspace_of(cx, vec![actor]);
    let restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    cx.run_until_parked();
    assert_eq!(restored.waiting, 2);
    let (again, ..) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    assert_eq!(saved(&again.windows[0]).matches("@p:hs.test").count(), 1);
    assert_eq!(heard.lock().expect("heard").len(), 0);

    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(ws, 0, &[("!a:hs.test", RoomKey(7))]);
        ws.account_found(&ask, &found, window_, cx)
    });
    cx.run_until_parked();
    assert_eq!((counts.revived, counts.closed), (2, 0));
    let person = PersonIn {
        room: RoomKey(7),
        user: UserKey(PERSON),
    };
    assert!(kinds(&workspace, cx).contains(&PanelKind::Person(0, person)));
    let restored = ("open", person, Cause::Restored);
    assert_eq!(*heard.lock().expect("heard"), [restored]);

    for _ in 0..2 {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, person.room, OpenKind::Target, window, cx);
            let open = (Some(ws.layout.focused_panel().raw()), Some(person.user.0));
            ws.open_person(open, false, window, cx);
        });
        cx.run_until_parked();
    }
    let opened = ("ask", person, Cause::Opened);
    assert_eq!(*heard.lock().expect("heard"), [restored, opened]);
}

/// A save after a restore keeps every room ID, before any account
/// answered (the placeholders are written back as read) and after (the
/// panels shown again are named by what they were restored from), so a
/// quit after a restore never strips a panel of its room.
#[gpui::test]
fn a_save_after_a_restore_keeps_the_room_ids(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let (window, _) = saved_window(cx, a, b);
    let ids = room_ids(&window);
    assert_eq!(ids, ["!a:hs.test", "!b:hs.test"]);
    let (workspace, cx) = workspace_of(cx, vec![quiet(a), quiet(b)]);
    workspace.update_in(cx, |ws, window_, cx| {
        let _restored = ws.restore_window(&window, window_, cx);
    });
    let (waiting, _, _) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    assert_eq!(room_ids(&waiting.windows[0]), ids);
    assert_eq!(waiting.windows[0], window, "written back as it was read");

    workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(ws, 0, &[("!a:hs.test", RoomKey(5))]);
        let _counts = ws.account_found(&ask, &found, window_, cx);
        let (ask, found) = answer(ws, 1, &[("!b:hs.test", RoomKey(6))]);
        let _counts = ws.account_found(&ask, &found, window_, cx);
    });
    assert_eq!(placeholders(&kinds(&workspace, cx)), 0);
    let (file, _, unnamed) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    assert_eq!(unnamed, 0);
    assert_eq!(room_ids(&file.windows[0]), ids);
}

/// The panels of an account no longer here are dropped by the core's
/// loader, and that alone leaves the file as written; a room its account answers it no longer has closes its panel
/// when the answer comes; the rest of the layout stays (D110, Q267).
#[gpui::test]
fn a_panel_whose_account_or_room_is_gone_is_dropped(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let (window, before) = saved_window(cx, a, b);
    // Only the second account is here.
    let (workspace, cx) = workspace_of(cx, vec![quiet(b)]);
    let restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    cx.run_until_parked();
    // The first account's timeline; the settings are the window's.
    assert_eq!(restored.unavailable, 1);
    assert_eq!(restored.dropped_panels, 1);
    assert_eq!(restored.case, SessionCase::AsWritten);
    // Only the account's absence dropped them: the file is as written.
    assert!(restored.as_written());
    // It answers that it has left its room.
    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(ws, 0, &[]);
        ws.account_found(&ask, &found, window_, cx)
    });
    assert_eq!((counts.revived, counts.closed), (0, 1));
    let after = shown(&workspace, cx);
    assert!(before.iter().any(|(view, _)| *view == "timeline"));
    assert!(
        after
            .iter()
            .all(|(view, _)| !["timeline", "unavailable"].contains(view)),
        "{after:?}"
    );
    for view in ["settings", "verification", "navigator"] {
        assert!(after.contains(&(view, false)), "{view}");
    }
}

/// A layout of before D660 may hold settings of accounts beside the
/// window's, which `saved_window` has: they come back as that one panel,
/// also where an account is gone.
#[gpui::test]
fn an_accounts_settings_come_back_as_the_windows(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let (mut window, _) = saved_window(cx, a, b);
    let of = |acct: Option<AcctId>| PanelFile {
        account: acct.map(|acct| acct.to_string()),
        ..panel("settings")
    };
    let gone = AcctId::new_random();
    window.regions.right = RegionFile {
        visibility: VisibilityFile::Shown,
        size: 30,
        root: Some(tabs(vec![of(Some(b)), of(Some(gone)), of(Some(a))])),
    };
    let (workspace, cx) = workspace_of(cx, vec![quiet(a), quiet(b)]);
    workspace.update_in(cx, |ws, window_, cx| {
        let _restored = ws.restore_window(&window, window_, cx);
    });
    cx.run_until_parked();
    let settings = PanelKind::Settings(SettingsOf::Window);
    assert_eq!(showing(&workspace, cx, settings), 1);
}

/// What a restore cannot show yet is kept as it was written, never
/// dropped: a view this build does not have, with the role its links
/// need, a room of an account that did not answer, and a panel this build
/// cannot open again from the file. Only an account missing from the
/// registry and a panel that showed one message (D268) are dropped by the
/// loader; a room its account answers it does
/// not have closes when the answer comes. A kept panel is written back as
/// it was read, and the links that name it hold.
#[gpui::test]
fn what_cannot_be_shown_yet_is_kept_as_written(cx: &mut TestAppContext) {
    let (here, quiet_one) = (AcctId::new_random(), AcctId::new_random());
    let (workspace, cx) = workspace_of(cx, vec![quiet(here), quiet(quiet_one)]);
    let gone = "acct-00000000-0000-4000-8000-00000000dead";
    let (here_id, quiet_id) = (here.to_string(), quiet_one.to_string());
    let poll = PanelFile {
        view: "poll_board".to_owned(),
        account: Some(here_id.clone()),
        room: Some(Id("!p:hs.test".to_owned())),
        ..PanelFile::default()
    };
    let window = WindowFile {
        profile: None,
        regions: RegionsFile {
            centre: RegionFile {
                visibility: VisibilityFile::Shown,
                size: 0,
                root: Some(NodeFile::Split(SplitFile {
                    axis: AxisFile::Horizontal,
                    children: vec![
                        ChildFile {
                            weight: 2000,
                            node: tabs(vec![panel("start")]),
                        },
                        ChildFile {
                            weight: 5000,
                            node: tabs(vec![
                                poll.clone(),
                                with_room("timeline", &quiet_id, "!q:hs.test"),
                                with_room("timeline", &here_id, "!left:hs.test"),
                                with_room("timeline", gone, "!a:hs.test"),
                                with_room("timeline", &here_id, "!kept:hs.test"),
                                PanelFile {
                                    account: Some(here_id.clone()),
                                    ..panel("space_browser")
                                },
                                PanelFile {
                                    account: Some(here_id.clone()),
                                    ..panel("source")
                                },
                                PanelFile {
                                    account: Some(here_id.clone()),
                                    ..panel("event")
                                },
                            ]),
                        },
                        ChildFile {
                            weight: 5000,
                            node: tabs(vec![panel("log")]),
                        },
                    ],
                })),
            },
            left: RegionFile {
                visibility: VisibilityFile::Shown,
                size: 18,
                root: Some(tabs(vec![panel("navigator")])),
            },
            right: hidden(),
            bottom: hidden(),
        },
        // The unknown view is the source of a target link: it loads as a
        // navigation panel, so the link holds.
        links: LinksFile {
            filters: vec![FilterFile {
                driver: PanelPath(RegionName::Left, vec![], 0),
                driven: PanelPath(RegionName::Centre, vec![1], 0),
            }],
            targets: vec![TargetFile {
                from: PanelPath(RegionName::Centre, vec![1], 0),
                to: NodePath(RegionName::Centre, vec![2]),
            }],
        },
        focus: NodePath(RegionName::Centre, vec![0]),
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
    let restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    // The account not in the registry, the two panels that showed one
    // message and the browser of a space it does not name (D268, D490); no
    // region replaced, the links kept, the file good.
    assert_eq!(restored.case, SessionCase::AsWritten);
    assert_eq!((restored.rejected, restored.unavailable), (0, 4));
    assert_eq!(restored.dropped_panels, 4);
    assert!(restored.as_written());
    assert_eq!((restored.waiting, restored.kept), (3, 1));
    assert_eq!(workspace.update(cx, |ws, _| ws.layout.links().len()), 2);

    // The first account answers: one room left, one kept.
    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(ws, 0, &[("!kept:hs.test", RoomKey(4))]);
        ws.account_found(&ask, &found, window_, cx)
    });
    assert_eq!((counts.revived, counts.closed), (1, 1));
    let now = kinds(&workspace, cx);
    assert!(now.contains(&PanelKind::Timeline(0, RoomKey(4))));
    let reasons: Vec<Held> = workspace.update(cx, |ws, _| {
        let mut held: Vec<(u64, Held)> = now
            .iter()
            .filter_map(|k| match k {
                PanelKind::Kept(context) => ws.session.kept.get(context).map(|k| (*context, k.why)),
                _ => None,
            })
            .collect();
        held.sort_by_key(|(context, _)| *context);
        held.into_iter().map(|(_, why)| why).collect()
    });
    assert_eq!(reasons, [Held::UnknownView, Held::Waiting]);
    let written = workspace.update(cx, |ws, _| {
        let facts = ws
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| ws.layout.facts(p))
            .find(|f| {
                ws.session
                    .kept
                    .get(&f.context.raw())
                    .is_some_and(|k| k.why == Held::UnknownView)
            })
            .expect("the unknown view");
        assert!(matches!(facts.role, PanelRole::Navigation));
        ws.name_panel(&facts)
    });
    assert_eq!(written, poll);
    assert_eq!(workspace.update(cx, |ws, _| ws.layout.links().len()), 2);
}

/// Each account is asked on its own and its answer taken as it comes: an
/// account that answers has its panels shown while another that never
/// answers keeps its own waiting; an account with nothing left to ask is
/// not asked again when it syncs.
#[gpui::test]
fn each_account_answers_on_its_own(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let (window, _) = saved_window(cx, a, b);
    let answering = Arc::new(Answering {
        acct: a,
        has: vec![("!a:hs.test", RoomKey(3))],
        asked: AtomicUsize::new(0),
    });
    let handle: Arc<dyn AccountHandle> = Arc::<Answering>::clone(&answering);
    let (workspace, cx) = workspace_of(cx, vec![handle, quiet(b)]);
    workspace.update_in(cx, |ws, window_, cx| {
        let _restored = ws.restore_window(&window, window_, cx);
        ws.ask_finds(None, cx);
    });
    cx.run_until_parked();
    let now = kinds(&workspace, cx);
    assert!(now.contains(&PanelKind::Timeline(0, RoomKey(3))));
    assert_eq!(placeholders(&now), 1, "the quiet account's preview waits");
    assert_eq!(answering.asked.load(Ordering::Relaxed), 1);
    workspace.update(cx, |ws, cx| ws.account_synced(0, cx));
    cx.run_until_parked();
    assert_eq!(answering.asked.load(Ordering::Relaxed), 1);
}

/// Nothing is saved before the saved layout is read, so the layout a
/// window starts with never overwrites it.
#[gpui::test]
fn no_save_waits_before_the_restore(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_of(cx, vec![quiet(AcctId::new_random())]);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        assert_eq!(ws.session.saving, Saving::Waiting);
        assert!(ws.session.timer.is_none());
        assert!(ws.save_now(cx).is_none());
    });
}

/// Accounts that were not listed, or a registry not read as it is on
/// disk, mean no restore and no saving in this run; so does a file that
/// could not be read. A file that is not there starts saving.
#[gpui::test]
fn no_listing_means_no_saving(cx: &mut TestAppContext) {
    let (workspace, cx) = workspace_of(cx, vec![quiet(AcctId::new_random())]);
    for (read, wanted) in [
        (None, Saving::Off),
        (Some(WindowsRead::NoRegistry), Saving::Off),
        (Some(WindowsRead::Failed), Saving::Off),
        (Some(WindowsRead::None), Saving::On),
    ] {
        let state = workspace.update_in(cx, |ws, window, cx| {
            ws.session.saving = Saving::Waiting;
            assert!(ws.layout_read(read, window, cx).is_none());
            ws.session.saving
        });
        assert_eq!(state, wanted);
    }
    workspace.update_in(cx, |ws, window, cx| {
        ws.session.saving = Saving::Off;
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        assert!(ws.session.timer.is_none(), "no save waits");
    });
}

/// The core's weights survive the file: a split written with the
/// workspace's total reads back with it.
#[test]
fn weights_are_written_as_the_core_keeps_them() {
    let d = Preset::TwoChats.desc();
    let written = session_file::to_file(&d, None, &mut Views).expect("a tree");
    let Some(NodeFile::Split(split)) = &written.regions.centre.root else {
        panic!("a split");
    };
    let total: u32 = split.children.iter().map(|c| c.weight).sum();
    assert_eq!(total, WEIGHT_TOTAL);
    assert!(matches!(split.axis, AxisFile::Horizontal));

    // A hand-edited one-third split is scaled to the core's total.
    let mut edited = written.clone();
    if let Some(NodeFile::Split(split)) = &mut edited.regions.centre.root {
        for (child, weight) in split.children.iter_mut().zip([1, 2]) {
            child.weight = weight;
        }
    }
    let (back, _) = session_file::to_desc(&edited, &mut Views);
    let weights = back.centre.nodes.iter().find_map(|n| match n {
        NodeDesc::Split { weights, .. } => Some(weights.clone()),
        NodeDesc::Tabs { .. } => None,
    });
    let weights = weights.expect("a split");
    assert_eq!(weights.iter().sum::<u32>(), WEIGHT_TOTAL);
    assert!(weights[0] < weights[1]);
}

/// A window of a start group and, beside it in the centre, one group of
/// tabs for each of `groups`, with the navigator in the left dock.
fn window_of(groups: Vec<Vec<PanelFile>>) -> WindowFile {
    let mut children = vec![ChildFile {
        weight: 2000,
        node: tabs(vec![panel("start")]),
    }];
    children.extend(groups.into_iter().map(|g| ChildFile {
        weight: 5000,
        node: tabs(g),
    }));
    WindowFile {
        profile: None,
        regions: RegionsFile {
            centre: RegionFile {
                visibility: VisibilityFile::Shown,
                size: 0,
                root: Some(NodeFile::Split(SplitFile {
                    axis: AxisFile::Horizontal,
                    children,
                })),
            },
            left: RegionFile {
                visibility: VisibilityFile::Shown,
                size: 18,
                root: Some(tabs(vec![panel("navigator")])),
            },
            right: hidden(),
            bottom: hidden(),
        },
        links: LinksFile::default(),
        focus: NodePath(RegionName::Centre, vec![1]),
        mru: None,
        navigator: Vec::new(),
        window: None,
        layouts: SavedLayouts::default(),
        dismissed: Dismissals::default(),
        link_browser: None,
        tasks: KeptTasks::default(),
        homes: Homes::default(),
        own_words: OwnWords::default(),
    }
}

/// The bytes of a file holding `window` alone.
fn file_bytes(window: &WindowFile) -> Vec<u8> {
    session_file::write(&WindowsFile {
        version: session_file::VERSION,
        windows: vec![window.clone()],
    })
    .expect("written")
}

/// The context key of each panel of a workspace, in panel order.
fn contexts(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<u64> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .filter_map(|p| ws.layout.facts(p).map(|f| f.context.raw()))
            .collect()
    })
}

/// How many panels of a workspace show `kind`.
fn showing(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, kind: PanelKind) -> usize {
    kinds(workspace, cx).iter().filter(|k| **k == kind).count()
}

/// The panels of every region of `w`, in no set order.
fn file_panels(w: &WindowFile) -> Vec<PanelFile> {
    let mut panels = Vec::new();
    for region in [
        &w.regions.centre,
        &w.regions.left,
        &w.regions.right,
        &w.regions.bottom,
    ] {
        let mut stack: Vec<&NodeFile> = region.root.iter().collect();
        while let Some(node) = stack.pop() {
            match node {
                NodeFile::Split(split) => stack.extend(split.children.iter().map(|c| &c.node)),
                NodeFile::Tabs(tabs) => panels.extend(tabs.panels.iter().cloned()),
            }
        }
    }
    panels
}

/// The fields a later build wrote that this one does not read.
fn extra(key: &str) -> Extra {
    let mut map = serde_json::Map::new();
    map.insert(key.to_owned(), serde_json::Value::Bool(true));
    Extra(map)
}

/// A panel dropped only because its account is not in the registry is no
/// change to the file: nothing is set aside, so the removed account's
/// room IDs are in no copy. A panel dropped because its account lives in
/// another profile is a change, and the file is set aside before the
/// first save (with no manager here the set-aside fails, and saving
/// stops, which is how the test sees it was asked).
#[gpui::test]
fn a_removed_accounts_panels_set_nothing_aside(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let (window, _) = saved_window(cx, a, b);
    let bytes = file_bytes(&window);
    {
        let (workspace, cx) = workspace_of(cx, vec![quiet(b)]);
        let (restored, saving) = workspace.update_in(cx, |ws, window_, cx| {
            let restored =
                ws.layout_read(Some(WindowsRead::Read(bytes.clone().into())), window_, cx);
            (restored, ws.session.saving)
        });
        let restored = restored.expect("restored");
        assert_eq!((restored.unavailable, restored.dropped_panels), (1, 1));
        assert!(restored.as_written());
        assert_eq!(saving, Saving::On, "nothing was set aside");
    }
    let (workspace, cx) = workspace_of(cx, vec![quiet(a), quiet(b)]);
    let (restored, saving) = workspace.update_in(cx, |ws, window_, cx| {
        ws.accounts[1].profile = "work".to_owned();
        let restored = ws.layout_read(Some(WindowsRead::Read(bytes.into())), window_, cx);
        (restored, ws.session.saving)
    });
    let restored = restored.expect("restored");
    assert_eq!(restored.unavailable, 0);
    assert_eq!(restored.dropped_panels, 2, "the second account's panels");
    assert!(!restored.as_written());
    assert_eq!(saving, Saving::Off, "a set-aside was asked");
}

/// Two panels of one room, a split, wait under one key, are shown together
/// by the answer, and an open of the room focuses one of them; an answer
/// that the room is gone closes both.
#[gpui::test]
fn a_room_split_in_two_waits_under_one_key(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    let id = a.to_string();
    let window = window_of(vec![
        vec![with_room("timeline", &id, "!r:hs.test")],
        vec![with_room("timeline", &id, "!r:hs.test")],
    ]);
    {
        let (workspace, cx) = workspace_of(cx, vec![quiet(a)]);
        let restored = workspace.update_in(cx, |ws, window_, cx| {
            ws.restore_window(&window, window_, cx)
        });
        assert_eq!(restored.waiting, 1, "one entry for the two panels");
        let shown = contexts(&workspace, cx);
        let kept: Vec<u64> = workspace.update(cx, |ws, _| {
            shown
                .iter()
                .copied()
                .filter(|c| ws.session.kept.contains_key(c))
                .collect()
        });
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0], kept[1], "one key");
        let counts = workspace.update_in(cx, |ws, window_, cx| {
            let (ask, found) = answer(ws, 0, &[("!r:hs.test", RoomKey(5))]);
            assert_eq!(ask.rooms.len(), 1, "the room is asked about once");
            ws.account_found(&ask, &found, window_, cx)
        });
        assert_eq!(counts.revived, 2);
        assert_eq!(
            showing(&workspace, cx, PanelKind::Timeline(0, RoomKey(5))),
            2
        );
        let before = workspace.update(cx, |ws, _| ws.layout.panels());
        workspace.update_in(cx, |ws, window_, cx| {
            ws.open_room(0, RoomKey(5), OpenKind::Target, window_, cx);
        });
        let after = workspace.update(cx, |ws, _| ws.layout.panels());
        assert_eq!(before, after, "focused, not made again");
        let (file, _, unnamed) = cx
            .update(|_, cx| workspace.read(cx).session_file())
            .expect("a save");
        assert_eq!(unnamed, 0);
        assert_eq!(room_ids(&file.windows[0]), ["!r:hs.test", "!r:hs.test"]);
    }
    let (workspace, cx) = workspace_of(cx, vec![quiet(a)]);
    let _restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(ws, 0, &[]);
        ws.account_found(&ask, &found, window_, cx)
    });
    assert_eq!((counts.revived, counts.closed), (0, 2));
    assert_eq!(placeholders(&kinds(&workspace, cx)), 0);
}

/// A room the user opens while its restored panel waits is opened as it
/// would be, under a key of its own; once the answer shows the restored
/// panel, both panels show the room, and the next open of it focuses one
/// of them and makes nothing (the core has no way to give a panel another
/// key: TODO.md, "Saved window layouts").
#[gpui::test]
fn a_room_opened_while_its_panel_waits_is_not_made_a_third_time(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    let window = window_of(vec![vec![with_room(
        "timeline",
        &a.to_string(),
        "!r:hs.test",
    )]]);
    let (workspace, cx) = workspace_of(cx, vec![quiet(a)]);
    let _restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    workspace.update_in(cx, |ws, window_, cx| {
        ws.open_room(0, RoomKey(5), OpenKind::Target, window_, cx);
    });
    assert_eq!(
        showing(&workspace, cx, PanelKind::Timeline(0, RoomKey(5))),
        1
    );
    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(ws, 0, &[("!r:hs.test", RoomKey(5))]);
        ws.account_found(&ask, &found, window_, cx)
    });
    assert_eq!(counts.revived, 1);
    assert_eq!(
        showing(&workspace, cx, PanelKind::Timeline(0, RoomKey(5))),
        2
    );
    let before = workspace.update(cx, |ws, _| ws.layout.panels());
    workspace.update_in(cx, |ws, window_, cx| {
        ws.open_room(0, RoomKey(5), OpenKind::Target, window_, cx);
    });
    let after = workspace.update(cx, |ws, _| ws.layout.panels());
    assert_eq!(before, after, "focused, not made again");
    // Every lookup of the room gives the one key a panel shows first.
    let (first, second) = workspace.update(cx, |ws, _| {
        (
            ws.interned_context(0, RoomKey(5)),
            ws.interned_context(0, RoomKey(5)),
        )
    });
    assert_eq!(first, second);
    assert!(first.is_some_and(|c| contexts(&workspace, cx).contains(&c)));
}

/// The settings editor of a room is saved with its room, comes back once the
/// account answers, and is the one that opening the room's settings again
/// focuses, also where another was opened while it waited.
#[gpui::test]
fn a_rooms_settings_editor_is_restored(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    let saved = with_room(ROOM_SETTINGS_VIEW, &a.to_string(), "!r:hs.test");
    let window = window_of(vec![vec![saved.clone()]]);
    let of = SettingsOf::Room(0, RoomKey(5));
    let (workspace, cx) = workspace_of(cx, vec![quiet(a)]);
    workspace.update_in(cx, |ws, window_, cx| {
        let restored = ws.restore_window(&window, window_, cx);
        assert_eq!((restored.waiting, restored.unavailable), (1, 0));
        ws.open_editor(of, window_, cx);
        let (ask, found) = answer(ws, 0, &[("!r:hs.test", RoomKey(5))]);
        assert_eq!(ws.account_found(&ask, &found, window_, cx).revived, 1);
    });
    cx.run_until_parked();
    assert_eq!(showing(&workspace, cx, PanelKind::Settings(of)), 2);
    let (file, _, unnamed) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    assert_eq!(unnamed, 0);
    let panels = file_panels(&file.windows[0]);
    let same = |p: &&PanelFile| p.view == saved.view && p.room == saved.room;
    assert_eq!(panels.iter().filter(same).count(), 2);

    // Whichever of the two closes, the other is found.
    for close_last in [true, false] {
        workspace.update_in(cx, |ws, window_, cx| {
            let shows = |ws: &Workspace| {
                let mut all = ws.layout.panels();
                all.retain(|p| ws.panel_kind(*p) == PanelKind::Settings(of));
                all
            };
            let both = shows(ws);
            let closed = if close_last { both[1] } else { both[0] };
            ws.edit(window_, cx, |l| l.close(closed));
            let left = shows(ws);
            ws.open_editor(of, window_, cx);
            assert_eq!(shows(ws), left, "focused, not made again");
            if close_last {
                // The second comes back for the other half.
                ws.edit(window_, cx, Layout::reopen_closed);
                assert_eq!(shows(ws).len(), 2);
            }
        });
    }
}

/// Two saved new-tab panels come back as two new-tab panels, each with a
/// context of its own as `workspace::NewTab` makes them (D112), and are
/// saved again as new tabs.
#[gpui::test]
fn a_restored_new_tab_is_a_new_tab_of_its_own(cx: &mut TestAppContext) {
    let window = window_of(vec![vec![panel("new_tab")], vec![panel("new_tab")]]);
    let (workspace, cx) = workspace_of(cx, vec![quiet(AcctId::new_random())]);
    let restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    cx.run_until_parked();
    assert_eq!(restored.unavailable, 0);
    assert_eq!(
        showing(&workspace, cx, PanelKind::View(ViewKind::NewTab)),
        2
    );
    let mut keys = contexts(&workspace, cx);
    let all = keys.len();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), all, "no two panels share a context");
    assert!(!keys.contains(&ViewKind::NewTab.key().raw()));

    let (file, _, _) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    let saved = file.windows.first().expect("one window");
    let new_tabs = file_panels(saved)
        .iter()
        .filter(|p| p.view == "new_tab")
        .count();
    assert_eq!(new_tabs, 2);
}

/// An answer that leaves rooms out says nothing of them: their panels wait
/// on, and are neither shown nor closed; the account is asked about them
/// again.
#[gpui::test]
fn a_short_answer_leaves_the_rest_waiting(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    let id = a.to_string();
    let window = window_of(vec![
        vec![with_room("timeline", &id, "!x:hs.test")],
        vec![with_room("timeline", &id, "!y:hs.test")],
    ]);
    let (workspace, cx) = workspace_of(cx, vec![quiet(a)]);
    let _restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let (ask, _) = answer(ws, 0, &[]);
        assert_eq!(ask.rooms.len(), 2);
        let empty = Found {
            rooms: Vec::new(),
            threads: Vec::new(),
            people: Vec::new(),
        };
        let none = ws.account_found(&ask, &empty, window_, cx);
        let short = Found {
            rooms: vec![Some(RoomKey(3))],
            threads: Vec::new(),
            people: Vec::new(),
        };
        let some = ws.account_found(&ask, &short, window_, cx);
        (none, some)
    });
    assert_eq!(counts.0, FoundCounts::default());
    assert_eq!((counts.1.revived, counts.1.closed), (1, 0));
    let now = kinds(&workspace, cx);
    assert!(now.contains(&PanelKind::Timeline(0, RoomKey(3))));
    assert_eq!(placeholders(&now), 1);
    let asks = workspace.update(cx, |ws, _| ws.find_asks());
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].rooms, [SavedId::new("!y:hs.test".to_owned())]);
}

/// The fields a later build wrote are written back for every panel: one
/// made as it is, one shown again after its account answered, and one
/// still waiting.
#[gpui::test]
fn every_panel_keeps_what_this_build_does_not_read(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    let id = a.to_string();
    let window = window_of(vec![vec![
        PanelFile {
            rest: extra("shown_again"),
            ..with_room("timeline", &id, "!r:hs.test")
        },
        PanelFile {
            rest: extra("waiting"),
            ..with_room("timeline", &id, "!w:hs.test")
        },
        PanelFile {
            rest: extra("made"),
            ..panel("log")
        },
    ]]);
    let (workspace, cx) = workspace_of(cx, vec![quiet(a)]);
    let _restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let ask = ws.find_asks().into_iter().next().expect("asked");
        // The account answers for its first room only.
        let found = Found {
            rooms: vec![Some(RoomKey(2))],
            threads: Vec::new(),
            people: Vec::new(),
        };
        assert_eq!(ask.rooms[0].as_str(), "!r:hs.test");
        ws.account_found(&ask, &found, window_, cx)
    });
    assert_eq!(counts.revived, 1);
    let (file, _, _) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    let panels = file_panels(&file.windows[0]);
    for (view, room, key) in [
        ("timeline", Some("!r:hs.test"), "shown_again"),
        ("timeline", Some("!w:hs.test"), "waiting"),
        ("log", None, "made"),
    ] {
        let written = panels
            .iter()
            .find(|p| p.view == view && p.room.as_ref().map(|r| r.0.as_str()) == room)
            .expect("written");
        assert_eq!(written.rest, extra(key), "{view}");
    }
    let start = panels.iter().find(|p| p.view == "start").expect("start");
    assert_eq!(start.rest, Extra::default());
}

/// Two accounts with a panel on the same room ID are each answered for
/// their own panel alone.
#[gpui::test]
fn two_accounts_on_one_room_are_answered_apart(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let window = window_of(vec![
        vec![with_room("timeline", &a.to_string(), "!same:hs.test")],
        vec![with_room("timeline", &b.to_string(), "!same:hs.test")],
    ]);
    let (workspace, cx) = workspace_of(cx, vec![quiet(a), quiet(b)]);
    let restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    assert_eq!(restored.waiting, 2, "one entry for each account");
    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(ws, 0, &[("!same:hs.test", RoomKey(4))]);
        ws.account_found(&ask, &found, window_, cx)
    });
    assert_eq!((counts.revived, counts.closed), (1, 0));
    let now = kinds(&workspace, cx);
    assert!(now.contains(&PanelKind::Timeline(0, RoomKey(4))));
    assert!(!now.contains(&PanelKind::Timeline(1, RoomKey(4))));
    assert_eq!(placeholders(&now), 1, "the second account's panel waits");
    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(ws, 1, &[]);
        ws.account_found(&ask, &found, window_, cx)
    });
    assert_eq!((counts.revived, counts.closed), (0, 1));
    let now = kinds(&workspace, cx);
    assert!(now.contains(&PanelKind::Timeline(0, RoomKey(4))));
    assert_eq!(placeholders(&now), 0);
}

/// A thread panel and a thread list wait while threads are off for their
/// account, though the account has the room and the thread, and are shown
/// as the thread and the list once threads are on; a save names the
/// thread by its room and root.
#[gpui::test]
fn thread_panels_wait_for_threads(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    let id = a.to_string();
    let window = window_of(vec![
        vec![PanelFile {
            thread: Some(Id("$root".to_owned())),
            ..with_room("thread", &id, "!t:hs.test")
        }],
        vec![with_room("thread_list", &id, "!t:hs.test")],
    ]);
    let (workspace, cx) = workspace_of(cx, vec![quiet(a)]);
    let restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    assert_eq!(restored.waiting, 2);
    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let ask = ws.find_asks().into_iter().next().expect("asked");
        assert_eq!(ask.rooms.len(), 1);
        assert_eq!(ask.threads.len(), 1);
        let found = Found {
            rooms: vec![Some(RoomKey(2))],
            threads: vec![Some((RoomKey(2), ThreadKey(9)))],
            people: Vec::new(),
        };
        ws.account_found(&ask, &found, window_, cx)
    });
    assert_eq!((counts.revived, counts.closed, counts.waiting), (0, 0, 2));
    assert_eq!(placeholders(&kinds(&workspace, cx)), 2);

    // The features resolved again with threads still off show nothing.
    workspace.update(cx, |ws, cx| ws.modules_resolved(0, cx));
    assert_eq!(placeholders(&kinds(&workspace, cx)), 2);

    workspace.update(cx, |ws, cx| {
        let on = Resolution {
            active: true,
            tier: ServerTier::Spec,
            reason: GateReason::Active(ServerTier::Spec),
        };
        ws.features.set_account_resolutions(
            0,
            ServerFactsData::none(NetworkPolicy::Direct),
            vec![(ModuleId::new("threads"), on)],
        );
        ws.modules_resolved(0, cx);
    });
    cx.run_until_parked();
    let now = kinds(&workspace, cx);
    assert_eq!(placeholders(&now), 0);
    assert!(now.contains(&PanelKind::Thread(0, RoomKey(2), ThreadKey(9))));
    assert!(now.contains(&PanelKind::ThreadList(0, RoomKey(2))));
    let (file, _, unnamed) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    assert_eq!(unnamed, 0);
    let panels = file_panels(&file.windows[0]);
    let thread = panels.iter().find(|p| p.view == "thread").expect("thread");
    assert_eq!(thread.room, Some(Id("!t:hs.test".to_owned())));
    assert_eq!(thread.thread, Some(Id("$root".to_owned())));
}

/// A space browser comes back once its account says that it still has the
/// space and spaces are on for it, and a save names the space (D490).
#[gpui::test]
fn a_space_browser_comes_back(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    let window = window_of(vec![vec![with_room(
        "space_browser",
        &a.to_string(),
        "!s:hs.test",
    )]]);
    let (workspace, cx) = workspace_of(cx, vec![quiet(a)]);
    let restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.restore_window(&window, window_, cx)
    });
    assert_eq!((restored.waiting, restored.dropped_panels), (1, 0));
    let counts = workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(ws, 0, &[("!s:hs.test", RoomKey(6))]);
        ws.account_found(&ask, &found, window_, cx)
    });
    // Its features are not known yet.
    assert_eq!((counts.revived, counts.closed, counts.waiting), (0, 0, 1));
    assert_eq!(placeholders(&kinds(&workspace, cx)), 1);

    workspace.update(cx, |ws, cx| {
        let on = Resolution {
            active: true,
            tier: ServerTier::Spec,
            reason: GateReason::Active(ServerTier::Spec),
        };
        ws.features.set_account_resolutions(
            0,
            ServerFactsData::none(NetworkPolicy::Direct),
            vec![(ModuleId::new("spaces"), on)],
        );
        ws.modules_resolved(0, cx);
    });
    cx.run_until_parked();
    let now = kinds(&workspace, cx);
    assert_eq!(placeholders(&now), 0);
    let shown = now.iter().find_map(|kind| match kind {
        PanelKind::SpaceBrowser(context) => Some(*context),
        _ => None,
    });
    let browsed = cx.update(|_, cx| workspace.read(cx).browsed_space(shown.expect("a browser")));
    assert_eq!(browsed, Some((0, Some(RoomKey(6)))));
    let (file, _, unnamed) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    assert_eq!(unnamed, 0);
    let panels = file_panels(&file.windows[0]);
    let saved = panels.iter().find(|p| p.view == "space_browser");
    let space = saved.expect("a browser").room.clone();
    assert_eq!(space, Some(Id("!s:hs.test".to_owned())));
}

/// A waiting panel closed before its account answers, and reopened after,
/// is asked about again and shown.
#[gpui::test]
fn a_waiting_panel_reopened_after_the_answer_is_asked_again(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    let window = window_of(vec![
        vec![with_room("timeline", &a.to_string(), "!r:hs.test")],
        vec![panel("log")],
    ]);
    let answering = Arc::new(Answering {
        acct: a,
        has: vec![("!r:hs.test", RoomKey(3))],
        asked: AtomicUsize::new(0),
    });
    let handle: Arc<dyn AccountHandle> = Arc::<Answering>::clone(&answering);
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    workspace.update_in(cx, |ws, window_, cx| {
        let _restored = ws.restore_window(&window, window_, cx);
        let placeholder = ws
            .layout
            .panels()
            .into_iter()
            .find(|p| matches!(ws.panel_kind(*p), PanelKind::Kept(_)))
            .expect("the placeholder");
        ws.edit(window_, cx, |l| l.close(placeholder));
        ws.ask_finds(None, cx);
    });
    cx.run_until_parked();
    assert_eq!(answering.asked.load(Ordering::Relaxed), 1);
    assert_eq!(
        showing(&workspace, cx, PanelKind::Timeline(0, RoomKey(3))),
        0
    );

    workspace.update_in(cx, Workspace::reopen_closed);
    cx.run_until_parked();
    assert_eq!(answering.asked.load(Ordering::Relaxed), 2);
    let now = kinds(&workspace, cx);
    assert!(now.contains(&PanelKind::Timeline(0, RoomKey(3))));
    assert_eq!(placeholders(&now), 0);
}

/// A temporary directory with an account manager over it, removed on
/// drop.
pub(super) struct Temp(std::path::PathBuf);

impl Temp {
    pub(super) fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-ui-layouts-{}", AcctId::new_random()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    /// Puts accounts in the registry, each in the profile named with it.
    pub(super) fn register(&self, accounts: &[(AcctId, &str)]) {
        for (acct, profile) in accounts {
            self.register_by(*acct, profile, registry::NetworkPolicy::Tor);
        }
    }

    /// Puts an account in the registry that is connected by `network`.
    pub(super) fn register_by(
        &self,
        acct: AcctId,
        profile: &str,
        network: registry::NetworkPolicy,
    ) {
        let store = FileStore::new(&self.0.join("secrets")).expect("store");
        let book = AccountBook::open(&store, &self.0.join("data")).expect("book");
        let _added = book
            .add(acct, "https://hs.test", network, profile)
            .expect("the entry");
    }

    /// The file the registry is kept in.
    pub(super) fn registry(&self) -> std::path::PathBuf {
        self.0.join("data").join("accounts.enc")
    }

    pub(super) fn manager(&self, runtime: &tokio::runtime::Runtime) -> Arc<Manager> {
        let data = self.0.join("data");
        let store = FileStore::new(&self.0.join("secrets")).expect("store");
        let book = AccountBook::open(&store, &data).expect("book");
        Arc::new(Manager::new(
            runtime.handle().clone(),
            Arc::new(store) as Arc<dyn SecretStore>,
            data,
            self.0.join("cache"),
            self.0.join("config"),
            Vec::new(),
            Environment::Plain,
            Arc::new(book),
        ))
    }

    /// The set-aside copies of the file.
    fn rejected(&self) -> usize {
        std::fs::read_dir(self.0.join("data").join("session")).map_or(0, |dir| {
            dir.filter_map(Result::ok)
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with("windows.enc.rejected-")
                })
                .count()
        })
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// The first window of the file the manager reads now.
pub(super) fn read_back(
    runtime: &tokio::runtime::Runtime,
    manager: &Manager,
) -> Option<WindowFile> {
    match runtime.block_on(manager.load_window_layouts()).ok()? {
        WindowsRead::Read(bytes) => session_file::parse_profile(&bytes, None)
            .ok()
            .and_then(|(w, _)| w),
        _ => None,
    }
}

/// Runs the window's tasks until `done`, for at most five seconds.
pub(super) fn wait_for(cx: &mut VisualTestContext, mut done: impl FnMut() -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        if done() {
            return;
        }
        std::thread::park_timeout(std::time::Duration::from_millis(10));
    }
    panic!("timed out");
}

/// A login from a window goes into the window's profile (D37, D145): the
/// manager refuses it for want of Tor in a profile it was not told of,
/// and tries the server in the default one, which does not require it.
#[gpui::test]
fn a_login_goes_into_the_windows_profile(cx: &mut TestAppContext) {
    use kyubi_matrix::account::manager::ClientSettings;

    cx.executor().allow_parking();
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let temp = Temp::new();
    let manager = Arc::into_inner(temp.manager(&runtime))
        .expect("one owner")
        .with_profile(
            session_file::DEFAULT_PROFILE,
            ClientSettings {
                require_tor: false,
                ..ClientSettings::default()
            },
        );
    cx.update(|cx| cx.set_global(AccountsGlobal(Arc::new(manager))));
    let (workspace, cx) = workspace_of(cx, vec![quiet(AcctId::new_random())]);
    let mut said = |profile: Option<&str>| {
        workspace.update_in(cx, |ws, window_, cx| {
            ws.session.profile = profile.map(str::to_owned);
            ws.status = None;
            let login = crate::accounts::AddPassword {
                // The core refuses `http:` under any settings, so neither
                // login opens a connection.
                homeserver: "http://127.0.0.1:1".to_owned(),
                user: "synthetic".to_owned(),
                password: "synthetic".to_owned(),
            };
            ws.log_in_with_password(&login, window_, cx);
            assert_eq!(ws.pending_logins, 1, "the login runs");
        });
        for _ in 0..1000 {
            cx.run_until_parked();
            if workspace.read_with(cx, |ws, _| ws.pending_logins) == 0 {
                break;
            }
            std::thread::park_timeout(std::time::Duration::from_millis(10));
        }
        workspace.read_with(cx, |ws, _| {
            assert_eq!(ws.pending_logins, 0, "the login has not ended");
            ws.status.clone().map(|s| format!("{s:?}"))
        })
    };
    let unresolved = said(Some("unresolved")).expect("the login failed");
    let default = said(None).expect("the login failed");
    assert!(unresolved.contains("network.tor.required"), "{unresolved}");
    assert!(!default.contains("network.tor.required"), "{default}");
    assert!(default.contains("Login failed"), "{default}");
}

/// The file read at start, end to end through the manager: a file that
/// loads as written is restored and asks its accounts, and nothing is set
/// aside, though a removed account's panels were dropped; one that does
/// not is set aside once, and the layout saved after it; closing the
/// window saves, and so does quitting.
#[gpui::test]
fn a_read_file_is_restored_set_aside_and_saved(cx: &mut TestAppContext) {
    // The manager's writer answers from a tokio thread, which may wake a
    // GPUI task while the test scheduler steps; GPUI's test scheduler
    // allows that only once parking is (`gpui_scheduler` 0.3.0
    // `test_scheduler.rs`, `assert_correct_thread`).
    cx.executor().allow_parking();
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let (window, _) = saved_window(cx, a, b);
    let bytes = file_bytes(&window);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let temp = Temp::new();
    let manager = temp.manager(&runtime);
    assert_eq!(
        runtime.block_on(manager.save_window_layouts(bytes.clone())),
        Ok(true)
    );
    let global = Arc::clone(&manager);
    cx.update(|cx| cx.set_global(AccountsGlobal(global)));

    // Only the first account is here, and it has its room.
    {
        let answering = Arc::new(Answering {
            acct: a,
            has: vec![("!a:hs.test", RoomKey(3))],
            asked: AtomicUsize::new(0),
        });
        let handle: Arc<dyn AccountHandle> = Arc::<Answering>::clone(&answering);
        let (workspace, cx) = workspace_of(cx, vec![handle]);
        let restored = workspace.update_in(cx, |ws, window_, cx| {
            ws.layout_read(Some(WindowsRead::Read(bytes.clone().into())), window_, cx)
        });
        assert!(restored.is_some_and(Restored::as_written));
        cx.run_until_parked();
        assert_eq!(answering.asked.load(Ordering::Relaxed), 1);
        assert!(kinds(&workspace, cx).contains(&PanelKind::Timeline(0, RoomKey(3))));
        // A save now lands after anything asked before it.
        let written = workspace
            .update(cx, |ws, cx| ws.save_now(cx))
            .expect("a save");
        assert_eq!(runtime.block_on(written), Ok(true));
        assert_eq!(temp.rejected(), 0, "nothing set aside");
        let saved = read_back(&runtime, &manager).expect("saved");
        assert_eq!(room_ids(&saved), ["!a:hs.test"]);
        workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
    }

    // Both are here, the second in another profile: its panels are
    // dropped, the file set aside and the layout saved.
    assert_eq!(
        runtime.block_on(manager.save_window_layouts(bytes.clone())),
        Ok(true)
    );
    let (workspace, cx) = workspace_of(cx, vec![quiet(a), quiet(b)]);
    let restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.accounts[1].profile = "work".to_owned();
        ws.layout_read(Some(WindowsRead::Read(bytes.into())), window_, cx)
    });
    assert!(restored.is_some_and(|r| !r.as_written()));
    wait_for(cx, || {
        temp.rejected() == 1
            && read_back(&runtime, &manager).is_some_and(|w| room_ids(&w) == ["!a:hs.test"])
    });
    assert_eq!(workspace.update(cx, |ws, _| ws.session.saving), Saving::On);

    // An edit, then the window closed by its frame: the edit is saved.
    let verification = |w: &WindowFile| file_panels(w).iter().any(|p| p.view == "verification");
    assert!(read_back(&runtime, &manager).is_some_and(|w| !verification(&w)));
    workspace.update_in(cx, |ws, window_, cx| {
        let from = ws.layout.focused_panel();
        let facts = ws.verification_facts(0).expect("facts");
        ws.edit(window_, cx, |l| l.open(from, facts, OpenKind::Target));
    });
    assert!(cx.simulate_close());
    wait_for(cx, || {
        read_back(&runtime, &manager).is_some_and(|w| verification(&w))
    });

    // At quit the layout as it is then is saved, and waited for.
    let quit = workspace.update(cx, |ws, cx| {
        let shown = ws
            .layout
            .panels()
            .into_iter()
            .find(|p| matches!(ws.panel_kind(*p), PanelKind::Verification(0)))
            .expect("the verification panel");
        let _start = ws.layout.close(shown).expect("closed");
        ws.save_at_quit(cx)
    });
    runtime.block_on(quit);
    let saved = read_back(&runtime, &manager).expect("saved");
    assert!(!verification(&saved));
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
}

/// The file's name of the default profile is the registry's, and an entry
/// that names none is the default profile's (D118).
#[test]
fn an_entry_without_a_profile_is_the_default_profiles() {
    assert_eq!(
        session_file::DEFAULT_PROFILE,
        kyubi_matrix::storage::DEFAULT_PROFILE
    );
    assert!(session_file::names_profile(None, None));
    assert!(session_file::names_profile(Some("default"), None));
    assert!(session_file::names_profile(None, Some("default")));
    assert!(session_file::names_profile(Some("work"), Some("work")));
    assert!(!session_file::names_profile(Some("work"), None));
    assert!(!session_file::names_profile(None, Some("work")));
}

/// A window of the default profile showing `view` beside the start panel,
/// and the same of profile `profile`.
fn entry_of(profile: Option<&str>, view: &str) -> WindowFile {
    WindowFile {
        profile: profile.map(str::to_owned),
        ..window_of(vec![vec![panel(view)]])
    }
}

/// The bytes of a file holding `windows`, in order.
fn windows_bytes(windows: Vec<WindowFile>) -> Vec<u8> {
    session_file::write(&WindowsFile {
        version: session_file::VERSION,
        windows,
    })
    .expect("written")
}

/// The entries of the file a save writes now.
fn saved_entries(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<WindowFile> {
    let bytes = cx
        .update(|_, cx| workspace.read(cx).session_bytes())
        .expect("a save");
    session_file::parse(&bytes).expect("parsed").windows
}

/// The entry of `profile` among `entries`.
fn entry_named<'a>(entries: &'a [WindowFile], profile: Option<&str>) -> Option<&'a WindowFile> {
    entries
        .iter()
        .find(|w| session_file::names_profile(w.profile.as_deref(), profile))
}

/// Whether `w` holds a panel of view `view`.
fn holds(w: &WindowFile, view: &str) -> bool {
    file_panels(w).iter().any(|p| p.view == view)
}

/// Each profile reads its own entry and writes over it alone: a window of
/// profile B restores B's entry, not A's, and its save writes A's back as
/// it was read; of two entries of one profile the first is read, and the
/// later one is not written back, the file set aside first so that it
/// survives in the copy; a profile with no entry starts from the default
/// layout and its save adds its entry (D118).
#[gpui::test]
fn each_profile_keeps_its_own_entry(cx: &mut TestAppContext) {
    let a = entry_of(None, "log");
    let b = entry_of(Some("work"), "features");
    let bytes = windows_bytes(vec![a.clone(), b.clone()]);
    let read = |bytes: &[u8]| Some(WindowsRead::Read(bytes.to_vec().into()));

    // Profile B's window.
    {
        let (workspace, cx) = workspace_of(cx, vec![quiet(AcctId::new_random())]);
        let (restored, saving) = workspace.update_in(cx, |ws, window_, cx| {
            ws.session.profile = Some("work".to_owned());
            let restored = ws.layout_read(read(&bytes), window_, cx);
            (restored, ws.session.saving)
        });
        assert!(restored.is_some_and(Restored::as_written));
        assert_eq!(saving, Saving::On);
        let now = shown(&workspace, cx);
        assert!(now.contains(&("features", false)), "{now:?}");
        assert!(!now.contains(&("log", false)), "{now:?}");
        let entries = saved_entries(&workspace, cx);
        assert_eq!(entries.len(), 2);
        assert_eq!(entry_named(&entries, None), Some(&a), "A's entry as read");
        let own = entry_named(&entries, Some("work")).expect("B's entry");
        assert!(holds(own, "features") && !holds(own, "log"));
        workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
    }

    // The default profile's window reads A's.
    {
        let (workspace, cx) = workspace_of(cx, vec![quiet(AcctId::new_random())]);
        workspace.update_in(cx, |ws, window_, cx| {
            let _restored = ws.layout_read(read(&bytes), window_, cx);
        });
        let now = shown(&workspace, cx);
        assert!(now.contains(&("log", false)) && !now.contains(&("features", false)));
        let entries = saved_entries(&workspace, cx);
        assert_eq!(entry_named(&entries, Some("work")), Some(&b), "B's as read");
        workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
    }

    // Two entries of the default profile: the first is read; the second
    // is not written back, and the file is set aside before the first
    // save (with no manager here the set-aside fails and saving stops,
    // which is how the test sees it was asked).
    {
        let twice = windows_bytes(vec![a.clone(), b.clone(), entry_of(None, "settings")]);
        let (workspace, cx) = workspace_of(cx, vec![quiet(AcctId::new_random())]);
        let (restored, saving) = workspace.update_in(cx, |ws, window_, cx| {
            let restored = ws.layout_read(read(&twice), window_, cx);
            (restored, ws.session.saving)
        });
        assert!(
            restored.is_some_and(Restored::as_written),
            "the first loaded"
        );
        assert_eq!(saving, Saving::Off, "a set-aside was asked");
        assert!(shown(&workspace, cx).contains(&("log", false)));
        workspace.update(cx, |ws, _| ws.session.saving = Saving::On);
        let entries = saved_entries(&workspace, cx);
        assert_eq!(entries.len(), 2, "the later entry is not written back");
        assert!(!entries.iter().any(|w| holds(w, "settings")));
        workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
    }

    // A profile with no entry.
    let (workspace, cx) = workspace_of(cx, vec![quiet(AcctId::new_random())]);
    let (restored, saving) = workspace.update_in(cx, |ws, window_, cx| {
        ws.session.profile = Some("home".to_owned());
        let restored = ws.layout_read(read(&bytes), window_, cx);
        (restored, ws.session.saving)
    });
    assert_eq!(restored, None);
    assert_eq!(saving, Saving::On);
    let entries = saved_entries(&workspace, cx);
    assert_eq!(entries.len(), 3);
    assert_eq!(entry_named(&entries, None), Some(&a));
    assert_eq!(entry_named(&entries, Some("work")), Some(&b));
    assert!(entry_named(&entries, Some("home")).is_some_and(|w| !holds(w, "log")));
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
}

/// What a profile dismissed on its privacy dashboard, and the networks it
/// marked as home, are saved in its own entry and read from there alone,
/// without the accounts that left since (D593, D982).
#[gpui::test]
fn each_profile_keeps_its_own_dismissals(cx: &mut TestAppContext) {
    use kyubi_core::privacy_audit::{Kind, Mark, Severity};

    use super::privacy::account_number;
    let [here, there, gone] = [(); 3].map(|()| AcctId::new_random());
    let mark = |kind, accounts: &[AcctId]| Mark {
        kind,
        severity: Severity::Medium,
        subject: 7,
        accounts: accounts
            .iter()
            .map(|acct| account_number(&acct.to_string()))
            .collect(),
        room_accounts: Vec::new(),
        count: 2,
        others: 0,
        name: false,
        stale: false,
        unsigned: false,
    };
    let entry = |profile, marks: &[Mark]| WindowFile {
        dismissed: Dismissals::of(marks),
        link_browser: None,
        homes: Homes::default(),
        own_words: OwnWords::default(),
        ..entry_of(profile, "log")
    };
    let theirs = entry(None, &[mark(Kind::Server, &[there])]);
    let mut ours = entry(
        Some("work"),
        &[
            mark(Kind::Address, &[here, gone]),
            mark(Kind::Name, &[gone]),
        ],
    );
    ours.homes = Homes::of(&HomeNetworks::restored(&[64500, 64501]));
    let bytes = windows_bytes(vec![theirs.clone(), ours]);
    let (workspace, cx) = workspace_of(cx, vec![quiet(here)]);
    workspace.update_in(cx, |ws, window_, cx| {
        ws.session.profile = Some("work".to_owned());
        ws.accounts[0].profile = "work".to_owned();
        let read = Some(WindowsRead::Read(bytes.into()));
        let _restored = ws.layout_read(read, window_, cx);
    });
    let left = [mark(Kind::Address, &[here])];
    assert!(workspace.read_with(cx, |ws, _| ws.privacy.dismissed == left));
    let homes = workspace.read_with(cx, |ws, _| ws.privacy.homes.0.numbers().to_vec());
    assert_eq!(homes, [64500, 64501]);

    workspace.update(cx, |ws, _| {
        ws.privacy.dismissed.push(mark(Kind::Bound, &[here]));
        ws.privacy.homes.0.unmark(64500);
    });
    let entries = saved_entries(&workspace, cx);
    assert_eq!(entry_named(&entries, None), Some(&theirs), "as it was read");
    let own = entry_named(&entries, Some("work")).expect("the entry");
    let now = [mark(Kind::Address, &[here]), mark(Kind::Bound, &[here])];
    assert_eq!(own.dismissed.clone().marks(), now);
    assert_eq!(own.homes.networks().numbers(), [64501]);
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
}

/// A switch of profile saves the entry of the one left and shows the other
/// as its own entry has it; a profile with no entry starts from the default
/// layout; and the one left is shown again as it was (D118, D240).
#[gpui::test]
fn a_profile_switch_saves_one_entry_and_restores_another(cx: &mut TestAppContext) {
    let bytes = windows_bytes(vec![
        entry_of(None, "log"),
        entry_of(Some("work"), "features"),
    ]);
    let config = Config::new(&[("work", "{}"), ("home", "{}")]);
    let (stage, cx) = staged(cx, &config, Some(WindowsRead::Read(bytes.into())));
    let (default, _) = connect(&stage, cx, "default", vec![quiet(AcctId::new_random())]);
    default.update_in(cx, |ws, window_, cx| {
        // An edit in the default profile's workspace.
        let from = ws.layout.focused_panel();
        ws.edit(window_, cx, |l| {
            l.open(from, ViewKind::AccountManager.facts(), OpenKind::Target)
        });
    });
    let before = shown(&default, cx);
    assert!(before.contains(&("account_manager", false)));

    let (work, restored) = connect(&stage, cx, "work", vec![quiet(AcctId::new_random())]);
    assert!(restored.is_some_and(Restored::as_written));
    let now = shown(&work, cx);
    assert!(now.contains(&("features", false)) && !now.contains(&("log", false)));
    let entries = saved_entries(&work, cx);
    assert_eq!(entries.len(), 2);
    let left = entry_named(&entries, None).expect("the default's entry");
    assert!(
        holds(left, "log") && holds(left, "account_manager"),
        "saved"
    );

    // A profile with no entry.
    let (home, restored) = connect(&stage, cx, "home", vec![quiet(AcctId::new_random())]);
    assert_eq!(restored, None);
    let now = shown(&home, cx);
    assert!(!now.contains(&("features", false)) && now.contains(&("navigator", false)));
    assert_eq!(saved_entries(&home, cx).len(), 3);

    // Back to the default profile, as it was left.
    assert_eq!(show(&stage, cx, "default"), default);
    assert_eq!(shown(&default, cx), before);
    for ws in [&default, &work, &home] {
        ws.update(cx, |ws, _| ws.session.saving = Saving::Off);
    }
}

/// A window reads its own profile's settings (D145): the theme mode, the
/// identity colours' switches and the settings editor's subject are the
/// default profile's when it opens and the other's once it switches, and
/// what the other profile leaves unset is the application's.
#[gpui::test]
fn a_window_reads_its_own_profiles_settings(cx: &mut TestAppContext) {
    use crate::settings_editor::{Subject, Tab};
    use kyubi_core::appearance::ThemeMode;

    let config = Config::new(&[(
        "work",
        r#"{ "appearance.colours.mode": "dark", "appearance.identity_colours.avatars": false }"#,
    )]);
    config.write(
        "settings.jsonc",
        r#"{ "appearance.colours.mode": "light", "appearance.identity_colours.tab_name": false }"#,
    );
    let (stage, cx) = staged(cx, &config, None);
    let read = |cx: &mut VisualTestContext| {
        let workspace = stage.read_with(cx, |stage, _| stage.workspace().clone());
        workspace.update(cx, |ws, cx| {
            let subject = ws.subject(SettingsOf::Window, Tab::Profile, cx);
            let Ok(Subject::Window { profile, .. }) = subject else {
                panic!("the window's editor is for the window");
            };
            let colours = &ws.identity_colours;
            (profile, ws.theme_mode(), colours.tab_name, colours.avatars)
        })
    };
    let default = ("default".to_owned(), ThemeMode::Light, false, true);
    let _shown = show(&stage, cx, "default");
    assert_eq!(read(cx), default);
    let _shown = show(&stage, cx, "work");
    assert_eq!(read(cx), ("work".to_owned(), ThemeMode::Dark, false, false));
    let _shown = show(&stage, cx, "default");
    assert_eq!(read(cx), default);
}

/// The list at a timeline's side, its members or its threads, is saved with
/// its panel and is there again when the panel is; one hidden stays hidden; before the account answers
/// a save writes the placeholder's as read (D118).
#[gpui::test]
fn the_list_at_a_timelines_side_comes_back(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    let window = {
        let (workspace, cx) = workspace_of(cx, vec![quiet(a)]);
        workspace.update_in(cx, |ws, window_, cx| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window_, cx);
            let focused = ws.layout.focused_panel();
            assert_eq!(ws.panel_kind(focused), PanelKind::Timeline(0, RoomKey(1)));
            ws.toggle_sidebar(SidebarList::Members, window_, cx);
            assert!(ws.members_shown(focused.raw()));
            ws.open_room(0, RoomKey(2), OpenKind::Target, window_, cx);
            ws.open_room(0, RoomKey(21), OpenKind::Target, window_, cx);
            ws.toggle_sidebar(SidebarList::Threads, window_, cx);
            ws.session.named(
                0,
                &[RoomKey(1), RoomKey(2), RoomKey(21)],
                &[],
                &[],
                Names {
                    rooms: vec![
                        Some(SavedId::new("!m:hs.test".to_owned())),
                        Some(SavedId::new("!n:hs.test".to_owned())),
                        Some(SavedId::new("!t:hs.test".to_owned())),
                    ],
                    threads: Vec::new(),
                    people: Vec::new(),
                },
            );
        });
        let (file, ..) = cx
            .update(|_, cx| workspace.read(cx).session_file())
            .expect("a save");
        file.windows.into_iter().next().expect("a window")
    };
    let beside = |w: &WindowFile, room: &str| {
        file_panels(w)
            .into_iter()
            .find(|p| p.room.as_ref().is_some_and(|r| r.0 == room))
            .map(|p| p.sidebar())
    };
    let (members, threads) = (Some(SidebarList::Members), Some(SidebarList::Threads));
    let all = |w: &WindowFile| ["!m:hs.test", "!n:hs.test", "!t:hs.test"].map(|r| beside(w, r));
    let saved = [Some(members), Some(None), Some(threads)];
    assert_eq!(all(&window), saved);

    let (workspace, cx) = workspace_of(cx, vec![quiet(a)]);
    workspace.update_in(cx, |ws, window_, cx| {
        let _restored = ws.restore_window(&window, window_, cx);
    });
    let (waiting, ..) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    assert_eq!(all(&waiting.windows[0]), saved);
    workspace.update_in(cx, |ws, window_, cx| {
        let (ask, found) = answer(
            ws,
            0,
            &[
                ("!m:hs.test", RoomKey(5)),
                ("!n:hs.test", RoomKey(6)),
                ("!t:hs.test", RoomKey(7)),
            ],
        );
        let _counts = ws.account_found(&ask, &found, window_, cx);
    });
    cx.run_until_parked();
    let sidebars = workspace.update(cx, |ws, _| {
        let mut sidebars: Vec<(PanelKind, Option<SidebarList>)> = ws
            .layout
            .panels()
            .into_iter()
            .filter(|p| matches!(ws.panel_kind(*p), PanelKind::Timeline(..)))
            .map(|p| (ws.panel_kind(p), ws.sidebar_to_save(p.raw())))
            .collect();
        sidebars.sort_by_key(|(kind, _)| format!("{kind:?}"));
        sidebars
    });
    assert_eq!(
        sidebars,
        [
            (PanelKind::Timeline(0, RoomKey(5)), members),
            (PanelKind::Timeline(0, RoomKey(6)), None),
            (PanelKind::Timeline(0, RoomKey(7)), threads),
        ]
    );
    let (file, ..) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    assert_eq!(all(&file.windows[0]), saved);
}

/// A window whose navigator browses space `!s` of the first account and
/// folds `!s` and `!t` there, and `!u` in the second account. Answers its
/// saved entry.
fn navigator_window(cx: &mut TestAppContext, a: AcctId, b: AcctId) -> WindowFile {
    let (workspace, cx) = workspace_of(cx, vec![quiet(a), quiet(b)]);
    workspace.update(cx, |ws, _| {
        ws.navigator.fold_too(0, &[RoomKey(4), RoomKey(5)]);
        ws.navigator.fold_too(1, &[RoomKey(4)]);
        ws.nav.tab = Tab::Space(RoomKey(4));
        let id = |s: &str| Some(SavedId::new(s.to_owned()));
        ws.session.named(
            0,
            &[RoomKey(4), RoomKey(5)],
            &[],
            &[],
            Names {
                rooms: vec![id("!s:hs.test"), id("!t:hs.test")],
                threads: Vec::new(),
                people: Vec::new(),
            },
        );
        ws.session.named(
            1,
            &[RoomKey(4)],
            &[],
            &[],
            Names {
                rooms: vec![id("!u:hs.test")],
                threads: Vec::new(),
                people: Vec::new(),
            },
        );
    });
    let (file, ..) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    file.windows.into_iter().next().expect("a window")
}

/// The navigator entries of `w`, by account, sorted.
fn navs(w: &WindowFile) -> Vec<NavFile> {
    let mut navs = w.navigator.clone();
    navs.sort_by(|x, y| x.account.cmp(&y.account));
    navs
}

/// The navigator's folds and browsed space are saved per account, by
/// `acct-id` and room ID, written back as read until the account answers,
/// and restored then, whatever place the account has now: the spaces it
/// still has fold again and the space it browsed is browsed; one it no
/// longer has is dropped, unfolded and not browsed. An account not here
/// takes its entry along (D118).
#[gpui::test]
fn the_navigators_folds_and_space_come_back(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let window = navigator_window(cx, a, b);
    let id = |s: &str| Id(s.to_owned());
    assert_eq!(
        navs(&window),
        navs(&WindowFile {
            navigator: vec![
                NavFile {
                    account: a.to_string(),
                    folded: vec![id("!s:hs.test"), id("!t:hs.test")],
                    browsed: true,
                    space: Some(id("!s:hs.test")),
                    direct: false,
                },
                NavFile {
                    account: b.to_string(),
                    folded: vec![id("!u:hs.test")],
                    browsed: false,
                    space: None,
                    direct: false,
                },
            ],
            ..window.clone()
        })
    );

    // The accounts come back in the other order.
    {
        let (workspace, cx) = workspace_of(cx, vec![quiet(b), quiet(a)]);
        workspace.update_in(cx, |ws, window_, cx| {
            let _restored = ws.restore_window(&window, window_, cx);
        });
        let (waiting, ..) = cx
            .update(|_, cx| workspace.read(cx).session_file())
            .expect("a save");
        assert_eq!(navs(&waiting.windows[0]), navs(&window), "written as read");
        // The first account here, the saved second, has no space left.
        workspace.update_in(cx, |ws, window_, cx| {
            let (ask, found) = answer(ws, 0, &[]);
            let _counts = ws.account_found(&ask, &found, window_, cx);
        });
        // The saved first has `!s` still, not `!t`, and `!s` is one of its
        // tabs.
        workspace.update_in(cx, |ws, window_, cx| {
            ws.accounts[1].spaces = [space_tab(9)].into_iter().collect();
            let (ask, found) = answer(ws, 1, &[("!s:hs.test", RoomKey(9))]);
            let _counts = ws.account_found(&ask, &found, window_, cx);
        });
        let (folds, browsed) = workspace.update(cx, |ws, _| {
            (
                (
                    ws.navigator.folds(0).to_vec(),
                    ws.navigator.folds(1).to_vec(),
                ),
                (ws.nav.account, ws.nav.tab),
            )
        });
        assert_eq!(folds, (Vec::new(), vec![9]));
        assert_eq!(browsed, (1, Tab::Space(RoomKey(9))));
        let (file, ..) = cx
            .update(|_, cx| workspace.read(cx).session_file())
            .expect("a save");
        assert_eq!(
            navs(&file.windows[0]),
            [NavFile {
                account: a.to_string(),
                folded: vec![id("!s:hs.test")],
                browsed: true,
                space: Some(id("!s:hs.test")),
                direct: false,
            }]
        );
    }

    // The answer comes before the account's spaces: the space is browsed
    // once they are there, and a save made before that still names it.
    {
        let (workspace, cx) = workspace_of(cx, vec![quiet(b), quiet(a)]);
        workspace.update_in(cx, |ws, window_, cx| {
            let _restored = ws.restore_window(&window, window_, cx);
            let (ask, found) = answer(ws, 1, &[("!s:hs.test", RoomKey(9))]);
            let _counts = ws.account_found(&ask, &found, window_, cx);
        });
        let browsed = |ws: &mut Workspace, _: &mut gpui::Context<'_, Workspace>| ws.nav.tab;
        assert_eq!(workspace.update(cx, browsed), Tab::Outside);
        let (file, ..) = cx
            .update(|_, cx| workspace.read(cx).session_file())
            .expect("a save");
        let named: Vec<_> = navs(&file.windows[0])
            .into_iter()
            .filter(|n| n.browsed)
            .map(|n| (n.account, n.space))
            .collect();
        assert_eq!(named, [(a.to_string(), Some(id("!s:hs.test")))]);
        workspace.update(cx, |ws, cx| {
            ws.accounts[1].spaces = [space_tab(9)].into_iter().collect();
            ws.browse_found(1, &[DiffKind::Append], cx);
        });
        assert_eq!(workspace.update(cx, browsed), Tab::Space(RoomKey(9)));
        // Not again: what the user browses next stays.
        workspace.update(cx, |ws, cx| {
            ws.browse_tab(Tab::Outside, cx);
            ws.browse_found(1, &[DiffKind::Append], cx);
        });
        assert_eq!(workspace.update(cx, browsed), Tab::Outside);
    }

    // The browsed space is gone: the account is browsed, outside any space.
    {
        let (workspace, cx) = workspace_of(cx, vec![quiet(b), quiet(a)]);
        workspace.update_in(cx, |ws, window_, cx| {
            let _restored = ws.restore_window(&window, window_, cx);
            let (ask, found) = answer(ws, 1, &[("!t:hs.test", RoomKey(8))]);
            let _counts = ws.account_found(&ask, &found, window_, cx);
        });
        let (folds, browsed) = workspace.update(cx, |ws, _| {
            (ws.navigator.folds(1).to_vec(), (ws.nav.account, ws.nav.tab))
        });
        assert_eq!(folds, vec![8]);
        assert_eq!(browsed, (1, Tab::Outside));
    }

    // Only the second account is here: the first's entry goes with it.
    let (workspace, cx) = workspace_of(cx, vec![quiet(b)]);
    workspace.update_in(cx, |ws, window_, cx| {
        let _restored = ws.restore_window(&window, window_, cx);
    });
    let (file, ..) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    let accounts: Vec<String> = navs(&file.windows[0])
        .into_iter()
        .map(|n| n.account)
        .collect();
    assert_eq!(accounts, [b.to_string()]);
}

/// The docks' visibility survives a save and a restore, end to end
/// through the start's read and the account's answer, which browses the
/// navigator: the navigator's dock hidden or shown, the right and bottom
/// docks shown, hidden or drawn while focused (D110, D118).
#[gpui::test]
fn the_docks_visibility_survives_a_save_and_a_restore(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    for (left, right, bottom) in [
        (
            VisibilityFile::Hidden,
            VisibilityFile::Shown,
            VisibilityFile::AutoHide,
        ),
        (
            VisibilityFile::Shown,
            VisibilityFile::Hidden,
            VisibilityFile::Shown,
        ),
    ] {
        let mut window = window_of(vec![vec![with_room(
            "timeline",
            &a.to_string(),
            "!r:hs.test",
        )]]);
        window.regions.left.visibility = left;
        window.regions.right = RegionFile {
            visibility: right,
            size: 30,
            root: Some(tabs(vec![panel("log")])),
        };
        window.regions.bottom = RegionFile {
            visibility: bottom,
            size: 12,
            root: Some(tabs(vec![panel("features")])),
        };
        window.navigator = vec![NavFile {
            account: a.to_string(),
            browsed: true,
            ..NavFile::default()
        }];
        let wanted = (left, right, bottom);
        let mut bytes = file_bytes(&window);
        // Restored, and the restore saved and restored again.
        for _ in 0..2 {
            let answering = Arc::new(Answering {
                acct: a,
                has: vec![("!r:hs.test", RoomKey(3))],
                asked: AtomicUsize::new(0),
            });
            let handle: Arc<dyn AccountHandle> = Arc::<Answering>::clone(&answering);
            let (workspace, cx) = workspace_of(cx, vec![handle]);
            let restored = workspace.update_in(cx, |ws, window_, cx| {
                ws.layout_read(Some(WindowsRead::Read(bytes.clone().into())), window_, cx)
            });
            assert!(restored.is_some_and(Restored::as_written));
            cx.run_until_parked();
            assert_eq!(answering.asked.load(Ordering::Relaxed), 1);
            let (docks, timeline) = workspace.update(cx, |ws, _| {
                let file = |r| match ws.layout.dock_visibility(r) {
                    Visibility::Shown => VisibilityFile::Shown,
                    Visibility::Hidden => VisibilityFile::Hidden,
                    Visibility::AutoHide => VisibilityFile::AutoHide,
                };
                let docks = (
                    file(Region::Left),
                    file(Region::Right),
                    file(Region::Bottom),
                );
                let timeline = ws
                    .layout
                    .panels()
                    .into_iter()
                    .any(|p| ws.panel_kind(p) == PanelKind::Timeline(0, RoomKey(3)));
                (docks, timeline)
            });
            assert!(timeline, "the account answered");
            assert_eq!(docks, wanted, "after the answer");
            let saved = cx
                .update(|_, cx| workspace.read(cx).session_bytes())
                .expect("a save");
            let (own, _) = session_file::parse_profile(&saved, None).expect("parsed");
            let own = own.expect("the entry");
            assert_eq!(
                (
                    own.regions.left.visibility,
                    own.regions.right.visibility,
                    own.regions.bottom.visibility
                ),
                wanted,
                "as saved"
            );
            bytes = saved;
            workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
        }
    }
}

/// A space tab of space `key`, as an actor's batch gives it.
fn space_tab(key: u64) -> kyubi_matrix::account::rows::SpaceTab {
    kyubi_matrix::account::rows::SpaceTab {
        space: RoomKey(key),
        name: String::new(),
        face: kyubi_matrix::account::avatars::Face::default(),
    }
}

/// An entry of the window's profile that does not parse has the file set
/// aside (with no manager here the set-aside fails, and saving stops,
/// which is how the test sees it was asked), and the save after it writes
/// every other profile's entry back as read, beside the window's new one
/// in the place of the one that did not parse (D118). The manager's
/// writer is left out: its answer would wake the window's task from a
/// thread of its own, which GPUI's test scheduler refuses.
#[gpui::test]
fn an_unparsed_entry_keeps_the_other_profiles_entries(cx: &mut TestAppContext) {
    let work = entry_of(Some("work"), "features");
    let bytes = serde_json::to_vec(&serde_json::json!({
        "version": session_file::VERSION,
        "windows": [{"regions": 7}, serde_json::to_value(&work).expect("json")],
    }))
    .expect("bytes");
    let (workspace, cx) = workspace_of(cx, vec![quiet(AcctId::new_random())]);
    let (restored, saving) = workspace.update_in(cx, |ws, window_, cx| {
        let restored = ws.layout_read(Some(WindowsRead::Read(bytes.into())), window_, cx);
        (restored, ws.session.saving)
    });
    assert_eq!(restored, None);
    assert_eq!(saving, Saving::Off, "a set-aside was asked");
    workspace.update(cx, |ws, _| ws.session.saving = Saving::On);
    let entries = saved_entries(&workspace, cx);
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .first()
            .is_some_and(|w| w.profile.is_none() && holds(w, "navigator"))
    );
    assert_eq!(entries.get(1), Some(&work), "as read");
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
}

/// A profile that is connected later sets the file aside before its first
/// save as the one at launch does, when its own entry does not load as
/// written (with no manager here the set-aside fails, and saving stops,
/// which is how the test sees it was asked), or when a later entry of that
/// profile is left out. One that loses nothing sets nothing aside (D118).
#[gpui::test]
fn a_switch_sets_aside_what_its_save_would_lose(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    let config = Config::new(&[("work", "{}")]);
    // Whether saving went on in the profile of the launch, what the other
    // restored, and whether saving went on there.
    let switch = |cx: &mut TestAppContext, windows: Vec<WindowFile>| {
        let read = WindowsRead::Read(windows_bytes(windows).into());
        let (stage, cx) = staged(cx, &config, Some(read));
        let (default, restored) = connect(&stage, cx, "default", vec![quiet(a)]);
        assert!(restored.is_some_and(Restored::as_written));
        let first = default.read_with(cx, |ws, _| ws.session.saving);
        // The account is at home in the default profile.
        let (work, restored) = connect(&stage, cx, "work", vec![quiet(a)]);
        let saving = work.update(cx, |ws, _| {
            std::mem::replace(&mut ws.session.saving, Saving::Off)
        });
        default.update(cx, |ws, _| ws.session.saving = Saving::Off);
        (first, restored.expect("restored"), saving)
    };

    // Nothing lost.
    let (first, restored, saving) = switch(
        cx,
        vec![entry_of(None, "log"), entry_of(Some("work"), "features")],
    );
    assert!(restored.as_written());
    assert_eq!(
        (first, saving),
        (Saving::On, Saving::On),
        "nothing set aside"
    );

    // A later entry of the profile switched to.
    let (first, restored, saving) = switch(
        cx,
        vec![
            entry_of(None, "log"),
            entry_of(Some("work"), "features"),
            entry_of(Some("work"), "settings"),
        ],
    );
    assert!(restored.as_written(), "the first loaded");
    assert_eq!(first, Saving::On, "the default's save keeps both");
    assert_eq!(saving, Saving::Off, "a set-aside was asked");

    // A panel of an account at home in another profile is dropped.
    let work = WindowFile {
        profile: Some("work".to_owned()),
        ..window_of(vec![vec![
            panel("features"),
            with_room("timeline", &a.to_string(), "!r:hs.test"),
        ]])
    };
    let (first, restored, saving) = switch(cx, vec![entry_of(None, "log"), work]);
    assert!(!restored.as_written());
    assert_eq!(first, Saving::On);
    assert_eq!(saving, Saving::Off, "a set-aside was asked");
}

/// The fields this build does not read of one profile's panel are not
/// written into another profile's entry by a switch, though a view of one
/// context per kind has the same key in both (D118).
#[gpui::test]
fn a_switch_carries_no_unread_fields_across(cx: &mut TestAppContext) {
    let default = window_of(vec![vec![PanelFile {
        rest: extra("later"),
        ..panel("log")
    }]]);
    let bytes = windows_bytes(vec![default, entry_of(Some("work"), "log")]);
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, Some(WindowsRead::Read(bytes.into())));
    let (first, _) = connect(&stage, cx, "default", vec![quiet(AcctId::new_random())]);
    let (workspace, restored) = connect(&stage, cx, "work", Vec::new());
    assert!(restored.is_some_and(Restored::as_written));
    first.update(cx, |ws, _| ws.session.saving = Saving::Off);
    let entries = saved_entries(&workspace, cx);
    let log = |profile: Option<&str>| {
        entry_named(&entries, profile)
            .and_then(|w| file_panels(w).into_iter().find(|p| p.view == "log"))
            .map(|p| p.rest)
    };
    assert_eq!(log(None), Some(extra("later")), "kept in its own entry");
    assert_eq!(log(Some("work")), Some(Extra::default()), "not the other's");
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
}

/// A member list shown, another account browsed, a space folded and a
/// space tab browsed each schedule a save, as an edit does; that save
/// names the spaces, so a quit with no layout edit after them keeps them,
/// and the next start has the member list shown, the space folded and the
/// space tab browsed, end to end through the manager (D118).
#[gpui::test]
fn what_is_open_is_saved_without_a_layout_edit(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let has = vec![
        ("!r:hs.test", RoomKey(1)),
        ("!s:hs.test", RoomKey(4)),
        ("!t:hs.test", RoomKey(5)),
    ];
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let temp = Temp::new();
    let manager = temp.manager(&runtime);
    let global = Arc::clone(&manager);
    cx.update(|cx| cx.set_global(AccountsGlobal(global)));

    let read = {
        let answering = Arc::new(Answering {
            acct: a,
            has: has.clone(),
            asked: AtomicUsize::new(0),
        });
        let handle: Arc<dyn AccountHandle> = Arc::<Answering>::clone(&answering);
        let (workspace, cx) = workspace_of(cx, vec![handle, quiet(b)]);
        workspace.update_in(cx, |ws, window_, cx| {
            assert!(
                ws.layout_read(Some(WindowsRead::None), window_, cx)
                    .is_none()
            );
            assert_eq!(ws.session.saving, Saving::On);
            ws.open_room(0, RoomKey(1), OpenKind::Target, window_, cx);
            ws.session.timer = None;
            ws.toggle_sidebar(SidebarList::Members, window_, cx);
            assert!(ws.session.timer.take().is_some(), "the member list");
            ws.browse_account(1, cx);
            assert!(ws.session.timer.take().is_some(), "the account browsed");
            ws.browse_account(0, cx);
            ws.session.timer = None;
            ws.set_fold(RoomKey(5), true, cx);
            assert!(ws.session.timer.take().is_some(), "the fold");
            ws.browse_tab(Tab::Space(RoomKey(4)), cx);
            assert!(ws.session.timer.is_some(), "the space browsed");
        });
        // The save asks the names; the quit, with no edit since, writes
        // with them.
        cx.executor().advance_clock(DEBOUNCE);
        cx.run_until_parked();
        let quit = workspace.update(cx, Workspace::save_at_quit);
        runtime.block_on(quit);
        workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
        runtime
            .block_on(manager.load_window_layouts())
            .expect("read")
    };

    let answering = Arc::new(Answering {
        acct: a,
        has,
        asked: AtomicUsize::new(0),
    });
    let handle: Arc<dyn AccountHandle> = Arc::<Answering>::clone(&answering);
    let (workspace, cx) = workspace_of(cx, vec![handle, quiet(b)]);
    workspace.update_in(cx, |ws, window_, cx| {
        ws.accounts[0].spaces = [space_tab(4)].into_iter().collect();
        let restored = ws.layout_read(Some(read), window_, cx);
        assert!(restored.is_some_and(Restored::as_written));
    });
    cx.run_until_parked();
    let (folds, browsed, members) = workspace.update(cx, |ws, _| {
        let members = ws.layout.panels().into_iter().any(|p| {
            ws.panel_kind(p) == PanelKind::Timeline(0, RoomKey(1)) && ws.members_shown(p.raw())
        });
        (
            ws.navigator.folds(0).to_vec(),
            (ws.nav.account, ws.nav.tab),
            members,
        )
    });
    assert_eq!(folds, vec![5]);
    assert_eq!(browsed, (0, Tab::Space(RoomKey(4))));
    assert!(members, "the member list is shown again");
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
}

/// A restored browsing whose account was removed before its answer was
/// taken browses nothing: not the account, which is refused, and not the
/// space on the account the navigator is still on (D118).
#[gpui::test]
fn a_restored_browsing_of_an_account_gone_browses_nothing(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let mut window = window_of(vec![vec![panel("log")]]);
    window.navigator = vec![NavFile {
        account: b.to_string(),
        browsed: true,
        space: Some(Id("!s:hs.test".to_owned())),
        ..NavFile::default()
    }];
    let (workspace, cx) = workspace_of(cx, vec![quiet(a), quiet(b)]);
    let browsed = workspace.update_in(cx, |ws, window_, cx| {
        // The space is a tab of both accounts.
        for model in &mut ws.accounts {
            model.spaces = [space_tab(4)].into_iter().collect();
        }
        let _restored = ws.restore_window(&window, window_, cx);
        let (ask, found) = answer(ws, 1, &[("!s:hs.test", RoomKey(4))]);
        ws.accounts[1].removed = true;
        let _counts = ws.account_found(&ask, &found, window_, cx);
        (ws.nav.account, ws.nav.tab)
    });
    assert_eq!(browsed, (0, Tab::Outside));
}

/// A restored browsing of a space the account still has but that is no
/// longer one of its tabs, such as a space that became a subspace, browses
/// the account outside any space; one that is a tab is browsed (RL-14,
/// D118).
#[gpui::test]
fn a_restored_space_that_is_no_tab_is_not_browsed(cx: &mut TestAppContext) {
    let a = AcctId::new_random();
    let mut window = window_of(vec![vec![panel("log")]]);
    window.navigator = vec![NavFile {
        account: a.to_string(),
        browsed: true,
        space: Some(Id("!s:hs.test".to_owned())),
        ..NavFile::default()
    }];
    for (strip, wanted) in [
        (vec![8], Tab::Outside),
        (vec![8, 4], Tab::Space(RoomKey(4))),
    ] {
        let (workspace, cx) = workspace_of(cx, vec![quiet(a)]);
        let browsed = workspace.update_in(cx, |ws, window_, cx| {
            ws.accounts[0].spaces = strip.iter().copied().map(space_tab).collect();
            ws.nav.tab = Tab::Space(RoomKey(8));
            let _restored = ws.restore_window(&window, window_, cx);
            let (ask, found) = answer(ws, 0, &[("!s:hs.test", RoomKey(4))]);
            let _counts = ws.account_found(&ask, &found, window_, cx);
            (ws.nav.account, ws.nav.tab)
        });
        assert_eq!(browsed, (0, wanted));
    }
}

/// An account here but at home in another profile keeps its navigator out
/// of this profile's entry: its folds and browsed space are not read from
/// the file, not asked of its actor at a restore or for a save, and not
/// written (D118).
#[gpui::test]
fn another_profiles_account_keeps_its_navigator_out(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let mut window = navigator_window(cx, a, b);
    for nav in &mut window.navigator {
        if nav.account == b.to_string() {
            nav.browsed = true;
            nav.space = Some(Id("!u:hs.test".to_owned()));
        } else {
            nav.browsed = false;
            nav.space = None;
        }
    }
    let (workspace, cx) = workspace_of(cx, vec![quiet(a), quiet(b)]);
    workspace.update_in(cx, |ws, window_, cx| {
        ws.accounts[1].profile = "work".to_owned();
        let _restored = ws.restore_window(&window, window_, cx);
        let asks = ws.find_asks();
        assert!(asks.iter().all(|ask| ask.account != 1), "not asked");
        assert!(asks.iter().any(|ask| ask.account == 0));
        // The navigator folds a space of it and browses it.
        ws.navigator.fold_too(1, &[RoomKey(7)]);
        ws.nav.account = 1;
        ws.nav.tab = Tab::Space(RoomKey(7));
        assert!(
            ws.name_asks().iter().all(|(account, _)| *account != 1),
            "nothing of it is named for a save"
        );
        ws.session.named(
            1,
            &[RoomKey(7)],
            &[],
            &[],
            Names {
                rooms: vec![Some(SavedId::new("!v:hs.test".to_owned()))],
                threads: Vec::new(),
                people: Vec::new(),
            },
        );
    });
    let (file, ..) = cx
        .update(|_, cx| workspace.read(cx).session_file())
        .expect("a save");
    let navs = navs(&file.windows[0]);
    assert!(navs.iter().all(|n| n.account == a.to_string()));
    assert!(navs.iter().all(|n| !n.browsed));
}

/// A window geometry of `state` at `x`, `y`, `width` and `height`, on the
/// synthetic display.
fn geometry(state: WindowStateFile, x: i32, y: i32, width: u32, height: u32) -> GeometryFile {
    GeometryFile {
        state,
        x,
        y,
        width,
        height,
        display: Some(DISPLAY.to_owned()),
    }
}

/// GPUI's window bounds of `state` over the rectangle `x`, `y`, `width`,
/// `height`.
fn window_bounds(
    state: WindowStateFile,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> gpui::WindowBounds {
    let bounds = window_geometry::bounds_of(Rect {
        x,
        y,
        width,
        height,
    });
    match state {
        WindowStateFile::Windowed => gpui::WindowBounds::Windowed(bounds),
        WindowStateFile::Maximized => gpui::WindowBounds::Maximized(bounds),
        WindowStateFile::FullScreen => gpui::WindowBounds::Fullscreen(bounds),
    }
}

/// The geometry of the entry of `profile` a save writes now.
fn saved_geometry(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    profile: Option<&str>,
) -> Option<GeometryFile> {
    entry_named(&saved_entries(workspace, cx), profile).and_then(|w| w.window.clone())
}

/// A file written before D121 holds no window geometry: it parses and
/// loads as written, a start reads no geometry from it, and its first save
/// writes none until the window is seen; once seen, the window's state and
/// bounds are written.
#[gpui::test]
fn an_old_file_without_the_window_still_loads(cx: &mut TestAppContext) {
    let bytes = windows_bytes(vec![entry_of(None, "log")]);
    let text = String::from_utf8(bytes.clone()).expect("utf-8");
    assert!(!text.contains("\"window\""), "no geometry in the old form");
    let read = WindowsRead::Read(bytes.clone().into());
    assert_eq!(window_geometry::saved(&read, None), None);
    let (workspace, cx) = workspace_of(cx, vec![]);
    let restored = workspace.update_in(cx, |ws, window_, cx| {
        ws.window_opened(None, true);
        ws.layout_read(Some(read), window_, cx)
    });
    assert!(restored.is_some_and(Restored::as_written));
    assert_eq!(saved_geometry(&workspace, cx, None), None);
    workspace.update_in(cx, |ws, window_, cx| ws.see_window(window_, cx));
    let seen = saved_geometry(&workspace, cx, None).expect("the window seen");
    assert_eq!(seen.state, WindowStateFile::Windowed);
    assert!(seen.width > 0 && seen.height > 0);
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
}

/// The window's state and bounds go into its own profile's entry (D121):
/// a maximized window saves its state with the bounds it returns to; the
/// other profile's geometry is written back as read; a minimized window
/// saves the state it had before it was minimized; and after a switch the
/// window's geometry is the other profile's, the first profile keeping
/// what it last saved. A start reads its own profile's geometry alone.
#[gpui::test]
fn the_windows_state_and_bounds_are_saved_per_profile(cx: &mut TestAppContext) {
    let work = WindowFile {
        window: Some(geometry(WindowStateFile::Windowed, 2000, 40, 900, 700)),
        ..entry_of(Some("work"), "features")
    };
    let bytes = windows_bytes(vec![entry_of(None, "log"), work.clone()]);
    let config = Config::new(&[("work", "{}")]);
    let (stage, cx) = staged(cx, &config, Some(WindowsRead::Read(bytes.into())));
    let (workspace, _) = connect(&stage, cx, "default", Vec::new());
    let maximized = geometry(WindowStateFile::Maximized, 100, 50, 1000, 700);
    workspace.update(cx, |ws, _| {
        let seen = window_bounds(WindowStateFile::Maximized, 100, 50, 1000, 700);
        ws.window_seen(
            window_geometry::geometry_of(seen, Some(DISPLAY.to_owned())),
            true,
        );
    });
    assert_eq!(
        saved_geometry(&workspace, cx, None),
        Some(maximized.clone())
    );
    let entries = saved_entries(&workspace, cx);
    assert_eq!(entry_named(&entries, Some("work")), Some(&work), "as read");

    // Minimized: Windows reports the window windowed, far off screen.
    workspace.update(cx, |ws, _| {
        let seen = window_bounds(WindowStateFile::Windowed, -32000, -32000, 160, 28);
        ws.window_seen(window_geometry::geometry_of(seen, None), false);
    });
    assert_eq!(
        saved_geometry(&workspace, cx, None),
        Some(maximized.clone()),
        "the state before it was minimized"
    );

    // A full-screen window keeps the bounds it returns to.
    workspace.update(cx, |ws, _| {
        let seen = window_bounds(WindowStateFile::FullScreen, 120, 60, 1000, 700);
        ws.window_seen(
            window_geometry::geometry_of(seen, Some(DISPLAY.to_owned())),
            true,
        );
    });
    let full = geometry(WindowStateFile::FullScreen, 120, 60, 1000, 700);
    assert_eq!(saved_geometry(&workspace, cx, None), Some(full.clone()));

    // A switch: the window stays, and its geometry is the other
    // profile's from now on. The one left keeps the window as the switch
    // found it.
    let (second, restored) = connect(&stage, cx, "work", Vec::new());
    assert!(restored.is_some());
    second.update(cx, |ws, _| {
        let seen = window_bounds(WindowStateFile::FullScreen, 120, 60, 1000, 700);
        ws.window_seen(
            window_geometry::geometry_of(seen, Some(DISPLAY.to_owned())),
            true,
        );
    });
    assert_eq!(saved_geometry(&second, cx, Some("work")), Some(full));
    assert_ne!(
        saved_geometry(&second, cx, None),
        saved_geometry(&second, cx, Some("work"))
    );
    second.update(cx, |ws, _| ws.session.saving = Saving::Off);

    // A start reads its own profile's geometry alone.
    let both = windows_bytes(vec![
        WindowFile {
            window: Some(maximized.clone()),
            ..entry_of(None, "log")
        },
        work,
    ]);
    assert_eq!(
        window_geometry::saved(&WindowsRead::Read(both.into()), None),
        Some(maximized)
    );
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
}

/// Where the window opens (D121): at its saved bounds and state while a
/// display shows enough of its bar; centred on the main display and
/// shrunk to fit it when none does; at the default, centred, when nothing
/// was saved or the saved size is too small to grab. The test platform has
/// one display, 1920 by 1080 at the origin; two displays, and the main
/// display being another than the first, are `window_place`'s unit tests.
#[gpui::test]
fn the_window_opens_where_its_profile_saved_it(cx: &mut TestAppContext) {
    let default = cx
        .update(|cx| gpui::Bounds::centered(None, gpui::size(gpui::px(1200.), gpui::px(780.)), cx));
    let open = |cx: &mut TestAppContext, saved: Option<&GeometryFile>| {
        cx.update(|cx| window_geometry::opening(saved, cx))
    };
    let (bounds, display) = open(cx, None);
    assert_eq!(bounds, gpui::WindowBounds::Windowed(default));
    assert_eq!(display, None);

    let kept = geometry(WindowStateFile::Windowed, 100, 60, 1000, 700);
    let (bounds, display) = open(cx, Some(&kept));
    assert_eq!(
        bounds,
        window_bounds(WindowStateFile::Windowed, 100, 60, 1000, 700)
    );
    assert!(display.is_some(), "on the display that shows it");

    let maximized = geometry(WindowStateFile::Maximized, 100, 60, 1000, 700);
    assert_eq!(
        open(cx, Some(&maximized)).0,
        window_bounds(WindowStateFile::Maximized, 100, 60, 1000, 700)
    );

    // On a display that is gone, and wider than the one left: centred on
    // the main display at its width.
    let gone = geometry(WindowStateFile::Maximized, 5000, 100, 2500, 700);
    assert_eq!(
        open(cx, Some(&gone)).0,
        window_bounds(WindowStateFile::Maximized, 0, 190, 1920, 700)
    );
    // Its bar above the display's top edge.
    let above = geometry(WindowStateFile::Windowed, 300, -600, 800, 620);
    assert_eq!(
        open(cx, Some(&above)).0,
        window_bounds(WindowStateFile::Windowed, 560, 230, 800, 620)
    );

    let tiny = geometry(WindowStateFile::Windowed, 100, 60, 20, 20);
    assert_eq!(
        open(cx, Some(&tiny)).0,
        gpui::WindowBounds::Windowed(default)
    );
}

/// The main window as a start opens it, through the manager (D121): a
/// `Shown` window opens at its profile's saved bounds and saves a resize
/// after the debounce; an automation window (`Background`) keeps the
/// default size and centring, and writes the saved geometry back as it was
/// read, never its own.
#[gpui::test]
fn a_shown_window_opens_where_it_was_and_an_automation_window_does_not(cx: &mut TestAppContext) {
    // The writer's answers come from a tokio thread, as in
    // `a_read_file_is_restored_set_aside_and_saved`.
    cx.executor().allow_parking();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let temp = Temp::new();
    let manager = temp.manager(&runtime);
    let saved = geometry(WindowStateFile::Windowed, 100, 60, 1000, 700);
    let bytes = windows_bytes(vec![WindowFile {
        window: Some(saved.clone()),
        ..entry_of(None, "log")
    }]);
    assert_eq!(
        runtime.block_on(manager.save_window_layouts(bytes)),
        Ok(true)
    );
    let global = Arc::clone(&manager);
    cx.update(|cx| {
        cx.set_global(AccountsGlobal(global));
        crate::init(
            cx,
            crate::notify::Delivery::Withheld,
            kyubi_settings::groups::Keymap::default(),
        );
    });
    let default = cx
        .update(|cx| gpui::Bounds::centered(None, gpui::size(gpui::px(1200.), gpui::px(780.)), cx));
    let bounds_now = |cx: &mut TestAppContext, window: gpui::WindowHandle<gpui_component::Root>| {
        window
            .update(cx, |_, window, _| window.window_bounds())
            .expect("the window")
    };

    // An automation window.
    let opening =
        cx.update(|cx| crate::open_main_window(cx, crate::WindowPresence::Background, None));
    let (window, stage) = cx
        .foreground_executor()
        .block_test(opening)
        .expect("a window");
    let workspace = stage.read_with(cx, |stage, _| stage.workspace().clone());
    cx.run_until_parked();
    assert_eq!(
        bounds_now(cx, window),
        gpui::WindowBounds::Windowed(default)
    );
    let geometry_now = window
        .update(cx, |_, window_, cx| {
            workspace.update(cx, |ws, cx| {
                ws.see_window(window_, cx);
                ws.session.geometry.clone()
            })
        })
        .expect("the window");
    assert_eq!(geometry_now, Some(saved.clone()), "the saved one, as read");
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
    window
        .update(cx, |_, window_, _| window_.remove_window())
        .expect("closed");
    cx.run_until_parked();

    // A shown window.
    let opening = cx.update(|cx| crate::open_main_window(cx, crate::WindowPresence::Shown, None));
    let (window, stage) = cx
        .foreground_executor()
        .block_test(opening)
        .expect("a window");
    let workspace = stage.read_with(cx, |stage, _| stage.workspace().clone());
    cx.run_until_parked();
    assert_eq!(
        bounds_now(cx, window),
        window_bounds(WindowStateFile::Windowed, 100, 60, 1000, 700)
    );
    // The registry of this test is not listed, so saving is turned on by
    // hand, as a listed start turns it on.
    workspace.update(cx, |ws, cx| {
        ws.session.saving = Saving::On;
        ws.session.timer = None;
        cx.notify();
    });
    cx.simulate_window_resize(window.into(), gpui::size(gpui::px(900.), gpui::px(640.)));
    assert!(
        workspace.update(cx, |ws, _| ws.session.timer.is_some()),
        "a resize schedules a save"
    );
    cx.executor().advance_clock(DEBOUNCE);
    cx.run_until_parked();
    let resized = geometry(WindowStateFile::Windowed, 100, 60, 900, 640);
    let mut written = None;
    for _ in 0..500 {
        written = read_back(&runtime, &manager).and_then(|w| w.window);
        if written.as_ref().is_some_and(|g| g.width == 900) {
            break;
        }
        cx.run_until_parked();
        std::thread::park_timeout(std::time::Duration::from_millis(10));
    }
    let written = written.expect("a save with the window");
    assert_eq!(
        (
            written.state,
            written.x,
            written.y,
            written.width,
            written.height
        ),
        (
            resized.state,
            resized.x,
            resized.y,
            resized.width,
            resized.height
        )
    );
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
}
