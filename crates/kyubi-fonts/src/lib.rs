// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Making a font file that somebody else made safer for the system to read
//! ([plans/runtime-theming.md, Fonts from a theme](../../docs/plans/runtime-theming.md#fonts-from-a-theme),
//! D888).
//!
//! A theme can bring fonts, and the system (`DirectWrite`, Core Text, `FreeType`) reads them
//! inside kyubi's own process. [`clean`] gives what they get to read instead
//! of the file:
//!
//! - The OpenType Sanitizer (`fontsan`), which browsers use for the fonts of
//!   web pages, checks every table and writes it anew. What it doesn't know
//!   is left out, and so are pictures, colours and variations.
//! - The program that a font can carry to fit its outlines to pixels
//!   (hinting) is taken out, the shared part and that of each glyph.
//! - The names in the font go. It is called [`family`], so that a theme can't
//!   bring a font under the name of one that kyubi draws Matrix IDs in.
//!
//! The sanitizer is C++ and gets the file as it is. So only the locked-down
//! process `kyubi-decoder` may call it. A file can take that process over
//! and have it answer anything, so kyubi looks at the answer itself, with
//! [`is_clean`], before the system gets it (D1005).

#![forbid(unsafe_code)]

use fontsan::TableAction;
use write_fonts::from_obj::ToOwnedTable as _;
use write_fonts::read::tables::glyf::Glyph as Read;
use write_fonts::read::types::{NameId, Tag};
use write_fonts::read::{FontRef, ReadError, TableProvider as _};
use write_fonts::tables::glyf::{CompositeGlyph, GlyfLocaBuilder, Glyph, SimpleGlyph};
use write_fonts::tables::head::Head;
use write_fonts::tables::loca::LocaFormat;
use write_fonts::tables::maxp::Maxp;
use write_fonts::tables::name::{Name, NameRecord};
use write_fonts::tables::post::Post;
use write_fonts::{BuilderError, FontBuilder};

/// The most bytes of a font file that are looked at. The largest of one
/// style are those for Chinese, Japanese and Korean, near 20 MiB.
pub const MOST_FILE_BYTES: usize = 32 * 1024 * 1024;

/// The most bytes a cleaned font has. A compressed file (WOFF2) grows.
pub const MOST_CLEAN_BYTES: usize = 64 * 1024 * 1024;

/// The tables that stay. Not among them: the shared hinting programs
/// (`fpgm`, `prep`, `cvt `, `gasp`, `hdmx`, `VDMX`, `LTSH`), pictures and
/// colours (`CBDT`, `sbix`, `SVG `, `COLR` and more), variations, and what
/// only tells of the font's maker (`DSIG`, `meta`).
const KEPT: [&[u8; 4]; 18] = [
    b"CFF ", b"GDEF", b"GPOS", b"GSUB", b"OS/2", b"VORG", b"cmap", b"glyf", b"head", b"hhea",
    b"hmtx", b"kern", b"loca", b"maxp", b"name", b"post", b"vhea", b"vmtx",
];

/// What the cleaned font with `number` is called.
#[must_use]
pub fn family(number: u32) -> String {
    format!("Kyubi theme font {number}")
}

/// The font in `file` without what the system need not read, called
/// [`family`] of `number`; `None` where it is no font with outlines, or is
/// larger than kyubi takes.
///
/// It may panic on a file made to break it, and the sanitizer is C++: see
/// the crate's text on who may call it.
#[must_use]
pub fn clean(file: &[u8], number: u32) -> Option<Vec<u8>> {
    if file.len() > MOST_FILE_BYTES {
        return None;
    }
    let action = |tag: u32| {
        if KEPT.contains(&&tag.to_be_bytes()) {
            TableAction::Sanitize
        } else {
            TableAction::Drop
        }
    };
    let sane = fontsan::process(file, &action).ok()?;
    let clean = rebuilt(&sane, number).ok()?;
    (clean.len() <= MOST_CLEAN_BYTES).then_some(clean)
}

/// Whether `font` is one that [`clean`] could have given for `number`: it
/// has only the tables that are kept, its names are kyubi's, and each of its
/// glyphs can be read and has no program. All of it is read in safe Rust.
///
/// It says nothing of what the system makes of a table that kyubi doesn't
/// take apart, such as the shapes of `GSUB` or the outlines of `CFF `.
#[must_use]
pub fn is_clean(font: &[u8], number: u32) -> bool {
    font.len() <= MOST_CLEAN_BYTES
        && FontRef::new(font).is_ok_and(|font| looks_clean(&font, number).unwrap_or(false))
}

fn looks_clean(font: &FontRef<'_>, number: u32) -> Result<bool, Broken> {
    let tables = font.table_directory().table_records();
    let kept = |tag: Tag| KEPT.contains(&&tag.to_be_bytes());
    let named = write_fonts::dump_table(&names(font, number)?)?;
    let name = font.table_data(Tag::new(b"name"));
    if !tables.iter().all(|table| kept(table.tag()))
        || name.is_none_or(|name| name.as_bytes() != named)
    {
        return Ok(false);
    }
    if font.table_data(Tag::new(b"glyf")).is_none() {
        return Ok(font.table_data(Tag::new(b"CFF ")).is_some());
    }
    let (glyf, loca) = (font.glyf()?, font.loca(None)?);
    for id in 0..font.maxp()?.num_glyphs() {
        let program = match loca.get_glyf(id.into(), &glyf)? {
            None => 0,
            Some(Read::Simple(simple)) => simple.instructions().len(),
            Some(Read::Composite(composite)) => composite.instructions().map_or(0, <[u8]>::len),
        };
        if program > 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Why a sanitized font cannot be written anew.
enum Broken {
    Read,
    Written,
}

impl From<ReadError> for Broken {
    fn from(_: ReadError) -> Self {
        Self::Read
    }
}

impl From<BuilderError> for Broken {
    fn from(_: BuilderError) -> Self {
        Self::Written
    }
}

impl From<write_fonts::error::Error> for Broken {
    fn from(_: write_fonts::error::Error) -> Self {
        Self::Written
    }
}

fn rebuilt(sane: &[u8], number: u32) -> Result<Vec<u8>, Broken> {
    let font = FontRef::new(sane)?;
    let mut builder = FontBuilder::new();
    if font.table_data(Tag::new(b"glyf")).is_some() {
        without_programs(&font, &mut builder)?;
    } else if font.table_data(Tag::new(b"CFF ")).is_none() {
        // Nothing is left to draw.
        return Err(Broken::Read);
    }
    builder.add_table(&names(&font, number)?)?;
    // Without the names of the glyphs, which nothing reads on a screen.
    let mut post: Post = font.post()?.to_owned_table();
    post.version = write_fonts::read::types::Version16Dot16::VERSION_3_0;
    (post.num_glyphs, post.glyph_name_index, post.string_data) = (None, None, None);
    builder.add_table(&post)?;
    builder.copy_missing_tables(font);
    Ok(builder.build())
}

/// Adds the outlines of `font` without the programs that fit them to pixels.
fn without_programs(font: &FontRef<'_>, builder: &mut FontBuilder<'_>) -> Result<(), Broken> {
    let (glyf, loca) = (font.glyf()?, font.loca(None)?);
    let mut maxp: Maxp = font.maxp()?.to_owned_table();
    let mut glyphs = GlyfLocaBuilder::new();
    for id in 0..maxp.num_glyphs {
        let glyph = match loca.get_glyf(id.into(), &glyf)? {
            None => Glyph::Empty,
            Some(Read::Simple(simple)) => {
                let mut simple: SimpleGlyph = simple.to_owned_table();
                simple.instructions.clear();
                Glyph::Simple(simple)
            }
            Some(Read::Composite(composite)) => {
                let mut composite: CompositeGlyph = composite.to_owned_table();
                composite.set_instructions(&[]);
                Glyph::Composite(composite)
            }
        };
        glyphs.add_glyph(&glyph)?;
    }
    let (glyf, loca, format) = glyphs.build();
    let mut head: Head = font.head()?.to_owned_table();
    head.index_to_loc_format = match format {
        LocaFormat::Short => 0,
        LocaFormat::Long => 1,
    };
    // One zone and no room for anything that a program would use.
    maxp.max_zones = maxp.max_zones.map(|_| 1);
    for most in [
        &mut maxp.max_twilight_points,
        &mut maxp.max_storage,
        &mut maxp.max_function_defs,
        &mut maxp.max_instruction_defs,
        &mut maxp.max_stack_elements,
        &mut maxp.max_size_of_instructions,
    ] {
        *most = most.map(|_| 0);
    }
    builder.add_table(&glyf)?.add_table(&loca)?;
    builder.add_table(&head)?.add_table(&maxp)?;
    Ok(())
}

/// The names of the font with `number`: its family, and its style by the
/// weight and the slant it has.
fn names(font: &FontRef<'_>, number: u32) -> Result<Name, Broken> {
    let os2 = font.os2()?;
    let weight = os2.us_weight_class().clamp(1, 1000);
    let slant = os2.fs_selection().bits() & 1 != 0;
    let style = format!("{weight}{}", if slant { " Italic" } else { "" });
    let family = family(number);
    let whole = format!("{family} {style}");
    let postscript = whole.replace(' ', "-");
    let records = [
        (NameId::FAMILY_NAME, family.as_str()),
        (NameId::SUBFAMILY_NAME, &style),
        (NameId::UNIQUE_ID, &whole),
        (NameId::FULL_NAME, &whole),
        (NameId::VERSION_STRING, "Version 1.0"),
        (NameId::POSTSCRIPT_NAME, &postscript),
        (NameId::TYPOGRAPHIC_FAMILY_NAME, &family),
        (NameId::TYPOGRAPHIC_SUBFAMILY_NAME, &style),
    ];
    // Windows, Unicode, English (United States): what every system reads.
    let record =
        |(id, text): (NameId, &str)| NameRecord::new(3, 1, 0x409, id, text.to_owned().into());
    Ok(Name::new(records.map(record).into_iter().collect()))
}
