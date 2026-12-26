// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The messages between kyubi and the decoding process (D850), in both
//! directions, all numbers little-endian.
//!
//! The process says what it is and what it could still reach ([`Hello`]),
//! once. After that kyubi sends a [`Question`] and the file's bytes, and the
//! process sends a [`Head`] and what that announces, the pixels of a picture
//! or the bytes of a cleaned font, and ends.
//! `kyubi_core::decoding::PROTOCOL` counts the versions.
//!
//! What kyubi reads here a hostile process wrote. It reads fixed sizes, and
//! nothing more before the core has said how much may follow.

use std::io::{self, Read, Write};
use std::time::Duration;

use image::RgbaImage;
use kyubi_core::decoding::{Bound, MOST_CLEAN_BYTES, PROTOCOL, ProcessReport, Request};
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

/// What a file is handed over for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// The picture in it, bound by a side.
    Picture(Kind, u32),
    /// The font of a theme in it, cleaned and called
    /// `kyubi_fonts::family` of this number (D1005).
    Font(u32),
}

impl Wanted {
    /// The core's bound for the answer.
    #[must_use]
    pub const fn bound(self) -> Bound {
        match self {
            Self::Picture(kind, side) => kind.bound(side),
            Self::Font(_) => Bound::File(MOST_CLEAN_BYTES),
        }
    }

    /// How long it may take, from being handed over to the last byte of the
    /// answer. The largest fonts, with 65,535 glyphs, take about a second.
    #[must_use]
    pub const fn limit(self) -> Duration {
        match self {
            Self::Picture(kind, _) => kind.limit(),
            Self::Font(_) => Duration::from_secs(8),
        }
    }

    const fn to_parts(self) -> (u8, u32) {
        match self {
            Self::Picture(kind, side) => (kind.to_byte(), side),
            Self::Font(number) => (FONT, number),
        }
    }

    fn of_parts(byte: u8, number: u32) -> Option<Self> {
        if byte == FONT {
            return Some(Self::Font(number));
        }
        Kind::of_byte(byte).map(|kind| Self::Picture(kind, number))
    }
}

/// The byte that asks for a font, beside those of [`Kind`].
const FONT: u8 = 4;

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
    /// What kyubi wants of the file.
    pub wanted: Wanted,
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
        let (kind, number) = self.wanted.to_parts();
        head.push(kind);
        head.extend_from_slice(&number.to_le_bytes());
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
        let number = u32::from_le_bytes(array(from)?);
        Ok(Self {
            wanted: Wanted::of_parts(kind, number).ok_or(io::ErrorKind::InvalidData)?,
            bytes: u64::from_le_bytes(array(from)?),
        })
    }
}

/// The status byte of a picture.
const PICTURE: u8 = 0;
/// The status byte of a file that is no picture kyubi shows, or no font it
/// can clean.
const REFUSED: u8 = 1;
/// The status byte of a cleaned font.
const FILE: u8 = 2;

/// The start of the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Head {
    /// The pixels of a picture of this width and height follow.
    Picture(u32, u32),
    /// A file of so many bytes follows.
    File(u64),
    /// Nothing follows: the file was refused.
    Refused,
}

impl Head {
    /// Sends it.
    ///
    /// # Errors
    ///
    /// When the pipe is closed.
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        let (status, size) = match self {
            Self::Picture(width, height) => (PICTURE, u64::from(width) | u64::from(height) << 32),
            Self::File(length) => (FILE, length),
            Self::Refused => (REFUSED, 0),
        };
        let mut head = Vec::with_capacity(9);
        head.push(status);
        head.extend_from_slice(&size.to_le_bytes());
        out.write_all(&head)
    }

    /// Reads it.
    ///
    /// # Errors
    ///
    /// When the pipe ends first, or the answer is neither a picture, a file
    /// nor a refusal.
    pub fn read(from: &mut impl Read) -> io::Result<Self> {
        let [status] = array(from)?;
        let low = u32::from_le_bytes(array(from)?);
        let high = u32::from_le_bytes(array(from)?);
        match (status, low, high) {
            (PICTURE, width, height) => Ok(Self::Picture(width, height)),
            (FILE, low, high) => Ok(Self::File(u64::from(low) | u64::from(high) << 32)),
            (REFUSED, 0, 0) => Ok(Self::Refused),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }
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
    RgbaImage::from_raw(width, height, read_exactly(from, bytes)?)
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

/// Reads a file of `length` bytes, if that length may answer `request`.
/// Makes no room for it before the core has agreed. It says nothing of what
/// the bytes are.
///
/// # Errors
///
/// As for [`read_pixels`].
pub fn read_file(from: &mut impl Read, request: &Request, length: u64) -> io::Result<Vec<u8>> {
    if !request.file_fits(length) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    read_exactly(from, length)
}

/// Reads `length` bytes, which the caller has judged.
///
/// # Errors
///
/// When there is no memory for them, or the pipe ends before the last one.
pub fn read_exactly(from: &mut impl Read, length: u64) -> io::Result<Vec<u8>> {
    let len = usize::try_from(length).map_err(|_too_long| io::ErrorKind::OutOfMemory)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(len)
        .map_err(|_none| io::ErrorKind::OutOfMemory)?;
    from.take(length).read_to_end(&mut bytes)?;
    if bytes.len() != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(bytes)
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

    use super::{Head, Hello, Kind, Question, Wanted};

    type Says = fn(&ProcessReport) -> bool;

    #[test]
    fn a_question_and_an_answer_are_read_as_they_were_written() {
        let pictures =
            [Kind::Avatar, Kind::Thumbnail, Kind::Preview].map(|kind| Wanted::Picture(kind, 640));
        for wanted in pictures.into_iter().chain([Wanted::Font(640)]) {
            let question = Question {
                wanted,
                bytes: 1 << 33,
            };
            let mut sent = Vec::new();
            question.write(&mut sent).expect("a Vec takes it");
            assert_eq!(Question::read(&mut &*sent).expect("whole"), question);
            Question::read(&mut &sent[..sent.len() - 1]).expect_err("cut short");
        }
        for head in [Head::Picture(3, 4), Head::File(1 << 33), Head::Refused] {
            let mut sent = Vec::new();
            head.write(&mut sent).expect("a Vec takes it");
            assert_eq!(Head::read(&mut &*sent).expect("whole"), head);
        }
    }

    #[test]
    fn an_answer_of_no_known_sort_is_none() {
        let mut sent = Vec::new();
        Head::Refused.write(&mut sent).expect("a Vec takes it");
        let mut other = sent.clone();
        other[0] = 3;
        Head::read(&mut &*other).expect_err("no such answer");
        sent[1] = 1;
        Head::read(&mut &*sent).expect_err("nothing follows a refusal");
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
