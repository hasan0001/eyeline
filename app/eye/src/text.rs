//! Words: how much room they need, and their picture. In every script, with the fonts of the system.

use cosmic_text::{
    Align, Attrs, Buffer, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, PhysicalGlyph, Shaping,
    SwashCache, SwashContent, Weight, Wrap, fontdb,
};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use tiny_skia::{Color, Pixmap, PremultipliedColorU8};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub size: f64,
    weight: u16,
}

impl Font {
    pub const fn regular(size: f64) -> Font {
        Font { size, weight: 400 }
    }
    pub const fn medium(size: f64) -> Font {
        Font { size, weight: 500 }
    }
    pub const fn strong(size: f64) -> Font {
        Font { size, weight: 600 }
    }
    pub const fn bold(size: f64) -> Font {
        Font { size, weight: 700 }
    }

    /// The height of a line.
    pub fn line(&self) -> f64 {
        (self.size * 1.2).round()
    }
}

/// Words that have found their places.
pub struct Laid {
    buffer: Buffer,
    lines: usize,
    pub width: f64,
    pub height: f64,
}

impl Laid {
    pub fn lines(&self) -> usize {
        self.lines
    }

    /// Where the cursor stands before the letter that begins at this byte of a text of one line.
    pub fn place(&self, byte: usize) -> f64 {
        let Some(run) = self.buffer.layout_runs().next() else { return 0.0 };
        let glyph = run.glyphs.iter().find(|glyph| (glyph.start..glyph.end).contains(&byte));
        match glyph {
            Some(glyph) if glyph.level.is_rtl() => f64::from(glyph.x + glyph.w),
            Some(glyph) => f64::from(glyph.x),
            // Behind the last one.
            None if run.rtl => 0.0,
            None => f64::from(run.line_w),
        }
    }

    /// Which byte of a text of one line lies there.
    pub fn at(&self, x: f64) -> usize {
        self.buffer.hit(x as f32, 0.0).map_or(0, |cursor| cursor.index)
    }
}

/// In as many lines as it needs, none of them wider than `width`.
pub fn lay(text: &str, font: Font, width: Option<f64>) -> Laid {
    arrange(text, font, width, Align::Left, Ellipsize::None)
}

/// The same with each line in the middle.
pub fn lay_centred(text: &str, font: Font, width: f64) -> Laid {
    arrange(text, font, Some(width), Align::Center, Ellipsize::None)
}

/// One line. What does not fit is left out at the end.
pub fn lay_start(text: &str, font: Font, width: f64) -> Laid {
    let line = lay(text, font, None);
    if line.lines == 1 && line.width <= width {
        return line;
    }
    let text = text.replace(['\n', '\r'], " ");
    arrange(&text, font, Some(width), Align::Left, Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
}

/// One line. What does not fit is left out at the start, so that one sees the newest words.
pub fn lay_end(text: &str, font: Font, width: f64) -> Laid {
    let line = lay(text, font, None);
    if line.lines == 1 && line.width <= width {
        return line;
    }
    let text = text.replace(['\n', '\r'], " ");
    arrange(&text, font, Some(width), Align::Left, Ellipsize::Start(EllipsizeHeightLimit::Lines(1)))
}

fn arrange(text: &str, font: Font, width: Option<f64>, align: Align, ellipsize: Ellipsize) -> Laid {
    let mut fonts = fonts();
    let Fonts { system, .. } = &mut *fonts.ready_for(text);
    let mut buffer = Buffer::new(system, Metrics::new(font.size as f32, font.line() as f32));
    // A whole point more, because a text that has been measured has to fit into its own width.
    buffer.set_size(width.map(|width| width as f32 + 0.5), None);
    buffer.set_wrap(if ellipsize == Ellipsize::None { Wrap::WordOrGlyph } else { Wrap::None });
    buffer.set_ellipsize(ellipsize);
    let family = fonts.family.clone();
    let mut attrs = Attrs::new().family(Family::Name(&family)).weight(fonts.weight(font.weight));
    if cfg!(target_os = "macos") {
        // The Mac's font has shapes of its own for small words, wider apart and a little stronger, that cannot be asked for.
        let small = ((28.0 - font.size) / 11.0).clamp(0.0, 1.0) as f32;
        attrs = attrs.letter_spacing(0.03 * small).weight(Weight(font.weight + (70.0 * small) as u16));
    }
    buffer.set_text(text, &attrs, Shaping::Advanced, Some(align));
    buffer.shape_until_scroll(&mut fonts.system, false);
    let (mut lines, mut widest) = (0, 0f32);
    for run in buffer.layout_runs() {
        lines += 1;
        widest = widest.max(run.line_w);
    }
    Laid { buffer, lines, width: f64::from(widest), height: lines as f64 * font.line() }
}

/// Puts the words into a picture, with their top left at `x` and `y`, both in pixels. `dots` are the pixels of a point.
pub fn draw(laid: &Laid, picture: &mut Pixmap, (x, y): (f64, f64), dots: f64, colour: Color) {
    let mut fonts = fonts();
    let Fonts { system, cache, .. } = &mut *fonts;
    for run in laid.buffer.layout_runs() {
        let line = (y + f64::from(run.line_y) * dots).round();
        for glyph in run.glyphs {
            let PhysicalGlyph { cache_key, x, y } = glyph.physical((x as f32, line as f32), dots as f32);
            let Some(image) = cache.get_image(system, cache_key) else { continue };
            let place = (x + image.placement.left, y - image.placement.top);
            let size = (image.placement.width as usize, image.placement.height as usize);
            match image.content {
                SwashContent::Mask => blend(picture, place, size, |at| {
                    let mut part = colour;
                    part.apply_opacity(f32::from(image.data[at]) / 255.0);
                    part.premultiply().to_color_u8()
                }),
                // Emoji have colours of their own.
                SwashContent::Color => blend(picture, place, size, |at| {
                    let Some(&[r, g, b, a]) = image.data.get(at * 4..at * 4 + 4) else { return clear() };
                    let a = (f32::from(a) * colour.alpha()) as u8;
                    tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply()
                }),
                SwashContent::SubpixelMask => {}
            }
        }
    }
}

fn clear() -> PremultipliedColorU8 {
    PremultipliedColorU8::TRANSPARENT
}

fn blend(
    picture: &mut Pixmap,
    (left, top): (i32, i32),
    (width, height): (usize, usize),
    pixel: impl Fn(usize) -> PremultipliedColorU8,
) {
    let (across, down) = (picture.width() as i32, picture.height() as i32);
    let pixels = picture.pixels_mut();
    for row in 0..height {
        let y = top + row as i32;
        if y < 0 || y >= down {
            continue;
        }
        for column in 0..width {
            let x = left + column as i32;
            if x < 0 || x >= across {
                continue;
            }
            let over = pixel(row * width + column);
            if over.alpha() == 0 {
                continue;
            }
            let under = &mut pixels[(y * across + x) as usize];
            let rest = 255 - u16::from(over.alpha());
            let mix = |over: u8, under: u8| over.saturating_add(((u16::from(under) * rest + 127) / 255) as u8);
            let alpha = mix(over.alpha(), under.alpha());
            let part = |over, under| mix(over, under).min(alpha);
            *under = PremultipliedColorU8::from_rgba(
                part(over.red(), under.red()),
                part(over.green(), under.green()),
                part(over.blue(), under.blue()),
                alpha,
            )
            .unwrap_or(*under);
        }
    }
}

/// The font of the system's own windows is read at the start, and all the others only when a script needs them: there can be
/// hundreds, and most people never see one here.
struct Fonts {
    system: FontSystem,
    cache: SwashCache,
    family: String,
    has_all: bool,
}

static FONTS: LazyLock<Mutex<Fonts>> = LazyLock::new(|| Mutex::new(Fonts::new()));

fn fonts() -> MutexGuard<'static, Fonts> {
    FONTS.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Fonts {
    fn new() -> Fonts {
        let mut store = fontdb::Database::new();
        for file in own_files() {
            let _ = store.load_font_file(file);
        }
        let has_all = store.is_empty();
        if has_all {
            store.load_system_fonts();
        }
        let family = own_family(&store);
        let locale = sys_locale::get_locale().unwrap_or_else(|| "en-US".into());
        Fonts { system: FontSystem::new_with_locale_and_db(locale, store), cache: SwashCache::new(), family, has_all }
    }

    /// Reads the other fonts when the first one does not have all of these letters.
    fn ready_for(&mut self, text: &str) -> &mut Fonts {
        if !self.has_all && !text.is_ascii() && !self.knows(text) {
            self.system.db_mut().load_system_fonts();
            self.has_all = true;
        }
        // Many sizes and many letters: rather draw some again than keep them all.
        if self.cache.image_cache.len() > 4000 {
            self.cache.image_cache.clear();
        }
        self
    }

    fn knows(&mut self, text: &str) -> bool {
        let Some((id, weight)) = self.face(400) else { return false };
        let Some(font) = self.system.get_font(id, weight) else { return false };
        let letters = font.as_swash().charmap();
        text.chars().all(|letter| letter.is_control() || letters.map(letter) != 0)
    }

    fn face(&self, weight: u16) -> Option<(fontdb::ID, Weight)> {
        let query =
            fontdb::Query { families: &[Family::Name(&self.family)], weight: Weight(weight), ..Default::default() };
        let id = self.system.db().query(&query)?;
        Some((id, self.system.db().face(id)?.weight))
    }

    /// The nearest weight that the font has. One with an axis for it has them all.
    fn weight(&mut self, wanted: u16) -> Weight {
        // Between two weights rather the stronger one: these words are small and lie on anything.
        let Some((id, weight)) = self.face(if wanted == 500 { 600 } else { wanted }) else { return Weight(wanted) };
        let axis = swash_weight(&mut self.system, id, weight);
        if axis { Weight(wanted) } else { weight }
    }
}

fn swash_weight(system: &mut FontSystem, id: fontdb::ID, weight: Weight) -> bool {
    let Some(font) = system.get_font(id, weight) else { return false };
    font.as_swash().variations().any(|axis| axis.tag() == u32::from_be_bytes(*b"wght"))
}

/// Where the system keeps the font of its own windows.
fn own_files() -> Vec<PathBuf> {
    if cfg!(windows) {
        let folder =
            std::env::var_os("WINDIR").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from).join("Fonts");
        ["segoeui.ttf", "seguisb.ttf", "segoeuib.ttf"].map(|name| folder.join(name)).to_vec()
    } else if cfg!(target_os = "macos") {
        vec!["/System/Library/Fonts/SFNS.ttf".into()]
    } else {
        // Every Linux keeps them elsewhere, and has few.
        Vec::new()
    }
}

fn own_family(store: &fontdb::Database) -> String {
    const KNOWN: [&str; 12] = [
        "Segoe UI",
        "Adwaita Sans",
        "Cantarell",
        "Ubuntu Sans",
        "Ubuntu",
        "Inter",
        "Noto Sans",
        "Roboto",
        "Open Sans",
        "DejaVu Sans",
        "Liberation Sans",
        "Arial",
    ];
    let names = || store.faces().flat_map(|face| face.families.iter().map(|(name, _)| name.as_str()));
    if cfg!(target_os = "macos")
        && let Some(name) = names().next()
    {
        return name.to_string();
    }
    let known = KNOWN.iter().find(|known| names().any(|name| name == **known));
    known.map(|name| name.to_string()).or_else(|| names().next().map(str::to_string)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT: Font = Font::medium(16.0);

    #[test]
    fn a_text_fits_into_its_own_width() {
        for text in ["Listening", "Don't allow", "What is on my calendar today?", "Zażółć gęślą jaźń", "আমি", "日本語"]
        {
            let once = lay(text, FONT, None);
            assert!(once.width > 5.0, "{text}");
            assert_eq!(lay(text, FONT, Some(once.width)).lines(), 1, "{text}");
            assert_eq!(once.height, FONT.line());
        }
    }

    #[test]
    fn what_does_not_fit_is_left_out() {
        let long = "Can you open the invoice from March and tell me how much it was";
        for laid in [lay_start(long, FONT, 200.0), lay_end(long, FONT, 200.0)] {
            assert_eq!(laid.lines(), 1);
            assert!(laid.width <= 201.0 && laid.width > 150.0, "{}", laid.width);
        }
        assert!(lay(long, FONT, Some(200.0)).lines() > 1);
    }

    #[test]
    fn the_cursor_finds_its_letter() {
        let text = "Wie spät ist es?";
        let laid = lay(text, FONT, None);
        let mut last = -1.0;
        for (byte, _) in text.char_indices() {
            let place = laid.place(byte);
            assert!(place > last);
            assert_eq!(laid.at(place + 0.1), byte);
            last = place;
        }
        assert!((laid.place(text.len()) - laid.width).abs() < 0.1);
        assert_eq!(laid.at(1000.0), text.len());
    }
}
