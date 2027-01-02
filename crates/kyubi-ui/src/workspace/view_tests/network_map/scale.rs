// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How long the network map takes and how much memory it holds on a large
//! made-up profile. A measurement, not a check: it prints, and nothing in it
//! depends on the speed of the machine.
//!
//! Run it built for release, or the numbers say nothing:
//! `cargo test --release -p kyubi-ui --lib -- --ignored --nocapture
//! network_map::scale` (docs/plans/network-map.md, "Speed and memory").

use std::collections::BTreeSet;
use std::time::Instant;

use kyubi_matrix::account::avatars::{AvatarImage, AvatarKey};

use super::*;

/// A made-up profile: how many of each, and how many memberships each account
/// knows of.
struct Scale {
    /// Whether everybody and every room has a picture, each its own.
    pictures: bool,
    accounts: usize,
    rooms: u64,
    spaces: u64,
    people: u64,
    memberships: u64,
    per_room: usize,
    total: usize,
}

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

/// A small generator of repeatable numbers (xorshift), as the map's shape must
/// be the same before and after a change.
struct Numbers(u64);

impl Scale {
    fn picture(&self, id: u64) -> Option<AvatarKey> {
        self.pictures.then_some(AvatarKey(id))
    }
}

/// Sets the map's limits to those of `scale`.
fn limit_people(scale: &Scale, cx: &mut VisualTestContext) {
    for (number, to) in [
        (NumberArg::PeoplePerRoom, scale.per_room),
        (NumberArg::PeopleTotal, scale.total),
    ] {
        let to = u32::try_from(to).unwrap_or(u32::MAX);
        cx.dispatch_action(SetNumber { number, to });
    }
}

impl Numbers {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit.max(1)
    }
}

/// What one account knows of: room sizes fall as 1/rank, and low person
/// numbers are in many rooms, as in a real network.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "room sizes of a made-up profile"
)]
fn made_up(scale: &Scale, account: u64) -> NetworkMapSnapshot {
    let mut numbers = Numbers(0x9E37_79B9 + account * 7919);
    let mut rooms = Vec::new();
    let mut memberships = Vec::new();
    for space in 0..scale.spaces {
        let first = space * scale.rooms / scale.spaces;
        let end = (space + 1) * scale.rooms / scale.spaces;
        rooms.push(NetworkRoomInfo {
            room_key: RoomKey(10_000 + space),
            shared_id: 10_000 + space,
            name: format!("Space {space}"),
            colour_seed: space * 131,
            avatar: scale.picture(10_000 + space),
            is_space: true,
            is_direct: false,
            encrypted: false,
            coverage: Coverage::Full,
            members: 500,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: (first..end).map(|room| 20_000 + room).collect(),
            parents: vec![],
        });
    }
    let harmonic: f64 = (1..=scale.rooms).map(|rank| 1.0 / rank as f64).sum();
    for room in 0..scale.rooms {
        let size = ((scale.memberships as f64 / harmonic / (room + 1) as f64) as u64).max(2);
        let shared_id = 20_000 + room;
        let mut seen = HashSet::new();
        for _ in 0..size.min(scale.people) {
            let spread = numbers.below(scale.people) + 1;
            let person = numbers.below(spread);
            if !seen.insert(person) {
                continue;
            }
            memberships.push(NetworkMembership {
                person: 1_000_000 + person,
                room: shared_id,
                msgs_in_window: if numbers.below(10) == 0 {
                    numbers.below(200)
                } else {
                    0
                },
            });
        }
        rooms.push(NetworkRoomInfo {
            room_key: RoomKey(shared_id),
            shared_id,
            name: format!("Room {room}"),
            colour_seed: room * 313,
            avatar: scale.picture(shared_id),
            is_space: false,
            is_direct: false,
            encrypted: room % 2 == 0,
            coverage: Coverage::Full,
            members: size,
            msgs_in_window: numbers.below(5_000),
            observed_span_days: 7,
            child_level: 50,
            children: vec![],
            parents: vec![(
                10_000 + room * scale.spaces / scale.rooms,
                room % 3 != 0,
                50,
            )],
        });
    }
    let known: BTreeSet<u64> = memberships.iter().map(|m| m.person).collect();
    let people = known
        .into_iter()
        .map(|shared_id| NetworkPersonInfo {
            shared_id,
            name: format!("Person number {shared_id}").into(),
            colour_seed: shared_id * 977,
            avatar: scale.picture(shared_id),
        })
        .collect();
    NetworkMapSnapshot {
        own_user_id: 900 + account,
        rooms,
        people,
        memberships,
        talk: vec![],
        activity_partial: false,
    }
}

/// An account that hands its one snapshot over without keeping it, so that
/// the memory measured is the map's.
struct Giver {
    acct: AcctId,
    snapshot: Mutex<Option<NetworkMapSnapshot>>,
}

impl AccountHandle for Giver {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::CollectNetworkMap { done, .. } = command
            && let Some(snapshot) = self
                .snapshot
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
        {
            let _sent = done.send(snapshot);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The process's memory in MB (`VmRSS`, `VmHWM`), on Linux; 0 elsewhere.
fn memory(field: &str) -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|line| line.strip_prefix(field))
        .and_then(|rest| {
            rest.trim_matches(|c: char| !c.is_ascii_digit())
                .parse()
                .ok()
        })
        .map_or(0, |kb: u64| kb / 1024)
}

fn measure(cx: &mut TestAppContext, name: &str, scale: &Scale) {
    let snapshots: Vec<_> = (0..scale.accounts)
        .map(|account| made_up(scale, account as u64))
        .collect();
    let given: usize = snapshots.iter().map(|s| s.memberships.len()).sum();
    let handles: Vec<Arc<dyn AccountHandle>> = snapshots
        .into_iter()
        .map(|snapshot| {
            Arc::new(Giver {
                acct: AcctId::new_random(),
                snapshot: Mutex::new(Some(snapshot)),
            }) as Arc<dyn AccountHandle>
        })
        .collect();
    let (ws, cx) = workspace_of(cx, handles);
    cx.update(|_, cx| cx.set_reduce_motion(false));
    limit_people(scale, cx);
    if scale.pictures {
        ws.update(cx, |ws, _| {
            for id in (10_000..10_000 + scale.spaces)
                .chain(20_000..20_000 + scale.rooms)
                .chain(1_000_000..1_000_000 + 600)
            {
                ws.avatar_loaded(0, AvatarKey(id), &painted(id));
            }
        });
    }
    cx.run_until_parked();
    println!("== {name}: {given} memberships given");
    println!("   memory before opening       {} MB", memory("VmRSS:"));

    let at = Instant::now();
    cx.dispatch_action(Open);
    limit_people(scale, cx);
    cx.run_until_parked();
    println!("   open to first frame         {:?}", at.elapsed());
    let snap = map_snap(&ws, cx);
    println!(
        "   shown: {} spaces, {} rooms, {} people",
        snap.spaces, snap.rooms, snap.people
    );

    // Here the background's work runs on the same thread, so the two parts of
    // a moving frame are taken by hand.
    let (mut held, mut behind) = (Vec::new(), Vec::new());
    for _ in 0..30 {
        let at = Instant::now();
        let taken = ws.update(cx, Workspace::step_network_map_by_hand);
        cx.run_until_parked();
        let Some(steps) = taken else { break };
        held.push(at.elapsed().saturating_sub(steps));
        behind.push(steps);
    }
    for (what, times) in [
        ("held by a moving frame ", &mut held),
        ("its steps, elsewhere   ", &mut behind),
    ] {
        times.sort();
        println!(
            "   {what}     median {:?}, worst {:?}",
            times.get(times.len() / 2),
            times.last()
        );
    }
    println!(
        "   memory while open           {} MB, at most {} MB",
        memory("VmRSS:"),
        memory("VmHWM:")
    );

    cx.dispatch_action(Toggle);
    cx.run_until_parked();
    for _ in 0..4 {
        ws.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
    println!("   memory after closing        {} MB", memory("VmRSS:"));
}

#[gpui::test]
#[ignore = "a measurement, not a check"]
fn a_profile_with_the_limits_as_they_come(cx: &mut TestAppContext) {
    measure(
        cx,
        "default limits",
        &Scale {
            pictures: false,
            accounts: 2,
            rooms: 350,
            spaces: 25,
            people: 60_000,
            memberships: 150_000,
            per_room: 50,
            total: 1_500,
        },
    );
}

#[gpui::test]
#[ignore = "a measurement, not a check"]
fn a_profile_with_the_highest_limits(cx: &mut TestAppContext) {
    measure(
        cx,
        "highest limits",
        &Scale {
            pictures: false,
            accounts: 2,
            rooms: 350,
            spaces: 25,
            people: 60_000,
            memberships: 150_000,
            per_room: 5_000,
            total: 20_000,
        },
    );
}

#[gpui::test]
#[ignore = "a measurement, not a check"]
fn a_profile_with_pictures(cx: &mut TestAppContext) {
    measure(
        cx,
        "default limits, with pictures",
        &Scale {
            pictures: true,
            accounts: 2,
            rooms: 350,
            spaces: 25,
            people: 60_000,
            memberships: 150_000,
            per_room: 50,
            total: 1_500,
        },
    );
}
