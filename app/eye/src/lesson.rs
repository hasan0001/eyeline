//! How the minute looks in which Eyeline learns somebody's eyes. First comes an ordinary small window that says what will happen,
//! so that nobody loses their screen without a word. Only "Start" makes the main screen dark: the dots have to be where the
//! buttons will be. The same as `bar/Sources/Panel/LessonWindow.swift`.

use crate::canvas::{Canvas, circle, path, round};
use crate::clicks::{TEAL, dark};
use crate::look::{Look, Taste, fade, hex};
use crate::menu::{Entry, List, Pick, arrow};
use crate::pieces::{Spot, Touch, button};
use crate::place::Rect;
use crate::text::{Font, Laid, lay, lay_centred, lay_start};
use eye_core::System;
use eye_gaze::Picture;
use eye_gaze::lesson::Verdict;
use eye_gaze::service::{Sight, Status};
use std::sync::Arc;
use tiny_skia::{Color, FilterQuality, Pattern, Pixmap, PremultipliedColorU8, SpreadMode, Transform};

pub const TITLE: &str = "Click with your eyes";
const ABOUT: &str = "You look at a button and blink long, and Eyeline clicks it. An ordinary webcam is enough. First it has to \
                     learn your eyes: the screen goes dark, and you look at 17 dots for about 40 seconds. Sit as you usually do, \
                     with light on your face. Keep your head still and move only your eyes. Esc ends it at any time.";
const OPTIONAL: &str = "This is optional. Switch it on and off in the menu of the eye. The camera is only used while it is on, and \
                        no picture is kept.";
const MAIN_SCREEN: &str = " It is for your main screen.";
const HOW: &str = "Look at a button and close both eyes for half a second, or look at it and say “click this”.";

// What there is to say.

/// What there is to do before their eyes can be seen. None: nothing.
pub fn hint(status: &Status, is_wayland: bool, system: System) -> Option<String> {
    if is_wayland {
        let why = "This desktop runs on Wayland, which tells no program where on the screen a button is. So Eyeline cannot find \
                   what you look at. With an X11 session, if your login screen offers one, it works.";
        return Some(why.into());
    }
    let used = status.cameras.iter().find(|camera| Some(&camera.id) == status.used.as_ref());
    let name = used.map_or("the camera", |camera| camera.name.as_str());
    Some(match status.sight {
        Sight::Sees => return None,
        Sight::Off | Sight::Starting => format!("Starting {name}."),
        Sight::Refused => match system {
            System::Windows => "Windows does not let Eyeline use the camera yet. In Settings, open Privacy & security, Camera, and \
                                switch on “Camera access” and “Let desktop apps access your camera”."
                .into(),
            System::Mac => "Eyeline may not use the camera yet. Switch it on in System Settings, Privacy & Security, Camera.".into(),
            System::Linux => "You may not use the camera yet. Add yourself to the group “video” with “sudo usermod -aG video $USER”, \
                              then log out and in again."
                .into(),
        },
        Sight::NoCamera => match loose(status) {
            Some(loose) => loose,
            None => "No camera is connected. Plug one in, and it shows up here by itself.".into(),
        },
        Sight::Silent => format!(
            "No picture comes from {name}. See whether another program uses it, or choose another camera."
        ),
        Sight::Blind if used.is_some_and(|camera| camera.is_virtual) => {
            if name.to_lowercase().contains("obs") {
                "I can't see your eyes in the picture from OBS. Add your camera there and press Start Virtual Camera.".into()
            } else {
                format!("I can't see your eyes in the picture from {name}. The program behind it has to show your face.")
            }
        }
        Sight::Blind => "I can't see your eyes yet. Sit so that your face is in the picture.".into(),
        Sight::Unable => "This Eyeline cannot follow eyes: a part of it is missing. Install the newest Eyeline, then it can.".into(),
    })
}

/// Also while another camera is used instead.
pub fn loose(status: &Status) -> Option<String> {
    let name = status.loose.as_ref()?;
    Some(format!(
        "{name} keeps losing its connection. Plug it straight into the computer and not into a hub, or try another cable."
    ))
}

/// "within about 2 cm". `high`: the height of the screen in centimetres, if it is known.
pub fn far(error: f64, high: Option<f64>) -> String {
    let count = (error * high.unwrap_or(100.0)).round().max(1.0);
    if high.is_some() {
        format!("within about {count} cm")
    } else {
        format!("within about {count} % of the screen's height")
    }
}

pub fn says(verdict: Verdict, far: &str) -> (String, String) {
    let (title, text) = match verdict {
        Verdict::Good => ("It knows your eyes", format!("It finds the place you look at {far}. {HOW}")),
        Verdict::Rough => (
            "It works, but only roughly",
            format!(
                "It finds the place you look at {far}, so it will often show you a choice. More light on your face, sitting a \
                 little closer and keeping your head still make it better. {HOW}"
            ),
        ),
        Verdict::Poor => (
            "That is too rough",
            format!(
                "It finds the place you look at only {far}. Keep your head still and move only your eyes. Put a light in front of \
                 you, not behind you, sit closer to the camera, and try once more. Glasses that reflect the screen can be the reason too."
            ),
        ),
    };
    (title.into(), text)
}

// The small window.

/// What its strong button does. Without one, it cannot work here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Main {
    Start {
        /// It sees their eyes.
        can: bool,
    },
    /// Opens the settings of the system where the camera is allowed.
    Settings,
    Nothing,
}

/// What it is, before anything happens: optional, and how it is switched off again. It is of use without a camera too: that is
/// where one is chosen, as in Zoom.
#[derive(Clone, Debug, PartialEq)]
pub struct Intro {
    pub hint: Option<String>,
    /// Another camera is used meanwhile.
    pub loose: Option<String>,
    pub cameras: Vec<String>,
    pub used: Option<usize>,
    /// What the camera sees, as in a mirror.
    pub picture: Option<Arc<Picture>>,
    /// The list of the cameras is open, and the keys have marked this one.
    pub list: Option<Option<usize>>,
    pub main: Main,
    pub has_several_screens: bool,
    pub touch: Touch,
    pub taste: Taste,
}

const WIDTH: f64 = 480.0;
const SIDE: f64 = 40.0;
const INNER: f64 = WIDTH - 2.0 * SIDE;
const MIRROR: Rect = Rect::new(SIDE, 24.0, INNER, 225.0);
const CHOOSER: Rect = Rect::new(SIDE, 259.0, INNER, 34.0);
const TEXT: Font = Font::regular(14.0);
const SMALL: Font = Font::regular(12.0);
const HEAD: Font = Font::strong(24.0);
/// Below the chooser. A note about a loose cable fits in there.
const NOTE: f64 = 44.0;
const BUTTON: f64 = 40.0;

impl Intro {
    fn about() -> Laid {
        lay_centred(ABOUT, TEXT, INNER)
    }

    fn optional(&self) -> Laid {
        let more = if self.has_several_screens { MAIN_SCREEN } else { "" };
        lay_centred(&format!("{OPTIONAL}{more}"), SMALL, INNER)
    }

    /// Where the title, the words, the buttons and the last words begin.
    fn rows(&self) -> [f64; 4] {
        let title = CHOOSER.bottom() + NOTE;
        let about = title + HEAD.line() + 8.0;
        let buttons = about + Intro::about().height + 18.0;
        [title, about, buttons, buttons + BUTTON + 16.0]
    }

    pub fn size(&self) -> (f64, f64) {
        (WIDTH, (self.rows()[3] + self.optional().height + 20.0).ceil())
    }

    /// The weak one, and the strong one if there is any.
    fn buttons(&self) -> (Rect, Option<Rect>) {
        let y = self.rows()[2];
        let strong = match self.main {
            Main::Start { .. } => 120.0,
            Main::Settings => 160.0,
            Main::Nothing => return (Rect::new((WIDTH - 120.0) / 2.0, y, 120.0, BUTTON), None),
        };
        let left = (WIDTH - 120.0 - 12.0 - strong) / 2.0;
        (Rect::new(left, y, 120.0, BUTTON), Some(Rect::new(left + 132.0, y, strong, BUTTON)))
    }

    /// The open list of the cameras, and its place.
    fn list(&self) -> Option<(List, Rect)> {
        let marked = self.list?;
        let row = |(at, name): (usize, &String)| Entry::Does {
            name: name.clone(),
            is_on: self.used == Some(at),
            is_grey: false,
            pick: Pick::Camera(String::new()),
        };
        let entries: Vec<Entry> = self.cameras.iter().enumerate().map(row).collect();
        // It lies on words.
        let mut list = List::new(&entries, Taste { opaque: true, ..self.taste }, 280.0);
        list.over = if let Some(Spot::One(at)) = self.touch.over { Some(at) } else { marked };
        let (width, height) = list.size();
        Some((list, Rect::new(CHOOSER.right() - width, CHOOSER.bottom() + 4.0, width, height)))
    }

    pub fn spots(&self) -> Vec<(Rect, Spot)> {
        let whole = Rect::new(0.0, 0.0, self.size().0, self.size().1);
        if let Some((list, place)) = self.list() {
            let rows = list.spots().into_iter().map(|(rect, spot)| (rect.moved(place.x, place.y), spot));
            // A click beside it closes it.
            return rows.chain([(whole, Spot::Back)]).collect();
        }
        let (weak, strong) = self.buttons();
        let mut spots = vec![(weak, Spot::Weak)];
        spots.extend(strong.filter(|_| self.main != Main::Start { can: false }).map(|rect| (rect, Spot::Strong)));
        if !self.cameras.is_empty() {
            spots.push((CHOOSER, Spot::Cameras));
        }
        spots
    }

    pub fn draw(&self, dots: f64) -> Canvas {
        let look = Look::new(self.taste);
        let mut canvas = Canvas::new(self.size(), dots);
        canvas.wash(look.surface);
        self.draw_mirror(&mut canvas, look);
        self.draw_chooser(&mut canvas, look);
        if let Some(loose) = &self.loose {
            canvas.words(&lay_centred(loose, SMALL, INNER), (SIDE, CHOOSER.bottom() + 6.0), look.quiet);
        }
        let [title, about, _, optional] = self.rows();
        canvas.words(&lay_centred(TITLE, HEAD, INNER), (SIDE, title), look.ink);
        canvas.words(&Intro::about(), (SIDE, about), look.quiet);
        canvas.words(&self.optional(), (SIDE, optional), look.quiet);
        let (weak, strong) = self.buttons();
        let is_shut = self.main == Main::Nothing;
        let touched = |spot| self.touch.on(spot);
        button(&mut canvas, weak, if is_shut { "Close" } else { "Not now" }, is_shut, look, touched(Spot::Weak), true);
        if let Some(rect) = strong {
            let name = if self.main == Main::Settings { "Open Settings" } else { "Start" };
            let can = self.main != Main::Start { can: false };
            button(&mut canvas, rect, name, true, look, touched(Spot::Strong), can);
        }
        if let Some((list, place)) = self.list() {
            let margin = crate::look::MARGIN;
            canvas.put(&list.draw(dots), (place.x - margin, place.y - margin));
        }
        canvas
    }

    fn draw_mirror(&self, canvas: &mut Canvas, look: Look) {
        canvas.round(MIRROR, 14.0, fade(look.ink, 0.08));
        if let Some(picture) = &self.picture {
            photo(canvas, picture, MIRROR, 14.0);
        }
        if let Some(hint) = &self.hint {
            let words = lay_centred(hint, TEXT, INNER - 80.0);
            let height = words.height + 24.0;
            let ground = Rect::new(SIDE + 22.0, MIRROR.middle().1 - height / 2.0, INNER - 44.0, height);
            // The picture may be behind it.
            canvas.round(ground, 12.0, fade(look.surface, 0.92));
            canvas.words(&words, (SIDE + 40.0, ground.y + 12.0), look.ink);
        }
    }

    fn draw_chooser(&self, canvas: &mut Canvas, look: Look) {
        let has_some = !self.cameras.is_empty();
        canvas.round(CHOOSER, 10.0, fade(look.ink, 0.055 + self.touch.on(Spot::Cameras) / 2.0));
        canvas.edge(CHOOSER, 10.0, look.edge);
        let middle = CHOOSER.middle().1;
        let title = lay("Camera", Font::regular(13.5), None);
        canvas.words(&title, (CHOOSER.x + 14.0, middle - title.height / 2.0), look.quiet);
        let name = self.used.and_then(|used| self.cameras.get(used)).map_or("No camera is connected", String::as_str);
        let name = if has_some && self.used.is_none() { "Choose one" } else { name };
        let words = lay_start(name, Font::medium(13.5), INNER - 40.0 - title.width - 34.0);
        let ink = if has_some { look.ink } else { look.quiet };
        canvas.words(&words, (CHOOSER.right() - 34.0 - words.width, middle - words.height / 2.0), ink);
        if has_some {
            arrow(canvas, (CHOOSER.right() - 18.0, middle), (0.0, 1.0), look.quiet);
        }
    }
}

/// The picture of the camera, so large that it fills `rect`. What does not fit is cut off at its sides.
fn photo(canvas: &mut Canvas, picture: &Picture, rect: Rect, radius: f64) {
    let Some(mut pixels) = Pixmap::new(picture.width as u32, picture.height as u32) else { return };
    for (pixel, rgb) in pixels.pixels_mut().iter_mut().zip(picture.rgb.as_chunks::<3>().0) {
        *pixel = PremultipliedColorU8::from_rgba(rgb[0], rgb[1], rgb[2], 255).unwrap_or(*pixel);
    }
    let (width, height) = (picture.width as f64, picture.height as f64);
    let part = (rect.width / width).max(rect.height / height);
    let (x, y) = (rect.middle().0 - width * part / 2.0, rect.middle().1 - height * part / 2.0);
    let place = Transform::from_row(part as f32, 0.0, 0.0, part as f32, x as f32, y as f32);
    let shader = Pattern::new(pixels.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, 1.0, place);
    canvas.fill_with(&round(rect, radius), shader);
}

// The dark screen.

/// What is on the dark screen besides the dot.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// They look at a dot.
    Dots {
        note: Option<Note>,
    },
    Words {
        title: String,
        text: String,
        weak: Option<&'static str>,
        strong: Option<&'static str>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Note {
    /// Their eyes cannot be seen, and it waits: in the middle of this height, where it does not cover the dot.
    Blind { y: f64 },
    /// The middle of the words.
    KeepStill { at: (f64, f64) },
}

/// It covers the whole main screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Dark {
    pub size: (f64, f64),
    pub page: Page,
    pub touch: Touch,
}

const NIGHT: u32 = 0x0A1215;
const LARGE_BUTTON: (f64, f64) = (150.0, 46.0);
const LARGE_HEAD: Font = Font::strong(40.0);
const LARGE_TEXT: Font = Font::regular(20.0);

impl Dark {
    /// Where the title begins, the words, and the buttons.
    fn rows(&self) -> Option<(Laid, Laid, [f64; 3])> {
        let Page::Words { title, text, weak, strong } = &self.page else { return None };
        let room = self.size.0 - 80.0;
        let (title, text) = (lay_centred(title, LARGE_HEAD, room), lay_centred(text, LARGE_TEXT, room.min(680.0)));
        let buttons = if weak.is_some() || strong.is_some() { 32.0 + LARGE_BUTTON.1 } else { 0.0 };
        let top = (self.size.1 - title.height - 14.0 - text.height - buttons) / 2.0;
        let below = top + title.height + 14.0;
        let places = [top, below, below + text.height + 32.0];
        Some((title, text, places))
    }

    fn buttons(&self) -> Vec<(Rect, Spot, &'static str)> {
        let (weak, strong, y) = match &self.page {
            // It waits, and perhaps for ever.
            Page::Dots { note: Some(Note::Blind { y }) } => (Some("Close"), None, y + 44.0),
            Page::Dots { .. } => return Vec::new(),
            Page::Words { weak, strong, .. } => (*weak, *strong, self.rows().map_or(0.0, |(.., places)| places[2])),
        };
        let all: Vec<_> = [(weak, Spot::Weak), (strong, Spot::Strong)]
            .into_iter()
            .filter_map(|(name, spot)| Some((name?, spot)))
            .collect();
        let whole = all.len() as f64 * (LARGE_BUTTON.0 + 14.0) - 14.0;
        let x = |at: usize| (self.size.0 - whole) / 2.0 + at as f64 * (LARGE_BUTTON.0 + 14.0);
        let place = |(at, (name, spot))| (Rect::new(x(at), y, LARGE_BUTTON.0, LARGE_BUTTON.1), spot, name);
        all.into_iter().enumerate().map(place).collect()
    }

    pub fn spots(&self) -> Vec<(Rect, Spot)> {
        self.buttons().into_iter().map(|(rect, spot, _)| (rect, spot)).collect()
    }

    pub fn draw(&self, dots: f64) -> Canvas {
        let look = dark();
        let mut canvas = Canvas::new(self.size, dots);
        canvas.wash(hex(NIGHT));
        if let Some((title, text, [top, below, _])) = self.rows() {
            let middle = |room: f64| (self.size.0 - room) / 2.0;
            let room = self.size.0 - 80.0;
            canvas.words(&title, (middle(room), top), look.ink);
            canvas.words(&text, (middle(room.min(680.0)), below), look.quiet);
        }
        if let Page::Dots { note: Some(Note::KeepStill { at: (x, y) }) } = self.page {
            let words = lay("Keep your head still and move only your eyes.", Font::medium(22.0), None);
            canvas.label(&words, Rect::new(x - words.width / 2.0, y - 20.0, words.width, 40.0), look.ink);
        }
        if let Page::Dots { note: Some(Note::Blind { y }) } = self.page {
            let words = lay("I can't see your eyes. Turn to the camera.", Font::medium(22.0), None);
            let (width, height) = (words.width + 48.0, words.height + 28.0);
            let ground = Rect::new((self.size.0 - width) / 2.0, y - height / 2.0, width, height);
            canvas.round(ground, height / 2.0, look.surface);
            canvas.label(&words, ground, look.ink);
        }
        for (rect, spot, name) in self.buttons() {
            button(&mut canvas, rect, name, spot == Spot::Strong, look, self.touch.on(spot), true);
        }
        canvas
    }
}

/// The ring closes around the dot while it is learnt. The eyes go to the smallest thing, which is in the middle. It has a small
/// window of its own, so that not the whole screen has to be drawn with each picture of the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub filled: f64,
}

impl Dot {
    pub const SIDE: f64 = 60.0;

    pub fn draw(&self, dots: f64) -> Canvas {
        let (look, middle) = (dark(), Dot::SIDE / 2.0);
        let mut canvas = Canvas::new((Dot::SIDE, Dot::SIDE), dots);
        // Nothing has to shine through: not every desktop can do that.
        canvas.wash(hex(NIGHT));
        canvas.line(&circle((middle, middle), 26.0), 4.0, look.edge);
        let end = self.filled.clamp(0.0, 1.0);
        if end > 0.0 {
            let ring = path(|path| {
                for step in 0..=60 {
                    let angle = std::f64::consts::TAU * (end * f64::from(step) / 60.0 - 0.25);
                    let (x, y) = ((middle + 26.0 * angle.cos()) as f32, (middle + 26.0 * angle.sin()) as f32);
                    if step == 0 { path.move_to(x, y) } else { path.line_to(x, y) }
                }
            });
            canvas.line(&ring, 4.0, hex(TEAL));
        }
        canvas.circle((middle, middle), 8.0, hex(TEAL));
        canvas.circle((middle, middle), 2.5, Color::WHITE);
        canvas
    }
}
