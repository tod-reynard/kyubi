// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plays a file through the real program and the real sound card, to be
//! listened to: `tone PLAYER FILE`, where PLAYER is `kyubi-player`. Says each
//! half second where the file is.

use std::sync::Arc;
use std::time::Duration;

use kyubi_player::wire::Size;
use kyubi_player::{Part, Playback, Players, Source, Standing};

struct Whole(Vec<u8>);

impl Source for Whole {
    fn size(&self) -> Option<u64> {
        Some(self.0.len() as u64)
    }

    fn part(&self, at: u64, most: u32) -> Part {
        let rest = usize::try_from(at).ok().and_then(|at| self.0.get(at..));
        match rest {
            Some(rest) if !rest.is_empty() => {
                Part::Bytes(rest.iter().take(most as usize).copied().collect())
            }
            _ => Part::NoMore,
        }
    }

    fn standing(&self) -> Standing {
        Standing::Settled
    }

    fn wait(&self, _most: Duration) {}
}

#[expect(
    clippy::print_stdout,
    clippy::disallowed_methods,
    reason = "a program run by hand, with no executor"
)]
fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (Some(player), Some(file)) = (args.next(), args.next()) else {
        println!("tone PLAYER FILE");
        return Ok(());
    };
    let source = Arc::new(Whole(std::fs::read(file)?));
    let fit = Size {
        width: 320,
        height: 240,
    };
    let speakers = kyubi_sound::speakers();
    let playback = Playback::start(Players::at(player.into()), source, fit, speakers, || {})?;
    loop {
        let shown = playback.shown();
        println!("{} us, done: {}", shown.position, shown.done);
        if shown.done {
            println!("{:?}", shown.failed);
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
