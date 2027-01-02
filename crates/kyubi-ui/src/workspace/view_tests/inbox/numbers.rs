// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The numbers against the inbox, over worlds made at random (D1240): what a
//! room shows, what its space, its account, the profile and the taskbar add up
//! to, and what the inbox lists. What each ought to be is counted here from the
//! messages themselves and not with the core's functions. It would have found
//! B1431, a room with an entry and no number.

use std::collections::HashMap;

use gpui::TestAppContext;
use kyubi_core::room_tree::SpaceChildren;
use kyubi_matrix::account::actor::Tab;

use super::super::super::inbox::Line;
use super::*;

/// How many worlds are tried, and how much happens in each.
const WORLDS: u64 = 10;
const EVENTS: u64 = 30;
/// The rooms of an account, the first four of them in its space.
const ROOMS: u64 = 6;
const IN_SPACE: u64 = 4;
const SPACE: u64 = 90;

/// Numbers that look random and are the same in each run (`SplitMix64`).
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % n
    }
}

/// What the push rules make of a message.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// They leave it out: a notice.
    Silent,
    Ordinary,
    /// A rule of the user's own names it, without highlighting it.
    Word,
    Mention,
}

struct Said {
    account: usize,
    room: u64,
    kind: Kind,
    /// The root of the thread it is in, where the client keeps threads apart.
    thread: Option<u64>,
    at: u64,
    read: bool,
    /// Whether it came before the app was started, so that only the account's
    /// counts know it.
    missed: bool,
}

#[derive(Default)]
struct World {
    said: Vec<Said>,
    /// No level is known of a room that is not here.
    levels: HashMap<(usize, u64), Level>,
    hushed: Vec<(usize, u64)>,
    account_hushed: [bool; 2],
}

impl World {
    /// Whether a message notifies in its room.
    fn notifies(&self, said: &Said) -> bool {
        match self.levels.get(&(said.account, said.room)) {
            Some(Level::Mute) => false,
            Some(Level::Mentions | Level::Quiet) => matches!(said.kind, Kind::Word | Kind::Mention),
            // The account reports what its level lets through: everything here.
            Some(Level::All) | None => said.kind != Kind::Silent,
        }
    }

    /// The unread messages of a room that `which` picks.
    fn count(&self, account: usize, room: u64, which: impl Fn(&Said) -> bool) -> u64 {
        let here = |said: &&Said| said.account == account && said.room == room && !said.read;
        let found = self.said.iter().filter(here).filter(|said| which(said));
        found.count() as u64
    }

    /// The number a room ought to show. What was missed is counted by the
    /// account alone, which knows nothing of threads there, nor of a word of
    /// the user's own, nor of anything but mentions before the level is known.
    fn number(&self, account: usize, room: u64) -> u64 {
        let known = self.levels.contains_key(&(account, room));
        self.count(account, room, |said| {
            self.notifies(said)
                && (!said.missed || said.thread.is_none() && (known || said.kind == Kind::Mention))
        })
    }

    fn hushed(&self, account: usize, room: u64) -> bool {
        self.account_hushed[account] || self.hushed.contains(&(account, room))
    }

    /// The entry of a room, as the account's client counts it.
    fn entry(&self, account: usize, key: u64) -> RoomEntry {
        let main = |said: &Said| said.thread.is_none();
        let of = |kind| self.count(account, key, |said| main(said) && said.kind == kind);
        let mentions = of(Kind::Mention);
        let mut entry = room(key, "a room", self.count(account, key, main), mentions);
        entry.silent = of(Kind::Silent);
        entry.notifications = entry.messages - entry.silent;
        entry
    }
}

/// The key of room `n` of an account.
const fn key(account: usize, n: u64) -> u64 {
    100 * (account as u64 + 1) + n
}

const LEVELS: [Level; 4] = [Level::All, Level::Mentions, Level::Quiet, Level::Mute];

/// The number that a room shows, the space's, the account's, the profile's and
/// the taskbar's agree with the messages, and the inbox with the rooms.
#[gpui::test]
fn every_number_agrees_with_the_inbox(cx: &mut TestAppContext) {
    let (handles, _) = accounts(2);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let mut seen = [0_u32; 3];
    let mut next = 1;
    // Another run of this test (`ITERATIONS`) sees other worlds.
    let first: u32 = cx.executor().rng().random();
    for seed in (u64::from(first)..).take(usize::try_from(WORLDS).expect("small")) {
        let mut dice = Dice(seed);
        let mut world = World::default();
        for account in 0..2 {
            // What was left of the last world is read.
            for n in 0..ROOMS {
                let at = NOON + next;
                let (room, part) = (RoomKey(key(account, n)), ReadPart::Whole);
                tell(
                    &workspace,
                    cx,
                    account,
                    AccountEvent::ReadUpTo { room, part, at },
                );
            }
            let mut told = Vec::new();
            for n in 0..ROOMS {
                let room = key(account, n);
                if dice.below(5) > 0 {
                    let level = LEVELS[usize::try_from(dice.below(4)).expect("small")];
                    world.levels.insert((account, room), level);
                    let from = LevelFrom::Room;
                    told.push((RoomKey(room), RoomLevel { level, from }));
                }
                if dice.below(5) == 0 {
                    world.hushed.push((account, room));
                }
            }
            world.account_hushed[account] = dice.below(6) == 0;
            tell(&workspace, cx, account, AccountEvent::Levels(told));
            let hushed = world.hushed.iter().filter(|(of, _)| *of == account);
            let mutes = Mutes {
                account: world.account_hushed[account].then_some(Mute::Always),
                rooms: hushed
                    .map(|(_, room)| (RoomKey(*room), Mute::Always))
                    .collect(),
            };
            tell(&workspace, cx, account, AccountEvent::Mutes(mutes));
        }
        for _ in 0..EVENTS {
            next += 1;
            let account = usize::try_from(dice.below(2)).expect("small");
            let room = key(account, dice.below(ROOMS));
            let thread = (dice.below(4) == 0).then(|| 1_000_000 + room);
            if dice.below(6) == 0 {
                // A receipt for all that was said in the room or its thread.
                let root = |id| SharedEvent { room, id };
                let part = thread.map_or(ReadPart::Main, |id| ReadPart::Thread(root(id)));
                for said in &mut world.said {
                    if said.account == account && said.room == room && said.thread == thread {
                        said.read = true;
                    }
                }
                let (room, at) = (RoomKey(room), NOON + next);
                tell(
                    &workspace,
                    cx,
                    account,
                    AccountEvent::ReadUpTo { room, part, at },
                );
                continue;
            }
            let kinds = [
                Kind::Silent,
                Kind::Ordinary,
                Kind::Ordinary,
                Kind::Word,
                Kind::Mention,
            ];
            let kind = kinds[usize::try_from(dice.below(5)).expect("small")];
            let said = Said {
                account,
                room,
                kind,
                thread,
                at: next,
                read: false,
                // The SDK counts no word of the user's own as a mention.
                missed: kind != Kind::Word && dice.below(3) == 0,
            };
            if world.notifies(&said) && !said.missed {
                let mut facts = message(room, next, "said");
                facts.root = thread.map(|id| SharedEvent { room, id });
                facts.loud = matches!(kind, Kind::Word | Kind::Mention);
                facts.push_highlight = kind == Kind::Mention;
                arrive(&workspace, cx, account, facts);
            }
            world.said.push(said);
        }
        for account in 0..2 {
            let mut entries: Vec<RoomEntry> = (0..ROOMS)
                .map(|n| world.entry(account, key(account, n)))
                .collect();
            let mut space = room(SPACE, "a space", 0, 0);
            space.space = true;
            entries.push(space);
            list(&workspace, cx, account, entries);
        }
        let mut totals = Vec::new();
        for account in 0..2 {
            let numbers: Vec<(u64, u64)> = (0..ROOMS)
                .map(|n| key(account, n))
                .map(|room| (room, world.number(account, room)))
                .collect();
            let sum = |of: &[(u64, u64)]| -> u64 {
                let counts = of.iter().filter(|(room, _)| !world.hushed(account, *room));
                counts.map(|(_, number)| number).sum()
            };
            workspace.update(cx, |ws, _| {
                let children = (0..IN_SPACE).map(|n| key(account, n)).collect();
                let held = SpaceChildren {
                    space: SPACE,
                    children,
                };
                ws.accounts[account].space_children = vec![held];
                ws.nav.account = account;
                ws.refresh_inbox();
                let waits: HashMap<u64, usize> = ws
                    .inbox
                    .lines
                    .iter()
                    .filter_map(|line| match line {
                        Line::Room { at, waits, .. } if at.0 == account => Some((at.1.0, *waits)),
                        _ => None,
                    })
                    .collect();
                for (room, number) in &numbers {
                    let place = format!("world {seed}, room {room}");
                    let marks = ws.nav_badge(RoomKey(*room));
                    assert_eq!(marks.count, *number, "{place}");
                    let listed = waits.get(room).copied().unwrap_or(0) as u64;
                    let hushed = world.hushed(account, *room);
                    let heard =
                        world.count(account, *room, |said| world.notifies(said) && !said.missed);
                    assert_eq!(listed, if hushed { 0 } else { heard }, "{place}");
                    // No entry without a number, and a number without one only
                    // where an older message was not heard.
                    assert!(listed <= *number, "{place}");
                    let level = world.levels.get(&(account, *room));
                    let muted = level == Some(&Level::Mute);
                    let dot = !muted
                        && level != Some(&Level::Quiet)
                        && world.count(account, *room, |said| said.thread.is_none()) > 0;
                    assert_eq!(marks.unread, dot || *number > 0, "{place}");
                    seen[0] += u32::from(listed > 0);
                    seen[1] += u32::from(hushed && *number > 0);
                    seen[2] += u32::from(marks.unread && *number == 0);
                }
                let marked = ws.marked_rooms(account);
                let space = ws.tab_mark(account, &marked, Tab::Space(RoomKey(SPACE)));
                let in_space = usize::try_from(IN_SPACE).expect("small");
                assert_eq!(space.count, sum(&numbers[..in_space]), "world {seed}");
                assert_eq!(ws.account_count(account), sum(&numbers), "world {seed}");
            });
            totals.push(sum(&numbers));
        }
        let total: u64 = totals.iter().sum();
        workspace.update(cx, |ws, _| {
            assert_eq!(ws.unread_total(), total, "world {seed}");
            assert_eq!(ws.mentions(), total, "world {seed}");
        });
        let latest = world.said.iter().map(|said| said.at).max();
        assert!(latest.is_none_or(|at| at <= next));
    }
    assert!(
        seen.iter().all(|n| *n > 3),
        "the worlds are too alike: {seen:?}"
    );
}
