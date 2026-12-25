//! What each system does in a way of its own: windows that lie above all others, take no keyboard and let clicks through, the
//! screens, the pointer, and how the person wants things to look. Each file has the same functions.
//!
//! winit makes the windows and tells what the person does. It cannot do the rest, so that is done here, for each system.

pub mod again;
#[cfg(any(target_os = "linux", test))]
pub mod entry;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(windows)]
pub use windows::*;

use crate::lesson;
use crate::look::Taste;
use crate::panel::Piece;
use crate::place::Rect;
use crate::start;
use tiny_skia::Pixmap;
use winit::window::{Theme, Window, WindowAttributes, WindowLevel};

/// What the windows have in common. They are shown when there is something in them.
fn attributes(piece: Piece, taste: Taste) -> WindowAttributes {
    let title = if piece == Piece::Intro { lesson::TITLE } else { start::TITLE };
    let common = Window::default_attributes().with_visible(false).with_resizable(false).with_title(title);
    if piece.is_plain() {
        return common.with_window_icon(crate::windows::icon()).with_theme(Some(theme(taste)));
    }
    common.with_decorations(false).with_transparent(true).with_active(false).with_window_level(WindowLevel::AlwaysOnTop)
}

fn theme(taste: Taste) -> Theme {
    if taste.dark { Theme::Dark } else { Theme::Light }
}

/// Only pages of the web are opened, and nothing that a program of its own would start for.
fn is_page(site: &str) -> bool {
    site.starts_with("https://") || site.starts_with("http://")
}

/// The pixels of a picture in the order in which Windows and X11 want them.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn blue_first(picture: &Pixmap) -> Vec<u8> {
    let mut bytes = picture.data().to_vec();
    bytes.as_chunks_mut::<4>().0.iter_mut().for_each(|dot| dot.swap(0, 2));
    bytes
}

/// The part of the picture that is no shadow: x, y, width and height of rectangles from the top to the bottom.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn solid(picture: &Pixmap) -> Vec<[u16; 4]> {
    let mut parts: Vec<[u16; 4]> = Vec::new();
    for (y, row) in picture.pixels().chunks_exact(picture.width() as usize).enumerate() {
        let Some(first) = row.iter().position(|dot| dot.alpha() > 127) else { continue };
        let last = row.iter().rposition(|dot| dot.alpha() > 127).unwrap_or(first);
        let (x, y, width) = (first as u16, y as u16, (last - first + 1) as u16);
        match parts.last_mut() {
            Some(above) if above[0] == x && above[2] == width && above[1] + above[3] == y => above[3] += 1,
            _ => parts.push([x, y, width, 1]),
        }
    }
    parts
}

/// The same of a picture that has holes. Rows that look the same are one.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn lines(picture: &Pixmap) -> Vec<[u16; 4]> {
    let mut rows: Vec<(u16, u16, Vec<[u16; 2]>)> = Vec::new();
    for (y, row) in picture.pixels().chunks_exact(picture.width() as usize).enumerate() {
        let mut runs: Vec<[u16; 2]> = Vec::new();
        for (x, _) in row.iter().enumerate().filter(|(_, dot)| dot.alpha() > 127) {
            match runs.last_mut() {
                Some([start, width]) if *start + *width == x as u16 => *width += 1,
                _ => runs.push([x as u16, 1]),
            }
        }
        match rows.last_mut() {
            Some((_, height, last)) if *last == runs => *height += 1,
            _ => rows.push((y as u16, 1, runs)),
        }
    }
    let parts =
        |(y, height, runs): (u16, u16, Vec<[u16; 2]>)| runs.into_iter().map(move |[x, width]| [x, y, width, height]);
    rows.into_iter().flat_map(parts).collect()
}

/// What the panels of the desktop leave free of this screen. `areas` are one for each screen, or one for all of them.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn area_of(whole: Rect, areas: &[Rect]) -> Rect {
    let Some(area) = areas.iter().max_by(|a, b| a.shares(&whole).total_cmp(&b.shares(&whole))) else { return whole };
    let (x, y) = (area.x.max(whole.x), area.y.max(whole.y));
    let part = Rect::new(x, y, area.right().min(whole.right()) - x, area.bottom().min(whole.bottom()) - y);
    // Some count it for the main screen only. Then the others are free.
    let is_most = part.width > whole.width / 2.0 && part.height > whole.height / 2.0;
    if is_most { part } else { whole }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::PremultipliedColorU8;

    #[test]
    fn clicks_go_to_what_one_sees() {
        let mut picture = Pixmap::new(6, 4).expect("a picture");
        let (full, shadow) =
            (PremultipliedColorU8::from_rgba(9, 8, 7, 255), PremultipliedColorU8::from_rgba(0, 0, 0, 40));
        for (at, dot) in picture.pixels_mut().iter_mut().enumerate() {
            let (x, y) = (at % 6, at / 6);
            *dot = if (1..3).contains(&y) && (1..5).contains(&x) { full } else { shadow }.expect("a colour");
        }
        assert_eq!(solid(&picture), [[1, 1, 4, 2]]);
        assert_eq!(blue_first(&picture)[7 * 4..8 * 4], [7, 8, 9, 255]);
    }

    #[test]
    fn what_is_inside_of_a_line_is_seen() {
        let mut picture = Pixmap::new(5, 5).expect("a picture");
        let full = PremultipliedColorU8::from_rgba(9, 8, 7, 255).expect("a colour");
        for (at, dot) in picture.pixels_mut().iter_mut().enumerate() {
            let (x, y) = (at % 5, at / 5);
            if x == 0 || x == 4 || y == 0 || y == 4 {
                *dot = full;
            }
        }
        assert_eq!(lines(&picture), [[0, 0, 5, 1], [0, 1, 1, 3], [4, 1, 1, 3], [0, 4, 5, 1]]);
    }

    #[test]
    fn the_eye_takes_clicks_only_where_it_is_round() {
        let eye = crate::orb::Sight::still(crate::state::Orb::default(), 0.0);
        let parts = solid(&crate::orb::draw(&eye, 1.0).picture);
        let (first, last) = (parts[0], parts[parts.len() - 1]);
        assert!(first[1] >= 7 && last[1] + last[3] <= 53, "{first:?} {last:?}");
        assert!(first[2] < 20 && parts.iter().any(|part| part[2] >= 43));
    }

    #[test]
    fn a_panel_makes_the_room_smaller() {
        let (left, right) = (Rect::new(0.0, 0.0, 1920.0, 1080.0), Rect::new(1920.0, 0.0, 2560.0, 1440.0));
        let each = [Rect::new(0.0, 27.0, 1920.0, 1053.0), right];
        assert_eq!((area_of(left, &each), area_of(right, &each)), (each[0], right));
        let together = [Rect::new(0.0, 27.0, 4480.0, 1413.0)];
        assert_eq!(area_of(left, &together), each[0]);
        assert_eq!(area_of(left, &[]), left);
    }

    #[test]
    fn only_pages_are_opened() {
        assert!(is_page("https://opencode.ai"));
        assert!(
            !is_page("file:///etc/passwd") && !is_page("C:\\Windows\\System32\\calc.exe") && !is_page("-a Calculator")
        );
    }
}
