//! A picture that is drawn in points, on a screen of any fineness.

use crate::look::fade;
use crate::place::Rect;
use crate::text::{self, Laid};
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint,
    Shader, Stroke, Transform,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Canvas {
    pub picture: Pixmap,
    /// How many pixels a point has.
    dots: f64,
}

impl Canvas {
    pub fn new((width, height): (f64, f64), dots: f64) -> Canvas {
        let side = |points: f64| (points * dots).round().clamp(1.0, 8000.0) as u32;
        let picture = Pixmap::new(side(width), side(height)).expect("a side is never zero nor too large");
        Canvas { picture, dots }
    }

    pub fn dots(&self) -> f64 {
        self.dots
    }

    fn scale(&self) -> Transform {
        Transform::from_scale(self.dots as f32, self.dots as f32)
    }

    /// All of it in this colour, whatever was there.
    pub fn wash(&mut self, colour: Color) {
        self.picture.fill(colour);
    }

    pub fn fill(&mut self, path: &Path, colour: Color) {
        self.fill_with(path, Shader::SolidColor(colour));
    }

    pub fn fill_with(&mut self, path: &Path, shader: Shader) {
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        self.picture.fill_path(path, &paint, FillRule::Winding, self.scale(), None);
    }

    /// Only what lies in `clip` too.
    pub fn fill_within(&mut self, path: &Path, colour: Color, clip: &Path) {
        let Some(mut mask) = Mask::new(self.picture.width(), self.picture.height()) else { return };
        mask.fill_path(clip, FillRule::Winding, true, self.scale());
        let paint = Paint { shader: Shader::SolidColor(colour), anti_alias: true, ..Paint::default() };
        self.picture.fill_path(path, &paint, FillRule::Winding, self.scale(), Some(&mask));
    }

    /// A line with round ends.
    pub fn line(&mut self, path: &Path, width: f64, colour: Color) {
        let paint = Paint { shader: Shader::SolidColor(colour), anti_alias: true, ..Paint::default() };
        let stroke =
            Stroke { width: width as f32, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        self.picture.stroke_path(path, &paint, &stroke, self.scale(), None);
    }

    /// The shadow of `path`, `down` points below it.
    pub fn shadow(&mut self, path: &Path, blur: f64, down: f64, strength: f32) {
        let mut shadow = Canvas { picture: self.picture.clone(), dots: self.dots };
        shadow.picture.fill(Color::TRANSPARENT);
        shadow.fill(path, Color::BLACK);
        let (width, height) = (shadow.picture.width() as usize, shadow.picture.height() as usize);
        let mut cover: Vec<f32> = shadow.picture.pixels().iter().map(|pixel| f32::from(pixel.alpha())).collect();
        for reach in boxes(blur * self.dots) {
            soften(&mut cover, width, height, reach);
        }
        for (pixel, cover) in shadow.picture.pixels_mut().iter_mut().zip(cover) {
            let colour = Color::from_rgba8(0, 0, 0, cover.round() as u8);
            *pixel = colour.premultiply().to_color_u8();
        }
        let paint = PixmapPaint { opacity: strength, ..PixmapPaint::default() };
        let down = Transform::from_translate(0.0, (down * self.dots) as f32);
        self.picture.draw_pixmap(0, 0, shadow.picture.as_ref(), &paint, down, None);
    }

    /// Takes everything out of this shape.
    pub fn cut(&mut self, path: &Path) {
        let shader = Shader::SolidColor(Color::BLACK);
        let paint = Paint { shader, blend_mode: BlendMode::DestinationOut, anti_alias: true, ..Paint::default() };
        self.picture.fill_path(path, &paint, FillRule::Winding, self.scale(), None);
    }

    pub fn round(&mut self, rect: Rect, radius: f64, colour: Color) {
        self.fill(&round(rect, radius), colour);
    }

    /// A line of one point along the inner side of the edge.
    pub fn edge(&mut self, rect: Rect, radius: f64, colour: Color) {
        self.line(&round(rect.grown(-0.5), radius - 0.5), 1.0, colour);
    }

    pub fn circle(&mut self, (x, y): (f64, f64), radius: f64, colour: Color) {
        self.fill(&circle((x, y), radius), colour);
    }

    /// Words with their top left at this place.
    pub fn words(&mut self, laid: &Laid, (x, y): (f64, f64), colour: Color) {
        text::draw(laid, &mut self.picture, (x * self.dots, y * self.dots), self.dots, colour);
    }

    /// Words of one line in the middle of `rect`.
    pub fn label(&mut self, laid: &Laid, rect: Rect, colour: Color) {
        let (x, y) = rect.middle();
        self.words(laid, (x - laid.width / 2.0, y - laid.height / 2.0), colour);
    }

    /// Draws into a part of the picture only. There, the top left of `rect` is 0, 0.
    pub fn inside(&mut self, rect: Rect, draw: impl FnOnce(&mut Canvas)) {
        let mut part = Canvas::new((rect.width, rect.height), self.dots);
        draw(&mut part);
        self.put(&part, (rect.x, rect.y));
    }

    /// Puts another picture onto this one.
    pub fn put(&mut self, other: &Canvas, (x, y): (f64, f64)) {
        self.put_faded(other, (x, y), 1.0);
    }

    pub fn put_faded(&mut self, other: &Canvas, (x, y): (f64, f64), opacity: f32) {
        let paint = PixmapPaint { opacity, ..PixmapPaint::default() };
        let place = ((x * self.dots).round() as i32, (y * self.dots).round() as i32);
        self.picture.draw_pixmap(place.0, place.1, other.picture.as_ref(), &paint, Transform::identity(), None);
    }

    /// Puts one that is finer than this one onto it.
    pub fn put_shrunk(&mut self, other: &Canvas, (x, y): (f64, f64)) {
        let part = (self.dots / other.dots) as f32;
        let place = Transform::from_row(part, 0.0, 0.0, part, (x * self.dots) as f32, (y * self.dots) as f32);
        let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
        self.picture.draw_pixmap(0, 0, other.picture.as_ref(), &paint, place, None);
    }

    /// Puts another one of the same size onto this one, with only so much of its height, towards the middle.
    pub fn put_squeezed(&mut self, other: &Canvas, part: f64) {
        if part >= 1.0 {
            return self.put(other, (0.0, 0.0));
        }
        let down = (1.0 - part) * f64::from(self.picture.height()) / 2.0;
        let squeeze = Transform::from_row(1.0, 0.0, 0.0, part as f32, 0.0, down as f32);
        let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
        self.picture.draw_pixmap(0, 0, other.picture.as_ref(), &paint, squeeze, None);
    }

    /// The part in which anything has been drawn.
    pub fn ink(&self) -> Option<Rect> {
        let width = self.picture.width() as usize;
        let mut found: Option<(usize, usize, usize, usize)> = None;
        for (at, _) in self.picture.pixels().iter().enumerate().filter(|(_, pixel)| pixel.alpha() > 40) {
            let (x, y) = (at % width, at / width);
            let (left, top, right, bottom) = found.unwrap_or((x, y, x, y));
            found = Some((left.min(x), top.min(y), right.max(x), bottom.max(y)));
        }
        let point = |pixels: usize| pixels as f64 / self.dots;
        found.map(|(left, top, right, bottom)| {
            Rect::new(point(left), point(top), point(right + 1 - left), point(bottom + 1 - top))
        })
    }

    /// Leaves only so much of all that is there.
    pub fn weaken(&mut self, part: f32) {
        let paint = Paint {
            shader: Shader::SolidColor(fade(Color::BLACK, part)),
            blend_mode: BlendMode::DestinationIn,
            ..Paint::default()
        };
        let (width, height) = (self.picture.width() as f32, self.picture.height() as f32);
        if let Some(all) = tiny_skia::Rect::from_xywh(0.0, 0.0, width, height) {
            self.picture.fill_rect(all, &paint, Transform::identity(), None);
        }
    }
}

pub fn path(build: impl FnOnce(&mut PathBuilder)) -> Path {
    let mut builder = PathBuilder::new();
    build(&mut builder);
    builder.finish().unwrap_or_else(|| PathBuilder::from_circle(0.0, 0.0, 0.01).expect("a circle"))
}

pub fn circle((x, y): (f64, f64), radius: f64) -> Path {
    path(|path| path.push_circle(x as f32, y as f32, radius as f32))
}

pub fn round(rect: Rect, radius: f64) -> Path {
    // How far the handles of a curve reach that looks like a quarter of a circle.
    const HANDLE: f32 = 0.552_285;
    let (left, top, right, bottom) = (rect.x as f32, rect.y as f32, rect.right() as f32, rect.bottom() as f32);
    let r = radius.min(rect.width / 2.0).min(rect.height / 2.0).max(0.0) as f32;
    let h = r * (1.0 - HANDLE);
    path(|path| {
        path.move_to(left + r, top);
        path.line_to(right - r, top);
        path.cubic_to(right - h, top, right, top + h, right, top + r);
        path.line_to(right, bottom - r);
        path.cubic_to(right, bottom - h, right - h, bottom, right - r, bottom);
        path.line_to(left + r, bottom);
        path.cubic_to(left + h, bottom, left, bottom - h, left, bottom - r);
        path.line_to(left, top + r);
        path.cubic_to(left, top + h, left + h, top, left + r, top);
        path.close();
    })
}

/// Three averages in a row look like the soft edge of a real shadow. This is how far each of them reaches.
fn boxes(sigma: f64) -> [usize; 3] {
    let ideal = (12.0 * sigma * sigma / 3.0 + 1.0).sqrt();
    let mut lower = ideal.floor() as i64;
    if lower % 2 == 0 {
        lower -= 1;
    }
    let lower = lower.max(1);
    let wide = lower as f64;
    let small = ((12.0 * sigma * sigma - 3.0 * wide * wide - 12.0 * wide - 9.0) / (-4.0 * wide - 4.0)).round() as i64;
    [0, 1, 2].map(|i| ((if i < small { lower } else { lower + 2 } - 1) / 2) as usize)
}

fn soften(cover: &mut [f32], width: usize, height: usize, reach: usize) {
    if reach == 0 {
        return;
    }
    let mut next = vec![0.0; cover.len()];
    let run = |from: &[f32], to: &mut [f32], start: usize, step: usize, count: usize| {
        let share = 1.0 / (2 * reach + 1) as f32;
        let mut sum: f32 = (0..reach.min(count)).map(|i| from[start + i * step]).sum();
        for i in 0..count {
            if i + reach < count {
                sum += from[start + (i + reach) * step];
            }
            if i > reach {
                sum -= from[start + (i - reach - 1) * step];
            }
            to[start + i * step] = sum.max(0.0) * share;
        }
    };
    for row in 0..height {
        run(cover, &mut next, row * width, 1, width);
    }
    for column in 0..width {
        run(&next, cover, column, width, height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shadow_is_soft_and_loses_nothing() {
        let mut canvas = Canvas::new((60.0, 60.0), 1.0);
        canvas.shadow(&round(Rect::new(20.0, 20.0, 20.0, 20.0), 2.0), 4.0, 0.0, 1.0);
        let at = |x, y| canvas.picture.pixel(x, y).map_or(0, |pixel| pixel.alpha());
        assert!(at(30, 30) > 200 && at(20, 30) > 90 && at(20, 30) < 160 && at(8, 30) < 10);
        let sum: u32 = canvas.picture.pixels().iter().map(|pixel| u32::from(pixel.alpha())).sum();
        assert!((sum as f64 / (396.0 * 255.0) - 1.0).abs() < 0.05, "{sum}");
    }

    #[test]
    fn what_is_drawn_inside_stays_inside() {
        let mut canvas = Canvas::new((40.0, 40.0), 2.0);
        canvas.inside(Rect::new(10.0, 10.0, 10.0, 10.0), |part| part.circle((0.0, 0.0), 30.0, Color::BLACK));
        let painted = canvas.picture.pixels().iter().filter(|pixel| pixel.alpha() > 0).count();
        assert_eq!(painted, 400);
    }
}
