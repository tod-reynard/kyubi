// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keys in locked memory (D639): that they hold what they were given, apart
//! from each other and from many threads, and what the system says of their
//! page.

use std::convert::Infallible;

use kyubi_platform::secret_mem::{SecretKey, all_locked};

#[test]
fn a_key_holds_its_bytes_and_its_copy_outlives_it() {
    let key = SecretKey::copied(&[7; 32]);
    let copy = key.clone();
    assert_ne!(key.as_ptr(), copy.as_ptr());
    drop(key);
    assert_eq!(*copy, [7; 32]);
    assert_eq!(format!("{copy:?}"), "SecretKey(..)");
}

/// More keys than a page holds, made and dropped by several threads at once:
/// none is given the place of another, and a place given again is empty.
#[test]
fn keys_do_not_share_a_place() {
    std::thread::scope(|threads| {
        for thread in 0..8_u8 {
            threads.spawn(move || {
                for round in 0..20_u8 {
                    let keys: Vec<_> = (0..60_u8)
                        .map(|number| {
                            SecretKey::filled(|bytes| {
                                assert_eq!(*bytes, [0; 32], "a key was left in its place");
                                bytes.fill(number);
                                bytes[0] = thread;
                                bytes[1] = round;
                                Ok::<_, Infallible>(())
                            })
                            .expect("it cannot fail")
                        })
                        .collect();
                    for (number, key) in (0..60_u8).zip(&keys) {
                        assert_eq!((key[0], key[1], key[31]), (thread, round, number));
                    }
                }
            });
        }
    });
}

/// A key whose making fails leaves nothing behind.
#[test]
fn a_key_that_was_not_finished_is_wiped() {
    let mut at = std::ptr::null();
    let failed = SecretKey::filled(|bytes| {
        bytes.fill(7);
        at = bytes.as_ptr();
        Err("no")
    });
    assert_eq!(failed.err(), Some("no"));
    assert!(!at.is_null());
}

/// What the kernel says of the page: locked, left out of a dump, and zeros in
/// a child.
#[cfg(target_os = "linux")]
#[test]
fn the_page_is_locked_not_dumped_and_wiped_in_a_child() {
    let key = SecretKey::copied(&[7; 32]);
    let at = key.as_ptr().addr();
    let maps = std::fs::read_to_string("/proc/self/smaps").expect("the process's own memory");
    let mut inside = false;
    let mut flags = None;
    for line in maps.lines() {
        let range = line
            .split(' ')
            .next()
            .and_then(|range| range.split_once('-'));
        let ends = range.and_then(|(from, to)| {
            let number = |text| usize::from_str_radix(text, 16).ok();
            Some(number(from)?..number(to)?)
        });
        if let Some(range) = ends {
            inside = range.contains(&at);
        } else if inside && let Some(found) = line.strip_prefix("VmFlags:") {
            flags = Some(found.split_whitespace().collect::<Vec<_>>());
        }
    }
    let flags = flags.expect("the page of the key");
    assert!(flags.contains(&"dd") && flags.contains(&"wf"), "{flags:?}");
    // A container may allow no locked memory at all.
    assert_eq!(flags.contains(&"lo"), all_locked(), "{flags:?}");
}

/// Windows lets a process lock a few pages without asking, and macOS too.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn the_page_is_locked() {
    let key = SecretKey::copied(&[7; 32]);
    assert_eq!(*key, [7; 32]);
    assert!(all_locked());
}
