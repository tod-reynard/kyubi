// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The network map drawn to picture files, to look at how it looks. Not a
//! check: it writes files, and a person judges them.
//!
//! `KYUBI_PICTURES=<folder> cargo test -p kyubi-ui --lib -- --ignored
//! network_map::pictures`, with a Vulkan driver (on Debian and Ubuntu
//! `mesa-vulkan-drivers` draws on the processor).

use std::collections::BTreeMap;

use gpui::{AppContext as _, HeadlessAppContext, size};
use kyubi_matrix::account::avatars::{AvatarImage, AvatarKey};

use super::super::super::network_map::actions::Fit;
use super::super::model;
use super::*;

/// The profile's spaces: a name, the spaces it lies in, and whether they are
/// canonical.
const SPACES: [(&str, &[(usize, bool)]); 5] = [
    ("Harbour Town", &[]),
    ("Workshop", &[(0, true)]),
    ("Garden Club", &[]),
    ("Night Radio", &[(0, false)]),
    ("Model Trains", &[]),
];

/// A room: its name, how many of the people are in it, messages in the week,
/// and its spaces with whether they are canonical.
type MadeUpRoom = (&'static str, u64, u64, &'static [(usize, bool)]);

const ROOMS: [MadeUpRoom; 20] = [
    ("Town Square", 44, 900, &[(0, true)]),
    ("Announcements", 52, 12, &[(0, true), (1, false)]),
    ("Ferry Times", 18, 60, &[(0, true)]),
    ("Lost and Found", 9, 20, &[(0, true)]),
    ("Woodworking", 21, 340, &[(1, true)]),
    ("Soldering", 14, 210, &[(1, true), (3, false)]),
    ("Tool Lending", 11, 35, &[(1, true)]),
    ("Seed Swap", 16, 150, &[(2, true)]),
    ("Compost", 7, 45, &[(2, true)]),
    ("Bees", 12, 260, &[(2, true), (1, false)]),
    ("Greenhouse", 6, 10, &[(2, true)]),
    ("On Air", 17, 520, &[(3, true)]),
    ("Playlist", 13, 130, &[(3, true)]),
    ("Antennas", 9, 80, &[(3, true), (1, false)]),
    ("Track Plans", 10, 95, &[(4, true)]),
    ("Timetables", 8, 40, &[(4, true), (0, false)]),
    ("Scenery", 7, 55, &[(4, true)]),
    ("Chess", 5, 70, &[]),
    ("Book Circle", 9, 110, &[]),
    ("Recipes", 12, 180, &[]),
];

const PEOPLE: [&str; 56] = [
    "Alder", "Basil", "Briar", "Cedar", "Clover", "Cosmo", "Dahlia", "Dune", "Ember", "Fable",
    "Fern", "Finch", "Flint", "Gale", "Ginger", "Hazel", "Heron", "Indigo", "Iris", "Ivy",
    "Jasper", "Juniper", "Kestrel", "Lark", "Laurel", "Linden", "Lotus", "Maple", "Marlow",
    "Meadow", "Mica", "Moss", "Nettle", "Nova", "Oak", "Olive", "Onyx", "Opal", "Otter", "Pepper",
    "Pike", "Plum", "Quill", "Rain", "Reed", "River", "Robin", "Rowan", "Sage", "Sorrel",
    "Sparrow", "Tansy", "Thistle", "Umber", "Wren", "Yarrow",
];

/// A made-up picture: two colours of `seed` and a figure.
pub(super) fn painted(seed: u64) -> AvatarImage {
    const SIDE: u32 = 96;
    let hue = |turn: u64| {
        let colour: gpui::Rgba = gpui::hsla(
            f32::from(u16::try_from((seed * 47 + turn * 130) % 360).unwrap_or(0)) / 360.,
            0.55,
            if turn == 0 { 0.32 } else { 0.72 },
            1.,
        )
        .into();
        image::Rgba([colour.r, colour.g, colour.b, 1.].map(|part| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a part of a colour"
            )]
            let byte = (part * 255.) as u8;
            byte
        }))
    };
    let (back, fore) = (hue(0), hue(1));
    let drawn = image::RgbaImage::from_fn(SIDE, SIDE, |x, y| {
        let (dx, dy) = (x.abs_diff(SIDE / 2), y.abs_diff(SIDE / 2));
        let inside = match seed % 4 {
            0 => dx * dx + dy * dy < 30 * 30,
            1 => dx + dy < 34,
            2 => (x + y) / 16 % 2 == 0,
            _ => y > SIDE / 2 && dx < (y - SIDE / 2) + 6,
        };
        if inside { fore } else { back }
    });
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(drawn)
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("a small PNG encodes");
    AvatarImage(Arc::from(png.into_inner()))
}

/// What account `account` of two knows of.
fn town(account: u64) -> NetworkMapSnapshot {
    let parents = |of: &[(usize, bool)]| {
        of.iter()
            .map(|(space, canonical)| (1_000 + *space as u64, *canonical, 100))
            .collect::<Vec<_>>()
    };
    let picture = |id: u64, every: u64| (!id.is_multiple_of(every)).then_some(AvatarKey(id));
    let mut rooms = Vec::new();
    for (at, (name, of)) in (0_u64..).zip(SPACES) {
        let id = 1_000 + at;
        let children = (0_u64..)
            .zip(ROOMS)
            .filter(|(_, room)| room.3.iter().any(|(space, _)| *space as u64 == at))
            .map(|(room, _)| 2_000 + room)
            .chain(
                (0_u64..)
                    .zip(SPACES)
                    .filter(|(_, space)| space.1.iter().any(|(in_it, _)| *in_it as u64 == at))
                    .map(|(space, _)| 1_000 + space),
            )
            .collect();
        rooms.push(NetworkRoomInfo {
            room_key: RoomKey(id),
            shared_id: id,
            name: name.to_owned(),
            colour_seed: id * 131,
            avatar: picture(id, 4),
            is_space: true,
            is_direct: false,
            encrypted: false,
            coverage: Coverage::Full,
            members: [380, 90, 60, 45, 25][usize::try_from(at).unwrap_or(0)],
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children,
            parents: parents(of),
        });
    }
    let mut numbers = 0x9E37_79B9_u64;
    let mut below = |limit: u64| {
        numbers ^= numbers << 13;
        numbers ^= numbers >> 7;
        numbers ^= numbers << 17;
        numbers % limit
    };
    let people = PEOPLE.len() as u64;
    let mut said: BTreeMap<(u64, u64), u64> = BTreeMap::new();
    for (at, (name, size, messages, of)) in (0_u64..).zip(ROOMS) {
        let id = 2_000 + at;
        let mut inside = std::collections::BTreeSet::new();
        while (inside.len() as u64) < size {
            let spread = below(people) + 1;
            let near = (at * 7 + below(spread)) % people;
            inside.insert(near);
        }
        for (rank, person) in (1_u64..).zip(inside) {
            let share = if below(3) == 0 {
                messages / (rank + 2)
            } else {
                0
            };
            said.insert((3_000 + person, id), share);
        }
        rooms.push(NetworkRoomInfo {
            room_key: RoomKey(id),
            shared_id: id,
            name: name.to_owned(),
            colour_seed: id * 313,
            avatar: picture(id, 3),
            is_space: false,
            is_direct: false,
            encrypted: at % 3 == 0,
            coverage: Coverage::Full,
            members: size,
            msgs_in_window: messages,
            observed_span_days: 7,
            child_level: 50,
            children: vec![],
            parents: parents(of),
        });
    }
    for direct in 0..6_u64 {
        let id = 2_500 + direct;
        said.insert((3_000 + direct * 9, id), 30 + direct * 20);
        said.insert((900 + account, id), 20);
        rooms.push(NetworkRoomInfo {
            room_key: RoomKey(id),
            shared_id: id,
            name: PEOPLE[usize::try_from(direct * 9).unwrap_or(0)].to_owned(),
            colour_seed: id,
            avatar: None,
            is_space: false,
            is_direct: true,
            encrypted: true,
            coverage: Coverage::Full,
            members: 2,
            msgs_in_window: 50 + direct * 20,
            observed_span_days: 7,
            child_level: 50,
            children: vec![],
            parents: vec![],
        });
    }
    let mut known: Vec<NetworkPersonInfo> = (3_000_u64..)
        .zip(PEOPLE)
        .map(|(shared_id, name)| NetworkPersonInfo {
            shared_id,
            name: name.into(),
            colour_seed: shared_id * 977,
            avatar: picture(shared_id, 3),
        })
        .collect();
    known.push(NetworkPersonInfo {
        shared_id: 900 + account,
        name: "Account 1".into(),
        colour_seed: 5,
        avatar: None,
    });
    // People answer each other most where they write most.
    let mut talk = Vec::new();
    for room in 2_000..2_020_u64 {
        let mut here: Vec<(u64, u64)> = said
            .iter()
            .filter(|((_, of), sent)| *of == room && **sent > 0)
            .map(|((person, _), sent)| (*person, *sent))
            .collect();
        here.sort_by_key(|(_, sent)| std::cmp::Reverse(*sent));
        for pair in here.windows(2).take(4) {
            let [one, two] = [pair[0].0, pair[1].0];
            talk.push(NetworkTalk {
                room,
                people: [one.min(two), one.max(two)],
                messages: pair[1].1 / 4 + 1,
            });
        }
    }
    NetworkMapSnapshot {
        own_user_id: 900 + account,
        rooms,
        people: known,
        memberships: said
            .into_iter()
            .map(|((person, room), msgs_in_window)| NetworkMembership {
                person,
                room,
                msgs_in_window,
            })
            .collect(),
        talk,
        activity_partial: false,
    }
}

/// The looks there are to choose from: each type's shape or circles, own
/// colours or one for each type, and both with pictures and without.
#[test]
#[ignore = "draws pictures to look at, and checks nothing"]
fn the_looks() {
    let Ok(folder) = std::env::var("KYUBI_PICTURES") else {
        return;
    };
    for (name, settings) in [
        (
            "shapes-own-colours",
            r#""interface.network_map.pictures": false"#,
        ),
        ("shapes-own-colours-pictures", ""),
        (
            "circles-own-colours",
            r#""interface.network_map.node_shape": "circle", "interface.network_map.pictures": false"#,
        ),
        (
            "circles-own-colours-pictures",
            r#""interface.network_map.node_shape": "circle""#,
        ),
        (
            "circles-type-colours",
            r#""interface.network_map.node_shape": "circle", "interface.network_map.node_colour": "type", "interface.network_map.pictures": false"#,
        ),
        (
            "circles-type-colours-pictures",
            r#""interface.network_map.node_shape": "circle", "interface.network_map.node_colour": "type""#,
        ),
        (
            "shapes-type-colours",
            r#""interface.network_map.node_colour": "type", "interface.network_map.pictures": false"#,
        ),
    ] {
        // `KYUBI_PICTURE` names the one to draw, or all are.
        if std::env::var("KYUBI_PICTURE").is_ok_and(|only| only != name) {
            continue;
        }
        draw(&format!("{folder}/{name}.png"), settings);
    }
}

fn draw(file: &str, settings: &str) {
    let config = Config::new(&[]);
    // The map is drawn at rest, which needs the setting: it wins over what
    // GPUI is told.
    let still = r#""appearance.accessibility.reduce_motion": "on""#;
    let comma = if settings.is_empty() { "" } else { ", " };
    config.write("settings.jsonc", &format!("{{{still}{comma}{settings}}}"));
    let platform = gpui_platform::current_platform(true);
    let platform = crate::platform::with_emoji_faces(platform);
    let mut cx = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(config.load()));
        gpui_component::init(cx);
        crate::assets::add_fonts(cx);
        crate::keymap::keep_libraries(cx);
        crate::keymap::bind_preset(cx, kyubi_settings::groups::KeymapPreset::Kyubi);
    });
    let window = cx
        .open_window(size(px(1500.), px(1000.)), |window, cx| {
            cx.new(|cx| Workspace::new(window, cx))
        })
        .expect("a window opens");
    let accounts = 1_u64;
    cx.update(|cx| {
        window.update(cx, |ws, window, cx| {
            for account in 0..accounts {
                let log = Log::default();
                log.lock().unwrap_or_else(PoisonError::into_inner).snapshot = Some(town(account));
                let order = u32::try_from(account).unwrap_or(0);
                let acct = AcctId::new_random();
                ws.accounts
                    .push(model(Arc::new(FakeAccount { acct, log }), order));
            }
            for account in 0..usize::try_from(accounts).unwrap_or(1) {
                for id in (1_000..1_005).chain(2_000..2_020).chain(3_000..3_056) {
                    ws.avatar_loaded(account, AvatarKey(id), &painted(id));
                }
            }
            window.dispatch_action(Box::new(Open), cx);
        })
    })
    .expect("the window is open");
    for _ in 0..4 {
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            window.refresh();
            window.simulate_next_frame(cx);
        })
        .expect("the window is open");
    }
    cx.update_window(window.into(), |_, window, cx| {
        window.dispatch_action(Box::new(Fit), cx);
    })
    .expect("the window is open");
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            window.refresh();
            window.simulate_next_frame(cx);
        })
        .expect("the window is open");
    }
    let mut png = std::io::Cursor::new(Vec::new());
    cx.capture_screenshot(window.into())
        .expect("the window is drawn")
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("the picture is encoded");
    std::fs::write(file, png.into_inner()).expect("the picture is written");
}
