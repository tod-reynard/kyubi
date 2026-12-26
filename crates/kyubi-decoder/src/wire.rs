// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The messages between kyubi and the decoding process (D850), in both
//! directions, all numbers little-endian.
//!
//! The process says what it is and what it could still reach ([`Hello`]),
//! once. After that kyubi sends a [`Question`] and the file's bytes, and the
//! process sends a [`Head`] and, for a picture, its pixels, and ends.
//! `kyubi_core::decoding::PROTOCOL` counts the versions.
//!
//! What kyubi reads here a hostile process wrote. It reads fixed sizes, and
//! no pixels before the core has said how many may follow.

use std::io::{self, Read, Write};
use std::time::Duration;

use image::RgbaImage;
use kyubi_core::decoding::{Bound, PROTOCOL, ProcessReport};
use kyubi_platform::Reach;

use crate::theme::{Palette, Rgb};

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
}

/// What a file is to be made into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// A picture, decoded and made no larger than asked.
    Picture(Kind),
    /// An SVG, drawn at the side asked for (D931) in the colours of a theme
    /// (D933).
    Drawing(Palette),
}

impl Wanted {
    const fn to_byte(self) -> u8 {
        match self {
            Self::Picture(Kind::Avatar) => 1,
            Self::Picture(Kind::Thumbnail) => 2,
            Self::Picture(Kind::Preview) => 3,
            Self::Drawing(_) => 4,
        }
    }

    /// Reads what `byte` stands for, with the colours that follow for a
    /// drawing.
    fn read(byte: u8, from: &mut impl Read) -> io::Result<Self> {
        Ok(match byte {
            1 => Self::Picture(Kind::Avatar),
            2 => Self::Picture(Kind::Thumbnail),
            3 => Self::Picture(Kind::Preview),
            4 => Self::Drawing(read_palette(from)?),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        })
    }
}

/// The colours of a palette, in the order they are sent in.
const fn colours(palette: &Palette) -> [Rgb; 9] {
    [
        palette.text,
        palette.canvas,
        palette.gray_text,
        palette.link,
        palette.accent,
        palette.accent_text,
        palette.button,
        palette.border,
        palette.mark,
    ]
}

fn read_palette(from: &mut impl Read) -> io::Result<Palette> {
    let [dark] = array(from)?;
    let mut next = || array(from);
    Ok(Palette {
        dark: dark != 0,
        text: next()?,
        canvas: next()?,
        gray_text: next()?,
        link: next()?,
        accent: next()?,
        accent_text: next()?,
        button: next()?,
        border: next()?,
        mark: next()?,
    })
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
    /// What the file is to be made into.
    pub wanted: Wanted,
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
        let mut head = Vec::with_capacity(41);
        head.push(self.wanted.to_byte());
        head.extend_from_slice(&self.side.to_le_bytes());
        head.extend_from_slice(&self.bytes.to_le_bytes());
        if let Wanted::Drawing(palette) = &self.wanted {
            head.push(u8::from(palette.dark));
            head.extend(colours(palette).as_flattened());
        }
        out.write_all(&head)
    }

    /// Reads it.
    ///
    /// # Errors
    ///
    /// When the pipe ends first, or nothing kyubi knows is wanted.
    pub fn read(from: &mut impl Read) -> io::Result<Self> {
        let [wanted] = array(from)?;
        let side = u32::from_le_bytes(array(from)?);
        let bytes = u64::from_le_bytes(array(from)?);
        Ok(Self {
            wanted: Wanted::read(wanted, from)?,
            side,
            bytes,
        })
    }
}

/// The status byte of a picture.
const PICTURE: u8 = 0;
/// The status byte of a file that is no picture kyubi shows.
const REFUSED: u8 = 1;

/// What the process says of the file of a drawing (D932, D933). Nothing holds
/// it to the truth, so it decides only how large the drawing is laid out within
/// kyubi's own bounds, and on which ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Says {
    /// The longer side of the size that the file gives itself, in logical
    /// pixels.
    pub own_side: u32,
    /// Whether it uses any colour of the theme's.
    pub follows_theme: bool,
    /// Whether it has text that was not drawn.
    pub missing_text: bool,
}

/// The start of the answer: the size of the picture whose pixels follow, or
/// none for a file that was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// The picture's width and height.
    pub size: Option<(u32, u32)>,
    /// Of a drawing, what its file says. Nothing for any other.
    pub says: Says,
}

impl Head {
    /// Sends it.
    ///
    /// # Errors
    ///
    /// When the pipe is closed.
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        let (status, (width, height)) = match self.size {
            Some(size) => (PICTURE, size),
            None => (REFUSED, (0, 0)),
        };
        let says = self.says;
        let mut head = Vec::with_capacity(14);
        head.push(status);
        head.extend_from_slice(&width.to_le_bytes());
        head.extend_from_slice(&height.to_le_bytes());
        head.extend_from_slice(&says.own_side.to_le_bytes());
        head.push(u8::from(says.follows_theme) | u8::from(says.missing_text) << 1);
        out.write_all(&head)
    }

    /// Reads it.
    ///
    /// # Errors
    ///
    /// When the pipe ends first, or the answer is neither a picture nor a
    /// refusal.
    pub fn read(from: &mut impl Read) -> io::Result<Self> {
        let [status] = array(from)?;
        let size = (
            u32::from_le_bytes(array(from)?),
            u32::from_le_bytes(array(from)?),
        );
        let own_side = u32::from_le_bytes(array(from)?);
        let [marks] = array(from)?;
        if marks > 3 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let says = Says {
            own_side,
            follows_theme: marks & 1 != 0,
            missing_text: marks & 2 != 0,
        };
        let size = match (status, size) {
            (PICTURE, size) => Some(size),
            (REFUSED, (0, 0)) => None,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        Ok(Self { size, says })
    }
}

/// Reads the pixels of a picture of `width` by `height`, where `bytes` is what
/// the request it answers says of that size: how many follow, or `None` where
/// the size does not fit. Makes no room for them before the core has agreed.
///
/// # Errors
///
/// When the size does not fit the question, there is no memory for it, or
/// the pipe ends before the last pixel.
pub fn read_pixels(
    from: &mut impl Read,
    bytes: Option<u64>,
    width: u32,
    height: u32,
) -> io::Result<RgbaImage> {
    let bytes = bytes.ok_or(io::ErrorKind::InvalidData)?;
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

    use super::{Head, Hello, Kind, Question, Says, Wanted};
    use crate::theme::Palette;

    type Tells = fn(&ProcessReport) -> bool;

    #[test]
    fn a_question_and_an_answer_are_read_as_they_were_written() {
        for wanted in [
            Wanted::Picture(Kind::Avatar),
            Wanted::Picture(Kind::Thumbnail),
            Wanted::Picture(Kind::Preview),
            Wanted::Drawing(Palette {
                dark: true,
                text: [1, 2, 3],
                canvas: [4, 5, 6],
                gray_text: [7, 8, 9],
                link: [10, 11, 12],
                accent: [13, 14, 15],
                accent_text: [16, 17, 18],
                button: [19, 20, 21],
                border: [22, 23, 24],
                mark: [25, 26, 27],
            }),
        ] {
            let question = Question {
                wanted,
                side: 640,
                bytes: 1 << 33,
            };
            let mut sent = Vec::new();
            question.write(&mut sent).expect("a Vec takes it");
            assert_eq!(Question::read(&mut &*sent).expect("whole"), question);
            Question::read(&mut &sent[..sent.len() - 1]).expect_err("cut short");
        }
        let says = |own_side, follows_theme, missing_text| Says {
            own_side,
            follows_theme,
            missing_text,
        };
        for (size, says) in [
            (Some((3, 4)), Says::default()),
            (Some((3, 4)), says(5, true, false)),
            (Some((3, 4)), says(u32::MAX, false, true)),
            (None, Says::default()),
        ] {
            let head = Head { size, says };
            let mut sent = Vec::new();
            head.write(&mut sent).expect("a Vec takes it");
            assert_eq!(Head::read(&mut &*sent).expect("whole"), head);
        }
    }

    #[test]
    fn an_answer_that_is_neither_picture_nor_refusal_is_none() {
        let mut sent = Vec::new();
        Head {
            size: None,
            says: Says::default(),
        }
        .write(&mut sent)
        .expect("a Vec takes it");
        let mut other = sent.clone();
        other[0] = 2;
        Head::read(&mut &*other).expect_err("no such answer");
        let mut marked = sent.clone();
        marked[13] = 4;
        Head::read(&mut &*marked).expect_err("no such mark");
        sent[1] = 1;
        Head::read(&mut &*sent).expect_err("a refusal has no size");
    }

    /// Each thing a process can reach reaches the core as itself, and what
    /// kyubi doesn't know as all of them.
    #[test]
    fn the_report_says_what_the_process_reached() {
        let none = Reach::default();
        let each: [(Reach, Tells); 6] = [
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
