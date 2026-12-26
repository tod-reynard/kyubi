// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pictures of a phone that was held upright: a video says by how many
//! quarter turns its pictures are to be shown.

use kyubi_player::wire::Size;

/// The size `size` has after `turns` quarter turns.
pub(crate) const fn turned_size(size: Size, turns: u8) -> Size {
    if turns % 2 == 1 {
        Size {
            width: size.height,
            height: size.width,
        }
    } else {
        size
    }
}

/// The pixels of `rows`, four bytes each and `stride` bytes from row to row,
/// turned clockwise by `turns` quarter turns, without gaps between rows, into
/// `out`.
pub(crate) fn turned(rows: &[u8], stride: usize, size: Size, turns: u8, out: &mut Vec<u8>) {
    let (width, height) = (size.width as usize, size.height as usize);
    out.clear();
    let row = |y: usize| rows.get(y * stride..).and_then(|row| row.get(..width * 4));
    if turns.is_multiple_of(4) {
        for y in 0..height {
            out.extend_from_slice(row(y).unwrap_or_default());
        }
        return;
    }
    out.resize(width * height * 4, 0);
    let to = turned_size(size, turns);
    let to_row = to.width as usize;
    for y in 0..height {
        let pixels = row(y).unwrap_or_default().as_chunks::<4>().0;
        for (x, pixel) in pixels.iter().enumerate() {
            let (to_x, to_y) = match turns % 4 {
                1 => (height - 1 - y, x),
                2 => (width - 1 - x, height - 1 - y),
                _ => (y, width - 1 - x),
            };
            let at = (to_y * to_row + to_x) * 4;
            if let Some(place) = out.get_mut(at..at + 4) {
                place.copy_from_slice(pixel);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use kyubi_player::wire::Size;

    use super::{turned, turned_size};

    /// Three wide and two high, with a gap after each row:
    /// 1 2 3
    /// 4 5 6
    #[test]
    fn a_picture_is_turned_clockwise() {
        let size = Size {
            width: 3,
            height: 2,
        };
        let rows: Vec<u8> = [1, 2, 3, 99, 4, 5, 6]
            .iter()
            .flat_map(|&pixel| [pixel; 4])
            .collect();
        for (turns, wide, wanted) in [
            (0, 3, [1, 2, 3, 4, 5, 6]),
            (1, 2, [4, 1, 5, 2, 6, 3]),
            (2, 3, [6, 5, 4, 3, 2, 1]),
            (3, 2, [3, 6, 2, 5, 1, 4]),
        ] {
            let mut out = vec![7; 3];
            turned(&rows, 16, size, turns, &mut out);
            let pixels: Vec<u8> = out.as_chunks::<4>().0.iter().map(|p| p[0]).collect();
            assert_eq!(pixels, wanted, "{turns} turns");
            assert_eq!(turned_size(size, turns).width, wide);
        }
    }
}
