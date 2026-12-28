//! `eyeline-eye --pictures FOLDER`: all that the eye can show, as pictures to look at. They are made of what the panel really
//! shows, at the places where it shows it, but nothing comes onto the screen.

use crate::canvas::Canvas;
use crate::choices::Kept;
use crate::hand::{self, Doing, DropLook};
use crate::line::{Held, Key};
use crate::look::{Look, Taste, hex};
use crate::menu;
use crate::panel::{By, Panel, Piece, Shown, Surroundings, Wish};
use crate::pieces::Spot;
use crate::place::{Rect, Screen};
use crate::pretend_eyes;
use crate::providers;
use crate::state::{Act, Mode, News, Other, Question, State};
use crate::text::{Font, lay};
use eye_gaze::Place;
use eye_gaze::camera::Camera;
use eye_gaze::lesson::{Hint, Page, Verdict};
use eye_gaze::service::{self, Sight, Status};
use parts::{Saving, SignIn, Task};
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::Color;

const DOTS: f64 = 2.0;
const WIDTH: f64 = 464.0;
/// What is above the orb in a picture, and below the last thing.
const SPACE: f64 = 14.0;
/// For the names at the side and at the top.
const SIDE: f64 = 190.0;
const TOP: f64 = 64.0;

const LONG: &str = "I found three flights that fit. The first leaves at 7:40 and lands at 10:05, with one bag included. The \
                    second leaves at noon and is forty euros cheaper, but it stops for two hours in Vienna. Shall I open the \
                    booking page for it?";

struct Scene {
    name: &'static str,
    typed: Option<&'static str>,
    is_low: bool,
    /// Entries of the menu that the person has chosen before.
    chosen: &'static str,
    set: fn(&mut State),
}

fn tasks() -> Vec<Task> {
    let task = |id: &str, name: &str| Task { id: id.into(), name: name.into() };
    vec![task("1", "Write to Kim"), task("2", "Waiting until Studio says “Render complete”")]
}

fn scenes() -> Vec<Scene> {
    let scene = |name, set| Scene { name, typed: None, is_low: false, chosen: "", set };
    vec![
        scene("Calm, it listens", |_| ()),
        scene("The AI starts", |state| (state.mode, state.hears) = (Mode::Waking, false)),
        scene("Muted", |state| (state.mode, state.hears) = (Mode::Muted, false)),
        scene("It waits for its name", |state| state.is_aside = true),
        scene("Not sure whether that was for it", |state| state.is_unsure = true),
        scene("In a call", |state| (state.is_aside, state.is_in_call) = (true, true)),
        scene("It hears you", |state| {
            state.level = 0.6;
            state.heard = "Can you open the invoice from March and tell me how much it was".into();
        }),
        scene("It has understood, while you still speak", |state| {
            (state.heard, state.doing) = ("Open Notes and write".into(), "Opening Notes".into());
        }),
        scene("Thinking", |state| state.mode = Mode::Thinking),
        scene("Doing something", |state| (state.mode, state.doing) = (Mode::Thinking, "Searching the web".into())),
        scene("Speaking", |state| {
            (state.mode, state.reply) = (Mode::Speaking, "Done. The invoice is in your Documents folder. ".into());
        }),
        scene("Speaking, two lines", |state| {
            let reply = "The first leaves at 7:40 and lands at 10:05, with one bag included. ";
            (state.mode, state.reply) = (Mode::Speaking, reply.into());
        }),
        scene("Speaking, microphone off", |state| {
            (state.mode, state.hears) = (Mode::Speaking, false);
            state.reply = "It is ten past nine in Lisbon. ".into();
        }),
        scene("Works without asking", |state| state.works_alone = true),
        scene("Works without asking, busy", |state| {
            (state.works_alone, state.mode, state.doing) = (true, Mode::Thinking, "Typing".into());
        }),
        scene("Tasks in the background", |state| state.tasks = tasks()),
        Scene { chosen: "Show the tasks", ..scene("What goes on in the background", |state| state.tasks = tasks()) },
        Scene { typed: Some(""), ..scene("Typing instead", |_| ()) },
        Scene {
            typed: Some("What is on my calendar today?"),
            ..scene("Typing while it works", |state| (state.mode, state.doing) = (Mode::Thinking, "Clicking".into()))
        },
        scene("A question", |state| {
            state.mode = Mode::Asking;
            let text = "Claude wants to delete the folder \"Old invoices\" with 214 files.".into();
            state.question = Some(Question { id: "1".into(), text });
        }),
        scene("A long question", |state| {
            state.mode = Mode::Asking;
            let command = |n| format!("find ~/Documents/Scans-{n} -name '*.pdf' -mtime +365 -print0 | xargs -0 rm -f");
            let text = format!("Codex wants to run: {}", (1..=14).map(command).collect::<Vec<_>>().join(" && "));
            state.question = Some(Question { id: "1".into(), text });
        }),
        scene("A problem", |state| {
            state.hears = false;
            state.problem = Some("Claude cannot be reached. Check the internet connection.".into());
        }),
        scene("Signed out", |state| {
            (state.problem, state.sign_in) = (Some("You are signed out of Claude.".into()), SignIn::Needed);
        }),
        scene("Signed out, and there is another AI", |state| {
            (state.problem, state.sign_in) = (Some("You are signed out of Claude.".into()), SignIn::Needed);
            state.other = Some(Other { id: "codex".into(), name: "ChatGPT".into() }.into());
        }),
        scene("The page to sign in is open", |state| {
            let approve = "Approve it on the page in your browser. Then I go on by myself.";
            (state.problem, state.sign_in) = (Some(approve.into()), SignIn::Waiting);
        }),
        Scene { chosen: "Work without asking", ..scene("Before it works without asking", |_| ()) },
        Scene {
            chosen: "Show the last answer",
            ..scene("The last answer again", |state| state.reply = format!("{LONG} "))
        },
        Scene {
            is_low: true,
            ..scene("At the bottom of the screen", |state| {
                state.mode = Mode::Speaking;
                state.reply = "It is ten past nine in Lisbon, and the library there opens in an hour. ".into();
            })
        },
    ]
}

#[derive(Clone, Copy)]
enum Behind {
    Bright,
    Dark,
    /// Many small things with hard edges, the worst that can be behind it.
    Busy,
}

/// The looks, each with what is behind it.
fn columns() -> Vec<(&'static str, Taste, Behind)> {
    let light = Taste { calm: true, ..Taste::default() };
    let dark = Taste { dark: true, ..light };
    vec![
        ("Light, bright picture", light, Behind::Bright),
        ("Light, dark picture", light, Behind::Dark),
        ("Dark, bright picture", dark, Behind::Bright),
        ("Dark, dark picture", dark, Behind::Dark),
        ("Light, busy picture", light, Behind::Busy),
        ("Dark, busy picture", dark, Behind::Busy),
        ("More contrast, light", Taste { contrast: true, ..light }, Behind::Busy),
        ("More contrast, dark", Taste { contrast: true, ..dark }, Behind::Dark),
    ]
}

/// Writes them all, and tells the names of the files.
pub fn write(folder: &Path) -> io::Result<Vec<String>> {
    std::fs::create_dir_all(folder)?;
    let mut names = Vec::new();
    let mut save = |name: &str, canvas: &Canvas| {
        names.push(name.to_string());
        canvas.picture.save_png(folder.join(name)).map_err(io::Error::other)
    };
    save("look.png", &sheet())?;
    save("pointer.png", &pointers())?;
    for (name, dark) in [("light", false), ("dark", true)] {
        let taste = Taste { dark, calm: true, ..Taste::default() };
        save(&format!("menu-{name}.png"), &menus(taste))?;
        for (page, canvas) in starts(taste) {
            save(&format!("start-{page}-{name}.png"), &canvas)?;
        }
        save(&format!("eyes-window-{name}.png"), &eyes_windows(taste))?;
    }
    save("eyes-lesson.png", &eyes_lesson())?;
    save("eyes-clicks.png", &eyes_clicks())?;
    let panel = calm(Taste::default(), None);
    let entries =
        menu::entries(panel.state(), &panel.kept().choices, true, &providers::sample(), &menu::Eyes::default());
    std::fs::write(folder.join("menu.txt"), menu::words(&entries))?;
    names.push("menu.txt".into());
    Ok(names)
}

fn screen() -> Screen {
    let whole = Rect::new(0.0, 0.0, 1440.0, 900.0);
    Screen { whole, area: whole, unit: 1.0, dots: DOTS }
}

fn around(taste: Taste) -> Surroundings {
    let double = Duration::from_millis(500);
    Surroundings { screens: vec![screen()], taste, double, high: Some(30.0), is_wayland: false }
}

/// The eye while it listens and there is nothing to say.
fn calm(taste: Taste, place: Option<(f64, f64)>) -> Panel {
    let mut kept = Kept::default();
    (kept.choices.provider, kept.choices.place, kept.asked_click) = (Some("claude".into()), place, true);
    let around = around(taste);
    let start = began();
    let mut panel = Panel::new(kept, around, start);
    panel.hear(News::Providers(providers::sample()), start);
    let may_click = Some(true);
    let usage = [
        "Your Claude plan, with everything that uses it:",
        "This week: 40 % used, until Friday 2:00 PM",
        "These 5 hours: 62 % used, until 3:00 PM",
        "Only Eyeline, today: less than 1 % of a week",
        "Only Eyeline, in 7 days: about 4 % of a week",
        "Today: 81 orders, 30 of them without Claude",
        "In 7 days: 402 orders, 131 of them without Claude",
    ];
    let state = State {
        mode: Mode::Listening,
        hears: true,
        mind: "Claude".into(),
        may_click,
        usage: usage.map(Into::into).into(),
        week: "40 % this week".into(),
        saving: Some(Saving::Automatic),
        ..State::default()
    };
    panel.hear(News::State(state), start);
    // Nobody needs to see "Listening" in each of them.
    panel.wake(start + Duration::from_secs(3));
    panel
}

fn began() -> Instant {
    static BEGAN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *BEGAN.get_or_init(Instant::now)
}

fn stage(scene: &Scene, taste: Taste) -> Vec<Shown> {
    let now = began() + Duration::from_secs(4);
    let mut panel = calm(taste, scene.is_low.then_some((698.0, 850.0)));
    let mut state = panel.state().clone();
    (scene.set)(&mut state);
    if state.mode == Mode::Waking {
        // It is not told that it has just come.
        panel = calm(taste, None);
    }
    panel.hear(News::State(state), now);
    if !scene.chosen.is_empty() {
        choose(&mut panel, scene.chosen, now);
    }
    if let Some(typed) = scene.typed {
        choose(&mut panel, "Type instead", now);
        panel.keys(Piece::Field, true);
        panel.write(Piece::Field, typed);
        if !typed.is_empty() {
            panel.key(Piece::Field, Key::SelectAll, Held::default(), now);
        }
    }
    // The card can be pressed by now.
    let later = now + Duration::from_millis(900);
    panel.scene(if scene.name == "Before it works without asking" { now } else { later })
}

fn choose(panel: &mut Panel, name: &str, now: Instant) {
    panel.open_menu();
    for _ in 0..40 {
        panel.menu_key(Key::Down, now);
        let scene = panel.scene(now);
        let list = scene.iter().find_map(|shown| match &shown.view {
            crate::panel::View::List(list) => Some(list),
            _ => None,
        });
        let row = list.and_then(|list| list.rows.get(list.over?));
        if matches!(row, Some(menu::Row::Does { name: one, .. }) if one == name) {
            panel.menu_key(Key::Enter, now);
            return;
        }
    }
    panel.close_menu();
}

fn sheet() -> Canvas {
    let (scenes, columns) = (scenes(), columns());
    // How high each row is, whatever its look.
    let heights: Vec<f64> = scenes.iter().map(|scene| bounds(&stage(scene, Taste::default())).height).collect();
    let whole = (
        SIDE + columns.len() as f64 * (WIDTH + 8.0),
        TOP + heights.iter().map(|height| height + 2.0 * SPACE + 8.0).sum::<f64>(),
    );
    let mut sheet = Canvas::new(whole, 1.0);
    sheet.round(Rect::new(0.0, 0.0, whole.0, whole.1), 0.0, hex(0x6B7678));
    sheet.words(&lay("Eyeline, every state", Font::strong(22.0), None), (14.0, 10.0), Color::WHITE);
    for (at, (name, ..)) in columns.iter().enumerate() {
        let x = SIDE + at as f64 * (WIDTH + 8.0);
        sheet.words(&lay(name, Font::regular(15.0), None), (x + 4.0, TOP - 24.0), Color::WHITE);
    }
    let mut y = TOP;
    for (scene, height) in scenes.iter().zip(heights) {
        sheet.words(&lay(scene.name, Font::regular(15.0), Some(SIDE - 24.0)), (14.0, y + 10.0), Color::WHITE);
        for (at, (_, taste, behind)) in columns.iter().enumerate() {
            let shown = stage(scene, *taste);
            let part = compose(&shown, *behind, height + 2.0 * SPACE);
            sheet.put_shrunk(&part, (SIDE + at as f64 * (WIDTH + 8.0), y));
        }
        y += height + 2.0 * SPACE + 8.0;
    }
    sheet
}

fn bounds(shown: &[Shown]) -> Rect {
    let frames = shown.iter().map(|shown| shown.rect.grown(-shown.view.margin()));
    let (top, bottom) =
        frames.fold((f64::MAX, f64::MIN), |(top, bottom), frame| (top.min(frame.y), bottom.max(frame.bottom())));
    Rect::new(720.0 - WIDTH / 2.0, top, WIDTH, bottom - top)
}

/// Everything in its place, on something behind it.
fn compose(shown: &[Shown], behind: Behind, height: f64) -> Canvas {
    let mut canvas = Canvas::new((WIDTH, height), DOTS);
    ground(&mut canvas, (WIDTH, height), behind);
    let bounds = bounds(shown);
    for one in shown {
        let picture = one.view.draw(DOTS);
        canvas.put_faded(&picture, (one.rect.x - bounds.x, one.rect.y - bounds.y + SPACE), one.opacity);
    }
    canvas
}

fn ground(canvas: &mut Canvas, (width, height): (f64, f64), behind: Behind) {
    let whole = Rect::new(0.0, 0.0, width, height);
    match behind {
        Behind::Bright => canvas.round(whole, 0.0, Color::WHITE),
        Behind::Dark => canvas.round(whole, 0.0, Color::BLACK),
        Behind::Busy => {
            canvas.round(whole, 0.0, Color::WHITE);
            for i in 0..240 {
                let part = |by: i32, of: i32| f64::from(i * by % of) / f64::from(of);
                let place = Rect::new(
                    part(71, 97) * width,
                    part(53, 89) * height,
                    20.0 + f64::from(i * 13 % 60),
                    8.0 + f64::from(i * 29 % 50),
                );
                // From yellow over green and blue to pink.
                let bright = if i % 3 == 0 { 1.0 } else { 0.35 };
                canvas.round(place, 0.0, hue(0.15 + part(37, 100) * 0.75, bright));
                if i % 4 == 0 {
                    let ink = if i % 8 == 0 { Color::WHITE } else { Color::BLACK };
                    canvas.words(&lay(&format!("Words {i}"), Font::bold(17.0), None), (place.x, place.y), ink);
                }
            }
        }
    }
}

fn hue(hue: f64, bright: f64) -> Color {
    let part = |shift: f64| {
        let away = ((hue + shift).fract() * 6.0 - 3.0).abs() - 1.0;
        (bright * (1.0 - 0.8 + 0.8 * away.clamp(0.0, 1.0))) as f32
    };
    Color::from_rgba(part(0.0), part(2.0 / 3.0), part(1.0 / 3.0), 1.0).unwrap_or(Color::BLACK)
}

fn pointers() -> Canvas {
    let deeds = [Doing::Click, Doing::Type, Doing::Scroll, Doing::Key, Doing::Drag, Doing::Open];
    let size = (WIDTH, 230.0);
    let mut sheet = Canvas::new((3.0 * WIDTH, size.1), DOTS);
    for (at, behind) in [Behind::Bright, Behind::Dark, Behind::Busy].into_iter().enumerate() {
        let mut part = Canvas::new(size, DOTS);
        ground(&mut part, size, behind);
        for (index, doing) in deeds.into_iter().enumerate() {
            let ring = (doing == Doing::Click).then_some(0.45);
            let place = (60.0 + (index % 3) as f64 * 120.0, 20.0 + (index / 3) as f64 * 100.0);
            part.put(&hand::draw(DropLook { doing, ring }, DOTS), place);
        }
        sheet.put(&part, (at as f64 * WIDTH, 0.0));
    }
    sheet
}

/// The menu with each of those that belong to it.
fn menus(taste: Taste) -> Canvas {
    const EACH: f64 = 480.0;
    let height = 700.0;
    let mut sheet = Canvas::new((5.5 * EACH, height), DOTS);
    let behind = if taste.dark { hex(0x24343B) } else { hex(0xE4EAEC) };
    sheet.round(Rect::new(0.0, 0.0, 5.5 * EACH, height), 0.0, behind);
    let now = began() + Duration::from_secs(4);
    for at in 0..5 {
        let mut panel = calm(taste, Some((470.0, 14.0)));
        // As it is allowed, as it is not, without an engine, how much was used, and once it knows their eyes.
        let may_click = [Some(true), Some(false), None, Some(true), Some(true)][at];
        panel.hear(News::State(State { may_click, ..panel.state().clone() }), now);
        if at == 4 {
            let knows = Status { knows: true, knows_here: true, error: 0.07, ..on(Sight::Sees, "usb") };
            tell(&mut panel, service::News::Status(knows), now);
            choose(&mut panel, "Click with my eyes", now);
        }
        panel.open_menu();
        for _ in 0..[4, 5, 6, 10, 15][at] {
            panel.menu_key(Key::Down, now);
        }
        panel.menu_key(Key::Right, now);
        for shown in panel.scene(now) {
            // The fourth one is wide.
            let beside = if at == 4 { 120.0 } else { 0.0 };
            let place = (at as f64 * EACH + beside + shown.rect.x - 450.0, shown.rect.y);
            sheet.put(&shown.view.draw(DOTS), place);
        }
    }
    sheet
}

/// The pages of the first window: which AI, which model, whether it may click, and how it looks when there is no AI at all.
fn starts(taste: Taste) -> Vec<(&'static str, Canvas)> {
    let now = began();
    let around = around(taste);
    let open = |providers| {
        let mut panel = Panel::new(Kept::default(), around.clone(), now);
        panel.hear(News::Providers(providers), now);
        panel
    };
    let draw = |panel: &mut Panel| {
        let shown = panel.scene(now).into_iter().find(|shown| shown.piece == Piece::Start);
        shown.map_or_else(|| Canvas::new((1.0, 1.0), 1.0), |shown| shown.view.draw(DOTS))
    };
    let mut pages = Vec::new();
    let mut panel = open(providers::sample());
    pages.push(("ai", draw(&mut panel)));
    click(&mut panel, Spot::One(0), now);
    pages.push(("model", draw(&mut panel)));
    panel.hear(News::State(State { may_click: Some(false), ..State::default() }), now);
    click(&mut panel, Spot::Go, now);
    // It can be answered by now.
    let later = now + Duration::from_secs(1);
    let shown = panel.scene(later).into_iter().find(|shown| shown.piece == Piece::Start);
    pages.extend(shown.map(|shown| ("click", shown.view.draw(DOTS))));
    pages.push(("nothing", draw(&mut open(providers::usual()))));
    pages
}

fn click(panel: &mut Panel, spot: Spot, now: Instant) {
    click_in(panel, Piece::Start, spot, now);
}

fn click_in(panel: &mut Panel, piece: Piece, spot: Spot, now: Instant) {
    let Some(shown) = panel.scene(now).into_iter().find(|shown| shown.piece == piece) else { return };
    let Some((rect, _)) = shown.view.spots().into_iter().find(|(_, one)| *one == spot) else { return };
    panel.press(piece, rect.middle(), (0.0, 0.0), By::Person, now);
    panel.release(piece, rect.middle(), now);
    panel.left(piece);
}

// Clicking with the eyes.

fn cameras() -> Vec<Camera> {
    let camera = |id: &str, name: &str, is_virtual| Camera { id: id.into(), name: name.into(), is_virtual };
    vec![camera("usb", "USB Camera", false), camera("obs", "OBS Virtual Camera", true)]
}

/// The camera is on, and this comes of it.
fn on(sight: Sight, used: &str) -> Status {
    let (is_on, cameras, used) = (true, cameras(), Some(used.into()));
    Status { sight, is_on, cameras, used, turn: 1, ..Status::default() }
}

fn tell(panel: &mut Panel, news: service::News, now: Instant) {
    panel.hear(News::Eyes(news), now);
}

/// The small window that comes first, with each camera that there can be.
fn eyes_windows(taste: Taste) -> Canvas {
    let now = began() + Duration::from_secs(4);
    let sees = on(Sight::Sees, "usb");
    let loose = Some("USB Camera".to_string());
    let none = Status { cameras: Vec::new(), used: None, ..on(Sight::NoCamera, "") };
    // Whether there is a picture, the list is open, and the desktop is one of Wayland.
    let windows = [
        (sees.clone(), true, false, false),
        (sees, true, true, false),
        (on(Sight::Blind, "usb"), true, false, false),
        (Status { loose, ..on(Sight::Blind, "obs") }, false, false, false),
        (none, false, false, false),
        (on(Sight::Refused, "usb"), false, false, false),
        (on(Sight::Unable, "usb"), false, false, false),
        (on(Sight::Off, "usb"), false, false, true),
    ];
    const GAP: f64 = 24.0;
    let mut pictures = Vec::new();
    for (status, has_picture, is_open, is_wayland) in windows {
        let mut panel = calm(taste, None);
        panel.surround(Surroundings { is_wayland, ..around(taste) });
        choose(&mut panel, "Click with my eyes", now);
        tell(&mut panel, service::News::Status(status), now);
        if has_picture {
            tell(&mut panel, service::News::Mirror(Arc::new(pretend_eyes::face(20))), now);
        }
        if is_open {
            click_in(&mut panel, Piece::Intro, Spot::Cameras, now);
            panel.key(Piece::Intro, Key::Down, Held::default(), now);
        }
        let shown = panel.scene(now).into_iter().find(|shown| shown.piece == Piece::Intro);
        pictures.extend(shown.map(|shown| (shown.view.size(), shown.view.draw(DOTS))));
    }
    let (wide, high) = pictures.first().map_or((1.0, 1.0), |(size, _)| *size);
    let mut sheet = Canvas::new((4.0 * (wide + GAP) + GAP, 2.0 * (high + GAP) + GAP), DOTS);
    sheet.wash(hex(0x6B7678));
    for (at, (_, picture)) in pictures.iter().enumerate() {
        let place = (GAP + (at % 4) as f64 * (wide + GAP), GAP + (at / 4) as f64 * (high + GAP));
        sheet.put(picture, place);
    }
    sheet
}

/// So much smaller are whole screens in their sheet.
const SCREEN: (f64, f64) = (720.0, 450.0);

fn screens(all: Vec<Canvas>, columns: usize) -> Canvas {
    let rows = all.len().div_ceil(columns);
    let mut sheet = Canvas::new((columns as f64 * (SCREEN.0 + 8.0), rows as f64 * (SCREEN.1 + 8.0)), DOTS);
    sheet.wash(hex(0x6B7678));
    for (at, one) in all.into_iter().enumerate() {
        // Points of the screen are half as large here.
        let place = ((at % columns) as f64 * (SCREEN.0 + 8.0), (at / columns) as f64 * (SCREEN.1 + 8.0));
        sheet.put(&one, place);
    }
    sheet
}

/// All that is there, as it lies on the screen, with one pixel for a point.
fn whole(shown: &[Shown], under: impl FnOnce(&mut Canvas)) -> Canvas {
    let mut canvas = Canvas::new((screen().whole.width, screen().whole.height), 1.0);
    under(&mut canvas);
    for one in shown {
        canvas.put_faded(&one.view.draw(1.0), (one.rect.x, one.rect.y), one.opacity);
    }
    canvas
}

/// What is on the dark screen, from the first dot to the result.
fn eyes_lesson() -> Canvas {
    let now = began() + Duration::from_secs(4);
    let dot = Page::Dot { place: [0.72, 0.29], filled: 0.6 };
    let done = |verdict, error| Some((Page::Done { verdict, error }, None));
    let pages = [
        Some((dot, None)),
        Some((Page::Dot { place: [0.5, 0.5], filled: 0.0 }, Some(Hint::KeepStill))),
        Some((Page::Dot { place: [0.5, 0.5], filled: 0.0 }, Some(Hint::Blind))),
        Some((Page::CloseEyes, None)),
        done(Verdict::Good, 0.07),
        done(Verdict::Rough, 0.13),
        done(Verdict::Poor, 0.3),
        Some((Page::Failed, None)),
        None,
    ];
    let page = |page: Option<(Page, Option<Hint>)>| {
        let mut panel = calm(Taste::default(), None);
        choose(&mut panel, "Click with my eyes", now);
        tell(&mut panel, service::News::Status(on(Sight::Sees, "usb")), now);
        click_in(&mut panel, Piece::Intro, Spot::Strong, now);
        match page {
            Some((page, hint)) => tell(&mut panel, service::News::Lesson { page, hint }, now),
            None => tell(&mut panel, service::News::Status(on(Sight::Silent, "usb")), now),
        }
        whole(&panel.scene(now), |_| ())
    };
    screens(pages.into_iter().map(page).collect(), 3)
}

/// An app with some buttons, for the marks.
fn draw_app(canvas: &mut Canvas, taste: Taste) {
    let look = Look::new(taste);
    canvas.wash(look.surface);
    let (wide, high) = (screen().whole.width / 1280.0, screen().whole.height / 720.0);
    for thing in pretend_eyes::things().elements {
        let place = Rect::new((thing.x - 31.0) * wide, (thing.y - 14.0) * high, 62.0 * wide, 28.0 * high);
        crate::pieces::button(canvas, place, &thing.label, false, look, 0.0, true);
    }
}

/// The mark on a button, filled while the eyes are closed, and where nothing can be clicked. Then what can be chosen.
fn eyes_clicks() -> Canvas {
    let now = began() + Duration::from_secs(4);
    let (light, dark) = (Taste::default(), Taste { dark: true, ..Taste::default() });
    let (archive, delete, bold, nothing) = ([0.21, 0.36], [0.79, 0.33], [0.52, 0.76], [0.5, 0.2]);
    type Then = Option<service::News>;
    let deeds: [(Taste, Place, Then); 6] = [
        (light, archive, None),
        (dark, archive, Some(service::News::Armed)),
        (light, nothing, None),
        (dark, bold, None),
        (light, bold, Some(service::News::Clicks(bold))),
        (dark, delete, Some(service::News::Clicks(delete))),
    ];
    let one = |(taste, place, then): (Taste, Place, Then)| {
        let mut panel = calm(taste, None);
        let knows = Status { knows: true, knows_here: true, error: 0.07, ..on(Sight::Sees, "usb") };
        tell(&mut panel, service::News::Status(knows), now);
        choose(&mut panel, "Click with my eyes", now);
        let is_choice = matches!(then, Some(service::News::Clicks(_)));
        let rests = |place| Some(service::News::Rests(place));
        // First it finds out what is there, then they look at it.
        for news in [rests(place), rests(place), then, rests([0.5, 0.45]).filter(|_| is_choice)].into_iter().flatten() {
            tell(&mut panel, news, now);
            for wish in panel.wishes() {
                if let Wish::Act(Act::LookAround(id)) = wish {
                    panel.hear(News::Around { id, things: Some(pretend_eyes::things()) }, now);
                }
            }
        }
        whole(&panel.scene(now), |canvas| draw_app(canvas, taste))
    };
    screens(deeds.into_iter().map(one).collect(), 3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::ORB_MARGIN;

    #[test]
    fn every_scene_shows_the_eye_and_fits_into_its_picture() {
        for scene in scenes() {
            let shown = stage(&scene, Taste::default());
            assert_eq!(shown[0].piece, Piece::Orb, "{}", scene.name);
            for one in &shown {
                let frame = one.rect.grown(-one.view.margin());
                assert!(frame.width <= WIDTH - 2.0 * ORB_MARGIN, "{}: {frame:?}", scene.name);
            }
        }
    }
}
