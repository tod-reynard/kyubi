// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Identity colours (D116, D117): which colour of a theme's identity
//! palette a seed gets, the focused tab group's frame, and what an element
//! that names an account, a room or a space is drawn in.
//!
//! Component 42 of [verification.md](../../../docs/verification.md),
//! properties UC-7 to UC-13, which widen UC-1 to UC-6 of
//! [`crate::theme::user_colour`]. [`identity_colour`] picks from a
//! [`Palette`], the theme's anchors grown by
//! [`crate::palette::expand_palette`] (component 47). From a grown palette it
//! picks the colour whose point is nearest to the seed's: a seed is a hue and
//! levels of relative lightness and chroma, and a colour's point its hue
//! (UC-3) and its Oklab lightness and chroma relative to the palette's range.
//! A palette that did not grow gives what `user_colour` gives, as does a
//! grown one of one lightness and one chroma. [`focus_frame`] is UC-12 and
//! [`element_paint`] UC-13. Nothing is floating point.
#[cfg(verus_only)]
use crate::palette::{spec_chroma, spec_lightness};
use crate::rich_text::Rgb;
#[cfg(verus_only)]
use crate::theme::{spec_hue, spec_hue_distance, spec_seed_hue, spec_user_colour};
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
        // A stub (D71): the verus-prover writes the body. It places no
        // colour, which the type invariant refuses for any colour.
        let _ = anchors;
        Palette { colours, points: Vec::new(), grown: false }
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
/// (`lemma_uc7_the_seed_counts_by_its_remainder`). A seed is derived from an
/// identifier and treated as one: never in a log, a snapshot, an accessible
/// label or a `Debug`. Its 92,160 values over an unkeyed hash pick an ID out
/// of a known list of about a thousand with about one false match in a
/// hundred.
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
    // A stub (D71): the verus-prover writes the body. It gives no colour,
    // which the contract refuses for any palette with a colour.
    let _ = (seed, &palette.points, palette.grown);
    None
}

/// `appearance.focus_border`: what marks the focused tab group while the
/// centre is split (D117).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FocusBorder {
    /// The identity colour of the room its active tab shows.
    Room,
    /// The theme's `accent`.
    Accent,
    /// A neutral border.
    Neutral,
}

/// The frame a tab group is drawn with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// No frame.
    Clear,
    /// The theme's `accent`.
    Accent,
    /// The neutral border.
    Neutral,
    /// The identity colour of this seed.
    Identity(u64),
}

/// Decides the frame of a tab group (D117): `in_centre` says whether it is
/// in the centre, `centre_groups` how many tab groups the centre has,
/// `focused` whether it is the focused one, `border` the setting
/// `appearance.focus_border`, and `room` the seed of the room its active
/// tab shows, none when the tab shows no room.
///
/// - UC-12: only the focused group of a split centre has a frame: the
///   accent or the neutral border as the setting says, or, by default, the
///   colour of the room its active tab shows, and the accent where it shows
///   none. A lone centre group and a group in a dock have no frame, as the
///   shell draws it today; the proposed focus rules of ui-and-keyboard.md
///   frame the focused group always, which is open (Q396 (d)).
pub fn focus_frame(
    in_centre: bool,
    centre_groups: usize,
    focused: bool,
    border: FocusBorder,
    room: Option<u64>,
) -> (frame: Frame)
    ensures
// UC-12. A frame exactly for the focused group of a split centre.

        frame is Clear <==> !(in_centre && centre_groups >= 2 && focused),
        // UC-12. Which frame it is.
        in_centre && centre_groups >= 2 && focused && border is Accent ==> frame is Accent,
        in_centre && centre_groups >= 2 && focused && border is Neutral ==> frame is Neutral,
        in_centre && centre_groups >= 2 && focused && border is Room && room is None
            ==> frame is Accent,
        in_centre && centre_groups >= 2 && focused && border is Room ==> (room matches Some(seed)
            ==> frame == Frame::Identity(seed)),
{
    // A stub (D71): the verus-prover writes the body. It frames nothing,
    // which the contract refuses for the focused group of a split centre.
    let _ = (in_centre, centre_groups, focused, border, room);
    Frame::Clear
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
    // A stub (D71): the verus-prover writes the body. It always gives the
    // theme's colour, which the contract refuses with the switch on.
    let _ = (on, seed);
    Paint::Theme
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
}

/// UC-9. The farther apart two hues, the longer their chord: the chord's
/// square grows strictly from 0 to 180 degrees.
pub proof fn lemma_uc9_the_chord_grows(near: int, far: int)
    requires
        0 <= near < far <= 18_000,
    ensures
        spec_chord(near) < spec_chord(far),
{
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
}

/// The colours of `lemma_uc10_an_unexpanded_palette_in_values`.
pub closed spec fn spec_red_and_olive() -> Seq<Rgb> {
    seq![Rgb { red: 255, green: 0, blue: 0 }, Rgb { red: 128, green: 112, blue: 64 }]
}

} // verus!
