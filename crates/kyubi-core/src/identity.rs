// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Identity colours (D116, D117): which colour of a theme's identity
//! palette a seed gets, the focused tab group's frame or the dimming of the
//! groups beside it (D493), and what an element that names an account, a
//! room or a space is drawn in.
//!
//! Component 42 of [verification.md](../../../docs/verification.md),
//! properties UC-7 to UC-14, which widen UC-1 to UC-6 of
//! [`crate::theme::user_colour`]. [`identity_colour`] picks from a
//! [`Palette`], the theme's anchors grown by
//! [`crate::palette::expand_palette`] (component 47). From a grown palette it
//! picks the colour whose point is nearest to the seed's: a seed is a hue and
//! levels of relative lightness and chroma, and a colour's point its hue
//! (UC-3) and its Oklab lightness and chroma relative to the palette's range.
//! A palette that did not grow gives what `user_colour` gives, as does a
//! grown one of one lightness and one chroma. [`focus_frame`] is UC-12 and
//! UC-14, and [`element_paint`] UC-13. Nothing is floating point.
use crate::palette::lightness_and_chroma;
#[cfg(verus_only)]
use crate::palette::{spec_chroma, spec_lightness};
use crate::rich_text::Rgb;
use crate::theme::{hue_distance, hue_of, user_colour};
#[cfg(verus_only)]
use crate::theme::{spec_hue, spec_hue_distance, spec_seed_hue, spec_user_colour};
#[cfg(verus_only)]
use vstd::arithmetic::div_mod::{
    lemma_div_by_multiple, lemma_div_is_ordered, lemma_fundamental_div_mod, lemma_mod_mod,
    lemma_small_mod,
};
use vstd::prelude::*;

verus! {

/// UC-7. The point a seed asks for (D116), as (hue, relative lightness,
/// relative chroma). Only the seed's remainder by 92,160, which is 360 times
/// 256, counts. Its remainder by 360 is the hue, a whole degree, in
/// hundredths, as UC-2 has it; the rest is a byte whose high four bits are a
/// level of relative lightness and whose low four bits a level of relative
/// chroma, each from 0 to 15. A level asks for that many fifteenths of the
/// palette's range, in 510ths: 34 a level, so 0 for level 0 and 510 for 15.
pub closed spec fn spec_seed_point(seed: u64) -> (int, int, int) {
    let s = seed as int % 92_160;
    let byte = s / 360;
    ((s % 360) * 100, 34 * (byte / 16), 34 * (byte % 16))
}

/// UC-8. The least of some numbers; 0 for none.
pub closed spec fn spec_least(values: Seq<int>) -> int
    decreases values.len(),
{
    if values.len() == 0 {
        0
    } else if values.len() == 1 {
        values[0]
    } else {
        let rest = spec_least(values.drop_last());
        if rest <= values.last() {
            rest
        } else {
            values.last()
        }
    }
}

/// UC-8. The most of some numbers; 0 for none.
pub closed spec fn spec_most(values: Seq<int>) -> int
    decreases values.len(),
{
    if values.len() == 0 {
        0
    } else if values.len() == 1 {
        values[0]
    } else {
        let rest = spec_most(values.drop_last());
        if rest >= values.last() {
            rest
        } else {
            values.last()
        }
    }
}

/// UC-8. Where `x` lies in the range from `least` to `most`, in 510ths,
/// rounded down: 0 at the least and 510 at the most. A range narrower than
/// 0.03 of Oklab (30,000 millionths) puts every value in its middle, 255.
pub closed spec fn spec_relative(x: int, least: int, most: int) -> int {
    if most - least < 30_000 {
        255
    } else {
        (510 * (x - least)) / (most - least)
    }
}

/// UC-8. Each colour of a palette as a point (hue, relative lightness,
/// relative chroma): its hue as UC-3 has it, and its Oklab lightness and
/// chroma (PX-1) relative to the least and the most of the palette's.
pub closed spec fn spec_points(colours: Seq<Rgb>) -> Seq<(int, int, int)> {
    let ls = colours.map_values(|c: Rgb| spec_lightness(c));
    let cs = colours.map_values(|c: Rgb| spec_chroma(c));
    colours.map(
        |i: int, c: Rgb|
            (
                spec_hue(c),
                spec_relative(ls[i], spec_least(ls), spec_most(ls)),
                spec_relative(cs[i], spec_least(cs), spec_most(cs)),
            ),
    )
}

/// UC-9. The table's entries 0 to 15.
#[verifier::opaque]
spec fn spec_chord_table_0(k: int) -> int {
    if k == 0 {
        0
    } else if k == 1 {
        317
    } else if k == 2 {
        1268
    } else if k == 3 {
        2852
    } else if k == 4 {
        5069
    } else if k == 5 {
        7918
    } else if k == 6 {
        11_399
    } else if k == 7 {
        15_510
    } else if k == 8 {
        20_250
    } else if k == 9 {
        25_618
    } else if k == 10 {
        31_612
    } else if k == 11 {
        38_230
    } else if k == 12 {
        45_470
    } else if k == 13 {
        53_331
    } else if k == 14 {
        61_809
    } else {
        70_902
    }
}

/// UC-9. The table's entries 16 to 31.
#[verifier::opaque]
spec fn spec_chord_table_1(k: int) -> int {
    if k == 16 {
        80_607
    } else if k == 17 {
        90_921
    } else if k == 18 {
        101_842
    } else if k == 19 {
        113_365
    } else if k == 20 {
        125_488
    } else if k == 21 {
        138_206
    } else if k == 22 {
        151_516
    } else if k == 23 {
        165_414
    } else if k == 24 {
        179_895
    } else if k == 25 {
        194_955
    } else if k == 26 {
        210_589
    } else if k == 27 {
        226_794
    } else if k == 28 {
        243_563
    } else if k == 29 {
        260_891
    } else if k == 30 {
        278_774
    } else {
        297_206
    }
}

/// UC-9. The table's entries 32 to 47.
#[verifier::opaque]
spec fn spec_chord_table_2(k: int) -> int {
    if k == 32 {
        316_182
    } else if k == 33 {
        335_694
    } else if k == 34 {
        355_739
    } else if k == 35 {
        376_308
    } else if k == 36 {
        397_397
    } else if k == 37 {
        418_999
    } else if k == 38 {
        441_107
    } else if k == 39 {
        463_715
    } else if k == 40 {
        486_815
    } else if k == 41 {
        510_400
    } else if k == 42 {
        534_464
    } else if k == 43 {
        558_999
    } else if k == 44 {
        583_998
    } else if k == 45 {
        609_452
    } else if k == 46 {
        635_355
    } else {
        661_698
    }
}

/// UC-9. The table's entries 48 to 63.
#[verifier::opaque]
spec fn spec_chord_table_3(k: int) -> int {
    if k == 48 {
        688_473
    } else if k == 49 {
        715_672
    } else if k == 50 {
        743_288
    } else if k == 51 {
        771_310
    } else if k == 52 {
        799_732
    } else if k == 53 {
        828_543
    } else if k == 54 {
        857_736
    } else if k == 55 {
        887_302
    } else if k == 56 {
        917_231
    } else if k == 57 {
        947_515
    } else if k == 58 {
        978_144
    } else if k == 59 {
        1_009_109
    } else if k == 60 {
        1_040_400
    } else if k == 61 {
        1_072_008
    } else if k == 62 {
        1_103_924
    } else {
        1_136_137
    }
}

/// UC-9. The table's entries 64 to 79.
#[verifier::opaque]
spec fn spec_chord_table_4(k: int) -> int {
    if k == 64 {
        1_168_637
    } else if k == 65 {
        1_201_416
    } else if k == 66 {
        1_234_462
    } else if k == 67 {
        1_267_767
    } else if k == 68 {
        1_301_319
    } else if k == 69 {
        1_335_108
    } else if k == 70 {
        1_369_124
    } else if k == 71 {
        1_403_358
    } else if k == 72 {
        1_437_797
    } else if k == 73 {
        1_472_433
    } else if k == 74 {
        1_507_254
    } else if k == 75 {
        1_542_249
    } else if k == 76 {
        1_577_409
    } else if k == 77 {
        1_612_722
    } else if k == 78 {
        1_648_177
    } else {
        1_683_765
    }
}

/// UC-9. The table's entries 80 to 95.
#[verifier::opaque]
spec fn spec_chord_table_5(k: int) -> int {
    if k == 80 {
        1_719_473
    } else if k == 81 {
        1_755_291
    } else if k == 82 {
        1_791_209
    } else if k == 83 {
        1_827_214
    } else if k == 84 {
        1_863_297
    } else if k == 85 {
        1_899_446
    } else if k == 86 {
        1_935_651
    } else if k == 87 {
        1_971_899
    } else if k == 88 {
        2_008_181
    } else if k == 89 {
        2_044_485
    } else if k == 90 {
        2_080_800
    } else if k == 91 {
        2_117_115
    } else if k == 92 {
        2_153_419
    } else if k == 93 {
        2_189_701
    } else if k == 94 {
        2_225_949
    } else {
        2_262_154
    }
}

/// UC-9. The table's entries 96 to 111.
#[verifier::opaque]
spec fn spec_chord_table_6(k: int) -> int {
    if k == 96 {
        2_298_303
    } else if k == 97 {
        2_334_386
    } else if k == 98 {
        2_370_391
    } else if k == 99 {
        2_406_309
    } else if k == 100 {
        2_442_127
    } else if k == 101 {
        2_477_835
    } else if k == 102 {
        2_513_423
    } else if k == 103 {
        2_548_878
    } else if k == 104 {
        2_584_191
    } else if k == 105 {
        2_619_351
    } else if k == 106 {
        2_654_346
    } else if k == 107 {
        2_689_167
    } else if k == 108 {
        2_723_803
    } else if k == 109 {
        2_758_242
    } else if k == 110 {
        2_792_476
    } else {
        2_826_492
    }
}

/// UC-9. The table's entries 112 to 127.
#[verifier::opaque]
spec fn spec_chord_table_7(k: int) -> int {
    if k == 112 {
        2_860_281
    } else if k == 113 {
        2_893_833
    } else if k == 114 {
        2_927_138
    } else if k == 115 {
        2_960_184
    } else if k == 116 {
        2_992_963
    } else if k == 117 {
        3_025_463
    } else if k == 118 {
        3_057_676
    } else if k == 119 {
        3_089_592
    } else if k == 120 {
        3_121_200
    } else if k == 121 {
        3_152_491
    } else if k == 122 {
        3_183_456
    } else if k == 123 {
        3_214_085
    } else if k == 124 {
        3_244_369
    } else if k == 125 {
        3_274_298
    } else if k == 126 {
        3_303_864
    } else {
        3_333_057
    }
}

/// UC-9. The table's entries 128 to 143.
#[verifier::opaque]
spec fn spec_chord_table_8(k: int) -> int {
    if k == 128 {
        3_361_868
    } else if k == 129 {
        3_390_290
    } else if k == 130 {
        3_418_312
    } else if k == 131 {
        3_445_928
    } else if k == 132 {
        3_473_127
    } else if k == 133 {
        3_499_902
    } else if k == 134 {
        3_526_245
    } else if k == 135 {
        3_552_148
    } else if k == 136 {
        3_577_602
    } else if k == 137 {
        3_602_601
    } else if k == 138 {
        3_627_136
    } else if k == 139 {
        3_651_200
    } else if k == 140 {
        3_674_785
    } else if k == 141 {
        3_697_885
    } else if k == 142 {
        3_720_493
    } else {
        3_742_601
    }
}

/// UC-9. The table's entries 144 to 159.
#[verifier::opaque]
spec fn spec_chord_table_9(k: int) -> int {
    if k == 144 {
        3_764_203
    } else if k == 145 {
        3_785_292
    } else if k == 146 {
        3_805_861
    } else if k == 147 {
        3_825_906
    } else if k == 148 {
        3_845_418
    } else if k == 149 {
        3_864_394
    } else if k == 150 {
        3_882_826
    } else if k == 151 {
        3_900_709
    } else if k == 152 {
        3_918_037
    } else if k == 153 {
        3_934_806
    } else if k == 154 {
        3_951_011
    } else if k == 155 {
        3_966_645
    } else if k == 156 {
        3_981_705
    } else if k == 157 {
        3_996_186
    } else if k == 158 {
        4_010_084
    } else {
        4_023_394
    }
}

/// UC-9. The table's entries 160 to 175.
#[verifier::opaque]
spec fn spec_chord_table_10(k: int) -> int {
    if k == 160 {
        4_036_112
    } else if k == 161 {
        4_048_235
    } else if k == 162 {
        4_059_758
    } else if k == 163 {
        4_070_679
    } else if k == 164 {
        4_080_993
    } else if k == 165 {
        4_090_698
    } else if k == 166 {
        4_099_791
    } else if k == 167 {
        4_108_269
    } else if k == 168 {
        4_116_130
    } else if k == 169 {
        4_123_370
    } else if k == 170 {
        4_129_988
    } else if k == 171 {
        4_135_982
    } else if k == 172 {
        4_141_350
    } else if k == 173 {
        4_146_090
    } else if k == 174 {
        4_150_201
    } else {
        4_153_682
    }
}

/// UC-9. The table's entries 176 to 180, and 4,161,600 above.
#[verifier::opaque]
spec fn spec_chord_table_11(k: int) -> int {
    if k == 176 {
        4_156_531
    } else if k == 177 {
        4_158_748
    } else if k == 178 {
        4_160_332
    } else if k == 179 {
        4_161_283
    } else if k == 180 {
        4_161_600
    } else {
        4_161_600
    }
}

/// UC-9. The chord between two hues `k` whole degrees apart, squared, for
/// `k` from 0 to 180, in units of 1/1,040,400: 4 sin²(k/2) times 1,040,400,
/// rounded to the nearest unit. Chords of 60, 90 and 180 degrees are 1, √2
/// and 2.
pub closed spec fn spec_chord_table(k: int) -> int {
    if k < 16 {
        spec_chord_table_0(k)
    } else if k < 32 {
        spec_chord_table_1(k)
    } else if k < 48 {
        spec_chord_table_2(k)
    } else if k < 64 {
        spec_chord_table_3(k)
    } else if k < 80 {
        spec_chord_table_4(k)
    } else if k < 96 {
        spec_chord_table_5(k)
    } else if k < 112 {
        spec_chord_table_6(k)
    } else if k < 128 {
        spec_chord_table_7(k)
    } else if k < 144 {
        spec_chord_table_8(k)
    } else if k < 160 {
        spec_chord_table_9(k)
    } else if k < 176 {
        spec_chord_table_10(k)
    } else {
        spec_chord_table_11(k)
    }
}

/// UC-9. The chord between two hues `distance` hundredths of a degree apart,
/// from 0 to 18,000, squared, in units of 1/104,040,000: the table's value
/// at the whole degree below, and the step to the next degree in proportion
/// to the hundredths.
pub closed spec fn spec_chord(distance: int) -> int {
    let k = distance / 100;
    let f = distance % 100;
    100 * spec_chord_table(k) + f * (spec_chord_table(k + 1) - spec_chord_table(k))
}

/// UC-9. How far a palette's point lies from the point a seed asks for: the
/// square of the chord between their hues plus a quarter of the squares of
/// their differences in relative lightness and relative chroma, as the
/// mockup's rule, all in units of 1/104,040,000.
pub closed spec fn spec_score(seed: u64, point: (int, int, int)) -> int {
    let (h, l, c) = spec_seed_point(seed);
    spec_chord(spec_hue_distance(h, point.0)) + 100 * ((point.1 - l) * (point.1 - l) + (point.2 - c)
        * (point.2 - c))
}

/// UC-9. Whether the point at `place` is the one a seed gets: no point
/// scores less, and every point before it scores more.
pub closed spec fn spec_nearest_point(seed: u64, points: Seq<(int, int, int)>, place: int) -> bool {
    &&& 0 <= place < points.len()
    &&& forall|j: int|
        0 <= j < points.len() ==> spec_score(seed, points[place]) <= spec_score(
            seed,
            #[trigger] points[j],
        )
    &&& forall|j: int|
        0 <= j < place ==> spec_score(seed, points[place]) < spec_score(seed, #[trigger] points[j])
}

/// UC-9, UC-10. Whether the colour at `place` is the one a seed gets from a
/// palette (D116): from one that grew from its anchors (`grown`), the nearest
/// of the palette's points to the seed's; from one that did not, the nearest
/// hue, UC-4's colour, as the mockup's `userColorFor` (D117).
pub closed spec fn spec_identity_colour(
    seed: u64,
    colours: Seq<Rgb>,
    grown: bool,
    place: int,
) -> bool {
    if grown {
        spec_nearest_point(seed, spec_points(colours), place)
    } else {
        spec_user_colour(seed, colours, place)
    }
}

/// UC-9. The table's entries 0 to 15, as `spec_chord_table_0`.
fn chord_table_0(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_0(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_0);
    }
    if k == 0 {
        0
    } else if k == 1 {
        317
    } else if k == 2 {
        1268
    } else if k == 3 {
        2852
    } else if k == 4 {
        5069
    } else if k == 5 {
        7918
    } else if k == 6 {
        11_399
    } else if k == 7 {
        15_510
    } else if k == 8 {
        20_250
    } else if k == 9 {
        25_618
    } else if k == 10 {
        31_612
    } else if k == 11 {
        38_230
    } else if k == 12 {
        45_470
    } else if k == 13 {
        53_331
    } else if k == 14 {
        61_809
    } else {
        70_902
    }
}

/// UC-9. The table's entries 16 to 31, as `spec_chord_table_1`.
fn chord_table_1(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_1(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_1);
    }
    if k == 16 {
        80_607
    } else if k == 17 {
        90_921
    } else if k == 18 {
        101_842
    } else if k == 19 {
        113_365
    } else if k == 20 {
        125_488
    } else if k == 21 {
        138_206
    } else if k == 22 {
        151_516
    } else if k == 23 {
        165_414
    } else if k == 24 {
        179_895
    } else if k == 25 {
        194_955
    } else if k == 26 {
        210_589
    } else if k == 27 {
        226_794
    } else if k == 28 {
        243_563
    } else if k == 29 {
        260_891
    } else if k == 30 {
        278_774
    } else {
        297_206
    }
}

/// UC-9. The table's entries 32 to 47, as `spec_chord_table_2`.
fn chord_table_2(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_2(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_2);
    }
    if k == 32 {
        316_182
    } else if k == 33 {
        335_694
    } else if k == 34 {
        355_739
    } else if k == 35 {
        376_308
    } else if k == 36 {
        397_397
    } else if k == 37 {
        418_999
    } else if k == 38 {
        441_107
    } else if k == 39 {
        463_715
    } else if k == 40 {
        486_815
    } else if k == 41 {
        510_400
    } else if k == 42 {
        534_464
    } else if k == 43 {
        558_999
    } else if k == 44 {
        583_998
    } else if k == 45 {
        609_452
    } else if k == 46 {
        635_355
    } else {
        661_698
    }
}

/// UC-9. The table's entries 48 to 63, as `spec_chord_table_3`.
fn chord_table_3(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_3(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_3);
    }
    if k == 48 {
        688_473
    } else if k == 49 {
        715_672
    } else if k == 50 {
        743_288
    } else if k == 51 {
        771_310
    } else if k == 52 {
        799_732
    } else if k == 53 {
        828_543
    } else if k == 54 {
        857_736
    } else if k == 55 {
        887_302
    } else if k == 56 {
        917_231
    } else if k == 57 {
        947_515
    } else if k == 58 {
        978_144
    } else if k == 59 {
        1_009_109
    } else if k == 60 {
        1_040_400
    } else if k == 61 {
        1_072_008
    } else if k == 62 {
        1_103_924
    } else {
        1_136_137
    }
}

/// UC-9. The table's entries 64 to 79, as `spec_chord_table_4`.
fn chord_table_4(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_4(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_4);
    }
    if k == 64 {
        1_168_637
    } else if k == 65 {
        1_201_416
    } else if k == 66 {
        1_234_462
    } else if k == 67 {
        1_267_767
    } else if k == 68 {
        1_301_319
    } else if k == 69 {
        1_335_108
    } else if k == 70 {
        1_369_124
    } else if k == 71 {
        1_403_358
    } else if k == 72 {
        1_437_797
    } else if k == 73 {
        1_472_433
    } else if k == 74 {
        1_507_254
    } else if k == 75 {
        1_542_249
    } else if k == 76 {
        1_577_409
    } else if k == 77 {
        1_612_722
    } else if k == 78 {
        1_648_177
    } else {
        1_683_765
    }
}

/// UC-9. The table's entries 80 to 95, as `spec_chord_table_5`.
fn chord_table_5(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_5(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_5);
    }
    if k == 80 {
        1_719_473
    } else if k == 81 {
        1_755_291
    } else if k == 82 {
        1_791_209
    } else if k == 83 {
        1_827_214
    } else if k == 84 {
        1_863_297
    } else if k == 85 {
        1_899_446
    } else if k == 86 {
        1_935_651
    } else if k == 87 {
        1_971_899
    } else if k == 88 {
        2_008_181
    } else if k == 89 {
        2_044_485
    } else if k == 90 {
        2_080_800
    } else if k == 91 {
        2_117_115
    } else if k == 92 {
        2_153_419
    } else if k == 93 {
        2_189_701
    } else if k == 94 {
        2_225_949
    } else {
        2_262_154
    }
}

/// UC-9. The table's entries 96 to 111, as `spec_chord_table_6`.
fn chord_table_6(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_6(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_6);
    }
    if k == 96 {
        2_298_303
    } else if k == 97 {
        2_334_386
    } else if k == 98 {
        2_370_391
    } else if k == 99 {
        2_406_309
    } else if k == 100 {
        2_442_127
    } else if k == 101 {
        2_477_835
    } else if k == 102 {
        2_513_423
    } else if k == 103 {
        2_548_878
    } else if k == 104 {
        2_584_191
    } else if k == 105 {
        2_619_351
    } else if k == 106 {
        2_654_346
    } else if k == 107 {
        2_689_167
    } else if k == 108 {
        2_723_803
    } else if k == 109 {
        2_758_242
    } else if k == 110 {
        2_792_476
    } else {
        2_826_492
    }
}

/// UC-9. The table's entries 112 to 127, as `spec_chord_table_7`.
fn chord_table_7(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_7(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_7);
    }
    if k == 112 {
        2_860_281
    } else if k == 113 {
        2_893_833
    } else if k == 114 {
        2_927_138
    } else if k == 115 {
        2_960_184
    } else if k == 116 {
        2_992_963
    } else if k == 117 {
        3_025_463
    } else if k == 118 {
        3_057_676
    } else if k == 119 {
        3_089_592
    } else if k == 120 {
        3_121_200
    } else if k == 121 {
        3_152_491
    } else if k == 122 {
        3_183_456
    } else if k == 123 {
        3_214_085
    } else if k == 124 {
        3_244_369
    } else if k == 125 {
        3_274_298
    } else if k == 126 {
        3_303_864
    } else {
        3_333_057
    }
}

/// UC-9. The table's entries 128 to 143, as `spec_chord_table_8`.
fn chord_table_8(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_8(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_8);
    }
    if k == 128 {
        3_361_868
    } else if k == 129 {
        3_390_290
    } else if k == 130 {
        3_418_312
    } else if k == 131 {
        3_445_928
    } else if k == 132 {
        3_473_127
    } else if k == 133 {
        3_499_902
    } else if k == 134 {
        3_526_245
    } else if k == 135 {
        3_552_148
    } else if k == 136 {
        3_577_602
    } else if k == 137 {
        3_602_601
    } else if k == 138 {
        3_627_136
    } else if k == 139 {
        3_651_200
    } else if k == 140 {
        3_674_785
    } else if k == 141 {
        3_697_885
    } else if k == 142 {
        3_720_493
    } else {
        3_742_601
    }
}

/// UC-9. The table's entries 144 to 159, as `spec_chord_table_9`.
fn chord_table_9(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_9(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_9);
    }
    if k == 144 {
        3_764_203
    } else if k == 145 {
        3_785_292
    } else if k == 146 {
        3_805_861
    } else if k == 147 {
        3_825_906
    } else if k == 148 {
        3_845_418
    } else if k == 149 {
        3_864_394
    } else if k == 150 {
        3_882_826
    } else if k == 151 {
        3_900_709
    } else if k == 152 {
        3_918_037
    } else if k == 153 {
        3_934_806
    } else if k == 154 {
        3_951_011
    } else if k == 155 {
        3_966_645
    } else if k == 156 {
        3_981_705
    } else if k == 157 {
        3_996_186
    } else if k == 158 {
        4_010_084
    } else {
        4_023_394
    }
}

/// UC-9. The table's entries 160 to 175, as `spec_chord_table_10`.
fn chord_table_10(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_10(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_10);
    }
    if k == 160 {
        4_036_112
    } else if k == 161 {
        4_048_235
    } else if k == 162 {
        4_059_758
    } else if k == 163 {
        4_070_679
    } else if k == 164 {
        4_080_993
    } else if k == 165 {
        4_090_698
    } else if k == 166 {
        4_099_791
    } else if k == 167 {
        4_108_269
    } else if k == 168 {
        4_116_130
    } else if k == 169 {
        4_123_370
    } else if k == 170 {
        4_129_988
    } else if k == 171 {
        4_135_982
    } else if k == 172 {
        4_141_350
    } else if k == 173 {
        4_146_090
    } else if k == 174 {
        4_150_201
    } else {
        4_153_682
    }
}

/// UC-9. The table's entries 176 to 180, as `spec_chord_table_11`.
fn chord_table_11(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table_11(k as int),
        0 <= value <= 4_161_600,
{
    proof {
        reveal(spec_chord_table_11);
    }
    if k == 176 {
        4_156_531
    } else if k == 177 {
        4_158_748
    } else if k == 178 {
        4_160_332
    } else if k == 179 {
        4_161_283
    } else {
        4_161_600
    }
}

/// UC-9. The table, as `spec_chord_table`.
fn chord_table(k: u32) -> (value: i64)
    ensures
        value as int == spec_chord_table(k as int),
        0 <= value <= 4_161_600,
{
    if k < 16 {
        chord_table_0(k)
    } else if k < 32 {
        chord_table_1(k)
    } else if k < 48 {
        chord_table_2(k)
    } else if k < 64 {
        chord_table_3(k)
    } else if k < 80 {
        chord_table_4(k)
    } else if k < 96 {
        chord_table_5(k)
    } else if k < 112 {
        chord_table_6(k)
    } else if k < 128 {
        chord_table_7(k)
    } else if k < 144 {
        chord_table_8(k)
    } else if k < 160 {
        chord_table_9(k)
    } else if k < 176 {
        chord_table_10(k)
    } else {
        chord_table_11(k)
    }
}

/// UC-9. The square of the chord between two hues `distance` hundredths of
/// a degree apart, as `spec_chord`.
fn chord(distance: u32) -> (value: i64)
    ensures
        value as int == spec_chord(distance as int),
        -1_000_000_000 <= value <= 1_000_000_000,
{
    let k = distance / 100;
    let f = distance % 100;
    let here = chord_table(k);
    let next = chord_table(k + 1);
    proof {
        lemma_mul_bounded(f as int, next as int - here as int, 100, 4_161_600);
    }
    100 * here + i64::from(f) * (next - here)
}

/// UC-7. The point a seed asks for, as `spec_seed_point`.
fn seed_point(seed: u64) -> (point: (u32, u32, u32))
    ensures
        point.0 as int == spec_seed_point(seed).0,
        point.1 as int == spec_seed_point(seed).1,
        point.2 as int == spec_seed_point(seed).2,
        point.0 < 36_000,
        point.1 <= 510,
        point.2 <= 510,
{
    let s = (seed % 92_160) as u32;
    let byte = s / 360;
    ((s % 360) * 100, 34 * (byte / 16), 34 * (byte % 16))
}

/// UC-9. How far a point of the palette lies from the point a seed asks
/// for, as `spec_score`.
fn score(Ghost(seed): Ghost<u64>, asked: (u32, u32, u32), point: (u32, u32, u32)) -> (value: i64)
    requires
        asked.0 as int == spec_seed_point(seed).0,
        asked.1 as int == spec_seed_point(seed).1,
        asked.2 as int == spec_seed_point(seed).2,
        asked.0 < 36_000,
        asked.1 <= 510,
        asked.2 <= 510,
        point.0 < 36_000,
        point.1 <= 510,
        point.2 <= 510,
    ensures
        value as int == spec_score(seed, (point.0 as int, point.1 as int, point.2 as int)),
{
    let dl = i64::from(point.1) - i64::from(asked.1);
    let dc = i64::from(point.2) - i64::from(asked.2);
    proof {
        lemma_square_at_most(dl as int, 510);
        lemma_square_at_most(dc as int, 510);
    }
    chord(hue_distance(asked.0, point.0)) + 100 * (dl * dl + dc * dc)
}

/// UC-8. The least and the most of `values`, as `spec_least` and
/// `spec_most` give them of `of`.
fn range_of(values: &[i64], Ghost(of): Ghost<Seq<int>>) -> (range: (i64, i64))
    requires
        values@.len() == of.len(),
        forall|i: int| 0 <= i < of.len() ==> (#[trigger] values@[i]) as int == of[i],
    ensures
        range.0 as int == spec_least(of),
        range.1 as int == spec_most(of),
{
    if values.is_empty() {
        return (0, 0);
    }
    let mut least = values[0];
    let mut most = values[0];
    proof {
        lemma_least_most_step(of, 0);
    }
    let mut i: usize = 1;
    while i < values.len()
        invariant
            1 <= i <= values@.len(),
            values@.len() == of.len(),
            forall|k: int| 0 <= k < of.len() ==> (#[trigger] values@[k]) as int == of[k],
            least as int == spec_least(of.take(i as int)),
            most as int == spec_most(of.take(i as int)),
        decreases values@.len() - i,
    {
        proof {
            lemma_least_most_step(of, i as int);
        }
        if values[i] < least {
            least = values[i];
        }
        if values[i] > most {
            most = values[i];
        }
        i += 1;
    }
    proof {
        assert(of.take(of.len() as int) =~= of);
    }
    (least, most)
}

/// UC-8. Where `x` lies in the range from `least` to `most`, in 510ths, as
/// `spec_relative`.
fn relative(x: i64, least: i64, most: i64) -> (value: u32)
    requires
        -3_000_000 <= least <= x <= most <= 5_000_000,
    ensures
        value as int == spec_relative(x as int, least as int, most as int),
        value <= 510,
{
    if most - least < 30_000 {
        return 255;
    }
    proof {
        lemma_relative_bounded(x as int, least as int, most as int);
    }
    match (u64::try_from(x - least), u64::try_from(most - least)) {
        (Ok(part), Ok(span)) => u32::try_from(510 * part / span).unwrap_or(510),
        _ => 0,
    }
}

/// A theme's identity palette with each colour's point (UC-8), made once
/// when the theme loads, so that a seed's colour is a walk over the points.
pub struct Palette {
    /// The colours: the anchors, then those added (PX-3).
    colours: Vec<Rgb>,
    /// Each colour's point: hue, relative lightness, relative chroma.
    points: Vec<(u32, u32, u32)>,
    /// Whether colours were added to the anchors.
    grown: bool,
}

impl View for Palette {
    type V = Seq<Rgb>;

    closed spec fn view(&self) -> Seq<Rgb> {
        self.colours@
    }
}

impl Palette {
    /// Whether the palette grew from its anchors: colours were added after
    /// them.
    pub closed spec fn grown(&self) -> bool {
        self.grown
    }

    /// UC-8. Each colour's point is the one `spec_points` gives it.
    #[verifier::type_invariant]
    spec fn placed(self) -> bool {
        &&& self.points@.len() == self.colours@.len()
        &&& forall|i: int|
            0 <= i < self.points@.len() ==> (#[trigger] self.points@[i]).0 as int == spec_points(
                self.colours@,
            )[i].0 && self.points@[i].1 as int == spec_points(self.colours@)[i].1
                && self.points@[i].2 as int == spec_points(self.colours@)[i].2
    }

    /// Places each colour of `colours` (UC-8), when a theme loads. `colours`
    /// is the palette [`crate::palette::expand_palette`] gives, and `anchors`
    /// the number of the theme's anchors it was given, which it keeps as its
    /// first colours (PX-3).
    ///
    /// - UC-10: the palette grew exactly when it holds more colours than the
    ///   anchors.
    /// - UC-11: the function has no precondition and never panics.
    pub fn new(colours: Vec<Rgb>, anchors: usize) -> (palette: Self)
        ensures
            palette@ == colours@,
            palette.grown() == (anchors < colours@.len()),
    {
        let ghost lightnesses = colours@.map_values(|c: Rgb| spec_lightness(c));
        let ghost chromas = colours@.map_values(|c: Rgb| spec_chroma(c));
        let mut hues: Vec<u32> = Vec::new();
        let mut ls: Vec<i64> = Vec::new();
        let mut cs: Vec<i64> = Vec::new();
        let mut i: usize = 0;
        while i < colours.len()
            invariant
                i <= colours@.len(),
                lightnesses == colours@.map_values(|c: Rgb| spec_lightness(c)),
                chromas == colours@.map_values(|c: Rgb| spec_chroma(c)),
                hues@.len() == i,
                ls@.len() == i,
                cs@.len() == i,
                forall|k: int|
                    0 <= k < i ==> (#[trigger] hues@[k]) as int == spec_hue(colours@[k]) && hues@[k]
                        < 36_000,
                forall|k: int|
                    0 <= k < i ==> (#[trigger] ls@[k]) as int == lightnesses[k] && -3_000_000
                        <= ls@[k] <= 3_000_000,
                forall|k: int|
                    0 <= k < i ==> (#[trigger] cs@[k]) as int == chromas[k] && 0 <= cs@[k]
                        <= 5_000_000,
            decreases colours@.len() - i,
        {
            let colour = colours[i];
            hues.push(hue_of(colour));
            let (l, c) = lightness_and_chroma(colour);
            ls.push(l);
            cs.push(c);
            i += 1;
        }
        let (l_least, l_most) = range_of(ls.as_slice(), Ghost(lightnesses));
        let (c_least, c_most) = range_of(cs.as_slice(), Ghost(chromas));
        proof {
            if colours@.len() > 0 {
                assert forall|k: int| 0 <= k < lightnesses.len() implies -3_000_000
                    <= #[trigger] lightnesses[k] <= 3_000_000 by {
                    assert(ls@[k] as int == lightnesses[k]);
                }
                assert forall|k: int| 0 <= k < chromas.len() implies 0 <= #[trigger] chromas[k]
                    <= 5_000_000 by {
                    assert(cs@[k] as int == chromas[k]);
                }
                lemma_least_most_within(lightnesses, -3_000_000, 3_000_000);
                lemma_least_most_within(chromas, 0, 5_000_000);
            }
        }
        let mut points: Vec<(u32, u32, u32)> = Vec::new();
        let mut j: usize = 0;
        while j < colours.len()
            invariant
                j <= colours@.len(),
                lightnesses == colours@.map_values(|c: Rgb| spec_lightness(c)),
                chromas == colours@.map_values(|c: Rgb| spec_chroma(c)),
                hues@.len() == colours@.len(),
                ls@.len() == colours@.len(),
                cs@.len() == colours@.len(),
                forall|k: int|
                    0 <= k < colours@.len() ==> (#[trigger] hues@[k]) as int == spec_hue(
                        colours@[k],
                    ) && hues@[k] < 36_000,
                forall|k: int|
                    0 <= k < colours@.len() ==> (#[trigger] ls@[k]) as int == lightnesses[k]
                        && -3_000_000 <= ls@[k] <= 3_000_000,
                forall|k: int|
                    0 <= k < colours@.len() ==> (#[trigger] cs@[k]) as int == chromas[k] && 0
                        <= cs@[k] <= 5_000_000,
                l_least as int == spec_least(lightnesses),
                l_most as int == spec_most(lightnesses),
                c_least as int == spec_least(chromas),
                c_most as int == spec_most(chromas),
                colours@.len() > 0 ==> -3_000_000 <= l_least && l_most <= 3_000_000 && 0 <= c_least
                    && c_most <= 5_000_000,
                points@.len() == j,
                forall|k: int|
                    0 <= k < j ==> (#[trigger] points@[k]).0 as int == spec_points(colours@)[k].0
                        && points@[k].1 as int == spec_points(colours@)[k].1 && points@[k].2 as int
                        == spec_points(colours@)[k].2,
            decreases colours@.len() - j,
        {
            proof {
                lemma_least_most_bound(lightnesses, j as int);
                lemma_least_most_bound(chromas, j as int);
            }
            let point = (
                hues[j],
                relative(ls[j], l_least, l_most),
                relative(cs[j], c_least, c_most),
            );
            points.push(point);
            j += 1;
        }
        let grown = anchors < points.len();
        Palette { colours, points, grown }
    }

    /// The palette's colours, in order.
    pub fn colours(&self) -> (colours: &[Rgb])
        ensures
            colours@ == self@,
    {
        self.colours.as_slice()
    }
}

/// Decides which colour of a theme's identity palette a seed gets (D116), as
/// a place in it. `seed` is the number the account's actor makes of a
/// Matrix ID or a room's ID; the ID never comes here.
///
/// The actor sends the hue as a whole degree and one byte more, `hue + 360 *
/// byte`, a seed below 92,160, and none of the rest of its hash, since only
/// the remainder by 92,160 counts
/// (`lemma_uc7_the_seed_counts_by_its_remainder`). The seed never leaves the
/// process (no log, snapshot, accessible label or `Debug` holds it), and all
/// anyone outside sees of it is the colour drawn, so its width is no privacy
/// boundary (D120).
///
/// - UC-7: the seed asks for a hue, the whole degree `seed % 360`, and
///   levels of relative lightness and chroma from the byte above it.
/// - UC-8: a colour's point is its hue (UC-3) and its Oklab lightness and
///   chroma relative to the palette's range, in the middle when the range
///   is narrower than 0.03.
/// - UC-9: in a palette that grew, the colour whose point is nearest wins,
///   by the square of the chord between the hues and a quarter of the
///   squares of the other two differences; of several as near, the first.
/// - UC-10: in a palette that did not grow, and in a grown one of one
///   lightness and one chroma, the answer is the nearest hue's,
///   `user_colour`'s.
/// - UC-11: the function has no precondition and never panics.
pub fn identity_colour(seed: u64, palette: &Palette) -> (place: Option<usize>)
    ensures
// UC-1 for the palette: none only for an empty one.

        place is None <==> palette@.len() == 0,
        // UC-9, UC-10. The nearest point of a grown palette, the nearest
        // hue of one that did not grow, and the first of those as near.
        place matches Some(at) ==> at < palette@.len() && spec_identity_colour(
            seed,
            palette@,
            palette.grown(),
            at as int,
        ),
{
    if palette.colours.is_empty() {
        return None;
    }
    if !palette.grown {
        return user_colour(seed, palette.colours.as_slice());
    }
    proof {
        use_type_invariant(palette);
    }
    let asked = seed_point(seed);
    let points = &palette.points;
    proof {
        lemma_point_bounds(palette.colours@, 0);
    }
    let mut at: usize = 0;
    let mut least = score(Ghost(seed), asked, points[0]);
    let mut i: usize = 1;
    while i < points.len()
        invariant
            palette.points@.len() == palette.colours@.len(),
            forall|k: int|
                0 <= k < palette.points@.len() ==> (#[trigger] palette.points@[k]).0 as int
                    == spec_points(palette.colours@)[k].0 && palette.points@[k].1 as int
                    == spec_points(palette.colours@)[k].1 && palette.points@[k].2 as int
                    == spec_points(palette.colours@)[k].2,
            points@ == palette.points@,
            asked.0 as int == spec_seed_point(seed).0,
            asked.1 as int == spec_seed_point(seed).1,
            asked.2 as int == spec_seed_point(seed).2,
            asked.0 < 36_000,
            asked.1 <= 510,
            asked.2 <= 510,
            1 <= i <= points@.len(),
            at < i,
            least as int == spec_score(seed, spec_points(palette.colours@)[at as int]),
            forall|k: int|
                0 <= k < i ==> least as int <= spec_score(
                    seed,
                    #[trigger] spec_points(palette.colours@)[k],
                ),
            forall|k: int|
                0 <= k < at ==> (least as int) < spec_score(
                    seed,
                    #[trigger] spec_points(palette.colours@)[k],
                ),
        decreases points@.len() - i,
    {
        proof {
            lemma_point_bounds(palette.colours@, i as int);
        }
        let here = score(Ghost(seed), asked, points[i]);
        if here < least {
            at = i;
            least = here;
        }
        i += 1;
    }
    Some(at)
}

/// `interface.panels.focus_mark`: what marks the focused tab group (D117, D493,
/// D414).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FocusMark {
    /// A frame in the identity colour of the room its active tab shows.
    Room,
    /// A frame in the theme's `accent`.
    Accent,
    /// A neutral frame.
    Neutral,
    /// No frame: the centre's other groups are drawn dimmer, in a
    /// high-contrast theme too (D414).
    Dim,
    /// No frame: the bar over each of the centre's other groups is drawn
    /// weaker (D1223).
    TabOnly,
    /// No frame.
    Off,
}

/// How a tab group is marked: with a frame, by being dimmed, or not at all.
/// One value, so that no group has both.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// No frame, and not dimmed.
    Clear,
    /// A frame in the theme's `accent`.
    Accent,
    /// The neutral frame.
    Neutral,
    /// A frame in the identity colour of this seed.
    Identity(u64),
    /// No frame, and the whole group drawn dimmer (D493).
    Dimmed,
    /// No frame, and the bar over the group drawn weaker (D1223).
    Muted,
}

/// `interface.panels.focus_mark` as it is drawn in a look that is one of high
/// contrast or not.
///
/// UC-14: as it is set, but for `TabOnly` in high contrast, which is drawn
/// as `Accent`: a paler bar is a faint mark, and D400 has none there. `Dim`
/// stays what it is (D414).
pub fn mark_drawn(mark: FocusMark, high_contrast: bool) -> (r: FocusMark)
    ensures
        mark is TabOnly && high_contrast ==> r is Accent,
        !(mark is TabOnly && high_contrast) ==> r == mark,
        high_contrast ==> !(r is TabOnly),
{
    match mark {
        FocusMark::TabOnly if high_contrast => FocusMark::Accent,
        _ => mark,
    }
}

/// Whether the focused group can have a frame, in a centre of
/// `centre_groups` with the mark that [`mark_drawn`] gives.
///
/// UC-12: exactly where [`focus_frame`] gives a focused group of the centre
/// one.
pub fn can_frame(mark: FocusMark, centre_groups: usize) -> (r: bool)
    ensures
        r <==> centre_groups >= 2 && !(mark is Off) && !(mark is Dim) && !(mark is TabOnly),
{
    match mark {
        FocusMark::Off | FocusMark::Dim | FocusMark::TabOnly => false,
        FocusMark::Room | FocusMark::Accent | FocusMark::Neutral => centre_groups >= 2,
    }
}

/// Decides how a tab group is marked (D117, D493, D414): `in_centre` says
/// whether it is in the centre, `centre_groups` how many tab groups the
/// centre has, `focused` whether it is the focused one, `mark` the setting
/// `interface.panels.focus_mark`, and `room` the seed of the room its active tab
/// shows, none when the tab shows no room. The theme has no say: each
/// setting means the same in a high-contrast one.
///
/// - UC-12: only the focused group of a split centre has a frame: the
///   accent or the neutral border as the setting says, or, by default, the
///   colour of the room its active tab shows, and the accent where it shows
///   none. With `Off` and with `Dim` it has none. A lone centre group and a
///   group in a dock have no frame, as the shell draws it today; the
///   proposed focus rules of ui-and-keyboard.md frame the focused group
///   always; the owner kept the built rule for now (Q396 (d), D120).
/// - UC-14: with `Dim` every group of the centre that has not the focus is
///   dimmed, a lone one too, so that with the focus in a dock all of them
///   are. No other setting dims anything, the focused group is never
///   dimmed, nor is a group in a dock. With `TabOnly` the same groups have
///   their bar drawn weaker and nothing else of them, and no group has a
///   frame.
pub fn focus_frame(
    in_centre: bool,
    centre_groups: usize,
    focused: bool,
    mark: FocusMark,
    room: Option<u64>,
) -> (frame: Frame)
    ensures
        !(frame is Clear || frame is Dimmed || frame is Muted) <==> in_centre && centre_groups >= 2
            && focused && mark !is Off && mark !is Dim && mark !is TabOnly,
        // UC-12, by the group: which mark each setting gives the focused
        // group of a split centre.
        in_centre && centre_groups >= 2 && focused && mark is Accent ==> frame is Accent,
        in_centre && centre_groups >= 2 && focused && mark is Neutral ==> frame is Neutral,
        in_centre && centre_groups >= 2 && focused && mark is Room && room is None
            ==> frame is Accent,
        in_centre && centre_groups >= 2 && focused && mark is Room ==> (room matches Some(seed)
            ==> frame == Frame::Identity(seed)),
        // UC-14. Dimmed exactly so, however many groups the centre has.
        frame is Dimmed <==> mark is Dim && in_centre && !focused,
        frame is Muted <==> mark is TabOnly && in_centre && !focused,
        // UC-12 and UC-14 again, by the setting, for every group.
        frame == match mark {
            FocusMark::Off => Frame::Clear,
            FocusMark::Dim => if focused || !in_centre {
                Frame::Clear
            } else {
                Frame::Dimmed
            },
            FocusMark::TabOnly => if focused || !in_centre {
                Frame::Clear
            } else {
                Frame::Muted
            },
            FocusMark::Room | FocusMark::Accent | FocusMark::Neutral => if !focused || !in_centre
                || centre_groups <= 1 {
                Frame::Clear
            } else if mark is Neutral {
                Frame::Neutral
            } else if mark is Accent || room is None {
                Frame::Accent
            } else {
                Frame::Identity(room->0)
            },
        },
{
    if !in_centre {
        return Frame::Clear;
    }
    if !focused {
        return match mark {
            FocusMark::Dim => Frame::Dimmed,
            FocusMark::TabOnly => Frame::Muted,
            _ => Frame::Clear,
        };
    }
    if centre_groups < 2 {
        return Frame::Clear;
    }
    match mark {
        FocusMark::Off | FocusMark::Dim | FocusMark::TabOnly => Frame::Clear,
        FocusMark::Accent => Frame::Accent,
        FocusMark::Neutral => Frame::Neutral,
        FocusMark::Room => match room {
            Some(seed) => Frame::Identity(seed),
            None => Frame::Accent,
        },
    }
}

/// What an element that names an account, a room or a space is drawn in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    /// The identity colour of this seed.
    Identity(u64),
    /// The colour the theme gives the element.
    Theme,
}

/// Decides what an element that names an account, a room or a space is
/// drawn in (D116): `on` is its switch in `appearance.identity_colours`,
/// `seed` the seed of what it names, none while it is not known (an
/// account's own profile not in yet).
///
/// - UC-13: the identity colour of the seed exactly when the switch is on
///   and the seed known, and else the theme's colour.
pub fn element_paint(on: bool, seed: Option<u64>) -> (paint: Paint)
    ensures
// UC-13.

        paint is Theme <==> (!on || seed is None),
        on ==> (seed matches Some(s) ==> paint == Paint::Identity(s)),
{
    match seed {
        Some(s) if on => Paint::Identity(s),
        _ => Paint::Theme,
    }
}

/// UC-7, in values: the hue a seed asks for is UC-2's for every seed, and
/// the levels come from the byte above it, lightness in its high four bits
/// and chroma in its low four. The seeds of D106, below 360, ask for the
/// lowest levels.
pub proof fn lemma_uc7_the_seed_in_values(seed: u64)
    ensures
        spec_seed_point(seed).0 == spec_seed_hue(seed),
        seed < 360 ==> spec_seed_point(seed) == ((seed as int) * 100, 0int, 0int),
        spec_seed_point(0) == (0int, 0int, 0int),
        spec_seed_point(359) == (35_900int, 0int, 0int),
        spec_seed_point(360) == (0int, 0int, 34int),
        spec_seed_point(5_760) == (0int, 34int, 0int),
        spec_seed_point(32_401) == (100int, 170int, 340int),
        spec_seed_point(92_159) == (35_900int, 510int, 510int),
        spec_seed_point(92_160) == (0int, 0int, 0int),
        spec_seed_point(97_921) == (100int, 34int, 0int),
{
    crate::theme::lemma_uc2_the_seed_hue_is(seed);
    lemma_mod_mod(seed as int, 360, 256);
    if seed < 360 {
        lemma_small_mod(seed as nat, 92_160);
        lemma_small_mod(seed as nat, 360);
    }
}

/// UC-7. Two seeds with the same remainder by 92,160 get the same colour
/// from every palette.
pub proof fn lemma_uc7_the_seed_counts_by_its_remainder(
    seed: u64,
    other: u64,
    colours: Seq<Rgb>,
    grown: bool,
    place: int,
)
    requires
        seed % 92_160 == other % 92_160,
    ensures
        spec_identity_colour(seed, colours, grown, place) == spec_identity_colour(
            other,
            colours,
            grown,
            place,
        ),
{
    lemma_mod_mod(seed as int, 360, 256);
    lemma_mod_mod(other as int, 360, 256);
    crate::theme::lemma_uc2_the_seed_counts_by_its_remainder(seed, other, colours, place);
    assert(spec_seed_point(seed) == spec_seed_point(other));
    assert forall|point: (int, int, int)|
        #![trigger spec_score(seed, point)]
        #![trigger spec_score(other, point)]
        spec_score(seed, point) == spec_score(other, point) by {}
    if grown {
        assert(spec_nearest_point(seed, spec_points(colours), place) == spec_nearest_point(
            other,
            spec_points(colours),
            place,
        ));
    }
}

/// UC-8, in values: where values lie in a range, with the range of 0.03
/// counted as wide and one a millionth narrower as narrow.
pub proof fn lemma_uc8_relative_in_values()
    ensures
        spec_relative(400_000, 400_000, 600_000) == 0,
        spec_relative(600_000, 400_000, 600_000) == 510,
        spec_relative(500_000, 400_000, 600_000) == 255,
        spec_relative(450_000, 400_000, 600_000) == 127,
        spec_relative(430_000, 400_000, 430_000) == 510,
        spec_relative(400_000, 400_000, 430_000) == 0,
        spec_relative(429_999, 400_000, 429_999) == 255,
        spec_relative(400_000, 400_000, 429_999) == 255,
        spec_relative(0, 0, 0) == 255,
{
}

/// UC-8. The points of a palette, one a colour: each has its colour's hue,
/// relative values from 0 to 510, and where a palette's lightness or chroma
/// spans 0.03 or more, the least is at 0 and the most at 510.
pub proof fn lemma_uc8_points_of_a_palette(colours: Seq<Rgb>, i: int)
    requires
        0 <= i < colours.len(),
    ensures
        spec_points(colours).len() == colours.len(),
        spec_points(colours)[i].0 == spec_hue(colours[i]),
        0 <= spec_points(colours)[i].1 <= 510,
        0 <= spec_points(colours)[i].2 <= 510,
        (forall|j: int|
            0 <= j < colours.len() ==> spec_lightness(colours[i]) <= spec_lightness(
                #[trigger] colours[j],
            )) && (exists|j: int|
            0 <= j < colours.len() && spec_lightness(#[trigger] colours[j]) - spec_lightness(
                colours[i],
            ) >= 30_000) ==> spec_points(colours)[i].1 == 0,
        (forall|j: int|
            0 <= j < colours.len() ==> spec_lightness(colours[i]) >= spec_lightness(
                #[trigger] colours[j],
            )) && (exists|j: int|
            0 <= j < colours.len() && spec_lightness(colours[i]) - spec_lightness(
                #[trigger] colours[j],
            ) >= 30_000) ==> spec_points(colours)[i].1 == 510,
        (forall|j: int|
            0 <= j < colours.len() ==> spec_chroma(colours[i]) <= spec_chroma(
                #[trigger] colours[j],
            )) && (exists|j: int|
            0 <= j < colours.len() && spec_chroma(#[trigger] colours[j]) - spec_chroma(colours[i])
                >= 30_000) ==> spec_points(colours)[i].2 == 0,
        (forall|j: int|
            0 <= j < colours.len() ==> spec_chroma(colours[i]) >= spec_chroma(
                #[trigger] colours[j],
            )) && (exists|j: int|
            0 <= j < colours.len() && spec_chroma(colours[i]) - spec_chroma(#[trigger] colours[j])
                >= 30_000) ==> spec_points(colours)[i].2 == 510,
{
    let ls = colours.map_values(|c: Rgb| spec_lightness(c));
    let cs = colours.map_values(|c: Rgb| spec_chroma(c));
    lemma_least_most_bound(ls, i);
    lemma_least_most_bound(cs, i);
    if (forall|j: int|
        0 <= j < colours.len() ==> spec_lightness(colours[i]) <= spec_lightness(
            #[trigger] colours[j],
        )) && (exists|j: int|
        0 <= j < colours.len() && spec_lightness(#[trigger] colours[j]) - spec_lightness(colours[i])
            >= 30_000) {
        let w = choose|j: int|
            0 <= j < colours.len() && spec_lightness(#[trigger] colours[j]) - spec_lightness(
                colours[i],
            ) >= 30_000;
        assert forall|j: int| 0 <= j < ls.len() implies ls[i] <= #[trigger] ls[j] by {
            assert(ls[j] == spec_lightness(colours[j]));
        }
        lemma_relative_low(ls, i, w);
    }
    if (forall|j: int|
        0 <= j < colours.len() ==> spec_lightness(colours[i]) >= spec_lightness(
            #[trigger] colours[j],
        )) && (exists|j: int|
        0 <= j < colours.len() && spec_lightness(colours[i]) - spec_lightness(#[trigger] colours[j])
            >= 30_000) {
        let w = choose|j: int|
            0 <= j < colours.len() && spec_lightness(colours[i]) - spec_lightness(
                #[trigger] colours[j],
            ) >= 30_000;
        assert forall|j: int| 0 <= j < ls.len() implies ls[i] >= #[trigger] ls[j] by {
            assert(ls[j] == spec_lightness(colours[j]));
        }
        lemma_relative_high(ls, i, w);
    }
    if (forall|j: int|
        0 <= j < colours.len() ==> spec_chroma(colours[i]) <= spec_chroma(#[trigger] colours[j]))
        && (exists|j: int|
        0 <= j < colours.len() && spec_chroma(#[trigger] colours[j]) - spec_chroma(colours[i])
            >= 30_000) {
        let w = choose|j: int|
            0 <= j < colours.len() && spec_chroma(#[trigger] colours[j]) - spec_chroma(colours[i])
                >= 30_000;
        assert forall|j: int| 0 <= j < cs.len() implies cs[i] <= #[trigger] cs[j] by {
            assert(cs[j] == spec_chroma(colours[j]));
        }
        lemma_relative_low(cs, i, w);
    }
    if (forall|j: int|
        0 <= j < colours.len() ==> spec_chroma(colours[i]) >= spec_chroma(#[trigger] colours[j]))
        && (exists|j: int|
        0 <= j < colours.len() && spec_chroma(colours[i]) - spec_chroma(#[trigger] colours[j])
            >= 30_000) {
        let w = choose|j: int|
            0 <= j < colours.len() && spec_chroma(colours[i]) - spec_chroma(#[trigger] colours[j])
                >= 30_000;
        assert forall|j: int| 0 <= j < cs.len() implies cs[i] >= #[trigger] cs[j] by {
            assert(cs[j] == spec_chroma(colours[j]));
        }
        lemma_relative_high(cs, i, w);
    }
    if spec_most(ls) - spec_least(ls) >= 30_000 {
        lemma_relative_bounded(ls[i], spec_least(ls), spec_most(ls));
    }
    if spec_most(cs) - spec_least(cs) >= 30_000 {
        lemma_relative_bounded(cs[i], spec_least(cs), spec_most(cs));
    }
}

/// UC-9, in values: the chords of 0, 60, 90, 120 and 180 degrees are 0, 1,
/// √2, √3 and 2, so their squares 0, 1, 2, 3 and 4 times 104,040,000; half
/// a degree is half way along the table's first step.
pub proof fn lemma_uc9_chord_in_values()
    ensures
        spec_chord(0) == 0,
        spec_chord(50) == 15_850,
        spec_chord(100) == 31_700,
        spec_chord(6_000) == 104_040_000,
        spec_chord(9_000) == 208_080_000,
        spec_chord(12_000) == 312_120_000,
        spec_chord(18_000) == 416_160_000,
        spec_chord(4_200) == 53_446_400,
{
    lemma_chord_whole(0);
    lemma_chord_whole(100);
    lemma_chord_whole(6_000);
    lemma_chord_whole(9_000);
    lemma_chord_whole(12_000);
    lemma_chord_whole(18_000);
    lemma_chord_whole(4_200);
    reveal(spec_chord_table_0);
    reveal(spec_chord_table_2);
    reveal(spec_chord_table_3);
    reveal(spec_chord_table_5);
    reveal(spec_chord_table_7);
    reveal(spec_chord_table_11);
}

/// UC-9. The farther apart two hues, the longer their chord: the chord's
/// square grows strictly from 0 to 180 degrees.
pub proof fn lemma_uc9_the_chord_grows(near: int, far: int)
    requires
        0 <= near < far <= 18_000,
    ensures
        spec_chord(near) < spec_chord(far),
{
    lemma_chord_grows(near, far);
}

/// UC-9, hue counting most: a point at the very hue a seed asks for scores
/// less than any point 42 degrees or more from it, whatever their relative
/// lightness and chroma.
pub proof fn lemma_uc9_hue_counts_most(seed: u64, near: (int, int, int), far: (int, int, int))
    requires
        spec_hue_distance(spec_seed_point(seed).0, near.0) == 0,
        spec_hue_distance(spec_seed_point(seed).0, far.0) >= 4_200,
        0 <= near.1 <= 510,
        0 <= near.2 <= 510,
        0 <= far.1 <= 510,
        0 <= far.2 <= 510,
    ensures
        spec_score(seed, near) < spec_score(seed, far),
{
    let (h, l, c) = spec_seed_point(seed);
    lemma_seed_levels(seed);
    let d = spec_hue_distance(h, far.0);
    lemma_chord_from_42_degrees(d);
    reveal(spec_chord_table_0);
    lemma_chord_whole(0);
    assert(spec_chord(0) == 0);
    lemma_square_at_most(near.1 - l, 510);
    lemma_square_at_most(near.2 - c, 510);
    lemma_square_at_least_0(far.1 - l);
    lemma_square_at_least_0(far.2 - c);
}

/// UC-9, worked examples over literal points: a dark dull and a light vivid
/// point at red's hue and a middle one at green's. A seed at red's hue with
/// the lowest levels gets the first; at the highest, the second; one at
/// green's hue the third; levels of 7 the first and of 8 the second, which
/// lie 238 and 272 from their ends; full lightness with no chroma ties the
/// first two, and the first wins. Of two hues 30 degrees apart, the nearer
/// wins, and of two as near the first.
pub proof fn lemma_uc9_cases()
    ensures
        spec_nearest_point(0, spec_three_points(), 0),
        spec_nearest_point(92_159, spec_three_points(), 1),
        spec_nearest_point(120, spec_three_points(), 2),
        spec_nearest_point(42_840, spec_three_points(), 0),
        spec_nearest_point(48_960, spec_three_points(), 1),
        spec_nearest_point(86_400, spec_three_points(), 0),
        !spec_nearest_point(86_400, spec_three_points(), 1),
        spec_nearest_point(15, seq![(0int, 255int, 255int), (3_000int, 255int, 255int)], 0),
        spec_nearest_point(16, seq![(0int, 255int, 255int), (3_000int, 255int, 255int)], 1),
        spec_nearest_point(14, seq![(0int, 255int, 255int), (3_000int, 255int, 255int)], 0),
{
    lemma_uc9_cases_three();
    lemma_uc9_cases_two();
}

/// The points of `lemma_uc9_cases`.
pub closed spec fn spec_three_points() -> Seq<(int, int, int)> {
    seq![(0int, 0int, 0int), (0int, 510int, 510int), (12_000int, 255int, 255int)]
}

/// UC-10. A grown palette whose colours lie within 0.03 of each other in
/// lightness and in chroma, such as one of one lightness and one chroma,
/// gives every seed the colour UC-4 gives it: the nearest hue, the first of
/// several as near.
pub proof fn lemma_uc10_a_narrow_palette_gives_the_nearest_hue(
    seed: u64,
    colours: Seq<Rgb>,
    place: int,
)
    requires
        forall|i: int, j: int|
            0 <= i < colours.len() && 0 <= j < colours.len() ==> spec_lightness(
                #[trigger] colours[i],
            ) - spec_lightness(#[trigger] colours[j]) < 30_000,
        forall|i: int, j: int|
            0 <= i < colours.len() && 0 <= j < colours.len() ==> spec_chroma(#[trigger] colours[i])
                - spec_chroma(#[trigger] colours[j]) < 30_000,
    ensures
        spec_identity_colour(seed, colours, true, place) == spec_user_colour(seed, colours, place),
{
    crate::theme::lemma_uc4_the_user_colour_is(seed, colours, place);
    lemma_uc7_the_seed_in_values(seed);
    lemma_seed_levels(seed);
    if colours.len() > 0 {
        lemma_narrow_points(colours);
        let h = spec_seed_point(seed).0;
        assert(h == spec_seed_hue(seed));
        assert(0 <= h <= 35_900);
        assert forall|j: int| 0 <= j < colours.len() implies #[trigger] spec_score(
            seed,
            spec_points(colours)[j],
        ) == spec_chord(spec_hue_distance(h, spec_hue(colours[j]))) + spec_middle_term(seed) by {
            lemma_point_bounds(colours, j);
        }
        assert forall|j: int| 0 <= j < colours.len() implies 0 <= #[trigger] spec_hue_distance(
            h,
            spec_hue(colours[j]),
        ) <= 18_000 by {
            crate::theme::lemma_uc3_turning_the_channels_turns_the_hue(colours[j]);
            crate::theme::lemma_uc4_the_hue_distance_is(h, spec_hue(colours[j]));
        }
        if 0 <= place < colours.len() {
            assert forall|j: int| 0 <= j < colours.len() implies (spec_score(
                seed,
                spec_points(colours)[place],
            ) <= spec_score(seed, #[trigger] spec_points(colours)[j]) <==> spec_hue_distance(
                h,
                spec_hue(colours[place]),
            ) <= spec_hue_distance(h, spec_hue(colours[j]))) && (spec_score(
                seed,
                spec_points(colours)[place],
            ) < spec_score(seed, spec_points(colours)[j]) <==> spec_hue_distance(
                h,
                spec_hue(colours[place]),
            ) < spec_hue_distance(h, spec_hue(colours[j]))) by {
                lemma_chord_order(
                    spec_hue_distance(h, spec_hue(colours[place])),
                    spec_hue_distance(h, spec_hue(colours[j])),
                );
            }
            assert(spec_points(colours).len() == colours.len());
            if spec_nearest_point(seed, spec_points(colours), place) {
                assert forall|j: int| 0 <= j < colours.len() implies spec_hue_distance(
                    spec_seed_hue(seed),
                    spec_hue(colours[place]),
                ) <= spec_hue_distance(spec_seed_hue(seed), spec_hue(#[trigger] colours[j])) by {
                    assert(spec_score(seed, spec_points(colours)[place]) <= spec_score(
                        seed,
                        spec_points(colours)[j],
                    ));
                }
                assert forall|j: int| 0 <= j < place implies spec_hue_distance(
                    spec_seed_hue(seed),
                    spec_hue(colours[place]),
                ) < spec_hue_distance(spec_seed_hue(seed), spec_hue(#[trigger] colours[j])) by {
                    assert(spec_score(seed, spec_points(colours)[place]) < spec_score(
                        seed,
                        spec_points(colours)[j],
                    ));
                }
            }
            if spec_user_colour(seed, colours, place) {
                assert forall|j: int| 0 <= j < spec_points(colours).len() implies spec_score(
                    seed,
                    spec_points(colours)[place],
                ) <= spec_score(seed, #[trigger] spec_points(colours)[j]) by {
                    assert(spec_hue_distance(spec_seed_hue(seed), spec_hue(colours[place]))
                        <= spec_hue_distance(spec_seed_hue(seed), spec_hue(colours[j])));
                }
                assert forall|j: int| 0 <= j < place implies spec_score(
                    seed,
                    spec_points(colours)[place],
                ) < spec_score(seed, #[trigger] spec_points(colours)[j]) by {
                    assert(spec_hue_distance(spec_seed_hue(seed), spec_hue(colours[place]))
                        < spec_hue_distance(spec_seed_hue(seed), spec_hue(colours[j])));
                }
            }
        }
    }
}

/// UC-10, in values: red (Oklab lightness 0.628, chroma 0.258, hue 0) and a
/// dull olive (0.549, 0.069, hue 45 degrees), a palette whose lightness and
/// chroma span more than 0.03. Unexpanded, a seed takes the nearest hue: the
/// seed 20, at 20 degrees with the lowest levels, gets red, and the seed
/// 91,830, at 30 degrees with the highest, the olive. Grown, the levels count
/// and the two swap: the dark dull olive is the lowest levels' and the light
/// vivid red the highest's.
pub proof fn lemma_uc10_an_unexpanded_palette_in_values()
    ensures
        spec_identity_colour(20, spec_red_and_olive(), false, 0),
        spec_identity_colour(91_830, spec_red_and_olive(), false, 1),
        spec_identity_colour(20, spec_red_and_olive(), true, 1),
        spec_identity_colour(91_830, spec_red_and_olive(), true, 0),
{
    let red = Rgb { red: 255, green: 0, blue: 0 };
    let olive = Rgb { red: 128, green: 112, blue: 64 };
    let colours = spec_red_and_olive();
    assert(colours.len() == 2);
    assert(colours[0] == red);
    assert(colours[1] == olive);
    crate::theme::lemma_uc3_the_hue_of_an_olive();
    crate::palette::lemma_px1_red_and_olive();
    crate::theme::lemma_uc2_the_seed_hue_is(20);
    crate::theme::lemma_uc2_the_seed_hue_is(91_830);
    crate::theme::lemma_uc4_the_hue_distance_is(2_000, 0);
    crate::theme::lemma_uc4_the_hue_distance_is(2_000, 4_500);
    crate::theme::lemma_uc4_the_hue_distance_is(3_000, 0);
    crate::theme::lemma_uc4_the_hue_distance_is(3_000, 4_500);
    crate::theme::lemma_uc4_the_user_colour_is(20, colours, 0);
    crate::theme::lemma_uc4_the_user_colour_is(91_830, colours, 1);
    assert(spec_seed_hue(20) == 2_000);
    assert(spec_seed_hue(91_830) == 3_000);
    assert forall|j: int| 0 <= j < colours.len() implies spec_hue_distance(
        spec_seed_hue(20),
        spec_hue(colours[0]),
    ) <= spec_hue_distance(spec_seed_hue(20), spec_hue(#[trigger] colours[j])) by {
        if j != 0 {
            assert(j == 1);
        }
    }
    assert forall|j: int| 0 <= j < colours.len() implies spec_hue_distance(
        spec_seed_hue(91_830),
        spec_hue(colours[1]),
    ) <= spec_hue_distance(spec_seed_hue(91_830), spec_hue(#[trigger] colours[j])) by {
        if j != 0 {
            assert(j == 1);
        }
    }
    assert forall|j: int| 0 <= j < 1 implies spec_hue_distance(
        spec_seed_hue(91_830),
        spec_hue(colours[1]),
    ) < spec_hue_distance(spec_seed_hue(91_830), spec_hue(#[trigger] colours[j])) by {
        assert(j == 0);
    }
    let ls = colours.map_values(|c: Rgb| spec_lightness(c));
    let cs = colours.map_values(|c: Rgb| spec_chroma(c));
    assert(ls.len() == 2 && cs.len() == 2);
    assert(ls[0] == 627_955 && ls[1] == 548_843);
    assert(cs[0] == 257_683 && cs[1] == 69_327);
    lemma_least_most_of_two(ls);
    lemma_least_most_of_two(cs);
    let points = spec_points(colours);
    assert(points.len() == 2);
    assert(points[0] == (0int, 510int, 510int)) by {
        lemma_div_by_multiple(510, 79_112);
        lemma_div_by_multiple(510, 188_356);
    }
    assert(points[1] == (4_500int, 0int, 0int));
    reveal(spec_chord_table_0);
    reveal(spec_chord_table_1);
    assert(spec_seed_point(20) == (2_000int, 0int, 0int));
    assert(spec_seed_point(91_830) == (3_000int, 510int, 510int));
    lemma_chord_whole(1_500);
    lemma_chord_whole(2_000);
    lemma_chord_whole(2_500);
    lemma_chord_whole(3_000);
    lemma_score_of(20, 0, 510, 510, 2000, 0, 0, 2000);
    assert(spec_score(20, points[0]) == 64_568_800);
    lemma_score_of(20, 4500, 0, 0, 2000, 0, 0, 2500);
    assert(spec_score(20, points[1]) == 19_495_500);
    lemma_score_of(91_830, 0, 510, 510, 3000, 510, 510, 3000);
    assert(spec_score(91_830, points[0]) == 27_877_400);
    lemma_score_of(91_830, 4500, 0, 0, 3000, 510, 510, 1500);
    assert(spec_score(91_830, points[1]) == 59_110_200);
    lemma_nearest_of_two(20, points, 1);
    lemma_nearest_of_two(91_830, points, 0);
}

/// The colours of `lemma_uc10_an_unexpanded_palette_in_values`.
pub closed spec fn spec_red_and_olive() -> Seq<Rgb> {
    seq![Rgb { red: 255, green: 0, blue: 0 }, Rgb { red: 128, green: 112, blue: 64 }]
}

/// A product of a bounded whole number and a bounded number is bounded.
proof fn lemma_mul_bounded(f: int, d: int, bf: int, bd: int)
    requires
        0 <= f <= bf,
        -bd <= d <= bd,
    ensures
        -(bf * bd) <= f * d <= bf * bd,
{
    assert(-(bf * bd) <= f * d <= bf * bd) by (nonlinear_arith)
        requires
            0 <= f <= bf,
            -bd <= d <= bd,
    ;
}

/// The square of a number within `b` of 0 is at most `b` squared.
proof fn lemma_square_at_most(x: int, b: int)
    requires
        -b <= x <= b,
    ensures
        0 <= x * x <= b * b,
{
    assert(0 <= x * x <= b * b) by (nonlinear_arith)
        requires
            -b <= x <= b,
    ;
}

/// A square is never negative.
proof fn lemma_square_at_least_0(x: int)
    ensures
        0 <= x * x,
{
    assert(0 <= x * x) by (nonlinear_arith);
}

/// UC-8. The least and the most of the first `i + 1` values, from those of
/// the first `i`.
proof fn lemma_least_most_step(of: Seq<int>, i: int)
    requires
        0 <= i < of.len(),
    ensures
        spec_least(of.take(i + 1)) == if i == 0 {
            of[0]
        } else if spec_least(of.take(i)) <= of[i] {
            spec_least(of.take(i))
        } else {
            of[i]
        },
        spec_most(of.take(i + 1)) == if i == 0 {
            of[0]
        } else if spec_most(of.take(i)) >= of[i] {
            spec_most(of.take(i))
        } else {
            of[i]
        },
{
    assert(of.take(i + 1).drop_last() =~= of.take(i));
    assert(of.take(i + 1).last() == of[i]);
    assert(of.take(i + 1)[0] == of[0]);
}

/// UC-8. The least is at most every value and the most at least every
/// value.
proof fn lemma_least_most_bound(of: Seq<int>, i: int)
    requires
        0 <= i < of.len(),
    ensures
        spec_least(of) <= of[i] <= spec_most(of),
    decreases of.len(),
{
    if of.len() > 1 && i < of.len() - 1 {
        lemma_least_most_bound(of.drop_last(), i);
        assert(of.drop_last()[i] == of[i]);
    }
}

/// UC-8. The least and the most are values of the sequence.
proof fn lemma_least_most_attained(of: Seq<int>)
    requires
        of.len() > 0,
    ensures
        exists|a: int| 0 <= a < of.len() && spec_least(of) == #[trigger] of[a],
        exists|b: int| 0 <= b < of.len() && spec_most(of) == #[trigger] of[b],
    decreases of.len(),
{
    let last = of.len() - 1;
    assert(of[last] == of.last());
    if of.len() == 1 {
        assert(spec_least(of) == of[0]);
        assert(spec_most(of) == of[0]);
    } else {
        let rest = of.drop_last();
        lemma_least_most_attained(rest);
        let a = choose|a: int| 0 <= a < rest.len() && spec_least(rest) == #[trigger] rest[a];
        let b = choose|b: int| 0 <= b < rest.len() && spec_most(rest) == #[trigger] rest[b];
        assert(of[a] == rest[a]);
        assert(of[b] == rest[b]);
        if spec_least(rest) <= of.last() {
            assert(spec_least(of) == of[a]);
        } else {
            assert(spec_least(of) == of[last]);
        }
        if spec_most(rest) >= of.last() {
            assert(spec_most(of) == of[b]);
        } else {
            assert(spec_most(of) == of[last]);
        }
    }
}

/// UC-8. The least and the most of two values.
proof fn lemma_least_most_of_two(of: Seq<int>)
    requires
        of.len() == 2,
    ensures
        spec_least(of) == if of[0] <= of[1] {
            of[0]
        } else {
            of[1]
        },
        spec_most(of) == if of[0] >= of[1] {
            of[0]
        } else {
            of[1]
        },
{
    reveal_with_fuel(spec_least, 2);
    reveal_with_fuel(spec_most, 2);
    assert(of.drop_last().len() == 1);
    assert(of.drop_last()[0] == of[0]);
    assert(of.last() == of[1]);
}

/// UC-8. The least of a range at least 0.03 wide is at 0.
proof fn lemma_relative_low(of: Seq<int>, i: int, w: int)
    requires
        0 <= i < of.len(),
        0 <= w < of.len(),
        forall|j: int| 0 <= j < of.len() ==> of[i] <= #[trigger] of[j],
        of[w] - of[i] >= 30_000,
    ensures
        spec_relative(of[i], spec_least(of), spec_most(of)) == 0,
{
    lemma_least_most_attained(of);
    let a = choose|a: int| 0 <= a < of.len() && spec_least(of) == #[trigger] of[a];
    lemma_least_most_bound(of, i);
    lemma_least_most_bound(of, w);
    assert(spec_least(of) == of[i]);
    assert(510 * (of[i] - spec_least(of)) == 0);
    vstd::arithmetic::div_mod::lemma_div_of0(spec_most(of) - spec_least(of));
}

/// UC-8. The most of a range at least 0.03 wide is at 510.
proof fn lemma_relative_high(of: Seq<int>, i: int, w: int)
    requires
        0 <= i < of.len(),
        0 <= w < of.len(),
        forall|j: int| 0 <= j < of.len() ==> of[i] >= #[trigger] of[j],
        of[i] - of[w] >= 30_000,
    ensures
        spec_relative(of[i], spec_least(of), spec_most(of)) == 510,
{
    lemma_least_most_attained(of);
    let b = choose|b: int| 0 <= b < of.len() && spec_most(of) == #[trigger] of[b];
    lemma_least_most_bound(of, i);
    lemma_least_most_bound(of, w);
    assert(spec_most(of) == of[i]);
    lemma_div_by_multiple(510, spec_most(of) - spec_least(of));
}

/// UC-8. Values between two bounds have their least and most between them.
proof fn lemma_least_most_within(of: Seq<int>, low: int, high: int)
    requires
        of.len() > 0,
        forall|i: int| 0 <= i < of.len() ==> low <= #[trigger] of[i] <= high,
    ensures
        low <= spec_least(of) <= high,
        low <= spec_most(of) <= high,
{
    lemma_least_most_attained(of);
    let a = choose|a: int| 0 <= a < of.len() && spec_least(of) == #[trigger] of[a];
    let b = choose|b: int| 0 <= b < of.len() && spec_most(of) == #[trigger] of[b];
}

/// UC-8. A relative value of a wide range is from 0 to 510.
proof fn lemma_relative_bounded(x: int, least: int, most: int)
    requires
        least <= x <= most,
        most - least >= 30_000,
    ensures
        0 <= (510 * (x - least)) / (most - least) <= 510,
{
    vstd::arithmetic::div_mod::lemma_div_pos_is_pos(510 * (x - least), most - least);
    lemma_div_is_ordered(510 * (x - least), 510 * (most - least), most - least);
    lemma_div_by_multiple(510, most - least);
}

/// UC-8. Each point's hue is on the wheel and its relative values from 0
/// to 510.
proof fn lemma_point_bounds(colours: Seq<Rgb>, i: int)
    requires
        0 <= i < colours.len(),
    ensures
        spec_points(colours).len() == colours.len(),
        spec_points(colours)[i].0 == spec_hue(colours[i]),
        0 <= spec_points(colours)[i].0 < 36_000,
        0 <= spec_points(colours)[i].1 <= 510,
        0 <= spec_points(colours)[i].2 <= 510,
{
    lemma_uc8_points_of_a_palette(colours, i);
    crate::theme::lemma_uc3_turning_the_channels_turns_the_hue(colours[i]);
}

/// UC-7. A seed asks for a hue on the wheel and levels from 0 to 510.
proof fn lemma_seed_levels(seed: u64)
    ensures
        0 <= spec_seed_point(seed).0 <= 35_900,
        0 <= spec_seed_point(seed).1 <= 510,
        0 <= spec_seed_point(seed).2 <= 510,
{
    let s = seed as int % 92_160;
    let byte = s / 360;
    assert(0 <= s < 92_160);
    assert(0 <= byte < 256);
    assert(0 <= byte / 16 < 16);
    assert(0 <= byte % 16 < 16);
    assert(0 <= s % 360 < 360);
}

/// UC-10. The lightness and chroma terms of a seed's score against a point
/// in the middle of the range, 255 and 255.
spec fn spec_middle_term(seed: u64) -> int {
    let p = spec_seed_point(seed);
    100 * ((255 - p.1) * (255 - p.1) + (255 - p.2) * (255 - p.2))
}

/// UC-10. In a palette within 0.03 in lightness and in chroma, every point
/// is in the middle of both ranges.
proof fn lemma_narrow_points(colours: Seq<Rgb>)
    requires
        colours.len() > 0,
        forall|i: int, j: int|
            0 <= i < colours.len() && 0 <= j < colours.len() ==> spec_lightness(
                #[trigger] colours[i],
            ) - spec_lightness(#[trigger] colours[j]) < 30_000,
        forall|i: int, j: int|
            0 <= i < colours.len() && 0 <= j < colours.len() ==> spec_chroma(#[trigger] colours[i])
                - spec_chroma(#[trigger] colours[j]) < 30_000,
    ensures
        forall|j: int|
            0 <= j < colours.len() ==> (#[trigger] spec_points(colours)[j]).1 == 255 && spec_points(
                colours,
            )[j].2 == 255,
{
    let ls = colours.map_values(|c: Rgb| spec_lightness(c));
    let cs = colours.map_values(|c: Rgb| spec_chroma(c));
    lemma_least_most_attained(ls);
    lemma_least_most_attained(cs);
    let la = choose|a: int| 0 <= a < ls.len() && spec_least(ls) == #[trigger] ls[a];
    let lb = choose|b: int| 0 <= b < ls.len() && spec_most(ls) == #[trigger] ls[b];
    let ca = choose|a: int| 0 <= a < cs.len() && spec_least(cs) == #[trigger] cs[a];
    let cb = choose|b: int| 0 <= b < cs.len() && spec_most(cs) == #[trigger] cs[b];
    assert(ls[la] == spec_lightness(colours[la]));
    assert(ls[lb] == spec_lightness(colours[lb]));
    assert(cs[ca] == spec_chroma(colours[ca]));
    assert(cs[cb] == spec_chroma(colours[cb]));
    assert(spec_most(ls) - spec_least(ls) < 30_000);
    assert(spec_most(cs) - spec_least(cs) < 30_000);
}

/// UC-9. The table grows from each whole degree to the next, up to 180.
proof fn lemma_chord_table_step(k: int)
    requires
        0 <= k < 180,
    ensures
        spec_chord_table(k) < spec_chord_table(k + 1),
{
    if k < 16 {
        reveal(spec_chord_table_0);
        reveal(spec_chord_table_1);
    } else if k < 32 {
        reveal(spec_chord_table_1);
        reveal(spec_chord_table_2);
    } else if k < 48 {
        reveal(spec_chord_table_2);
        reveal(spec_chord_table_3);
    } else if k < 64 {
        reveal(spec_chord_table_3);
        reveal(spec_chord_table_4);
    } else if k < 80 {
        reveal(spec_chord_table_4);
        reveal(spec_chord_table_5);
    } else if k < 96 {
        reveal(spec_chord_table_5);
        reveal(spec_chord_table_6);
    } else if k < 112 {
        reveal(spec_chord_table_6);
        reveal(spec_chord_table_7);
    } else if k < 128 {
        reveal(spec_chord_table_7);
        reveal(spec_chord_table_8);
    } else if k < 144 {
        reveal(spec_chord_table_8);
        reveal(spec_chord_table_9);
    } else if k < 160 {
        reveal(spec_chord_table_9);
        reveal(spec_chord_table_10);
    } else if k < 176 {
        reveal(spec_chord_table_10);
        reveal(spec_chord_table_11);
    } else {
        reveal(spec_chord_table_11);
    }
}

/// UC-9. From 180 degrees on, the table holds 4,161,600.
proof fn lemma_chord_table_top(k: int)
    requires
        180 <= k,
    ensures
        spec_chord_table(k) == 4_161_600,
{
    reveal(spec_chord_table_11);
}

/// UC-9. The table does not fall from one degree to a later one.
proof fn lemma_chord_table_le(i: int, j: int)
    requires
        0 <= i <= j <= 180,
    ensures
        spec_chord_table(i) <= spec_chord_table(j),
    decreases j - i,
{
    if i < j {
        lemma_chord_table_step(j - 1);
        lemma_chord_table_le(i, j - 1);
    }
}

/// UC-9. The chord's square grows strictly from 0 to 180 degrees.
proof fn lemma_chord_grows(near: int, far: int)
    requires
        0 <= near < far <= 18_000,
    ensures
        spec_chord(near) < spec_chord(far),
{
    let kn = near / 100;
    let fne = near % 100;
    let kf = far / 100;
    let ffa = far % 100;
    lemma_fundamental_div_mod(near, 100);
    lemma_fundamental_div_mod(far, 100);
    assert(0 <= fne < 100);
    assert(0 <= ffa < 100);
    assert(kn <= kf);
    assert(kn < 180);
    lemma_chord_table_step(kn);
    let dn = spec_chord_table(kn + 1) - spec_chord_table(kn);
    let df = spec_chord_table(kf + 1) - spec_chord_table(kf);
    if kf < 180 {
        lemma_chord_table_step(kf);
    } else {
        lemma_chord_table_top(kf);
        lemma_chord_table_top(kf + 1);
    }
    vstd::arithmetic::mul::lemma_mul_inequality(0, ffa, df);
    if kn == kf {
        assert(fne < ffa);
        vstd::arithmetic::mul::lemma_mul_strict_inequality(fne, ffa, dn);
    } else {
        vstd::arithmetic::mul::lemma_mul_inequality(fne, 99, dn);
        lemma_chord_table_le(kn + 1, kf);
    }
}

/// UC-9. Of two distances from 0 to 180 degrees, the nearer has the shorter
/// chord.
proof fn lemma_chord_order(a: int, b: int)
    requires
        0 <= a <= 18_000,
        0 <= b <= 18_000,
    ensures
        spec_chord(a) <= spec_chord(b) <==> a <= b,
        spec_chord(a) < spec_chord(b) <==> a < b,
{
    if a < b {
        lemma_chord_grows(a, b);
    } else if b < a {
        lemma_chord_grows(b, a);
    }
}

/// UC-9. Hues 42 degrees or more apart have a chord whose square is at
/// least the chord's at 42 degrees.
proof fn lemma_chord_from_42_degrees(d: int)
    requires
        d >= 4_200,
    ensures
        spec_chord(d) >= 53_446_400,
{
    reveal(spec_chord_table_2);
    lemma_chord_whole(4_200);
    assert(spec_chord(4_200) == 53_446_400);
    if d <= 18_000 {
        if d > 4_200 {
            lemma_chord_grows(4_200, d);
        }
    } else {
        let k = d / 100;
        lemma_fundamental_div_mod(d, 100);
        assert(k >= 180);
        lemma_chord_table_top(k);
        lemma_chord_table_top(k + 1);
        assert(spec_chord_table(k + 1) - spec_chord_table(k) == 0);
        vstd::arithmetic::mul::lemma_mul_by_zero_is_zero(d % 100);
    }
}

/// UC-9. A seed's colour among three points, from their scores.
proof fn lemma_nearest_of_three(seed: u64, points: Seq<(int, int, int)>, place: int)
    requires
        points.len() == 3,
        0 <= place < 3,
        spec_score(seed, points[place]) <= spec_score(seed, points[0]),
        spec_score(seed, points[place]) <= spec_score(seed, points[1]),
        spec_score(seed, points[place]) <= spec_score(seed, points[2]),
        place >= 1 ==> spec_score(seed, points[place]) < spec_score(seed, points[0]),
        place >= 2 ==> spec_score(seed, points[place]) < spec_score(seed, points[1]),
    ensures
        spec_nearest_point(seed, points, place),
{
    assert forall|j: int| 0 <= j < points.len() implies spec_score(seed, points[place])
        <= spec_score(seed, #[trigger] points[j]) by {
        if j != 0 && j != 1 {
            assert(j == 2);
        }
    }
    assert forall|j: int| 0 <= j < place implies spec_score(seed, points[place]) < spec_score(
        seed,
        #[trigger] points[j],
    ) by {
        if j != 0 {
            assert(j == 1);
        }
    }
}

/// UC-9. A seed's colour between two points, from their scores.
proof fn lemma_nearest_of_two(seed: u64, points: Seq<(int, int, int)>, place: int)
    requires
        points.len() == 2,
        0 <= place < 2,
        spec_score(seed, points[place]) <= spec_score(seed, points[0]),
        spec_score(seed, points[place]) <= spec_score(seed, points[1]),
        place == 1 ==> spec_score(seed, points[1]) < spec_score(seed, points[0]),
    ensures
        spec_nearest_point(seed, points, place),
{
    assert forall|j: int| 0 <= j < points.len() implies spec_score(seed, points[place])
        <= spec_score(seed, #[trigger] points[j]) by {
        if j != 0 {
            assert(j == 1);
        }
    }
}

/// UC-9, the worked examples of `lemma_uc9_cases` over its three points.
proof fn lemma_uc9_cases_three()
    ensures
        spec_nearest_point(0, spec_three_points(), 0),
        spec_nearest_point(92_159, spec_three_points(), 1),
        spec_nearest_point(120, spec_three_points(), 2),
        spec_nearest_point(42_840, spec_three_points(), 0),
        spec_nearest_point(48_960, spec_three_points(), 1),
        spec_nearest_point(86_400, spec_three_points(), 0),
        !spec_nearest_point(86_400, spec_three_points(), 1),
{
    let p = spec_three_points();
    assert(p[0] == (0int, 0int, 0int));
    assert(p[1] == (0int, 510int, 510int));
    assert(p[2] == (12_000int, 255int, 255int));
    reveal(spec_chord_table_0);
    reveal(spec_chord_table_7);
    crate::theme::lemma_uc4_the_hue_distance_is(0, 0);
    crate::theme::lemma_uc4_the_hue_distance_is(0, 12_000);
    crate::theme::lemma_uc4_the_hue_distance_is(35_900, 0);
    crate::theme::lemma_uc4_the_hue_distance_is(35_900, 12_000);
    crate::theme::lemma_uc4_the_hue_distance_is(12_000, 0);
    crate::theme::lemma_uc4_the_hue_distance_is(12_000, 12_000);
    assert(spec_seed_point(0) == (0int, 0int, 0int));
    assert(spec_seed_point(92_159) == (35_900int, 510int, 510int));
    assert(spec_seed_point(120) == (12_000int, 0int, 0int));
    assert(spec_seed_point(42_840) == (0int, 238int, 238int));
    assert(spec_seed_point(48_960) == (0int, 272int, 272int));
    assert(spec_seed_point(86_400) == (0int, 510int, 0int));
    lemma_chord_whole(0);
    lemma_chord_whole(100);
    lemma_chord_whole(12_000);
    lemma_chord_whole(12_100);
    assert(spec_chord(0) == 0);
    assert(spec_chord(100) == 31_700);
    assert(spec_chord(12_000) == 312_120_000);
    assert(spec_chord(12_100) == 315_249_100);
    lemma_score_of(0, 0, 0, 0, 0, 0, 0, 0);
    assert(spec_score(0, p[0]) == 0);
    lemma_score_of(0, 0, 510, 510, 0, 0, 0, 0);
    assert(spec_score(0, p[1]) == 52_020_000);
    lemma_score_of(0, 12000, 255, 255, 0, 0, 0, 12000);
    assert(spec_score(0, p[2]) == 325_125_000);
    lemma_nearest_of_three(0, p, 0);
    lemma_score_of(92_159, 0, 0, 0, 35900, 510, 510, 100);
    assert(spec_score(92_159, p[0]) == 52_051_700);
    lemma_score_of(92_159, 0, 510, 510, 35900, 510, 510, 100);
    assert(spec_score(92_159, p[1]) == 31_700);
    lemma_score_of(92_159, 12000, 255, 255, 35900, 510, 510, 12100);
    assert(spec_score(92_159, p[2]) == 328_254_100);
    lemma_nearest_of_three(92_159, p, 1);
    lemma_score_of(120, 0, 0, 0, 12000, 0, 0, 12000);
    assert(spec_score(120, p[0]) == 312_120_000);
    lemma_score_of(120, 0, 510, 510, 12000, 0, 0, 12000);
    assert(spec_score(120, p[1]) == 364_140_000);
    lemma_score_of(120, 12000, 255, 255, 12000, 0, 0, 0);
    assert(spec_score(120, p[2]) == 13_005_000);
    lemma_nearest_of_three(120, p, 2);
    lemma_score_of(42_840, 0, 0, 0, 0, 238, 238, 0);
    assert(spec_score(42_840, p[0]) == 11_328_800);
    lemma_score_of(42_840, 0, 510, 510, 0, 238, 238, 0);
    assert(spec_score(42_840, p[1]) == 14_796_800);
    lemma_score_of(42_840, 12000, 255, 255, 0, 238, 238, 12000);
    assert(spec_score(42_840, p[2]) == 312_177_800);
    lemma_nearest_of_three(42_840, p, 0);
    lemma_score_of(48_960, 0, 0, 0, 0, 272, 272, 0);
    assert(spec_score(48_960, p[0]) == 14_796_800);
    lemma_score_of(48_960, 0, 510, 510, 0, 272, 272, 0);
    assert(spec_score(48_960, p[1]) == 11_328_800);
    lemma_score_of(48_960, 12000, 255, 255, 0, 272, 272, 12000);
    assert(spec_score(48_960, p[2]) == 312_177_800);
    lemma_nearest_of_three(48_960, p, 1);
    lemma_score_of(86_400, 0, 0, 0, 0, 510, 0, 0);
    assert(spec_score(86_400, p[0]) == 26_010_000);
    lemma_score_of(86_400, 0, 510, 510, 0, 510, 0, 0);
    assert(spec_score(86_400, p[1]) == 26_010_000);
    lemma_score_of(86_400, 12000, 255, 255, 0, 510, 0, 12000);
    assert(spec_score(86_400, p[2]) == 325_125_000);
    lemma_nearest_of_three(86_400, p, 0);
}

/// UC-9, the worked examples of `lemma_uc9_cases` over two hues 30
/// degrees apart.
proof fn lemma_uc9_cases_two()
    ensures
        spec_nearest_point(15, seq![(0int, 255int, 255int), (3_000int, 255int, 255int)], 0),
        spec_nearest_point(16, seq![(0int, 255int, 255int), (3_000int, 255int, 255int)], 1),
        spec_nearest_point(14, seq![(0int, 255int, 255int), (3_000int, 255int, 255int)], 0),
{
    let p = seq![(0int, 255int, 255int), (3_000int, 255int, 255int)];
    assert(p[0] == (0int, 255int, 255int));
    assert(p[1] == (3_000int, 255int, 255int));
    reveal(spec_chord_table_0);
    reveal(spec_chord_table_1);
    crate::theme::lemma_uc4_the_hue_distance_is(1_500, 0);
    crate::theme::lemma_uc4_the_hue_distance_is(1_500, 3_000);
    crate::theme::lemma_uc4_the_hue_distance_is(1_600, 0);
    crate::theme::lemma_uc4_the_hue_distance_is(1_600, 3_000);
    crate::theme::lemma_uc4_the_hue_distance_is(1_400, 0);
    crate::theme::lemma_uc4_the_hue_distance_is(1_400, 3_000);
    assert(spec_seed_point(15) == (1_500int, 0int, 0int));
    assert(spec_seed_point(16) == (1_600int, 0int, 0int));
    assert(spec_seed_point(14) == (1_400int, 0int, 0int));
    lemma_chord_whole(1_400);
    lemma_chord_whole(1_500);
    lemma_chord_whole(1_600);
    assert(spec_chord(1_400) == 6_180_900);
    assert(spec_chord(1_500) == 7_090_200);
    assert(spec_chord(1_600) == 8_060_700);
    lemma_score_of(15, 0, 255, 255, 1500, 0, 0, 1500);
    assert(spec_score(15, p[0]) == 20_095_200);
    lemma_score_of(15, 3000, 255, 255, 1500, 0, 0, 1500);
    assert(spec_score(15, p[1]) == 20_095_200);
    lemma_nearest_of_two(15, p, 0);
    lemma_score_of(16, 0, 255, 255, 1600, 0, 0, 1600);
    assert(spec_score(16, p[0]) == 21_065_700);
    lemma_score_of(16, 3000, 255, 255, 1600, 0, 0, 1400);
    assert(spec_score(16, p[1]) == 19_185_900);
    lemma_nearest_of_two(16, p, 1);
    lemma_score_of(14, 0, 255, 255, 1400, 0, 0, 1400);
    assert(spec_score(14, p[0]) == 19_185_900);
    lemma_score_of(14, 3000, 255, 255, 1400, 0, 0, 1600);
    assert(spec_score(14, p[1]) == 21_065_700);
    lemma_nearest_of_two(14, p, 0);
}

/// UC-9. At a whole degree the chord is the table's entry.
proof fn lemma_chord_whole(d: int)
    requires
        0 <= d,
        d % 100 == 0,
    ensures
        spec_chord(d) == 100 * spec_chord_table(d / 100),
{
    vstd::arithmetic::mul::lemma_mul_by_zero_is_zero(
        spec_chord_table(d / 100 + 1) - spec_chord_table(d / 100),
    );
}

/// UC-9. A seed's score against a point, from the seed's point and the
/// hues' distance.
proof fn lemma_score_of(
    seed: u64,
    hue: int,
    lightness: int,
    chroma: int,
    h: int,
    l: int,
    c: int,
    d: int,
)
    requires
        spec_seed_point(seed) == (h, l, c),
        spec_hue_distance(h, hue) == d,
    ensures
        spec_score(seed, (hue, lightness, chroma)) == spec_chord(d) + 100 * ((lightness - l) * (
        lightness - l) + (chroma - c) * (chroma - c)),
{
}

} // verus!
