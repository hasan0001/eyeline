//! Colours the way video has them, for computers whose graphics card does not do that.

/// Turn a picture with even sides from RGBA into NV12: how bright each pixel is, and then for each square of four their
/// colour. The numbers are those of BT.709 in the narrow range, as every player takes them for this size.
pub fn from_rgba(rgba: &[u8], (w, h): (u32, u32), out: &mut Vec<u8>) {
    let (w, h) = (w as usize, h as usize);
    out.resize(w * h * 3 / 2, 0);
    let (bright, colour) = out.split_at_mut(w * h);
    let rows = rgba.chunks_exact(w * 8).zip(bright.chunks_exact_mut(w * 2)).zip(colour.chunks_exact_mut(w));
    for ((from, bright), colour) in rows {
        let (upper, lower) = from.split_at(w * 4);
        let (upper, lower) = (upper.as_chunks::<4>().0, lower.as_chunks::<4>().0);
        for (to, from) in bright.iter_mut().zip(upper.iter().chain(lower)) {
            let [r, g, b, _] = from.map(i32::from);
            *to = (16 + ((11966 * r + 40254 * g + 4064 * b + 32768) >> 16)) as u8;
        }
        let squares = upper.as_chunks::<2>().0.iter().zip(lower.as_chunks::<2>().0);
        for (to, (above, below)) in colour.as_chunks_mut::<2>().0.iter_mut().zip(squares) {
            let sum = |i: usize| {
                i32::from(above[0][i]) + i32::from(above[1][i]) + i32::from(below[0][i]) + i32::from(below[1][i])
            };
            let (r, g, b) = (sum(0), sum(1), sum(2));
            // The sums are four times as large, so two places more go away.
            let u = 128 + ((-6596 * r - 22189 * g + 28784 * b + 131_072) >> 18);
            let v = 128 + ((28784 * r - 26145 * g - 2639 * b + 131_072) >> 18);
            *to = [u as u8, v as u8];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The brightness and the colour of a picture that has only this one.
    fn plain(pixel: [u8; 3]) -> [u8; 3] {
        let rgba: Vec<u8> = (0..4 * 2).flat_map(|_| [pixel[0], pixel[1], pixel[2], 255]).collect();
        let mut out = Vec::new();
        from_rgba(&rgba, (4, 2), &mut out);
        assert_eq!(out.len(), 12);
        assert!(out[..8].iter().all(|y| *y == out[0]) && out[8..10] == out[10..12]);
        [out[0], out[8], out[9]]
    }

    #[test]
    fn colours_are_those_that_a_player_expects() {
        // From the tables of BT.709.
        for (rgb, yuv) in [
            ([0, 0, 0], [16, 128, 128]),
            ([255, 255, 255], [235, 128, 128]),
            ([255, 0, 0], [63, 102, 240]),
            ([0, 255, 0], [173, 42, 26]),
            ([0, 0, 255], [32, 240, 118]),
        ] {
            let got = plain(rgb);
            assert!(got.iter().zip(yuv).all(|(a, b)| a.abs_diff(b) <= 1), "{rgb:?} became {got:?} and not {yuv:?}");
        }
    }

    #[test]
    fn every_pixel_keeps_its_brightness_and_four_share_their_colour() {
        let black = [0u8, 0, 0, 255];
        let white = [255u8; 4];
        let mut out = Vec::new();
        from_rgba(&[white, black, black, black, black, black, black, white].concat(), (4, 2), &mut out);
        assert_eq!(out, [235, 16, 16, 16, 16, 16, 16, 235, 128, 128, 128, 128]);
    }
}
