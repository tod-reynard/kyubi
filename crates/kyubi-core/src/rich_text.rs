// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The rich-text sanitizer: a parsed `formatted_body` mapped onto kyubi's
//! rich-text model under an allowlist and limits.
//!
//! Component 16 of [verification.md](../../../docs/verification.md),
//! properties HS-1 to HS-9. Received HTML is never rendered as HTML
//! ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)).
//! An HTML parser in the shell turns `formatted_body` into a tree, the
//! shell writes that tree out as a flat list of [`HtmlToken`]s in document
//! order, and [`sanitize`] decides what of it is shown: which elements
//! become nodes of the model, which attributes survive, how deep the
//! result may nest, how many spans and bytes of text it may hold, and what
//! a message's colours become under the theme.
//!
//! The model is a tree of blocks and inlines, and [`sanitize`] writes it as
//! a flat list of [`RichToken`]s too: `Open` starts a node, `Close` ends
//! the innermost open one, and text runs, line breaks, rules and images are
//! leaves. Both lists are flat so that no function here recurses over the
//! input: a message nested ten thousand levels deep costs a counter, not a
//! stack. A text run names the input text it comes from and how many of its
//! bytes are kept; the shell slices the text there, on a character
//! boundary.
//!
//! [`sanitize`] is proved equal to one specification function,
//! `spec_sanitize`, and the properties are lemmas over that function.
//! A link whose target component 4's parser reads as a `matrix:` URI or an
//! `https://matrix.to/#/` link (ID-9, ID-12) becomes a Matrix link, which
//! the shell shows as a mention or opens in the app, and no other link does
//! (HS-3): a `matrix:` target the parser refuses is no link at all, and a
//! `matrix.to` target it refuses is an ordinary `https` link. A target that
//! component 141 reads as an app link, `kyubi://` and what follows, becomes an
//! app link (D710), which the shell shows in Kyubi and never hands to a
//! browser: such a target has none of the schemes of the other links.
//!
//! Text inside a spoiler is never kept outside one (HS-9): the last level
//! the nesting limit allows is kept for a spoiler, so a spoiler nested as
//! deep as the limit is still a spoiler. A result with nothing to draw (no
//! text but white space, no image, no rule) says so, and the shell then
//! shows `body` (HS-8).
#[cfg(verus_only)]
use crate::app_link::{spec_opens_kyubi, spec_parse};
use crate::ids::{MatrixUri, MxcUri};
#[cfg(verus_only)]
use crate::ids::{mxc_uri_ok, spec_parse_link};
use crate::registry::same_text;
use vstd::prelude::*;

verus! {

/// The linear values of the channel values 0 to 15.
#[verifier::opaque]
spec fn spec_linear_0(c: int) -> int {
    if c == 0 {
        0
    } else if c == 1 {
        3
    } else if c == 2 {
        6
    } else if c == 3 {
        9
    } else if c == 4 {
        12
    } else if c == 5 {
        15
    } else if c == 6 {
        18
    } else if c == 7 {
        21
    } else if c == 8 {
        24
    } else if c == 9 {
        27
    } else if c == 10 {
        30
    } else if c == 11 {
        33
    } else if c == 12 {
        37
    } else if c == 13 {
        40
    } else if c == 14 {
        44
    } else {
        48
    }
}

/// The linear values of the channel values 16 to 31.
#[verifier::opaque]
spec fn spec_linear_1(c: int) -> int {
    if c == 16 {
        52
    } else if c == 17 {
        56
    } else if c == 18 {
        60
    } else if c == 19 {
        65
    } else if c == 20 {
        70
    } else if c == 21 {
        75
    } else if c == 22 {
        80
    } else if c == 23 {
        86
    } else if c == 24 {
        91
    } else if c == 25 {
        97
    } else if c == 26 {
        103
    } else if c == 27 {
        110
    } else if c == 28 {
        116
    } else if c == 29 {
        123
    } else if c == 30 {
        130
    } else {
        137
    }
}

/// The linear values of the channel values 32 to 47.
#[verifier::opaque]
spec fn spec_linear_2(c: int) -> int {
    if c == 32 {
        144
    } else if c == 33 {
        152
    } else if c == 34 {
        160
    } else if c == 35 {
        168
    } else if c == 36 {
        176
    } else if c == 37 {
        185
    } else if c == 38 {
        194
    } else if c == 39 {
        203
    } else if c == 40 {
        212
    } else if c == 41 {
        222
    } else if c == 42 {
        232
    } else if c == 43 {
        242
    } else if c == 44 {
        252
    } else if c == 45 {
        262
    } else if c == 46 {
        273
    } else {
        284
    }
}

/// The linear values of the channel values 48 to 63.
#[verifier::opaque]
spec fn spec_linear_3(c: int) -> int {
    if c == 48 {
        296
    } else if c == 49 {
        307
    } else if c == 50 {
        319
    } else if c == 51 {
        331
    } else if c == 52 {
        343
    } else if c == 53 {
        356
    } else if c == 54 {
        369
    } else if c == 55 {
        382
    } else if c == 56 {
        395
    } else if c == 57 {
        409
    } else if c == 58 {
        423
    } else if c == 59 {
        437
    } else if c == 60 {
        452
    } else if c == 61 {
        467
    } else if c == 62 {
        482
    } else {
        497
    }
}

/// The linear values of the channel values 64 to 79.
#[verifier::opaque]
spec fn spec_linear_4(c: int) -> int {
    if c == 64 {
        513
    } else if c == 65 {
        529
    } else if c == 66 {
        545
    } else if c == 67 {
        561
    } else if c == 68 {
        578
    } else if c == 69 {
        595
    } else if c == 70 {
        612
    } else if c == 71 {
        630
    } else if c == 72 {
        648
    } else if c == 73 {
        666
    } else if c == 74 {
        685
    } else if c == 75 {
        704
    } else if c == 76 {
        723
    } else if c == 77 {
        742
    } else if c == 78 {
        762
    } else {
        782
    }
}

/// The linear values of the channel values 80 to 95.
#[verifier::opaque]
spec fn spec_linear_5(c: int) -> int {
    if c == 80 {
        802
    } else if c == 81 {
        823
    } else if c == 82 {
        844
    } else if c == 83 {
        865
    } else if c == 84 {
        887
    } else if c == 85 {
        908
    } else if c == 86 {
        931
    } else if c == 87 {
        953
    } else if c == 88 {
        976
    } else if c == 89 {
        999
    } else if c == 90 {
        1022
    } else if c == 91 {
        1046
    } else if c == 92 {
        1070
    } else if c == 93 {
        1095
    } else if c == 94 {
        1119
    } else {
        1144
    }
}

/// The linear values of the channel values 96 to 111.
#[verifier::opaque]
spec fn spec_linear_6(c: int) -> int {
    if c == 96 {
        1170
    } else if c == 97 {
        1195
    } else if c == 98 {
        1221
    } else if c == 99 {
        1248
    } else if c == 100 {
        1274
    } else if c == 101 {
        1301
    } else if c == 102 {
        1329
    } else if c == 103 {
        1356
    } else if c == 104 {
        1384
    } else if c == 105 {
        1413
    } else if c == 106 {
        1441
    } else if c == 107 {
        1470
    } else if c == 108 {
        1500
    } else if c == 109 {
        1529
    } else if c == 110 {
        1559
    } else {
        1590
    }
}

/// The linear values of the channel values 112 to 127.
#[verifier::opaque]
spec fn spec_linear_7(c: int) -> int {
    if c == 112 {
        1620
    } else if c == 113 {
        1651
    } else if c == 114 {
        1683
    } else if c == 115 {
        1714
    } else if c == 116 {
        1746
    } else if c == 117 {
        1779
    } else if c == 118 {
        1812
    } else if c == 119 {
        1845
    } else if c == 120 {
        1878
    } else if c == 121 {
        1912
    } else if c == 122 {
        1946
    } else if c == 123 {
        1981
    } else if c == 124 {
        2016
    } else if c == 125 {
        2051
    } else if c == 126 {
        2086
    } else {
        2122
    }
}

/// The linear values of the channel values 128 to 143.
#[verifier::opaque]
spec fn spec_linear_8(c: int) -> int {
    if c == 128 {
        2159
    } else if c == 129 {
        2195
    } else if c == 130 {
        2232
    } else if c == 131 {
        2270
    } else if c == 132 {
        2307
    } else if c == 133 {
        2346
    } else if c == 134 {
        2384
    } else if c == 135 {
        2423
    } else if c == 136 {
        2462
    } else if c == 137 {
        2502
    } else if c == 138 {
        2542
    } else if c == 139 {
        2582
    } else if c == 140 {
        2623
    } else if c == 141 {
        2664
    } else if c == 142 {
        2705
    } else {
        2747
    }
}

/// The linear values of the channel values 144 to 159.
#[verifier::opaque]
spec fn spec_linear_9(c: int) -> int {
    if c == 144 {
        2789
    } else if c == 145 {
        2831
    } else if c == 146 {
        2874
    } else if c == 147 {
        2918
    } else if c == 148 {
        2961
    } else if c == 149 {
        3005
    } else if c == 150 {
        3050
    } else if c == 151 {
        3095
    } else if c == 152 {
        3140
    } else if c == 153 {
        3185
    } else if c == 154 {
        3231
    } else if c == 155 {
        3278
    } else if c == 156 {
        3325
    } else if c == 157 {
        3372
    } else if c == 158 {
        3419
    } else {
        3467
    }
}

/// The linear values of the channel values 160 to 175.
#[verifier::opaque]
spec fn spec_linear_10(c: int) -> int {
    if c == 160 {
        3515
    } else if c == 161 {
        3564
    } else if c == 162 {
        3613
    } else if c == 163 {
        3663
    } else if c == 164 {
        3712
    } else if c == 165 {
        3763
    } else if c == 166 {
        3813
    } else if c == 167 {
        3864
    } else if c == 168 {
        3916
    } else if c == 169 {
        3968
    } else if c == 170 {
        4020
    } else if c == 171 {
        4072
    } else if c == 172 {
        4125
    } else if c == 173 {
        4179
    } else if c == 174 {
        4233
    } else {
        4287
    }
}

/// The linear values of the channel values 176 to 191.
#[verifier::opaque]
spec fn spec_linear_11(c: int) -> int {
    if c == 176 {
        4342
    } else if c == 177 {
        4397
    } else if c == 178 {
        4452
    } else if c == 179 {
        4508
    } else if c == 180 {
        4564
    } else if c == 181 {
        4621
    } else if c == 182 {
        4678
    } else if c == 183 {
        4735
    } else if c == 184 {
        4793
    } else if c == 185 {
        4851
    } else if c == 186 {
        4910
    } else if c == 187 {
        4969
    } else if c == 188 {
        5029
    } else if c == 189 {
        5089
    } else if c == 190 {
        5149
    } else {
        5210
    }
}

/// The linear values of the channel values 192 to 207.
#[verifier::opaque]
spec fn spec_linear_12(c: int) -> int {
    if c == 192 {
        5271
    } else if c == 193 {
        5333
    } else if c == 194 {
        5395
    } else if c == 195 {
        5457
    } else if c == 196 {
        5520
    } else if c == 197 {
        5583
    } else if c == 198 {
        5647
    } else if c == 199 {
        5711
    } else if c == 200 {
        5776
    } else if c == 201 {
        5841
    } else if c == 202 {
        5906
    } else if c == 203 {
        5972
    } else if c == 204 {
        6038
    } else if c == 205 {
        6105
    } else if c == 206 {
        6172
    } else {
        6240
    }
}

/// The linear values of the channel values 208 to 223.
#[verifier::opaque]
spec fn spec_linear_13(c: int) -> int {
    if c == 208 {
        6308
    } else if c == 209 {
        6376
    } else if c == 210 {
        6445
    } else if c == 211 {
        6514
    } else if c == 212 {
        6584
    } else if c == 213 {
        6654
    } else if c == 214 {
        6724
    } else if c == 215 {
        6795
    } else if c == 216 {
        6867
    } else if c == 217 {
        6939
    } else if c == 218 {
        7011
    } else if c == 219 {
        7084
    } else if c == 220 {
        7157
    } else if c == 221 {
        7231
    } else if c == 222 {
        7305
    } else {
        7379
    }
}

/// The linear values of the channel values 224 to 239.
#[verifier::opaque]
spec fn spec_linear_14(c: int) -> int {
    if c == 224 {
        7454
    } else if c == 225 {
        7529
    } else if c == 226 {
        7605
    } else if c == 227 {
        7682
    } else if c == 228 {
        7758
    } else if c == 229 {
        7835
    } else if c == 230 {
        7913
    } else if c == 231 {
        7991
    } else if c == 232 {
        8070
    } else if c == 233 {
        8148
    } else if c == 234 {
        8228
    } else if c == 235 {
        8308
    } else if c == 236 {
        8388
    } else if c == 237 {
        8469
    } else if c == 238 {
        8550
    } else {
        8632
    }
}

/// The linear values of the channel values 240 to 255.
#[verifier::opaque]
spec fn spec_linear_15(c: int) -> int {
    if c == 240 {
        8714
    } else if c == 241 {
        8796
    } else if c == 242 {
        8879
    } else if c == 243 {
        8963
    } else if c == 244 {
        9047
    } else if c == 245 {
        9131
    } else if c == 246 {
        9216
    } else if c == 247 {
        9301
    } else if c == 248 {
        9387
    } else if c == 249 {
        9473
    } else if c == 250 {
        9560
    } else if c == 251 {
        9647
    } else if c == 252 {
        9734
    } else if c == 253 {
        9823
    } else if c == 254 {
        9911
    } else {
        10000
    }
}

/// HS-7. The linear-light value of an 8-bit sRGB channel value, in
/// ten-thousandths: 0 for 0 and 10,000 for 255. The table is the sRGB
/// transfer function rounded to the nearest ten-thousandth.
#[verifier::opaque]
pub closed spec fn spec_linear(c: int) -> int {
    if c < 16 {
        spec_linear_0(c)
    } else if c < 32 {
        spec_linear_1(c)
    } else if c < 48 {
        spec_linear_2(c)
    } else if c < 64 {
        spec_linear_3(c)
    } else if c < 80 {
        spec_linear_4(c)
    } else if c < 96 {
        spec_linear_5(c)
    } else if c < 112 {
        spec_linear_6(c)
    } else if c < 128 {
        spec_linear_7(c)
    } else if c < 144 {
        spec_linear_8(c)
    } else if c < 160 {
        spec_linear_9(c)
    } else if c < 176 {
        spec_linear_10(c)
    } else if c < 192 {
        spec_linear_11(c)
    } else if c < 208 {
        spec_linear_12(c)
    } else if c < 224 {
        spec_linear_13(c)
    } else if c < 240 {
        spec_linear_14(c)
    } else {
        spec_linear_15(c)
    }
}

/// HS-7. The relative luminance of a colour, in hundred-millionths: WCAG's
/// 0.2126 R + 0.7152 G + 0.0722 B over the linear values of the channels.
/// Black is 0 and white is 100,000,000.
pub closed spec fn spec_luminance(colour: Rgb) -> int {
    2126 * spec_linear(colour.red as int) + 7152 * spec_linear(colour.green as int) + 722
        * spec_linear(colour.blue as int)
}

/// HS-7. Whether two colours have a contrast of at least 4.5:1, WCAG's
/// (L1 + 0.05) / (L2 + 0.05) with L1 the lighter, computed in integers:
/// 2 (L1 + 0.05) >= 9 (L2 + 0.05).
pub closed spec fn spec_contrast_ok(a: Rgb, b: Rgb) -> bool {
    let la = spec_luminance(a);
    let lb = spec_luminance(b);
    if la >= lb {
        2 * (la + 5_000_000) >= 9 * (lb + 5_000_000)
    } else {
        2 * (lb + 5_000_000) >= 9 * (la + 5_000_000)
    }
}

/// HS-7. Whether a colour is adjusted toward white: against a background
/// dark enough for white to reach 4.5:1. Against any other background
/// black reaches it.
pub closed spec fn spec_toward_white(against: Rgb) -> bool {
    spec_luminance(against) <= 18_333_333
}

/// A channel moved `step` eighths of the way to 255 or to 0.
pub closed spec fn spec_blend_channel(channel: int, toward_white: bool, step: int) -> int {
    if toward_white {
        channel + (255 - channel) * step / 8
    } else {
        channel * (8 - step) / 8
    }
}

/// HS-7. A colour moved `step` eighths of the way to white or to black.
/// Step 0 is the colour itself and step 8 is white or black.
pub closed spec fn spec_blend(colour: Rgb, toward_white: bool, step: int) -> Rgb {
    Rgb {
        red: spec_blend_channel(colour.red as int, toward_white, step) as u8,
        green: spec_blend_channel(colour.green as int, toward_white, step) as u8,
        blue: spec_blend_channel(colour.blue as int, toward_white, step) as u8,
    }
}

/// The first of the steps `step` to 8 that reaches 4.5:1, step 8 if no
/// earlier one does.
pub closed spec fn spec_adjust_from(colour: Rgb, against: Rgb, step: int) -> Rgb
    decreases 8 - step,
{
    let blended = spec_blend(colour, spec_toward_white(against), step);
    if step >= 8 || spec_contrast_ok(blended, against) {
        blended
    } else {
        spec_adjust_from(colour, against, step + 1)
    }
}

/// HS-7. A colour adjusted to a contrast of at least 4.5:1 against a
/// background: the colour itself when it has that contrast, and otherwise
/// the colour moved toward white or black, an eighth at a time, as far as
/// it takes.
pub closed spec fn spec_adjust(colour: Rgb, against: Rgb) -> Rgb {
    spec_adjust_from(colour, against, 0)
}

/// A byte with an ASCII capital letter made small, and every other byte
/// unchanged.
pub closed spec fn spec_fold(byte: u8) -> u8 {
    if 0x41 <= byte <= 0x5a {
        (byte + 0x20) as u8
    } else {
        byte
    }
}

/// Whether a text starts with a prefix, ASCII letters compared without
/// their case.
pub closed spec fn spec_starts_with(text: Seq<u8>, prefix: Seq<u8>) -> bool {
    &&& prefix.len() <= text.len()
    &&& forall|k: int|
        0 <= k < prefix.len() ==> spec_fold(text[k]) == spec_fold(#[trigger] prefix[k])
}

/// HS-2. Whether a link's target has one of the schemes a link may keep:
/// `https`, `http`, `ftp`, `mailto` or `magnet`, the scheme and its colon
/// at the very start, in any ASCII case. A `matrix:` target has none of
/// them (HS-3), and neither has an app link.
pub closed spec fn spec_link_ok(href: Seq<char>) -> bool {
    let bytes = vstd::utf8::encode_utf8(href);
    ||| spec_starts_with(bytes, vstd::utf8::encode_utf8("https:"@))
    ||| spec_starts_with(bytes, vstd::utf8::encode_utf8("http:"@))
    ||| spec_starts_with(bytes, vstd::utf8::encode_utf8("ftp:"@))
    ||| spec_starts_with(bytes, vstd::utf8::encode_utf8("mailto:"@))
    ||| spec_starts_with(bytes, vstd::utf8::encode_utf8("magnet:"@))
}

/// HS-3. Whether a link's target is a Matrix link: a `matrix:` URI or an
/// `https://matrix.to/#/` link that component 4's parser accepts.
pub closed spec fn spec_matrix_link(href: Seq<char>) -> bool {
    spec_parse_link(vstd::utf8::encode_utf8(href)) is Some
}

/// HS-3. Whether a link's target is an app link: a `kyubi://` address that
/// component 141's parser accepts, whether this version knows what it opens
/// or not. It is one as a whole, with nothing trimmed from it.
pub closed spec fn spec_app_target(href: Seq<char>) -> bool {
    spec_parse(href) is Some
}

/// The value of a hexadecimal digit, in either case.
pub closed spec fn spec_hex(byte: u8) -> Option<int> {
    if 0x30 <= byte <= 0x39 {
        Some(byte - 0x30)
    } else if 0x61 <= byte <= 0x66 {
        Some(byte - 0x61 + 10)
    } else if 0x41 <= byte <= 0x46 {
        Some(byte - 0x41 + 10)
    } else {
        None
    }
}

/// HS-2. The colour a `data-mx-color` value names: `#RRGGBB` exactly, a
/// number sign and six hexadecimal digits, and nothing else.
pub closed spec fn spec_colour(value: Seq<char>) -> Option<Rgb> {
    let bytes = vstd::utf8::encode_utf8(value);
    if bytes.len() == 7 && bytes[0] == 0x23 && spec_hex(bytes[1]) is Some && spec_hex(
        bytes[2],
    ) is Some && spec_hex(bytes[3]) is Some && spec_hex(bytes[4]) is Some && spec_hex(
        bytes[5],
    ) is Some && spec_hex(bytes[6]) is Some {
        Some(
            Rgb {
                red: (16 * spec_hex(bytes[1])->Some_0 + spec_hex(bytes[2])->Some_0) as u8,
                green: (16 * spec_hex(bytes[3])->Some_0 + spec_hex(bytes[4])->Some_0) as u8,
                blue: (16 * spec_hex(bytes[5])->Some_0 + spec_hex(bytes[6])->Some_0) as u8,
            },
        )
    } else {
        None
    }
}

/// The number a run of decimal digits stands for.
pub closed spec fn spec_digits_value(digits: Seq<u8>) -> nat
    decreases digits.len(),
{
    if digits.len() == 0 {
        0
    } else {
        10 * spec_digits_value(digits.drop_last()) + (digits.last() - 0x30) as nat
    }
}

/// HS-2. The number an ordered list's `start` names: one to nine decimal
/// digits and nothing else.
pub closed spec fn spec_start(value: Seq<char>) -> Option<u64> {
    let bytes = vstd::utf8::encode_utf8(value);
    if 1 <= bytes.len() <= 9 && forall|k: int|
        0 <= k < bytes.len() ==> 0x30 <= #[trigger] bytes[k] <= 0x39 {
        Some(spec_digits_value(bytes) as u64)
    } else {
        None
    }
}

/// A byte a code language's name may hold: an ASCII letter or digit, `+`,
/// `-`, `#`, `.` or `_`.
pub closed spec fn spec_language_byte(byte: u8) -> bool {
    ||| 0x30 <= byte <= 0x39
    ||| 0x41 <= byte <= 0x5a
    ||| 0x61 <= byte <= 0x7a
    ||| byte == 0x2b
    ||| byte == 0x2d
    ||| byte == 0x23
    ||| byte == 0x2e
    ||| byte == 0x5f
}

/// HS-2, HS-8. Whether a byte is ASCII white space as HTML reads it: tab,
/// line feed, form feed, carriage return or space (U+0009, U+000A, U+000C,
/// U+000D, U+0020). It separates the classes of a `class` attribute (HS-2),
/// and a text of it alone draws nothing (HS-8).
pub open spec fn spec_ascii_space(byte: u8) -> bool {
    ||| byte == 0x09
    ||| byte == 0x0a
    ||| byte == 0x0c
    ||| byte == 0x0d
    ||| byte == 0x20
}

/// HS-2. The language one class names: the class is `language-`, in any
/// ASCII case, and a name of 1 to 32 bytes from the language alphabet, and
/// nothing else.
pub closed spec fn spec_class_language(bytes: Seq<u8>) -> Option<Seq<char>> {
    let prefix = vstd::utf8::encode_utf8("language-"@);
    if spec_starts_with(bytes, prefix) && 1 <= bytes.len() - prefix.len() <= 32 && forall|k: int|
        prefix.len() <= k < bytes.len() ==> spec_language_byte(#[trigger] bytes[k]) {
        Some(
            Seq::new((bytes.len() - prefix.len()) as nat, |i: int| bytes[prefix.len() + i] as char),
        )
    } else {
        None
    }
}

/// HS-2. The language of the first class, from the class that starts at
/// `start` on, that names one. `at` is the position the scan has reached in
/// that class: a byte of ASCII white space ends it, and so does the end of
/// the attribute.
pub closed spec fn spec_language_scan(bytes: Seq<u8>, start: int, at: int) -> Option<Seq<char>>
    decreases bytes.len() - at,
{
    if at < 0 || at >= bytes.len() {
        spec_class_language(bytes.subrange(start, bytes.len() as int))
    } else if spec_ascii_space(bytes[at]) {
        match spec_class_language(bytes.subrange(start, at)) {
            Some(name) => Some(name),
            None => spec_language_scan(bytes, at + 1, at + 1),
        }
    } else {
        spec_language_scan(bytes, start, at + 1)
    }
}

/// HS-2. The language a `code` element's class names. The attribute is a
/// list of classes separated by ASCII white space, as HTML reads it, and
/// Matrix keeps "only classes which start with `language-`" of it: the
/// language is the name of the first class that is `language-` and a name
/// of 1 to 32 bytes from the language alphabet, and the other classes are
/// dropped. A list with no such class names none.
pub closed spec fn spec_language(class: Seq<char>) -> Option<Seq<char>> {
    spec_language_scan(vstd::utf8::encode_utf8(class), 0, 0)
}

/// The value of the first attribute of a name, from a position on.
pub closed spec fn spec_attr_from(attrs: Seq<HtmlAttr>, name: Seq<char>, from: int) -> Option<
    Seq<char>,
>
    decreases attrs.len() - from,
{
    if from < 0 || from >= attrs.len() {
        None
    } else if attrs[from].name@ == name {
        Some(attrs[from].value@)
    } else {
        spec_attr_from(attrs, name, from + 1)
    }
}

/// The value of an element's first attribute of a name.
pub closed spec fn spec_attr(attrs: Seq<HtmlAttr>, name: Seq<char>) -> Option<Seq<char>> {
    spec_attr_from(attrs, name, 0)
}

/// Ten to a power.
pub closed spec fn spec_pow10(n: nat) -> nat
    decreases n,
{
    if n == 0 {
        1
    } else {
        10 * spec_pow10((n - 1) as nat)
    }
}

/// The text of an optional string.
pub closed spec fn spec_text_of(text: Option<String>) -> Option<Seq<char>> {
    match text {
        Some(text) => Some(text@),
        None => None,
    }
}

/// A kind of block or inline of the rich-text model, as a spec value.
pub ghost enum KindModel {
    /// A paragraph (`p`, `div`).
    Paragraph,
    /// A heading of a level from 1 to 6 (`h1` to `h6`).
    Heading(u8),
    /// A quotation (`blockquote`).
    Quote,
    /// An unordered list (`ul`).
    BulletList,
    /// An ordered list (`ol`), with the number it starts at if it names one.
    OrderedList {
        /// The `start` attribute's number.
        start: Option<u64>,
    },
    /// A list item (`li`).
    Item,
    /// A code block (`pre`).
    CodeBlock,
    /// A table (`table`).
    Table,
    /// A table row (`tr`).
    Row,
    /// A table cell (`td`), or a header cell (`th`).
    Cell {
        /// Whether it is a header cell.
        header: bool,
    },
    /// A table's caption (`caption`).
    Caption,
    /// A block the reader can open and close (`details`).
    Details,
    /// The line that stays visible of such a block (`summary`).
    Summary,
    /// Bold text (`b`, `strong`).
    Bold,
    /// Italic text (`i`, `em`).
    Italic,
    /// Underlined text (`u`).
    Underline,
    /// Struck-through text (`del`, `s`).
    Strike,
    /// Code (`code`), with the language its class names if it names one.
    Code {
        /// The language.
        language: Option<Seq<char>>,
    },
    /// Superscript (`sup`).
    Superscript,
    /// Subscript (`sub`).
    Subscript,
    /// A link (`a`) to a target with an allowed scheme.
    Link {
        /// The target.
        href: Seq<char>,
    },
    /// A Matrix link (`a`): its target names a user, a room or an event.
    MatrixLink {
        /// The target, which component 4's parser accepts.
        href: Seq<char>,
    },
    /// An app link (`a`): its target names a place in Kyubi, or nothing that
    /// this version knows (component 141).
    AppLink {
        /// The target, which component 141's parser accepts.
        href: Seq<char>,
    },
    /// Coloured text (`span` with `data-mx-color`).
    Colour {
        /// The text's colour, adjusted to be readable on the theme's
        /// background.
        colour: Rgb,
    },
    /// A spoiler (`span` with `data-mx-spoiler`).
    Spoiler {
        /// The reason given, if it is not empty.
        reason: Option<Seq<char>>,
    },
}

/// What the sanitizer does with an element, as a spec value.
pub ghost enum ClassModel {
    /// The element is dropped with everything in it.
    Skip,
    /// The element's tag is dropped and what is in it is kept.
    Transparent,
    /// The element becomes a block or an inline of this kind.
    Element(KindModel),
    /// The element is a line break.
    Break,
    /// The element is a rule.
    Rule,
    /// The element is an image held on a homeserver.
    Image {
        /// Its `mxc://` source.
        src: Seq<char>,
        /// Its alternative text, if it has one.
        alt: Option<Seq<char>>,
    },
}

/// Whether a kind is an inline, which counts as a span (HS-5). The others
/// are blocks.
pub open spec fn spec_is_inline(kind: KindModel) -> bool {
    match kind {
        KindModel::Bold
        | KindModel::Italic
        | KindModel::Underline
        | KindModel::Strike
        | KindModel::Code { .. }
        | KindModel::Superscript
        | KindModel::Subscript
        | KindModel::Link { .. }
        | KindModel::MatrixLink { .. }
        | KindModel::AppLink { .. }
        | KindModel::Colour { .. }
        | KindModel::Spoiler { .. } => true,
        _ => false,
    }
}

/// HS-2. What an `img` element becomes: an image when its `src` is an
/// `mxc://` URI component 4's parser accepts, and nothing otherwise, so a
/// remote source leaves nothing to fetch.
pub closed spec fn spec_image(attrs: Seq<HtmlAttr>) -> ClassModel {
    match spec_attr(attrs, "src"@) {
        Some(src) => if mxc_uri_ok(vstd::utf8::encode_utf8(src)) {
            ClassModel::Image { src, alt: spec_attr(attrs, "alt"@) }
        } else {
            ClassModel::Transparent
        },
        None => ClassModel::Transparent,
    }
}

/// HS-2, HS-3. What an `a` element becomes: a Matrix link when component
/// 4's parser accepts its `href` as one, else a link when its `href` has an
/// allowed scheme, else an app link when component 141's parser accepts it,
/// and otherwise its content alone.
pub closed spec fn spec_link(attrs: Seq<HtmlAttr>) -> ClassModel {
    match spec_attr(attrs, "href"@) {
        Some(href) => if spec_matrix_link(href) {
            ClassModel::Element(KindModel::MatrixLink { href })
        } else if spec_link_ok(href) {
            ClassModel::Element(KindModel::Link { href })
        } else if spec_app_target(href) {
            ClassModel::Element(KindModel::AppLink { href })
        } else {
            ClassModel::Transparent
        },
        None => ClassModel::Transparent,
    }
}

/// HS-2. The colour an attribute of an element names, if it is `#RRGGBB`.
pub closed spec fn spec_attr_colour(attrs: Seq<HtmlAttr>, name: Seq<char>) -> Option<Rgb> {
    match spec_attr(attrs, name) {
        Some(value) => spec_colour(value),
        None => None,
    }
}

/// HS-2, HS-7. What a `span` element becomes. With `data-mx-spoiler` it is
/// a spoiler. Otherwise, under a theme that is not high-contrast, a valid
/// `data-mx-color` gives a text colour adjusted to be readable on the
/// theme's background. Anything else is the span's content alone: a
/// `data-mx-bg-color` is not kept, since text inside it would be drawn on
/// a background the adjustment did not see.
pub closed spec fn spec_span(attrs: Seq<HtmlAttr>, theme: Theme) -> ClassModel {
    match spec_attr(attrs, "data-mx-spoiler"@) {
        Some(reason) => ClassModel::Element(
            KindModel::Spoiler {
                reason: if reason.len() > 0 {
                    Some(reason)
                } else {
                    None
                },
            },
        ),
        None => if theme.high_contrast {
            ClassModel::Transparent
        } else {
            match spec_attr_colour(attrs, "data-mx-color"@) {
                Some(colour) => ClassModel::Element(
                    KindModel::Colour { colour: spec_adjust(colour, theme.background) },
                ),
                None => ClassModel::Transparent,
            }
        },
    }
}

/// The start number of an `ol` element, if its `start` names one.
pub closed spec fn spec_list_start(attrs: Seq<HtmlAttr>) -> Option<u64> {
    match spec_attr(attrs, "start"@) {
        Some(value) => spec_start(value),
        None => None,
    }
}

/// The language of a `code` element, if its `class` names one.
pub closed spec fn spec_code_language(attrs: Seq<HtmlAttr>) -> Option<Seq<char>> {
    match spec_attr(attrs, "class"@) {
        Some(class) => spec_language(class),
        None => None,
    }
}

/// HS-1, HS-2. What the sanitizer does with an element, from its tag, its
/// attributes and the theme. `mx-reply`, `script` and `style` are dropped
/// with their content. The allowlist's tags become their kinds, a line
/// break, a rule or an image, or keep only their content when an attribute
/// they need is missing or refused (`a`, `img`, `span`) or the model has no
/// node for them (`thead`, `tbody`). Every other tag keeps only its
/// content. Tags are compared as the parser gives them, in lower case.
#[verifier::opaque]
pub closed spec fn spec_classify(tag: Seq<char>, attrs: Seq<HtmlAttr>, theme: Theme) -> ClassModel {
    if tag == "mx-reply"@ || tag == "script"@ || tag == "style"@ {
        ClassModel::Skip
    } else if tag == "br"@ {
        ClassModel::Break
    } else if tag == "hr"@ {
        ClassModel::Rule
    } else if tag == "img"@ {
        spec_image(attrs)
    } else if tag == "a"@ {
        spec_link(attrs)
    } else if tag == "span"@ {
        spec_span(attrs, theme)
    } else if tag == "p"@ || tag == "div"@ {
        ClassModel::Element(KindModel::Paragraph)
    } else if tag == "h1"@ {
        ClassModel::Element(KindModel::Heading(1))
    } else if tag == "h2"@ {
        ClassModel::Element(KindModel::Heading(2))
    } else if tag == "h3"@ {
        ClassModel::Element(KindModel::Heading(3))
    } else if tag == "h4"@ {
        ClassModel::Element(KindModel::Heading(4))
    } else if tag == "h5"@ {
        ClassModel::Element(KindModel::Heading(5))
    } else if tag == "h6"@ {
        ClassModel::Element(KindModel::Heading(6))
    } else if tag == "blockquote"@ {
        ClassModel::Element(KindModel::Quote)
    } else if tag == "ul"@ {
        ClassModel::Element(KindModel::BulletList)
    } else if tag == "ol"@ {
        ClassModel::Element(KindModel::OrderedList { start: spec_list_start(attrs) })
    } else if tag == "li"@ {
        ClassModel::Element(KindModel::Item)
    } else if tag == "pre"@ {
        ClassModel::Element(KindModel::CodeBlock)
    } else if tag == "table"@ {
        ClassModel::Element(KindModel::Table)
    } else if tag == "tr"@ {
        ClassModel::Element(KindModel::Row)
    } else if tag == "th"@ {
        ClassModel::Element(KindModel::Cell { header: true })
    } else if tag == "td"@ {
        ClassModel::Element(KindModel::Cell { header: false })
    } else if tag == "caption"@ {
        ClassModel::Element(KindModel::Caption)
    } else if tag == "details"@ {
        ClassModel::Element(KindModel::Details)
    } else if tag == "summary"@ {
        ClassModel::Element(KindModel::Summary)
    } else if tag == "b"@ || tag == "strong"@ {
        ClassModel::Element(KindModel::Bold)
    } else if tag == "i"@ || tag == "em"@ {
        ClassModel::Element(KindModel::Italic)
    } else if tag == "u"@ {
        ClassModel::Element(KindModel::Underline)
    } else if tag == "del"@ || tag == "s"@ {
        ClassModel::Element(KindModel::Strike)
    } else if tag == "code"@ {
        ClassModel::Element(KindModel::Code { language: spec_code_language(attrs) })
    } else if tag == "sup"@ {
        ClassModel::Element(KindModel::Superscript)
    } else if tag == "sub"@ {
        ClassModel::Element(KindModel::Subscript)
    } else {
        ClassModel::Transparent
    }
}

/// One token of the rich-text model, as a spec value. The model is a tree
/// of blocks and inlines, written in document order: `Open` starts a node,
/// `Close` ends the innermost open one, and the others are leaves.
pub ghost enum RichTokenModel {
    /// The start of a block or an inline.
    Open {
        /// Its kind.
        kind: KindModel,
        /// The position of the input element it comes from.
        source: int,
    },
    /// The end of the innermost open block or inline.
    Close,
    /// A text run: the first `len` bytes of the input text at `source`.
    Text {
        /// The position of the input text.
        source: int,
        /// How many of its UTF-8 bytes are kept.
        len: int,
    },
    /// A line break.
    Break {
        /// The position of the input element it comes from.
        source: int,
    },
    /// A rule.
    Rule {
        /// The position of the input element it comes from.
        source: int,
    },
    /// An image held on a homeserver.
    Image {
        /// The position of the input element it comes from.
        source: int,
        /// Its `mxc://` source.
        src: Seq<char>,
        /// Its alternative text, if it has one.
        alt: Option<Seq<char>>,
    },
}

/// The sanitizer's state after some of the input, as a spec value.
pub ghost struct Run {
    /// The output so far.
    pub out: Seq<RichTokenModel>,
    /// One entry for each input element that is open and not inside a
    /// dropped one: whether it opened a node of the output.
    pub frames: Seq<bool>,
    /// How deep the position is inside an element dropped with its
    /// content; 0 outside one.
    pub skip: nat,
    /// How many nodes of the output are open.
    pub depth: nat,
    /// How many spans the output holds.
    pub spans: nat,
    /// How many bytes of text the output holds.
    pub text: nat,
    /// Whether a limit cut the output short: nothing more is added.
    pub stopped: bool,
}

/// HS-5. Where a text of more bytes than fit is cut: the last position at
/// or before `at` that does not fall inside a character, found by stepping
/// back over UTF-8 continuation bytes.
pub open spec fn spec_cut(bytes: Seq<u8>, at: int) -> int
    decreases at,
{
    if at <= 0 {
        0
    } else if at < bytes.len() && vstd::utf8::is_continuation_byte(bytes[at]) {
        spec_cut(bytes, at - 1)
    } else {
        at
    }
}

/// The state after an element that has no content of its own in the model
/// (a line break, a rule, an image): the leaf is added, unless it is a span
/// and the span limit is reached, which stops the run.
pub closed spec fn spec_leaf(run: Run, token: RichTokenModel, span: bool, limits: Limits) -> Run {
    if span && run.spans >= limits.max_spans {
        Run { stopped: true, ..run }
    } else {
        Run {
            out: run.out.push(token),
            frames: run.frames.push(false),
            spans: if span {
                run.spans + 1
            } else {
                run.spans
            },
            ..run
        }
    }
}

/// HS-4, HS-9. Whether an element of a kind opens a node of the output when
/// the output is `depth` deep. Every kind opens one while that node would
/// not be at the last level `max_depth` allows, and a spoiler opens one at
/// that last level as well: the last level is kept for a spoiler. So the
/// output's last level, when it is reached, is always a spoiler, and what
/// is flattened below it is drawn inside that spoiler.
pub closed spec fn spec_opens(kind: KindModel, depth: nat, limits: Limits) -> bool {
    ||| depth + 1 < limits.max_depth
    ||| (kind is Spoiler && depth < limits.max_depth)
}

/// HS-1, HS-4, HS-5, HS-9. The state after one more token of the input, at
/// position `at`.
///
/// Inside a dropped element nothing is kept, and only the nesting is
/// counted. Outside one, an element is classified: it starts dropping, it
/// keeps only its content, it adds a leaf, or it opens a node. An element
/// that `spec_opens` does not let open a node keeps only its content
/// (HS-4), except a spoiler under limits that allow no level at all, where
/// no spoiler can be kept: the run stops there, so that no text of it is
/// kept outside a spoiler (HS-9). A text is added whole when it fits, and
/// otherwise cut at the last character boundary that fits. The run stops,
/// and adds nothing more, at the first span that would pass `max_spans` or
/// text that would pass `max_text` (HS-5).
pub closed spec fn spec_step(
    run: Run,
    token: HtmlToken,
    at: int,
    limits: Limits,
    theme: Theme,
) -> Run {
    if run.stopped {
        run
    } else {
        match token {
            HtmlToken::Open { tag, attrs } => if run.skip > 0 {
                Run { skip: run.skip + 1, ..run }
            } else {
                match spec_classify(tag@, attrs@, theme) {
                    ClassModel::Skip => Run { skip: 1, ..run },
                    ClassModel::Transparent => Run { frames: run.frames.push(false), ..run },
                    ClassModel::Break => spec_leaf(
                        run,
                        RichTokenModel::Break { source: at },
                        true,
                        limits,
                    ),
                    ClassModel::Rule => spec_leaf(
                        run,
                        RichTokenModel::Rule { source: at },
                        false,
                        limits,
                    ),
                    ClassModel::Image { src, alt } => spec_leaf(
                        run,
                        RichTokenModel::Image { source: at, src, alt },
                        true,
                        limits,
                    ),
                    ClassModel::Element(kind) => if !spec_opens(kind, run.depth, limits) {
                        if kind is Spoiler && limits.max_depth == 0 {
                            Run { stopped: true, ..run }
                        } else {
                            Run { frames: run.frames.push(false), ..run }
                        }
                    } else if spec_is_inline(kind) && run.spans >= limits.max_spans {
                        Run { stopped: true, ..run }
                    } else {
                        Run {
                            out: run.out.push(RichTokenModel::Open { kind, source: at }),
                            frames: run.frames.push(true),
                            depth: run.depth + 1,
                            spans: if spec_is_inline(kind) {
                                run.spans + 1
                            } else {
                                run.spans
                            },
                            ..run
                        }
                    },
                }
            },
            HtmlToken::Close => if run.skip > 0 {
                Run { skip: (run.skip - 1) as nat, ..run }
            } else if run.frames.len() == 0 {
                run
            } else if run.frames.last() {
                Run {
                    out: run.out.push(RichTokenModel::Close),
                    frames: run.frames.drop_last(),
                    depth: (run.depth - 1) as nat,
                    ..run
                }
            } else {
                Run { frames: run.frames.drop_last(), ..run }
            },
            HtmlToken::Text(text) => {
                let len = vstd::utf8::encode_utf8(text@).len();
                if run.skip > 0 || len == 0 {
                    run
                } else if run.spans >= limits.max_spans {
                    Run { stopped: true, ..run }
                } else if run.text + len <= limits.max_text {
                    Run {
                        out: run.out.push(RichTokenModel::Text { source: at, len: len as int }),
                        spans: run.spans + 1,
                        text: run.text + len,
                        ..run
                    }
                } else {
                    let keep = spec_cut(vstd::utf8::encode_utf8(text@), limits.max_text - run.text);
                    if keep > 0 {
                        Run {
                            out: run.out.push(RichTokenModel::Text { source: at, len: keep }),
                            spans: run.spans + 1,
                            text: (run.text + keep) as nat,
                            stopped: true,
                            ..run
                        }
                    } else {
                        Run { stopped: true, ..run }
                    }
                }
            },
        }
    }
}

/// The state after the first `upto` tokens of the input.
pub closed spec fn spec_run(input: Seq<HtmlToken>, limits: Limits, theme: Theme, upto: int) -> Run
    decreases upto,
{
    if upto <= 0 {
        Run {
            out: Seq::empty(),
            frames: Seq::empty(),
            skip: 0,
            depth: 0,
            spans: 0,
            text: 0,
            stopped: false,
        }
    } else {
        spec_step(
            spec_run(input, limits, theme, upto - 1),
            input[upto - 1],
            upto - 1,
            limits,
            theme,
        )
    }
}

/// How many of the open input elements opened a node of the output.
pub closed spec fn spec_open_frames(frames: Seq<bool>) -> nat
    decreases frames.len(),
{
    if frames.len() == 0 {
        0
    } else {
        spec_open_frames(frames.drop_last()) + if frames.last() {
            1nat
        } else {
            0nat
        }
    }
}

/// A number of `Close` tokens.
pub closed spec fn spec_closes(count: nat) -> Seq<RichTokenModel> {
    Seq::new(count, |i: int| RichTokenModel::Close)
}

/// HS-1 to HS-9. What the sanitizer makes of a parsed `formatted_body`: the
/// output of the run over all of the input, with every node still open
/// closed, and whether a limit cut it short.
pub closed spec fn spec_sanitize(input: Seq<HtmlToken>, limits: Limits, theme: Theme) -> (
    Seq<RichTokenModel>,
    bool,
) {
    let run = spec_run(input, limits, theme, input.len() as int);
    (run.out + spec_closes(run.depth), run.stopped)
}

/// The models of a list of tokens.
pub open spec fn spec_models(tokens: Seq<RichToken>) -> Seq<RichTokenModel> {
    Seq::new(tokens.len(), |i: int| tokens[i]@)
}

/// HS-1, HS-2, HS-5. Where a token of the output comes from. A node, a
/// line break, a rule or an image comes from the input element at its
/// `source`, which the rules classify as exactly that. A text run is the
/// first `len` bytes of the input text at its `source`, at least one byte,
/// ending on a character boundary.
pub closed spec fn spec_token_from(
    input: Seq<HtmlToken>,
    theme: Theme,
    token: RichTokenModel,
) -> bool {
    match token {
        RichTokenModel::Open { kind, source } => 0 <= source < input.len() && (
        input[source] matches HtmlToken::Open { tag, attrs } && spec_classify(tag@, attrs@, theme)
            == ClassModel::Element(kind)),
        RichTokenModel::Close => true,
        RichTokenModel::Text { source, len } => 0 <= source < input.len() && (
        input[source] matches HtmlToken::Text(text) && 0 < len <= vstd::utf8::encode_utf8(
            text@,
        ).len() && vstd::utf8::is_char_boundary(vstd::utf8::encode_utf8(text@), len)),
        RichTokenModel::Break { source } => 0 <= source < input.len() && (
        input[source] matches HtmlToken::Open { tag, attrs } && spec_classify(
            tag@,
            attrs@,
            theme,
        ) is Break),
        RichTokenModel::Rule { source } => 0 <= source < input.len() && (
        input[source] matches HtmlToken::Open { tag, attrs } && spec_classify(
            tag@,
            attrs@,
            theme,
        ) is Rule),
        RichTokenModel::Image { source, src, alt } => 0 <= source < input.len() && (
        input[source] matches HtmlToken::Open { tag, attrs } && spec_classify(tag@, attrs@, theme)
            == ClassModel::Image { src, alt }),
    }
}

/// HS-4. How many nodes are open after a run of tokens.
pub closed spec fn spec_depth(out: Seq<RichTokenModel>) -> int
    decreases out.len(),
{
    if out.len() == 0 {
        0
    } else {
        spec_depth(out.drop_last()) + match out.last() {
            RichTokenModel::Open { .. } => 1int,
            RichTokenModel::Close => -1int,
            _ => 0int,
        }
    }
}

/// HS-4. Whether, after every token of a run, between 0 and `max` nodes
/// are open: no `Close` without its `Open`, and no node deeper than `max`.
pub closed spec fn spec_depths_ok(out: Seq<RichTokenModel>, max: int) -> bool
    decreases out.len(),
{
    out.len() == 0 || (spec_depths_ok(out.drop_last(), max) && 0 <= spec_depth(out) <= max)
}

/// HS-5. Whether a token is a span: an inline node, a text run, a line
/// break or an image.
pub closed spec fn spec_is_span(token: RichTokenModel) -> bool {
    match token {
        RichTokenModel::Open { kind, .. } => spec_is_inline(kind),
        RichTokenModel::Text { .. }
        | RichTokenModel::Break { .. }
        | RichTokenModel::Image { .. } => true,
        RichTokenModel::Close | RichTokenModel::Rule { .. } => false,
    }
}

/// HS-5. How many spans a run of tokens holds.
pub closed spec fn spec_spans(out: Seq<RichTokenModel>) -> nat
    decreases out.len(),
{
    if out.len() == 0 {
        0
    } else {
        spec_spans(out.drop_last()) + if spec_is_span(out.last()) {
            1nat
        } else {
            0nat
        }
    }
}

/// HS-5. How many bytes of text a token holds.
pub closed spec fn spec_token_text_len(token: RichTokenModel) -> nat {
    match token {
        RichTokenModel::Text { len, .. } => if len >= 0 {
            len as nat
        } else {
            0
        },
        _ => 0,
    }
}

/// HS-5. How many bytes of text a run of tokens holds.
pub closed spec fn spec_text_len(out: Seq<RichTokenModel>) -> nat
    decreases out.len(),
{
    if out.len() == 0 {
        0
    } else {
        spec_text_len(out.drop_last()) + spec_token_text_len(out.last())
    }
}

/// The UTF-8 bytes of an input token that is a text, and nothing for any
/// other token.
pub open spec fn spec_text_bytes(token: HtmlToken) -> Seq<u8> {
    match token {
        HtmlToken::Text(text) => vstd::utf8::encode_utf8(text@),
        _ => Seq::empty(),
    }
}

/// HS-6. The bytes of text a token of the output shows.
pub open spec fn spec_token_text(input: Seq<HtmlToken>, token: RichTokenModel) -> Seq<u8> {
    match token {
        RichTokenModel::Text { source, len } => if 0 <= source < input.len() && 0 <= len
            <= spec_text_bytes(input[source]).len() {
            spec_text_bytes(input[source]).take(len)
        } else {
            Seq::empty()
        },
        _ => Seq::empty(),
    }
}

/// HS-6. The text of the output: what its text runs show, in order.
pub closed spec fn spec_out_text(input: Seq<HtmlToken>, out: Seq<RichTokenModel>) -> Seq<u8>
    decreases out.len(),
{
    if out.len() == 0 {
        Seq::empty()
    } else {
        spec_out_text(input, out.drop_last()) + spec_token_text(input, out.last())
    }
}

/// HS-1. How deep the position after the first `upto` tokens is inside an
/// element that is dropped with its content (`mx-reply`, `script`,
/// `style`); 0 outside one. It reads the input alone: the limits play no
/// part.
pub closed spec fn spec_skip(input: Seq<HtmlToken>, theme: Theme, upto: int) -> nat
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        let before = spec_skip(input, theme, upto - 1);
        match input[upto - 1] {
            HtmlToken::Open { tag, attrs } => if before > 0 {
                before + 1
            } else if spec_classify(tag@, attrs@, theme) is Skip {
                1
            } else {
                0
            },
            HtmlToken::Close => if before > 0 {
                (before - 1) as nat
            } else {
                0
            },
            HtmlToken::Text(_) => before,
        }
    }
}

/// HS-6. The text the sanitizer keeps of the first `upto` tokens when no
/// limit cuts it: every text outside the dropped elements, in order.
pub closed spec fn spec_kept_text(input: Seq<HtmlToken>, theme: Theme, upto: int) -> Seq<u8>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        spec_kept_text(input, theme, upto - 1) + if spec_skip(input, theme, upto - 1) == 0 {
            spec_text_bytes(input[upto - 1])
        } else {
            Seq::empty()
        }
    }
}

/// Whether one run of bytes is the start of another.
pub closed spec fn spec_is_prefix(start: Seq<u8>, whole: Seq<u8>) -> bool {
    start.len() <= whole.len() && whole.take(start.len() as int) == start
}

/// HS-9. Whether a token of the input starts a spoiler, read from the
/// markup alone: a `span` element with a `data-mx-spoiler` attribute,
/// whatever its value.
pub closed spec fn spec_spoiler_element(token: HtmlToken) -> bool {
    token matches HtmlToken::Open { tag, attrs } && tag@ == "span"@ && spec_attr(
        attrs@,
        "data-mx-spoiler"@,
    ) is Some
}

/// HS-9. The input's elements open before position `upto`, outermost first,
/// each as whether it is a spoiler: an `Open` adds one, a `Close` ends the
/// innermost (and is passed over when none is open), and a text changes
/// nothing. These are the elements that hold the token at `upto`, whatever
/// the sanitizer made of them.
pub closed spec fn spec_input_open(input: Seq<HtmlToken>, upto: int) -> Seq<bool>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        let before = spec_input_open(input, upto - 1);
        match input[upto - 1] {
            HtmlToken::Open { .. } => before.push(spec_spoiler_element(input[upto - 1])),
            HtmlToken::Close => if before.len() == 0 {
                before
            } else {
                before.drop_last()
            },
            HtmlToken::Text(_) => before,
        }
    }
}

/// HS-9. The nodes of the output open after a run of its tokens, outermost
/// first, each as whether it is a spoiler.
pub open spec fn spec_output_open(out: Seq<RichTokenModel>) -> Seq<bool>
    decreases out.len(),
{
    if out.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_output_open(out.drop_last());
        match out.last() {
            RichTokenModel::Open { kind, .. } => before.push(kind is Spoiler),
            RichTokenModel::Close => if before.len() == 0 {
                before
            } else {
                before.drop_last()
            },
            _ => before,
        }
    }
}

/// HS-9. The position of the input token an output token comes from: every
/// token but a `Close` names one.
pub open spec fn spec_source(token: RichTokenModel) -> Option<int> {
    match token {
        RichTokenModel::Open { source, .. } => Some(source),
        RichTokenModel::Close => None,
        RichTokenModel::Text { source, .. } => Some(source),
        RichTokenModel::Break { source } => Some(source),
        RichTokenModel::Rule { source } => Some(source),
        RichTokenModel::Image { source, .. } => Some(source),
    }
}

/// HS-9. Whether the token at place `k` of the output, when the input token
/// it comes from lies inside a spoiler element, lies inside a spoiler node
/// of the output: a node open before it is a spoiler.
pub open spec fn spec_inside_a_spoiler(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
    k: int,
) -> bool {
    match spec_source(tokens[k]) {
        Some(source) => spec_input_open(input, source).contains(true) ==> spec_output_open(
            tokens.take(k),
        ).contains(true),
        None => true,
    }
}

/// HS-8. Whether a token of the output draws something a reader sees: an
/// image (drawn, or its alternative text, or a placeholder), a rule, or a
/// text run that shows a byte other than ASCII white space. A node, a line
/// break and a run of white space alone draw nothing.
pub open spec fn spec_draws(input: Seq<HtmlToken>, token: RichTokenModel) -> bool {
    match token {
        RichTokenModel::Image { .. } | RichTokenModel::Rule { .. } => true,
        RichTokenModel::Text { .. } => exists|i: int|
            0 <= i < spec_token_text(input, token).len() && !spec_ascii_space(
                #[trigger] spec_token_text(input, token)[i],
            ),
        _ => false,
    }
}

/// HS-8. Whether an output has nothing to draw, so that the shell shows
/// `body` as plain text: none of its tokens draws anything.
pub open spec fn spec_nothing_to_draw(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>) -> bool {
    forall|k: int| 0 <= k < tokens.len() ==> !spec_draws(input, #[trigger] tokens[k])
}

/// HS-3, a second time, in literal terms and of an output alone: the target of
/// every app link opens with `kyubi://` and holds only printable ASCII
/// (`spec_opens_kyubi`), so it is no address of the web, of mail or of a file;
/// and the target of every other link starts with no `k`, so whoever hands the
/// targets of `Link` nodes to a browser hands it no app link.
pub closed spec fn spec_app_links_apart(tokens: Seq<RichTokenModel>) -> bool {
    forall|k: int|
        0 <= k < tokens.len() ==> match #[trigger] tokens[k] {
            RichTokenModel::Open { kind: KindModel::AppLink { href }, .. } => spec_opens_kyubi(
                href,
            ),
            RichTokenModel::Open { kind: KindModel::Link { href }, .. } => href.len() > 0 && href[0]
                != 'k' && href[0] != 'K',
            RichTokenModel::Open { kind: KindModel::MatrixLink { href }, .. } => href.len() > 0
                && href[0] != 'k' && href[0] != 'K',
            _ => true,
        }
}

/// HS-1 to HS-7, HS-9. What holds of a sanitizer's answer, given its input:
///
/// - every token comes from the input token its `source` names, which the
///   rules classify as that token (HS-1, HS-2, HS-3, HS-7), and a text run
///   ends on a character boundary (HS-5);
/// - after every token between 0 and `max_depth` nodes are open, and at the
///   end none is (HS-4);
/// - there are at most `max_spans` spans, `max_text` bytes of text and two
///   tokens for each token of the input (HS-5);
/// - every token that comes from inside a spoiler element of the input lies
///   inside a spoiler node of the output (HS-9), whatever the limits;
/// - the text is a start of the text of the input outside the dropped
///   elements, and all of it unless the answer says it was cut short
///   (HS-6, HS-5).
pub closed spec fn spec_sanitized_ok(
    input: Seq<HtmlToken>,
    limits: Limits,
    theme: Theme,
    tokens: Seq<RichTokenModel>,
    shortened: bool,
) -> bool {
    &&& forall|k: int| 0 <= k < tokens.len() ==> spec_token_from(input, theme, #[trigger] tokens[k])
    &&& spec_depths_ok(tokens, limits.max_depth as int)
    &&& spec_depth(tokens) == 0
    &&& spec_spans(tokens) <= limits.max_spans
    &&& spec_text_len(tokens) <= limits.max_text
    &&& tokens.len() <= 2 * input.len()
    &&& forall|k: int| 0 <= k < tokens.len() ==> #[trigger] spec_inside_a_spoiler(input, tokens, k)
    &&& spec_is_prefix(
        spec_out_text(input, tokens),
        spec_kept_text(input, theme, input.len() as int),
    )
    &&& !shortened ==> spec_out_text(input, tokens) == spec_kept_text(
        input,
        theme,
        input.len() as int,
    )
}

/// What holds of a run after the first `upto` tokens: the facts
/// `spec_sanitized_ok` is made of, for the output so far, and the run's
/// counters being what they count.
spec fn spec_run_ok(
    input: Seq<HtmlToken>,
    limits: Limits,
    theme: Theme,
    upto: int,
    run: Run,
) -> bool {
    &&& run.depth <= limits.max_depth
    &&& run.spans <= limits.max_spans
    &&& run.text <= limits.max_text
    &&& spec_open_frames(run.frames) == run.depth
    &&& spec_depth(run.out) == run.depth
    &&& spec_depths_ok(run.out, limits.max_depth as int)
    &&& spec_spans(run.out) == run.spans
    &&& spec_text_len(run.out) == run.text
    &&& run.out.len() + run.depth <= 2 * upto
    &&& forall|k: int|
        0 <= k < run.out.len() ==> spec_token_from(input, theme, #[trigger] run.out[k])
    &&& spec_is_prefix(spec_out_text(input, run.out), spec_kept_text(input, theme, upto))
    &&& !run.stopped ==> run.skip == spec_skip(input, theme, upto) && spec_out_text(input, run.out)
        == spec_kept_text(input, theme, upto)
}

/// HS-1. The tags that make a node, a line break, a rule or an image: the
/// spec's suggested tags, less `thead` and `tbody`, whose rows are kept
/// without a node of their own.
pub closed spec fn spec_on_allowlist(tag: Seq<char>) -> bool {
    ||| tag == "del"@
    ||| tag == "h1"@
    ||| tag == "h2"@
    ||| tag == "h3"@
    ||| tag == "h4"@
    ||| tag == "h5"@
    ||| tag == "h6"@
    ||| tag == "blockquote"@
    ||| tag == "p"@
    ||| tag == "a"@
    ||| tag == "ul"@
    ||| tag == "ol"@
    ||| tag == "sup"@
    ||| tag == "sub"@
    ||| tag == "li"@
    ||| tag == "b"@
    ||| tag == "i"@
    ||| tag == "u"@
    ||| tag == "strong"@
    ||| tag == "em"@
    ||| tag == "s"@
    ||| tag == "code"@
    ||| tag == "hr"@
    ||| tag == "br"@
    ||| tag == "div"@
    ||| tag == "table"@
    ||| tag == "tr"@
    ||| tag == "th"@
    ||| tag == "td"@
    ||| tag == "caption"@
    ||| tag == "pre"@
    ||| tag == "span"@
    ||| tag == "img"@
    ||| tag == "details"@
    ||| tag == "summary"@
}

/// A colour as 8-bit sRGB channels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    /// The red channel.
    pub red: u8,
    /// The green channel.
    pub green: u8,
    /// The blue channel.
    pub blue: u8,
}

/// One attribute of an element, as the HTML parser gave it.
pub struct HtmlAttr {
    /// The attribute's name, in lower case as HTML parsers give it.
    pub name: String,
    /// Its value.
    pub value: String,
}

/// The colours of the theme that the sanitizer reads.
#[derive(Clone, Copy)]
pub struct Theme {
    /// The background a message is drawn on.
    pub background: Rgb,
    /// Whether the theme is a high-contrast one, under which a message's
    /// own colours are dropped.
    pub high_contrast: bool,
}

/// A kind of block or inline of the rich-text model.
pub enum Kind {
    /// A paragraph (`p`, `div`).
    Paragraph,
    /// A heading of a level from 1 to 6 (`h1` to `h6`).
    Heading(u8),
    /// A quotation (`blockquote`).
    Quote,
    /// An unordered list (`ul`).
    BulletList,
    /// An ordered list (`ol`), with the number it starts at if it names one.
    OrderedList {
        /// The `start` attribute's number.
        start: Option<u64>,
    },
    /// A list item (`li`).
    Item,
    /// A code block (`pre`).
    CodeBlock,
    /// A table (`table`).
    Table,
    /// A table row (`tr`).
    Row,
    /// A table cell (`td`), or a header cell (`th`).
    Cell {
        /// Whether it is a header cell.
        header: bool,
    },
    /// A table's caption (`caption`).
    Caption,
    /// A block the reader can open and close (`details`).
    Details,
    /// The line that stays visible of such a block (`summary`).
    Summary,
    /// Bold text (`b`, `strong`).
    Bold,
    /// Italic text (`i`, `em`).
    Italic,
    /// Underlined text (`u`).
    Underline,
    /// Struck-through text (`del`, `s`).
    Strike,
    /// Code (`code`), with the language its class names if it names one.
    Code {
        /// The language.
        language: Option<String>,
    },
    /// Superscript (`sup`).
    Superscript,
    /// Subscript (`sub`).
    Subscript,
    /// A link (`a`) to a target with an allowed scheme.
    Link {
        /// The target.
        href: String,
    },
    /// A Matrix link (`a`): a mention of a user or a room, or a link to an
    /// event, that is opened in the app. Its target is one
    /// [`MatrixUri::parse_link`] accepts, and that function says what it
    /// names.
    MatrixLink {
        /// The target.
        href: String,
    },
    /// An app link (`a`): a `kyubi://` address that names a place in Kyubi, and
    /// is shown there or nowhere (D710). It is never handed to a browser. Its
    /// target is one [`parse`] accepts, and that function says what it names.
    ///
    /// [`parse`]: crate::app_link::parse
    AppLink {
        /// The target.
        href: String,
    },
    /// Coloured text (`span` with `data-mx-color`).
    Colour {
        /// The text's colour, adjusted to be readable on the theme's
        /// background.
        colour: Rgb,
    },
    /// A spoiler (`span` with `data-mx-spoiler`).
    Spoiler {
        /// The reason given, if it is not empty.
        reason: Option<String>,
    },
}

impl View for Kind {
    type V = KindModel;

    open spec fn view(&self) -> KindModel {
        match *self {
            Kind::Paragraph => KindModel::Paragraph,
            Kind::Heading(level) => KindModel::Heading(level),
            Kind::Quote => KindModel::Quote,
            Kind::BulletList => KindModel::BulletList,
            Kind::OrderedList { start } => KindModel::OrderedList { start },
            Kind::Item => KindModel::Item,
            Kind::CodeBlock => KindModel::CodeBlock,
            Kind::Table => KindModel::Table,
            Kind::Row => KindModel::Row,
            Kind::Cell { header } => KindModel::Cell { header },
            Kind::Caption => KindModel::Caption,
            Kind::Details => KindModel::Details,
            Kind::Summary => KindModel::Summary,
            Kind::Bold => KindModel::Bold,
            Kind::Italic => KindModel::Italic,
            Kind::Underline => KindModel::Underline,
            Kind::Strike => KindModel::Strike,
            Kind::Code { language } => KindModel::Code { language: spec_text_of(language) },
            Kind::Superscript => KindModel::Superscript,
            Kind::Subscript => KindModel::Subscript,
            Kind::Link { href } => KindModel::Link { href: href@ },
            Kind::MatrixLink { href } => KindModel::MatrixLink { href: href@ },
            Kind::AppLink { href } => KindModel::AppLink { href: href@ },
            Kind::Colour { colour } => KindModel::Colour { colour },
            Kind::Spoiler { reason } => KindModel::Spoiler { reason: spec_text_of(reason) },
        }
    }
}

/// What the sanitizer does with an element.
enum Class {
    /// The element is dropped with everything in it.
    Skip,
    /// The element's tag is dropped and what is in it is kept.
    Transparent,
    /// The element becomes a block or an inline of this kind.
    Element(Kind),
    /// The element is a line break.
    Break,
    /// The element is a rule.
    Rule,
    /// The element is an image held on a homeserver.
    Image {
        /// Its `mxc://` source.
        src: String,
        /// Its alternative text, if it has one.
        alt: Option<String>,
    },
}

impl View for Class {
    type V = ClassModel;

    closed spec fn view(&self) -> ClassModel {
        match *self {
            Class::Skip => ClassModel::Skip,
            Class::Transparent => ClassModel::Transparent,
            Class::Element(kind) => ClassModel::Element(kind@),
            Class::Break => ClassModel::Break,
            Class::Rule => ClassModel::Rule,
            Class::Image { src, alt } => ClassModel::Image { src: src@, alt: spec_text_of(alt) },
        }
    }
}

/// One token of the parsed HTML, in document order. The shell flattens the
/// HTML parser's tree into these: an element is an `Open`, its content and a
/// `Close`.
pub enum HtmlToken {
    /// The start of an element.
    Open {
        /// The tag's name, in lower case as HTML parsers give it.
        tag: String,
        /// The element's attributes.
        attrs: Vec<HtmlAttr>,
    },
    /// The end of the innermost open element.
    Close,
    /// A run of text.
    Text(String),
}

/// The deepest nesting of one event's output (HS-4).
pub const RICH_TEXT_MAX_DEPTH: usize = 32;

/// The most spans one event's output holds (HS-5).
pub const RICH_TEXT_MAX_SPANS: usize = 4096;

/// The most UTF-8 bytes of text one event's output holds (HS-5).
pub const RICH_TEXT_MAX_TEXT: usize = 65536;

/// The most spans the output of a Markdown file holds (HS-5). A proposed value
/// (D571).
pub const DOCUMENT_MAX_SPANS: usize = 65536;

/// The most UTF-8 bytes of text the output of a Markdown file holds (HS-5):
/// 1 MiB. A proposed value (D571).
pub const DOCUMENT_MAX_TEXT: usize = 1024 * 1024;

/// The limits on the output of one event or one Markdown file (HS-4, HS-5).
#[derive(Clone, Copy)]
pub struct Limits {
    /// The deepest nesting of the output.
    pub max_depth: usize,
    /// The most spans the output may hold.
    pub max_spans: usize,
    /// The most UTF-8 bytes of text the output may hold.
    pub max_text: usize,
}

impl Limits {
    /// The limits kyubi sanitizes a received message under: 32 levels,
    /// 4,096 spans and 65,536 bytes of text.
    pub fn standard() -> (limits: Limits)
        ensures
            limits.max_depth == 32,
            limits.max_spans == 4096,
            limits.max_text == 65536,
    {
        Limits {
            max_depth: RICH_TEXT_MAX_DEPTH,
            max_spans: RICH_TEXT_MAX_SPANS,
            max_text: RICH_TEXT_MAX_TEXT,
        }
    }

    /// The limits kyubi sanitizes a Markdown file under (D571): a message's 32
    /// levels, 65,536 spans and 1,048,576 bytes of text.
    pub fn document() -> (limits: Limits)
        ensures
            limits.max_depth == 32,
            limits.max_spans == 65_536,
            limits.max_text == 1_048_576,
    {
        Limits {
            max_depth: RICH_TEXT_MAX_DEPTH,
            max_spans: DOCUMENT_MAX_SPANS,
            max_text: DOCUMENT_MAX_TEXT,
        }
    }
}

/// One token of the rich-text model. The model is a tree of blocks and
/// inlines, written in document order: `Open` starts a node, `Close` ends
/// the innermost open one, and the others are leaves.
pub enum RichToken {
    /// The start of a block or an inline.
    Open {
        /// Its kind.
        kind: Kind,
        /// The position of the input element it comes from.
        source: usize,
    },
    /// The end of the innermost open block or inline.
    Close,
    /// A text run: the first `len` bytes of the input text at `source`,
    /// which end on a character boundary.
    Text {
        /// The position of the input text.
        source: usize,
        /// How many of its UTF-8 bytes are kept.
        len: usize,
    },
    /// A line break.
    Break {
        /// The position of the input element it comes from.
        source: usize,
    },
    /// A rule.
    Rule {
        /// The position of the input element it comes from.
        source: usize,
    },
    /// An image held on a homeserver.
    Image {
        /// The position of the input element it comes from.
        source: usize,
        /// Its `mxc://` source.
        src: String,
        /// Its alternative text, if it has one.
        alt: Option<String>,
    },
}

impl View for RichToken {
    type V = RichTokenModel;

    open spec fn view(&self) -> RichTokenModel {
        match *self {
            RichToken::Open { kind, source } => RichTokenModel::Open {
                kind: kind@,
                source: source as int,
            },
            RichToken::Close => RichTokenModel::Close,
            RichToken::Text { source, len } => RichTokenModel::Text {
                source: source as int,
                len: len as int,
            },
            RichToken::Break { source } => RichTokenModel::Break { source: source as int },
            RichToken::Rule { source } => RichTokenModel::Rule { source: source as int },
            RichToken::Image { source, src, alt } => RichTokenModel::Image {
                source: source as int,
                src: src@,
                alt: spec_text_of(alt),
            },
        }
    }
}

/// A sanitized `formatted_body`: the tokens of the rich-text model, whether
/// a limit cut them short, and whether they have nothing to draw. Only
/// [`sanitize`] makes one.
pub struct RichText {
    /// The tokens, in document order.
    tokens: Vec<RichToken>,
    /// Whether a limit cut the output short.
    shortened: bool,
    /// Whether the tokens have nothing to draw (HS-8): no text but ASCII
    /// white space, no image and no rule. The tokens alone cannot say,
    /// since a text run names the input's text without holding it.
    blank: bool,
}

impl RichText {
    /// The tokens as spec values.
    pub closed spec fn models(&self) -> Seq<RichTokenModel> {
        spec_models(self.tokens@)
    }

    /// Whether a limit cut the output short, as a spec value.
    pub closed spec fn cut_short(&self) -> bool {
        self.shortened
    }

    /// Whether the output has nothing to draw, as a spec value. `sanitize`
    /// states what it is: `spec_nothing_to_draw` of its input and tokens.
    pub closed spec fn nothing_to_draw(&self) -> bool {
        self.blank
    }

    /// The tokens, in document order.
    pub fn tokens(&self) -> (tokens: &[RichToken])
        ensures
            spec_models(tokens@) == self.models(),
    {
        self.tokens.as_slice()
    }

    /// Whether a limit cut the output short, so that the view says the
    /// message was shortened.
    pub fn shortened(&self) -> (shortened: bool)
        ensures
            shortened == self.cut_short(),
    {
        self.shortened
    }

    /// Whether sanitizing left nothing to draw, so that the shell shows
    /// `body` as plain text (HS-8): no text run shows anything but ASCII
    /// white space, and there is no image and no rule. An output of empty
    /// paragraphs, line breaks or white space is empty in this sense, though
    /// it holds tokens.
    pub fn is_empty(&self) -> (empty: bool)
        ensures
            empty == self.nothing_to_draw(),
    {
        // The field is the answer `sanitize` computed (D71: that body is
        // the verus-prover's).
        self.blank
    }
}

/// Whether a text is an `mxc://` URI that component 4's parser accepts.
fn mxc_ok(text: &str) -> (ok: bool)
    ensures
        ok == mxc_uri_ok(vstd::utf8::encode_utf8(text@)),
{
    MxcUri::parse(text).is_ok()
}

/// The linear value of a channel value from 0 to 15.
fn linear_0(c: u8) -> (value: u32)
    ensures
        value == spec_linear_0(c as int),
{
    proof {
        reveal(spec_linear_0);
    }
    match c {
        0 => 0,
        1 => 3,
        2 => 6,
        3 => 9,
        4 => 12,
        5 => 15,
        6 => 18,
        7 => 21,
        8 => 24,
        9 => 27,
        10 => 30,
        11 => 33,
        12 => 37,
        13 => 40,
        14 => 44,
        _ => 48,
    }
}

/// The linear value of a channel value from 16 to 31.
fn linear_1(c: u8) -> (value: u32)
    ensures
        value == spec_linear_1(c as int),
{
    proof {
        reveal(spec_linear_1);
    }
    match c {
        16 => 52,
        17 => 56,
        18 => 60,
        19 => 65,
        20 => 70,
        21 => 75,
        22 => 80,
        23 => 86,
        24 => 91,
        25 => 97,
        26 => 103,
        27 => 110,
        28 => 116,
        29 => 123,
        30 => 130,
        _ => 137,
    }
}

/// The linear value of a channel value from 32 to 47.
fn linear_2(c: u8) -> (value: u32)
    ensures
        value == spec_linear_2(c as int),
{
    proof {
        reveal(spec_linear_2);
    }
    match c {
        32 => 144,
        33 => 152,
        34 => 160,
        35 => 168,
        36 => 176,
        37 => 185,
        38 => 194,
        39 => 203,
        40 => 212,
        41 => 222,
        42 => 232,
        43 => 242,
        44 => 252,
        45 => 262,
        46 => 273,
        _ => 284,
    }
}

/// The linear value of a channel value from 48 to 63.
fn linear_3(c: u8) -> (value: u32)
    ensures
        value == spec_linear_3(c as int),
{
    proof {
        reveal(spec_linear_3);
    }
    match c {
        48 => 296,
        49 => 307,
        50 => 319,
        51 => 331,
        52 => 343,
        53 => 356,
        54 => 369,
        55 => 382,
        56 => 395,
        57 => 409,
        58 => 423,
        59 => 437,
        60 => 452,
        61 => 467,
        62 => 482,
        _ => 497,
    }
}

/// The linear value of a channel value from 64 to 79.
fn linear_4(c: u8) -> (value: u32)
    ensures
        value == spec_linear_4(c as int),
{
    proof {
        reveal(spec_linear_4);
    }
    match c {
        64 => 513,
        65 => 529,
        66 => 545,
        67 => 561,
        68 => 578,
        69 => 595,
        70 => 612,
        71 => 630,
        72 => 648,
        73 => 666,
        74 => 685,
        75 => 704,
        76 => 723,
        77 => 742,
        78 => 762,
        _ => 782,
    }
}

/// The linear value of a channel value from 80 to 95.
fn linear_5(c: u8) -> (value: u32)
    ensures
        value == spec_linear_5(c as int),
{
    proof {
        reveal(spec_linear_5);
    }
    match c {
        80 => 802,
        81 => 823,
        82 => 844,
        83 => 865,
        84 => 887,
        85 => 908,
        86 => 931,
        87 => 953,
        88 => 976,
        89 => 999,
        90 => 1022,
        91 => 1046,
        92 => 1070,
        93 => 1095,
        94 => 1119,
        _ => 1144,
    }
}

/// The linear value of a channel value from 96 to 111.
fn linear_6(c: u8) -> (value: u32)
    ensures
        value == spec_linear_6(c as int),
{
    proof {
        reveal(spec_linear_6);
    }
    match c {
        96 => 1170,
        97 => 1195,
        98 => 1221,
        99 => 1248,
        100 => 1274,
        101 => 1301,
        102 => 1329,
        103 => 1356,
        104 => 1384,
        105 => 1413,
        106 => 1441,
        107 => 1470,
        108 => 1500,
        109 => 1529,
        110 => 1559,
        _ => 1590,
    }
}

/// The linear value of a channel value from 112 to 127.
fn linear_7(c: u8) -> (value: u32)
    ensures
        value == spec_linear_7(c as int),
{
    proof {
        reveal(spec_linear_7);
    }
    match c {
        112 => 1620,
        113 => 1651,
        114 => 1683,
        115 => 1714,
        116 => 1746,
        117 => 1779,
        118 => 1812,
        119 => 1845,
        120 => 1878,
        121 => 1912,
        122 => 1946,
        123 => 1981,
        124 => 2016,
        125 => 2051,
        126 => 2086,
        _ => 2122,
    }
}

/// The linear value of a channel value from 128 to 143.
fn linear_8(c: u8) -> (value: u32)
    ensures
        value == spec_linear_8(c as int),
{
    proof {
        reveal(spec_linear_8);
    }
    match c {
        128 => 2159,
        129 => 2195,
        130 => 2232,
        131 => 2270,
        132 => 2307,
        133 => 2346,
        134 => 2384,
        135 => 2423,
        136 => 2462,
        137 => 2502,
        138 => 2542,
        139 => 2582,
        140 => 2623,
        141 => 2664,
        142 => 2705,
        _ => 2747,
    }
}

/// The linear value of a channel value from 144 to 159.
fn linear_9(c: u8) -> (value: u32)
    ensures
        value == spec_linear_9(c as int),
{
    proof {
        reveal(spec_linear_9);
    }
    match c {
        144 => 2789,
        145 => 2831,
        146 => 2874,
        147 => 2918,
        148 => 2961,
        149 => 3005,
        150 => 3050,
        151 => 3095,
        152 => 3140,
        153 => 3185,
        154 => 3231,
        155 => 3278,
        156 => 3325,
        157 => 3372,
        158 => 3419,
        _ => 3467,
    }
}

/// The linear value of a channel value from 160 to 175.
fn linear_10(c: u8) -> (value: u32)
    ensures
        value == spec_linear_10(c as int),
{
    proof {
        reveal(spec_linear_10);
    }
    match c {
        160 => 3515,
        161 => 3564,
        162 => 3613,
        163 => 3663,
        164 => 3712,
        165 => 3763,
        166 => 3813,
        167 => 3864,
        168 => 3916,
        169 => 3968,
        170 => 4020,
        171 => 4072,
        172 => 4125,
        173 => 4179,
        174 => 4233,
        _ => 4287,
    }
}

/// The linear value of a channel value from 176 to 191.
fn linear_11(c: u8) -> (value: u32)
    ensures
        value == spec_linear_11(c as int),
{
    proof {
        reveal(spec_linear_11);
    }
    match c {
        176 => 4342,
        177 => 4397,
        178 => 4452,
        179 => 4508,
        180 => 4564,
        181 => 4621,
        182 => 4678,
        183 => 4735,
        184 => 4793,
        185 => 4851,
        186 => 4910,
        187 => 4969,
        188 => 5029,
        189 => 5089,
        190 => 5149,
        _ => 5210,
    }
}

/// The linear value of a channel value from 192 to 207.
fn linear_12(c: u8) -> (value: u32)
    ensures
        value == spec_linear_12(c as int),
{
    proof {
        reveal(spec_linear_12);
    }
    match c {
        192 => 5271,
        193 => 5333,
        194 => 5395,
        195 => 5457,
        196 => 5520,
        197 => 5583,
        198 => 5647,
        199 => 5711,
        200 => 5776,
        201 => 5841,
        202 => 5906,
        203 => 5972,
        204 => 6038,
        205 => 6105,
        206 => 6172,
        _ => 6240,
    }
}

/// The linear value of a channel value from 208 to 223.
fn linear_13(c: u8) -> (value: u32)
    ensures
        value == spec_linear_13(c as int),
{
    proof {
        reveal(spec_linear_13);
    }
    match c {
        208 => 6308,
        209 => 6376,
        210 => 6445,
        211 => 6514,
        212 => 6584,
        213 => 6654,
        214 => 6724,
        215 => 6795,
        216 => 6867,
        217 => 6939,
        218 => 7011,
        219 => 7084,
        220 => 7157,
        221 => 7231,
        222 => 7305,
        _ => 7379,
    }
}

/// The linear value of a channel value from 224 to 239.
fn linear_14(c: u8) -> (value: u32)
    ensures
        value == spec_linear_14(c as int),
{
    proof {
        reveal(spec_linear_14);
    }
    match c {
        224 => 7454,
        225 => 7529,
        226 => 7605,
        227 => 7682,
        228 => 7758,
        229 => 7835,
        230 => 7913,
        231 => 7991,
        232 => 8070,
        233 => 8148,
        234 => 8228,
        235 => 8308,
        236 => 8388,
        237 => 8469,
        238 => 8550,
        _ => 8632,
    }
}

/// The linear value of a channel value from 240 to 255.
fn linear_15(c: u8) -> (value: u32)
    ensures
        value == spec_linear_15(c as int),
{
    proof {
        reveal(spec_linear_15);
    }
    match c {
        240 => 8714,
        241 => 8796,
        242 => 8879,
        243 => 8963,
        244 => 9047,
        245 => 9131,
        246 => 9216,
        247 => 9301,
        248 => 9387,
        249 => 9473,
        250 => 9560,
        251 => 9647,
        252 => 9734,
        253 => 9823,
        254 => 9911,
        _ => 10000,
    }
}

/// The linear-light value of an 8-bit sRGB channel value. The palette's
/// Oklab reads it too (PX-1).
pub(crate) fn linear(c: u8) -> (value: u32)
    ensures
        value == spec_linear(c as int),
        value <= 10000,
{
    proof {
        reveal(spec_linear);
        lemma_linear_is_bounded(c as int);
    }
    if c < 16 {
        linear_0(c)
    } else if c < 32 {
        linear_1(c)
    } else if c < 48 {
        linear_2(c)
    } else if c < 64 {
        linear_3(c)
    } else if c < 80 {
        linear_4(c)
    } else if c < 96 {
        linear_5(c)
    } else if c < 112 {
        linear_6(c)
    } else if c < 128 {
        linear_7(c)
    } else if c < 144 {
        linear_8(c)
    } else if c < 160 {
        linear_9(c)
    } else if c < 176 {
        linear_10(c)
    } else if c < 192 {
        linear_11(c)
    } else if c < 208 {
        linear_12(c)
    } else if c < 224 {
        linear_13(c)
    } else if c < 240 {
        linear_14(c)
    } else {
        linear_15(c)
    }
}

/// The relative luminance of a colour, in hundred-millionths. The theme
/// contrast check reads it too (BC-1).
pub(crate) fn luminance(colour: Rgb) -> (value: u64)
    ensures
        value == spec_luminance(colour),
        value <= 100_000_000,
{
    2126 * u64::from(linear(colour.red)) + 7152 * u64::from(linear(colour.green)) + 722 * u64::from(
        linear(colour.blue),
    )
}

/// Whether two colours have a contrast of at least 4.5:1.
fn contrast_ok(a: Rgb, b: Rgb) -> (ok: bool)
    ensures
        ok == spec_contrast_ok(a, b),
{
    let la = luminance(a);
    let lb = luminance(b);
    if la >= lb {
        2 * (la + 5_000_000) >= 9 * (lb + 5_000_000)
    } else {
        2 * (lb + 5_000_000) >= 9 * (la + 5_000_000)
    }
}

/// A channel moved `step` eighths of the way to 255 or to 0.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a moved channel is at most 255, which the proof shows"
)]
fn blend_channel(channel: u8, toward_white: bool, step: u8) -> (moved: u8)
    requires
        step <= 8,
    ensures
        moved == spec_blend_channel(channel as int, toward_white, step as int),
{
    let channel = u16::from(channel);
    let step = u16::from(step);
    proof {
        assert((255 - channel) * step <= (255 - channel) * 8) by (nonlinear_arith)
            requires
                0 <= 255 - channel,
                0 <= step <= 8,
        ;
        assert(channel * (8 - step) <= channel * 8) by (nonlinear_arith)
            requires
                0 <= channel,
                0 <= 8 - step <= 8,
        ;
        assert(0 <= (255 - channel) * step) by (nonlinear_arith)
            requires
                0 <= 255 - channel,
                0 <= step,
        ;
        assert(0 <= channel * (8 - step)) by (nonlinear_arith)
            requires
                0 <= channel,
                0 <= 8 - step,
        ;
    }
    if toward_white {
        (channel + (255 - channel) * step / 8) as u8
    } else {
        (channel * (8 - step) / 8) as u8
    }
}

/// A colour moved `step` eighths of the way to white or to black.
fn blend(colour: Rgb, toward_white: bool, step: u8) -> (moved: Rgb)
    requires
        step <= 8,
    ensures
        moved == spec_blend(colour, toward_white, step as int),
{
    Rgb {
        red: blend_channel(colour.red, toward_white, step),
        green: blend_channel(colour.green, toward_white, step),
        blue: blend_channel(colour.blue, toward_white, step),
    }
}

/// Adjusts a colour to a contrast of at least 4.5:1 against a background
/// (HS-7).
fn adjust(colour: Rgb, against: Rgb) -> (adjusted: Rgb)
    ensures
        adjusted == spec_adjust(colour, against),
        spec_contrast_ok(adjusted, against),
        spec_contrast_ok(colour, against) ==> adjusted == colour,
{
    let toward_white = luminance(against) <= 18_333_333;
    let mut step: u8 = 0;
    while step < 8
        invariant
            step <= 8,
            toward_white == spec_toward_white(against),
            spec_adjust(colour, against) == spec_adjust_from(colour, against, step as int),
        decreases 8 - step,
    {
        let blended = blend(colour, toward_white, step);
        if contrast_ok(blended, against) {
            proof {
                lemma_step_zero_is_the_colour(colour, toward_white);
            }
            return blended;
        }
        step += 1;
    }
    proof {
        lemma_hs7_the_last_step_reaches(colour, against);
        lemma_hs7_adjusted_colours_contrast(colour, against);
    }
    blend(colour, toward_white, 8)
}

/// A byte with an ASCII capital letter made small.
fn fold_byte(byte: u8) -> (folded: u8)
    ensures
        folded == spec_fold(byte),
{
    match byte {
        0x41..=0x5a => byte + 0x20,
        _ => byte,
    }
}

/// Whether a text starts with a prefix, ASCII letters compared without
/// their case.
fn starts_with(text: &[u8], prefix: &[u8]) -> (found: bool)
    ensures
        found == spec_starts_with(text@, prefix@),
{
    let len = prefix.len();
    if len > text.len() {
        return false;
    }
    let mut k: usize = 0;
    while k < len
        invariant
            len == prefix@.len(),
            len <= text@.len(),
            k <= len,
            forall|t: int| 0 <= t < k ==> spec_fold(text@[t]) == spec_fold(#[trigger] prefix@[t]),
        decreases len - k,
    {
        if fold_byte(text[k]) != fold_byte(prefix[k]) {
            return false;
        }
        k += 1;
    }
    true
}

/// Whether a link's target has a scheme a link may keep (HS-2).
fn link_ok(href: &str) -> (ok: bool)
    ensures
        ok == spec_link_ok(href@),
{
    let bytes = href.as_bytes();
    starts_with(bytes, "https:".as_bytes()) || starts_with(bytes, "http:".as_bytes())
        || starts_with(bytes, "ftp:".as_bytes()) || starts_with(bytes, "mailto:".as_bytes())
        || starts_with(bytes, "magnet:".as_bytes())
}

/// The value of a hexadecimal digit.
fn hex(byte: u8) -> (value: Option<u8>)
    ensures
        value is Some <==> spec_hex(byte) is Some,
        value matches Some(v) ==> spec_hex(byte) == Some(v as int) && v < 16,
{
    match byte {
        0x30..=0x39 => Some(byte - 0x30),
        0x61..=0x66 => Some(byte - 0x61 + 10),
        0x41..=0x46 => Some(byte - 0x41 + 10),
        _ => None,
    }
}

/// The value of two hexadecimal digits.
fn hex_pair(high: u8, low: u8) -> (value: Option<u8>)
    ensures
        value is Some <==> spec_hex(high) is Some && spec_hex(low) is Some,
        value matches Some(v) ==> v == 16 * spec_hex(high)->Some_0 + spec_hex(low)->Some_0,
{
    match (hex(high), hex(low)) {
        (Some(h), Some(l)) => Some(16 * h + l),
        _ => None,
    }
}

/// The colour a `data-mx-color` value names (HS-2).
fn parse_colour(value: &str) -> (colour: Option<Rgb>)
    ensures
        colour == spec_colour(value@),
{
    let bytes = value.as_bytes();
    if bytes.len() != 7 || bytes[0] != 0x23 {
        return None;
    }
    match (
        hex_pair(bytes[1], bytes[2]),
        hex_pair(bytes[3], bytes[4]),
        hex_pair(bytes[5], bytes[6]),
    ) {
        (Some(red), Some(green), Some(blue)) => Some(Rgb { red, green, blue }),
        _ => None,
    }
}

/// The number an ordered list's `start` names (HS-2).
fn parse_start(value: &str) -> (start: Option<u64>)
    ensures
        start == spec_start(value@),
{
    let bytes = value.as_bytes();
    let len = bytes.len();
    if len == 0 || len > 9 {
        return None;
    }
    let mut number: u64 = 0;
    let mut k: usize = 0;
    while k < len
        invariant
            bytes@ == vstd::utf8::encode_utf8(value@),
            len == bytes@.len(),
            1 <= len <= 9,
            k <= len,
            forall|t: int| 0 <= t < k ==> 0x30 <= #[trigger] bytes@[t] <= 0x39,
            number == spec_digits_value(bytes@.take(k as int)),
            number < spec_pow10(k as nat),
        decreases len - k,
    {
        let byte = bytes[k];
        if !matches!(byte, 0x30..=0x39) {
            return None;
        }
        proof {
            assert(bytes@.take(k + 1).drop_last() =~= bytes@.take(k as int));
            lemma_pow10(k as nat);
        }
        number = number * 10 + u64::from(byte - 0x30);
        k += 1;
    }
    proof {
        assert(bytes@.take(len as int) =~= bytes@);
    }
    Some(number)
}

/// Whether a byte may stand in a code language's name.
fn language_byte(byte: u8) -> (ok: bool)
    ensures
        ok == spec_language_byte(byte),
{
    matches!(byte, 0x30..=0x39 | 0x41..=0x5a | 0x61..=0x7a | 0x2b | 0x2d | 0x23 | 0x2e | 0x5f)
}

/// Whether a byte is ASCII white space as HTML reads it (HS-2, HS-8).
fn ascii_space(byte: u8) -> (space: bool)
    ensures
        space == spec_ascii_space(byte),
{
    matches!(byte, 0x09 | 0x0a | 0x0c | 0x0d | 0x20)
}

/// The language one class of a `class` attribute names, the class being
/// the bytes from `start` to `end` (HS-2).
fn class_language(bytes: &[u8], start: usize, end: usize) -> (language: Option<String>)
    requires
        start <= end <= bytes@.len(),
    ensures
        spec_text_of(language) == spec_class_language(bytes@.subrange(start as int, end as int)),
{
    let ghost class = bytes@.subrange(start as int, end as int);
    let prefix = "language-".as_bytes();
    let count = prefix.len();
    if end - start < count {
        return None;
    }
    for k in it: 0..count
        invariant
            class == bytes@.subrange(start as int, end as int),
            prefix@ == vstd::utf8::encode_utf8("language-"@),
            count == prefix@.len(),
            start + count <= end <= bytes@.len(),
            forall|t: int|
                0 <= t < it.index() ==> spec_fold(class[t]) == spec_fold(#[trigger] prefix@[t]),
    {
        proof {
            assert(class[k as int] == bytes@[start + k]);
        }
        if fold_byte(bytes[start + k]) != fold_byte(prefix[k]) {
            return None;
        }
    }
    let from = start + count;
    if end - from == 0 || end - from > 32 {
        return None;
    }
    let mut name = String::new();
    for k in it: 0..end - from
        invariant
            class == bytes@.subrange(start as int, end as int),
            from == start + count,
            count == vstd::utf8::encode_utf8("language-"@).len(),
            from <= end <= bytes@.len(),
            forall|t: int|
                count <= t < count + it.index() ==> spec_language_byte(#[trigger] class[t]),
            name@ == Seq::new(it.index() as nat, |i: int| bytes@[from + i] as char),
    {
        let byte = bytes[from + k];
        proof {
            assert(class[count + k] == byte);
        }
        if !language_byte(byte) {
            return None;
        }
        proof {
            let next = Seq::new((k + 1) as nat, |i: int| bytes@[from + i] as char);
            assert(name@.push(byte as char) =~= next);
        }
        name.push(byte as char);
    }
    proof {
        assert(name@ =~= Seq::new((class.len() - count) as nat, |i: int| class[count + i] as char));
    }
    Some(name)
}

/// The language a `code` element's class names (HS-2): the first class of
/// the list that names one.
fn parse_language(class: &str) -> (language: Option<String>)
    ensures
        spec_text_of(language) == spec_language(class@),
{
    let bytes = class.as_bytes();
    let len = bytes.len();
    let mut start: usize = 0;
    for at in it: 0..len
        invariant
            bytes@ == vstd::utf8::encode_utf8(class@),
            len == bytes@.len(),
            start <= it.index(),
            spec_language(class@) == spec_language_scan(bytes@, start as int, it.index()),
    {
        if ascii_space(bytes[at]) {
            if let Some(name) = class_language(bytes, start, at) {
                return Some(name);
            }
            start = at + 1;
        }
    }
    class_language(bytes, start, len)
}

/// The value of an element's first attribute of a name.
fn find_attr<'a>(attrs: &'a [HtmlAttr], name: &str) -> (value: Option<&'a str>)
    ensures
        value is Some <==> spec_attr(attrs@, name@) is Some,
        value matches Some(text) ==> spec_attr(attrs@, name@) == Some(text@),
{
    let count = attrs.len();
    let mut at: usize = 0;
    while at < count
        invariant
            count == attrs@.len(),
            at <= count,
            spec_attr(attrs@, name@) == spec_attr_from(attrs@, name@, at as int),
        decreases count - at,
    {
        if same_text(attrs[at].name.as_str(), name) {
            return Some(attrs[at].value.as_str());
        }
        at += 1;
    }
    None
}

/// Whether a kind is an inline.
fn is_inline(kind: &Kind) -> (inline: bool)
    ensures
        inline == spec_is_inline(kind@),
{
    matches!(
        kind,
        Kind::Bold
            | Kind::Italic
            | Kind::Underline
            | Kind::Strike
            | Kind::Code { .. }
            | Kind::Superscript
            | Kind::Subscript
            | Kind::Link { .. }
            | Kind::MatrixLink { .. }
            | Kind::AppLink { .. }
            | Kind::Colour { .. }
            | Kind::Spoiler { .. }
    )
}

/// Whether a kind is a spoiler.
fn is_spoiler(kind: &Kind) -> (spoiler: bool)
    ensures
        spoiler == (kind@ is Spoiler),
{
    matches!(kind, Kind::Spoiler { .. })
}

/// Whether the first `len` bytes of a text show a byte other than ASCII
/// white space (HS-8).
fn shows(bytes: &[u8], len: usize) -> (shown: bool)
    requires
        len <= bytes@.len(),
    ensures
        shown == exists|i: int| 0 <= i < len && !spec_ascii_space(#[trigger] bytes@[i]),
{
    // A `while` loop: clippy's `needless_range_loop` refuses a `for` over
    // `0..len` that only indexes `bytes`, and the iterator it asks for
    // (`iter().take(len)`) is one this module has no proof over.
    let mut at: usize = 0;
    while at < len
        invariant
            len <= bytes@.len(),
            at <= len,
            forall|t: int| 0 <= t < at ==> spec_ascii_space(#[trigger] bytes@[t]),
        decreases len - at,
    {
        if !ascii_space(bytes[at]) {
            return true;
        }
        at += 1;
    }
    false
}

/// An owned copy of an optional text.
#[expect(
    clippy::manual_map,
    reason = "a `match` is proved here without a closure's specification"
)]
fn owned(text: Option<&str>) -> (copy: Option<String>)
    ensures
        text is Some <==> copy is Some,
        text matches Some(t) ==> spec_text_of(copy) == Some(t@),
        text is None ==> spec_text_of(copy) is None,
{
    match text {
        Some(t) => Some(t.to_owned()),
        None => None,
    }
}

/// What an `img` element becomes (HS-2).
fn classify_image(attrs: &[HtmlAttr]) -> (class: Class)
    ensures
        class@ == spec_image(attrs@),
{
    match find_attr(attrs, "src") {
        Some(src) => image_from(src, attrs),
        None => Class::Transparent,
    }
}

/// What an `img` element with a source becomes (HS-2).
fn image_from(src: &str, attrs: &[HtmlAttr]) -> (class: Class)
    ensures
        class@ == (if mxc_uri_ok(vstd::utf8::encode_utf8(src@)) {
            ClassModel::Image { src: src@, alt: spec_attr(attrs@, "alt"@) }
        } else {
            ClassModel::Transparent
        }),
{
    if mxc_ok(src) {
        Class::Image { src: src.to_owned(), alt: owned(find_attr(attrs, "alt")) }
    } else {
        Class::Transparent
    }
}

/// What an `a` element becomes (HS-2, HS-3).
fn classify_link(attrs: &[HtmlAttr]) -> (class: Class)
    ensures
        class@ == spec_link(attrs@),
{
    match find_attr(attrs, "href") {
        Some(href) => link_to(href),
        None => Class::Transparent,
    }
}

/// Whether a link's target is a Matrix link (HS-3): whether component 4's
/// parser accepts it.
fn matrix_link(href: &str) -> (ok: bool)
    ensures
        ok == spec_matrix_link(href@),
{
    MatrixUri::parse_link(href).is_some()
}

/// Whether a link's target is an app link (HS-3): whether component 141's
/// parser accepts it.
fn app_target(href: &str) -> (ok: bool)
    ensures
        ok == spec_app_target(href@),
{
    crate::app_link::parse(href).is_some()
}

/// What an `a` element with a target becomes (HS-2, HS-3).
fn link_to(href: &str) -> (class: Class)
    ensures
        class@ == (if spec_matrix_link(href@) {
            ClassModel::Element(KindModel::MatrixLink { href: href@ })
        } else if spec_link_ok(href@) {
            ClassModel::Element(KindModel::Link { href: href@ })
        } else if spec_app_target(href@) {
            ClassModel::Element(KindModel::AppLink { href: href@ })
        } else {
            ClassModel::Transparent
        }),
{
    if matrix_link(href) {
        Class::Element(Kind::MatrixLink { href: href.to_owned() })
    } else if link_ok(href) {
        Class::Element(Kind::Link { href: href.to_owned() })
    } else if app_target(href) {
        Class::Element(Kind::AppLink { href: href.to_owned() })
    } else {
        Class::Transparent
    }
}

/// The colour an attribute of an element names (HS-2).
fn attr_colour(attrs: &[HtmlAttr], name: &str) -> (colour: Option<Rgb>)
    ensures
        colour == spec_attr_colour(attrs@, name@),
{
    match find_attr(attrs, name) {
        Some(value) => parse_colour(value),
        None => None,
    }
}

/// What a `span` element becomes (HS-2, HS-7).
fn classify_span(attrs: &[HtmlAttr], theme: Theme) -> (class: Class)
    ensures
        class@ == spec_span(attrs@, theme),
{
    match find_attr(attrs, "data-mx-spoiler") {
        Some(reason) => spoiler_for(reason),
        None => coloured(attrs, theme),
    }
}

/// A spoiler with its reason, when the reason is not empty.
fn spoiler_for(reason: &str) -> (class: Class)
    ensures
        class@ == ClassModel::Element(
            KindModel::Spoiler {
                reason: if reason@.len() > 0 {
                    Some(reason@)
                } else {
                    None
                },
            },
        ),
{
    if reason.is_empty() {
        Class::Element(Kind::Spoiler { reason: None })
    } else {
        Class::Element(Kind::Spoiler { reason: Some(reason.to_owned()) })
    }
}

/// What a `span` element without a spoiler becomes (HS-2, HS-7).
fn coloured(attrs: &[HtmlAttr], theme: Theme) -> (class: Class)
    ensures
        class@ == (if theme.high_contrast {
            ClassModel::Transparent
        } else {
            match spec_attr_colour(attrs@, "data-mx-color"@) {
                Some(colour) => ClassModel::Element(
                    KindModel::Colour { colour: spec_adjust(colour, theme.background) },
                ),
                None => ClassModel::Transparent,
            }
        }),
{
    if theme.high_contrast {
        return Class::Transparent;
    }
    match attr_colour(attrs, "data-mx-color") {
        Some(colour) => Class::Element(Kind::Colour { colour: adjust(colour, theme.background) }),
        None => Class::Transparent,
    }
}

/// The start number of an `ol` element.
fn list_start(attrs: &[HtmlAttr]) -> (start: Option<u64>)
    ensures
        start == spec_list_start(attrs@),
{
    match find_attr(attrs, "start") {
        Some(value) => parse_start(value),
        None => None,
    }
}

/// The language of a `code` element.
fn code_language(attrs: &[HtmlAttr]) -> (language: Option<String>)
    ensures
        spec_text_of(language) == spec_code_language(attrs@),
{
    match find_attr(attrs, "class") {
        Some(class) => parse_language(class),
        None => None,
    }
}

/// What the sanitizer does with an element (HS-1, HS-2).
fn classify(tag: &str, attrs: &[HtmlAttr], theme: Theme) -> (class: Class)
    ensures
        class@ == spec_classify(tag@, attrs@, theme),
{
    proof {
        reveal(spec_classify);
    }
    if same_text(tag, "mx-reply") || same_text(tag, "script") || same_text(tag, "style") {
        Class::Skip
    } else if same_text(tag, "br") {
        Class::Break
    } else if same_text(tag, "hr") {
        Class::Rule
    } else if same_text(tag, "img") {
        classify_image(attrs)
    } else if same_text(tag, "a") {
        classify_link(attrs)
    } else if same_text(tag, "span") {
        classify_span(attrs, theme)
    } else if same_text(tag, "p") || same_text(tag, "div") {
        Class::Element(Kind::Paragraph)
    } else if same_text(tag, "h1") {
        Class::Element(Kind::Heading(1))
    } else if same_text(tag, "h2") {
        Class::Element(Kind::Heading(2))
    } else if same_text(tag, "h3") {
        Class::Element(Kind::Heading(3))
    } else if same_text(tag, "h4") {
        Class::Element(Kind::Heading(4))
    } else if same_text(tag, "h5") {
        Class::Element(Kind::Heading(5))
    } else if same_text(tag, "h6") {
        Class::Element(Kind::Heading(6))
    } else if same_text(tag, "blockquote") {
        Class::Element(Kind::Quote)
    } else if same_text(tag, "ul") {
        Class::Element(Kind::BulletList)
    } else if same_text(tag, "ol") {
        Class::Element(Kind::OrderedList { start: list_start(attrs) })
    } else if same_text(tag, "li") {
        Class::Element(Kind::Item)
    } else if same_text(tag, "pre") {
        Class::Element(Kind::CodeBlock)
    } else if same_text(tag, "table") {
        Class::Element(Kind::Table)
    } else if same_text(tag, "tr") {
        Class::Element(Kind::Row)
    } else if same_text(tag, "th") {
        Class::Element(Kind::Cell { header: true })
    } else if same_text(tag, "td") {
        Class::Element(Kind::Cell { header: false })
    } else if same_text(tag, "caption") {
        Class::Element(Kind::Caption)
    } else if same_text(tag, "details") {
        Class::Element(Kind::Details)
    } else if same_text(tag, "summary") {
        Class::Element(Kind::Summary)
    } else if same_text(tag, "b") || same_text(tag, "strong") {
        Class::Element(Kind::Bold)
    } else if same_text(tag, "i") || same_text(tag, "em") {
        Class::Element(Kind::Italic)
    } else if same_text(tag, "u") {
        Class::Element(Kind::Underline)
    } else if same_text(tag, "del") || same_text(tag, "s") {
        Class::Element(Kind::Strike)
    } else if same_text(tag, "code") {
        Class::Element(Kind::Code { language: code_language(attrs) })
    } else if same_text(tag, "sup") {
        Class::Element(Kind::Superscript)
    } else if same_text(tag, "sub") {
        Class::Element(Kind::Subscript)
    } else {
        Class::Transparent
    }
}

/// Whether a byte is a UTF-8 continuation byte.
fn is_continuation(byte: u8) -> (inside: bool)
    ensures
        inside == vstd::utf8::is_continuation_byte(byte),
{
    matches!(byte, 0x80..=0xbf)
}

/// Where a text of more bytes than fit is cut (HS-5).
fn cut(bytes: &[u8], at: usize) -> (keep: usize)
    requires
        at < bytes@.len(),
    ensures
        keep == spec_cut(bytes@, at as int),
        keep <= at,
{
    let mut keep = at;
    while keep > 0 && is_continuation(bytes[keep])
        invariant
            keep <= at,
            at < bytes@.len(),
            spec_cut(bytes@, at as int) == spec_cut(bytes@, keep as int),
        decreases keep,
    {
        keep -= 1;
    }
    keep
}

/// Sanitizes a parsed `formatted_body`: maps the HTML parser's tokens onto
/// kyubi's rich-text model under the allowlist and the limits.
///
/// The answer is `spec_sanitize` of the input, which the lemmas of this
/// module describe property by property:
///
/// - HS-1: every node comes from an element whose tag is on the allowlist;
///   `mx-reply`, `script` and `style` are dropped with their content, and
///   any other tag is dropped and its content kept.
/// - HS-2: a link keeps its target only with an allowed scheme, an image
///   only an `mxc://` source, a colour only as `#RRGGBB`.
/// - HS-3: a link is a Matrix link exactly when component 4's parser accepts
///   its target, and an app link exactly when component 141's does; the target
///   of an app link is no address for a browser, and no other link has one that
///   opens like it.
/// - HS-4: no node is deeper than `limits.max_depth`, and every node is
///   closed; the last level is kept for a spoiler.
/// - HS-5: at most `limits.max_spans` spans and `limits.max_text` bytes of
///   text, a text cut only at a character boundary, at most two tokens for
///   each token of the input, and the answer says when it was cut short.
/// - HS-6: the text is the input's text in order, less the dropped
///   elements' and what a limit cut.
/// - HS-7: a kept colour is readable, and none is kept under a
///   high-contrast theme.
/// - HS-8: no precondition, no panic, on any input; the answer says when
///   it has nothing to draw.
/// - HS-9: whatever comes from inside a spoiler is drawn inside one.
pub fn sanitize(input: &[HtmlToken], limits: Limits, theme: Theme) -> (rich: RichText)
    ensures
        (rich.models(), rich.cut_short()) == spec_sanitize(input@, limits, theme),
        spec_sanitized_ok(input@, limits, theme, rich.models(), rich.cut_short()),
        rich.nothing_to_draw() == spec_nothing_to_draw(input@, rich.models()),
        // HS-3, in literal terms, of the answer itself.
        spec_app_links_apart(rich.models()),
{
    proof {
        lemma_hs_the_answer_is_sanitized(input@, limits, theme);
        lemma_app_links_apart(input@, theme, spec_sanitize(input@, limits, theme).0);
    }
    let count = input.len();
    let mut out: Vec<RichToken> = Vec::new();
    let mut frames: Vec<bool> = Vec::new();
    let mut skip: usize = 0;
    let mut depth: usize = 0;
    let mut spans: usize = 0;
    let mut text: usize = 0;
    let mut stopped = false;
    let mut blank = true;
    let mut at: usize = 0;
    proof {
        assert(spec_models(out@) =~= Seq::<RichTokenModel>::empty());
    }
    while at < count
        invariant
            count == input@.len(),
            at <= count,
            skip <= at,
            depth <= limits.max_depth,
            spans <= limits.max_spans,
            text <= limits.max_text,
            depth == spec_open_frames(frames@),
            spec_run(input@, limits, theme, at as int) == (Run {
                out: spec_models(out@),
                frames: frames@,
                skip: skip as nat,
                depth: depth as nat,
                spans: spans as nat,
                text: text as nat,
                stopped,
            }),
            blank == spec_nothing_to_draw(input@, spec_models(out@)),
        decreases count - at,
    {
        let ghost before = spec_run(input@, limits, theme, at as int);
        let ghost old_out = out@;
        let ghost old_frames = frames@;
        if !stopped {
            match &input[at] {
                HtmlToken::Open { tag, attrs } => {
                    if skip > 0 {
                        skip += 1;
                    } else {
                        match classify(tag.as_str(), attrs.as_slice(), theme) {
                            Class::Skip => {
                                skip = 1;
                            },
                            Class::Transparent => {
                                frames.push(false);
                            },
                            Class::Break => {
                                if spans >= limits.max_spans {
                                    stopped = true;
                                } else {
                                    out.push(RichToken::Break { source: at });
                                    frames.push(false);
                                    spans += 1;
                                }
                            },
                            Class::Rule => {
                                out.push(RichToken::Rule { source: at });
                                frames.push(false);
                                blank = false;
                            },
                            Class::Image { src, alt } => {
                                if spans >= limits.max_spans {
                                    stopped = true;
                                } else {
                                    out.push(RichToken::Image { source: at, src, alt });
                                    frames.push(false);
                                    spans += 1;
                                    blank = false;
                                }
                            },
                            Class::Element(kind) => {
                                let inline = is_inline(&kind);
                                let spoiler = is_spoiler(&kind);
                                // A node opens while it would not be at the
                                // last level, and a spoiler opens at the
                                // last level too (HS-4, HS-9).
                                let opens = depth < limits.max_depth && (limits.max_depth - depth
                                    > 1 || spoiler);
                                if !opens {
                                    if spoiler && limits.max_depth == 0 {
                                        stopped = true;
                                    } else {
                                        frames.push(false);
                                    }
                                } else if inline && spans >= limits.max_spans {
                                    stopped = true;
                                } else {
                                    out.push(RichToken::Open { kind, source: at });
                                    frames.push(true);
                                    depth += 1;
                                    if inline {
                                        spans += 1;
                                    }
                                }
                            },
                        }
                    }
                },
                HtmlToken::Close => {
                    if skip > 0 {
                        skip -= 1;
                    } else {
                        let popped = frames.pop();
                        if matches!(popped, Some(true)) {
                            out.push(RichToken::Close);
                            depth -= 1;
                        }
                    }
                },
                HtmlToken::Text(run) => {
                    let piece = run.as_str();
                    let bytes = piece.as_bytes();
                    let len = bytes.len();
                    if skip == 0 && len != 0 {
                        if spans >= limits.max_spans {
                            stopped = true;
                        } else if len <= limits.max_text - text {
                            out.push(RichToken::Text { source: at, len });
                            spans += 1;
                            text += len;
                            proof {
                                lemma_text_draws(input@, at as int, len as int, bytes@);
                            }
                            if shows(bytes, len) {
                                blank = false;
                            }
                        } else {
                            let keep = cut(bytes, limits.max_text - text);
                            if keep > 0 {
                                out.push(RichToken::Text { source: at, len: keep });
                                spans += 1;
                                text += keep;
                                proof {
                                    lemma_text_draws(input@, at as int, keep as int, bytes@);
                                }
                                if shows(bytes, keep) {
                                    blank = false;
                                }
                            }
                            stopped = true;
                        }
                    }
                },
            }
        }
        proof {
            let after = Run {
                out: spec_models(out@),
                frames: frames@,
                skip: skip as nat,
                depth: depth as nat,
                spans: spans as nat,
                text: text as nat,
                stopped,
            };
            assert(spec_run(input@, limits, theme, at + 1) == spec_step(
                before,
                input@[at as int],
                at as int,
                limits,
                theme,
            ));
            if out@.len() == old_out.len() + 1 {
                assert(out@.drop_last() =~= old_out);
                lemma_models_of_a_push(old_out, out@);
                lemma_nothing_after_a_push(input@, spec_models(old_out), out@.last()@);
            }
            if frames@.len() == old_frames.len() + 1 {
                assert(frames@.drop_last() =~= old_frames);
            }
            assert(after == spec_step(before, input@[at as int], at as int, limits, theme));
        }
        at += 1;
    }
    let ghost done = spec_run(input@, limits, theme, count as int);
    proof {
        assert(done.out + spec_closes(0) =~= done.out);
    }
    let mut left = depth;
    while left > 0
        invariant
            left <= depth,
            spec_models(out@) == done.out + spec_closes((depth - left) as nat),
            blank == spec_nothing_to_draw(input@, spec_models(out@)),
        decreases left,
    {
        let ghost old_out = out@;
        out.push(RichToken::Close);
        proof {
            assert(out@.drop_last() =~= old_out);
            lemma_models_of_a_push(old_out, out@);
            lemma_nothing_after_a_push(input@, spec_models(old_out), RichTokenModel::Close);
            assert(done.out + spec_closes((depth - left + 1) as nat) =~= (done.out + spec_closes(
                (depth - left) as nat,
            )).push(RichTokenModel::Close));
        }
        left -= 1;
    }
    RichText { tokens: out, shortened: stopped, blank }
}

/// HS-7. Every linear value is between 0 and 10,000, the value of 0 is 0
/// and the value of 255 is 10,000.
proof fn lemma_linear_is_bounded(c: int)
    ensures
        0 <= spec_linear(c) <= 10000,
        spec_linear(0) == 0,
        spec_linear(255) == 10000,
{
    reveal(spec_linear);
    reveal(spec_linear_0);
    reveal(spec_linear_1);
    reveal(spec_linear_2);
    reveal(spec_linear_3);
    reveal(spec_linear_4);
    reveal(spec_linear_5);
    reveal(spec_linear_6);
    reveal(spec_linear_7);
    reveal(spec_linear_8);
    reveal(spec_linear_9);
    reveal(spec_linear_10);
    reveal(spec_linear_11);
    reveal(spec_linear_12);
    reveal(spec_linear_13);
    reveal(spec_linear_14);
    reveal(spec_linear_15);
}

/// Step 0 of a blend is the colour itself.
proof fn lemma_step_zero_is_the_colour(colour: Rgb, toward_white: bool)
    ensures
        spec_blend(colour, toward_white, 0) == colour,
{
}

/// HS-7. The last step always reaches 4.5:1: white against a background
/// of luminance up to 18,333,333 hundred-millionths, black against any
/// lighter one.
proof fn lemma_hs7_the_last_step_reaches(colour: Rgb, against: Rgb)
    ensures
        spec_contrast_ok(spec_blend(colour, spec_toward_white(against), 8), against),
{
    lemma_linear_is_bounded(against.red as int);
    lemma_linear_is_bounded(against.green as int);
    lemma_linear_is_bounded(against.blue as int);
    let last = spec_blend(colour, spec_toward_white(against), 8);
    if spec_toward_white(against) {
        assert(last == Rgb { red: 255, green: 255, blue: 255 });
        assert(spec_luminance(last) == 100_000_000);
    } else {
        assert(last == Rgb { red: 0, green: 0, blue: 0 });
        assert(spec_luminance(last) == 0);
    }
}

/// HS-7. The relative luminance of every colour lies between black's, which
/// is 0, and white's, which is 100,000,000 hundred-millionths.
pub proof fn lemma_hs7_luminance_lies_between_black_and_white(colour: Rgb)
    ensures
        0 <= spec_luminance(colour) <= 100_000_000,
        spec_luminance(Rgb { red: 0, green: 0, blue: 0 }) == 0,
        spec_luminance(Rgb { red: 255, green: 255, blue: 255 }) == 100_000_000,
{
    lemma_linear_is_bounded(colour.red as int);
    lemma_linear_is_bounded(colour.green as int);
    lemma_linear_is_bounded(colour.blue as int);
}

/// HS-7, in values: the linear values of the channels that the Oklab and
/// contrast lemmas of `crate::palette` and `crate::identity` reach, every
/// linear value between 0 and 10,000, and the luminance of the mid grey.
pub proof fn lemma_hs7_linear_in_values(c: int)
    ensures
        0 <= spec_linear(c) <= 10000,
        spec_linear(0) == 0,
        spec_linear(30) == 130,
        spec_linear(50) == 319,
        spec_linear(60) == 452,
        spec_linear(64) == 513,
        spec_linear(90) == 1022,
        spec_linear(100) == 1274,
        spec_linear(112) == 1620,
        spec_linear(128) == 2159,
        spec_linear(200) == 5776,
        spec_linear(255) == 10000,
        spec_luminance(Rgb { red: 128, green: 128, blue: 128 }) == 21_590_000,
{
    lemma_linear_is_bounded(c);
    reveal(spec_linear);
    reveal(spec_linear_1);
    reveal(spec_linear_3);
    reveal(spec_linear_4);
    reveal(spec_linear_5);
    reveal(spec_linear_6);
    reveal(spec_linear_7);
    reveal(spec_linear_8);
    reveal(spec_linear_12);
}

/// HS-7, in values: the luminance of the grey `#888888`, which the worked
/// examples of `crate::theme` (BC-3) hold against white.
pub(crate) proof fn lemma_hs7_the_luminance_of_888888()
    ensures
        spec_luminance(Rgb { red: 0x88, green: 0x88, blue: 0x88 }) == 24_620_000,
{
    reveal(spec_linear);
    reveal(spec_linear_8);
}

/// HS-7, in values: the linear values on both sides of the greys that WCAG's
/// ratios set on white and on black, for the worked examples of
/// `crate::theme_lookup` (TV-8).
pub(crate) proof fn lemma_hs7_linear_at_wcags_greys()
    ensures
        spec_linear(0x59) == 999,
        spec_linear(0x5a) == 1022,
        spec_linear(0x76) == 1812,
        spec_linear(0x77) == 1845,
        spec_linear(0x94) == 2961,
        spec_linear(0x95) == 3005,
{
    reveal(spec_linear);
    reveal(spec_linear_5);
    reveal(spec_linear_7);
    reveal(spec_linear_9);
}

/// HS-7, in values: the linear values beside the greys that the security
/// marks of `crate::theme_lookup` become in its worked examples (TV-10), and
/// of `#888888`.
pub(crate) proof fn lemma_hs7_linear_at_the_marks_greys()
    ensures
        spec_linear(1) == 3,
        spec_linear(0x88) == 2462,
        spec_linear(0xd0) == 6308,
        spec_linear(0xd1) == 6376,
        spec_linear(254) == 9911,
{
    reveal(spec_linear);
    reveal(spec_linear_0);
    reveal(spec_linear_8);
    reveal(spec_linear_13);
    reveal(spec_linear_15);
}

/// HS-7. The luminance of a grey is ten thousand times its linear value.
pub(crate) proof fn lemma_hs7_the_luminance_of_a_grey(grey: u8)
    ensures
        spec_luminance(Rgb { red: grey, green: grey, blue: grey }) == 10_000 * spec_linear(
            grey as int,
        ),
{
}

/// HS-7. The luminance of a colour by its channels, for the worked examples
/// of `crate::see_through`.
pub(crate) proof fn lemma_hs7_the_luminance_by_channels(colour: Rgb)
    ensures
        spec_luminance(colour) == 2126 * spec_linear(colour.red as int) + 7152 * spec_linear(
            colour.green as int,
        ) + 722 * spec_linear(colour.blue as int),
{
}

/// HS-7. The linear value of the next channel value is no lower, and at most
/// a hundredth of white's higher.
proof fn lemma_linear_rises_by_one(c: int)
    requires
        0 <= c < 255,
    ensures
        spec_linear(c) <= spec_linear(c + 1) <= spec_linear(c) + 100,
{
    reveal(spec_linear);
    reveal(spec_linear_0);
    reveal(spec_linear_1);
    reveal(spec_linear_2);
    reveal(spec_linear_3);
    reveal(spec_linear_4);
    reveal(spec_linear_5);
    reveal(spec_linear_6);
    reveal(spec_linear_7);
    reveal(spec_linear_8);
    reveal(spec_linear_9);
    reveal(spec_linear_10);
    reveal(spec_linear_11);
    reveal(spec_linear_12);
    reveal(spec_linear_13);
    reveal(spec_linear_14);
    reveal(spec_linear_15);
}

/// HS-7. A higher channel value never has a lower linear value.
pub(crate) proof fn lemma_hs7_linear_rises(lower: int, higher: int)
    requires
        0 <= lower <= higher <= 255,
    ensures
        spec_linear(lower) <= spec_linear(higher),
    decreases higher - lower,
{
    if lower < higher {
        lemma_hs7_linear_rises(lower, higher - 1);
        lemma_linear_rises_by_one(higher - 1);
    }
}

/// HS-7. A colour that is no lower in any channel has no lower luminance.
pub(crate) proof fn lemma_hs7_luminance_rises(lower: Rgb, higher: Rgb)
    requires
        lower.red <= higher.red,
        lower.green <= higher.green,
        lower.blue <= higher.blue,
    ensures
        spec_luminance(lower) <= spec_luminance(higher),
{
    lemma_hs7_linear_rises(lower.red as int, higher.red as int);
    lemma_hs7_linear_rises(lower.green as int, higher.green as int);
    lemma_hs7_linear_rises(lower.blue as int, higher.blue as int);
}

/// HS-7. A colour that is at most one higher in each channel has a luminance
/// at most a hundredth of white's higher.
pub(crate) proof fn lemma_hs7_the_next_colour_is_near(lower: Rgb, higher: Rgb)
    requires
        lower.red <= higher.red <= lower.red + 1,
        lower.green <= higher.green <= lower.green + 1,
        lower.blue <= higher.blue <= lower.blue + 1,
    ensures
        spec_luminance(higher) <= spec_luminance(lower) + 1_000_000,
{
    if lower.red < higher.red {
        lemma_linear_rises_by_one(lower.red as int);
    }
    if lower.green < higher.green {
        lemma_linear_rises_by_one(lower.green as int);
    }
    if lower.blue < higher.blue {
        lemma_linear_rises_by_one(lower.blue as int);
    }
}

/// HS-7, in values: the linear values that the worked examples of
/// `crate::see_through` (TW-5 and TW-7) reach.
pub(crate) proof fn lemma_hs7_linear_under_see_through_surfaces()
    ensures
        spec_linear(0) == 0,
        spec_linear(3) == 9,
        spec_linear(6) == 18,
        spec_linear(0x11) == 56,
        spec_linear(0x12) == 60,
        spec_linear(0x15) == 75,
        spec_linear(0x16) == 80,
        spec_linear(0x33) == 331,
        spec_linear(0x40) == 513,
        spec_linear(0x43) == 561,
        spec_linear(0x44) == 578,
        spec_linear(0x45) == 595,
        spec_linear(0x46) == 612,
        spec_linear(0x48) == 648,
        spec_linear(0x4a) == 685,
        spec_linear(0x55) == 908,
        spec_linear(0x56) == 931,
        spec_linear(0x57) == 953,
        spec_linear(0x59) == 999,
        spec_linear(0x74) == 1746,
        spec_linear(0x75) == 1779,
        spec_linear(0x76) == 1812,
        spec_linear(0x77) == 1845,
        spec_linear(0x78) == 1878,
        spec_linear(0x79) == 1912,
        spec_linear(0x9a) == 3231,
        spec_linear(0x9b) == 3278,
        spec_linear(0xa8) == 3916,
        spec_linear(0xb3) == 4508,
        spec_linear(0xb7) == 4735,
        spec_linear(0xc4) == 5520,
        spec_linear(0xc5) == 5583,
        spec_linear(0xc6) == 5647,
        spec_linear(0xc8) == 5776,
        spec_linear(0xcc) == 6038,
        spec_linear(0xf7) == 9301,
        spec_linear(0xf9) == 9473,
        spec_linear(0xfa) == 9560,
        spec_linear(0xfd) == 9823,
        spec_linear(0xfe) == 9911,
        spec_linear(0xff) == 10000,
{
    reveal(spec_linear);
    reveal(spec_linear_0);
    reveal(spec_linear_1);
    reveal(spec_linear_3);
    reveal(spec_linear_4);
    reveal(spec_linear_5);
    reveal(spec_linear_7);
    reveal(spec_linear_9);
    reveal(spec_linear_10);
    reveal(spec_linear_11);
    reveal(spec_linear_12);
    reveal(spec_linear_15);
}

/// HS-7, in values: the further linear values that the worked examples of
/// `crate::see_through` over known shades (TW-6, TW-10 and TW-11) reach.
pub(crate) proof fn lemma_hs7_linear_over_a_picture()
    ensures
        spec_linear(0x0b) == 33,
        spec_linear(0x13) == 65,
        spec_linear(0x14) == 70,
        spec_linear(0x17) == 86,
        spec_linear(0x18) == 91,
        spec_linear(0x1b) == 110,
        spec_linear(0x1d) == 123,
        spec_linear(0x20) == 144,
        spec_linear(0x2d) == 262,
        spec_linear(0x30) == 296,
        spec_linear(0x36) == 369,
        spec_linear(0x3a) == 423,
        spec_linear(0x3b) == 437,
        spec_linear(0x3c) == 452,
        spec_linear(0x3d) == 467,
        spec_linear(0x3e) == 482,
        spec_linear(0x3f) == 497,
        spec_linear(0x42) == 545,
        spec_linear(0x4b) == 704,
        spec_linear(0x58) == 976,
        spec_linear(0x5e) == 1119,
        spec_linear(0x7f) == 2122,
        spec_linear(0x80) == 2159,
        spec_linear(0x9c) == 3325,
        spec_linear(0xaa) == 4020,
        spec_linear(0xb0) == 4342,
        spec_linear(0xc9) == 5841,
        spec_linear(0xca) == 5906,
        spec_linear(0xcb) == 5972,
        spec_linear(0xdc) == 7157,
        spec_linear(0xe4) == 7758,
        spec_linear(0xe5) == 7835,
        spec_linear(0xfb) == 9647,
        spec_linear(0xfc) == 9734,
{
    reveal(spec_linear);
    reveal(spec_linear_0);
    reveal(spec_linear_1);
    reveal(spec_linear_2);
    reveal(spec_linear_3);
    reveal(spec_linear_4);
    reveal(spec_linear_5);
    reveal(spec_linear_7);
    reveal(spec_linear_8);
    reveal(spec_linear_9);
    reveal(spec_linear_10);
    reveal(spec_linear_11);
    reveal(spec_linear_12);
    reveal(spec_linear_13);
    reveal(spec_linear_14);
    reveal(spec_linear_15);
}

/// HS-7, in values: the further linear values that the worked examples of
/// `crate::see_through` with a grain (TW-13 and TW-14) reach.
pub(crate) proof fn lemma_hs7_linear_under_a_grain()
    ensures
        spec_linear(0x19) == 97,
        spec_linear(0x1e) == 130,
        spec_linear(0x1f) == 137,
        spec_linear(0x22) == 160,
        spec_linear(0x38) == 395,
        spec_linear(0x39) == 409,
        spec_linear(0x41) == 529,
        spec_linear(0x72) == 1683,
        spec_linear(0xc7) == 5711,
{
    reveal(spec_linear);
    reveal(spec_linear_1);
    reveal(spec_linear_2);
    reveal(spec_linear_3);
    reveal(spec_linear_4);
    reveal(spec_linear_7);
    reveal(spec_linear_12);
}

/// HS-7, in values: the linear values that the worked examples of
/// `crate::strong_scheme` (HC-5 and HC-7) reach, with that of the darkest
/// ground of a light scheme and of the lightest of a dark one (HC-1).
pub(crate) proof fn lemma_hs7_linear_in_strengthened_schemes()
    ensures
        spec_linear(0) == 0,
        spec_linear(0x09) == 27,
        spec_linear(0x20) == 144,
        spec_linear(0x21) == 152,
        spec_linear(0x3e) == 482,
        spec_linear(0x3f) == 497,
        spec_linear(0x40) == 513,
        spec_linear(0x4a) == 685,
        spec_linear(0x4b) == 704,
        spec_linear(0x55) == 908,
        spec_linear(0x56) == 931,
        spec_linear(0x62) == 1221,
        spec_linear(0x77) == 1845,
        spec_linear(0xa9) == 3968,
        spec_linear(0xaa) == 4020,
        spec_linear(0xb4) == 4564,
        spec_linear(0xb5) == 4621,
        spec_linear(0xc7) == 5711,
        spec_linear(0xc8) == 5776,
        spec_linear(0xc9) == 5841,
        spec_linear(0xe3) == 7682,
        spec_linear(0xf7) == 9301,
        spec_linear(0xf8) == 9387,
        spec_linear(0xff) == 10000,
{
    reveal(spec_linear);
    reveal(spec_linear_0);
    reveal(spec_linear_2);
    reveal(spec_linear_3);
    reveal(spec_linear_4);
    reveal(spec_linear_5);
    reveal(spec_linear_6);
    reveal(spec_linear_7);
    reveal(spec_linear_10);
    reveal(spec_linear_11);
    reveal(spec_linear_12);
    reveal(spec_linear_14);
    reveal(spec_linear_15);
}

/// HS-7. What the contrast check computes: two colours have a contrast of
/// at least 4.5:1 exactly when twice the lighter luminance plus 0.05 is at
/// least nine times the darker plus 0.05, in hundred-millionths.
pub proof fn lemma_hs7_contrast_is_the_ratio_of_luminances(a: Rgb, b: Rgb)
    ensures
        spec_contrast_ok(a, b) <==> (if spec_luminance(a) >= spec_luminance(b) {
            2 * (spec_luminance(a) + 5_000_000) >= 9 * (spec_luminance(b) + 5_000_000)
        } else {
            2 * (spec_luminance(b) + 5_000_000) >= 9 * (spec_luminance(a) + 5_000_000)
        }),
{
}

/// HS-7. Colour contrast: an adjusted colour has a contrast of at least
/// 4.5:1 against the background it was adjusted for, whatever the two
/// colours are, and a colour that already has it is left as it is.
pub proof fn lemma_hs7_adjusted_colours_contrast(colour: Rgb, against: Rgb)
    ensures
        spec_contrast_ok(spec_adjust(colour, against), against),
        spec_contrast_ok(colour, against) ==> spec_adjust(colour, against) == colour,
{
    lemma_step_zero_is_the_colour(colour, spec_toward_white(against));
    lemma_adjust_from_reaches(colour, against, 0);
}

/// From any step, the adjustment ends on a colour that reaches 4.5:1.
proof fn lemma_adjust_from_reaches(colour: Rgb, against: Rgb, step: int)
    requires
        0 <= step <= 8,
    ensures
        spec_contrast_ok(spec_adjust_from(colour, against, step), against),
    decreases 8 - step,
{
    if step >= 8 {
        lemma_hs7_the_last_step_reaches(colour, against);
    } else if !spec_contrast_ok(spec_blend(colour, spec_toward_white(against), step), against) {
        lemma_adjust_from_reaches(colour, against, step + 1);
    }
}

/// Ten to a power grows by ten.
proof fn lemma_pow10(n: nat)
    ensures
        spec_pow10(n + 1) == 10 * spec_pow10(n),
        spec_pow10(n) >= 1,
        n <= 9 ==> spec_pow10(n) <= 1_000_000_000,
    decreases n,
{
    if n > 0 {
        lemma_pow10((n - 1) as nat);
    }
    reveal_with_fuel(spec_pow10, 11);
}

/// The models of a list that grew by one token.
proof fn lemma_models_of_a_push(before: Seq<RichToken>, after: Seq<RichToken>)
    requires
        after.len() == before.len() + 1,
        after.drop_last() == before,
    ensures
        spec_models(after) == spec_models(before).push(after.last()@),
{
    assert(spec_models(after) =~= spec_models(before).push(after.last()@));
}

/// What one more token adds to a run of tokens: to its depth, its spans,
/// its text and the facts of where its tokens come from.
proof fn lemma_one_more_token(
    input: Seq<HtmlToken>,
    theme: Theme,
    out: Seq<RichTokenModel>,
    token: RichTokenModel,
    max: int,
)
    ensures
        spec_depth(out.push(token)) == spec_depth(out) + match token {
            RichTokenModel::Open { .. } => 1int,
            RichTokenModel::Close => -1int,
            _ => 0int,
        },
        spec_depths_ok(out.push(token), max) == (spec_depths_ok(out, max) && 0 <= spec_depth(
            out.push(token),
        ) <= max),
        spec_spans(out.push(token)) == spec_spans(out) + if spec_is_span(token) {
            1nat
        } else {
            0nat
        },
        spec_text_len(out.push(token)) == spec_text_len(out) + spec_token_text_len(token),
        spec_out_text(input, out.push(token)) == spec_out_text(input, out) + spec_token_text(
            input,
            token,
        ),
        (forall|k: int| 0 <= k < out.len() ==> spec_token_from(input, theme, #[trigger] out[k]))
            && spec_token_from(input, theme, token) ==> forall|k: int|
            0 <= k < out.push(token).len() ==> spec_token_from(
                input,
                theme,
                #[trigger] out.push(token)[k],
            ),
{
    assert(out.push(token).drop_last() =~= out);
    assert(out.push(token).last() == token);
}

/// A start of a text is a start of the text with more after it.
proof fn lemma_prefix_of_more(start: Seq<u8>, whole: Seq<u8>, more: Seq<u8>)
    requires
        spec_is_prefix(start, whole),
    ensures
        spec_is_prefix(start, whole + more),
        spec_is_prefix(whole, whole + more),
        spec_is_prefix(whole, whole),
{
    assert((whole + more).take(start.len() as int) =~= whole.take(start.len() as int));
    assert((whole + more).take(whole.len() as int) =~= whole);
    assert(whole.take(whole.len() as int) =~= whole);
}

/// A text is a start of itself.
proof fn lemma_prefix_of_itself(whole: Seq<u8>)
    ensures
        spec_is_prefix(whole, whole),
{
    assert(whole.take(whole.len() as int) =~= whole);
}

/// A text with the first bytes of another after it is a start of the two
/// texts joined.
proof fn lemma_prefix_with_a_cut(whole: Seq<u8>, more: Seq<u8>, keep: int)
    requires
        0 <= keep <= more.len(),
    ensures
        spec_is_prefix(whole + more.take(keep), whole + more),
{
    assert((whole + more).take((whole + more.take(keep)).len() as int) =~= whole + more.take(keep));
}

/// HS-5. A cut never falls inside a character: the place a text is cut at
/// is at or before the place asked for and is a character boundary of the
/// text.
pub proof fn lemma_hs5_a_cut_is_at_a_character_boundary(text: Seq<char>, at: int)
    requires
        0 <= at < vstd::utf8::encode_utf8(text).len(),
    ensures
        0 <= spec_cut(vstd::utf8::encode_utf8(text), at) <= at,
        vstd::utf8::is_char_boundary(
            vstd::utf8::encode_utf8(text),
            spec_cut(vstd::utf8::encode_utf8(text), at),
        ),
    decreases at,
{
    let bytes = vstd::utf8::encode_utf8(text);
    vstd::utf8::encode_utf8_valid_utf8(text);
    if at <= 0 {
        vstd::utf8::is_char_boundary_start_end_of_seq(bytes);
    } else if vstd::utf8::is_continuation_byte(bytes[at]) {
        lemma_hs5_a_cut_is_at_a_character_boundary(text, at - 1);
    } else {
        vstd::utf8::is_char_boundary_iff_not_is_continuation_byte(bytes, at);
    }
}

/// The facts of a run hold after one more token of the input.
proof fn lemma_step_keeps_the_run_ok(
    input: Seq<HtmlToken>,
    limits: Limits,
    theme: Theme,
    at: int,
    run: Run,
)
    requires
        0 <= at < input.len(),
        spec_run_ok(input, limits, theme, at, run),
    ensures
        spec_run_ok(input, limits, theme, at + 1, spec_step(run, input[at], at, limits, theme)),
{
    let next = spec_step(run, input[at], at, limits, theme);
    let kept = spec_kept_text(input, theme, at);
    let added = if spec_skip(input, theme, at) == 0 {
        spec_text_bytes(input[at])
    } else {
        Seq::<u8>::empty()
    };
    assert(spec_kept_text(input, theme, at + 1) == kept + added);
    lemma_prefix_of_more(spec_out_text(input, run.out), kept, added);
    if run.stopped {
    } else {
        match input[at] {
            HtmlToken::Open { tag, attrs } => {
                assert(added =~= Seq::<u8>::empty());
                assert(kept + added =~= kept);
                if run.skip > 0 {
                } else {
                    let class = spec_classify(tag@, attrs@, theme);
                    match class {
                        ClassModel::Skip => {},
                        ClassModel::Transparent => {
                            assert(run.frames.push(false).drop_last() =~= run.frames);
                        },
                        ClassModel::Break => {
                            assert(run.frames.push(false).drop_last() =~= run.frames);
                            lemma_one_more_token(
                                input,
                                theme,
                                run.out,
                                RichTokenModel::Break { source: at },
                                limits.max_depth as int,
                            );
                        },
                        ClassModel::Rule => {
                            assert(run.frames.push(false).drop_last() =~= run.frames);
                            lemma_one_more_token(
                                input,
                                theme,
                                run.out,
                                RichTokenModel::Rule { source: at },
                                limits.max_depth as int,
                            );
                        },
                        ClassModel::Image { src, alt } => {
                            assert(run.frames.push(false).drop_last() =~= run.frames);
                            lemma_one_more_token(
                                input,
                                theme,
                                run.out,
                                RichTokenModel::Image { source: at, src, alt },
                                limits.max_depth as int,
                            );
                        },
                        ClassModel::Element(kind) => {
                            assert(run.frames.push(false).drop_last() =~= run.frames);
                            assert(run.frames.push(true).drop_last() =~= run.frames);
                            lemma_one_more_token(
                                input,
                                theme,
                                run.out,
                                RichTokenModel::Open { kind, source: at },
                                limits.max_depth as int,
                            );
                        },
                    }
                }
            },
            HtmlToken::Close => {
                assert(added =~= Seq::<u8>::empty());
                assert(kept + added =~= kept);
                if run.skip == 0 && run.frames.len() > 0 && run.frames.last() {
                    lemma_one_more_token(
                        input,
                        theme,
                        run.out,
                        RichTokenModel::Close,
                        limits.max_depth as int,
                    );
                }
            },
            HtmlToken::Text(text) => {
                let bytes = vstd::utf8::encode_utf8(text@);
                let len = bytes.len();
                vstd::utf8::encode_utf8_valid_utf8(text@);
                vstd::utf8::is_char_boundary_start_end_of_seq(bytes);
                if run.skip > 0 {
                    assert(kept + added =~= kept);
                } else if len == 0 {
                    assert(kept + added =~= kept);
                } else if run.spans >= limits.max_spans {
                } else if run.text + len <= limits.max_text {
                    let token = RichTokenModel::Text { source: at, len: len as int };
                    lemma_one_more_token(input, theme, run.out, token, limits.max_depth as int);
                    assert(bytes.take(len as int) =~= bytes);
                    lemma_prefix_of_itself(kept + added);
                } else {
                    let keep = spec_cut(bytes, limits.max_text - run.text);
                    lemma_hs5_a_cut_is_at_a_character_boundary(text@, limits.max_text - run.text);
                    if keep > 0 {
                        let token = RichTokenModel::Text { source: at, len: keep };
                        lemma_one_more_token(input, theme, run.out, token, limits.max_depth as int);
                        lemma_prefix_with_a_cut(kept, bytes, keep);
                    }
                }
            },
        }
    }
}

/// The facts of a run hold after any number of the input's tokens.
proof fn lemma_the_run_is_ok(input: Seq<HtmlToken>, limits: Limits, theme: Theme, upto: int)
    requires
        0 <= upto <= input.len(),
    ensures
        spec_run_ok(input, limits, theme, upto, spec_run(input, limits, theme, upto)),
    decreases upto,
{
    if upto <= 0 {
        let run = spec_run(input, limits, theme, upto);
        assert(spec_out_text(input, run.out) =~= Seq::<u8>::empty());
        assert(spec_kept_text(input, theme, upto).take(0) =~= Seq::<u8>::empty());
    } else {
        lemma_the_run_is_ok(input, limits, theme, upto - 1);
        lemma_step_keeps_the_run_ok(
            input,
            limits,
            theme,
            upto - 1,
            spec_run(input, limits, theme, upto - 1),
        );
    }
}

/// Closing the nodes that are open keeps what holds of a run of tokens and
/// leaves none open.
proof fn lemma_closing_the_open_nodes(
    input: Seq<HtmlToken>,
    theme: Theme,
    out: Seq<RichTokenModel>,
    count: nat,
    max: int,
)
    requires
        spec_depths_ok(out, max),
        spec_depth(out) >= count,
        spec_depth(out) <= max,
        forall|k: int| 0 <= k < out.len() ==> spec_token_from(input, theme, #[trigger] out[k]),
    ensures
        spec_depths_ok(out + spec_closes(count), max),
        spec_depth(out + spec_closes(count)) == spec_depth(out) - count,
        spec_spans(out + spec_closes(count)) == spec_spans(out),
        spec_text_len(out + spec_closes(count)) == spec_text_len(out),
        spec_out_text(input, out + spec_closes(count)) == spec_out_text(input, out),
        forall|k: int|
            0 <= k < (out + spec_closes(count)).len() ==> spec_token_from(
                input,
                theme,
                #[trigger] (out + spec_closes(count))[k],
            ),
    decreases count,
{
    if count == 0 {
        assert(out + spec_closes(0) =~= out);
    } else {
        let fewer = out + spec_closes((count - 1) as nat);
        lemma_closing_the_open_nodes(input, theme, out, (count - 1) as nat, max);
        lemma_one_more_token(input, theme, fewer, RichTokenModel::Close, max);
        assert(out + spec_closes(count) =~= fewer.push(RichTokenModel::Close));
        assert(spec_out_text(input, fewer) + spec_token_text(input, RichTokenModel::Close)
            =~= spec_out_text(input, fewer));
    }
}

/// HS-9. Every open input element at a frame that is a spoiler has a
/// spoiler among the output's open nodes up to that frame's level: its own
/// node, or the node at the last level when it was flattened there.
spec fn spec_covered(io: Seq<bool>, frames: Seq<bool>, oo: Seq<bool>) -> bool {
    forall|i: int|
        0 <= i < frames.len() && #[trigger] io[i] ==> oo.take(
            spec_open_frames(frames.take(i + 1)) as int,
        ).contains(true)
}

/// HS-9. How the input's open elements stand to a run that goes on: one
/// frame for each outside a dropped element, the rest dropped; one open
/// node of the output for each level of depth; the last level, when it is
/// reached, a spoiler; and every spoiler element covered.
spec fn spec_open_ok(input: Seq<HtmlToken>, limits: Limits, upto: int, run: Run) -> bool {
    &&& spec_input_open(input, upto).len() == run.frames.len() + run.skip
    &&& spec_output_open(run.out).len() == run.depth
    &&& run.depth == limits.max_depth && run.depth > 0 ==> spec_output_open(run.out)[run.depth - 1]
    &&& spec_covered(spec_input_open(input, upto), run.frames, spec_output_open(run.out))
}

/// HS-9. What holds of a run after the first `upto` tokens: every token of
/// its output from inside a spoiler element lies inside a spoiler node,
/// and, while it goes on, `spec_open_ok`.
spec fn spec_spoilers_ok(input: Seq<HtmlToken>, limits: Limits, upto: int, run: Run) -> bool {
    &&& forall|k: int|
        0 <= k < run.out.len() ==> #[trigger] spec_inside_a_spoiler(input, run.out, k)
    &&& !run.stopped ==> spec_open_ok(input, limits, upto, run)
}

/// Frames up to a place open no more nodes than all of them.
proof fn lemma_open_frames_prefix(frames: Seq<bool>, n: int)
    requires
        0 <= n <= frames.len(),
    ensures
        spec_open_frames(frames.take(n)) <= spec_open_frames(frames),
    decreases frames.len(),
{
    if n == frames.len() {
        assert(frames.take(n) =~= frames);
    } else {
        assert(frames.drop_last().take(n) =~= frames.take(n));
        lemma_open_frames_prefix(frames.drop_last(), n);
    }
}

/// A `true` among the first `n` places is among the first `m >= n` and in
/// the whole.
proof fn lemma_take_contains(s: Seq<bool>, n: int, m: int)
    requires
        0 <= n <= m <= s.len(),
        s.take(n).contains(true),
    ensures
        s.take(m).contains(true),
        s.contains(true),
{
    let j = choose|j: int| 0 <= j < s.take(n).len() && s.take(n)[j] == true;
    assert(s.take(m)[j] == s[j]);
}

/// HS-9. A new frame keeps the old frames covered, and covers its own
/// element when the caller shows it.
proof fn lemma_cover_push(
    io: Seq<bool>,
    frames: Seq<bool>,
    oo: Seq<bool>,
    x: bool,
    b: bool,
    oo2: Seq<bool>,
)
    requires
        spec_covered(io, frames, oo),
        io.len() == frames.len(),
        spec_open_frames(frames) <= oo.len(),
        oo.len() <= oo2.len(),
        oo2.take(oo.len() as int) == oo,
        x ==> oo2.take(spec_open_frames(frames.push(b)) as int).contains(true),
    ensures
        spec_covered(io.push(x), frames.push(b), oo2),
{
    assert forall|i: int|
        0 <= i < frames.push(b).len() && #[trigger] io.push(x)[i] implies oo2.take(
        spec_open_frames(frames.push(b).take(i + 1)) as int,
    ).contains(true) by {
        if i < frames.len() {
            assert(frames.push(b).take(i + 1) =~= frames.take(i + 1));
            assert(io.push(x)[i] == io[i]);
            lemma_open_frames_prefix(frames, i + 1);
            let n = spec_open_frames(frames.take(i + 1)) as int;
            assert(oo2.take(n) =~= oo.take(n));
        } else {
            assert(frames.push(b).take(i + 1) =~= frames.push(b));
        }
    }
}

/// HS-9. Closing the innermost frame keeps the others covered.
proof fn lemma_cover_pop(io: Seq<bool>, frames: Seq<bool>, oo: Seq<bool>, oo2: Seq<bool>)
    requires
        spec_covered(io, frames, oo),
        io.len() == frames.len(),
        frames.len() > 0,
        spec_open_frames(frames.drop_last()) <= oo2.len(),
        oo2.len() <= oo.len(),
        oo.take(oo2.len() as int) == oo2,
    ensures
        spec_covered(io.drop_last(), frames.drop_last(), oo2),
{
    assert forall|i: int|
        0 <= i < frames.drop_last().len() && #[trigger] io.drop_last()[i] implies oo2.take(
        spec_open_frames(frames.drop_last().take(i + 1)) as int,
    ).contains(true) by {
        assert(frames.drop_last().take(i + 1) =~= frames.take(i + 1));
        assert(io.drop_last()[i] == io[i]);
        lemma_open_frames_prefix(frames.drop_last(), i + 1);
        let n = spec_open_frames(frames.take(i + 1)) as int;
        assert(oo2.take(n) =~= oo.take(n));
    }
}

/// HS-9. An element opened or closed inside a dropped one leaves the
/// frames covered.
proof fn lemma_cover_inside_a_drop(io: Seq<bool>, frames: Seq<bool>, oo: Seq<bool>, x: bool)
    requires
        spec_covered(io, frames, oo),
        frames.len() <= io.len(),
    ensures
        spec_covered(io.push(x), frames, oo),
        frames.len() < io.len() ==> spec_covered(io.drop_last(), frames, oo),
{
    assert forall|i: int| 0 <= i < frames.len() && #[trigger] io.push(x)[i] implies oo.take(
        spec_open_frames(frames.take(i + 1)) as int,
    ).contains(true) by {
        assert(io.push(x)[i] == io[i]);
    }
    if frames.len() < io.len() {
        assert forall|i: int| 0 <= i < frames.len() && #[trigger] io.drop_last()[i] implies oo.take(
            spec_open_frames(frames.take(i + 1)) as int,
        ).contains(true) by {
            assert(io.drop_last()[i] == io[i]);
        }
    }
}

/// HS-9. Outside a dropped element, a position inside a spoiler element is
/// inside a spoiler node.
proof fn lemma_inside_from_cover(io: Seq<bool>, frames: Seq<bool>, oo: Seq<bool>)
    requires
        spec_covered(io, frames, oo),
        io.len() == frames.len(),
        spec_open_frames(frames) <= oo.len(),
    ensures
        io.contains(true) ==> oo.contains(true),
{
    if io.contains(true) {
        let i = choose|i: int| 0 <= i < io.len() && io[i] == true;
        lemma_open_frames_prefix(frames, i + 1);
        lemma_take_contains(oo, spec_open_frames(frames.take(i + 1)) as int, oo.len() as int);
    }
}

/// The output's open nodes after one more token.
proof fn lemma_output_open_push(out: Seq<RichTokenModel>, t: RichTokenModel)
    ensures
        spec_output_open(out.push(t)) == match t {
            RichTokenModel::Open { kind, .. } => spec_output_open(out).push(kind is Spoiler),
            RichTokenModel::Close => if spec_output_open(out).len() == 0 {
                spec_output_open(out)
            } else {
                spec_output_open(out).drop_last()
            },
            _ => spec_output_open(out),
        },
{
    assert(out.push(t).drop_last() =~= out);
}

/// HS-9. A token added inside a spoiler node, when it comes from inside a
/// spoiler element, keeps every token of the output inside one.
proof fn lemma_inside_after_push(input: Seq<HtmlToken>, out: Seq<RichTokenModel>, t: RichTokenModel)
    requires
        forall|k: int| 0 <= k < out.len() ==> #[trigger] spec_inside_a_spoiler(input, out, k),
        spec_source(t) is Some ==> (spec_input_open(input, spec_source(t)->Some_0).contains(true)
            ==> spec_output_open(out).contains(true)),
    ensures
        forall|k: int|
            0 <= k < out.push(t).len() ==> #[trigger] spec_inside_a_spoiler(input, out.push(t), k),
{
    let pushed = out.push(t);
    assert forall|k: int| 0 <= k < pushed.len() implies #[trigger] spec_inside_a_spoiler(
        input,
        pushed,
        k,
    ) by {
        if k < out.len() {
            assert(pushed.take(k) =~= out.take(k));
            assert(pushed[k] == out[k]);
            assert(spec_inside_a_spoiler(input, out, k));
        } else {
            assert(pushed.take(k) =~= out);
            assert(pushed[k] == t);
        }
    }
}

/// HS-9. A spoiler element is classified as a spoiler.
proof fn lemma_spoiler_class(token: HtmlToken, theme: Theme)
    requires
        spec_spoiler_element(token),
    ensures
        token matches HtmlToken::Open { tag, attrs } && spec_classify(
            tag@,
            attrs@,
            theme,
        ) matches ClassModel::Element(kind) && kind is Spoiler,
{
    reveal(spec_classify);
}

/// HS-9. The facts of `spec_spoilers_ok` hold after one more token of the
/// input.
proof fn lemma_step_keeps_spoilers(
    input: Seq<HtmlToken>,
    limits: Limits,
    theme: Theme,
    at: int,
    run: Run,
)
    requires
        0 <= at < input.len(),
        spec_run_ok(input, limits, theme, at, run),
        spec_spoilers_ok(input, limits, at, run),
    ensures
        spec_spoilers_ok(input, limits, at + 1, spec_step(run, input[at], at, limits, theme)),
{
    let next = spec_step(run, input[at], at, limits, theme);
    let io = spec_input_open(input, at);
    let oo = spec_output_open(run.out);
    if !run.stopped {
        if run.skip == 0 {
            lemma_inside_from_cover(io, run.frames, oo);
        }
        match input[at] {
            HtmlToken::Open { tag, attrs } => {
                let x = spec_spoiler_element(input[at]);
                assert(spec_input_open(input, at + 1) == io.push(x));
                if run.skip > 0 {
                    lemma_cover_inside_a_drop(io, run.frames, oo, x);
                } else {
                    if x {
                        lemma_spoiler_class(input[at], theme);
                    }
                    assert(oo.take(oo.len() as int) =~= oo);
                    match spec_classify(tag@, attrs@, theme) {
                        ClassModel::Skip => {
                            lemma_cover_inside_a_drop(io, run.frames, oo, x);
                        },
                        ClassModel::Transparent => {
                            lemma_cover_push(io, run.frames, oo, x, false, oo);
                        },
                        ClassModel::Break => {
                            let t = RichTokenModel::Break { source: at };
                            lemma_output_open_push(run.out, t);
                            lemma_inside_after_push(input, run.out, t);
                            lemma_cover_push(io, run.frames, oo, x, false, oo);
                        },
                        ClassModel::Rule => {
                            let t = RichTokenModel::Rule { source: at };
                            lemma_output_open_push(run.out, t);
                            lemma_inside_after_push(input, run.out, t);
                            lemma_cover_push(io, run.frames, oo, x, false, oo);
                        },
                        ClassModel::Image { src, alt } => {
                            let t = RichTokenModel::Image { source: at, src, alt };
                            lemma_output_open_push(run.out, t);
                            lemma_inside_after_push(input, run.out, t);
                            lemma_cover_push(io, run.frames, oo, x, false, oo);
                        },
                        ClassModel::Element(kind) => {
                            assert(run.frames.push(false).drop_last() =~= run.frames);
                            assert(run.frames.push(true).drop_last() =~= run.frames);
                            if !spec_opens(kind, run.depth, limits) {
                                if !(kind is Spoiler && limits.max_depth == 0) {
                                    if x {
                                        assert(oo[run.depth - 1]);
                                    }
                                    lemma_cover_push(io, run.frames, oo, x, false, oo);
                                }
                            } else {
                                let t = RichTokenModel::Open { kind, source: at };
                                let oo2 = oo.push(kind is Spoiler);
                                lemma_output_open_push(run.out, t);
                                lemma_inside_after_push(input, run.out, t);
                                assert(oo2.take(oo.len() as int) =~= oo);
                                assert(oo2.take(oo2.len() as int) =~= oo2);
                                if x {
                                    assert(oo2[oo.len() as int]);
                                }
                                lemma_cover_push(io, run.frames, oo, x, true, oo2);
                            }
                        },
                    }
                }
            },
            HtmlToken::Close => {
                if run.skip > 0 {
                    assert(spec_input_open(input, at + 1) == io.drop_last());
                    lemma_cover_inside_a_drop(io, run.frames, oo, false);
                } else if run.frames.len() > 0 {
                    assert(spec_input_open(input, at + 1) == io.drop_last());
                    if run.frames.last() {
                        let t = RichTokenModel::Close;
                        lemma_output_open_push(run.out, t);
                        lemma_inside_after_push(input, run.out, t);
                        assert(oo.take(oo.drop_last().len() as int) =~= oo.drop_last());
                        lemma_cover_pop(io, run.frames, oo, oo.drop_last());
                    } else {
                        assert(oo.take(oo.len() as int) =~= oo);
                        lemma_cover_pop(io, run.frames, oo, oo);
                    }
                } else {
                    assert(spec_input_open(input, at + 1) == io);
                }
            },
            HtmlToken::Text(text) => {
                assert(spec_input_open(input, at + 1) == io);
                let len = vstd::utf8::encode_utf8(text@).len();
                if run.skip == 0 && len > 0 && run.spans < limits.max_spans {
                    if run.text + len <= limits.max_text {
                        let t = RichTokenModel::Text { source: at, len: len as int };
                        lemma_output_open_push(run.out, t);
                        lemma_inside_after_push(input, run.out, t);
                    } else {
                        let keep = spec_cut(
                            vstd::utf8::encode_utf8(text@),
                            limits.max_text - run.text,
                        );
                        if keep > 0 {
                            let t = RichTokenModel::Text { source: at, len: keep };
                            lemma_inside_after_push(input, run.out, t);
                        }
                    }
                }
            },
        }
    }
}

/// HS-9. The facts of `spec_spoilers_ok` hold after any number of the
/// input's tokens.
proof fn lemma_spoilers_of_the_run(input: Seq<HtmlToken>, limits: Limits, theme: Theme, upto: int)
    requires
        0 <= upto <= input.len(),
    ensures
        spec_spoilers_ok(input, limits, upto, spec_run(input, limits, theme, upto)),
    decreases upto,
{
    if upto > 0 {
        lemma_spoilers_of_the_run(input, limits, theme, upto - 1);
        lemma_the_run_is_ok(input, limits, theme, upto - 1);
        lemma_step_keeps_spoilers(
            input,
            limits,
            theme,
            upto - 1,
            spec_run(input, limits, theme, upto - 1),
        );
    } else {
        let run = spec_run(input, limits, theme, upto);
        assert(spec_input_open(input, upto) =~= Seq::<bool>::empty());
        assert(spec_output_open(run.out) =~= Seq::<bool>::empty());
    }
}

/// HS-9. Every token of the sanitizer's answer that comes from inside a
/// spoiler element lies inside a spoiler node.
proof fn lemma_hs9_the_answer_keeps_spoilers(input: Seq<HtmlToken>, limits: Limits, theme: Theme)
    ensures
        forall|k: int|
            0 <= k < spec_sanitize(input, limits, theme).0.len()
                ==> #[trigger] spec_inside_a_spoiler(
                input,
                spec_sanitize(input, limits, theme).0,
                k,
            ),
{
    let run = spec_run(input, limits, theme, input.len() as int);
    lemma_spoilers_of_the_run(input, limits, theme, input.len() as int);
    let tokens = run.out + spec_closes(run.depth);
    assert forall|k: int| 0 <= k < tokens.len() implies #[trigger] spec_inside_a_spoiler(
        input,
        tokens,
        k,
    ) by {
        if k < run.out.len() {
            assert(tokens.take(k) =~= run.out.take(k));
            assert(tokens[k] == run.out[k]);
            assert(spec_inside_a_spoiler(input, run.out, k));
        } else {
            assert(tokens[k] == RichTokenModel::Close);
        }
    }
}

/// HS-8. A token added to an output draws something, or leaves what it has
/// to draw as it was.
proof fn lemma_nothing_after_a_push(
    input: Seq<HtmlToken>,
    out: Seq<RichTokenModel>,
    t: RichTokenModel,
)
    ensures
        spec_nothing_to_draw(input, out.push(t)) == (spec_nothing_to_draw(input, out)
            && !spec_draws(input, t)),
{
    let pushed = out.push(t);
    if spec_nothing_to_draw(input, pushed) {
        assert forall|k: int| 0 <= k < out.len() implies !spec_draws(input, #[trigger] out[k]) by {
            assert(pushed[k] == out[k]);
        }
        assert(pushed[out.len() as int] == t);
    }
    if spec_nothing_to_draw(input, out) && !spec_draws(input, t) {
        assert forall|k: int| 0 <= k < pushed.len() implies !spec_draws(
            input,
            #[trigger] pushed[k],
        ) by {
            if k < out.len() {
                assert(pushed[k] == out[k]);
            }
        }
    }
}

/// HS-8. A text run draws something exactly when one of its kept bytes is
/// not ASCII white space.
proof fn lemma_text_draws(input: Seq<HtmlToken>, at: int, len: int, bytes: Seq<u8>)
    requires
        0 <= at < input.len(),
        bytes == spec_text_bytes(input[at]),
        0 <= len <= bytes.len(),
    ensures
        spec_draws(input, RichTokenModel::Text { source: at, len }) == exists|i: int|
            0 <= i < len && !spec_ascii_space(#[trigger] bytes[i]),
{
    let token = RichTokenModel::Text { source: at, len };
    let shown = spec_token_text(input, token);
    assert(shown =~= bytes.take(len));
    if exists|i: int| 0 <= i < len && !spec_ascii_space(#[trigger] bytes[i]) {
        let i = choose|i: int| 0 <= i < len && !spec_ascii_space(#[trigger] bytes[i]);
        assert(shown[i] == bytes[i]);
    }
    if spec_draws(input, token) {
        let i = choose|i: int| 0 <= i < shown.len() && !spec_ascii_space(#[trigger] shown[i]);
        assert(shown[i] == bytes[i]);
    }
}

/// HS-1 to HS-7, HS-9. The sanitizer's answer has every property of
/// `spec_sanitized_ok`, for every input, every limits and every theme.
pub proof fn lemma_hs_the_answer_is_sanitized(input: Seq<HtmlToken>, limits: Limits, theme: Theme)
    ensures
        spec_sanitized_ok(
            input,
            limits,
            theme,
            spec_sanitize(input, limits, theme).0,
            spec_sanitize(input, limits, theme).1,
        ),
{
    let count = input.len() as int;
    let run = spec_run(input, limits, theme, count);
    lemma_the_run_is_ok(input, limits, theme, count);
    lemma_closing_the_open_nodes(input, theme, run.out, run.depth, limits.max_depth as int);
    lemma_hs9_the_answer_keeps_spoilers(input, limits, theme);
}

/// HS-1. Tags: an element is dropped with its content exactly when its tag
/// is `mx-reply`, `script` or `style`, and only a tag of the allowlist
/// makes a node, a line break, a rule or an image. Every other element
/// keeps only its content.
pub proof fn lemma_hs1_only_the_allowlist_makes_nodes(
    tag: Seq<char>,
    attrs: Seq<HtmlAttr>,
    theme: Theme,
)
    ensures
        spec_classify(tag, attrs, theme) is Skip <==> (tag == "mx-reply"@ || tag == "script"@ || tag
            == "style"@),
        !(spec_classify(tag, attrs, theme) is Skip) && !(spec_classify(
            tag,
            attrs,
            theme,
        ) is Transparent) ==> spec_on_allowlist(tag),
{
    reveal(spec_classify);
}

/// HS-2. Attributes: a link's target is its element's `href`, has an
/// allowed scheme and is no Matrix link; an image's source is its element's
/// `src` and is an
/// `mxc://` URI component 4's parser accepts; an ordered list's start and a
/// code's language are what their attributes name under the rules.
pub proof fn lemma_hs2_what_survives_of_the_attributes(
    tag: Seq<char>,
    attrs: Seq<HtmlAttr>,
    theme: Theme,
)
    ensures
        spec_classify(tag, attrs, theme) matches ClassModel::Element(KindModel::Link { href })
            ==> spec_attr(attrs, "href"@) == Some(href) && spec_link_ok(href) && !spec_matrix_link(
            href,
        ),
        spec_classify(tag, attrs, theme) matches ClassModel::Image { src, alt } ==> spec_attr(
            attrs,
            "src"@,
        ) == Some(src) && mxc_uri_ok(vstd::utf8::encode_utf8(src)) && alt == spec_attr(
            attrs,
            "alt"@,
        ),
        spec_classify(tag, attrs, theme) matches ClassModel::Element(
            KindModel::OrderedList { start },
        ) ==> start == spec_list_start(attrs),
        spec_classify(tag, attrs, theme) matches ClassModel::Element(KindModel::Code { language })
            ==> language == spec_code_language(attrs),
{
    reveal(spec_classify);
}

/// The UTF-8 bytes of a text of ASCII characters are its characters.
proof fn lemma_ascii_bytes(text: Seq<char>)
    requires
        forall|k: int| 0 <= k < text.len() ==> (#[trigger] text[k]) as u32 <= 0x7f,
    ensures
        vstd::utf8::encode_utf8(text).len() == text.len(),
        forall|k: int|
            0 <= k < text.len() ==> #[trigger] vstd::utf8::encode_utf8(text)[k] == text[k] as u8,
{
    assert(vstd::utf8::is_ascii_chars(text)) by {
        assert forall|k: int| 0 <= k < text.len() implies '\0' <= #[trigger] text[k]
            <= '\u{7f}' by {
            assert(text[k] as u32 <= 0x7f);
        }
    }
    vstd::utf8::is_ascii_chars_encode_utf8(text);
}

/// HS-3. Matrix links: an element becomes a Matrix link only when it is an
/// `a` whose `href` component 4's parser accepts as a `matrix:` URI or an
/// `https://matrix.to/#/` link, and its target is then that `href`,
/// unchanged. An `a` whose `href` the parser accepts is a Matrix link, and
/// one whose `href` it refuses is an ordinary link under HS-2, an app link or
/// its content alone.
pub proof fn lemma_hs3_matrix_links_come_from_the_parser(
    tag: Seq<char>,
    attrs: Seq<HtmlAttr>,
    theme: Theme,
)
    ensures
        spec_classify(tag, attrs, theme) matches ClassModel::Element(KindModel::MatrixLink { href })
            ==> tag == "a"@ && spec_attr(attrs, "href"@) == Some(href) && spec_matrix_link(href),
        tag == "a"@ ==> (match spec_attr(attrs, "href"@) {
            Some(href) => spec_classify(tag, attrs, theme) == (if spec_matrix_link(href) {
                ClassModel::Element(KindModel::MatrixLink { href })
            } else if spec_link_ok(href) {
                ClassModel::Element(KindModel::Link { href })
            } else if spec_app_target(href) {
                ClassModel::Element(KindModel::AppLink { href })
            } else {
                ClassModel::Transparent
            }),
            None => spec_classify(tag, attrs, theme) is Transparent,
        }),
{
    reveal(spec_classify);
}

/// HS-3. Matrix links: a `matrix:` target has none of the schemes a link
/// may keep, so an element whose `matrix:` target the parser refuses is not
/// a link. A `https://matrix.to/#/` target the parser refuses is an ordinary
/// `https` link.
pub proof fn lemma_hs3_a_matrix_uri_is_no_link(href: Seq<char>)
    requires
        spec_starts_with(vstd::utf8::encode_utf8(href), vstd::utf8::encode_utf8("matrix:"@)),
    ensures
        !spec_link_ok(href),
{
    reveal_strlit("matrix:");
    reveal_strlit("https:");
    reveal_strlit("http:");
    reveal_strlit("ftp:");
    reveal_strlit("mailto:");
    reveal_strlit("magnet:");
    lemma_ascii_bytes("matrix:"@);
    lemma_ascii_bytes("https:"@);
    lemma_ascii_bytes("http:"@);
    lemma_ascii_bytes("ftp:"@);
    lemma_ascii_bytes("mailto:"@);
    lemma_ascii_bytes("magnet:"@);
    let bytes = vstd::utf8::encode_utf8(href);
    let matrix = vstd::utf8::encode_utf8("matrix:"@);
    let https = vstd::utf8::encode_utf8("https:"@);
    let http = vstd::utf8::encode_utf8("http:"@);
    let ftp = vstd::utf8::encode_utf8("ftp:"@);
    let mailto = vstd::utf8::encode_utf8("mailto:"@);
    let magnet = vstd::utf8::encode_utf8("magnet:"@);
    assert(matrix[0] == 0x6d && matrix[2] == 0x74);
    assert(spec_fold(bytes[0]) == spec_fold(matrix[0]));
    assert(spec_fold(bytes[2]) == spec_fold(matrix[2]));
    if spec_starts_with(bytes, https) {
        assert(spec_fold(bytes[0]) == spec_fold(https[0]));
    }
    if spec_starts_with(bytes, http) {
        assert(spec_fold(bytes[0]) == spec_fold(http[0]));
    }
    if spec_starts_with(bytes, ftp) {
        assert(spec_fold(bytes[0]) == spec_fold(ftp[0]));
    }
    if spec_starts_with(bytes, mailto) {
        assert(spec_fold(bytes[2]) == spec_fold(mailto[2]));
    }
    if spec_starts_with(bytes, magnet) {
        assert(spec_fold(bytes[2]) == spec_fold(magnet[2]));
    }
}

/// The first byte of a text is its first character, where either is ASCII.
proof fn lemma_first_byte(text: Seq<char>)
    requires
        text.len() > 0,
    ensures
        vstd::utf8::encode_utf8(text).len() > 0,
        text[0] as u32 <= 0x7f || vstd::utf8::encode_utf8(text)[0] <= 0x7f ==> text[0] as u32
            == vstd::utf8::encode_utf8(text)[0],
{
    let first = text[0] as u32;
    vstd::utf8::encode_utf8_first_scalar(text);
    vstd::utf8::encode_utf8_valid_utf8(text);
    vstd::utf8::encode_utf8_decode_utf8(text);
    vstd::utf8::char_is_scalar(text[0]);
    assert(first <= 0x7f ==> (first & 0x7f) as u8 == first as u8 && first as u8 == first)
        by (bit_vector);
}

/// HS-2. A text does not start with a word whose first letter is another one.
proof fn lemma_starts_otherwise(text: Seq<char>, word: Seq<char>)
    requires
        text.len() > 0,
        word.len() > 0,
        text[0] as u32 <= 0x7f,
        word[0] as u32 <= 0x7f,
        spec_fold(text[0] as u8) != spec_fold(word[0] as u8),
    ensures
        !spec_starts_with(vstd::utf8::encode_utf8(text), vstd::utf8::encode_utf8(word)),
{
    let bytes = vstd::utf8::encode_utf8(text);
    let prefix = vstd::utf8::encode_utf8(word);
    lemma_first_byte(text);
    lemma_first_byte(word);
    if spec_starts_with(bytes, prefix) {
        assert(spec_fold(bytes[0]) == spec_fold(prefix[0]));
    }
}

/// HS-2, HS-3. The target of a link that is no app link starts with `h`, `f` or
/// `m`.
proof fn lemma_how_other_targets_start(href: Seq<char>)
    requires
        spec_link_ok(href) || spec_matrix_link(href),
    ensures
        href.len() > 0,
        href[0] == 'h' || href[0] == 'H' || href[0] == 'f' || href[0] == 'F' || href[0] == 'm'
            || href[0] == 'M',
{
    let bytes = vstd::utf8::encode_utf8(href);
    reveal_strlit("https:");
    reveal_strlit("http:");
    reveal_strlit("ftp:");
    reveal_strlit("mailto:");
    reveal_strlit("magnet:");
    lemma_first_byte("https:"@);
    lemma_first_byte("http:"@);
    lemma_first_byte("ftp:"@);
    lemma_first_byte("mailto:"@);
    lemma_first_byte("magnet:"@);
    if spec_matrix_link(href) {
        crate::ids::lemma_id12_how_a_link_starts(bytes);
    } else {
        let https = vstd::utf8::encode_utf8("https:"@);
        let http = vstd::utf8::encode_utf8("http:"@);
        let ftp = vstd::utf8::encode_utf8("ftp:"@);
        let mailto = vstd::utf8::encode_utf8("mailto:"@);
        let magnet = vstd::utf8::encode_utf8("magnet:"@);
        assert(spec_fold(bytes[0]) == spec_fold(https[0]) || spec_fold(bytes[0]) == spec_fold(
            http[0],
        ) || spec_fold(bytes[0]) == spec_fold(ftp[0]) || spec_fold(bytes[0]) == spec_fold(mailto[0])
            || spec_fold(bytes[0]) == spec_fold(magnet[0]));
    }
    if href.len() == 0 {
        assert(href =~= Seq::<char>::empty());
    } else {
        lemma_first_byte(href);
    }
}

/// HS-3. `spec_app_links_apart` holds of whatever tokens come from the input by the
/// rules.
proof fn lemma_app_links_apart(input: Seq<HtmlToken>, theme: Theme, tokens: Seq<RichTokenModel>)
    requires
        forall|k: int|
            0 <= k < tokens.len() ==> spec_token_from(input, theme, #[trigger] tokens[k]),
    ensures
        spec_app_links_apart(tokens),
{
    assert forall|k: int| 0 <= k < tokens.len() implies match #[trigger] tokens[k] {
        RichTokenModel::Open { kind: KindModel::AppLink { href }, .. } => spec_opens_kyubi(href),
        RichTokenModel::Open { kind: KindModel::Link { href }, .. } => href.len() > 0 && href[0]
            != 'k' && href[0] != 'K',
        RichTokenModel::Open { kind: KindModel::MatrixLink { href }, .. } => href.len() > 0
            && href[0] != 'k' && href[0] != 'K',
        _ => true,
    } by {
        reveal(spec_classify);
        match tokens[k] {
            RichTokenModel::Open { kind: KindModel::AppLink { href }, .. } => {
                crate::app_link::lemma_kl1_what_every_link_is(href);
            },
            RichTokenModel::Open { kind: KindModel::Link { href }, .. } => {
                lemma_how_other_targets_start(href);
            },
            RichTokenModel::Open { kind: KindModel::MatrixLink { href }, .. } => {
                lemma_how_other_targets_start(href);
            },
            _ => {},
        }
    }
}

/// HS-3. App links: an element becomes an app link exactly when it is an `a`
/// whose `href` component 141's parser accepts, and its target is then that
/// `href`, unchanged. The order in which the three kinds of links are asked for
/// does not matter: no target is of two kinds.
pub proof fn lemma_hs3_app_links_come_from_the_parser(
    tag: Seq<char>,
    attrs: Seq<HtmlAttr>,
    theme: Theme,
)
    ensures
        spec_classify(tag, attrs, theme) matches ClassModel::Element(KindModel::AppLink { href })
            ==> tag == "a"@ && spec_attr(attrs, "href"@) == Some(href) && spec_app_target(href)
            && !spec_link_ok(href) && !spec_matrix_link(href),
        tag == "a"@ ==> (spec_attr(attrs, "href"@) matches Some(href) ==> (spec_app_target(href)
            ==> spec_classify(tag, attrs, theme) == ClassModel::Element(
            KindModel::AppLink { href },
        ))),
        spec_classify(tag, attrs, theme) matches ClassModel::Element(KindModel::Link { href })
            ==> !spec_app_target(href),
        spec_classify(tag, attrs, theme) matches ClassModel::Element(KindModel::MatrixLink { href })
            ==> !spec_app_target(href),
{
    reveal(spec_classify);
    if let Some(href) = spec_attr(attrs, "href"@) {
        if spec_app_target(href) {
            lemma_hs3_an_app_link_is_no_other_address(href);
        }
    }
}

/// HS-3. App links: the target of one opens with `kyubi://` in literal terms, has
/// none of the schemes that a link to the outside may keep (HS-2), and is no
/// Matrix link. So nothing that reads an app link can hand it to a browser as an
/// address of the web, of mail, of a file or of a torrent, and nothing that reads
/// it can take it for the name of a user or a room.
pub proof fn lemma_hs3_an_app_link_is_no_other_address(href: Seq<char>)
    requires
        spec_app_target(href),
    ensures
        spec_opens_kyubi(href),
        !spec_link_ok(href),
        !spec_matrix_link(href),
        !spec_starts_with(vstd::utf8::encode_utf8(href), vstd::utf8::encode_utf8("http"@)),
        !spec_starts_with(vstd::utf8::encode_utf8(href), vstd::utf8::encode_utf8("mailto:"@)),
        !spec_starts_with(vstd::utf8::encode_utf8(href), vstd::utf8::encode_utf8("magnet:"@)),
        !spec_starts_with(vstd::utf8::encode_utf8(href), vstd::utf8::encode_utf8("matrix:"@)),
        !spec_starts_with(vstd::utf8::encode_utf8(href), vstd::utf8::encode_utf8("file:"@)),
        !spec_starts_with(vstd::utf8::encode_utf8(href), vstd::utf8::encode_utf8("ftp:"@)),
        !spec_starts_with(vstd::utf8::encode_utf8(href), vstd::utf8::encode_utf8("data:"@)),
        !spec_starts_with(vstd::utf8::encode_utf8(href), vstd::utf8::encode_utf8("javascript:"@)),
{
    crate::app_link::lemma_kl1_what_every_link_is(href);
    if spec_link_ok(href) || spec_matrix_link(href) {
        lemma_how_other_targets_start(href);
    }
    reveal_strlit("http");
    reveal_strlit("mailto:");
    reveal_strlit("magnet:");
    reveal_strlit("matrix:");
    reveal_strlit("file:");
    reveal_strlit("ftp:");
    reveal_strlit("data:");
    reveal_strlit("javascript:");
    lemma_starts_otherwise(href, "http"@);
    lemma_starts_otherwise(href, "mailto:"@);
    lemma_starts_otherwise(href, "magnet:"@);
    lemma_starts_otherwise(href, "matrix:"@);
    lemma_starts_otherwise(href, "file:"@);
    lemma_starts_otherwise(href, "ftp:"@);
    lemma_starts_otherwise(href, "data:"@);
    lemma_starts_otherwise(href, "javascript:"@);
}

/// HS-2, HS-3, in values: what an `a` becomes whose one attribute is an `href`.
/// D710's example is an app link, in capital letters too, and so is one that this
/// version does not know. One with a space before or a line break behind it, one
/// without the two slashes and a scheme that is not listed leave the content
/// alone, and a web address that holds an app link is a web address.
pub proof fn lemma_hs3_app_links_in_values(attrs: Seq<HtmlAttr>, theme: Theme)
    requires
        attrs.len() == 1,
        attrs[0].name@ == "href"@,
    ensures
        attrs[0].value@ == "kyubi://settings/appearance.colours.theme"@ ==> spec_classify(
            "a"@,
            attrs,
            theme,
        ) == ClassModel::Element(KindModel::AppLink { href: attrs[0].value@ }),
        attrs[0].value@ == "KYUBI://settings/appearance.colours.theme"@ ==> spec_classify(
            "a"@,
            attrs,
            theme,
        ) == ClassModel::Element(KindModel::AppLink { href: attrs[0].value@ }),
        attrs[0].value@ == "kyubi://panel/x"@ ==> spec_classify("a"@, attrs, theme)
            == ClassModel::Element(KindModel::AppLink { href: attrs[0].value@ }),
        attrs[0].value@ == "https://example.org/kyubi://settings/a"@ ==> spec_classify(
            "a"@,
            attrs,
            theme,
        ) == ClassModel::Element(KindModel::Link { href: attrs[0].value@ }),
        attrs[0].value@ == " kyubi://settings/a"@ ==> spec_classify(
            "a"@,
            attrs,
            theme,
        ) is Transparent,
        attrs[0].value@ == "kyubi://settings/a\n"@ ==> spec_classify(
            "a"@,
            attrs,
            theme,
        ) is Transparent,
        attrs[0].value@ == "kyubi:settings/a"@ ==> spec_classify("a"@, attrs, theme) is Transparent,
        attrs[0].value@ == "vscode://settings/a"@ ==> spec_classify(
            "a"@,
            attrs,
            theme,
        ) is Transparent,
{
    let href = attrs[0].value@;
    assert(spec_attr(attrs, "href"@) == Some(href)) by {
        assert(spec_attr(attrs, "href"@) == spec_attr_from(attrs, "href"@, 0));
    }
    lemma_hs3_matrix_links_come_from_the_parser("a"@, attrs, theme);
    crate::app_link::lemma_kl2_settings_in_values();
    crate::app_link::lemma_kl2_other_kinds_in_values();
    crate::app_link::lemma_kl1_no_links_in_values();
    reveal_strlit(" kyubi://settings/a");
    reveal_strlit("kyubi:settings/a");
    reveal_strlit("kyubi://settings/a\n");
    reveal_strlit("vscode://settings/a");
    reveal_strlit("https://example.org/kyubi://settings/a");
    if spec_app_target(href) {
        lemma_hs3_an_app_link_is_no_other_address(href);
    }
    if href == "https://example.org/kyubi://settings/a"@ {
        // Its ninth character is no `m`, so it is no `https://matrix.to/#/` link.
        let bytes = vstd::utf8::encode_utf8(href);
        lemma_ascii_bytes(href);
        reveal_strlit("https:");
        lemma_ascii_bytes("https:"@);
        assert(spec_starts_with(bytes, vstd::utf8::encode_utf8("https:"@)));
        if spec_matrix_link(href) {
            let prefix = crate::ids::matrix_to_prefix();
            crate::ids::lemma_id12_how_a_link_starts(bytes);
            assert(bytes[0] == b'h' && bytes[8] == b'e');
            assert(crate::ids::lower(bytes[0]) != crate::ids::lower(
                crate::ids::matrix_scheme()[0],
            ));
            assert(crate::ids::lower(bytes[8]) == crate::ids::lower(prefix[8]));
        }
    } else if spec_link_ok(href) || spec_matrix_link(href) {
        lemma_how_other_targets_start(href);
    }
}

/// HS-7. Colour contrast: a colour is kept only under a theme that is not
/// high-contrast, only as a text colour, and always with a contrast of at
/// least 4.5:1 against the theme's background. It is the element's
/// `data-mx-color` adjusted, and unchanged when that already has the
/// contrast.
pub proof fn lemma_hs7_kept_colours_are_readable(tag: Seq<char>, attrs: Seq<HtmlAttr>, theme: Theme)
    ensures
        spec_classify(tag, attrs, theme) matches ClassModel::Element(KindModel::Colour { colour })
            ==> !theme.high_contrast && spec_contrast_ok(colour, theme.background) && (
        spec_attr_colour(attrs, "data-mx-color"@) matches Some(named) && colour == spec_adjust(
            named,
            theme.background,
        ) && (spec_contrast_ok(named, theme.background) ==> colour == named)),
{
    reveal(spec_classify);
    match spec_attr_colour(attrs, "data-mx-color"@) {
        Some(named) => {
            lemma_hs7_adjusted_colours_contrast(named, theme.background);
        },
        None => {},
    }
}

/// HS-4. Nesting, spelled out: when the depths of a run of tokens are
/// within `max`, then after each of its tokens between 0 and `max` nodes
/// are open.
pub proof fn lemma_hs4_every_start_is_within_depth(out: Seq<RichTokenModel>, max: int, upto: int)
    requires
        spec_depths_ok(out, max),
        0 <= max,
        0 <= upto <= out.len(),
    ensures
        0 <= spec_depth(out.take(upto)) <= max,
    decreases out.len(),
{
    if upto == out.len() {
        assert(out.take(upto) =~= out);
    } else {
        assert(out.drop_last().take(upto) =~= out.take(upto));
        lemma_hs4_every_start_is_within_depth(out.drop_last(), max, upto);
    }
}

/// HS-5. A run stops only at a limit: at a span when the output already
/// holds `max_spans`, at a text that does not fit in what is left of
/// `max_text`, or, under limits that allow no level at all, at a spoiler,
/// which cannot be kept there (HS-9). So the content before the first such
/// place is all kept.
pub proof fn lemma_hs5_a_run_stops_only_at_a_limit(
    run: Run,
    token: HtmlToken,
    at: int,
    limits: Limits,
    theme: Theme,
)
    requires
        !run.stopped,
        spec_step(run, token, at, limits, theme).stopped,
    ensures
        run.spans >= limits.max_spans || (token matches HtmlToken::Text(text) && run.text
            + vstd::utf8::encode_utf8(text@).len() > limits.max_text) || (limits.max_depth == 0
            && spec_spoiler_element(token)),
{
    reveal(spec_classify);
}

/// HS-9. The input of the audit's example: 32 `div`s, a spoiler, its text
/// and 33 closes.
spec fn spec_example_input(input: Seq<HtmlToken>) -> bool {
    &&& input.len() == 67
    &&& forall|i: int|
        #![trigger input[i]]
        0 <= i < 32 ==> (input[i] matches HtmlToken::Open { tag, .. } && tag@ == "div"@)
    &&& input[32] matches HtmlToken::Open { tag, attrs } && tag@ == "span"@ && attrs@.len() == 1
        && attrs@[0].name@ == "data-mx-spoiler"@ && attrs@[0].value@.len() == 0
    &&& input[33] matches HtmlToken::Text(text) && text@ == "secret"@
    &&& forall|i: int| #![trigger input[i]] 34 <= i < 67 ==> input[i] is Close
}

/// HS-9. The token at place `i` of the example's answer.
spec fn spec_example_token(i: int) -> RichTokenModel {
    if i < 31 {
        RichTokenModel::Open { kind: KindModel::Paragraph, source: i }
    } else if i == 31 {
        RichTokenModel::Open { kind: KindModel::Spoiler { reason: None }, source: 32 }
    } else if i == 32 {
        RichTokenModel::Text { source: 33, len: 6 }
    } else {
        RichTokenModel::Close
    }
}

/// HS-9. The first `n` tokens of the example's answer.
spec fn spec_example_out(n: int) -> Seq<RichTokenModel> {
    Seq::new(n as nat, |i: int| spec_example_token(i))
}

/// HS-9. The example's run over its first `n <= 31` tokens: a paragraph
/// opened for each `div`.
proof fn lemma_example_divs(input: Seq<HtmlToken>, theme: Theme, n: int)
    requires
        spec_example_input(input),
        0 <= n <= 31,
    ensures
        spec_run(input, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme, n).out
            =~= spec_example_out(n),
        spec_run(input, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme, n).frames
            =~= Seq::new(n as nat, |j: int| true),
        spec_run(input, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme, n).skip
            == 0,
        spec_run(input, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme, n).depth
            == n,
        spec_run(input, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme, n).spans
            == 0,
        spec_run(input, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme, n).text
            == 0,
        !spec_run(
            input,
            Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
            theme,
            n,
        ).stopped,
    decreases n,
{
    if n > 0 {
        lemma_example_divs(input, theme, n - 1);
        reveal(spec_classify);
        if let HtmlToken::Open { tag, attrs } = input[n - 1] {
            assert(tag@ == "div"@);
            assert(spec_classify(tag@, attrs@, theme) == ClassModel::Element(KindModel::Paragraph));
        }
        assert(spec_example_out(n) =~= spec_example_out(n - 1).push(
            RichTokenModel::Open { kind: KindModel::Paragraph, source: n - 1 },
        ));
        assert(Seq::new(n as nat, |j: int| true) =~= Seq::new((n - 1) as nat, |j: int| true).push(
            true,
        ));
    }
}

/// HS-9. The example's run after its 36th token: the 32nd `div` kept only
/// its content, the spoiler took the last level, its text is inside it,
/// and the spoiler and the flattened `div` are closed.
proof fn lemma_example_middle(input: Seq<HtmlToken>, theme: Theme)
    requires
        spec_example_input(input),
    ensures
        spec_run(input, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme, 36).out
            =~= spec_example_out(34),
        spec_run(
            input,
            Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
            theme,
            36,
        ).frames =~= Seq::new(31, |j: int| true),
        spec_run(input, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme, 36).skip
            == 0,
        spec_run(input, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme, 36).depth
            == 31,
        !spec_run(
            input,
            Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
            theme,
            36,
        ).stopped,
{
    let limits = Limits { max_depth: 32, max_spans: 4096, max_text: 65536 };
    lemma_example_divs(input, theme, 31);
    reveal(spec_classify);
    reveal_strlit("secret");
    lemma_ascii_bytes("secret"@);
    let all = Seq::new(31, |j: int| true);
    let r31 = spec_run(input, limits, theme, 31);
    let r32 = spec_run(input, limits, theme, 32);
    let r33 = spec_run(input, limits, theme, 33);
    let r34 = spec_run(input, limits, theme, 34);
    let r35 = spec_run(input, limits, theme, 35);
    let r36 = spec_run(input, limits, theme, 36);
    if let HtmlToken::Open { tag, attrs } = input[31] {
        assert(tag@ == "div"@);
        assert(spec_classify(tag@, attrs@, theme) == ClassModel::Element(KindModel::Paragraph));
    }
    assert(r32.out == r31.out);
    assert(r32.frames == all.push(false));
    assert(r32.depth == 31);
    if let HtmlToken::Open { tag, attrs } = input[32] {
        assert(spec_attr(attrs@, "data-mx-spoiler"@) == Some(attrs@[0].value@));
        assert(spec_classify(tag@, attrs@, theme) == ClassModel::Element(
            KindModel::Spoiler { reason: None },
        ));
    }
    assert(spec_example_out(32) =~= spec_example_out(31).push(
        RichTokenModel::Open { kind: KindModel::Spoiler { reason: None }, source: 32 },
    ));
    assert(r33.out == spec_example_out(32));
    assert(r33.frames == all.push(false).push(true));
    assert(r33.depth == 32);
    assert(r33.spans == 1);
    if let HtmlToken::Text(text) = input[33] {
        assert(vstd::utf8::encode_utf8(text@).len() == 6);
    }
    assert(spec_example_out(33) =~= spec_example_out(32).push(
        RichTokenModel::Text { source: 33, len: 6 },
    ));
    assert(r34.out == spec_example_out(33));
    assert(r34.frames == all.push(false).push(true));
    assert(input[34] is Close);
    assert(all.push(false).push(true).drop_last() =~= all.push(false));
    assert(spec_example_out(34) =~= spec_example_out(33).push(RichTokenModel::Close));
    assert(r35.out == spec_example_out(34));
    assert(r35.frames == all.push(false));
    assert(r35.depth == 31);
    assert(input[35] is Close);
    assert(all.push(false).drop_last() =~= all);
    assert(r36.out == spec_example_out(34));
}

/// HS-9. The example's run after `36 + j` tokens: `j` more of the
/// paragraphs closed.
proof fn lemma_example_closes(input: Seq<HtmlToken>, theme: Theme, j: int)
    requires
        spec_example_input(input),
        0 <= j <= 31,
    ensures
        spec_run(
            input,
            Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
            theme,
            36 + j,
        ).out =~= spec_example_out(34 + j),
        spec_run(
            input,
            Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
            theme,
            36 + j,
        ).frames =~= Seq::new((31 - j) as nat, |k: int| true),
        spec_run(
            input,
            Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
            theme,
            36 + j,
        ).skip == 0,
        spec_run(
            input,
            Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
            theme,
            36 + j,
        ).depth == 31 - j,
        !spec_run(
            input,
            Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
            theme,
            36 + j,
        ).stopped,
    decreases j,
{
    if j == 0 {
        lemma_example_middle(input, theme);
    } else {
        lemma_example_closes(input, theme, j - 1);
        assert(input[35 + j] is Close);
        let open = Seq::new((32 - j) as nat, |k: int| true);
        assert(open.last());
        assert(open.drop_last() =~= Seq::new((31 - j) as nat, |k: int| true));
        assert(spec_example_out(34 + j) =~= spec_example_out(33 + j).push(RichTokenModel::Close));
    }
}

/// HS-9, second statement: the audit's example (RT-1 of
/// `docs/audits/2026-12-16-core-specs/RT.md`), in values. Under the
/// standard limits, a spoiler inside 32 nested `div`s stays a spoiler: 31
/// paragraphs open, the 32nd `div` keeps only its content, and the spoiler
/// takes the last level, with its text inside it.
pub proof fn lemma_hs9_a_spoiler_32_levels_deep_stays_one(input: Seq<HtmlToken>, theme: Theme)
    requires
        input.len() == 67,
        forall|i: int|
            #![trigger input[i]]
            0 <= i < 32 ==> (input[i] matches HtmlToken::Open { tag, .. } && tag@ == "div"@),
        input[32] matches HtmlToken::Open { tag, attrs } && tag@ == "span"@ && attrs@.len() == 1
            && attrs@[0].name@ == "data-mx-spoiler"@ && attrs@[0].value@.len() == 0,
        input[33] matches HtmlToken::Text(text) && text@ == "secret"@,
        forall|i: int| #![trigger input[i]] 34 <= i < 67 ==> input[i] is Close,
    ensures
        spec_sanitize(
            input,
            Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
            theme,
        ).0.len() == 65,
        forall|i: int|
            #![trigger spec_sanitize(
                input,
                Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
                theme,
            ).0[i]]
            0 <= i < 31 ==> spec_sanitize(
                input,
                Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
                theme,
            ).0[i] == (RichTokenModel::Open { kind: KindModel::Paragraph, source: i }),
        spec_sanitize(
            input,
            Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
            theme,
        ).0[31] == (RichTokenModel::Open { kind: KindModel::Spoiler { reason: None }, source: 32 }),
        spec_sanitize(
            input,
            Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
            theme,
        ).0[32] == (RichTokenModel::Text { source: 33, len: 6 }),
        forall|i: int|
            #![trigger spec_sanitize(
                input,
                Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
                theme,
            ).0[i]]
            33 <= i < 65 ==> spec_sanitize(
                input,
                Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
                theme,
            ).0[i] is Close,
        !spec_sanitize(input, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme).1,
{
    assert(spec_example_input(input));
    lemma_example_closes(input, theme, 31);
    let run = spec_run(
        input,
        Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
        theme,
        67,
    );
    assert(run.out + spec_closes(0) =~= run.out);
}

/// HS-9 for one token, for the modules that read the output: when it comes
/// from inside a spoiler element of the input, a spoiler node of the output
/// holds it.
pub proof fn lemma_hs9_a_token_from_inside_a_spoiler(
    input: Seq<HtmlToken>,
    limits: Limits,
    theme: Theme,
    tokens: Seq<RichTokenModel>,
    shortened: bool,
    k: int,
)
    requires
        spec_sanitized_ok(input, limits, theme, tokens, shortened),
        0 <= k < tokens.len(),
        spec_source(tokens[k]) matches Some(source) && spec_input_open(input, source).contains(
            true,
        ),
    ensures
        spec_output_open(tokens.take(k)).contains(true),
{
    assert(spec_inside_a_spoiler(input, tokens, k));
}

/// HS-9, second statement: under limits that allow no level at all, a
/// spoiler cannot be kept, and nothing from it or after it is kept: the run
/// stops at it, adding nothing.
pub proof fn lemma_hs9_no_level_keeps_no_spoiler(
    run: Run,
    token: HtmlToken,
    at: int,
    limits: Limits,
    theme: Theme,
)
    requires
        !run.stopped,
        run.skip == 0,
        limits.max_depth == 0,
        spec_spoiler_element(token),
    ensures
        spec_step(run, token, at, limits, theme).stopped,
        spec_step(run, token, at, limits, theme).out == run.out,
{
    lemma_spoiler_class(token, theme);
}

/// HS-8, second statement: "nothing to draw" stated over the output's text
/// joined into one, as HS-6 reads it, and not token by token: the text the
/// output shows is ASCII white space alone, and the output holds no image
/// and no rule. A line break and a node draw nothing. The bytes that count
/// as white space are HTML's five, and no others.
pub proof fn lemma_hs8_nothing_to_draw_is_blank_text(
    input: Seq<HtmlToken>,
    tokens: Seq<RichTokenModel>,
)
    ensures
        spec_nothing_to_draw(input, tokens) <==> ((forall|i: int|
            0 <= i < spec_out_text(input, tokens).len() ==> spec_ascii_space(
                #[trigger] spec_out_text(input, tokens)[i],
            )) && (forall|k: int|
            #![trigger tokens[k]]
            0 <= k < tokens.len() ==> !(tokens[k] is Image) && !(tokens[k] is Rule))),
        spec_ascii_space(0x09) && spec_ascii_space(0x0a) && spec_ascii_space(0x0c)
            && spec_ascii_space(0x0d) && spec_ascii_space(0x20),
        !spec_ascii_space(0x0b) && !spec_ascii_space(0x00) && !spec_ascii_space(0x41)
            && !spec_ascii_space(0xa0) && !spec_ascii_space(0xc2),
{
    lemma_blank_text(input, tokens);
}

/// HS-8. Every byte of a text is ASCII white space.
spec fn spec_all_space(text: Seq<u8>) -> bool {
    forall|i: int| 0 <= i < text.len() ==> spec_ascii_space(#[trigger] text[i])
}

/// HS-8. No token is an image or a rule.
spec fn spec_no_image_or_rule(tokens: Seq<RichTokenModel>) -> bool {
    forall|k: int|
        #![trigger tokens[k]]
        0 <= k < tokens.len() ==> !(tokens[k] is Image) && !(tokens[k] is Rule)
}

/// Two texts joined are white space alone exactly when each is.
proof fn lemma_all_space_join(a: Seq<u8>, b: Seq<u8>)
    ensures
        spec_all_space(a + b) == (spec_all_space(a) && spec_all_space(b)),
{
    if spec_all_space(a + b) {
        assert forall|i: int| 0 <= i < a.len() implies spec_ascii_space(#[trigger] a[i]) by {
            assert((a + b)[i] == a[i]);
        }
        assert forall|i: int| 0 <= i < b.len() implies spec_ascii_space(#[trigger] b[i]) by {
            assert((a + b)[a.len() + i] == b[i]);
        }
    }
    if spec_all_space(a) && spec_all_space(b) {
        assert forall|i: int| 0 <= i < (a + b).len() implies spec_ascii_space(
            #[trigger] (a + b)[i],
        ) by {
            if i < a.len() {
                assert((a + b)[i] == a[i]);
            } else {
                assert((a + b)[i] == b[i - a.len()]);
            }
        }
    }
}

/// HS-8. An output has nothing to draw exactly when its joined text is
/// white space alone and it holds no image and no rule.
proof fn lemma_blank_text(input: Seq<HtmlToken>, tokens: Seq<RichTokenModel>)
    ensures
        spec_nothing_to_draw(input, tokens) == (spec_all_space(spec_out_text(input, tokens))
            && spec_no_image_or_rule(tokens)),
    decreases tokens.len(),
{
    if tokens.len() > 0 {
        let before = tokens.drop_last();
        let t = tokens.last();
        let shown = spec_token_text(input, t);
        lemma_blank_text(input, before);
        assert(before.push(t) =~= tokens);
        lemma_nothing_after_a_push(input, before, t);
        lemma_all_space_join(spec_out_text(input, before), shown);
        if spec_no_image_or_rule(tokens) {
            assert forall|k: int| 0 <= k < before.len() implies !(before[k] is Image) && !(
            before[k] is Rule) by {
                assert(tokens[k] == before[k]);
            }
            assert(tokens[tokens.len() - 1] == t);
        }
        if spec_no_image_or_rule(before) && !(t is Image) && !(t is Rule) {
            assert forall|k: int| 0 <= k < tokens.len() implies !(tokens[k] is Image) && !(
            tokens[k] is Rule) by {
                if k < before.len() {
                    assert(tokens[k] == before[k]);
                }
            }
        }
        if t is Text {
            if !spec_all_space(shown) {
                let i = choose|i: int|
                    0 <= i < shown.len() && !spec_ascii_space(#[trigger] shown[i]);
                assert(spec_draws(input, t));
            }
        } else {
            assert(shown =~= Seq::<u8>::empty());
        }
    }
}

/// HS-8, second statement: the audit's example (RT-2 of
/// `docs/audits/2026-12-16-core-specs/RT.md`), in values.
/// `<p><img src="https://example.org/cat.png" alt="cat"> </p>` keeps a
/// paragraph and a space, since a remote image is no image: it has nothing
/// to draw, so the shell shows `body`. `<p>cat</p>` has.
pub proof fn lemma_hs8_an_empty_paragraph_has_nothing_to_draw(
    blank: Seq<HtmlToken>,
    read: Seq<HtmlToken>,
    theme: Theme,
)
    requires
        blank.len() == 5,
        blank[0] matches HtmlToken::Open { tag, .. } && tag@ == "p"@,
        blank[1] matches HtmlToken::Open { tag, attrs } && tag@ == "img"@ && attrs@.len() == 2
            && attrs@[0].name@ == "src"@ && attrs@[0].value@ == "https://example.org/cat.png"@
            && attrs@[1].name@ == "alt"@ && attrs@[1].value@ == "cat"@,
        blank[2] is Close,
        blank[3] matches HtmlToken::Text(text) && text@ == " "@,
        blank[4] is Close,
        read.len() == 3,
        read[0] matches HtmlToken::Open { tag, .. } && tag@ == "p"@,
        read[1] matches HtmlToken::Text(text) && text@ == "cat"@,
        read[2] is Close,
    ensures
        spec_sanitize(blank, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme).0
            == seq![
            RichTokenModel::Open { kind: KindModel::Paragraph, source: 0 },
            RichTokenModel::Text { source: 3, len: 1 },
            RichTokenModel::Close,
        ],
        spec_nothing_to_draw(
            blank,
            spec_sanitize(
                blank,
                Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
                theme,
            ).0,
        ),
        !spec_nothing_to_draw(
            read,
            spec_sanitize(
                read,
                Limits { max_depth: 32, max_spans: 4096, max_text: 65536 },
                theme,
            ).0,
        ),
{
    let limits = Limits { max_depth: 32, max_spans: 4096, max_text: 65536 };
    let paragraph = RichTokenModel::Open { kind: KindModel::Paragraph, source: 0 };
    let space = RichTokenModel::Text { source: 3, len: 1 };
    let word = RichTokenModel::Text { source: 1, len: 3 };
    let kept = seq![paragraph, space, RichTokenModel::Close];
    lemma_example_blank_run(blank, theme);
    lemma_example_read_run(read, theme);
    reveal_strlit(" ");
    lemma_ascii_bytes(" "@);
    reveal_strlit("cat");
    lemma_ascii_bytes("cat"@);
    assert(spec_token_text(blank, space) =~= seq![0x20u8]);
    assert forall|k: int| 0 <= k < kept.len() implies !spec_draws(blank, #[trigger] kept[k]) by {
        if k == 1 {
            assert(spec_token_text(blank, kept[k]) =~= seq![0x20u8]);
        }
    }
    assert(spec_token_text(read, word)[0] == 0x63u8);
    assert(spec_draws(read, word));
    assert(spec_sanitize(read, limits, theme).0[1] == word);
}

/// HS-8's example: `p` is a paragraph.
proof fn lemma_example_paragraph(tag: Seq<char>, attrs: Seq<HtmlAttr>, theme: Theme)
    requires
        tag == "p"@,
    ensures
        spec_classify(tag, attrs, theme) == ClassModel::Element(KindModel::Paragraph),
{
    reveal(spec_classify);
}

/// HS-8's example: an `img` whose `src` is a remote URL keeps nothing.
proof fn lemma_example_remote_image(tag: Seq<char>, attrs: Seq<HtmlAttr>, theme: Theme)
    requires
        tag == "img"@,
        attrs.len() == 2,
        attrs[0].name@ == "src"@,
        attrs[0].value@ == "https://example.org/cat.png"@,
    ensures
        spec_classify(tag, attrs, theme) == ClassModel::Transparent,
{
    reveal(spec_classify);
    reveal_strlit("https://example.org/cat.png");
    lemma_ascii_bytes("https://example.org/cat.png"@);
    let remote = vstd::utf8::encode_utf8("https://example.org/cat.png"@);
    assert(remote[0] == 0x68u8);
    assert(!mxc_uri_ok(remote));
    assert(spec_attr(attrs, "src"@) == Some(attrs[0].value@));
}

/// HS-8's example: what the sanitizer keeps of
/// `<p><img src="https://example.org/cat.png" alt="cat"> </p>`.
proof fn lemma_example_blank_run(blank: Seq<HtmlToken>, theme: Theme)
    requires
        blank.len() == 5,
        blank[0] matches HtmlToken::Open { tag, .. } && tag@ == "p"@,
        blank[1] matches HtmlToken::Open { tag, attrs } && tag@ == "img"@ && attrs@.len() == 2
            && attrs@[0].name@ == "src"@ && attrs@[0].value@ == "https://example.org/cat.png"@
            && attrs@[1].name@ == "alt"@ && attrs@[1].value@ == "cat"@,
        blank[2] is Close,
        blank[3] matches HtmlToken::Text(text) && text@ == " "@,
        blank[4] is Close,
    ensures
        spec_sanitize(blank, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme).0
            == seq![
            RichTokenModel::Open { kind: KindModel::Paragraph, source: 0 },
            RichTokenModel::Text { source: 3, len: 1 },
            RichTokenModel::Close,
        ],
{
    let limits = Limits { max_depth: 32, max_spans: 4096, max_text: 65536 };
    let paragraph = RichTokenModel::Open { kind: KindModel::Paragraph, source: 0 };
    if let HtmlToken::Open { tag, attrs } = blank[0] {
        lemma_example_paragraph(tag@, attrs@, theme);
    }
    if let HtmlToken::Open { tag, attrs } = blank[1] {
        lemma_example_remote_image(tag@, attrs@, theme);
    }
    if let HtmlToken::Text(text) = blank[3] {
        reveal_strlit(" ");
        lemma_ascii_bytes(" "@);
        assert(vstd::utf8::encode_utf8(text@).len() == 1);
    }
    let b0 = spec_run(blank, limits, theme, 0);
    assert(b0.out.len() == 0 && b0.frames.len() == 0 && b0.depth == 0 && !b0.stopped);
    let b1 = spec_run(blank, limits, theme, 1);
    let b2 = spec_run(blank, limits, theme, 2);
    let b3 = spec_run(blank, limits, theme, 3);
    let b4 = spec_run(blank, limits, theme, 4);
    let b5 = spec_run(blank, limits, theme, 5);
    assert(b1.out =~= seq![paragraph]);
    assert(b1.frames =~= seq![true]);
    assert(b2.out == b1.out);
    assert(b2.frames =~= seq![true, false]);
    assert(seq![true, false].drop_last() =~= seq![true]);
    assert(b3.frames =~= seq![true]);
    assert(b3.out == b1.out);
    let space = RichTokenModel::Text { source: 3, len: 1 };
    assert(b4.out =~= seq![paragraph, space]);
    assert(seq![true].drop_last() =~= Seq::<bool>::empty());
    let kept = seq![paragraph, space, RichTokenModel::Close];
    assert(b5.out =~= kept);
    assert(b5.depth == 0);
    assert(b5.out + spec_closes(0) =~= kept);
}

/// HS-8's example: what the sanitizer keeps of `<p>cat</p>`.
proof fn lemma_example_read_run(read: Seq<HtmlToken>, theme: Theme)
    requires
        read.len() == 3,
        read[0] matches HtmlToken::Open { tag, .. } && tag@ == "p"@,
        read[1] matches HtmlToken::Text(text) && text@ == "cat"@,
        read[2] is Close,
    ensures
        spec_sanitize(read, Limits { max_depth: 32, max_spans: 4096, max_text: 65536 }, theme).0
            == seq![
            RichTokenModel::Open { kind: KindModel::Paragraph, source: 0 },
            RichTokenModel::Text { source: 1, len: 3 },
            RichTokenModel::Close,
        ],
{
    let limits = Limits { max_depth: 32, max_spans: 4096, max_text: 65536 };
    let paragraph = RichTokenModel::Open { kind: KindModel::Paragraph, source: 0 };
    if let HtmlToken::Open { tag, attrs } = read[0] {
        lemma_example_paragraph(tag@, attrs@, theme);
    }
    if let HtmlToken::Text(text) = read[1] {
        reveal_strlit("cat");
        lemma_ascii_bytes("cat"@);
        assert(vstd::utf8::encode_utf8(text@).len() == 3);
    }
    let r0 = spec_run(read, limits, theme, 0);
    assert(r0.out.len() == 0 && r0.frames.len() == 0 && r0.depth == 0 && !r0.stopped);
    let r1 = spec_run(read, limits, theme, 1);
    let r2 = spec_run(read, limits, theme, 2);
    let r3 = spec_run(read, limits, theme, 3);
    let word = RichTokenModel::Text { source: 1, len: 3 };
    assert(r1.out =~= seq![paragraph]);
    assert(r1.frames =~= seq![true]);
    assert(r2.out =~= seq![paragraph, word]);
    assert(r3.out =~= seq![paragraph, word, RichTokenModel::Close]);
    assert(r3.out + spec_closes(r3.depth) =~= r3.out);
}

/// HS-2, second statement: a code's language in the design's and the
/// audit's examples (RT-6 of `docs/audits/2026-12-16-core-specs/RT.md`),
/// in values. A `class` is a list of classes; the first that is `language-`
/// and a name gives the language, and the others are dropped.
pub proof fn lemma_hs2_the_language_among_the_classes()
    ensures
        spec_language("language-rust"@) == Some("rust"@),
        spec_language("language-c++"@) == Some("c++"@),
        spec_language("language-rust hljs"@) == Some("rust"@),
        spec_language("hljs language-rust"@) == Some("rust"@),
        spec_language("hljs\tlanguage-c++"@) == Some("c++"@),
        spec_language("language-rust language-go"@) == Some("rust"@),
        spec_language("language-<x> language-go"@) == Some("go"@),
        spec_language("language-a b"@) == Some("a"@),
        spec_language("language-"@) is None,
        spec_language("language- hljs"@) is None,
        spec_language("hljs"@) is None,
        spec_language("rust"@) is None,
        spec_language("language-<script>"@) is None,
        spec_language(""@) is None,
{
    lemma_hs2_example_1();
    lemma_hs2_example_2();
    lemma_hs2_example_3();
    lemma_hs2_example_4();
    lemma_hs2_example_5();
    lemma_hs2_example_6();
    lemma_hs2_example_7();
    lemma_hs2_example_8();
    lemma_hs2_example_9();
    lemma_hs2_example_10();
    lemma_hs2_example_11();
    lemma_hs2_example_12();
    lemma_hs2_example_13();
    lemma_hs2_example_14();
}

/// HS-2. The bytes of `language-`, written out, for the worked examples.
spec fn spec_lp() -> Seq<u8> {
    seq![0x6cu8, 0x61u8, 0x6eu8, 0x67u8, 0x75u8, 0x61u8, 0x67u8, 0x65u8, 0x2du8]
}

/// The bytes of `language-` are the ones written out.
proof fn lemma_language_prefix()
    ensures
        vstd::utf8::encode_utf8("language-"@) == spec_lp(),
        spec_lp().len() == 9,
{
    reveal_strlit("language-");
    lemma_ascii_bytes("language-"@);
    assert(vstd::utf8::encode_utf8("language-"@) =~= spec_lp());
}

/// HS-2, for the worked examples: whether the bytes from `start` match
/// `language-` from its `k`th byte on, letters compared without their case.
spec fn spec_prefix_from(bytes: Seq<u8>, start: int, k: int) -> bool
    decreases 9 - k,
{
    if k >= 9 {
        true
    } else if spec_fold(bytes[start + k]) != spec_fold(spec_lp()[k]) {
        false
    } else {
        spec_prefix_from(bytes, start, k + 1)
    }
}

/// HS-2, for the worked examples: whether every byte from `k` to `end` is
/// one a language's name may hold.
spec fn spec_name_from(bytes: Seq<u8>, k: int, end: int) -> bool
    decreases end - k,
{
    if k >= end {
        true
    } else if !spec_language_byte(bytes[k]) {
        false
    } else {
        spec_name_from(bytes, k + 1, end)
    }
}

/// HS-2, for the worked examples: the bytes from `from` to `k`.
spec fn spec_name_bytes(bytes: Seq<u8>, from: int, k: int) -> Seq<u8>
    decreases k - from,
{
    if k <= from {
        Seq::empty()
    } else {
        spec_name_bytes(bytes, from, k - 1).push(bytes[k - 1])
    }
}

/// HS-2, for the worked examples: `spec_class_language` of the class from
/// `start` to `end`, written so that `by (compute)` evaluates it.
spec fn spec_class_at(bytes: Seq<u8>, start: int, end: int) -> Option<Seq<u8>> {
    if end - start < 10 || end - start > 41 {
        None
    } else if !spec_prefix_from(bytes, start, 0) {
        None
    } else if !spec_name_from(bytes, start + 9, end) {
        None
    } else {
        Some(spec_name_bytes(bytes, start + 9, end))
    }
}

/// HS-2, for the worked examples: `spec_language_scan`, written so that
/// `by (compute)` evaluates it.
spec fn spec_scan_at(bytes: Seq<u8>, start: int, at: int) -> Option<Seq<u8>>
    decreases bytes.len() - at,
{
    if at < 0 || at >= bytes.len() {
        spec_class_at(bytes, start, bytes.len() as int)
    } else if spec_ascii_space(bytes[at]) {
        match spec_class_at(bytes, start, at) {
            Some(name) => Some(name),
            None => spec_scan_at(bytes, at + 1, at + 1),
        }
    } else {
        spec_scan_at(bytes, start, at + 1)
    }
}

/// A language's name, as bytes, read as characters.
spec fn spec_chars(name: Option<Seq<u8>>) -> Option<Seq<char>> {
    match name {
        Some(name) => Some(Seq::new(name.len(), |i: int| name[i] as char)),
        None => None,
    }
}

proof fn lemma_prefix_from(bytes: Seq<u8>, start: int, k: int)
    requires
        0 <= start,
        start + 9 <= bytes.len(),
        0 <= k <= 9,
    ensures
        spec_prefix_from(bytes, start, k) <==> forall|j: int|
            k <= j < 9 ==> spec_fold(bytes[start + j]) == spec_fold(#[trigger] spec_lp()[j]),
    decreases 9 - k,
{
    if k < 9 {
        lemma_prefix_from(bytes, start, k + 1);
        assert(spec_lp()[k] == spec_lp()[k]);
    }
}

proof fn lemma_name_from(bytes: Seq<u8>, k: int, end: int)
    requires
        0 <= k,
        end <= bytes.len(),
    ensures
        spec_name_from(bytes, k, end) <==> forall|j: int|
            k <= j < end ==> spec_language_byte(#[trigger] bytes[j]),
    decreases end - k,
{
    if k < end {
        lemma_name_from(bytes, k + 1, end);
    }
}

proof fn lemma_name_bytes(bytes: Seq<u8>, from: int, k: int)
    requires
        0 <= from <= k <= bytes.len(),
    ensures
        spec_name_bytes(bytes, from, k) == bytes.subrange(from, k),
    decreases k - from,
{
    if k > from {
        lemma_name_bytes(bytes, from, k - 1);
        assert(bytes.subrange(from, k) =~= bytes.subrange(from, k - 1).push(bytes[k - 1]));
    } else {
        assert(bytes.subrange(from, k) =~= Seq::<u8>::empty());
    }
}

/// The written-out class language is `spec_class_language`.
proof fn lemma_class_at(bytes: Seq<u8>, start: int, end: int)
    requires
        0 <= start <= end <= bytes.len(),
    ensures
        spec_class_language(bytes.subrange(start, end)) == spec_chars(
            spec_class_at(bytes, start, end),
        ),
{
    let sub = bytes.subrange(start, end);
    let prefix = vstd::utf8::encode_utf8("language-"@);
    lemma_language_prefix();
    if 10 <= end - start <= 41 {
        lemma_prefix_from(bytes, start, 0);
        lemma_name_from(bytes, start + 9, end);
        lemma_name_bytes(bytes, start + 9, end);
        if spec_starts_with(sub, prefix) {
            assert forall|j: int| 0 <= j < 9 implies spec_fold(bytes[start + j]) == spec_fold(
                #[trigger] spec_lp()[j],
            ) by {
                assert(sub[j] == bytes[start + j]);
                assert(spec_fold(sub[j]) == spec_fold(prefix[j]));
            }
        }
        if spec_prefix_from(bytes, start, 0) {
            assert forall|k: int| 0 <= k < prefix.len() implies spec_fold(sub[k]) == spec_fold(
                #[trigger] prefix[k],
            ) by {
                assert(sub[k] == bytes[start + k]);
                assert(spec_lp()[k] == prefix[k]);
            }
        }
        if forall|k: int| prefix.len() <= k < sub.len() ==> spec_language_byte(#[trigger] sub[k]) {
            assert forall|j: int| start + 9 <= j < end implies spec_language_byte(
                #[trigger] bytes[j],
            ) by {
                assert(sub[j - start] == bytes[j]);
            }
        }
        if spec_name_from(bytes, start + 9, end) {
            assert forall|k: int| prefix.len() <= k < sub.len() implies spec_language_byte(
                #[trigger] sub[k],
            ) by {
                assert(sub[k] == bytes[start + k]);
            }
        }
        let name = bytes.subrange(start + 9, end);
        assert(Seq::new((sub.len() - prefix.len()) as nat, |i: int| sub[prefix.len() + i] as char)
            =~= Seq::new(name.len(), |i: int| name[i] as char));
    }
}

/// The written-out scan is `spec_language_scan`.
proof fn lemma_scan_at(bytes: Seq<u8>, start: int, at: int)
    requires
        0 <= start <= at <= bytes.len(),
    ensures
        spec_language_scan(bytes, start, at) == spec_chars(spec_scan_at(bytes, start, at)),
    decreases bytes.len() - at,
{
    if at >= bytes.len() {
        lemma_class_at(bytes, start, bytes.len() as int);
    } else if spec_ascii_space(bytes[at]) {
        lemma_class_at(bytes, start, at);
        lemma_scan_at(bytes, at + 1, at + 1);
    } else {
        lemma_scan_at(bytes, start, at + 1);
    }
}

/// A worked example of HS-2 that names a language.
proof fn lemma_language_found(class: Seq<char>, bytes: Seq<u8>, name: Seq<u8>, expect: Seq<char>)
    requires
        vstd::utf8::encode_utf8(class) == bytes,
        spec_scan_at(bytes, 0, 0) == Some(name),
        name.len() == expect.len(),
        forall|i: int| 0 <= i < name.len() ==> #[trigger] expect[i] == name[i] as char,
    ensures
        spec_language(class) == Some(expect),
{
    lemma_scan_at(bytes, 0, 0);
    assert(Seq::new(name.len(), |i: int| name[i] as char) =~= expect);
}

/// A worked example of HS-2 that names none.
proof fn lemma_language_none(class: Seq<char>, bytes: Seq<u8>)
    requires
        vstd::utf8::encode_utf8(class) == bytes,
        spec_scan_at(bytes, 0, 0) is None,
    ensures
        spec_language(class) is None,
{
    lemma_scan_at(bytes, 0, 0);
}

/// HS-2's worked example 1: `language-rust`.
proof fn lemma_hs2_example_1()
    ensures
        spec_language("language-rust"@) == Some("rust"@),
{
    reveal_strlit("rust");
    reveal_strlit("language-rust");
    lemma_ascii_bytes("language-rust"@);
    let bytes = seq![
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x72u8,
        0x75u8,
        0x73u8,
        0x74u8,
    ];
    assert(vstd::utf8::encode_utf8("language-rust"@) =~= bytes);
    assert(spec_scan_at(
        seq![
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x72u8,
            0x75u8,
            0x73u8,
            0x74u8,
        ],
        0,
        0,
    ) == Some(seq![0x72u8, 0x75u8, 0x73u8, 0x74u8])) by (compute);
    lemma_language_found("language-rust"@, bytes, seq![0x72u8, 0x75u8, 0x73u8, 0x74u8], "rust"@);
}

/// HS-2's worked example 2: `language-c++`.
proof fn lemma_hs2_example_2()
    ensures
        spec_language("language-c++"@) == Some("c++"@),
{
    reveal_strlit("c++");
    reveal_strlit("language-c++");
    lemma_ascii_bytes("language-c++"@);
    let bytes = seq![
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x63u8,
        0x2bu8,
        0x2bu8,
    ];
    assert(vstd::utf8::encode_utf8("language-c++"@) =~= bytes);
    assert(spec_scan_at(
        seq![
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x63u8,
            0x2bu8,
            0x2bu8,
        ],
        0,
        0,
    ) == Some(seq![0x63u8, 0x2bu8, 0x2bu8])) by (compute);
    lemma_language_found("language-c++"@, bytes, seq![0x63u8, 0x2bu8, 0x2bu8], "c++"@);
}

/// HS-2's worked example 3: `language-rust hljs`.
proof fn lemma_hs2_example_3()
    ensures
        spec_language("language-rust hljs"@) == Some("rust"@),
{
    reveal_strlit("rust");
    reveal_strlit("language-rust hljs");
    lemma_ascii_bytes("language-rust hljs"@);
    let bytes = seq![
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x72u8,
        0x75u8,
        0x73u8,
        0x74u8,
        0x20u8,
        0x68u8,
        0x6cu8,
        0x6au8,
        0x73u8,
    ];
    assert(vstd::utf8::encode_utf8("language-rust hljs"@) =~= bytes);
    assert(spec_scan_at(
        seq![
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x72u8,
            0x75u8,
            0x73u8,
            0x74u8,
            0x20u8,
            0x68u8,
            0x6cu8,
            0x6au8,
            0x73u8,
        ],
        0,
        0,
    ) == Some(seq![0x72u8, 0x75u8, 0x73u8, 0x74u8])) by (compute);
    lemma_language_found(
        "language-rust hljs"@,
        bytes,
        seq![0x72u8, 0x75u8, 0x73u8, 0x74u8],
        "rust"@,
    );
}

/// HS-2's worked example 4: `hljs language-rust`.
proof fn lemma_hs2_example_4()
    ensures
        spec_language("hljs language-rust"@) == Some("rust"@),
{
    reveal_strlit("rust");
    reveal_strlit("hljs language-rust");
    lemma_ascii_bytes("hljs language-rust"@);
    let bytes = seq![
        0x68u8,
        0x6cu8,
        0x6au8,
        0x73u8,
        0x20u8,
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x72u8,
        0x75u8,
        0x73u8,
        0x74u8,
    ];
    assert(vstd::utf8::encode_utf8("hljs language-rust"@) =~= bytes);
    assert(spec_scan_at(
        seq![
            0x68u8,
            0x6cu8,
            0x6au8,
            0x73u8,
            0x20u8,
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x72u8,
            0x75u8,
            0x73u8,
            0x74u8,
        ],
        0,
        0,
    ) == Some(seq![0x72u8, 0x75u8, 0x73u8, 0x74u8])) by (compute);
    lemma_language_found(
        "hljs language-rust"@,
        bytes,
        seq![0x72u8, 0x75u8, 0x73u8, 0x74u8],
        "rust"@,
    );
}

/// HS-2's worked example 5: `hljs\tlanguage-c++`.
proof fn lemma_hs2_example_5()
    ensures
        spec_language("hljs\tlanguage-c++"@) == Some("c++"@),
{
    reveal_strlit("c++");
    reveal_strlit("hljs\tlanguage-c++");
    lemma_ascii_bytes("hljs\tlanguage-c++"@);
    let bytes = seq![
        0x68u8,
        0x6cu8,
        0x6au8,
        0x73u8,
        0x09u8,
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x63u8,
        0x2bu8,
        0x2bu8,
    ];
    assert(vstd::utf8::encode_utf8("hljs\tlanguage-c++"@) =~= bytes);
    assert(spec_scan_at(
        seq![
            0x68u8,
            0x6cu8,
            0x6au8,
            0x73u8,
            0x09u8,
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x63u8,
            0x2bu8,
            0x2bu8,
        ],
        0,
        0,
    ) == Some(seq![0x63u8, 0x2bu8, 0x2bu8])) by (compute);
    lemma_language_found("hljs\tlanguage-c++"@, bytes, seq![0x63u8, 0x2bu8, 0x2bu8], "c++"@);
}

/// HS-2's worked example 6: `language-rust language-go`.
proof fn lemma_hs2_example_6()
    ensures
        spec_language("language-rust language-go"@) == Some("rust"@),
{
    reveal_strlit("rust");
    reveal_strlit("language-rust language-go");
    lemma_ascii_bytes("language-rust language-go"@);
    let bytes = seq![
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x72u8,
        0x75u8,
        0x73u8,
        0x74u8,
        0x20u8,
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x67u8,
        0x6fu8,
    ];
    assert(vstd::utf8::encode_utf8("language-rust language-go"@) =~= bytes);
    assert(spec_scan_at(
        seq![
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x72u8,
            0x75u8,
            0x73u8,
            0x74u8,
            0x20u8,
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x67u8,
            0x6fu8,
        ],
        0,
        0,
    ) == Some(seq![0x72u8, 0x75u8, 0x73u8, 0x74u8])) by (compute);
    lemma_language_found(
        "language-rust language-go"@,
        bytes,
        seq![0x72u8, 0x75u8, 0x73u8, 0x74u8],
        "rust"@,
    );
}

/// HS-2's worked example 7: `language-<x> language-go`.
proof fn lemma_hs2_example_7()
    ensures
        spec_language("language-<x> language-go"@) == Some("go"@),
{
    reveal_strlit("go");
    reveal_strlit("language-<x> language-go");
    lemma_ascii_bytes("language-<x> language-go"@);
    let bytes = seq![
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x3cu8,
        0x78u8,
        0x3eu8,
        0x20u8,
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x67u8,
        0x6fu8,
    ];
    assert(vstd::utf8::encode_utf8("language-<x> language-go"@) =~= bytes);
    assert(spec_scan_at(
        seq![
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x3cu8,
            0x78u8,
            0x3eu8,
            0x20u8,
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x67u8,
            0x6fu8,
        ],
        0,
        0,
    ) == Some(seq![0x67u8, 0x6fu8])) by (compute);
    lemma_language_found("language-<x> language-go"@, bytes, seq![0x67u8, 0x6fu8], "go"@);
}

/// HS-2's worked example 8: `language-a b`.
proof fn lemma_hs2_example_8()
    ensures
        spec_language("language-a b"@) == Some("a"@),
{
    reveal_strlit("a");
    reveal_strlit("language-a b");
    lemma_ascii_bytes("language-a b"@);
    let bytes = seq![
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x61u8,
        0x20u8,
        0x62u8,
    ];
    assert(vstd::utf8::encode_utf8("language-a b"@) =~= bytes);
    assert(spec_scan_at(
        seq![
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x61u8,
            0x20u8,
            0x62u8,
        ],
        0,
        0,
    ) == Some(seq![0x61u8])) by (compute);
    lemma_language_found("language-a b"@, bytes, seq![0x61u8], "a"@);
}

/// HS-2's worked example 9: `language-`.
proof fn lemma_hs2_example_9()
    ensures
        spec_language("language-"@) is None,
{
    reveal_strlit("language-");
    lemma_ascii_bytes("language-"@);
    let bytes = seq![0x6cu8, 0x61u8, 0x6eu8, 0x67u8, 0x75u8, 0x61u8, 0x67u8, 0x65u8, 0x2du8];
    assert(vstd::utf8::encode_utf8("language-"@) =~= bytes);
    assert(spec_scan_at(
        seq![0x6cu8, 0x61u8, 0x6eu8, 0x67u8, 0x75u8, 0x61u8, 0x67u8, 0x65u8, 0x2du8],
        0,
        0,
    ) is None) by (compute);
    lemma_language_none("language-"@, bytes);
}

/// HS-2's worked example 10: `language- hljs`.
proof fn lemma_hs2_example_10()
    ensures
        spec_language("language- hljs"@) is None,
{
    reveal_strlit("language- hljs");
    lemma_ascii_bytes("language- hljs"@);
    let bytes = seq![
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x20u8,
        0x68u8,
        0x6cu8,
        0x6au8,
        0x73u8,
    ];
    assert(vstd::utf8::encode_utf8("language- hljs"@) =~= bytes);
    assert(spec_scan_at(
        seq![
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x20u8,
            0x68u8,
            0x6cu8,
            0x6au8,
            0x73u8,
        ],
        0,
        0,
    ) is None) by (compute);
    lemma_language_none("language- hljs"@, bytes);
}

/// HS-2's worked example 11: `hljs`.
proof fn lemma_hs2_example_11()
    ensures
        spec_language("hljs"@) is None,
{
    reveal_strlit("hljs");
    lemma_ascii_bytes("hljs"@);
    let bytes = seq![0x68u8, 0x6cu8, 0x6au8, 0x73u8];
    assert(vstd::utf8::encode_utf8("hljs"@) =~= bytes);
    assert(spec_scan_at(seq![0x68u8, 0x6cu8, 0x6au8, 0x73u8], 0, 0) is None) by (compute);
    lemma_language_none("hljs"@, bytes);
}

/// HS-2's worked example 12: `rust`.
proof fn lemma_hs2_example_12()
    ensures
        spec_language("rust"@) is None,
{
    reveal_strlit("rust");
    lemma_ascii_bytes("rust"@);
    let bytes = seq![0x72u8, 0x75u8, 0x73u8, 0x74u8];
    assert(vstd::utf8::encode_utf8("rust"@) =~= bytes);
    assert(spec_scan_at(seq![0x72u8, 0x75u8, 0x73u8, 0x74u8], 0, 0) is None) by (compute);
    lemma_language_none("rust"@, bytes);
}

/// HS-2's worked example 13: `language-<script>`.
proof fn lemma_hs2_example_13()
    ensures
        spec_language("language-<script>"@) is None,
{
    reveal_strlit("language-<script>");
    lemma_ascii_bytes("language-<script>"@);
    let bytes = seq![
        0x6cu8,
        0x61u8,
        0x6eu8,
        0x67u8,
        0x75u8,
        0x61u8,
        0x67u8,
        0x65u8,
        0x2du8,
        0x3cu8,
        0x73u8,
        0x63u8,
        0x72u8,
        0x69u8,
        0x70u8,
        0x74u8,
        0x3eu8,
    ];
    assert(vstd::utf8::encode_utf8("language-<script>"@) =~= bytes);
    assert(spec_scan_at(
        seq![
            0x6cu8,
            0x61u8,
            0x6eu8,
            0x67u8,
            0x75u8,
            0x61u8,
            0x67u8,
            0x65u8,
            0x2du8,
            0x3cu8,
            0x73u8,
            0x63u8,
            0x72u8,
            0x69u8,
            0x70u8,
            0x74u8,
            0x3eu8,
        ],
        0,
        0,
    ) is None) by (compute);
    lemma_language_none("language-<script>"@, bytes);
}

/// HS-2's worked example 14: an empty `class`.
proof fn lemma_hs2_example_14()
    ensures
        spec_language(""@) is None,
{
    reveal_strlit("");
    lemma_ascii_bytes(""@);
    let bytes = Seq::<u8>::empty();
    assert(vstd::utf8::encode_utf8(""@) =~= bytes);
    assert(spec_scan_at(Seq::<u8>::empty(), 0, 0) is None) by (compute);
    lemma_language_none(""@, bytes);
}

/// HS-6. Text kept in order, spelled out: one run of bytes is a start of
/// another when it is no longer and equal to the other's first bytes.
pub proof fn lemma_hs6_what_a_start_is(start: Seq<u8>, whole: Seq<u8>)
    ensures
        spec_is_prefix(start, whole) <==> start.len() <= whole.len() && forall|k: int|
            0 <= k < start.len() ==> start[k] == whole[k],
{
    if start.len() <= whole.len() {
        if forall|k: int| 0 <= k < start.len() ==> start[k] == whole[k] {
            assert(whole.take(start.len() as int) =~= start);
        }
        if spec_is_prefix(start, whole) {
            assert forall|k: int| 0 <= k < start.len() implies start[k] == whole[k] by {
                assert(whole.take(start.len() as int)[k] == whole[k]);
            }
        }
    }
}

} // verus!
