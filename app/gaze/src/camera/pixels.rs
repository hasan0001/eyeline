//! What cameras write, turned into a `Picture`.

use crate::Picture;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// How the bytes of a picture lie in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Brightness and colour in turn, the colour for two pixels side by side.
    Yuyv,
    Uyvy,
    /// All of the brightness, then the colour for four pixels each: blue and red in turn, or the other way round.
    Nv12,
    Nv21,
    /// The same with blue and red one after the other.
    I420,
    Yv12,
    /// Windows has it only the other way round.
    #[cfg_attr(windows, allow(dead_code))]
    Rgb,
    Bgr,
    /// With a fourth byte that says nothing.
    #[cfg_attr(windows, allow(dead_code))]
    Rgbx,
    Bgrx,
    /// Each picture is a JPEG, which says its size itself.
    Jpeg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub kind: Kind,
    pub width: usize,
    pub height: usize,
    /// So many bytes after the beginning of a row the next one begins. In a JPEG it means nothing.
    pub stride: usize,
    /// The last row comes first, as in a bitmap of Windows.
    pub is_bottom_up: bool,
}

impl Shape {
    /// None: there is less in it than a picture. That happens when a camera is pulled out or changes its size.
    pub fn read(&self, data: &[u8]) -> Option<Picture> {
        match self.kind {
            Kind::Jpeg => jpeg(data),
            Kind::Yuyv => self.rows(data, |&[one, blue, two, red]| pair(one, two, blue, red)),
            Kind::Uyvy => self.rows(data, |&[blue, one, red, two]| pair(one, two, blue, red)),
            Kind::Rgb => self.rows(data, |&six: &[u8; 6]| six),
            Kind::Bgr => self.rows(data, |&[b, g, r, c, h, s]| [r, g, b, s, h, c]),
            Kind::Rgbx => self.rows(data, |&[r, g, b, _, s, h, c, _]| [r, g, b, s, h, c]),
            Kind::Bgrx => self.rows(data, |&[b, g, r, _, c, h, s, _]| [r, g, b, s, h, c]),
            Kind::Nv12 | Kind::Nv21 | Kind::I420 | Kind::Yv12 => self.planes(data),
        }
    }

    /// Two pixels at a time, for that is how colour is shared. An odd column at the edge is left out.
    fn rows<const SIZE: usize>(&self, data: &[u8], two: impl Fn(&[u8; SIZE]) -> [u8; 6]) -> Option<Picture> {
        let pairs = self.width / 2;
        let mut rgb = vec![0; pairs * 6 * self.height];
        for (y, out) in rgb.chunks_exact_mut((pairs * 6).max(1)).enumerate() {
            let at = if self.is_bottom_up { self.height - 1 - y } else { y } * self.stride;
            let row = data.get(at..at + pairs * SIZE)?;
            for (out, bytes) in out.as_chunks_mut().0.iter_mut().zip(row.as_chunks().0) {
                *out = two(bytes);
            }
        }
        filled(pairs * 2, self.height, rgb)
    }

    fn planes(&self, data: &[u8]) -> Option<Picture> {
        let (pairs, colours) = (self.width / 2, self.stride * self.height);
        // Where the blue and the red of a row begin, how far it is to the next row, and to the next pair in it.
        let (blue, red, next, step) = match self.kind {
            Kind::Nv12 => (colours, colours + 1, self.stride, 2),
            Kind::Nv21 => (colours + 1, colours, self.stride, 2),
            kind => {
                let next = self.stride / 2;
                let second = colours + next * self.height.div_ceil(2);
                if kind == Kind::I420 { (colours, second, next, 1) } else { (second, colours, next, 1) }
            }
        };
        let part = |from: usize, long: usize| data.get(from..from + long);
        let mut rgb = vec![0; pairs * 6 * self.height];
        for (y, out) in rgb.chunks_exact_mut((pairs * 6).max(1)).enumerate() {
            let long = (pairs * step).saturating_sub(step - 1);
            let light = part(y * self.stride, pairs * 2)?.as_chunks().0;
            let blue = part(blue + y / 2 * next, long)?.iter().step_by(step);
            let red = part(red + y / 2 * next, long)?.iter().step_by(step);
            let out = out.as_chunks_mut().0.iter_mut();
            for (((out, &[one, two]), &blue), &red) in out.zip(light).zip(blue).zip(red) {
                *out = pair(one, two, blue, red);
            }
        }
        filled(pairs * 2, self.height, rgb)
    }
}

fn filled(width: usize, height: usize, rgb: Vec<u8>) -> Option<Picture> {
    (!rgb.is_empty()).then_some(Picture { width, height, rgb })
}

/// Two pixels that share their colour, by the numbers that webcams use (BT.601, brightness from 16 to 235).
#[inline(always)]
fn pair(first: u8, second: u8, blue: u8, red: u8) -> [u8; 6] {
    let (blue, red) = (i32::from(blue) - 128, i32::from(red) - 128);
    let one = |light: u8| {
        let light = 298 * (i32::from(light) - 16) + 128;
        [light + 409 * red, light - 100 * blue - 208 * red, light + 516 * blue]
            .map(|sum| (sum >> 8).clamp(0, 255) as u8)
    };
    let ([a, b, c], [d, e, f]) = (one(first), one(second));
    [a, b, c, d, e, f]
}

/// No camera is larger. A broken picture may say so.
const LARGEST: usize = 8192;

fn jpeg(data: &[u8]) -> Option<Picture> {
    let rest = data.strip_prefix(&[0xff, 0xd8])?;
    // Many webcams leave out the tables that every JPEG needs, because they are always the same. With this mark, which such
    // pictures carry in a film, the decoder takes the usual ones where some are missing.
    let mut whole = Vec::with_capacity(data.len() + 9);
    whole.extend_from_slice(b"\xff\xd8\xff\xe0\0\x07AVI1\0");
    whole.extend_from_slice(rest);
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(LARGEST)
        .set_max_height(LARGEST);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(&whole), options);
    let rgb = decoder.decode().ok()?;
    let (width, height) = decoder.dimensions()?;
    (rgb.len() == width * height * 3).then(|| filled(width, height, rgb))?
}
