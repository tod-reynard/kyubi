// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Answering kyubi's questions about the one file, in the confined process.

use std::io::{self, Read as _, Write as _};

use kyubi_player::wire::{About, Ask, Reply};

use crate::ffmpeg::{Interrupted, Item, Media, Sought, Source};
use crate::turn::{turned, turned_size};

/// The most threads that decode one picture or several at once.
const MOST_THREADS: usize = 8;

/// The file, which kyubi holds. A pipe that is closed ends the process: a
/// file that seemed to end there would be played to its end for nobody.
struct Asking;

impl Source for Asking {
    fn read(&mut self, at: u64, most: usize) -> Result<Vec<u8>, Interrupted> {
        match need(at, most) {
            Ok(got) => got,
            Err(_) => std::process::exit(1),
        }
    }
}

fn need(at: u64, most: usize) -> io::Result<Result<Vec<u8>, Interrupted>> {
    let len = u32::try_from(most).unwrap_or(u32::MAX);
    say(Reply::Need { at, len }, &[])?;
    let mut input = io::stdin().lock();
    match Ask::read(&mut input)? {
        Ask::Bytes { len } => {
            let len = usize::try_from(len).map_err(|_too_long| io::ErrorKind::InvalidData)?;
            if len > most {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut given = vec![0; len];
            input.read_exact(&mut given)?;
            Ok(Ok(given))
        }
        Ask::NoMore => Ok(Ok(Vec::new())),
        Ask::Interrupt => Ok(Err(Interrupted)),
        Ask::Open { .. } | Ask::Next { .. } | Ask::Seek { .. } => {
            Err(io::ErrorKind::InvalidData.into())
        }
    }
}

/// Sends `reply` and what follows it.
fn say(reply: Reply, body: &[u8]) -> io::Result<()> {
    let mut out = io::stdout().lock();
    reply.write(&mut out)?;
    out.write_all(body)?;
    out.flush()
}

/// Answers until kyubi closes the pipe.
pub(crate) fn serve() -> io::Result<()> {
    let ask = || Ask::read(&mut io::stdin().lock());
    let Ask::Open { size } = ask()? else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let threads = i32::try_from(threads.min(MOST_THREADS)).unwrap_or(1);
    let open = |size| Media::open(Box::new(Asking), size, threads);
    // A length that is wrong can hide what a file holds.
    let opened = open(size).or_else(|| size.and_then(|_| open(None)));
    let Some((mut media, about, turns)) = opened else {
        return say(Reply::Refused, &[]);
    };
    let picture = about.picture.map(|size| turned_size(size, turns));
    say(Reply::Opened(About { picture, ..about }), &[])?;
    let mut body = Vec::new();
    loop {
        match ask()? {
            Ask::Next { fit } => {
                media.fit(turned_size(fit, turns));
                let reply = next(&mut media, turns, &mut body);
                say(reply, &body)?;
            }
            Ask::Seek { at } => {
                let at = i64::try_from(at).unwrap_or(i64::MAX);
                let reply = match media.seek(at) {
                    Sought::There => Reply::There,
                    Sought::Nowhere => Reply::Refused,
                    Sought::Interrupted => Reply::Interrupted,
                };
                say(reply, &[])?;
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

/// The next of `media`, with what follows it in `body`.
fn next(media: &mut Media, turns: u8, body: &mut Vec<u8>) -> Reply {
    body.clear();
    match media.next() {
        Item::Picture {
            at,
            size,
            stride,
            rows,
        } => {
            turned(rows, stride, size, turns, body);
            Reply::Picture {
                at,
                size: turned_size(size, turns),
            }
        }
        Item::Sound { at, samples } => {
            body.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
            let frames = samples.len() / kyubi_player::wire::CHANNELS;
            Reply::Sound {
                at,
                frames: u32::try_from(frames).unwrap_or(0),
            }
        }
        Item::End => Reply::End,
        Item::Interrupted => Reply::Interrupted,
        Item::Broken => Reply::Refused,
    }
}
