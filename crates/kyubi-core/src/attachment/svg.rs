// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! SVG files the user sends: what the cleaned file keeps, how large the picture
//! of one is, and which received file claims to be one.
//!
//! Component 232 of [verification.md](../../../../docs/verification.md),
//! properties SG-1 to SG-8, for D1375 and D1376 of
//! [architecture.md](../../../../docs/architecture.md#decision-records).
//!
//! `kyubi-media` parses the SVG, walks its tree and writes a new file that holds
//! only what is kept. It asks [`svg_element_kept`] of each element,
//! [`svg_attribute`] of each attribute of a kept element, and
//! [`svg_property_kept`] of each declaration of a `style` attribute or a style
//! sheet. Then it parses what it wrote and asks again: what would not be kept is
//! a finding (AT-6). [`svg_picture_side`] says how large the picture is that is
//! sent instead of the SVG, or beside it as its thumbnail.
//!
//! [`claims_drawing`] is about a file someone else sent as a file (D1376): it
//! says whether kyubi tries to draw it on its card.
//!
//! The lists are the names usvg 0.49.0 knows, which draws for kyubi
//! (`src/parser/svgtree/names.rs` there, and `is_presentation` in `mod.rs`
//! beside it, read 2027-01-01). Names are compared as they are written: XML and
//! usvg tell capitals from small letters.
use vstd::prelude::*;

#[cfg(verus_only)]
use crate::decoding::drawing::{
    lemma_drawing_type, lemma_ds7_types_in_values, spec_declares_drawing, spec_svg_at,
};
#[cfg(verus_only)]
use crate::text_file::{
    TextClaim, lemma_a_drawing_is_a_text, lemma_svg_name, spec_folded, spec_last_dot, spec_small,
    spec_text_claim,
};

verus! {

/// SG-1. The elements that are kept, by the name they have in SVG's namespace:
/// those that usvg 0.49 knows, and so all that kyubi draws, but for `style`. What a
/// style sheet says is written into the `style` of the elements it is about.
pub const SVG_ELEMENTS: [&str; 52] = [
    "a",
    "circle",
    "clipPath",
    "defs",
    "ellipse",
    "feBlend",
    "feColorMatrix",
    "feComponentTransfer",
    "feComposite",
    "feConvolveMatrix",
    "feDiffuseLighting",
    "feDisplacementMap",
    "feDistantLight",
    "feDropShadow",
    "feFlood",
    "feFuncA",
    "feFuncB",
    "feFuncG",
    "feFuncR",
    "feGaussianBlur",
    "feImage",
    "feMerge",
    "feMergeNode",
    "feMorphology",
    "feOffset",
    "fePointLight",
    "feSpecularLighting",
    "feSpotLight",
    "feTile",
    "feTurbulence",
    "filter",
    "g",
    "image",
    "line",
    "linearGradient",
    "marker",
    "mask",
    "path",
    "pattern",
    "polygon",
    "polyline",
    "radialGradient",
    "rect",
    "stop",
    "svg",
    "switch",
    "symbol",
    "text",
    "textPath",
    "tref",
    "tspan",
    "use",
];

/// SG-2, SG-5. What both an attribute and a style property can say: the
/// presentation attributes of usvg 0.49 but for the three that it takes from a
/// style alone, which are on [`SVG_STYLE_ONLY`].
pub const SVG_PRESENTATION: [&str; 63] = [
    "alignment-baseline",
    "background-color",
    "baseline-shift",
    "clip-path",
    "clip-rule",
    "color",
    "color-interpolation",
    "color-interpolation-filters",
    "color-rendering",
    "direction",
    "display",
    "dominant-baseline",
    "fill",
    "fill-opacity",
    "fill-rule",
    "filter",
    "flood-color",
    "flood-opacity",
    "font-family",
    "font-optical-sizing",
    "font-size",
    "font-size-adjust",
    "font-stretch",
    "font-style",
    "font-variant",
    "font-variation-settings",
    "font-weight",
    "glyph-orientation-horizontal",
    "glyph-orientation-vertical",
    "image-rendering",
    "letter-spacing",
    "lighting-color",
    "marker-end",
    "marker-mid",
    "marker-start",
    "mask",
    "mask-type",
    "opacity",
    "overflow",
    "paint-order",
    "shape-rendering",
    "stop-color",
    "stop-opacity",
    "stroke",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
    "stroke-width",
    "text-anchor",
    "text-decoration",
    "text-overflow",
    "text-rendering",
    "transform",
    "transform-origin",
    "unicode-bidi",
    "vector-effect",
    "visibility",
    "white-space",
    "word-spacing",
    "writing-mode",
];

/// SG-5. What only a style can say: the two shorthands that usvg reads, the three
/// properties that it passes over in an attribute, and the ground a drawing gives
/// itself, which kyubi draws (D933; its other name, `background-color`, is a
/// presentation attribute).
pub const SVG_STYLE_ONLY: [&str; 6] = [
    "background",
    "font",
    "font-kerning",
    "isolation",
    "marker",
    "mix-blend-mode",
];

/// SG-2. The further attributes that are kept: what else usvg 0.49 knows, without
/// those that neither it nor resvg ever asks for, such as `pathLength`, and
/// without `class`, `href`, `id`, `requiredExtensions` and `style`, which have
/// rules of their own.
pub const SVG_ATTRIBUTES: [&str; 98] = [
    "amplitude",
    "azimuth",
    "baseFrequency",
    "bias",
    "clipPathUnits",
    "cx",
    "cy",
    "d",
    "diffuseConstant",
    "divisor",
    "dx",
    "dy",
    "edgeMode",
    "elevation",
    "exponent",
    "filterUnits",
    "font-variant-caps",
    "font-variant-east-asian",
    "font-variant-ligatures",
    "font-variant-numeric",
    "font-variant-position",
    "fr",
    "fx",
    "fy",
    "gradientTransform",
    "gradientUnits",
    "height",
    "in",
    "in2",
    "intercept",
    "k1",
    "k2",
    "k3",
    "k4",
    "kernelMatrix",
    "kerning",
    "lengthAdjust",
    "limitingConeAngle",
    "line-height",
    "markerHeight",
    "markerUnits",
    "markerWidth",
    "maskContentUnits",
    "maskUnits",
    "mode",
    "numOctaves",
    "offset",
    "operator",
    "order",
    "orient",
    "patternContentUnits",
    "patternTransform",
    "patternUnits",
    "points",
    "pointsAtX",
    "pointsAtY",
    "pointsAtZ",
    "preserveAlpha",
    "preserveAspectRatio",
    "primitiveUnits",
    "r",
    "radius",
    "refX",
    "refY",
    "requiredFeatures",
    "result",
    "rotate",
    "rx",
    "ry",
    "scale",
    "seed",
    "slope",
    "space",
    "specularConstant",
    "specularExponent",
    "spreadMethod",
    "startOffset",
    "stdDeviation",
    "stitchTiles",
    "surfaceScale",
    "systemLanguage",
    "tableValues",
    "targetX",
    "targetY",
    "textLength",
    "type",
    "values",
    "viewBox",
    "width",
    "x",
    "x1",
    "x2",
    "xChannelSelector",
    "y",
    "y1",
    "y2",
    "yChannelSelector",
    "z",
];

/// SG-3. How the address of an embedded picture begins that stays and is cleaned
/// as a file of its own, in small letters.
pub const SVG_PICTURES: [&str; 5] = [
    "data:image/gif",
    "data:image/jpeg",
    "data:image/jpg",
    "data:image/png",
    "data:image/webp",
];

/// SG-4. What begins an address in a style, in small letters: `url(`, which may
/// point into the file, and the functions of CSS that take one as plain text.
pub const SVG_ADDRESSES: [&str; 4] = ["url(", "src(", "image(", "image-set("];

/// SG-6. The least a picture's longer side is, where the setting allows it.
pub const LEAST_SVG_SIDE: u32 = 512;

/// Whether a list holds a name, just as it is written.
pub closed spec fn spec_listed(list: Seq<&str>, name: Seq<char>) -> bool {
    exists|i: int| 0 <= i < list.len() && (#[trigger] list[i])@ == name
}

/// SG-1. Whether an element of SVG's namespace is kept, by its local name.
pub closed spec fn spec_svg_element(name: Seq<char>) -> bool {
    spec_listed(SVG_ELEMENTS@, name)
}

/// SG-4. White space of XML or CSS: space, tab, line feed, form feed and carriage
/// return.
pub open spec fn spec_svg_white(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\n' || c == '\u{c}' || c == '\r'
}

/// SG-4. A text without the white space it begins with.
pub closed spec fn spec_without_white(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && spec_svg_white(text[0]) {
        spec_without_white(text.drop_first())
    } else {
        text
    }
}

/// SG-4. Whether a word, given in small letters, stands at a place of a value, in
/// any ASCII case.
pub closed spec fn spec_word_at(value: Seq<char>, word: Seq<char>, at: int) -> bool {
    &&& 0 <= at && at + word.len() <= value.len()
    &&& spec_folded(value.subrange(at, at + word.len())) == word
}

/// SG-4. Whether what follows `url(` points into the file: without the white space
/// it begins with, and then without one quote, it begins with `#`.
pub closed spec fn spec_points_inside(rest: Seq<char>) -> bool {
    let text = spec_without_white(rest);
    let address = if text.len() > 0 && (text[0] == '"' || text[0] == '\'') {
        text.drop_first()
    } else {
        text
    };
    address.len() > 0 && address[0] == '#'
}

/// SG-4. Whether a value names nothing outside the file, by what begins where: no
/// backslash and no `/*`, which could hide an address from this reading; no `{`
/// and no `}`, behind which the next selector of a style sheet stands where a
/// parenthesis or a quote is never closed (D1375 sends no selector); each `url(`
/// points into the file; and none of the other functions that take an address is
/// there.
pub closed spec fn spec_inside(value: Seq<char>) -> bool {
    &&& !value.contains('\\')
    &&& !value.contains('{')
    &&& !value.contains('}')
    &&& forall|at: int| !#[trigger] spec_word_at(value, "/*"@, at)
    &&& forall|at: int| #[trigger]
        spec_word_at(value, SVG_ADDRESSES@[0]@, at) ==> spec_points_inside(
            value.skip(at + SVG_ADDRESSES@[0]@.len()),
        )
    &&& forall|i: int, at: int|
        1 <= i < SVG_ADDRESSES@.len() ==> !#[trigger] spec_word_at(value, SVG_ADDRESSES@[i]@, at)
}

/// SG-4, by places: from the parenthesis at `open` to the `#` at `hash` stands
/// nothing but white space, or white space and then one quote.
pub open spec fn leads_inside(value: Seq<char>, open: int, hash: int) -> bool {
    &&& open < hash < value.len()
    &&& value[hash] == '#'
    &&& forall|k: int|
        open < k < hash ==> {
            ||| #[trigger] value[k] == ' '
            ||| value[k] == '\t'
            ||| value[k] == '\n'
            ||| value[k] == '\u{c}'
            ||| value[k] == '\r'
            ||| k == hash - 1 && (value[k] == '"' || value[k] == '\'')
        }
}

/// Whether a letter stands just before a place, as its small or its capital form.
pub open spec fn letter_before(value: Seq<char>, place: int, small: char, capital: char) -> bool {
    place > 0 && (value[place - 1] == small || value[place - 1] == capital)
}

/// SG-4, by places and character by character, read back from each opening
/// parenthesis, with none of the functions above. No place has a brace of either
/// kind.
pub open spec fn names_nothing_outside(value: Seq<char>) -> bool {
    &&& forall|k: int|
        0 <= k < value.len() ==> #[trigger] value[k] != '\\' && value[k] != '{' && value[k] != '}'
    &&& forall|k: int|
        0 <= k < value.len() && #[trigger] value[k] == '*' ==> !letter_before(value, k, '/', '/')
    &&& forall|open: int|
        0 <= open < value.len() && #[trigger] value[open] == '(' ==> {
            // url(
            &&& letter_before(value, open, 'l', 'L') && letter_before(value, open - 1, 'r', 'R')
                && letter_before(value, open - 2, 'u', 'U') ==> exists|hash: int| #[trigger]
                leads_inside(value, open, hash)
            // src(
            &&& !(letter_before(value, open, 'c', 'C') && letter_before(value, open - 1, 'r', 'R')
                && letter_before(value, open - 2, 's', 'S'))
            // image(
            &&& !(letter_before(value, open, 'e', 'E') && letter_before(value, open - 1, 'g', 'G')
                && letter_before(value, open - 2, 'a', 'A') && letter_before(
                value,
                open - 3,
                'm',
                'M',
            ) && letter_before(value, open - 4, 'i', 'I'))
            // image-set(
            &&& !(letter_before(value, open, 't', 'T') && letter_before(value, open - 1, 'e', 'E')
                && letter_before(value, open - 2, 's', 'S') && letter_before(
                value,
                open - 3,
                '-',
                '-',
            ) && letter_before(value, open - 4, 'e', 'E') && letter_before(
                value,
                open - 5,
                'g',
                'G',
            ) && letter_before(value, open - 6, 'a', 'A') && letter_before(
                value,
                open - 7,
                'm',
                'M',
            ) && letter_before(value, open - 8, 'i', 'I'))
        }
}

/// SG-3. Whether an address holds a picture that is cleaned as a file of its own:
/// it begins as one of the list does, in any ASCII case, and a semicolon or a
/// comma follows.
pub closed spec fn spec_picture(value: Seq<char>) -> bool {
    exists|i: int|
        0 <= i < SVG_PICTURES@.len() && {
            let length = (#[trigger] SVG_PICTURES@[i])@.len() as int;
            &&& spec_word_at(value, SVG_PICTURES@[i]@, 0)
            &&& length < value.len()
            &&& value[length] == ';' || value[length] == ','
        }
}

/// Whether a value begins with a text, each character of it as `small` or as
/// `capital` has it. The two are the same text in its two cases.
pub open spec fn begins_in(value: Seq<char>, small: Seq<char>, capital: Seq<char>) -> bool {
    &&& value.len() >= small.len()
    &&& forall|k: int|
        0 <= k < small.len() ==> #[trigger] value[k] == small[k] || value[k] == capital[k]
}

/// SG-3, in literal terms: the five types, and the character after each.
pub open spec fn holds_picture(value: Seq<char>) -> bool {
    ||| {
        &&& value.len() > 14
        &&& value[14] == ';' || value[14] == ','
        &&& {
            ||| begins_in(value, "data:image/png"@, "DATA:IMAGE/PNG"@)
            ||| begins_in(value, "data:image/jpg"@, "DATA:IMAGE/JPG"@)
            ||| begins_in(value, "data:image/gif"@, "DATA:IMAGE/GIF"@)
        }
    }
    ||| {
        &&& value.len() > 15
        &&& value[15] == ';' || value[15] == ','
        &&& {
            ||| begins_in(value, "data:image/jpeg"@, "DATA:IMAGE/JPEG"@)
            ||| begins_in(value, "data:image/webp"@, "DATA:IMAGE/WEBP"@)
        }
    }
}

/// SG-2, SG-3. What becomes of an attribute of a kept element. `style` is judged
/// declaration by declaration. `id` stays where the file refers to it. Of
/// `requiredExtensions` stays only that it is there. `href` stays where it points
/// into the file, and its picture is cleaned where the element shows one. Any other
/// stays where it is on one of the two lists and names nothing outside the file;
/// `class` is on neither.
pub closed spec fn spec_svg_attribute(
    element: Seq<char>,
    name: Seq<char>,
    value: Seq<char>,
    referred: bool,
) -> SvgAttribute {
    if name == "style"@ {
        SvgAttribute::Declarations
    } else if name == "id"@ {
        if referred {
            SvgAttribute::Keep
        } else {
            SvgAttribute::Drop
        }
    } else if name == "requiredExtensions"@ {
        SvgAttribute::Empty
    } else if name == "href"@ {
        if value.len() > 0 && value[0] == '#' {
            SvgAttribute::Keep
        } else if (element == "image"@ || element == "feImage"@) && spec_picture(value) {
            SvgAttribute::Picture
        } else {
            SvgAttribute::Drop
        }
    } else if (spec_listed(SVG_PRESENTATION@, name) || spec_listed(SVG_ATTRIBUTES@, name))
        && spec_inside(value) {
        SvgAttribute::Keep
    } else {
        SvgAttribute::Drop
    }
}

/// SG-5. Whether a declaration of a style is kept: kyubi reads the property, and
/// its value names nothing outside the file.
pub closed spec fn spec_svg_property(name: Seq<char>, value: Seq<char>) -> bool {
    &&& spec_listed(SVG_PRESENTATION@, name) || spec_listed(SVG_STYLE_ONLY@, name)
    &&& spec_inside(value)
}

/// The smaller of two numbers.
spec fn smaller(a: int, b: int) -> int {
    if a <= b {
        a
    } else {
        b
    }
}

/// The larger of two numbers.
spec fn larger(a: int, b: int) -> int {
    if a >= b {
        a
    } else {
        b
    }
}

/// SG-6. The longer side of the picture of an SVG: twice the side the SVG gives
/// itself, at least 512, and at most the setting; and, whatever the setting says,
/// at least 1 and at most what a drawing may be asked for (DS-1).
pub closed spec fn spec_svg_side(own: int, most: int) -> int {
    let wanted = smaller(larger(2 * own, LEAST_SVG_SIDE as int), most);
    larger(smaller(wanted, crate::decoding::MOST_LONGER_SIDE as int), 1)
}

/// SG-7. Whether a name ends in `.svg`, in any ASCII case, by places.
pub open spec fn ends_in_svg(name: Seq<char>) -> bool {
    let end = name.len() as int;
    &&& end >= 4
    &&& name[end - 4] == '.'
    &&& name[end - 3] == 's' || name[end - 3] == 'S'
    &&& name[end - 2] == 'v' || name[end - 2] == 'V'
    &&& name[end - 1] == 'g' || name[end - 1] == 'G'
}

/// SG-7. Whether a file that came as a file claims to be a drawing: its declared
/// type is one's (DS-7), or what follows the last full stop of its name is `svg`
/// in any ASCII case, as TF-1 reads an extension.
pub closed spec fn spec_claims_drawing(name: Seq<char>, declared: Seq<char>) -> bool {
    ||| spec_declares_drawing(declared)
    ||| spec_last_dot(name) matches Some(at) && spec_folded(
        name.subrange(at + 1, name.len() as int),
    ) == "svg"@
}

/// What becomes of an attribute of an SVG the user sends.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SvgAttribute {
    /// It is written as it is.
    Keep,
    /// It is left out, and is a finding where a cleaned file has it.
    Drop,
    /// It is written with an empty value: that it is there changes the drawing, and
    /// what it says does not. An empty one in a cleaned file is no finding.
    Empty,
    /// It is a `style`: each of its declarations is judged by itself
    /// ([`svg_property_kept`]), and what is left is written.
    Declarations,
    /// It holds a picture: the shell decodes it, cleans it as a file of its own,
    /// by what its bytes are, and writes the clean one. Where that can't be done
    /// it is left out.
    Picture,
}

/// Decides whether an element of an SVG is kept, by its local name. The element
/// is one of the SVG namespace. One that is not kept goes with all that is in it.
///
/// - SG-1: kept exactly when the name is on [`SVG_ELEMENTS`], as it is written
///   there. So no `style`, `script`, `foreignObject`, `metadata`, `title`, `desc`,
///   `animate`, `animateMotion`, `animateTransform` or `set`.
/// - SG-8: no precondition, never panics.
pub fn svg_element_kept(name: &str) -> (kept: bool)
    ensures
        kept == spec_svg_element(name@),
        // SG-1. By the places of the list.
        kept <==> exists|i: int| 0 <= i < 52 && (#[trigger] SVG_ELEMENTS@[i])@ == name@,
{
    let _ = name;
    false
}

/// Decides what becomes of an attribute of a kept element. `element` and `name`
/// are local names; `value` is the attribute's as the parser reads it, with its
/// entities replaced. `referred` says whether something that is kept refers to this
/// `id`; it counts for nothing else.
///
/// - SG-2: `style` is [`SvgAttribute::Declarations`]. `id` is kept exactly when
///   `referred`. `class` is never kept, since no style sheet is written.
///   `requiredExtensions`, and nothing else, is [`SvgAttribute::Empty`]. Any other
///   name but `href` is kept exactly when it is on [`SVG_PRESENTATION`] or
///   [`SVG_ATTRIBUTES`] and its value names nothing outside the file and has no brace
///   (SG-4).
/// - SG-3: `href` is kept exactly when it begins with `#`. It is a
///   [`SvgAttribute::Picture`] exactly when the element is `image` or `feImage`
///   and it begins with `data:` and the type PNG, JPEG (`jpeg` or `jpg`), GIF or
///   WebP, in any ASCII case, and then `;` or `,`.
/// - SG-8: no precondition, never panics.
pub fn svg_attribute(element: &str, name: &str, value: &str, referred: bool) -> (r: SvgAttribute)
    ensures
        r == spec_svg_attribute(element@, name@, value@, referred),
        // SG-2. Each name's rule, with the value by places.
        r is Declarations <==> name@ == "style"@,
        r is Empty <==> name@ == "requiredExtensions"@,
        name@ == "id"@ ==> (r is Keep <==> referred),
        name@ == "class"@ ==> r is Drop,
        name@ != "style"@ && name@ != "requiredExtensions"@ && name@ != "id"@ && name@ != "href"@
            ==> (r is Keep <==> names_nothing_outside(value@) && {
            ||| exists|i: int| 0 <= i < 63 && (#[trigger] SVG_PRESENTATION@[i])@ == name@
            ||| exists|i: int| 0 <= i < 98 && (#[trigger] SVG_ATTRIBUTES@[i])@ == name@
        }),
        // SG-3. In literal terms.
        name@ == "href"@ ==> (r is Keep <==> value@.len() > 0 && value@[0] == '#'),
        r is Picture <==> {
            &&& name@ == "href"@
            &&& element@ == "image"@ || element@ == "feImage"@
            &&& holds_picture(value@)
        },
{
    let _ = (element, name, value, referred);
    SvgAttribute::Drop
}

/// Decides whether a declaration of a `style` attribute or of a style sheet is
/// kept, by its property and its value as `simplecss` splits them.
///
/// - SG-5: kept exactly when the property is on [`SVG_PRESENTATION`] or
///   [`SVG_STYLE_ONLY`] and the value names nothing outside the file and has no brace
///   (SG-4).
/// - SG-8: no precondition, never panics.
pub fn svg_property_kept(name: &str, value: &str) -> (kept: bool)
    ensures
        kept == spec_svg_property(name@, value@),
        // SG-4, SG-5. With the value by places.
        kept <==> names_nothing_outside(value@) && {
            ||| exists|i: int| 0 <= i < 63 && (#[trigger] SVG_PRESENTATION@[i])@ == name@
            ||| name@ == "background"@
            ||| name@ == "font"@
            ||| name@ == "marker"@
            ||| name@ == "mix-blend-mode"@
            ||| name@ == "isolation"@
            ||| name@ == "font-kerning"@
        },
{
    let _ = (name, value);
    false
}

/// Gives the longer side, in pixels, of the picture that is made of an SVG the
/// user sends. `own` is the longer side the SVG gives itself, as the decoding
/// process reports it (0 where it says none), and `most` the setting
/// `writing.images.max_dimension`.
///
/// - SG-6: twice `own`, but at least 512, and at most `most`; and always at least
///   1 and at most [`crate::decoding::MOST_LONGER_SIDE`], so that it may be asked
///   for (DS-1). That last bound holds whatever the setting says.
/// - SG-8: no precondition, never panics, never overflows.
///
/// The picture that comes back is re-encoded as any other, so
/// [`crate::attachment::scaled_size`] always follows with the setting as it was
/// read. It refuses a setting of 0, or one that could not be read: the 1 that this
/// answers for 0 is never sent.
pub fn svg_picture_side(own: u32, most: u32) -> (side: u32)
    ensures
        side as int == spec_svg_side(own as int, most as int),
        // SG-6. The bounds, and what is asked for between them.
        1 <= side <= 8_192,
        most >= 1 ==> side <= most,
        side < most && side < 8_192 && own <= 256 ==> side == 512,
        side < most && side < 8_192 && own > 256 ==> side as int == 2 * own,
        side == most || side == 8_192 ==> side <= 512 || side as int <= 2 * own,
        most == 0 ==> side == 1,
{
    let _ = (own, most);
    1
}

/// Says whether a file that someone sent as a file (`m.file`) claims to be a
/// drawing. `name` is the file's name as the event gives it and `declared` its
/// `info.mimetype`, or the empty text, both as for
/// [`crate::text_file::text_claim`]. As there, a claim says only whether kyubi
/// looks: the first byte chooses the decoder
/// ([`crate::decoding::drawing::is_drawing`]).
///
/// - SG-7: exactly when the type is `image/svg+xml`, without its parameters and
///   the spaces about it and in any ASCII case (DS-7), or the name ends in `.svg`
///   in any ASCII case. Every such file claims to be text too, so its source can
///   be shown.
/// - SG-8: no precondition, never panics.
pub fn claims_drawing(name: &str, declared: &str) -> (claims: bool)
    ensures
        claims == spec_claims_drawing(name@, declared@),
        // SG-7. By places, and nothing of components 124 and 161.
        claims <==> ends_in_svg(name@) || exists|at: int, end: int| #[trigger]
            spec_svg_at(declared@, at, end),
        // SG-7. What the shell relies on when it shows the text instead.
        claims ==> !(spec_text_claim(name@, declared@) is Nothing),
{
    let _ = (name, declared);
    false
}

/// SG-1 in values: each element that is kept, and others that are not: what runs,
/// moves, describes, holds HTML or another program's notes, and the kept ones
/// written otherwise.
pub proof fn lemma_sg1_elements_in_values()
    ensures
        spec_svg_element("a"@),
        spec_svg_element("circle"@),
        spec_svg_element("clipPath"@),
        spec_svg_element("defs"@),
        spec_svg_element("ellipse"@),
        spec_svg_element("feBlend"@),
        spec_svg_element("feColorMatrix"@),
        spec_svg_element("feComponentTransfer"@),
        spec_svg_element("feComposite"@),
        spec_svg_element("feConvolveMatrix"@),
        spec_svg_element("feDiffuseLighting"@),
        spec_svg_element("feDisplacementMap"@),
        spec_svg_element("feDistantLight"@),
        spec_svg_element("feDropShadow"@),
        spec_svg_element("feFlood"@),
        spec_svg_element("feFuncA"@),
        spec_svg_element("feFuncB"@),
        spec_svg_element("feFuncG"@),
        spec_svg_element("feFuncR"@),
        spec_svg_element("feGaussianBlur"@),
        spec_svg_element("feImage"@),
        spec_svg_element("feMerge"@),
        spec_svg_element("feMergeNode"@),
        spec_svg_element("feMorphology"@),
        spec_svg_element("feOffset"@),
        spec_svg_element("fePointLight"@),
        spec_svg_element("feSpecularLighting"@),
        spec_svg_element("feSpotLight"@),
        spec_svg_element("feTile"@),
        spec_svg_element("feTurbulence"@),
        spec_svg_element("filter"@),
        spec_svg_element("g"@),
        spec_svg_element("image"@),
        spec_svg_element("line"@),
        spec_svg_element("linearGradient"@),
        spec_svg_element("marker"@),
        spec_svg_element("mask"@),
        spec_svg_element("path"@),
        spec_svg_element("pattern"@),
        spec_svg_element("polygon"@),
        spec_svg_element("polyline"@),
        spec_svg_element("radialGradient"@),
        spec_svg_element("rect"@),
        spec_svg_element("stop"@),
        spec_svg_element("svg"@),
        spec_svg_element("switch"@),
        spec_svg_element("symbol"@),
        spec_svg_element("text"@),
        spec_svg_element("textPath"@),
        spec_svg_element("tref"@),
        spec_svg_element("tspan"@),
        spec_svg_element("use"@),
        !spec_svg_element("style"@),
        !spec_svg_element("script"@),
        !spec_svg_element("foreignObject"@),
        !spec_svg_element("metadata"@),
        !spec_svg_element("title"@),
        !spec_svg_element("desc"@),
        !spec_svg_element("animate"@),
        !spec_svg_element("animateColor"@),
        !spec_svg_element("animateMotion"@),
        !spec_svg_element("animateTransform"@),
        !spec_svg_element("set"@),
        !spec_svg_element("mpath"@),
        !spec_svg_element("view"@),
        !spec_svg_element("cursor"@),
        !spec_svg_element("font"@),
        !spec_svg_element("font-face"@),
        !spec_svg_element("glyph"@),
        !spec_svg_element("missing-glyph"@),
        !spec_svg_element("audio"@),
        !spec_svg_element("video"@),
        !spec_svg_element("iframe"@),
        !spec_svg_element("canvas"@),
        !spec_svg_element("object"@),
        !spec_svg_element("embed"@),
        !spec_svg_element("link"@),
        !spec_svg_element("html"@),
        !spec_svg_element("body"@),
        !spec_svg_element("div"@),
        !spec_svg_element("img"@),
        !spec_svg_element("namedview"@),
        !spec_svg_element("Svg"@),
        !spec_svg_element("SVG"@),
        !spec_svg_element("Path"@),
        !spec_svg_element("clippath"@),
        !spec_svg_element("svg:svg"@),
        !spec_svg_element(" g"@),
        !spec_svg_element("g "@),
        !spec_svg_element(""@),
{
    assert(SVG_ELEMENTS@[0]@ == "a"@);
    assert(SVG_ELEMENTS@[1]@ == "circle"@);
    assert(SVG_ELEMENTS@[2]@ == "clipPath"@);
    assert(SVG_ELEMENTS@[3]@ == "defs"@);
    assert(SVG_ELEMENTS@[4]@ == "ellipse"@);
    assert(SVG_ELEMENTS@[5]@ == "feBlend"@);
    assert(SVG_ELEMENTS@[6]@ == "feColorMatrix"@);
    assert(SVG_ELEMENTS@[7]@ == "feComponentTransfer"@);
    assert(SVG_ELEMENTS@[8]@ == "feComposite"@);
    assert(SVG_ELEMENTS@[9]@ == "feConvolveMatrix"@);
    assert(SVG_ELEMENTS@[10]@ == "feDiffuseLighting"@);
    assert(SVG_ELEMENTS@[11]@ == "feDisplacementMap"@);
    assert(SVG_ELEMENTS@[12]@ == "feDistantLight"@);
    assert(SVG_ELEMENTS@[13]@ == "feDropShadow"@);
    assert(SVG_ELEMENTS@[14]@ == "feFlood"@);
    assert(SVG_ELEMENTS@[15]@ == "feFuncA"@);
    assert(SVG_ELEMENTS@[16]@ == "feFuncB"@);
    assert(SVG_ELEMENTS@[17]@ == "feFuncG"@);
    assert(SVG_ELEMENTS@[18]@ == "feFuncR"@);
    assert(SVG_ELEMENTS@[19]@ == "feGaussianBlur"@);
    assert(SVG_ELEMENTS@[20]@ == "feImage"@);
    assert(SVG_ELEMENTS@[21]@ == "feMerge"@);
    assert(SVG_ELEMENTS@[22]@ == "feMergeNode"@);
    assert(SVG_ELEMENTS@[23]@ == "feMorphology"@);
    assert(SVG_ELEMENTS@[24]@ == "feOffset"@);
    assert(SVG_ELEMENTS@[25]@ == "fePointLight"@);
    assert(SVG_ELEMENTS@[26]@ == "feSpecularLighting"@);
    assert(SVG_ELEMENTS@[27]@ == "feSpotLight"@);
    assert(SVG_ELEMENTS@[28]@ == "feTile"@);
    assert(SVG_ELEMENTS@[29]@ == "feTurbulence"@);
    assert(SVG_ELEMENTS@[30]@ == "filter"@);
    assert(SVG_ELEMENTS@[31]@ == "g"@);
    assert(SVG_ELEMENTS@[32]@ == "image"@);
    assert(SVG_ELEMENTS@[33]@ == "line"@);
    assert(SVG_ELEMENTS@[34]@ == "linearGradient"@);
    assert(SVG_ELEMENTS@[35]@ == "marker"@);
    assert(SVG_ELEMENTS@[36]@ == "mask"@);
    assert(SVG_ELEMENTS@[37]@ == "path"@);
    assert(SVG_ELEMENTS@[38]@ == "pattern"@);
    assert(SVG_ELEMENTS@[39]@ == "polygon"@);
    assert(SVG_ELEMENTS@[40]@ == "polyline"@);
    assert(SVG_ELEMENTS@[41]@ == "radialGradient"@);
    assert(SVG_ELEMENTS@[42]@ == "rect"@);
    assert(SVG_ELEMENTS@[43]@ == "stop"@);
    assert(SVG_ELEMENTS@[44]@ == "svg"@);
    assert(SVG_ELEMENTS@[45]@ == "switch"@);
    assert(SVG_ELEMENTS@[46]@ == "symbol"@);
    assert(SVG_ELEMENTS@[47]@ == "text"@);
    assert(SVG_ELEMENTS@[48]@ == "textPath"@);
    assert(SVG_ELEMENTS@[49]@ == "tref"@);
    assert(SVG_ELEMENTS@[50]@ == "tspan"@);
    assert(SVG_ELEMENTS@[51]@ == "use"@);
    lemma_sg1_no_element_1();
    lemma_sg1_no_element_2();
}

/// SG-1 in values, part 1 of what is not kept.
proof fn lemma_sg1_no_element_1()
    ensures
        !spec_svg_element("style"@),
        !spec_svg_element("script"@),
        !spec_svg_element("foreignObject"@),
        !spec_svg_element("metadata"@),
        !spec_svg_element("title"@),
        !spec_svg_element("desc"@),
        !spec_svg_element("animate"@),
        !spec_svg_element("animateColor"@),
        !spec_svg_element("animateMotion"@),
        !spec_svg_element("animateTransform"@),
        !spec_svg_element("set"@),
        !spec_svg_element("mpath"@),
        !spec_svg_element("view"@),
        !spec_svg_element("cursor"@),
        !spec_svg_element("font"@),
        !spec_svg_element("font-face"@),
        !spec_svg_element("glyph"@),
        !spec_svg_element("missing-glyph"@),
        !spec_svg_element("audio"@),
{
}

/// SG-1 in values, part 2 of what is not kept.
proof fn lemma_sg1_no_element_2()
    ensures
        !spec_svg_element("video"@),
        !spec_svg_element("iframe"@),
        !spec_svg_element("canvas"@),
        !spec_svg_element("object"@),
        !spec_svg_element("embed"@),
        !spec_svg_element("link"@),
        !spec_svg_element("html"@),
        !spec_svg_element("body"@),
        !spec_svg_element("div"@),
        !spec_svg_element("img"@),
        !spec_svg_element("namedview"@),
        !spec_svg_element("Svg"@),
        !spec_svg_element("SVG"@),
        !spec_svg_element("Path"@),
        !spec_svg_element("clippath"@),
        !spec_svg_element("svg:svg"@),
        !spec_svg_element(" g"@),
        !spec_svg_element("g "@),
        !spec_svg_element(""@),
{
}

/// SG-2. Whether an attribute without a rule of its own is kept, by its name.
spec fn on_the_lists(name: Seq<char>) -> bool {
    spec_listed(SVG_PRESENTATION@, name) || spec_listed(SVG_ATTRIBUTES@, name)
}

/// SG-2 in values: attributes that draw, and others: what runs a script, loads,
/// moves, describes or is another program's, the shorthands that only a style
/// has, and kept ones written otherwise.
pub proof fn lemma_sg2_attributes_in_values(element: Seq<char>, referred: bool)
    ensures
        ({
            let of = |name: &str| spec_svg_attribute(element, name@, "1"@, referred);
            &&& of("d") is Keep
            &&& of("x") is Keep
            &&& of("y") is Keep
            &&& of("width") is Keep
            &&& of("height") is Keep
            &&& of("viewBox") is Keep
            &&& of("points") is Keep
            &&& of("cx") is Keep
            &&& of("cy") is Keep
            &&& of("r") is Keep
            &&& of("rx") is Keep
            &&& of("ry") is Keep
            &&& of("x1") is Keep
            &&& of("x2") is Keep
            &&& of("y1") is Keep
            &&& of("y2") is Keep
            &&& of("offset") is Keep
            &&& of("gradientUnits") is Keep
            &&& of("gradientTransform") is Keep
            &&& of("patternUnits") is Keep
            &&& of("preserveAspectRatio") is Keep
            &&& of("stdDeviation") is Keep
            &&& of("in") is Keep
            &&& of("result") is Keep
            &&& of("type") is Keep
            &&& of("space") is Keep
            &&& of("transform") is Keep
            &&& of("fill") is Keep
            &&& of("stroke") is Keep
            &&& of("stroke-width") is Keep
            &&& of("opacity") is Keep
            &&& of("clip-path") is Keep
            &&& of("mask") is Keep
            &&& of("filter") is Keep
            &&& of("font-family") is Keep
            &&& of("font-size") is Keep
            &&& of("text-anchor") is Keep
            &&& of("stop-color") is Keep
            &&& of("marker-end") is Keep
            &&& of("requiredExtensions") is Empty
            &&& of("onload") is Drop
            &&& of("onclick") is Drop
            &&& of("onmouseover") is Drop
            &&& of("onerror") is Drop
            &&& of("onbegin") is Drop
            &&& of("src") is Drop
            &&& of("action") is Drop
            &&& of("ping") is Drop
            &&& of("target") is Drop
            &&& of("download") is Drop
            &&& of("base") is Drop
            &&& of("lang") is Drop
            &&& of("label") is Drop
            &&& of("groupmode") is Drop
            &&& of("docname") is Drop
            &&& of("version") is Drop
            &&& of("nodetypes") is Drop
            &&& of("export-filename") is Drop
            &&& of("export-xdpi") is Drop
            &&& of("connector-curvature") is Drop
            &&& of("role") is Drop
            &&& of("aria-label") is Drop
            &&& of("aria-hidden") is Drop
            &&& of("data-name") is Drop
            &&& of("data-x") is Drop
            &&& of("xmlns") is Drop
            &&& of("title") is Drop
            &&& of("tabindex") is Drop
            &&& of("cursor") is Drop
            &&& of("background") is Drop
            &&& of("marker") is Drop
            &&& of("attributeName") is Drop
            &&& of("begin") is Drop
            &&& of("dur") is Drop
            &&& of("from") is Drop
            &&& of("to") is Drop
            &&& of("by") is Drop
            &&& of("repeatCount") is Drop
            &&& of("externalResourcesRequired") is Drop
            &&& of("contentScriptType") is Drop
            &&& of("xlink:href") is Drop
            &&& of("STYLE") is Drop
            &&& of("Href") is Drop
            &&& of("Fill") is Drop
            &&& of("viewbox") is Drop
            &&& of("") is Drop
            &&& of("class") is Drop
            &&& of("clip") is Drop
            &&& of("font") is Drop
            &&& of("pathLength") is Drop
            &&& of("mask-image") is Drop
            &&& of("enable-background") is Drop
            &&& of("unicode-range") is Drop
            &&& of("mix-blend-mode") is Drop
            &&& of("isolation") is Drop
            &&& of("font-kerning") is Drop
            &&& of("style") is Declarations
            &&& of("href") is Drop
            &&& of("id") is Keep <==> referred
        }),
{
    hide(spec_listed);
    hide(spec_inside);
    lemma_sg2_on_the_lists();
    lemma_sg2_on_no_list_1();
    lemma_sg2_on_no_list_2();
    lemma_sg2_on_no_list_3();
    lemma_sg2_on_no_list_4();
    reveal_strlit("1");
    lemma_plain_value("1"@);
}

/// SG-2. Attributes that are on a list, by their places there.
proof fn lemma_sg2_on_the_lists()
    ensures
        on_the_lists("d"@),
        on_the_lists("x"@),
        on_the_lists("y"@),
        on_the_lists("width"@),
        on_the_lists("height"@),
        on_the_lists("viewBox"@),
        on_the_lists("points"@),
        on_the_lists("cx"@),
        on_the_lists("cy"@),
        on_the_lists("r"@),
        on_the_lists("rx"@),
        on_the_lists("ry"@),
        on_the_lists("x1"@),
        on_the_lists("x2"@),
        on_the_lists("y1"@),
        on_the_lists("y2"@),
        on_the_lists("offset"@),
        on_the_lists("gradientUnits"@),
        on_the_lists("gradientTransform"@),
        on_the_lists("patternUnits"@),
        on_the_lists("preserveAspectRatio"@),
        on_the_lists("stdDeviation"@),
        on_the_lists("in"@),
        on_the_lists("result"@),
        on_the_lists("type"@),
        on_the_lists("space"@),
        on_the_lists("transform"@),
        on_the_lists("fill"@),
        on_the_lists("stroke"@),
        on_the_lists("stroke-width"@),
        on_the_lists("opacity"@),
        on_the_lists("clip-path"@),
        on_the_lists("mask"@),
        on_the_lists("filter"@),
        on_the_lists("font-family"@),
        on_the_lists("font-size"@),
        on_the_lists("text-anchor"@),
        on_the_lists("stop-color"@),
        on_the_lists("marker-end"@),
{
    assert(SVG_ATTRIBUTES@[7]@ == "d"@);
    assert(SVG_ATTRIBUTES@[89]@ == "x"@);
    assert(SVG_ATTRIBUTES@[93]@ == "y"@);
    assert(SVG_ATTRIBUTES@[88]@ == "width"@);
    assert(SVG_ATTRIBUTES@[26]@ == "height"@);
    assert(SVG_ATTRIBUTES@[87]@ == "viewBox"@);
    assert(SVG_ATTRIBUTES@[53]@ == "points"@);
    assert(SVG_ATTRIBUTES@[5]@ == "cx"@);
    assert(SVG_ATTRIBUTES@[6]@ == "cy"@);
    assert(SVG_ATTRIBUTES@[60]@ == "r"@);
    assert(SVG_ATTRIBUTES@[67]@ == "rx"@);
    assert(SVG_ATTRIBUTES@[68]@ == "ry"@);
    assert(SVG_ATTRIBUTES@[90]@ == "x1"@);
    assert(SVG_ATTRIBUTES@[91]@ == "x2"@);
    assert(SVG_ATTRIBUTES@[94]@ == "y1"@);
    assert(SVG_ATTRIBUTES@[95]@ == "y2"@);
    assert(SVG_ATTRIBUTES@[46]@ == "offset"@);
    assert(SVG_ATTRIBUTES@[25]@ == "gradientUnits"@);
    assert(SVG_ATTRIBUTES@[24]@ == "gradientTransform"@);
    assert(SVG_ATTRIBUTES@[52]@ == "patternUnits"@);
    assert(SVG_ATTRIBUTES@[58]@ == "preserveAspectRatio"@);
    assert(SVG_ATTRIBUTES@[77]@ == "stdDeviation"@);
    assert(SVG_ATTRIBUTES@[27]@ == "in"@);
    assert(SVG_ATTRIBUTES@[65]@ == "result"@);
    assert(SVG_ATTRIBUTES@[85]@ == "type"@);
    assert(SVG_ATTRIBUTES@[72]@ == "space"@);
    assert(SVG_PRESENTATION@[55]@ == "transform"@);
    assert(SVG_PRESENTATION@[12]@ == "fill"@);
    assert(SVG_PRESENTATION@[43]@ == "stroke"@);
    assert(SVG_PRESENTATION@[50]@ == "stroke-width"@);
    assert(SVG_PRESENTATION@[37]@ == "opacity"@);
    assert(SVG_PRESENTATION@[3]@ == "clip-path"@);
    assert(SVG_PRESENTATION@[35]@ == "mask"@);
    assert(SVG_PRESENTATION@[15]@ == "filter"@);
    assert(SVG_PRESENTATION@[18]@ == "font-family"@);
    assert(SVG_PRESENTATION@[20]@ == "font-size"@);
    assert(SVG_PRESENTATION@[51]@ == "text-anchor"@);
    assert(SVG_PRESENTATION@[41]@ == "stop-color"@);
    assert(SVG_PRESENTATION@[32]@ == "marker-end"@);
}

/// SG-2. Attributes that are on no list, part 1 of 4.
proof fn lemma_sg2_on_no_list_1()
    ensures
        !on_the_lists("onload"@),
        !on_the_lists("onclick"@),
        !on_the_lists("onmouseover"@),
        !on_the_lists("onerror"@),
        !on_the_lists("onbegin"@),
        !on_the_lists("src"@),
        !on_the_lists("action"@),
        !on_the_lists("ping"@),
        !on_the_lists("target"@),
        !on_the_lists("download"@),
        !on_the_lists("base"@),
        !on_the_lists("lang"@),
        !on_the_lists("label"@),
        !on_the_lists("groupmode"@),
        !on_the_lists("docname"@),
        !on_the_lists("version"@),
{
}

/// SG-2. Attributes that are on no list, part 2 of 4.
proof fn lemma_sg2_on_no_list_2()
    ensures
        !on_the_lists("nodetypes"@),
        !on_the_lists("export-filename"@),
        !on_the_lists("export-xdpi"@),
        !on_the_lists("connector-curvature"@),
        !on_the_lists("role"@),
        !on_the_lists("aria-label"@),
        !on_the_lists("aria-hidden"@),
        !on_the_lists("data-name"@),
        !on_the_lists("data-x"@),
        !on_the_lists("xmlns"@),
        !on_the_lists("title"@),
        !on_the_lists("tabindex"@),
        !on_the_lists("cursor"@),
        !on_the_lists("background"@),
        !on_the_lists("marker"@),
        !on_the_lists("attributeName"@),
{
}

/// SG-2. Attributes that are on no list, part 3 of 4.
proof fn lemma_sg2_on_no_list_3()
    ensures
        !on_the_lists("begin"@),
        !on_the_lists("dur"@),
        !on_the_lists("from"@),
        !on_the_lists("to"@),
        !on_the_lists("by"@),
        !on_the_lists("repeatCount"@),
        !on_the_lists("externalResourcesRequired"@),
        !on_the_lists("contentScriptType"@),
        !on_the_lists("xlink:href"@),
        !on_the_lists("STYLE"@),
        !on_the_lists("Href"@),
        !on_the_lists("Fill"@),
        !on_the_lists("viewbox"@),
        !on_the_lists(""@),
{
}

/// SG-2. Attributes that are on no list, part 4 of 4: the class, names that usvg
/// knows and nothing reads, and what it takes from a style alone.
proof fn lemma_sg2_on_no_list_4()
    ensures
        !on_the_lists("class"@),
        !on_the_lists("clip"@),
        !on_the_lists("font"@),
        !on_the_lists("pathLength"@),
        !on_the_lists("mask-image"@),
        !on_the_lists("enable-background"@),
        !on_the_lists("unicode-range"@),
        !on_the_lists("mix-blend-mode"@),
        !on_the_lists("isolation"@),
        !on_the_lists("font-kerning"@),
{
}

/// SG-2, SG-3. What counts for what: the element only for `href`, whether
/// something refers to it only for `id`, and the value for neither of these, nor
/// for `class`, `requiredExtensions` and `style`.
pub proof fn lemma_sg2_what_counts(
    element: Seq<char>,
    another: Seq<char>,
    name: Seq<char>,
    value: Seq<char>,
    other: Seq<char>,
    referred: bool,
)
    ensures
        name != "href"@ ==> spec_svg_attribute(element, name, value, referred)
            == spec_svg_attribute(another, name, value, referred),
        name != "id"@ ==> spec_svg_attribute(element, name, value, referred) == spec_svg_attribute(
            element,
            name,
            value,
            !referred,
        ),
        name == "id"@ || name == "class"@ || name == "requiredExtensions"@ || name == "style"@
            ==> spec_svg_attribute(element, name, value, referred) == spec_svg_attribute(
            element,
            name,
            other,
            referred,
        ),
{
}

/// SG-3 in values: what points into the file, what holds a picture, and what
/// does neither: another type, none, an address on the web or this computer, and
/// a picture where the element shows none.
pub proof fn lemma_sg3_references_in_values(referred: bool)
    ensures
        ({
            let of = |element: &str, value: &str|
                spec_svg_attribute(element@, "href"@, value@, referred);
            &&& of("use", "#a") is Keep
            &&& of("use", "#") is Keep
            &&& of("image", "#a") is Keep
            &&& of("a", "#top") is Keep
            &&& of("linearGradient", "#b") is Keep
            &&& of("use", "#a{b}") is Keep
            &&& of("image", "data:image/png;base64,AA==") is Picture
            &&& of("image", "DATA:Image/PNG;base64,AA==") is Picture
            &&& of("feImage", "data:image/jpeg,%FF") is Picture
            &&& of("image", "data:image/jpg;a=b,x") is Picture
            &&& of("image", "data:image/gif;base64,") is Picture
            &&& of("image", "data:image/webp;base64,AA==") is Picture
            &&& of("image", "data:image/svg+xml;base64,AA==") is Drop
            &&& of("image", "data:image/png") is Drop
            &&& of("image", "data:image/pngx;base64,") is Drop
            &&& of("image", "data:;base64,AA==") is Drop
            &&& of("image", "data:text/html,x") is Drop
            &&& of("image", " data:image/png;base64,") is Drop
            &&& of("use", "data:image/png;base64,AA==") is Drop
            &&& of("a", "data:image/png;base64,AA==") is Drop
            &&& of("Image", "data:image/png;base64,AA==") is Drop
            &&& of("image", "picture.png") is Drop
            &&& of("image", "https://example.org/a.png") is Drop
            &&& of("image", "//example.org/a.png") is Drop
            &&& of("image", "file:///home/me/a.png") is Drop
            &&& of("image", "C:\\Users\\me\\a.png") is Drop
            &&& of("use", "other.svg#a") is Drop
            &&& of("use", " #a") is Drop
            &&& of("a", "javascript:x") is Drop
            &&& of("use", "") is Drop
        }),
{
    hide(spec_picture);
    lemma_sg3_pictures();
    lemma_sg3_no_pictures();
    reveal_strlit("#a");
    reveal_strlit("#");
    reveal_strlit("#top");
    reveal_strlit("#a{b}");
    reveal_strlit("#b");
    reveal_strlit("data:image/png;base64,AA==");
    reveal_strlit("DATA:Image/PNG;base64,AA==");
    reveal_strlit("data:image/jpeg,%FF");
    reveal_strlit("data:image/jpg;a=b,x");
    reveal_strlit("data:image/gif;base64,");
    reveal_strlit("data:image/webp;base64,AA==");
    reveal_strlit("data:image/svg+xml;base64,AA==");
    reveal_strlit("data:image/png");
    reveal_strlit("data:image/pngx;base64,");
    reveal_strlit("data:;base64,AA==");
    reveal_strlit("data:text/html,x");
    reveal_strlit(" data:image/png;base64,");
    reveal_strlit("picture.png");
    reveal_strlit("https://example.org/a.png");
    reveal_strlit("//example.org/a.png");
    reveal_strlit("file:///home/me/a.png");
    reveal_strlit("C:\\Users\\me\\a.png");
    reveal_strlit("other.svg#a");
    reveal_strlit(" #a");
    reveal_strlit("javascript:x");
    reveal_strlit("");
}

/// SG-3. Addresses that hold a picture.
proof fn lemma_sg3_pictures()
    ensures
        spec_picture("data:image/png;base64,AA=="@),
        spec_picture("DATA:Image/PNG;base64,AA=="@),
        spec_picture("data:image/jpeg,%FF"@),
        spec_picture("data:image/jpg;a=b,x"@),
        spec_picture("data:image/gif;base64,"@),
        spec_picture("data:image/webp;base64,AA=="@),
{
    reveal_strlit("data:image/gif");
    reveal_strlit("DATA:IMAGE/GIF");
    reveal_strlit("data:image/jpeg");
    reveal_strlit("DATA:IMAGE/JPEG");
    reveal_strlit("data:image/jpg");
    reveal_strlit("DATA:IMAGE/JPG");
    reveal_strlit("data:image/png");
    reveal_strlit("DATA:IMAGE/PNG");
    reveal_strlit("data:image/webp");
    reveal_strlit("DATA:IMAGE/WEBP");
    reveal_strlit("data:image/png;base64,AA==");
    lemma_picture("data:image/png;base64,AA=="@);
    assert(begins_in("data:image/png;base64,AA=="@, "data:image/png"@, "DATA:IMAGE/PNG"@));
    reveal_strlit("DATA:Image/PNG;base64,AA==");
    lemma_picture("DATA:Image/PNG;base64,AA=="@);
    assert(begins_in("DATA:Image/PNG;base64,AA=="@, "data:image/png"@, "DATA:IMAGE/PNG"@));
    reveal_strlit("data:image/jpeg,%FF");
    lemma_picture("data:image/jpeg,%FF"@);
    assert(begins_in("data:image/jpeg,%FF"@, "data:image/jpeg"@, "DATA:IMAGE/JPEG"@));
    reveal_strlit("data:image/jpg;a=b,x");
    lemma_picture("data:image/jpg;a=b,x"@);
    assert(begins_in("data:image/jpg;a=b,x"@, "data:image/jpg"@, "DATA:IMAGE/JPG"@));
    reveal_strlit("data:image/gif;base64,");
    lemma_picture("data:image/gif;base64,"@);
    assert(begins_in("data:image/gif;base64,"@, "data:image/gif"@, "DATA:IMAGE/GIF"@));
    reveal_strlit("data:image/webp;base64,AA==");
    lemma_picture("data:image/webp;base64,AA=="@);
    assert(begins_in("data:image/webp;base64,AA=="@, "data:image/webp"@, "DATA:IMAGE/WEBP"@));
}

/// SG-3. Addresses that hold none that is kept.
proof fn lemma_sg3_no_pictures()
    ensures
        !spec_picture("data:image/svg+xml;base64,AA=="@),
        !spec_picture("data:image/png"@),
        !spec_picture("data:image/pngx;base64,"@),
        !spec_picture("data:;base64,AA=="@),
        !spec_picture("data:text/html,x"@),
        !spec_picture(" data:image/png;base64,"@),
        !spec_picture("picture.png"@),
        !spec_picture("https://example.org/a.png"@),
        !spec_picture("//example.org/a.png"@),
        !spec_picture("file:///home/me/a.png"@),
        !spec_picture("C:\\Users\\me\\a.png"@),
{
    reveal_strlit("data:image/gif");
    reveal_strlit("DATA:IMAGE/GIF");
    reveal_strlit("data:image/jpeg");
    reveal_strlit("DATA:IMAGE/JPEG");
    reveal_strlit("data:image/jpg");
    reveal_strlit("DATA:IMAGE/JPG");
    reveal_strlit("data:image/png");
    reveal_strlit("DATA:IMAGE/PNG");
    reveal_strlit("data:image/webp");
    reveal_strlit("DATA:IMAGE/WEBP");
    reveal_strlit("data:image/svg+xml;base64,AA==");
    lemma_picture("data:image/svg+xml;base64,AA=="@);
    reveal_strlit("data:image/png");
    lemma_picture("data:image/png"@);
    reveal_strlit("data:image/pngx;base64,");
    lemma_picture("data:image/pngx;base64,"@);
    assert("data:image/pngx;base64,"@[11] == 'p');
    assert("data:image/pngx;base64,"@[11] == 'p');
    reveal_strlit("data:;base64,AA==");
    lemma_picture("data:;base64,AA=="@);
    reveal_strlit("data:text/html,x");
    lemma_picture("data:text/html,x"@);
    assert("data:text/html,x"@[5] == 't');
    assert("data:text/html,x"@[5] == 't');
    assert("data:text/html,x"@[5] == 't');
    reveal_strlit(" data:image/png;base64,");
    lemma_picture(" data:image/png;base64,"@);
    assert(" data:image/png;base64,"@[0] == ' ');
    assert(" data:image/png;base64,"@[0] == ' ');
    reveal_strlit("picture.png");
    lemma_picture("picture.png"@);
    reveal_strlit("https://example.org/a.png");
    lemma_picture("https://example.org/a.png"@);
    reveal_strlit("//example.org/a.png");
    lemma_picture("//example.org/a.png"@);
    reveal_strlit("file:///home/me/a.png");
    lemma_picture("file:///home/me/a.png"@);
    reveal_strlit("C:\\Users\\me\\a.png");
    lemma_picture("C:\\Users\\me\\a.png"@);
}

/// SG-4 in values: what names nothing outside the file, and what does, or could
/// hide that it does, or holds a brace.
pub proof fn lemma_sg4_values_in_values()
    ensures
        spec_inside(""@),
        spec_inside("none"@),
        spec_inside("#1b2c3d"@),
        spec_inside("M0 0 L10,10 z"@),
        spec_inside("url(#a)"@),
        spec_inside("URL(#a)"@),
        spec_inside("Url( \"#a\" )"@),
        spec_inside("url('#a') #fff"@),
        spec_inside("url(\n\t#a)"@),
        spec_inside("light-dark(#fff, #000)"@),
        spec_inside("var(--c, red)"@),
        spec_inside("rotate(45)"@),
        spec_inside("a*b/c"@),
        spec_inside("curl"@),
        spec_inside("url"@),
        spec_inside("'Source Sans 3', serif"@),
        !spec_inside("url(a.svg#b)"@),
        !spec_inside("url(https://example.org/#a)"@),
        !spec_inside("url(\"https://example.org/\")"@),
        !spec_inside("uRL(//example.org)"@),
        !spec_inside("url(file:///home/me/a.png)"@),
        !spec_inside("url()"@),
        !spec_inside("url("@),
        !spec_inside("url(\"\"#a)"@),
        !spec_inside("url(\" #a\")"@),
        !spec_inside("url(#a) url(b)"@),
        !spec_inside("url( #a)"@),
        !spec_inside("url(data:image/png;base64,AA==)"@),
        !spec_inside("red /* me */"@),
        !spec_inside("u\\72l(x)"@),
        !spec_inside("\\a"@),
        !spec_inside("src(\"a\")"@),
        !spec_inside("image(\"a\")"@),
        !spec_inside("IMAGE-SET(\"a.png\" 1x)"@),
        !spec_inside("-webkit-image-set(\"a.png\" 1x)"@),
        !spec_inside("rgb(1} .zqseed{stroke:url(#a)"@),
        !spec_inside("{"@),
        !spec_inside("}"@),
        !spec_inside("'a} .zqseed{'"@),
        !spec_inside("rgb(1{#a)"@),
        !spec_inside("url(#a) }"@),
{
    hide(spec_inside);
    lemma_sg4_values_1();
    lemma_sg4_values_2();
    lemma_sg4_values_3();
    lemma_sg4_values_4();
    lemma_sg4_values_5();
}

/// SG-4 in values, part 1 of 5.
proof fn lemma_sg4_values_1()
    ensures
        spec_inside(""@),
        spec_inside("none"@),
        spec_inside("#1b2c3d"@),
        spec_inside("M0 0 L10,10 z"@),
        spec_inside("url(#a)"@),
        spec_inside("URL(#a)"@),
        spec_inside("Url( \"#a\" )"@),
        spec_inside("url('#a') #fff"@),
{
    hide(spec_inside);
    reveal_strlit("");
    lemma_plain_value(""@);
    reveal_strlit("none");
    lemma_plain_value("none"@);
    reveal_strlit("#1b2c3d");
    lemma_plain_value("#1b2c3d"@);
    reveal_strlit("M0 0 L10,10 z");
    lemma_plain_value("M0 0 L10,10 z"@);
    reveal_strlit("url(#a)");
    lemma_one_call("url(#a)"@, 3, 4);
    reveal_strlit("URL(#a)");
    lemma_one_call("URL(#a)"@, 3, 4);
    reveal_strlit("Url( \"#a\" )");
    lemma_one_call("Url( \"#a\" )"@, 3, 5);
    reveal_strlit("url('#a') #fff");
    lemma_one_call("url('#a') #fff"@, 3, 4);
}

/// SG-4 in values, part 2 of 5.
proof fn lemma_sg4_values_2()
    ensures
        spec_inside("url(\n\t#a)"@),
        spec_inside("light-dark(#fff, #000)"@),
        spec_inside("var(--c, red)"@),
        spec_inside("rotate(45)"@),
        spec_inside("a*b/c"@),
        spec_inside("curl"@),
        spec_inside("url"@),
        spec_inside("'Source Sans 3', serif"@),
{
    hide(spec_inside);
    reveal_strlit("url(\n\t#a)");
    lemma_one_call("url(\n\t#a)"@, 3, 6);
    reveal_strlit("light-dark(#fff, #000)");
    lemma_one_call("light-dark(#fff, #000)"@, 10, 11);
    reveal_strlit("var(--c, red)");
    lemma_one_call("var(--c, red)"@, 3, 4);
    reveal_strlit("rotate(45)");
    lemma_one_call("rotate(45)"@, 6, 7);
    reveal_strlit("a*b/c");
    lemma_sg4_by_places("a*b/c"@);
    reveal_strlit("curl");
    lemma_plain_value("curl"@);
    reveal_strlit("url");
    lemma_plain_value("url"@);
    reveal_strlit("'Source Sans 3', serif");
    lemma_plain_value("'Source Sans 3', serif"@);
}

/// SG-4 in values, part 3 of 5.
proof fn lemma_sg4_values_3()
    ensures
        !spec_inside("url(a.svg#b)"@),
        !spec_inside("url(https://example.org/#a)"@),
        !spec_inside("url(\"https://example.org/\")"@),
        !spec_inside("uRL(//example.org)"@),
        !spec_inside("url(file:///home/me/a.png)"@),
        !spec_inside("url()"@),
        !spec_inside("url("@),
        !spec_inside("url(\"\"#a)"@),
        !spec_inside("url(\" #a\")"@),
        !spec_inside("url(#a) url(b)"@),
{
    hide(spec_inside);
    reveal_strlit("url(a.svg#b)");
    lemma_leads_out("url(a.svg#b)"@, 3, 4);
    reveal_strlit("url(https://example.org/#a)");
    lemma_leads_out("url(https://example.org/#a)"@, 3, 4);
    reveal_strlit("url(\"https://example.org/\")");
    lemma_leads_out("url(\"https://example.org/\")"@, 3, 4);
    reveal_strlit("uRL(//example.org)");
    lemma_leads_out("uRL(//example.org)"@, 3, 4);
    reveal_strlit("url(file:///home/me/a.png)");
    lemma_leads_out("url(file:///home/me/a.png)"@, 3, 4);
    reveal_strlit("url()");
    lemma_leads_out("url()"@, 3, 4);
    reveal_strlit("url(");
    lemma_leads_out("url("@, 3, 4);
    reveal_strlit("url(\"\"#a)");
    lemma_leads_out("url(\"\"#a)"@, 3, 4);
    reveal_strlit("url(\" #a\")");
    lemma_leads_out("url(\" #a\")"@, 3, 4);
    reveal_strlit("url(#a) url(b)");
    lemma_leads_out("url(#a) url(b)"@, 11, 12);
}

/// SG-4 in values, part 4 of 5.
proof fn lemma_sg4_values_4()
    ensures
        !spec_inside("url( #a)"@),
        !spec_inside("url(data:image/png;base64,AA==)"@),
        !spec_inside("red /* me */"@),
        !spec_inside("u\\72l(x)"@),
        !spec_inside("\\a"@),
        !spec_inside("src(\"a\")"@),
        !spec_inside("image(\"a\")"@),
        !spec_inside("IMAGE-SET(\"a.png\" 1x)"@),
        !spec_inside("-webkit-image-set(\"a.png\" 1x)"@),
{
    hide(spec_inside);
    reveal_strlit("url( #a)");
    lemma_leads_out("url( #a)"@, 3, 4);
    reveal_strlit("url(data:image/png;base64,AA==)");
    lemma_leads_out("url(data:image/png;base64,AA==)"@, 3, 4);
    reveal_strlit("red /* me */");
    lemma_sg4_by_places("red /* me */"@);
    assert("red /* me */"@[5] == '*');
    reveal_strlit("u\\72l(x)");
    lemma_sg4_by_places("u\\72l(x)"@);
    assert("u\\72l(x)"@[1] == '\\');
    reveal_strlit("\\a");
    lemma_sg4_by_places("\\a"@);
    assert("\\a"@[0] == '\\');
    reveal_strlit("src(\"a\")");
    lemma_sg4_by_places("src(\"a\")"@);
    assert("src(\"a\")"@[3] == '(');
    reveal_strlit("image(\"a\")");
    lemma_sg4_by_places("image(\"a\")"@);
    assert("image(\"a\")"@[5] == '(');
    reveal_strlit("IMAGE-SET(\"a.png\" 1x)");
    lemma_sg4_by_places("IMAGE-SET(\"a.png\" 1x)"@);
    assert("IMAGE-SET(\"a.png\" 1x)"@[9] == '(');
    reveal_strlit("-webkit-image-set(\"a.png\" 1x)");
    lemma_sg4_by_places("-webkit-image-set(\"a.png\" 1x)"@);
    assert("-webkit-image-set(\"a.png\" 1x)"@[17] == '(');
}

/// SG-4 in values, part 5 of 5: braces. The first is what `simplecss` 0.2.2 gives
/// as the `fill` of `rect{fill:rgb(1} .zqseed{stroke:url(#a)}`.
proof fn lemma_sg4_values_5()
    ensures
        !spec_inside("rgb(1} .zqseed{stroke:url(#a)"@),
        !spec_inside("{"@),
        !spec_inside("}"@),
        !spec_inside("'a} .zqseed{'"@),
        !spec_inside("rgb(1{#a)"@),
        !spec_inside("url(#a) }"@),
{
    hide(spec_inside);
    reveal_strlit("rgb(1} .zqseed{stroke:url(#a)");
    lemma_sg4_by_places("rgb(1} .zqseed{stroke:url(#a)"@);
    assert("rgb(1} .zqseed{stroke:url(#a)"@[5] == '}');
    reveal_strlit("{");
    lemma_sg4_by_places("{"@);
    assert("{"@[0] == '{');
    reveal_strlit("}");
    lemma_sg4_by_places("}"@);
    assert("}"@[0] == '}');
    reveal_strlit("'a} .zqseed{'");
    lemma_sg4_by_places("'a} .zqseed{'"@);
    assert("'a} .zqseed{'"@[2] == '}');
    reveal_strlit("rgb(1{#a)");
    lemma_sg4_by_places("rgb(1{#a)"@);
    assert("rgb(1{#a)"@[5] == '{');
    reveal_strlit("url(#a) }");
    lemma_sg4_by_places("url(#a) }"@);
    assert("url(#a) }"@[8] == '}');
}

/// SG-4. Both readings of a value are one, and no ASCII case counts.
pub proof fn lemma_sg4_by_places(value: Seq<char>)
    ensures
        spec_inside(value) <==> names_nothing_outside(value),
        spec_inside(spec_folded(value)) == spec_inside(value),
{
    let small = spec_folded(value);
    lemma_places_of_folded(value);
    if spec_inside(value) {
        lemma_places_one_way(value);
    }
    if names_nothing_outside(value) {
        lemma_places_other_way(value);
    }
    if spec_inside(small) {
        lemma_places_one_way(small);
    }
    if names_nothing_outside(small) {
        lemma_places_other_way(small);
    }
}

/// SG-5 in values: properties that draw, and others: another program's notes,
/// what runs or loads, what moves, a variable, an attribute that is no property,
/// and kept ones written otherwise. Of a kept one the value counts.
pub proof fn lemma_sg5_properties_in_values()
    ensures
        spec_svg_property("fill"@, "1"@),
        spec_svg_property("stroke"@, "1"@),
        spec_svg_property("stroke-width"@, "1"@),
        spec_svg_property("opacity"@, "1"@),
        spec_svg_property("display"@, "1"@),
        spec_svg_property("font-family"@, "1"@),
        spec_svg_property("font"@, "1"@),
        spec_svg_property("marker"@, "1"@),
        spec_svg_property("background"@, "1"@),
        spec_svg_property("background-color"@, "1"@),
        spec_svg_property("mask"@, "1"@),
        spec_svg_property("filter"@, "1"@),
        spec_svg_property("clip-path"@, "1"@),
        spec_svg_property("stop-color"@, "1"@),
        spec_svg_property("color"@, "1"@),
        spec_svg_property("transform"@, "1"@),
        spec_svg_property("mix-blend-mode"@, "1"@),
        spec_svg_property("isolation"@, "1"@),
        spec_svg_property("font-kerning"@, "1"@),
        !spec_svg_property("-inkscape-font-specification"@, "1"@),
        !spec_svg_property("-inkscape-stroke"@, "1"@),
        !spec_svg_property("inkscape-collect"@, "1"@),
        !spec_svg_property("-moz-binding"@, "1"@),
        !spec_svg_property("behavior"@, "1"@),
        !spec_svg_property("src"@, "1"@),
        !spec_svg_property("content"@, "1"@),
        !spec_svg_property("cursor"@, "1"@),
        !spec_svg_property("list-style-image"@, "1"@),
        !spec_svg_property("border-image"@, "1"@),
        !spec_svg_property("mask-image"@, "1"@),
        !spec_svg_property("background-image"@, "1"@),
        !spec_svg_property("--name"@, "1"@),
        !spec_svg_property("line-height"@, "1"@),
        !spec_svg_property("animation"@, "1"@),
        !spec_svg_property("transition"@, "1"@),
        !spec_svg_property("position"@, "1"@),
        !spec_svg_property("width"@, "1"@),
        !spec_svg_property("d"@, "1"@),
        !spec_svg_property("href"@, "1"@),
        !spec_svg_property("id"@, "1"@),
        !spec_svg_property("style"@, "1"@),
        !spec_svg_property("class"@, "1"@),
        !spec_svg_property("FILL"@, "1"@),
        !spec_svg_property("Fill"@, "1"@),
        !spec_svg_property(""@, "1"@),
        spec_svg_property("fill"@, "url(#a)"@),
        spec_svg_property("background"@, "light-dark(#fff, #000)"@),
        !spec_svg_property("fill"@, "url(a.svg#b)"@),
        !spec_svg_property("background"@, "url(file:///home/me/a.png)"@),
        !spec_svg_property("background"@, "IMAGE-SET(\"a.png\" 1x)"@),
        !spec_svg_property("fill"@, "rgb(1} .zqseed{stroke:url(#a)"@),
        !spec_svg_property("font-family"@, "'a} .zqseed{'"@),
{
    reveal_strlit("1");
    lemma_plain_value("1"@);
    lemma_sg4_values_in_values();
    assert(SVG_PRESENTATION@[12]@ == "fill"@);
    assert(SVG_PRESENTATION@[43]@ == "stroke"@);
    assert(SVG_PRESENTATION@[50]@ == "stroke-width"@);
    assert(SVG_PRESENTATION@[37]@ == "opacity"@);
    assert(SVG_PRESENTATION@[10]@ == "display"@);
    assert(SVG_PRESENTATION@[18]@ == "font-family"@);
    assert(SVG_STYLE_ONLY@[1]@ == "font"@);
    assert(SVG_STYLE_ONLY@[4]@ == "marker"@);
    assert(SVG_STYLE_ONLY@[0]@ == "background"@);
    assert(SVG_PRESENTATION@[1]@ == "background-color"@);
    assert(SVG_PRESENTATION@[35]@ == "mask"@);
    assert(SVG_PRESENTATION@[15]@ == "filter"@);
    assert(SVG_PRESENTATION@[3]@ == "clip-path"@);
    assert(SVG_PRESENTATION@[41]@ == "stop-color"@);
    assert(SVG_PRESENTATION@[5]@ == "color"@);
    assert(SVG_PRESENTATION@[55]@ == "transform"@);
    assert(SVG_STYLE_ONLY@[5]@ == "mix-blend-mode"@);
    assert(SVG_STYLE_ONLY@[3]@ == "isolation"@);
    assert(SVG_STYLE_ONLY@[2]@ == "font-kerning"@);
    lemma_sg5_no_property_1();
    lemma_sg5_no_property_2();
}

/// SG-5. Whether a property is one that is kept, by its name.
spec fn is_property(name: Seq<char>) -> bool {
    spec_listed(SVG_PRESENTATION@, name) || spec_listed(SVG_STYLE_ONLY@, name)
}

/// SG-5. Properties that are not kept, part 1 of 2.
proof fn lemma_sg5_no_property_1()
    ensures
        !is_property("-inkscape-font-specification"@),
        !is_property("-inkscape-stroke"@),
        !is_property("inkscape-collect"@),
        !is_property("-moz-binding"@),
        !is_property("behavior"@),
        !is_property("src"@),
        !is_property("content"@),
        !is_property("cursor"@),
        !is_property("list-style-image"@),
        !is_property("border-image"@),
        !is_property("mask-image"@),
        !is_property("background-image"@),
        !is_property("--name"@),
{
}

/// SG-5. Properties that are not kept, part 2 of 2.
proof fn lemma_sg5_no_property_2()
    ensures
        !is_property("line-height"@),
        !is_property("animation"@),
        !is_property("transition"@),
        !is_property("position"@),
        !is_property("width"@),
        !is_property("d"@),
        !is_property("href"@),
        !is_property("id"@),
        !is_property("style"@),
        !is_property("class"@),
        !is_property("FILL"@),
        !is_property("Fill"@),
        !is_property(""@),
{
}

/// SG-2, SG-5. A presentation attribute and the property of its name are kept
/// alike, whatever the value: what an editor writes in the one way or the other
/// makes no difference.
pub proof fn lemma_sg5_an_attribute_and_its_property(
    i: int,
    element: Seq<char>,
    value: Seq<char>,
    referred: bool,
)
    requires
        0 <= i < SVG_PRESENTATION@.len(),
    ensures
        ({
            let name = SVG_PRESENTATION@[i]@;
            spec_svg_property(name, value) <==> spec_svg_attribute(
                element,
                name,
                value,
                referred,
            ) is Keep
        }),
{
}

/// SG-6 in values, with the default setting of 2048: an SVG that gives itself no
/// size, icons, one at each side of the least, drawings up to the setting, and
/// one larger than it; a setting below the least; the largest setting there is,
/// which the process can't draw; and numbers no file says.
pub proof fn lemma_sg6_sides_in_values()
    ensures
        spec_svg_side(0, 2_048) == 512,
        spec_svg_side(24, 2_048) == 512,
        spec_svg_side(255, 2_048) == 512,
        spec_svg_side(256, 2_048) == 512,
        spec_svg_side(257, 2_048) == 514,
        spec_svg_side(800, 2_048) == 1_600,
        spec_svg_side(1_024, 2_048) == 2_048,
        spec_svg_side(1_025, 2_048) == 2_048,
        spec_svg_side(3_840, 2_048) == 2_048,
        spec_svg_side(24, 300) == 300,
        spec_svg_side(24, 1) == 1,
        spec_svg_side(24, 0) == 1,
        spec_svg_side(3_840, 16_384) == 7_680,
        spec_svg_side(4_096, 16_384) == 8_192,
        spec_svg_side(5_000, 16_384) == 8_192,
        spec_svg_side(u32::MAX as int, u32::MAX as int) == 8_192,
{
}

/// SG-6. A larger SVG gets no smaller picture, nor does a larger setting give
/// one; and every picture may be asked for as a drawing (DS-1).
pub proof fn lemma_sg6_larger_gives_no_smaller(own: int, more: int, most: int, higher: int)
    requires
        0 <= own <= more,
        0 <= most <= higher,
    ensures
        spec_svg_side(own, most) <= spec_svg_side(more, higher),
        1 <= spec_svg_side(own, most) <= 8_192,
{
}

/// SG-7 in values: names and types, each by itself and against the other.
pub proof fn lemma_sg7_claims_in_values()
    ensures
        ({
            let claims = |name: &str, declared: &str| spec_claims_drawing(name@, declared@);
            &&& claims("drawing.svg", "")
            &&& claims("DRAWING.SVG", "application/octet-stream")
            &&& claims("a.b.Svg", "text/xml")
            &&& claims(".svg", "")
            &&& claims("report", "image/svg+xml")
            &&& claims("photo.png", "Image/svg+XML; charset=utf-8")
            &&& !claims("drawing.svg.txt", "")
            &&& !claims("drawing.svgz", "")
            &&& !claims("drawing.svg ", "")
            &&& !claims("svg", "")
            &&& !claims("drawing", "")
            &&& !claims("drawing.xml", "text/xml")
            &&& !claims("photo.png", "image/png")
            &&& !claims("", "")
            &&& !claims("a.sv", "image/svg")
        }),
{
    reveal_strlit("drawing.svg");
    reveal_strlit("DRAWING.SVG");
    reveal_strlit("a.b.Svg");
    reveal_strlit(".svg");
    reveal_strlit("report");
    reveal_strlit("photo.png");
    reveal_strlit("drawing.svg.txt");
    reveal_strlit("drawing.svgz");
    reveal_strlit("drawing.svg ");
    reveal_strlit("svg");
    reveal_strlit("drawing");
    reveal_strlit("drawing.xml");
    reveal_strlit("");
    reveal_strlit("a.sv");
    reveal_strlit("application/octet-stream");
    reveal_strlit("text/xml");
    reveal_strlit("image/svg+xml");
    reveal_strlit("Image/svg+XML; charset=utf-8");
    reveal_strlit("image/png");
    reveal_strlit("image/svg");
    lemma_ds7_types_in_values();
    lemma_sg7_a_drawing_is_a_text("drawing.svg"@, ""@);
    lemma_sg7_a_drawing_is_a_text("DRAWING.SVG"@, "application/octet-stream"@);
    lemma_sg7_a_drawing_is_a_text("a.b.Svg"@, "text/xml"@);
    lemma_sg7_a_drawing_is_a_text(".svg"@, ""@);
    lemma_sg7_a_drawing_is_a_text("report"@, "image/svg+xml"@);
    lemma_sg7_a_drawing_is_a_text("photo.png"@, "Image/svg+XML; charset=utf-8"@);
    lemma_sg7_a_drawing_is_a_text("drawing.svg.txt"@, ""@);
    lemma_sg7_a_drawing_is_a_text("drawing.svgz"@, ""@);
    lemma_sg7_a_drawing_is_a_text("drawing.svg "@, ""@);
    lemma_sg7_a_drawing_is_a_text("svg"@, ""@);
    lemma_sg7_a_drawing_is_a_text("drawing"@, ""@);
    lemma_sg7_a_drawing_is_a_text("drawing.xml"@, "text/xml"@);
    lemma_sg7_a_drawing_is_a_text("photo.png"@, "image/png"@);
    lemma_sg7_a_drawing_is_a_text(""@, ""@);
    lemma_sg7_a_drawing_is_a_text("a.sv"@, "image/svg"@);
}

/// SG-7. By places; and whatever claims to be a drawing claims to be a text, so
/// that its source can stand on the card instead.
pub proof fn lemma_sg7_a_drawing_is_a_text(name: Seq<char>, declared: Seq<char>)
    ensures
        spec_claims_drawing(name, declared) <==> ends_in_svg(name) || spec_declares_drawing(
            declared,
        ),
        spec_claims_drawing(name, declared) ==> !(spec_text_claim(name, declared) is Nothing),
{
    lemma_svg_name(name);
    lemma_drawing_type(declared);
    if spec_claims_drawing(name, declared) {
        lemma_a_drawing_is_a_text(name, declared);
    }
}

/// The words of SG-4 and the types of SG-3, letter by letter.
proof fn lemma_heads()
    ensures
        SVG_ADDRESSES@[0]@ == seq!['u', 'r', 'l', '('],
        SVG_ADDRESSES@[1]@ == seq!['s', 'r', 'c', '('],
        SVG_ADDRESSES@[2]@ == seq!['i', 'm', 'a', 'g', 'e', '('],
        SVG_ADDRESSES@[3]@ == seq!['i', 'm', 'a', 'g', 'e', '-', 's', 'e', 't', '('],
{
    reveal_strlit("url(");
    reveal_strlit("src(");
    reveal_strlit("image(");
    reveal_strlit("image-set(");
    assert("url("@ =~= seq!['u', 'r', 'l', '(']);
    assert("src("@ =~= seq!['s', 'r', 'c', '(']);
    assert("image("@ =~= seq!['i', 'm', 'a', 'g', 'e', '(']);
    assert("image-set("@ =~= seq!['i', 'm', 'a', 'g', 'e', '-', 's', 'e', 't', '(']);
}

/// A word stands at a place exactly when each of its letters does, there or as
/// its capital.
proof fn lemma_word_at(value: Seq<char>, word: Seq<char>, at: int)
    ensures
        spec_word_at(value, word, at) <==> {
            &&& 0 <= at && at + word.len() <= value.len()
            &&& forall|k: int|
                0 <= k < word.len() ==> spec_small(value[at + k]) == #[trigger] word[k]
        },
{
    if 0 <= at && at + word.len() <= value.len() {
        let part = spec_folded(value.subrange(at, at + word.len()));
        if forall|k: int| 0 <= k < word.len() ==> spec_small(value[at + k]) == #[trigger] word[k] {
            assert(part =~= word);
        }
        if part == word {
            assert forall|k: int| 0 <= k < word.len() implies spec_small(value[at + k])
                == #[trigger] word[k] by {
                assert(part[k] == word[k]);
            }
        }
    }
}

/// What is left of a text that begins with so much white space and no more.
proof fn lemma_without_white(text: Seq<char>, count: int)
    requires
        0 <= count <= text.len(),
        forall|k: int| 0 <= k < count ==> spec_svg_white(#[trigger] text[k]),
        count < text.len() ==> !spec_svg_white(text[count]),
    ensures
        spec_without_white(text) == text.skip(count),
    decreases count,
{
    if count > 0 {
        lemma_without_white(text.drop_first(), count - 1);
        assert(text.drop_first().skip(count - 1) =~= text.skip(count));
    } else {
        assert(text.skip(0) =~= text);
    }
}

/// How much white space a text begins with.
proof fn lemma_white_ends(text: Seq<char>, from: int) -> (count: int)
    requires
        0 <= from <= text.len(),
        forall|k: int| 0 <= k < from ==> spec_svg_white(#[trigger] text[k]),
    ensures
        from <= count <= text.len(),
        forall|k: int| 0 <= k < count ==> spec_svg_white(#[trigger] text[k]),
        count < text.len() ==> !spec_svg_white(text[count]),
    decreases text.len() - from,
{
    if from < text.len() && spec_svg_white(text[from]) {
        lemma_white_ends(text, from + 1)
    } else {
        from
    }
}

/// What follows an opening parenthesis points into the file by the walk exactly
/// when it does by places.
proof fn lemma_points_by_places(value: Seq<char>, open: int)
    requires
        0 <= open < value.len(),
    ensures
        spec_points_inside(value.skip(open + 1)) <==> exists|hash: int| #[trigger]
            leads_inside(value, open, hash),
{
    let rest = value.skip(open + 1);
    let count = lemma_white_ends(rest, 0);
    lemma_without_white(rest, count);
    let text = rest.skip(count);
    assert forall|k: int| 0 <= k < count implies spec_svg_white(#[trigger] value[open + 1 + k]) by {
        assert(rest[k] == value[open + 1 + k]);
    }
    if count < rest.len() {
        assert(rest[count] == value[open + 1 + count]);
        assert(text[0] == value[open + 1 + count]);
    }
    if spec_points_inside(rest) {
        let hash = if text[0] == '"' || text[0] == '\'' {
            assert(text.drop_first()[0] == value[open + 2 + count]);
            open + 2 + count
        } else {
            open + 1 + count
        };
        assert forall|k: int| open < k < hash implies {
            ||| #[trigger] value[k] == ' '
            ||| value[k] == '\t'
            ||| value[k] == '\n'
            ||| value[k] == '\u{c}'
            ||| value[k] == '\r'
            ||| k == hash - 1 && (value[k] == '"' || value[k] == '\'')
        } by {
            if k < open + 1 + count {
                assert(spec_svg_white(value[open + 1 + (k - open - 1)]));
            }
        }
        assert(leads_inside(value, open, hash));
    }
    if exists|hash: int| #[trigger] leads_inside(value, open, hash) {
        let hash = choose|hash: int| #[trigger] leads_inside(value, open, hash);
        let first = open + 1 + count;
        if first > hash {
            assert(spec_svg_white(value[open + 1 + (hash - open - 1)]));
        } else if first < hash {
            assert(!spec_svg_white(value[first]));
            assert(text.drop_first()[0] == value[first + 1]);
        }
    }
}

/// A value without a backslash, a brace, an asterisk and an opening parenthesis
/// names nothing at all.
proof fn lemma_plain_value(value: Seq<char>)
    requires
        forall|k: int|
            0 <= k < value.len() ==> #[trigger] value[k] != '\\' && value[k] != '{' && value[k]
                != '}' && value[k] != '*' && value[k] != '(',
    ensures
        spec_inside(value),
{
    lemma_sg4_by_places(value);
}

/// The two readings of an address that holds a picture are one (SG-3).
proof fn lemma_picture(value: Seq<char>)
    ensures
        spec_picture(value) <==> holds_picture(value),
{
    reveal_strlit("data:image/gif");
    reveal_strlit("data:image/jpeg");
    reveal_strlit("data:image/jpg");
    reveal_strlit("data:image/png");
    reveal_strlit("data:image/webp");
    reveal_strlit("DATA:IMAGE/GIF");
    reveal_strlit("DATA:IMAGE/JPEG");
    reveal_strlit("DATA:IMAGE/JPG");
    reveal_strlit("DATA:IMAGE/PNG");
    reveal_strlit("DATA:IMAGE/WEBP");
    lemma_head(value, "data:image/gif"@, "DATA:IMAGE/GIF"@);
    lemma_head(value, "data:image/jpeg"@, "DATA:IMAGE/JPEG"@);
    lemma_head(value, "data:image/jpg"@, "DATA:IMAGE/JPG"@);
    lemma_head(value, "data:image/png"@, "DATA:IMAGE/PNG"@);
    lemma_head(value, "data:image/webp"@, "DATA:IMAGE/WEBP"@);
    assert(SVG_PICTURES@[0]@ == "data:image/gif"@);
    assert(SVG_PICTURES@[1]@ == "data:image/jpeg"@);
    assert(SVG_PICTURES@[2]@ == "data:image/jpg"@);
    assert(SVG_PICTURES@[3]@ == "data:image/png"@);
    assert(SVG_PICTURES@[4]@ == "data:image/webp"@);
}

/// A value begins with a word in any case exactly when each character is the
/// word's or its capital's.
proof fn lemma_head(value: Seq<char>, small: Seq<char>, capital: Seq<char>)
    requires
        small.len() == capital.len(),
        forall|k: int|
            0 <= k < small.len() ==> !('A' <= #[trigger] small[k] <= 'Z') && if 'a' <= small[k]
                <= 'z' {
                capital[k] as int + 32 == small[k] as int
            } else {
                capital[k] == small[k]
            },
    ensures
        spec_word_at(value, small, 0) <==> begins_in(value, small, capital),
{
    lemma_word_at(value, small, 0);
    if begins_in(value, small, capital) {
        assert forall|k: int| 0 <= k < small.len() implies spec_small(value[0 + k])
            == #[trigger] small[k] by {
            assert(value[k] == small[k] || value[k] == capital[k]);
        }
    }
    if spec_word_at(value, small, 0) {
        assert forall|k: int| 0 <= k < small.len() implies #[trigger] value[k] == small[k]
            || value[k] == capital[k] by {
            assert(spec_small(value[0 + k]) == small[k]);
        }
    }
}

/// SG-4. What names nothing outside by what begins where does by places.
proof fn lemma_places_one_way(value: Seq<char>)
    requires
        spec_inside(value),
    ensures
        names_nothing_outside(value),
{
    lemma_heads();
    reveal_strlit("/*");
    assert forall|k: int| 0 <= k < value.len() implies #[trigger] value[k] != '\\' && value[k]
        != '{' && value[k] != '}' by {
        if value[k] == '\\' {
            assert(value.contains('\\'));
        }
        if value[k] == '{' {
            assert(value.contains('{'));
        }
        if value[k] == '}' {
            assert(value.contains('}'));
        }
    }
    assert forall|k: int| 0 <= k < value.len() && #[trigger] value[k] == '*' implies !letter_before(
        value,
        k,
        '/',
        '/',
    ) by {
        lemma_word_at(value, "/*"@, k - 1);
    }
    assert forall|open: int| 0 <= open < value.len() && #[trigger] value[open] == '(' implies {
        &&& letters_before(value, open, seq!['u', 'r', 'l']) ==> exists|hash: int| #[trigger]
            leads_inside(value, open, hash)
        &&& !letters_before(value, open, seq!['s', 'r', 'c'])
        &&& !letters_before(value, open, seq!['i', 'm', 'a', 'g', 'e'])
        &&& !letters_before(value, open, seq!['i', 'm', 'a', 'g', 'e', '-', 's', 'e', 't'])
    } by {
        lemma_word_ends(value, SVG_ADDRESSES@[0]@, open);
        lemma_word_ends(value, SVG_ADDRESSES@[1]@, open);
        lemma_word_ends(value, SVG_ADDRESSES@[2]@, open);
        lemma_word_ends(value, SVG_ADDRESSES@[3]@, open);
        lemma_points_by_places(value, open);
        assert(SVG_ADDRESSES@[0]@.drop_last() =~= seq!['u', 'r', 'l']);
        assert(SVG_ADDRESSES@[1]@.drop_last() =~= seq!['s', 'r', 'c']);
        assert(SVG_ADDRESSES@[2]@.drop_last() =~= seq!['i', 'm', 'a', 'g', 'e']);
        assert(SVG_ADDRESSES@[3]@.drop_last() =~= seq![
            'i',
            'm',
            'a',
            'g',
            'e',
            '-',
            's',
            'e',
            't',
        ]);
    }
    lemma_letters(value);
}

/// SG-4. And the other way about.
proof fn lemma_places_other_way(value: Seq<char>)
    requires
        names_nothing_outside(value),
    ensures
        spec_inside(value),
{
    lemma_heads();
    reveal_strlit("/*");
    lemma_letters(value);
    assert forall|at: int| !#[trigger] spec_word_at(value, "/*"@, at) by {
        lemma_word_at(value, "/*"@, at);
        if spec_word_at(value, "/*"@, at) {
            assert(spec_small(value[at + 0]) == "/*"@[0]);
            assert(spec_small(value[at + 1]) == "/*"@[1]);
            assert(value[at + 1] == '*');
        }
    }
    assert forall|i: int, at: int|
        0 <= i < SVG_ADDRESSES@.len() && #[trigger] spec_word_at(
            value,
            SVG_ADDRESSES@[i]@,
            at,
        ) implies i == 0 && spec_points_inside(value.skip(at + SVG_ADDRESSES@[0]@.len())) by {
        let word = SVG_ADDRESSES@[i]@;
        let open = at + word.len() - 1;
        lemma_word_at(value, word, at);
        assert(spec_small(value[at + (word.len() - 1)]) == word[word.len() - 1]);
        assert(value[open] == '(');
        lemma_word_ends(value, word, open);
        lemma_points_by_places(value, open);
        assert(SVG_ADDRESSES@[0]@.drop_last() =~= seq!['u', 'r', 'l']);
        assert(SVG_ADDRESSES@[1]@.drop_last() =~= seq!['s', 'r', 'c']);
        assert(SVG_ADDRESSES@[2]@.drop_last() =~= seq!['i', 'm', 'a', 'g', 'e']);
        assert(SVG_ADDRESSES@[3]@.drop_last() =~= seq![
            'i',
            'm',
            'a',
            'g',
            'e',
            '-',
            's',
            'e',
            't',
        ]);
        assert(i == 0 || i == 1 || i == 2 || i == 3);
    }
}

/// Whether the characters just before a place are those of a word in small
/// letters, each as it is or as its capital.
spec fn letters_before(value: Seq<char>, place: int, word: Seq<char>) -> bool {
    &&& word.len() <= place <= value.len()
    &&& forall|k: int|
        0 <= k < word.len() ==> spec_small(value[place - word.len() + k]) == #[trigger] word[k]
}

/// The four words of SG-4 letter by letter, as `names_nothing_outside` has them.
proof fn lemma_letters(value: Seq<char>)
    ensures
        forall|open: int|
            0 <= open < value.len() && #[trigger] value[open] == '(' ==> {
                &&& letters_before(value, open, seq!['u', 'r', 'l']) <==> {
                    &&& letter_before(value, open, 'l', 'L')
                    &&& letter_before(value, open - 1, 'r', 'R')
                    &&& letter_before(value, open - 2, 'u', 'U')
                }
                &&& letters_before(value, open, seq!['s', 'r', 'c']) <==> {
                    &&& letter_before(value, open, 'c', 'C')
                    &&& letter_before(value, open - 1, 'r', 'R')
                    &&& letter_before(value, open - 2, 's', 'S')
                }
                &&& letters_before(value, open, seq!['i', 'm', 'a', 'g', 'e']) <==> {
                    &&& letter_before(value, open, 'e', 'E')
                    &&& letter_before(value, open - 1, 'g', 'G')
                    &&& letter_before(value, open - 2, 'a', 'A')
                    &&& letter_before(value, open - 3, 'm', 'M')
                    &&& letter_before(value, open - 4, 'i', 'I')
                }
                &&& letters_before(value, open, seq!['i', 'm', 'a', 'g', 'e', '-', 's', 'e', 't'])
                    <==> {
                    &&& letter_before(value, open, 't', 'T')
                    &&& letter_before(value, open - 1, 'e', 'E')
                    &&& letter_before(value, open - 2, 's', 'S')
                    &&& letter_before(value, open - 3, '-', '-')
                    &&& letter_before(value, open - 4, 'e', 'E')
                    &&& letter_before(value, open - 5, 'g', 'G')
                    &&& letter_before(value, open - 6, 'a', 'A')
                    &&& letter_before(value, open - 7, 'm', 'M')
                    &&& letter_before(value, open - 8, 'i', 'I')
                }
            },
{
    assert forall|open: int| 0 <= open < value.len() && #[trigger] value[open] == '(' implies {
        &&& letters_before(value, open, seq!['u', 'r', 'l']) <==> {
            &&& letter_before(value, open, 'l', 'L')
            &&& letter_before(value, open - 1, 'r', 'R')
            &&& letter_before(value, open - 2, 'u', 'U')
        }
        &&& letters_before(value, open, seq!['s', 'r', 'c']) <==> {
            &&& letter_before(value, open, 'c', 'C')
            &&& letter_before(value, open - 1, 'r', 'R')
            &&& letter_before(value, open - 2, 's', 'S')
        }
        &&& letters_before(value, open, seq!['i', 'm', 'a', 'g', 'e']) <==> {
            &&& letter_before(value, open, 'e', 'E')
            &&& letter_before(value, open - 1, 'g', 'G')
            &&& letter_before(value, open - 2, 'a', 'A')
            &&& letter_before(value, open - 3, 'm', 'M')
            &&& letter_before(value, open - 4, 'i', 'I')
        }
        &&& letters_before(value, open, seq!['i', 'm', 'a', 'g', 'e', '-', 's', 'e', 't']) <==> {
            &&& letter_before(value, open, 't', 'T')
            &&& letter_before(value, open - 1, 'e', 'E')
            &&& letter_before(value, open - 2, 's', 'S')
            &&& letter_before(value, open - 3, '-', '-')
            &&& letter_before(value, open - 4, 'e', 'E')
            &&& letter_before(value, open - 5, 'g', 'G')
            &&& letter_before(value, open - 6, 'a', 'A')
            &&& letter_before(value, open - 7, 'm', 'M')
            &&& letter_before(value, open - 8, 'i', 'I')
        }
    } by {
        let url = seq!['u', 'r', 'l'];
        let src = seq!['s', 'r', 'c'];
        let image = seq!['i', 'm', 'a', 'g', 'e'];
        let set = seq!['i', 'm', 'a', 'g', 'e', '-', 's', 'e', 't'];
        assert(letters_before(value, open, url) ==> spec_small(value[open - 3 + 0]) == url[0]
            && spec_small(value[open - 3 + 1]) == url[1] && spec_small(value[open - 3 + 2])
            == url[2]);
        assert(letters_before(value, open, src) ==> spec_small(value[open - 3 + 0]) == src[0]
            && spec_small(value[open - 3 + 1]) == src[1] && spec_small(value[open - 3 + 2])
            == src[2]);
        assert(letters_before(value, open, image) ==> spec_small(value[open - 5 + 0]) == image[0]
            && spec_small(value[open - 5 + 1]) == image[1] && spec_small(value[open - 5 + 2])
            == image[2] && spec_small(value[open - 5 + 3]) == image[3] && spec_small(
            value[open - 5 + 4],
        ) == image[4]);
        assert(letters_before(value, open, set) ==> spec_small(value[open - 9 + 0]) == set[0]
            && spec_small(value[open - 9 + 1]) == set[1] && spec_small(value[open - 9 + 2])
            == set[2] && spec_small(value[open - 9 + 3]) == set[3] && spec_small(
            value[open - 9 + 4],
        ) == set[4] && spec_small(value[open - 9 + 5]) == set[5] && spec_small(value[open - 9 + 6])
            == set[6] && spec_small(value[open - 9 + 7]) == set[7] && spec_small(
            value[open - 9 + 8],
        ) == set[8]);
    }
}

/// A word that ends in an opening parenthesis stands where its letters stand
/// before one.
proof fn lemma_word_ends(value: Seq<char>, word: Seq<char>, open: int)
    requires
        word.len() > 0,
        word.last() == '(',
        0 <= open < value.len(),
        value[open] == '(',
    ensures
        spec_word_at(value, word, open + 1 - word.len()) <==> letters_before(
            value,
            open,
            word.drop_last(),
        ),
{
    let at = open + 1 - word.len();
    let letters = word.drop_last();
    lemma_word_at(value, word, at);
    if spec_word_at(value, word, at) {
        assert forall|k: int| 0 <= k < letters.len() implies spec_small(
            value[open - letters.len() + k],
        ) == #[trigger] letters[k] by {
            assert(spec_small(value[at + k]) == word[k]);
        }
    }
    if letters_before(value, open, letters) {
        assert forall|k: int| 0 <= k < word.len() implies spec_small(value[at + k])
            == #[trigger] word[k] by {
            if k < letters.len() {
                assert(spec_small(value[open - letters.len() + k]) == letters[k]);
            }
        }
    }
}

/// No ASCII case counts for the places of one address.
proof fn lemma_leads_of_folded(value: Seq<char>, open: int, hash: int)
    requires
        0 <= open,
    ensures
        leads_inside(spec_folded(value), open, hash) <==> leads_inside(value, open, hash),
{
    let small = spec_folded(value);
    if leads_inside(small, open, hash) {
        assert(small[hash] == spec_small(value[hash]));
        assert forall|k: int| open < k < hash implies {
            ||| #[trigger] value[k] == ' '
            ||| value[k] == '\t'
            ||| value[k] == '\n'
            ||| value[k] == '\u{c}'
            ||| value[k] == '\r'
            ||| k == hash - 1 && (value[k] == '"' || value[k] == '\'')
        } by {
            assert(small[k] == spec_small(value[k]));
        }
    }
}

/// No ASCII case counts for the reading by places.
proof fn lemma_places_of_folded(value: Seq<char>)
    ensures
        names_nothing_outside(spec_folded(value)) <==> names_nothing_outside(value),
{
    let small = spec_folded(value);
    assert forall|k: int| 0 <= k < value.len() implies #[trigger] small[k] == spec_small(
        value[k],
    ) by {}
    if names_nothing_outside(value) {
        assert forall|k: int| 0 <= k < small.len() implies #[trigger] small[k] != '\\' && small[k]
            != '{' && small[k] != '}' by {
            assert(value[k] != '\\' && value[k] != '{' && value[k] != '}');
        }
        assert forall|k: int|
            0 <= k < small.len() && #[trigger] small[k] == '*' implies !letter_before(
            small,
            k,
            '/',
            '/',
        ) by {
            assert(value[k] == '*');
        }
        assert forall|open: int|
            0 <= open < small.len() && #[trigger] small[open] == '(' && letter_before(
                small,
                open,
                'l',
                'L',
            ) && letter_before(small, open - 1, 'r', 'R') && letter_before(
                small,
                open - 2,
                'u',
                'U',
            ) implies exists|hash: int| #[trigger] leads_inside(small, open, hash) by {
            assert(value[open] == '(');
            let hash = choose|hash: int| #[trigger] leads_inside(value, open, hash);
            lemma_leads_of_folded(value, open, hash);
        }
        assert forall|open: int|
            0 <= open < small.len() && #[trigger] small[open] == '(' implies value[open]
            == '(' by {}
    }
    if names_nothing_outside(small) {
        assert forall|k: int| 0 <= k < value.len() implies #[trigger] value[k] != '\\' && value[k]
            != '{' && value[k] != '}' by {
            assert(small[k] != '\\' && small[k] != '{' && small[k] != '}');
        }
        assert forall|k: int|
            0 <= k < value.len() && #[trigger] value[k] == '*' implies !letter_before(
            value,
            k,
            '/',
            '/',
        ) by {
            assert(small[k] == '*');
        }
        assert forall|open: int|
            0 <= open < value.len() && #[trigger] value[open] == '(' implies small[open]
            == '(' by {}
        assert forall|open: int|
            0 <= open < value.len() && #[trigger] value[open] == '(' && letter_before(
                value,
                open,
                'l',
                'L',
            ) && letter_before(value, open - 1, 'r', 'R') && letter_before(
                value,
                open - 2,
                'u',
                'U',
            ) implies exists|hash: int| #[trigger] leads_inside(value, open, hash) by {
            assert(small[open] == '(');
            let hash = choose|hash: int| #[trigger] leads_inside(small, open, hash);
            lemma_leads_of_folded(value, open, hash);
        }
    }
}

/// What begins at a place is `#`, or a quote and then `#`.
spec fn is_led(value: Seq<char>, first: int) -> bool {
    ||| first < value.len() && value[first] == '#'
    ||| {
        &&& first + 1 < value.len()
        &&& value[first] == '"' || value[first] == '\''
        &&& value[first + 1] == '#'
    }
}

/// Where `url(` stands before a place.
spec fn is_url(value: Seq<char>, open: int) -> bool {
    &&& letter_before(value, open, 'l', 'L')
    &&& letter_before(value, open - 1, 'r', 'R')
    &&& letter_before(value, open - 2, 'u', 'U')
}

/// An address that begins at `first`, after white space alone.
proof fn lemma_led(value: Seq<char>, open: int, first: int)
    requires
        0 <= open < first <= value.len(),
        forall|k: int| open < k < first ==> spec_svg_white(#[trigger] value[k]),
        first < value.len() ==> !spec_svg_white(value[first]),
    ensures
        is_led(value, first) <==> exists|hash: int| #[trigger] leads_inside(value, open, hash),
{
    if is_led(value, first) {
        let hash = if value[first] == '#' {
            first
        } else {
            first + 1
        };
        assert(leads_inside(value, open, hash));
    }
    if exists|hash: int| #[trigger] leads_inside(value, open, hash) {
        let hash = choose|hash: int| #[trigger] leads_inside(value, open, hash);
        if hash < first {
            assert(spec_svg_white(value[hash]));
        } else if first < hash {
            assert(value[first] == '"' || value[first] == '\'');
        }
    }
}

/// A value with one opening parenthesis, and neither a backslash nor a brace nor an
/// asterisk.
proof fn lemma_one_call(value: Seq<char>, open: int, first: int)
    requires
        0 <= open < first <= value.len(),
        value[open] == '(',
        forall|k: int|
            0 <= k < value.len() ==> #[trigger] value[k] != '\\' && value[k] != '{' && value[k]
                != '}' && value[k] != '*' && (value[k] == '(' ==> k == open),
        forall|k: int| open < k < first ==> spec_svg_white(#[trigger] value[k]),
        first < value.len() ==> !spec_svg_white(value[first]),
        if is_url(value, open) {
            is_led(value, first)
        } else {
            &&& !letter_before(value, open, 'c', 'C')
            &&& !(letter_before(value, open, 'e', 'E') && letter_before(value, open - 1, 'g', 'G'))
            &&& !(letter_before(value, open, 't', 'T') && letter_before(value, open - 1, 'e', 'E'))
        },
    ensures
        spec_inside(value),
{
    lemma_led(value, open, first);
    lemma_sg4_by_places(value);
}

/// A value with a `url(` that leads out of the file.
proof fn lemma_leads_out(value: Seq<char>, open: int, first: int)
    requires
        0 <= open < first <= value.len(),
        value[open] == '(',
        is_url(value, open),
        forall|k: int| open < k < first ==> spec_svg_white(#[trigger] value[k]),
        first < value.len() ==> !spec_svg_white(value[first]),
        !is_led(value, first),
    ensures
        !spec_inside(value),
{
    lemma_led(value, open, first);
    lemma_sg4_by_places(value);
}

} // verus!
