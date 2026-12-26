// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The icons a theme brings: `icons/<name>.svg` beside its file (D887).
//!
//! A theme can come from a stranger, and the library that draws SVG opens
//! files an SVG names, and crashes or hangs on some small ones (D930). So an
//! icon is never handed on as it was written. This module reads the few
//! shapes and attributes an icon needs, with bounds on every number, and
//! writes an icon of its own from them. A file with anything else is
//! refused whole, since an icon with a part missing would mislead.

use std::fmt::Write as _;
use std::path::Path;

use roxmltree::{Document, Node};

/// The directory of a theme's icons.
pub(super) const ICONS_DIR: &str = "icons";
/// The most icons of a theme that are read.
const MAX_ICONS: usize = 256;
/// The most bytes of an icon's file.
const MAX_BYTES: u64 = 16 * 1024;
/// The most shapes and groups of an icon.
const MAX_SHAPES: usize = 64;
/// The most numbers in an icon's shapes.
const MAX_NUMBERS: usize = 4000;
/// The largest number in an icon, either side of zero.
const MAX_NUMBER: f32 = 4096.;
/// What stands on both sides of a line's thickness in [`ThemeIcon`].
const THICKNESS: char = '@';

/// An icon of a theme, written by Kyubi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeIcon(String);

impl ThemeIcon {
    /// The icon as SVG, its lines `percent` as thick as the theme has them.
    #[must_use]
    pub fn svg(&self, percent: u32) -> String {
        let percent = f32::from(u16::try_from(percent).unwrap_or(u16::MAX));
        let mut svg = String::with_capacity(self.0.len());
        for (at, part) in self.0.split(THICKNESS).enumerate() {
            match part.parse::<f32>() {
                Ok(width) if at % 2 == 1 => {
                    // Writing into a String never fails.
                    let _written = write!(svg, "{}", width * percent / 100.);
                }
                _ => svg.push_str(part),
            }
        }
        svg
    }
}

/// What reading a theme's icons gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeIcons {
    /// Each icon by its name, which is its file's without `.svg`.
    pub icons: Vec<(String, ThemeIcon)>,
    /// What is wrong with a file, each with the file's name.
    pub mistakes: Vec<String>,
}

/// The icons beside the theme file in `dir`, by name.
pub(super) fn read_icons(dir: &Path) -> ThemeIcons {
    let mut read = ThemeIcons::default();
    let Ok(entries) = std::fs::read_dir(dir.join(ICONS_DIR)) else {
        return read;
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|file| file.strip_suffix(".svg").map(str::to_owned))
        .filter(|name| valid_name(name))
        .collect();
    names.sort_unstable();
    names.truncate(MAX_ICONS);
    for name in names {
        let path = dir.join(ICONS_DIR).join(format!("{name}.svg"));
        match read_text(&path).and_then(|text| read_icon(&text)) {
            Ok(icon) => read.icons.push((name, icon)),
            Err(why) => read.mistakes.push(format!("icons/{name}.svg: {why}")),
        }
    }
    read
}

/// Whether `name` can name an icon: up to 32 of `a-z`, `0-9` and `-`.
fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn read_text(path: &Path) -> Result<String, String> {
    use std::io::Read as _;
    let mut text = String::new();
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_string(&mut text));
    match read {
        Err(_) => Err("the file cannot be read".to_owned()),
        Ok(n) if u64::try_from(n).is_ok_and(|n| n > MAX_BYTES) => {
            Err("the file is larger than 16 KiB".to_owned())
        }
        Ok(_) => Ok(text),
    }
}

/// Reads an icon and writes it anew.
///
/// # Errors
///
/// It is not SVG, or has something an icon may not have; the text says what.
pub fn read_icon(text: &str) -> Result<ThemeIcon, String> {
    // Without a DTD there are no entities to grow.
    let document = Document::parse(text).map_err(|_text| "it is not SVG".to_owned())?;
    let root = document.root_element();
    if root.tag_name().name() != "svg" {
        return Err("it is not SVG".to_owned());
    }
    let mut writer = Writer {
        svg: String::from("<svg xmlns=\"http://www.w3.org/2000/svg\""),
        shapes: 0,
        numbers: 0,
    };
    let view = root
        .attribute("viewBox")
        .ok_or("it has no viewBox")
        .map(numbers)?
        .filter(|view| view.len() == 4 && view.iter().skip(2).all(|side| *side >= 1.))
        .ok_or("its viewBox is not four numbers")?;
    writer.numbers("viewBox", &view);
    writer.paint(&root)?;
    writer.svg.push('>');
    writer.children(&root, 0)?;
    writer.svg.push_str("</svg>");
    if writer.numbers > MAX_NUMBERS {
        return Err(format!("it has more than {MAX_NUMBERS} numbers"));
    }
    Ok(ThemeIcon(writer.svg))
}

struct Writer {
    svg: String,
    shapes: usize,
    numbers: usize,
}

impl Writer {
    fn attribute(&mut self, name: &str, value: &str) {
        // Writing into a String never fails.
        let _written = write!(self.svg, " {name}=\"{value}\"");
    }

    fn numbers(&mut self, name: &str, numbers: &[f32]) {
        self.numbers += numbers.len();
        let text: Vec<String> = numbers.iter().map(ToString::to_string).collect();
        self.attribute(name, &text.join(" "));
    }

    /// How a shape or a group is painted. An icon has one colour, the
    /// text's, so every paint but `none` is it.
    fn paint(&mut self, node: &Node<'_, '_>) -> Result<(), String> {
        for attribute in node.attributes() {
            let (name, value) = (attribute.name(), attribute.value());
            match name {
                "fill" | "stroke" => {
                    let paint = if value == "none" {
                        value
                    } else {
                        "currentColor"
                    };
                    self.attribute(name, paint);
                }
                "stroke-width" => {
                    let width = one(value).filter(|w| *w >= 0.).ok_or_else(|| wrong(name))?;
                    self.attribute(name, &format!("{THICKNESS}{width}{THICKNESS}"));
                }
                "opacity" | "fill-opacity" | "stroke-opacity" => {
                    let share = one(value)
                        .filter(|share| (0.0..=1.).contains(share))
                        .ok_or_else(|| wrong(name))?;
                    self.numbers(name, &[share]);
                }
                "stroke-miterlimit" => {
                    let limit = one(value).filter(|l| *l >= 1.).ok_or_else(|| wrong(name))?;
                    self.numbers(name, &[limit]);
                }
                "stroke-linecap" | "stroke-linejoin" | "fill-rule" => {
                    let known = [
                        "butt", "round", "square", "miter", "bevel", "nonzero", "evenodd",
                    ];
                    let known = known.contains(&value).then_some(value);
                    self.attribute(name, known.ok_or_else(|| wrong(name))?);
                }
                // These draw nothing.
                "class" | "id" | "width" | "height" | "viewBox" | "version" | "role" | "x"
                | "y" | "d" | "points" | "cx" | "cy" | "r" | "rx" | "ry" | "x1" | "y1" | "x2"
                | "y2" | "space" => {}
                _ if name.starts_with("data-") || name.starts_with("aria-") => {}
                _ => return Err(format!("an icon has no {}", super::quoted(name))),
            }
        }
        Ok(())
    }

    fn children(&mut self, parent: &Node<'_, '_>, depth: usize) -> Result<(), String> {
        for node in parent.children().filter(Node::is_element) {
            self.shapes += 1;
            if self.shapes > MAX_SHAPES || depth > 4 {
                return Err(format!("it has more than {MAX_SHAPES} shapes"));
            }
            let tag = node.tag_name().name();
            let sizes: &[&str] = match tag {
                "title" | "desc" => continue,
                "g" | "path" | "polyline" | "polygon" => &[],
                "line" => &["x1", "y1", "x2", "y2"],
                "circle" => &["cx", "cy", "r"],
                "ellipse" => &["cx", "cy", "rx", "ry"],
                "rect" => &["x", "y", "width", "height", "rx", "ry"],
                _ => return Err(format!("an icon has no {}", super::quoted(tag))),
            };
            self.svg.push('<');
            self.svg.push_str(tag);
            for size in sizes {
                if let Some(value) = node.attribute(*size) {
                    self.numbers(size, &[one(value).ok_or_else(|| wrong(size))?]);
                }
            }
            if tag == "path" {
                let path = node.attribute("d").and_then(steps);
                let (path, count) = path.ok_or_else(|| wrong("d"))?;
                self.numbers += count;
                self.attribute("d", &path);
            }
            if tag.starts_with("poly") {
                let points = node.attribute("points").and_then(numbers);
                self.numbers("points", &points.ok_or_else(|| wrong("points"))?);
            }
            self.paint(&node)?;
            self.svg.push('>');
            if tag == "g" {
                self.children(&node, depth + 1)?;
            }
            // Writing into a String never fails.
            let _written = write!(self.svg, "</{tag}>");
        }
        Ok(())
    }
}

fn wrong(name: &str) -> String {
    format!("its {name} has a value that an icon cannot have")
}

/// One number.
fn one(text: &str) -> Option<f32> {
    match numbers(text)?.as_slice() {
        [number] => Some(*number),
        _ => None,
    }
}

/// The numbers of a list, or None where it has anything else, an exponent
/// among them.
fn numbers(text: &str) -> Option<Vec<f32>> {
    let mut numbers = Vec::new();
    let mut rest = text.trim_start_matches(between);
    while !rest.is_empty() {
        let (number, after) = number(rest)?;
        numbers.push(number);
        rest = after.trim_start_matches(between);
    }
    Some(numbers)
}

/// What stands between two numbers.
fn between(c: char) -> bool {
    c == ',' || c.is_ascii_whitespace()
}

/// The number at the front of `text`, and what comes after it. As in SVG,
/// `-1-2` is two numbers and so is `.5.5`.
fn number(text: &str) -> Option<(f32, &str)> {
    let mut end = 0;
    let mut point = false;
    for (at, c) in text.char_indices() {
        match c {
            '0'..='9' => {}
            '+' | '-' if at == 0 => {}
            '.' if !point => point = true,
            _ => break,
        }
        end = at + c.len_utf8();
    }
    let (number, rest) = text.split_at_checked(end)?;
    if number.len() > 16 {
        return None;
    }
    let number: f32 = number.parse().ok()?;
    (number.abs() <= MAX_NUMBER).then_some((number, rest))
}

/// A path's steps written anew, and how many numbers they hold.
fn steps(text: &str) -> Option<(String, usize)> {
    let mut path = String::with_capacity(text.len());
    let mut count = 0;
    let mut rest = text.trim_start_matches(between);
    // SVG's paths begin with a move.
    if !rest.starts_with(['M', 'm']) {
        return None;
    }
    while let Some(step) = rest.chars().next() {
        let takes = match step.to_ascii_uppercase() {
            'Z' => 0,
            'H' | 'V' => 1,
            'M' | 'L' | 'T' => 2,
            'S' | 'Q' => 4,
            'C' => 6,
            'A' => 7,
            _ => return None,
        };
        path.push(step);
        rest = rest.get(1..)?.trim_start_matches(between);
        let mut taken: usize = 0;
        while !rest.is_empty() && !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            // An arc's two flags are one digit each and may touch what follows.
            let flag = takes == 7 && matches!(taken % 7, 3 | 4);
            let (value, after) = if flag {
                let after = rest.strip_prefix(['0', '1'])?;
                (f32::from(u8::from(rest.starts_with('1'))), after)
            } else {
                number(rest)?
            };
            // Writing into a String never fails.
            let _written = write!(path, " {value}");
            taken += 1;
            rest = after.trim_start_matches(between);
        }
        let whole = match takes {
            0 => taken == 0,
            takes => taken > 0 && taken.is_multiple_of(takes),
        };
        if !whole {
            return None;
        }
        count += taken;
    }
    Some((path, count))
}
