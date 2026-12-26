// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The messages between kyubi and the decoding process (D850), in both
//! directions, all numbers little-endian.
//!
//! The process says what it is and what it could still reach ([`Hello`]),
//! once. After that kyubi sends a [`Question`] and the file's bytes, and the
//! process sends a [`Head`] and, for a picture, its pixels, and ends.
//!
//! One that was started for an animation (D752) gets the length of the file
//! and its bytes, and says what it is ([`FilmOpened`]). Then it answers each
//! [`FrameQuestion`] with a [`FrameHead`] and, for a frame, its pixels, until
//! its input ends.
//!
//! `kyubi_core::decoding::PROTOCOL` counts the versions.
//!
//! What kyubi reads here a hostile process wrote. It reads fixed sizes, and
//! no pixels before the core has said how many may follow.

use std::io::{self, Read, Write};
use std::time::Duration;

use image::RgbaImage;
use kyubi_core::decoding::{Bound, PROTOCOL, ProcessReport, Request};
use kyubi_media::animation::Which;
use kyubi_platform::Reach;

/// What a picture is wanted for: which limits it is decoded under, and which
/// of its sides the asked one bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An avatar, whose shorter side is bound (`kyubi_media::avatar`).
    Avatar,
    /// A module's thumbnail, whose shorter side is bound
    /// (`kyubi_media::sized::picture`).
    Thumbnail,
    /// A message's image, whose longer side is bound
    /// (`kyubi_media::sized::preview`).
    Preview,
}

impl Kind {
    /// The core's bound for a picture of this kind at `side`.
    #[must_use]
    pub const fn bound(self, side: u32) -> Bound {
        match self {
            Self::Avatar | Self::Thumbnail => Bound::Shorter(side),
            Self::Preview => Bound::Longer(side),
        }
    }

    /// How long one may take, from being handed over to its last pixel. A
    /// photo of 50 megapixels takes one or two seconds; avatars and
    /// thumbnails are far smaller. What takes longer keeps others waiting.
    #[must_use]
    pub const fn limit(self) -> Duration {
        match self {
            Self::Avatar | Self::Thumbnail => Duration::from_secs(8),
            Self::Preview => Duration::from_secs(15),
        }
    }

    const fn to_byte(self) -> u8 {
        match self {
            Self::Avatar => 1,
            Self::Thumbnail => 2,
            Self::Preview => 3,
        }
    }

    const fn of_byte(byte: u8) -> Option<Self> {
        match byte {
            1 => Some(Self::Avatar),
            2 => Some(Self::Thumbnail),
            3 => Some(Self::Preview),
            _ => None,
        }
    }
}

/// The process's first message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hello {
    /// The version of the messages it speaks.
    pub protocol: u32,
    /// What it could reach, one bit each. Every other bit must be clear.
    pub reached: u8,
}

impl Hello {
    /// What this process says of itself.
    #[must_use]
    pub fn of(reach: Reach) -> Self {
        let bits = [
            reach.reads_files,
            reach.writes_files,
            reach.network,
            reach.programs,
            reach.parent,
            reach.new_code,
        ];
        let reached = bits
            .iter()
            .enumerate()
            .fold(0, |all, (at, &bit)| all | (u8::from(bit) << at));
        Self {
            protocol: PROTOCOL,
            reached,
        }
    }

    /// The core's form of it. A bit nobody defined counts as every one: the
    /// process means something kyubi doesn't know.
    #[must_use]
    pub fn report(self) -> ProcessReport {
        let unknown = self.reached >> 6 != 0;
        let bit = |at: u8| unknown || self.reached >> at & 1 == 1;
        ProcessReport {
            protocol: self.protocol,
            reads_files: bit(0),
            writes_files: bit(1),
            network: bit(2),
            programs: bit(3),
            parent: bit(4),
            new_code: bit(5),
        }
    }

    /// Sends it.
    ///
    /// # Errors
    ///
    /// When the pipe is closed.
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        out.write_all(&self.protocol.to_le_bytes())?;
        out.write_all(&[self.reached])?;
        out.flush()
    }

    /// Reads it.
    ///
    /// # Errors
    ///
    /// When the pipe ends first.
    pub fn read(from: &mut impl Read) -> io::Result<Self> {
        Ok(Self {
            protocol: u32::from_le_bytes(array(from)?),
            reached: u8::from_le_bytes(array(from)?),
        })
    }
}

/// What is sent before a file's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Question {
    /// What the picture is for.
    pub kind: Kind,
    /// The side it is bound by.
    pub side: u32,
    /// How many bytes follow.
    pub bytes: u64,
}

impl Question {
    /// Sends it.
    ///
    /// # Errors
    ///
    /// When the pipe is closed.
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        let mut head = Vec::with_capacity(13);
        head.push(self.kind.to_byte());
        head.extend_from_slice(&self.side.to_le_bytes());
        head.extend_from_slice(&self.bytes.to_le_bytes());
        out.write_all(&head)
    }

    /// Reads it.
    ///
    /// # Errors
    ///
    /// When the pipe ends first, or the kind is none.
    pub fn read(from: &mut impl Read) -> io::Result<Self> {
        let [kind] = array(from)?;
        Ok(Self {
            kind: Kind::of_byte(kind).ok_or(io::ErrorKind::InvalidData)?,
            side: u32::from_le_bytes(array(from)?),
            bytes: u64::from_le_bytes(array(from)?),
        })
    }
}

/// The status byte of a picture whose file holds no other.
const PICTURE: u8 = 0;
/// The status byte of a file that is no picture kyubi shows.
const REFUSED: u8 = 1;
/// The status byte of a picture whose file moves.
const MOVING: u8 = 2;

/// The start of the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Head {
    /// A picture, whose pixels follow.
    Picture {
        /// Its width.
        width: u32,
        /// Its height.
        height: u32,
        /// Whether its file moves, where that was looked at.
        moves: bool,
    },
    /// The file is no picture kyubi shows.
    Refused,
}

impl Head {
    /// Sends it.
    ///
    /// # Errors
    ///
    /// When the pipe is closed.
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Picture {
                width,
                height,
                moves: false,
            } => status(out, PICTURE, [width, height]),
            Self::Picture {
                width,
                height,
                moves: true,
            } => status(out, MOVING, [width, height]),
            Self::Refused => status(out, REFUSED, [0, 0]),
        }
    }

    /// Reads it.
    ///
    /// # Errors
    ///
    /// When the pipe ends first, or the answer is neither a picture nor a
    /// refusal.
    pub fn read(from: &mut impl Read) -> io::Result<Self> {
        match read_status(from)? {
            (byte @ (PICTURE | MOVING), [width, height]) => Ok(Self::Picture {
                width,
                height,
                moves: byte == MOVING,
            }),
            (REFUSED, [0, 0]) => Ok(Self::Refused),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

/// What the file of an animation proved to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilmOpened {
    /// It moves, in pictures of this size.
    Plays {
        /// Their width.
        width: u32,
        /// Their height.
        height: u32,
    },
    /// It is no picture kyubi shows.
    Refused,
    /// It stands still.
    Still,
    /// Its pictures are larger than any that plays.
    TooLarge,
}

impl FilmOpened {
    /// Sends it.
    ///
    /// # Errors
    ///
    /// When the pipe is closed.
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Plays { width, height } => status(out, 0, [width, height]),
            Self::Refused => status(out, 1, [0, 0]),
            Self::Still => status(out, 2, [0, 0]),
            Self::TooLarge => status(out, 3, [0, 0]),
        }
    }

    /// Reads it.
    ///
    /// # Errors
    ///
    /// When the pipe ends first, or it is no such answer.
    pub fn read(from: &mut impl Read) -> io::Result<Self> {
        match read_status(from)? {
            (0, [width, height]) => Ok(Self::Plays { width, height }),
            (1, [0, 0]) => Ok(Self::Refused),
            (2, [0, 0]) => Ok(Self::Still),
            (3, [0, 0]) => Ok(Self::TooLarge),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

/// What the process of an animation is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameQuestion {
    /// Which frame.
    pub which: Which,
    /// The width it is to have, at least 1 and at most the picture's own.
    pub width: u32,
    /// The height, likewise.
    pub height: u32,
}

impl FrameQuestion {
    /// Sends it.
    ///
    /// # Errors
    ///
    /// When the pipe is closed.
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        let which = match self.which {
            Which::Next => 1,
            Which::Again => 2,
        };
        status(out, which, [self.width, self.height])
    }

    /// Reads it, or nothing where no more questions come.
    ///
    /// # Errors
    ///
    /// When the pipe ends within it, or it asks for neither frame.
    pub fn read(from: &mut impl Read) -> io::Result<Option<Self>> {
        let mut which = [0];
        if from.read(&mut which)? == 0 {
            return Ok(None);
        }
        Ok(Some(Self {
            which: match which {
                [1] => Which::Next,
                [2] => Which::Again,
                _ => return Err(io::ErrorKind::InvalidData.into()),
            },
            width: u32::from_le_bytes(array(from)?),
            height: u32::from_le_bytes(array(from)?),
        }))
    }
}

/// The start of the answer to a [`FrameQuestion`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameHead {
    /// The frame, whose pixels follow, blue first: as many as were asked for.
    Frame {
        /// How many milliseconds the file says it lasts.
        stated_ms: u32,
    },
    /// The file has been shown as often as it asks to be.
    Ended,
    /// It holds nothing that can be decoded.
    Failed,
}

impl FrameHead {
    /// Sends it.
    ///
    /// # Errors
    ///
    /// When the pipe is closed.
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Frame { stated_ms } => status(out, 0, [stated_ms]),
            Self::Ended => status(out, 1, [0]),
            Self::Failed => status(out, 2, [0]),
        }
    }

    /// Reads it.
    ///
    /// # Errors
    ///
    /// When the pipe ends first, or it is no such answer.
    pub fn read(from: &mut impl Read) -> io::Result<Self> {
        match read_status(from)? {
            (0, [stated_ms]) => Ok(Self::Frame { stated_ms }),
            (1, [0]) => Ok(Self::Ended),
            (2, [0]) => Ok(Self::Failed),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

/// Sends a status byte and the numbers that belong to it, at once.
fn status<const N: usize>(out: &mut impl Write, byte: u8, numbers: [u32; N]) -> io::Result<()> {
    let mut all = vec![byte];
    all.extend(numbers.into_iter().flat_map(u32::to_le_bytes));
    out.write_all(&all)
}

fn read_status<const N: usize>(from: &mut impl Read) -> io::Result<(u8, [u32; N])> {
    let [byte] = array(from)?;
    let mut numbers = [0; N];
    for number in &mut numbers {
        *number = u32::from_le_bytes(array(from)?);
    }
    Ok((byte, numbers))
}

/// Reads the pixels of a picture of `width` by `height`, if that size may
/// answer `request`. Makes no room for them before the core has agreed.
///
/// # Errors
///
/// When the size does not fit the question, there is no memory for it, or
/// the pipe ends before the last pixel.
pub fn read_pixels(
    from: &mut impl Read,
    request: &Request,
    width: u32,
    height: u32,
) -> io::Result<RgbaImage> {
    let bytes = request
        .answer_bytes(width, height)
        .ok_or(io::ErrorKind::InvalidData)?;
    let len = usize::try_from(bytes).map_err(|_too_long| io::ErrorKind::OutOfMemory)?;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(len)
        .map_err(|_none| io::ErrorKind::OutOfMemory)?;
    from.take(bytes).read_to_end(&mut pixels)?;
    if pixels.len() != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    RgbaImage::from_raw(width, height, pixels).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn array<const N: usize>(from: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use kyubi_core::decoding::{ProcessReport, Starts, started};
    use kyubi_platform::Reach;

    use super::{FilmOpened, FrameHead, FrameQuestion, Head, Hello, Kind, Question, Which};

    type Says = fn(&ProcessReport) -> bool;

    #[test]
    fn a_question_and_an_answer_are_read_as_they_were_written() {
        for kind in [Kind::Avatar, Kind::Thumbnail, Kind::Preview] {
            let question = Question {
                kind,
                side: 640,
                bytes: 1 << 33,
            };
            let mut sent = Vec::new();
            question.write(&mut sent).expect("a Vec takes it");
            assert_eq!(Question::read(&mut &*sent).expect("whole"), question);
            Question::read(&mut &sent[..sent.len() - 1]).expect_err("cut short");
        }
        for head in [
            Head::Picture {
                width: 3,
                height: 4,
                moves: false,
            },
            Head::Picture {
                width: 3,
                height: 4,
                moves: true,
            },
            Head::Refused,
        ] {
            let mut sent = Vec::new();
            head.write(&mut sent).expect("a Vec takes it");
            assert_eq!(Head::read(&mut &*sent).expect("whole"), head);
        }
    }

    #[test]
    fn an_answer_that_is_neither_picture_nor_refusal_is_none() {
        let mut sent = Vec::new();
        Head::Refused.write(&mut sent).expect("a Vec takes it");
        let mut other = sent.clone();
        other[0] = 3;
        Head::read(&mut &*other).expect_err("no such answer");
        sent[1] = 1;
        Head::read(&mut &*sent).expect_err("a refusal has no size");
    }

    #[test]
    fn what_is_said_of_an_animation_is_read_as_it_was_written() {
        for opened in [
            FilmOpened::Plays {
                width: 3,
                height: 4,
            },
            FilmOpened::Refused,
            FilmOpened::Still,
            FilmOpened::TooLarge,
        ] {
            let mut sent = Vec::new();
            opened.write(&mut sent).expect("a Vec takes it");
            assert_eq!(FilmOpened::read(&mut &*sent).expect("whole"), opened);
            sent[0] += 4;
            FilmOpened::read(&mut &*sent).expect_err("no such answer");
        }
        for which in [Which::Next, Which::Again] {
            let question = FrameQuestion {
                which,
                width: 640,
                height: 1,
            };
            let mut sent = Vec::new();
            question.write(&mut sent).expect("a Vec takes it");
            let read = FrameQuestion::read(&mut &*sent).expect("whole");
            assert_eq!(read, Some(question));
            FrameQuestion::read(&mut &sent[..5]).expect_err("cut short");
        }
        assert_eq!(FrameQuestion::read(&mut &[][..]).expect("none"), None);
        for head in [
            FrameHead::Frame { stated_ms: 40 },
            FrameHead::Ended,
            FrameHead::Failed,
        ] {
            let mut sent = Vec::new();
            head.write(&mut sent).expect("a Vec takes it");
            assert_eq!(FrameHead::read(&mut &*sent).expect("whole"), head);
            sent[0] += 3;
            FrameHead::read(&mut &*sent).expect_err("no such answer");
        }
    }

    /// Each thing a process can reach reaches the core as itself, and what
    /// kyubi doesn't know as all of them.
    #[test]
    fn the_report_says_what_the_process_reached() {
        let none = Reach::default();
        let each: [(Reach, Says); 6] = [
            (
                Reach {
                    reads_files: true,
                    ..none
                },
                |r| r.reads_files,
            ),
            (
                Reach {
                    writes_files: true,
                    ..none
                },
                |r| r.writes_files,
            ),
            (
                Reach {
                    network: true,
                    ..none
                },
                |r| r.network,
            ),
            (
                Reach {
                    programs: true,
                    ..none
                },
                |r| r.programs,
            ),
            (
                Reach {
                    parent: true,
                    ..none
                },
                |r| r.parent,
            ),
            (
                Reach {
                    new_code: true,
                    ..none
                },
                |r| r.new_code,
            ),
        ];
        for (at, (reach, says)) in each.iter().enumerate() {
            let hello = Hello::of(*reach);
            assert_eq!(hello.reached, 1 << at);
            assert!(says(&hello.report()));
            let others = each.iter().filter(|(_, says)| says(&hello.report()));
            assert_eq!(others.count(), 1);
        }
        let mut sent = Vec::new();
        Hello::of(none).write(&mut sent).expect("a Vec takes it");
        let hello = Hello::read(&mut &*sent).expect("whole");
        assert!(each.iter().all(|(_, says)| !says(&hello.report())));
        for reached in [0x40, 0x80] {
            let unknown = Hello { reached, ..hello }.report();
            assert!(each.iter().all(|(_, says)| says(&unknown)));
            let (_, permit) = started(Starts::none(), Some(unknown), 0);
            permit.map(drop).expect_err("it is handed nothing");
        }
    }
}
