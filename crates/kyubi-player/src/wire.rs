// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The messages between kyubi and the process that plays a file (D851), all
//! numbers little-endian.
//!
//! The process says what it is and what it could still reach
//! ([`kyubi_decoder::wire::Hello`]), once. After that it only answers. Kyubi
//! asks for one thing at a time ([`Ask`]), and before the answer ([`Reply`])
//! the process may ask for bytes of the file, one range at a time
//! ([`Reply::Need`]), which kyubi gives, or says that there are none
//! ([`Ask::Bytes`], [`Ask::NoMore`], [`Ask::Interrupt`]).
//!
//! What kyubi reads here a hostile process wrote. It reads a tag and a fixed
//! number of bytes for it; what follows a picture or a sound it reads only
//! after the core has said how many bytes that may be.

use std::io::{self, Read, Write};

use kyubi_core::playing::Heard;

/// Samples of a sound at one moment: left and right.
pub const CHANNELS: usize = 2;

/// Moments of a sound in a second.
pub const RATE: u32 = 48_000;

/// A picture's size in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// What a file is, as far as it says so itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct About {
    /// In microseconds.
    pub duration: Option<u64>,
    /// The size of its pictures, upright, if it has any.
    pub picture: Option<Size>,
    /// Whether it has sound.
    pub sound: bool,
}

/// What kyubi sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Open the file, of so many bytes if that is known. The first question.
    Open { size: Option<u64> },
    /// The next picture, no larger than this, or the next sound.
    Next { fit: Size },
    /// Go on at this moment, in microseconds from the start.
    Seek { at: u64 },
    /// The bytes that were asked for: this many follow.
    Bytes { len: u32 },
    /// The file ends before the bytes that were asked for.
    NoMore,
    /// Nobody waits any more for what those bytes were for.
    Interrupt,
}

/// What the process sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// It needs bytes of the file from `at`, no more than `len`.
    Need { at: u64, len: u32 },
    /// The file is open.
    Opened(About),
    /// The file can't be played, or not from there.
    Refused,
    /// A picture: its pixels follow, blue, green, red and one byte more.
    Picture { at: i64, size: Size },
    /// A sound: so many moments follow, each [`CHANNELS`] 32-bit floats.
    Sound { at: i64, frames: u32 },
    /// The file has no more.
    End,
    /// It goes on from where it was sent.
    There,
    /// It stopped, since it was told that nobody waits.
    Interrupted,
}

/// The length of every message, without what follows some.
const LEN: usize = 32;

/// A message under construction: a tag, then its fields.
struct Fields {
    bytes: [u8; LEN],
    at: usize,
}

impl Fields {
    fn new(tag: u8) -> Self {
        let mut bytes = [0; LEN];
        bytes[0] = tag;
        Self { bytes, at: 1 }
    }

    /// The fields of every message fit: a test writes each.
    fn put(mut self, field: &[u8]) -> Self {
        let end = self.at + field.len();
        if let Some(room) = self.bytes.get_mut(self.at..end) {
            room.copy_from_slice(field);
        }
        self.at = end;
        self
    }

    fn size(self, size: Size) -> Self {
        self.put(&size.width.to_le_bytes())
            .put(&size.height.to_le_bytes())
    }

    /// A number that may be missing.
    fn maybe(self, number: Option<u64>) -> Self {
        self.put(&[u8::from(number.is_some())])
            .put(&number.unwrap_or(0).to_le_bytes())
    }

    fn send(self, out: &mut impl Write) -> io::Result<()> {
        out.write_all(&self.bytes)
    }
}

/// A message that was read.
struct Got {
    bytes: [u8; LEN],
    at: usize,
}

impl Got {
    fn read(from: &mut impl Read) -> io::Result<(u8, Self)> {
        let mut bytes = [0; LEN];
        from.read_exact(&mut bytes)?;
        Ok((bytes[0], Self { bytes, at: 1 }))
    }

    fn take<const N: usize>(&mut self) -> [u8; N] {
        let end = self.at + N;
        let field = self.bytes.get(self.at..end);
        self.at = end;
        field
            .and_then(|field| field.try_into().ok())
            .unwrap_or([0; N])
    }

    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take())
    }

    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.take())
    }

    fn i64(&mut self) -> i64 {
        i64::from_le_bytes(self.take())
    }

    fn flag(&mut self) -> io::Result<bool> {
        match self.take() {
            [0] => Ok(false),
            [1] => Ok(true),
            [_] => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    fn size(&mut self) -> Size {
        Size {
            width: self.u32(),
            height: self.u32(),
        }
    }

    fn maybe(&mut self) -> io::Result<Option<u64>> {
        let there = self.flag()?;
        let number = self.u64();
        Ok(there.then_some(number))
    }
}

impl Ask {
    /// Sends it.
    ///
    /// # Errors
    ///
    /// When the pipe is closed.
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Open { size } => Fields::new(1).maybe(size),
            Self::Next { fit } => Fields::new(2).size(fit),
            Self::Seek { at } => Fields::new(3).put(&at.to_le_bytes()),
            Self::Bytes { len } => Fields::new(4).put(&len.to_le_bytes()),
            Self::NoMore => Fields::new(5),
            Self::Interrupt => Fields::new(6),
        }
        .send(out)
    }

    /// Reads it.
    ///
    /// # Errors
    ///
    /// When the pipe ends first, or it is no such message.
    pub fn read(from: &mut impl Read) -> io::Result<Self> {
        let (tag, mut got) = Got::read(from)?;
        Ok(match tag {
            1 => Self::Open { size: got.maybe()? },
            2 => Self::Next { fit: got.size() },
            3 => Self::Seek { at: got.u64() },
            4 => Self::Bytes { len: got.u32() },
            5 => Self::NoMore,
            6 => Self::Interrupt,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        })
    }
}

impl Reply {
    /// Sends it.
    ///
    /// # Errors
    ///
    /// When the pipe is closed.
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Need { at, len } => Fields::new(1)
                .put(&at.to_le_bytes())
                .put(&len.to_le_bytes()),
            Self::Opened(about) => Fields::new(2)
                .maybe(about.duration)
                .put(&[u8::from(about.picture.is_some())])
                .size(about.picture.unwrap_or(Size {
                    width: 0,
                    height: 0,
                }))
                .put(&[u8::from(about.sound)]),
            Self::Refused => Fields::new(3),
            Self::Picture { at, size } => Fields::new(4).put(&at.to_le_bytes()).size(size),
            Self::Sound { at, frames } => Fields::new(5)
                .put(&at.to_le_bytes())
                .put(&frames.to_le_bytes()),
            Self::End => Fields::new(6),
            Self::There => Fields::new(7),
            Self::Interrupted => Fields::new(8),
        }
        .send(out)
    }

    /// Reads it.
    ///
    /// # Errors
    ///
    /// When the pipe ends first, or it is no such message.
    pub fn read(from: &mut impl Read) -> io::Result<Self> {
        let (tag, mut got) = Got::read(from)?;
        Ok(match tag {
            1 => Self::Need {
                at: got.u64(),
                len: got.u32(),
            },
            2 => {
                let duration = got.maybe()?;
                let pictures = got.flag()?;
                let size = got.size();
                Self::Opened(About {
                    duration,
                    picture: pictures.then_some(size),
                    sound: got.flag()?,
                })
            }
            3 => Self::Refused,
            4 => Self::Picture {
                at: got.i64(),
                size: got.size(),
            },
            5 => Self::Sound {
                at: got.i64(),
                frames: got.u32(),
            },
            6 => Self::End,
            7 => Self::There,
            8 => Self::Interrupted,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        })
    }

    /// The core's form of it.
    #[must_use]
    pub const fn heard(self) -> Heard {
        match self {
            Self::Need { len, .. } => Heard::Need { len },
            Self::Opened(_) => Heard::Opened,
            Self::Refused => Heard::Refused,
            Self::Picture { size, .. } => Heard::Picture {
                width: size.width,
                height: size.height,
            },
            Self::Sound { frames, .. } => Heard::Sound { frames },
            Self::End => Heard::End,
            Self::There => Heard::There,
            Self::Interrupted => Heard::Interrupted,
        }
    }
}

/// What follows an answer: `len` bytes, as many as the core said.
///
/// # Errors
///
/// When the pipe ends first, or there is no memory for them.
pub fn body(from: &mut impl Read, len: u64) -> io::Result<Vec<u8>> {
    let whole = usize::try_from(len).map_err(|_too_long| io::ErrorKind::OutOfMemory)?;
    let mut body = Vec::new();
    body.try_reserve_exact(whole)
        .map_err(|_none| io::ErrorKind::OutOfMemory)?;
    from.take(len).read_to_end(&mut body)?;
    if body.len() == whole {
        Ok(body)
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

/// The samples in `bytes`, each a number a speaker takes: what is none
/// becomes silence, and what is too loud as loud as it goes.
#[must_use]
pub fn samples(bytes: &[u8]) -> Vec<f32> {
    const { assert!(CHANNELS == 2) };
    let samples = bytes.as_chunks::<4>().0.iter();
    samples
        .map(|&sample| f32::from_le_bytes(sample))
        .map(|sample| {
            if sample.is_nan() {
                0.0
            } else {
                sample.clamp(-1.0, 1.0)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{About, Ask, Reply, Size};

    const SIZE: Size = Size {
        width: 0x0102_0304,
        height: 0x0506_0708,
    };

    /// Every field comes back, so all of them fit a message, and none lies
    /// over another.
    #[test]
    fn messages_are_read_as_they_were_written() {
        for ask in [
            Ask::Open { size: None },
            Ask::Open {
                size: Some(u64::MAX - 1),
            },
            Ask::Next { fit: SIZE },
            Ask::Seek { at: u64::MAX - 2 },
            Ask::Bytes { len: u32::MAX - 3 },
            Ask::NoMore,
            Ask::Interrupt,
        ] {
            let mut sent = Vec::new();
            ask.write(&mut sent).expect("a Vec takes it");
            assert_eq!(Ask::read(&mut &*sent).expect("whole"), ask);
            Ask::read(&mut &sent[..sent.len() - 1]).expect_err("cut short");
        }
        let about = About {
            duration: Some(u64::MAX - 4),
            picture: Some(SIZE),
            sound: true,
        };
        for reply in [
            Reply::Need {
                at: u64::MAX - 5,
                len: u32::MAX - 6,
            },
            Reply::Opened(about),
            Reply::Opened(About {
                duration: None,
                picture: None,
                sound: false,
            }),
            Reply::Refused,
            Reply::Picture {
                at: i64::MIN + 7,
                size: SIZE,
            },
            Reply::Sound {
                at: i64::MAX - 8,
                frames: u32::MAX - 9,
            },
            Reply::End,
            Reply::There,
            Reply::Interrupted,
        ] {
            let mut sent = Vec::new();
            reply.write(&mut sent).expect("a Vec takes it");
            assert_eq!(Reply::read(&mut &*sent).expect("whole"), reply);
            Reply::read(&mut &sent[..sent.len() - 1]).expect_err("cut short");
        }
    }

    #[test]
    fn what_is_no_message_is_none() {
        for tag in [0, 9, 255] {
            let bytes = [tag; 32];
            Ask::read(&mut &bytes[..]).expect_err("no such question");
            Reply::read(&mut &bytes[..]).expect_err("no such answer");
        }
    }
}
