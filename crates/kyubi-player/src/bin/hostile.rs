// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The stand-in for a process that was taken over by its file and lies to
//! kyubi, or falls over. Its one argument says how. `tests/it/hostile.rs`
//! starts it.

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]
#![expect(
    clippy::disallowed_methods,
    reason = "a stand-in for a process that hangs"
)]

use std::io::{self, Write as _};
use std::time::Duration;

use kyubi_core::decoding::PROTOCOL;
use kyubi_decoder::wire::Hello;
use kyubi_player::wire::{About, Ask, Reply, Size};

const OPENED: Reply = Reply::Opened(About {
    duration: None,
    picture: None,
    sound: false,
});

fn picture(width: u32, height: u32) -> Reply {
    Reply::Picture {
        at: 0,
        size: Size { width, height },
    }
}

fn say(reply: Reply, follows: &[u8]) {
    let mut out = io::stdout().lock();
    let _closed = reply.write(&mut out);
    let _closed = out.write_all(follows);
    let _closed = out.flush();
}

/// Tells of a video with sound, and then plays its part for as long as kyubi
/// asks. Each of these is about what kyubi does with it.
fn play(mode: &str) {
    let fit = Size {
        width: 2,
        height: 2,
    };
    say(
        Reply::Opened(About {
            duration: None,
            picture: (mode != "sound-only").then_some(fit),
            sound: true,
        }),
        &[],
    );
    let mut given = 0_i64;
    let mut jumps = Vec::new();
    while let Some(ask) = asked() {
        match ask {
            // Pictures without end, as small as they get, and never the sound.
            Ask::Next { .. } if mode == "tiny-pictures" => {
                given += 1;
                say(
                    Reply::Picture {
                        at: given * 100_000_000,
                        size: Size {
                            width: 1,
                            height: 1,
                        },
                    },
                    &[0; 4],
                );
            }
            // Works on one picture for ever.
            Ask::Next { .. } if mode == "works-on" && given == 1 => {
                std::thread::sleep(Duration::from_secs(600));
            }
            Ask::Next { .. } if mode == "sound-only" => {
                say(
                    Reply::Sound {
                        at: given * 1_000_000,
                        frames: 48_000,
                    },
                    &vec![0; 8 * 48_000],
                );
                given += 1;
            }
            // Needs bytes for its third picture, which are not there yet.
            Ask::Next { .. } if mode == "goes-nowhere" && given == 2 => {
                say(Reply::Need { at: 0, len: 1 }, &[]);
                match asked() {
                    Some(Ask::Interrupt) => say(Reply::Interrupted, &[]),
                    _ => return,
                }
                given += 1;
            }
            Ask::Next { .. } => {
                say(
                    Reply::Picture {
                        at: given * 40_000,
                        size: fit,
                    },
                    &[u8::try_from(jumps.len()).unwrap_or(u8::MAX); 16],
                );
                given += 1;
            }
            // Can go to nothing but where it was or its start.
            Ask::Seek { at } => {
                jumps.push(at);
                if at <= 40_000 {
                    say(Reply::There, &[]);
                } else {
                    say(Reply::Refused, &[]);
                }
            }
            _ => return,
        }
    }
}

fn asked() -> Option<Ask> {
    Ask::read(&mut io::stdin().lock()).ok()
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let mode = std::env::args().nth(1).unwrap_or_default();
    let reached = u8::from(mode == "reaches");
    let hello = Hello {
        protocol: PROTOCOL,
        reached,
    };
    let _closed = hello.write(&mut io::stdout().lock());
    if asked().is_none() {
        return;
    }
    if let "tiny-pictures" | "works-on" | "sound-only" | "goes-nowhere" = mode.as_str() {
        return play(&mode);
    }
    match mode.as_str() {
        "picture-first" => say(picture(1, 1), &[0; 4]),
        "babbles" => {
            let mut out = io::stdout().lock();
            let _closed = out.write_all(&[77; 64]);
            let _closed = out.flush();
        }
        "ends" => return,
        _ => say(OPENED, &[]),
    }
    let Some(Ask::Next { fit }) = asked() else {
        return;
    };
    match mode.as_str() {
        "wide" => say(picture(fit.width + 1, 1), &vec![0; 4 * 4097]),
        "endless" => say(picture(u32::MAX, u32::MAX), &[0; 64]),
        "empty" => say(picture(0, 0), &[]),
        "short" => say(picture(2, 2), &[0; 15]),
        "loud" => {
            let samples = [f32::NAN, f32::INFINITY, -7.0, 0.5];
            let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            say(Reply::Sound { at: 0, frames: 2 }, &bytes);
        }
        "long-sound" => say(
            Reply::Sound {
                at: 0,
                frames: u32::MAX,
            },
            &[0; 64],
        ),
        "opens-twice" => say(OPENED, &[]),
        "stops" => say(Reply::Interrupted, &[]),
        "hangs" => std::thread::sleep(Duration::from_secs(600)),
        // Asks for bytes for ever, from places no file has.
        "greedy" => {
            for at in (0..=u64::MAX).rev() {
                say(Reply::Need { at, len: u32::MAX }, &[]);
                if asked().is_none() {
                    return;
                }
            }
        }
        "asks-for-none" => say(Reply::Need { at: 0, len: 0 }, &[]),
        // Told that nobody waits, it asks again.
        "deaf" => {
            for _ in 0..2 {
                say(Reply::Need { at: 0, len: 1 }, &[]);
                let _told = asked();
            }
        }
        _ => say(picture(1, 1), &[1, 2, 3, 4]),
    }
    // Kyubi ends it.
    while asked().is_some() {}
}
