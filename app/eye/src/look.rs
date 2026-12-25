//! The colours and sizes of the eye and of what hangs from it. The accent is the teal of Eyeline's icon.

use tiny_skia::Color;

/// How the person wants things to look, as their system tells.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Taste {
    pub dark: bool,
    pub contrast: bool,
    /// Nothing shines through.
    pub opaque: bool,
    /// Without motion.
    pub calm: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub ink: Color,
    pub quiet: Color,
    pub surface: Color,
    /// How much of the pill is `surface`. The rest shows what is behind it.
    pub cover: f32,
    pub edge: Color,
    pub accent: Color,
    pub on_accent: Color,
}

impl Look {
    pub fn new(taste: Taste) -> Look {
        let Taste { dark, contrast, opaque, .. } = taste;
        let ink = if dark { hex(0xF1F6F7) } else { hex(0x0F1F25) };
        let quiet = if dark { hex(0xBCCACF) } else { hex(0x33474F) };
        Look {
            ink,
            quiet: if contrast { ink } else { quiet },
            surface: if dark { hex(0x121E23) } else { hex(0xFBFDFD) },
            cover: if contrast || opaque { 1.0 } else { 0.96 },
            edge: fade(ink, if contrast { 0.8 } else { 0.14 }),
            accent: if dark { hex(0x11818D) } else { hex(0x0B6B74) },
            on_accent: Color::WHITE,
        }
    }

    /// Captions and the field for typing are dark in every setting, as subtitles are.
    pub fn bubble(taste: Taste) -> Look {
        Look { surface: hex(0x0A1215), ..Look::new(Taste { dark: true, ..taste }) }
    }
}

pub fn hex(hex: u32) -> Color {
    let [_, red, green, blue] = hex.to_be_bytes();
    Color::from_rgba8(red, green, blue, 255)
}

/// The same colour with only so much of it.
pub fn fade(mut colour: Color, part: f32) -> Color {
    colour.apply_opacity(part);
    colour
}

pub const ORB: f64 = 44.0;
/// Around the orb inside its window, for its shadow and its second ring.
pub const ORB_MARGIN: f64 = 8.0;
/// Around everything else inside its window, for the shadow.
pub const MARGIN: f64 = 12.0;
pub const PILL: f64 = 26.0;
pub const MOST_PILL: f64 = 200.0;
pub const CARD: f64 = 320.0;
pub const FIELD: f64 = 280.0;
/// The widest line of a caption.
pub const CAPTION: f64 = 400.0;
/// Between two things that hang from the orb. The pill touches it.
pub const GAP: f64 = 8.0;
/// The most that can hang from it: the pill, a question of full length and a caption.
pub const MOST_HANGING: f64 = 560.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// How well one colour can be read on another, as WCAG counts it: 4.5 is enough for text.
    fn contrast(a: Color, b: Color) -> f32 {
        fn light(colour: Color) -> f32 {
            let part = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
            0.2126 * part(colour.red()) + 0.7152 * part(colour.green()) + 0.0722 * part(colour.blue())
        }
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_can_be_read_on_every_background() {
        let (light, dark) = (Taste::default(), Taste { dark: true, ..Taste::default() });
        for look in [Look::new(light), Look::new(dark), Look::bubble(light)] {
            for behind in [Color::BLACK, Color::WHITE] {
                let mix = |a: f32, b: f32| a * look.cover + b * (1.0 - look.cover);
                let over = look.surface;
                let ground = Color::from_rgba(
                    mix(over.red(), behind.red()),
                    mix(over.green(), behind.green()),
                    mix(over.blue(), behind.blue()),
                    1.0,
                );
                let ground = ground.expect("a colour");
                assert!(contrast(look.ink, ground) > 7.0);
                assert!(contrast(look.quiet, ground) > 4.5);
                assert!(contrast(look.on_accent, look.accent) > 4.5);
            }
        }
    }
}
