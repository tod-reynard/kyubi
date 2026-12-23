// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether a look-alike Matrix ID takes its original's identity colour
//! more often than chance (D123). Random user IDs are drawn, each with an
//! edit an impersonator would make (`m` to `rn`, `l` to `1`, `o` to `0`,
//! `w` to `vv`, a changed or an added top-level domain, an extra hyphen),
//! and each pair's colours are read through the colour seed
//! (`kyubi_matrix::account::avatars::seed`) and the core's rule
//! (`identity_colour`, UC-7 to UC-11) over each built-in palette, grown and
//! not.
//!
//! A seed that leaks how alike two IDs are puts a look-alike on its
//! original's colour, or on one beside it, more often than two unrelated
//! IDs land there. The chance of that is not one in the palette's size:
//! the rule gives the colours unequal shares of the seeds, so two
//! unrelated IDs share a colour with chance `Σ p²` over the shares `p`,
//! which every seed below 92,160 gives exactly. A colour's neighbours are
//! its [`NEIGHBOURS`] nearest in Oklab, and an ID lands on a neighbour of
//! another's colour with chance `Σ p_i Σ_{j near i} p_j`. Each count must
//! lie within Chernoff's two-sided bound around its chance, which a seed
//! that acts as a random function fails with probability below `e^-20.7`,
//! about one in a billion, per check. The draws are seeded, so the test
//! gives the same answer on every run.

use kyubi_core::appearance::ThemeMode;
use kyubi_core::identity::identity_colour;
use kyubi_core::rich_text::Rgb;
use kyubi_matrix::account::avatars::seed;

use super::{Look, Tokens};

/// How many seeds there are: 360 hues times a byte (UC-7).
const SEEDS: u32 = 92_160;
/// The pairs drawn for each edit and palette.
const PAIRS: u32 = 20_000;
/// `L` in the bound: each check fails by chance with probability below
/// `e^-L`.
const LN_ODDS: f64 = 20.7;
/// How many of a colour's nearest colours count as its neighbours.
const NEIGHBOURS: usize = 2;
/// The characters of a generated localpart.
const LOCAL: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789._-";
/// The top-level domains of a generated server name.
const TLDS: [&str; 7] = ["org", "com", "net", "io", "dev", "chat", "im"];

/// `SplitMix64`: a small, seeded source of draws.
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A draw below `n`, which is above 0.
    fn below(&mut self, n: usize) -> usize {
        let n = u64::try_from(n).expect("a small bound");
        usize::try_from(self.next() % n).expect("below a small bound")
    }
}

/// A user ID in its parts: `@local:host.tld`.
struct Id {
    local: String,
    host: String,
    tld: String,
}

impl Id {
    /// A random user ID: a localpart of 3 to 12 of [`LOCAL`]'s characters
    /// on a server of 3 to 10 letters under one of [`TLDS`].
    fn random(d: &mut Draw) -> Self {
        let length = 3 + d.below(10);
        let local = (0..length)
            .map(|_| char::from(LOCAL[d.below(LOCAL.len())]))
            .collect();
        let length = 3 + d.below(8);
        let host = (0..length)
            .map(|_| char::from(b'a' + u8::try_from(d.below(26)).expect("a letter")))
            .collect();
        let tld = TLDS[d.below(TLDS.len())].to_owned();
        Self { local, host, tld }
    }

    fn text(&self) -> String {
        format!("@{}:{}.{}", self.local, self.host, self.tld)
    }
}

/// An edit that makes a look-alike of an ID.
#[derive(Clone, Copy, Debug)]
enum Edit {
    MToRn,
    LToOne,
    OToZero,
    WToVv,
    TldChanged,
    TldAdded,
    Hyphen,
}

const EDITS: [Edit; 7] = [
    Edit::MToRn,
    Edit::LToOne,
    Edit::OToZero,
    Edit::WToVv,
    Edit::TldChanged,
    Edit::TldAdded,
    Edit::Hyphen,
];

/// `id` with `from` in its localpart, put in at a random place where it
/// has none, and the look-alike with its first `from` written as `to`.
fn swap(mut id: Id, d: &mut Draw, from: char, to: &str) -> (String, String) {
    if !id.local.contains(from) {
        // The localpart is ASCII, so every place is a character boundary.
        let at = d.below(id.local.len() + 1);
        id.local.insert(at, from);
    }
    let original = id.text();
    id.local = id.local.replacen(from, to, 1);
    (original, id.text())
}

/// A random ID that has what `edit` changes, and its look-alike.
fn pair(edit: Edit, d: &mut Draw) -> (String, String) {
    let mut id = Id::random(d);
    match edit {
        Edit::MToRn => swap(id, d, 'm', "rn"),
        Edit::LToOne => swap(id, d, 'l', "1"),
        Edit::OToZero => swap(id, d, 'o', "0"),
        Edit::WToVv => swap(id, d, 'w', "vv"),
        Edit::TldChanged => {
            let original = id.text();
            let others: Vec<&str> = TLDS.into_iter().filter(|t| *t != id.tld).collect();
            id.tld = others[d.below(others.len())].to_owned();
            (original, id.text())
        }
        Edit::TldAdded => {
            let original = id.text();
            id.tld = format!("{}.{}", id.tld, TLDS[d.below(TLDS.len())]);
            (original, id.text())
        }
        Edit::Hyphen => {
            let original = id.text();
            if d.below(2) == 0 {
                let at = d.below(id.local.len() + 1);
                id.local.insert(at, '-');
            } else {
                // Inside the label, where a server name may have one.
                let at = 1 + d.below(id.host.len() - 1);
                id.host.insert(at, '-');
            }
            (original, id.text())
        }
    }
}

/// A colour's Oklab point.
fn oklab(c: Rgb) -> [f64; 3] {
    let linear = |v: u8| {
        let v = f64::from(v) / 255.;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let (red, green, blue) = (linear(c.red), linear(c.green), linear(c.blue));
    let long = (0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue).cbrt();
    let medium = (0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue).cbrt();
    let short = (0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue).cbrt();
    [
        0.210_454_255_3 * long + 0.793_617_785 * medium - 0.004_072_046_8 * short,
        1.977_998_495_1 * long - 2.428_592_205 * medium + 0.450_593_709_9 * short,
        0.025_904_037_1 * long + 0.782_771_766_2 * medium - 0.808_675_766 * short,
    ]
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

/// What chance gives over one palette.
struct Chances {
    /// Each seed's colour.
    colour: Vec<usize>,
    /// Each colour's nearest colours.
    neighbours: Vec<Vec<usize>>,
    /// The chance that two unrelated IDs share a colour.
    same: f64,
    /// The chance that an ID lands on a neighbour of an unrelated ID's
    /// colour.
    near: f64,
}

impl Chances {
    fn of(t: &Tokens) -> Self {
        let palette = &t.identity.palette;
        let points: Vec<[f64; 3]> = palette.colours().iter().copied().map(oklab).collect();
        let colour: Vec<usize> = (0..SEEDS)
            .map(|s| identity_colour(u64::from(s), palette).expect("a palette's colour"))
            .collect();
        let mut count = vec![0_u32; points.len()];
        for &c in &colour {
            count[c] += 1;
        }
        let share: Vec<f64> = count
            .iter()
            .map(|&n| f64::from(n) / f64::from(SEEDS))
            .collect();
        let neighbours: Vec<Vec<usize>> = points
            .iter()
            .enumerate()
            .map(|(i, &at)| {
                let mut others: Vec<usize> = (0..points.len()).filter(|&j| j != i).collect();
                others.sort_by(|&one, &other| {
                    distance(at, points[one]).total_cmp(&distance(at, points[other]))
                });
                others.truncate(NEIGHBOURS);
                others
            })
            .collect();
        let same = share.iter().map(|p| p * p).sum();
        let near = share
            .iter()
            .zip(&neighbours)
            .map(|(p, near)| p * near.iter().map(|&j| share[j]).sum::<f64>())
            .sum();
        Self {
            colour,
            neighbours,
            same,
            near,
        }
    }

    /// The colour `id` takes.
    fn colour_of(&self, id: &str) -> usize {
        let at = usize::try_from(seed(id)).expect("a seed below 92,160");
        *self.colour.get(at).expect("a seed below 92,160")
    }
}

/// The fewest and the most hits of `pairs` draws, each a hit with chance
/// `p`, that Chernoff's bounds admit: `P(X >= (1 + d) mu) <= exp(-d^2 mu /
/// (2 + d))` and `P(X <= (1 - d) mu) <= exp(-d^2 mu / 2)`, each set to
/// `e^-LN_ODDS`.
fn admitted(pairs: u32, p: f64) -> (f64, f64) {
    let mu = f64::from(pairs) * p;
    let up = (LN_ODDS + (LN_ODDS * LN_ODDS + 8. * LN_ODDS * mu).sqrt()) / (2. * mu);
    let down = (2. * LN_ODDS / mu).sqrt();
    (mu * (1. - down), mu * (1. + up))
}

/// D123: a look-alike of a random user ID lands on its original's colour,
/// and on a colour beside it, as often as an unrelated ID would, within a
/// sound bound, for every edit and every built-in palette, grown or not.
#[test]
fn look_alike_ids_share_a_colour_only_by_chance() {
    let mut draw = Draw(0x6B79_7562_6921_0121);
    let looks = [ThemeMode::Light, ThemeMode::Dark].map(|mode| {
        [false, true].map(|high_contrast| Look {
            mode,
            high_contrast,
        })
    });
    for look in looks.into_iter().flatten() {
        for grown in [false, true] {
            let chances = Chances::of(&Tokens::with_expansion(look, grown));
            for edit in EDITS {
                let (mut same, mut near) = (0_u32, 0_u32);
                for _ in 0..PAIRS {
                    let (original, alike) = pair(edit, &mut draw);
                    let (was, now) = (chances.colour_of(&original), chances.colour_of(&alike));
                    same += u32::from(was == now);
                    near += u32::from(chances.neighbours[was].contains(&now));
                }
                for (what, hits, p) in [
                    ("its original's colour", same, chances.same),
                    ("a neighbour of it", near, chances.near),
                ] {
                    let (least, most) = admitted(PAIRS, p);
                    let hits = f64::from(hits);
                    assert!(
                        (least..=most).contains(&hits),
                        "{look:?}, grown {grown}, {edit:?}: {hits} of {PAIRS} land on {what}, \
                         where chance admits {least:.0} to {most:.0}"
                    );
                }
            }
        }
    }
}
