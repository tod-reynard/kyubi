// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a HEIC or AVIF file says of its main picture, read apart from FFmpeg
//! and written anew for it (D856).
//!
//! FFmpeg passes over what it doesn't know, and looks for some boxes wherever
//! they stand, so it may draw what a file covers, cuts away or never shows. So
//! this reads the items, what is done to each and how they belong together
//! (ISO/IEC 14496-12, section 8.11, and ISO/IEC 23008-12, sections 6 and 9.3),
//! and the core says whether the program draws such a file as it is meant
//! ([`still_shape`]). FFmpeg gets a new file with the main picture, its tiles
//! and its map of what can be seen through, and nothing else of the old one.
//! What can't be read is refused. Only the confined process calls this.

use std::collections::BTreeMap;

use kyubi_core::stills::{self, ItemKind, Link, LinkKind, Shape, Step, StepKind, still_shape};

/// More items than a photo of 48 megapixels has. FFmpeg gets no more streams.
const MOST_ITEMS: usize = 1024;
/// And how many references.
const MOST_LINKS: usize = 1024;

/// How the main picture of a file is to be drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meant {
    /// Whether an item says how much of it can be seen through.
    pub see_through: bool,
    /// Whether its edges are cut off.
    pub cut: bool,
}

/// How the main picture of `file` is to be drawn, and a file that holds it and
/// nothing more, or none where the program would show something else.
#[must_use]
pub fn rewritten(file: &[u8]) -> Option<(Meant, Vec<u8>)> {
    // Some programs write a tail that is no box, after everything else.
    let mut metas = fitting(file).filter(|(name, _)| name == b"meta");
    let (_, meta) = metas.next()?;
    if metas.next().is_some() {
        return None;
    }
    let meta = Full::of(meta)?;
    let mut said = Full::of(sole(meta.data, *b"pitm").ok()??)?;
    let main = said.data.id(said.version != 0)?;
    let (mut items, names) = items(sole(meta.data, *b"iinf").ok()??)?;
    let (properties, kept) = properties(&mut items, sole(meta.data, *b"iprp").ok()??)?;
    let links = match sole(meta.data, *b"iref").ok()? {
        Some(said) => links(said)?,
        None => Vec::new(),
    };
    let see_through = still_shape(&items, &links, main)? == Shape::SeeThrough;
    let cut = items
        .iter()
        .filter(|item| item.id == main)
        .any(|item| item.steps.iter().any(|step| step.kind == StepKind::Cut));

    // What the main picture needs: its map, and the tiles of both.
    let is_map = |id: u32| items.iter().any(|item| item.id == id && item.see_through);
    let map = links
        .iter()
        .filter(|link| link.kind == LinkKind::Beside && link.to.contains(&main))
        .map(|link| link.from)
        .find(|from| is_map(*from));
    let whole: Vec<u32> = [Some(main), map].into_iter().flatten().collect();
    // A coded picture is made of nothing, whatever the file says.
    let is_tiled = |id: u32| {
        let is_it = |item: &stills::Item| item.id == id && item.kind == ItemKind::Tiles;
        items.iter().any(is_it)
    };
    let made_of = |id: u32| {
        links
            .iter()
            .filter(|_| is_tiled(id))
            .find(|link| link.kind == LinkKind::MadeOf && link.from == id)
            .map(|link| link.to.as_slice())
    };
    let is_needed = |id: &u32| {
        let is_tile = |of: &u32| made_of(*of).is_some_and(|tiles| tiles.contains(id));
        whole.contains(id) || whole.iter().any(is_tile)
    };

    let idat = sole(meta.data, *b"idat").ok()?.unwrap_or_default();
    let places = places(sole(meta.data, *b"iloc").ok()??)?;
    let mut new = New::default();
    for ((item, name), kept) in items.iter().zip(names).zip(kept) {
        if !is_needed(&item.id) {
            continue;
        }
        let mut at = places.iter().filter(|place| place.id == item.id);
        let (place, None) = (at.next()?, at.next()) else {
            return None;
        };
        let bytes = new.bytes(place, if place.in_idat { idat } else { file }, file.len())?;
        let mut kept = kept
            .into_iter()
            .map(|at| new.property(at, *properties.get(usize::from(at) - 1)?))
            .collect::<Option<Vec<_>>>()?;
        if item.see_through {
            kept.push(new.property(0, (*b"auxC", MAP))?);
        }
        new.items.push(Entry {
            id: item.id,
            name,
            kept,
            bytes,
        });
    }
    for id in &whole {
        if let Some(tiles) = made_of(*id) {
            new.link(*b"dimg", *id, tiles)?;
        }
    }
    if let Some(map) = map {
        new.link(*b"auxl", map, &[main])?;
    }
    Some((Meant { see_through, cut }, new.file(main)?))
}

/// Reads numbers off the beginning.
trait Numbers {
    fn cut(&mut self, len: usize) -> Option<&[u8]>;

    fn u8(&mut self) -> Option<u8> {
        self.cut(1).map(|b| b[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.cut(2)?.try_into().ok().map(u16::from_be_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.cut(4)?.try_into().ok().map(u32::from_be_bytes)
    }

    /// A number of 0, 4 or 8 bytes.
    fn sized(&mut self, size: u8) -> Option<u64> {
        match size {
            0 => Some(0),
            4 => self.u32().map(u64::from),
            8 => Some(u64::from_be_bytes(self.cut(8)?.try_into().ok()?)),
            _ => None,
        }
    }

    /// An item's number, which is `long` in later versions of a box.
    fn id(&mut self, long: bool) -> Option<u32> {
        if long {
            self.u32()
        } else {
            self.u16().map(u32::from)
        }
    }
}

impl Numbers for &[u8] {
    fn cut(&mut self, len: usize) -> Option<&[u8]> {
        let (first, rest) = self.split_at_checked(len)?;
        *self = rest;
        Some(first)
    }
}

/// What a box holds that has a version.
struct Full<'a> {
    version: u8,
    flags: u8,
    data: &'a [u8],
}

impl<'a> Full<'a> {
    fn of(data: &'a [u8]) -> Option<Self> {
        let (head, data) = data.split_first_chunk::<4>()?;
        Some(Self {
            version: head[0],
            flags: head[3],
            data,
        })
    }
}

/// The name of a box and what it holds.
type Named<'a> = ([u8; 4], &'a [u8]);

/// The box at the beginning of `data`, and what follows it.
fn first_box(data: &[u8]) -> Option<(Named<'_>, &[u8])> {
    let (size, rest) = data.split_first_chunk::<4>()?;
    let (name, rest) = rest.split_first_chunk::<4>()?;
    let (head, len) = match u32::from_be_bytes(*size) {
        0 => (8, data.len()),
        1 => {
            let long = u64::from_be_bytes(*rest.first_chunk::<8>()?);
            (16, usize::try_from(long).ok()?)
        }
        len => (8, usize::try_from(len).ok()?),
    };
    Some(((*name, data.get(head..len)?), &data[len..]))
}

/// The boxes in `data` as far as they fit.
fn fitting(mut data: &[u8]) -> impl Iterator<Item = Named<'_>> {
    std::iter::from_fn(move || {
        let (found, rest) = first_box(data)?;
        data = rest;
        Some(found)
    })
}

/// The boxes in `data`, each with its name, or none where one doesn't fit.
fn boxes(mut data: &[u8]) -> Option<Vec<Named<'_>>> {
    let mut found = Vec::new();
    while !data.is_empty() {
        let (one, rest) = first_box(data)?;
        data = rest;
        found.push(one);
    }
    Some(found)
}

/// A box that doesn't fit, or two where one belongs.
struct Unread;

/// The box called `name` in `data`, where there is one.
fn sole(data: &[u8], name: [u8; 4]) -> Result<Option<&[u8]>, Unread> {
    let mut found = None;
    for (called, data) in boxes(data).ok_or(Unread)? {
        if called == name && found.replace(data).is_some() {
            return Err(Unread);
        }
    }
    Ok(found)
}

/// The items and what each is, with nothing yet of what is done to them, and
/// the names of what they are.
fn items(said: &[u8]) -> Option<(Vec<stills::Item>, Vec<[u8; 4]>)> {
    let mut said = Full::of(said)?;
    let _count = said.data.id(said.version != 0)?;
    let (mut items, mut names) = (Vec::new(), Vec::new());
    for (name, data) in boxes(said.data)? {
        let mut said = Full::of(data)?;
        if name != *b"infe" || !matches!(said.version, 2 | 3) || items.len() == MOST_ITEMS {
            return None;
        }
        let id = said.data.id(said.version == 3)?;
        let is_protected = said.data.u16()? != 0;
        let name = said.data.cut(4)?.try_into().ok()?;
        let kind = match &name {
            _ if is_protected => ItemKind::Other,
            b"hvc1" | b"av01" => ItemKind::Coded,
            b"grid" => ItemKind::Tiles,
            _ => ItemKind::Other,
        };
        items.push(stills::Item {
            id,
            kind,
            measured: false,
            steps: Vec::new(),
            see_through: false,
        });
        names.push(name);
    }
    Some((items, names))
}

/// Puts down what is done to each item. Gives the properties of the file and,
/// for each item, the places of those that its new file has too, from 1.
fn properties<'a>(
    items: &mut [stills::Item],
    said: &'a [u8],
) -> Option<(Vec<Named<'a>>, Vec<Vec<u16>>)> {
    let properties = boxes(sole(said, *b"ipco").ok()??)?;
    let mut kept = vec![Vec::new(); items.len()];
    let mut told = Vec::new();
    for (name, data) in boxes(said)? {
        if name != *b"ipma" {
            continue;
        }
        let Full {
            version,
            flags,
            mut data,
        } = Full::of(data)?;
        for _ in 0..data.u32()? {
            let id = data.id(version != 0)?;
            if told.contains(&id) || told.len() == MOST_ITEMS {
                return None;
            }
            told.push(id);
            let mut item = items
                .iter_mut()
                .zip(&mut kept)
                .find(|(item, _)| item.id == id);
            for _ in 0..data.u8()? {
                let (is_needed, at) = if flags & 1 == 0 {
                    let said = data.u8()?;
                    (said & 0x80 != 0, u16::from(said & 0x7f))
                } else {
                    let said = data.u16()?;
                    (said & 0x8000 != 0, said & 0x7fff)
                };
                // Zero stands for no property.
                let Some(place) = at.checked_sub(1) else {
                    continue;
                };
                let property = *properties.get(usize::from(place))?;
                if let Some((item, kept)) = &mut item
                    && say(item, property, is_needed, at)
                {
                    kept.push(at);
                }
            }
        }
    }
    Some((properties, kept))
}

/// Puts down one property of `item`. Returns whether the new file has it too.
fn say(item: &mut stills::Item, (name, data): Named<'_>, is_needed: bool, at: u16) -> bool {
    let kind = match &name {
        b"ispe" if !item.measured && item.steps.is_empty() => {
            item.measured = true;
            return true;
        }
        b"auxC" => {
            item.see_through |= is_see_through(data);
            return false;
        }
        b"clap" => StepKind::Cut,
        b"irot" => StepKind::Turn,
        b"imir" => StepKind::Mirror,
        // What the decoder is set up with, and the colours.
        b"hvcC" | b"av1C" | b"colr" => return true,
        // What is only told.
        b"pixi" | b"pasp" => return false,
        // One that a program has to know, and a size that is given late or a
        // second time.
        _ if is_needed || name == *b"ispe" => StepKind::Unknown,
        _ => return false,
    };
    let property = u32::from(at);
    item.steps.push(Step { kind, property });
    true
}

/// The name of a map of how much can be seen through, by MPEG-B, and those of
/// HEVC and H.264 before it.
const SEE_THROUGH: [&[u8]; 3] = [
    b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha",
    b"urn:mpeg:hevc:2015:auxid:1",
    b"urn:mpeg:avc:2015:auxid:1",
];

/// Whether an item beside another says how much of that can be seen through.
fn is_see_through(data: &[u8]) -> bool {
    let name = data.get(4..).unwrap_or_default();
    let name = name.split(|byte| *byte == 0).next().unwrap_or_default();
    SEE_THROUGH.contains(&name)
}

/// How the items belong together.
fn links(said: &[u8]) -> Option<Vec<Link>> {
    let said = Full::of(said)?;
    let is_long = said.version != 0;
    let mut links = Vec::new();
    for (name, mut data) in boxes(said.data)? {
        let kind = match &name {
            b"dimg" => LinkKind::MadeOf,
            b"auxl" => LinkKind::Beside,
            b"prem" => LinkKind::Multiplied,
            // A small copy, a text about it and the like.
            _ => continue,
        };
        let from = data.id(is_long)?;
        let count = data.u16()?;
        let to = (0..count)
            .map(|_| data.id(is_long))
            .collect::<Option<_>>()?;
        if links.len() == MOST_LINKS {
            return None;
        }
        links.push(Link { kind, from, to });
    }
    Some(links)
}

/// Where an item's bytes are.
struct Place {
    id: u32,
    /// Whether they are in the box `idat`, not anywhere in the file.
    in_idat: bool,
    /// Each part's begin and length.
    parts: Vec<(usize, usize)>,
}

/// Where the bytes of the items are. One whose bytes are elsewhere has no
/// place.
fn places(said: &[u8]) -> Option<Vec<Place>> {
    let Full {
        version, mut data, ..
    } = Full::of(said)?;
    let [begins, lengths] = halves(data.u8()?);
    let [bases, indices] = halves(data.u8()?);
    let count = data.id(version == 2)?;
    if version > 2 || usize::try_from(count).ok()? > MOST_ITEMS {
        return None;
    }
    let mut places = Vec::new();
    for _ in 0..count {
        let id = data.id(version == 2)?;
        let way = if version == 0 { 0 } else { data.u16()? & 0xf };
        let is_in_this_file = data.u16()? == 0;
        let base = data.sized(bases)?;
        let mut parts = Vec::new();
        for _ in 0..data.u16()? {
            if version > 0 {
                let _index = data.sized(indices)?;
            }
            let begin = base.checked_add(data.sized(begins)?)?;
            let len = data.sized(lengths)?;
            parts.push((usize::try_from(begin).ok()?, usize::try_from(len).ok()?));
        }
        if is_in_this_file && way < 2 {
            places.push(Place {
                id,
                in_idat: way == 1,
                parts,
            });
        }
    }
    Some(places)
}

const fn halves(byte: u8) -> [u8; 2] {
    [byte >> 4, byte & 0xf]
}

/// What stands in `auxC` of the new file: no version, no flags, the name.
const MAP: &[u8] = b"\0\0\0\0urn:mpeg:mpegB:cicp:systems:auxiliary:alpha\0";

/// An item of the new file. Its new number is its place, from 1.
struct Entry {
    /// Its number in the old one.
    id: u32,
    name: [u8; 4],
    /// The places of its properties, from 1.
    kept: Vec<u16>,
    /// Where its bytes begin in [`New::data`], and how many there are.
    bytes: (usize, usize),
}

/// The new file.
#[derive(Default)]
struct New<'a> {
    items: Vec<Entry>,
    properties: Vec<Named<'a>>,
    /// Where each property is now, by where it was.
    moved: BTreeMap<u16, u16>,
    links: Vec<u8>,
    data: Vec<u8>,
    /// Where bytes of the old file are now: equal tiles may share theirs.
    copied: BTreeMap<(bool, usize, usize), usize>,
}

impl<'a> New<'a> {
    /// Copies the bytes of an item, no more of all together than `most`.
    fn bytes(&mut self, place: &Place, from: &[u8], most: usize) -> Option<(usize, usize)> {
        let part = |&(begin, len): &(usize, usize)| {
            let rest = from.get(begin..)?;
            // A length of 0 stands for everything there is.
            if len == 0 {
                Some(rest)
            } else {
                rest.get(..len)
            }
        };
        let parts = place.parts.iter().map(part).collect::<Option<Vec<_>>>()?;
        let len = parts
            .iter()
            .try_fold(0_usize, |sum, part| sum.checked_add(part.len()))?;
        // One without bytes is none, and its length would stand for all.
        if len == 0 {
            return None;
        }
        let known = match place.parts[..] {
            [(begin, _)] => Some((place.in_idat, begin, len)),
            _ => None,
        };
        if let Some(at) = known.and_then(|known| self.copied.get(&known)) {
            return Some((*at, len));
        }
        let at = self.data.len();
        if at.checked_add(len)? > most {
            return None;
        }
        self.data.extend(parts.concat());
        if let Some(known) = known {
            self.copied.insert(known, at);
        }
        Some((at, len))
    }

    /// The new place of the property that was at `at`.
    fn property(&mut self, at: u16, property: Named<'a>) -> Option<u16> {
        if let Some(new) = self.moved.get(&at) {
            return Some(*new);
        }
        self.properties.push(property);
        let new = u16::try_from(self.properties.len()).ok()?;
        self.moved.insert(at, new);
        Some(new)
    }

    /// The new number of the item that had `id`.
    fn number(&self, id: u32) -> Option<u16> {
        let at = self.items.iter().position(|item| item.id == id)?;
        u16::try_from(at + 1).ok()
    }

    fn link(&mut self, name: [u8; 4], from: u32, to: &[u32]) -> Option<()> {
        let mut data = self.number(from)?.to_be_bytes().to_vec();
        data.extend(u16::try_from(to.len()).ok()?.to_be_bytes());
        for id in to {
            data.extend(self.number(*id)?.to_be_bytes());
        }
        self.links.extend(boxed(name, &data)?);
        Some(())
    }

    /// The file, whose main picture is the one that had the number `main`.
    fn file(&self, main: u32) -> Option<Vec<u8>> {
        let count = u16::try_from(self.items.len()).ok()?;
        let mut info = count.to_be_bytes().to_vec();
        let mut told = u32::from(count).to_be_bytes().to_vec();
        for (item, number) in self.items.iter().zip(1_u16..) {
            let number = number.to_be_bytes();
            let entry = [&[2, 0, 0, 0], &number[..], &[0, 0], &item.name, &[0]].concat();
            info.extend(boxed(*b"infe", &entry)?);
            told.extend(number);
            told.push(u8::try_from(item.kept.len()).ok()?);
            // The highest bit says that a program has to know it.
            told.extend(item.kept.iter().flat_map(|at| (at | 0x8000).to_be_bytes()));
        }
        let mut properties = Vec::new();
        for (name, data) in &self.properties {
            properties.extend(boxed(*name, data)?);
        }
        let told = boxed(*b"ipma", &[&[0, 0, 0, 1], &told[..]].concat())?;
        let properties = [boxed(*b"ipco", &properties)?, told].concat();
        let mut said = [
            boxed(*b"hdlr", &[&[0; 8], &b"pict"[..], &[0; 13]].concat())?,
            full(*b"pitm", &self.number(main)?.to_be_bytes())?,
            full(*b"iinf", &info)?,
            boxed(*b"iprp", &properties)?,
        ]
        .concat();
        if !self.links.is_empty() {
            said.extend(full(*b"iref", &self.links)?);
        }
        let head = boxed(*b"ftyp", b"mif1\0\0\0\0mif1heicavif")?;
        // The places don't change how long they are written.
        let before = |data_at| {
            let places = self.places(data_at)?;
            let meta = full(*b"meta", &[&said[..], &places].concat())?;
            Some([&head[..], &meta].concat())
        };
        let data_at = before(0)?.len().checked_add(8)?;
        let mut file = before(data_at)?;
        file.extend(boxed(*b"mdat", &self.data)?);
        Some(file)
    }

    /// Where each item's bytes are, if [`New::data`] begins at `data_at`.
    fn places(&self, data_at: usize) -> Option<Vec<u8>> {
        // Four bytes for a begin and for a length, none for a base.
        let mut said = vec![0x44, 0];
        said.extend(u16::try_from(self.items.len()).ok()?.to_be_bytes());
        for (item, number) in self.items.iter().zip(1_u16..) {
            let (begin, len) = item.bytes;
            let begin = u32::try_from(begin.checked_add(data_at)?).ok()?;
            said.extend(number.to_be_bytes());
            said.extend([0, 0, 0, 1]);
            said.extend(begin.to_be_bytes());
            said.extend(u32::try_from(len).ok()?.to_be_bytes());
        }
        full(*b"iloc", &said)
    }
}

/// A box called `name` that holds `data`.
fn boxed(name: [u8; 4], data: &[u8]) -> Option<Vec<u8>> {
    let len = u32::try_from(data.len().checked_add(8)?).ok()?;
    Some([&len.to_be_bytes(), &name[..], data].concat())
}

/// The same of version 0 without flags.
fn full(name: [u8; 4], data: &[u8]) -> Option<Vec<u8>> {
    boxed(name, &[&[0; 4], data].concat())
}
