//! The windows of clicking with the eyes, with a pretended camera and a person who uses the menu, the mouse and the keys.

use crate::chime::Chime;
use crate::choices::Kept;
use crate::lesson::{Main, Note, Page as Shows};
use crate::line::{Held, Key};
use crate::look::Taste;
use crate::menu::Row;
use crate::panel::{By, Panel, Piece, Shown, Surroundings, View, Wish};
use crate::pieces::Spot;
use crate::place::{Rect, Screen};
use crate::state::{Act, News, State};
use eye_core::{Extent, Thing, Things};
use eye_gaze::Place;
use eye_gaze::camera::Camera;
use eye_gaze::lesson::{Hint, Page, Verdict};
use eye_gaze::service::{self, Order, Sight, Status};
use std::time::{Duration, Instant};

const MS: fn(u64) -> Duration = Duration::from_millis;

fn camera(id: &str) -> Camera {
    let name = if id == "obs" { "OBS Virtual Camera" } else { "USB Camera" };
    Camera { id: id.into(), name: name.into(), is_virtual: id == "obs" }
}

/// Somebody at their desk: what they do reaches the panel, and what the panel wants reaches a pretended service.
struct Desk {
    panel: Panel,
    now: Instant,
    /// Who clicks with the mouse.
    by: By,
    /// What the service tells. `sees` is what comes of a camera that is switched on.
    status: Status,
    sees: Sight,
    /// The camera by which it knows their eyes.
    knows: Option<&'static str>,
    orders: Vec<Order>,
    things: Option<Things>,
    looks: usize,
    pressed: Vec<String>,
    looks_at: Option<String>,
    others: Vec<Wish>,
}

fn around() -> Surroundings {
    // A point has one and a half pixels, as on most laptops with Windows.
    let whole = Rect::new(0.0, 0.0, 2880.0, 1620.0);
    let screens = vec![Screen { whole, area: whole, unit: 1.5, dots: 1.5 }];
    Surroundings { screens, taste: Taste::default(), double: MS(500), high: Some(30.0), is_wayland: false }
}

impl Desk {
    fn new(cameras: &[&str]) -> Desk {
        Desk::with(cameras, None, around())
    }

    /// It knows their eyes by the first of the cameras.
    fn known(things: &[(&str, f64, f64)]) -> Desk {
        let mut desk = Desk::with(&["usb", "obs"], Some("usb"), around());
        desk.things = page(things);
        desk.choose(&["Click with my eyes"]);
        desk
    }

    fn with(cameras: &[&str], knows: Option<&'static str>, around: Surroundings) -> Desk {
        let now = Instant::now();
        let mut kept = Kept::default();
        (kept.choices.provider, kept.asked_click) = (Some("claude".into()), true);
        let cameras: Vec<Camera> = cameras.iter().map(|id| camera(id)).collect();
        let mut desk = Desk {
            panel: Panel::new(kept, around, now),
            now,
            by: By::Person,
            status: Status { cameras, ..Status::default() },
            sees: Sight::Sees,
            knows,
            orders: Vec::new(),
            things: None,
            looks: 0,
            pressed: Vec::new(),
            looks_at: None,
            others: Vec::new(),
        };
        desk.panel.hear(News::State(State { may_click: Some(true), ..State::default() }), now);
        desk.tell(|_| ());
        desk
    }

    fn eyes(&mut self, news: service::News) {
        self.panel.hear(News::Eyes(news), self.now);
        self.settle();
    }

    /// Something of the camera has changed.
    fn tell(&mut self, change: impl FnOnce(&mut Status)) {
        let status = &mut self.status;
        change(status);
        let is_there = |id: &String| status.cameras.iter().any(|camera| camera.id == *id);
        if !status.used.as_ref().is_some_and(is_there) {
            status.used = status.cameras.first().map(|camera| camera.id.clone());
        }
        (status.knows, status.knows_here) = (self.knows.is_some(), self.knows == status.used.as_deref());
        status.knows_here &= status.knows;
        status.error = if status.knows_here { 0.07 } else { 0.0 };
        let status = status.clone();
        self.eyes(service::News::Status(status));
    }

    /// What the panel wants is done, until it wants nothing more.
    fn settle(&mut self) {
        loop {
            let wishes = self.panel.wishes();
            if wishes.is_empty() {
                return;
            }
            for wish in wishes {
                match wish {
                    Wish::Act(Act::Eyes(order)) => self.obey(order),
                    Wish::Act(Act::LookAround(id)) => {
                        self.looks += 1;
                        let things = self.things.clone();
                        self.panel.hear(News::Around { id, things }, self.now);
                    }
                    Wish::Act(Act::Press(thing)) => self.pressed.push(thing.label),
                    Wish::Act(Act::LooksAt(thing)) => self.looks_at = thing.map(|thing| thing.label),
                    other => self.others.push(other),
                }
            }
        }
    }

    fn obey(&mut self, order: Order) {
        self.orders.push(order.clone());
        let sees = self.sees;
        match order {
            Order::Start if self.status.is_on && self.status.sight == sees => {}
            Order::Start => self.tell(|status| {
                (status.is_on, status.sight) = (true, if status.cameras.is_empty() { Sight::NoCamera } else { sees });
                status.turn += 1;
            }),
            Order::Stop => self.tell(|status| (status.is_on, status.sight) = (false, Sight::Off)),
            Order::Choose(id) => self.tell(|status| (status.used, status.turn) = (Some(id), status.turn + 1)),
            Order::Leave { keep: true } => {
                self.knows = Some("usb");
                self.tell(|_| ());
            }
            Order::Forget => {
                self.knows = None;
                self.tell(|_| ());
            }
            Order::Look => self.tell(|_| ()),
            _ => {}
        }
    }

    fn count(&self, order: &Order) -> usize {
        self.orders.iter().filter(|one| *one == order).count()
    }

    fn wait(&mut self, time: u64) {
        let end = self.now + MS(time);
        while let Some(next) = self.panel.next(self.now).filter(|next| *next <= end) {
            self.now = next.max(self.now + Duration::from_micros(1));
            self.panel.wake(self.now);
            self.settle();
        }
        self.now = end;
        self.panel.wake(self.now);
        self.settle();
    }

    // What the person sees and does.

    fn pieces(&mut self) -> Vec<Piece> {
        self.panel.scene(self.now).iter().map(|shown| shown.piece).collect()
    }

    fn find(&mut self, piece: Piece) -> Option<Shown> {
        self.panel.scene(self.now).into_iter().find(|shown| shown.piece == piece)
    }

    fn intro(&mut self) -> crate::lesson::Intro {
        let Some(View::Intro(intro)) = self.find(Piece::Intro).map(|shown| shown.view) else {
            panic!("no small window")
        };
        *intro
    }

    fn hint(&mut self) -> String {
        self.intro().hint.unwrap_or_default()
    }

    /// The title, the text and the buttons on the dark screen.
    fn words(&mut self) -> (String, String, Vec<&'static str>) {
        let Some(View::Dark(dark)) = self.find(Piece::Lesson).map(|shown| shown.view) else { panic!("it is not dark") };
        let Shows::Words { title, text, weak, strong } = dark.page else { panic!("there are no words") };
        (title, text, weak.into_iter().chain(strong).collect())
    }

    /// False when it cannot be pressed.
    fn click(&mut self, piece: Piece, spot: Spot) -> bool {
        let shown = self.find(piece).unwrap_or_else(|| panic!("{piece:?} is not there"));
        let Some((rect, _)) = shown.view.spots().into_iter().find(|(_, one)| *one == spot) else { return false };
        let margin = shown.view.margin();
        let mut at = rect.moved(margin, margin).middle();
        if spot == Spot::Back {
            // Beside everything.
            at = (rect.x + 5.0, rect.y + 5.0);
        }
        self.panel.moved(piece, at, (0.0, 0.0), self.now);
        self.panel.press(piece, at, (0.0, 0.0), self.by, self.now);
        self.panel.release(piece, at, self.now);
        self.settle();
        true
    }

    fn key(&mut self, piece: Piece, key: Key) {
        self.panel.key(piece, key, Held::default(), self.now);
        self.settle();
    }

    fn rows(&mut self, piece: Piece) -> Vec<Row> {
        let Some(View::List(list)) = self.find(piece).map(|shown| shown.view) else { panic!("no menu") };
        list.rows
    }

    fn choose(&mut self, path: &[&str]) {
        self.panel.open_menu();
        self.settle();
        for (depth, name) in path.iter().enumerate() {
            let piece = if depth == 0 { Piece::Menu } else { Piece::Submenu };
            let is_it =
                |row: &Row| matches!(row, Row::Does { name: one, .. } | Row::Opens { name: one, .. } if one == name);
            let rows = self.rows(piece);
            let index = rows.iter().position(is_it).unwrap_or_else(|| panic!("no {name} in {rows:?}"));
            assert!(self.click(piece, Spot::One(index)));
        }
        assert!(!self.panel.has_menu());
    }

    /// Whether this line of the menu has a tick. None: there is no such line.
    fn ticks(&mut self, line: &str) -> Option<bool> {
        self.panel.open_menu();
        let rows = self.rows(Piece::Menu);
        self.panel.close_menu();
        rows.into_iter().find_map(|row| match row {
            Row::Does { name, is_on, .. } if name == line => Some(is_on),
            _ => None,
        })
    }

    /// The names of the cameras in the menu, with a tick at the one that is used.
    fn cameras(&mut self) -> Vec<String> {
        self.panel.open_menu();
        let index =
            self.rows(Piece::Menu).iter().position(|row| matches!(row, Row::Opens { name, .. } if name == "Camera"));
        self.click(Piece::Menu, Spot::One(index.expect("the cameras are in the menu")));
        let rows = self.rows(Piece::Submenu);
        self.panel.close_menu();
        let line = |row| match row {
            Row::Does { name, is_on, .. } => format!("{}{name}", if is_on { "[x] " } else { "" }),
            Row::Reads(name) => name,
            other => panic!("{other:?}"),
        };
        rows.into_iter().map(line).collect()
    }

    // What the camera sees. Places in points of a screen of 1920 by 1080.

    fn looks(&mut self, x: f64, y: f64) {
        self.eyes(service::News::Rests(place(x, y)));
    }

    fn blinks(&mut self, x: f64, y: f64) {
        self.looks(x, y);
        self.eyes(service::News::Armed);
        self.eyes(service::News::Clicks(place(x, y)));
    }

    fn lesson(&mut self, page: Page) {
        self.eyes(service::News::Lesson { page, hint: None });
    }

    fn choice(&mut self) -> crate::clicks::Large {
        let Some(View::Large(large)) = self.find(Piece::Choice).map(|shown| shown.view) else {
            panic!("nothing to choose")
        };
        *large
    }
}

fn place(x: f64, y: f64) -> Place {
    [x / 1920.0, y / 1080.0]
}

/// Buttons with their middles there on the screen. The picture of the engine is smaller.
fn page(things: &[(&str, f64, f64)]) -> Option<Things> {
    let part = 1280.0 / 1920.0;
    let one = |(id, (label, x, y)): (u64, &(&str, f64, f64))| Thing {
        id,
        role: "button".into(),
        label: label.to_string(),
        x: x * part,
        y: y * part,
        w: 60.0,
        h: 20.0,
        enabled: true,
        ..Thing::default()
    };
    let elements = (1..).zip(things).map(one).collect();
    Some(Things { app: "Mail".into(), elements, picture: Some(Extent { w: 1280.0, h: 720.0 }), ..Things::default() })
}

const BOLD: &[(&str, f64, f64)] = &[("Bold", 300.0, 300.0), ("Italic", 380.0, 300.0), ("Underline", 460.0, 300.0)];

// The switch and the small window.

/// This is what happened on the Mac on 25 December 2026: the camera was switched off behind the open window, which then waited
/// for ever.
#[test]
fn choosing_it_twice_does_not_switch_the_camera_off_behind_the_window() {
    let mut desk = Desk::new(&["usb"]);
    desk.choose(&["Click with my eyes"]);
    assert!(desk.pieces().contains(&Piece::Intro) && desk.status.is_on);
    desk.others.clear();
    for _ in 0..3 {
        desk.choose(&["Click with my eyes"]);
        assert_eq!((desk.count(&Order::Stop), desk.status.is_on), (0, true));
        assert_eq!(desk.others, [Wish::Forward, Wish::Keys(Piece::Intro)], "it comes to the front");
        desk.others.clear();
    }
    assert_eq!(desk.intro().main, Main::Start { can: true });
    assert_eq!(desk.ticks("Click with my eyes"), Some(false), "nothing can be clicked with the eyes yet");
    desk.click(Piece::Intro, Spot::Weak);
    assert!(!desk.pieces().contains(&Piece::Intro) && !desk.status.is_on, "Not now switches the camera off");
}

#[test]
fn it_is_off_until_somebody_wants_it_and_that_is_not_kept() {
    let mut desk = Desk::with(&["usb"], Some("usb"), around());
    desk.wait(60_000);
    desk.looks(300.0, 300.0);
    assert!(desk.orders.is_empty() && desk.looks == 0 && !desk.pieces().contains(&Piece::Mark));
    assert_eq!(desk.ticks("Click with my eyes"), Some(false));
    desk.choose(&["Click with my eyes"]);
    assert_eq!((desk.status.is_on, desk.ticks("Click with my eyes")), (true, Some(true)));
    assert!(!desk.others.iter().any(|wish| matches!(wish, Wish::Save(_))), "it is off again after the next start");
    desk.choose(&["Click with my eyes"]);
    assert_eq!((desk.status.is_on, desk.ticks("Click with my eyes")), (false, Some(false)));
}

/// The window is of use without a camera, and goes on by itself when one is plugged in.
#[test]
fn the_window_waits_for_a_camera() {
    let mut desk = Desk::new(&[]);
    desk.choose(&["Click with my eyes"]);
    assert!(desk.hint().starts_with("No camera is connected."), "{}", desk.hint());
    assert_eq!(desk.intro().main, Main::Start { can: false });
    assert!(!desk.click(Piece::Intro, Spot::Strong) && !desk.click(Piece::Intro, Spot::Cameras));
    assert_eq!(desk.cameras(), ["No camera is connected"]);
    desk.wait(60_000);
    assert!(desk.pieces().contains(&Piece::Intro) && desk.status.is_on);
    desk.tell(|status| {
        (status.cameras, status.sight, status.turn) = (vec![camera("usb")], Sight::Sees, status.turn + 1);
    });
    assert_eq!((desk.hint().as_str(), desk.intro().main), ("", Main::Start { can: true }));
    assert_eq!(desk.cameras(), ["[x] USB Camera"]);
}

/// As in Zoom: choosing another one shows it at once, and it is kept.
#[test]
fn another_camera_can_be_chosen_in_the_window_and_in_the_menu() {
    let mut desk = Desk::new(&["usb", "obs"]);
    desk.choose(&["Click with my eyes"]);
    assert_eq!(desk.intro().cameras, ["USB Camera", "OBS Virtual Camera"]);
    desk.click(Piece::Intro, Spot::Cameras);
    // The whole window closes the list, and only its rows choose.
    desk.click(Piece::Intro, Spot::Back);
    assert_eq!(desk.intro().list, None);
    desk.click(Piece::Intro, Spot::Cameras);
    desk.click(Piece::Intro, Spot::One(1));
    assert_eq!((desk.intro().used, desk.intro().list), (Some(1), None));
    assert_eq!(desk.panel.kept().camera.as_deref(), Some("obs"));
    assert!(desk.others.contains(&Wish::Save(desk.panel.kept().clone())));
    desk.choose(&["Camera", "USB Camera"]);
    assert_eq!((desk.intro().used, desk.panel.kept().camera.as_deref()), (Some(0), Some("usb")));
    // The keys can do it too.
    for key in [Key::Down, Key::Down, Key::Enter] {
        desk.key(Piece::Intro, key);
    }
    assert_eq!(desk.intro().used, Some(1));
}

#[test]
fn choosing_a_camera_in_the_menu_switches_nothing_on() {
    let mut desk = Desk::new(&["usb", "obs"]);
    assert_eq!(desk.cameras(), ["[x] USB Camera", "OBS Virtual Camera"]);
    desk.choose(&["Camera", "OBS Virtual Camera"]);
    assert_eq!(desk.cameras(), ["USB Camera", "[x] OBS Virtual Camera"]);
    assert_eq!((desk.count(&Order::Start), desk.pieces().contains(&Piece::Intro)), (0, false));
}

#[test]
fn a_camera_that_is_plugged_in_shows_up_in_the_open_menu() {
    let mut desk = Desk::new(&[]);
    desk.panel.open_menu();
    let rows = desk.rows(Piece::Menu);
    let index =
        rows.iter().position(|row| matches!(row, Row::Opens { name, .. } if name == "Camera")).expect("it is there");
    desk.click(Piece::Menu, Spot::One(index));
    assert_eq!(desk.rows(Piece::Submenu), [Row::Reads("No camera is connected".into())]);
    desk.tell(|status| status.cameras.push(camera("usb")));
    let usb = Row::Does { name: "USB Camera".into(), is_on: true, is_grey: false };
    assert_eq!(desk.rows(Piece::Submenu), [usb]);
    assert_eq!(desk.rows(Piece::Menu).len(), rows.len());
}

#[test]
fn it_says_what_is_wrong_and_what_to_do() {
    let mut desk = Desk::new(&["usb", "obs"]);
    desk.choose(&["Click with my eyes"]);
    let mut hint = |sight| {
        desk.tell(|status| status.sight = sight);
        (desk.hint(), desk.intro().main)
    };
    let cannot = Main::Start { can: false };
    assert_eq!(hint(Sight::Starting), ("Starting USB Camera.".into(), cannot));
    assert!(hint(Sight::Silent).0.starts_with("No picture comes from USB Camera."));
    assert!(hint(Sight::Blind).0.contains("your face is in the picture"));
    let (says, main) = hint(Sight::Unable);
    assert!(says.contains("cannot follow eyes") && main == Main::Nothing, "{says}");
    desk.tell(|status| (status.used, status.sight) = (Some("obs".into()), Sight::Blind));
    assert!(desk.hint().contains("press Start Virtual Camera"), "{}", desk.hint());
    let told =
        |system| super::hint(&Status { sight: Sight::Refused, ..Status::default() }, false, system).unwrap_or_default();
    assert!(told(eye_core::System::Windows).contains("Privacy & security, Camera"));
    assert!(told(eye_core::System::Linux).contains("group “video”"));
}

#[test]
fn whoever_did_not_allow_the_camera_can_do_it_and_go_on() {
    let mut desk = Desk::new(&["usb"]);
    desk.sees = Sight::Refused;
    desk.choose(&["Click with my eyes"]);
    if desk.intro().main == Main::Settings {
        desk.click(Piece::Intro, Spot::Strong);
        assert!(desk.others.contains(&Wish::CameraSettings));
    }
    // They have allowed it and come back to the window.
    desk.sees = Sight::Sees;
    desk.panel.keys(Piece::Intro, true);
    desk.settle();
    assert_eq!(desk.intro().main, Main::Start { can: true });
}

/// A real webcam did this 58 times in a minute, on a hub that it shared with a mouse and a receiver.
#[test]
fn a_camera_that_comes_and_goes_is_told() {
    let mut desk = Desk::new(&["obs"]);
    desk.choose(&["Click with my eyes"]);
    desk.tell(|status| (status.loose, status.sight) = (Some("USB Camera".into()), Sight::Blind));
    assert!(desk.intro().loose.is_some_and(|loose| loose.contains("not into a hub")));
    desk.tell(|status| (status.cameras, status.sight) = (Vec::new(), Sight::NoCamera));
    assert!(desk.hint().starts_with("USB Camera keeps losing its connection."));
    assert_eq!(desk.intro().loose, None, "it is not said twice");
}

/// On Wayland nobody tells where the buttons are, so the camera stays off.
#[test]
fn on_wayland_it_says_that_it_cannot_work() {
    let mut desk = Desk::with(&["usb"], Some("usb"), Surroundings { is_wayland: true, ..around() });
    desk.choose(&["Click with my eyes"]);
    assert!(desk.hint().contains("Wayland") && desk.intro().main == Main::Nothing);
    desk.key(Piece::Intro, Key::Enter);
    desk.panel.keys(Piece::Intro, true);
    desk.settle();
    assert!(
        desk.count(&Order::Start) == 0 && !desk.panel.scene(desk.now).iter().any(|shown| shown.piece == Piece::Lesson)
    );
    desk.click(Piece::Intro, Spot::Weak);
    assert!(!desk.pieces().contains(&Piece::Intro));
}

/// The engine clicks for the AI. It must not switch a camera on, nor make the screen dark.
#[test]
fn clicks_of_programs_do_not_count() {
    let mut desk = Desk::new(&["usb", "obs"]);
    desk.choose(&["Click with my eyes"]);
    desk.by = By::Engine;
    for spot in [Spot::Strong, Spot::Weak, Spot::Cameras] {
        desk.click(Piece::Intro, spot);
    }
    assert!(desk.pieces().contains(&Piece::Intro) && desk.intro().list.is_none());
    desk.panel.open_menu();
    for index in 0..desk.rows(Piece::Menu).len() {
        desk.click(Piece::Menu, Spot::One(index));
    }
    desk.panel.close_menu();
    assert_eq!((desk.count(&Order::Start), desk.count(&Order::Stop), desk.count(&Order::Forget)), (1, 0, 0));
}

#[test]
fn without_an_ai_it_asks_for_one_first() {
    let mut desk = Desk::new(&["usb"]);
    desk.panel = Panel::new(Kept::default(), around(), desk.now);
    desk.panel.close_start();
    desk.choose(&["Click with my eyes"]);
    assert!(desk.orders.is_empty() && desk.others.contains(&Wish::Keys(Piece::Start)));
}

// The dark screen.

fn started() -> Desk {
    let mut desk = Desk::new(&["usb", "obs"]);
    desk.choose(&["Click with my eyes"]);
    desk.click(Piece::Intro, Spot::Strong);
    desk
}

const DOT: Page = Page::Dot { place: [0.06, 0.08], filled: 0.5 };

#[test]
fn only_start_makes_the_screen_dark_and_then_nothing_else_is_there() {
    let mut desk = Desk::new(&["usb"]);
    desk.choose(&["Click with my eyes"]);
    assert!(!desk.pieces().contains(&Piece::Lesson));
    desk.click(Piece::Intro, Spot::Strong);
    assert_eq!(desk.orders.last(), Some(&Order::Teach { aspect: 16.0 / 9.0 }));
    assert_eq!(desk.count(&Order::Mirror(false)), 1);
    assert!(desk.others.contains(&Wish::Keys(Piece::Lesson)));
    assert_eq!(desk.pieces(), [Piece::Lesson]);
    let dark = desk.find(Piece::Lesson).expect("it is dark");
    assert_eq!(dark.rect, Rect::new(0.0, 0.0, 1920.0, 1080.0), "all of it, also the taskbar");
    desk.lesson(DOT);
    assert_eq!(desk.pieces(), [Piece::Lesson, Piece::Dot]);
    let dot = desk.find(Piece::Dot).expect("a dot").rect.middle();
    assert!((dot.0 - 0.06 * 1920.0).abs() < 1e-6 && (dot.1 - 0.08 * 1080.0).abs() < 1e-6);
    assert_eq!(desk.find(Piece::Lesson), Some(dark), "only the dot is drawn anew");
    // The AI says something meanwhile.
    let state = State { problem: Some("No connection".into()), ..State::default() };
    desk.panel.hear(News::State(state), desk.now);
    assert_eq!(desk.pieces(), [Piece::Lesson, Piece::Dot]);
    desk.lesson(Page::CloseEyes);
    assert_eq!(desk.words().0, "Now close both eyes");
    desk.eyes(service::News::OpenEyes);
    assert!(desk.others.contains(&Wish::Chime(Chime::Open)));
}

#[test]
fn esc_ends_it_at_any_time() {
    let pages = [None, Some(DOT), Some(Page::CloseEyes), Some(Page::Failed)];
    for page in pages {
        for is_told_by_the_system in [true, false] {
            let mut desk = started();
            page.into_iter().for_each(|page| desk.lesson(page));
            if is_told_by_the_system {
                // The window has not got the keyboard.
                desk.panel.hear(News::Escape, desk.now);
                desk.settle();
            } else {
                desk.key(Piece::Lesson, Key::Escape);
            }
            assert!(!desk.pieces().contains(&Piece::Lesson), "{page:?}");
            assert_eq!((desk.count(&Order::Leave { keep: false }), desk.status.is_on), (1, false));
        }
    }
    // At any other time it belongs to others.
    let mut desk = Desk::new(&["usb"]);
    desk.choose(&["Click with my eyes"]);
    desk.panel.hear(News::Escape, desk.now);
    assert!(desk.pieces().contains(&Piece::Intro));
    desk.key(Piece::Intro, Key::Escape);
    assert!(!desk.pieces().contains(&Piece::Intro) && !desk.status.is_on);
}

#[test]
fn a_camera_that_stops_in_the_middle_is_told() {
    let changes: [fn(&mut Status); 4] = [
        |status| status.turn += 1,
        |status| status.sight = Sight::NoCamera,
        |status| status.sight = Sight::Silent,
        |status| (status.loose, status.turn) = (Some("USB Camera".into()), status.turn + 1),
    ];
    for (number, change) in changes.into_iter().enumerate() {
        let mut desk = started();
        desk.lesson(DOT);
        desk.tell(change);
        let (title, text, buttons) = desk.words();
        assert_eq!((title.as_str(), &buttons[..]), ("The camera has stopped", &["Close"][..]), "{number}");
        assert_eq!(text.contains("hub"), number == 3, "{text}");
        assert_eq!(desk.pieces(), [Piece::Lesson]);
        desk.click(Piece::Lesson, Spot::Strong);
        assert!(!desk.pieces().contains(&Piece::Lesson) && !desk.status.is_on);
    }
}

#[test]
fn nobody_is_left_in_front_of_a_dark_screen() {
    let mut desk = started();
    desk.wait(5_000);
    assert_eq!(desk.pieces(), [Piece::Lesson]);
    desk.wait(2_000);
    assert_eq!(desk.words().0, "The camera has stopped", "no dot has come");

    let mut desk = started();
    desk.eyes(service::News::Lesson { page: DOT, hint: Some(Hint::Blind) });
    desk.wait(60_000);
    let Some(View::Dark(dark)) = desk.find(Piece::Lesson).map(|shown| shown.view) else { panic!("it is dark") };
    assert!(matches!(dark.page, Shows::Dots { note: Some(_) }), "it waits for them, and says so");
    desk.click(Piece::Lesson, Spot::Weak);
    assert!(!desk.status.is_on, "whoever cannot press Esc can click");
}

/// What is said while it cannot see them lies beside the dot that they are to find again.
#[test]
fn the_note_does_not_cover_the_dot() {
    let mut desk = started();
    for y in [0.08, 0.18, 0.29, 0.4, 0.5, 0.6, 0.71, 0.84, 0.92] {
        desk.eyes(service::News::Lesson { page: Page::Dot { place: [0.5, y], filled: 0.0 }, hint: Some(Hint::Blind) });
        let dot = desk.find(Piece::Dot).expect("a dot").rect;
        let Some(View::Dark(dark)) = desk.find(Piece::Lesson).map(|shown| shown.view) else { panic!("it is dark") };
        let Shows::Dots { note: Some(Note::Blind { y: note }) } = dark.page else { panic!("no note") };
        let words = Rect::new(660.0, note - 30.0, 600.0, 130.0);
        assert_eq!(words.shares(&dot), 0.0, "{y}");
    }
}

/// It stands under the dot, or above one at the lower edge, and never beyond the screen.
#[test]
fn keep_still_is_said_beside_the_dot() {
    let mut desk = started();
    for place in [[0.5, 0.5], [0.06, 0.08], [0.94, 0.92]] {
        desk.eyes(service::News::Lesson { page: Page::Dot { place, filled: 0.0 }, hint: Some(Hint::KeepStill) });
        let dot = desk.find(Piece::Dot).expect("a dot").rect;
        let Some(View::Dark(dark)) = desk.find(Piece::Lesson).map(|shown| shown.view) else { panic!("it is dark") };
        let Shows::Dots { note: Some(Note::KeepStill { at: (x, y) }) } = dark.page else { panic!("no words") };
        let words = Rect::new(x - 240.0, y - 20.0, 480.0, 40.0);
        assert_eq!(words.shares(&dot), 0.0, "{place:?}");
        assert!(x >= 260.0 && x <= dark.size.0 - 260.0 && y > 20.0 && y < dark.size.1 - 20.0, "{place:?}");
        assert!(dark.spots().is_empty(), "there is nothing to click");
    }
}

#[test]
fn the_result_is_told_in_plain_words() {
    let mut desk = started();
    let mut done = |verdict, error| {
        desk.lesson(Page::Done { verdict, error });
        desk.words()
    };
    let (title, text, buttons) = done(Verdict::Good, 0.07);
    assert_eq!((title.as_str(), &buttons[..]), ("It knows your eyes", &["Once more", "Use it"][..]));
    assert!(text.contains("within about 2 cm"), "{text}");
    let (title, text, _) = done(Verdict::Rough, 0.13);
    assert!(title.contains("roughly") && text.contains("within about 4 cm") && text.contains("show you a choice"));
    let (_, text, buttons) = done(Verdict::Poor, 0.3);
    assert!(text.contains("Put a light in front of you") && buttons == ["Not now", "Once more"], "{text}");
    desk.lesson(Page::Failed);
    assert_eq!(desk.words().2, ["Not now", "Once more"]);
    assert_eq!(super::far(0.07, None), "within about 7 % of the screen's height");
}

#[test]
fn what_it_has_learnt_is_used_or_not_or_learnt_once_more() {
    let good = Page::Done { verdict: Verdict::Good, error: 0.07 };
    let mut desk = started();
    desk.lesson(good);
    desk.click(Piece::Lesson, Spot::Weak);
    assert_eq!(desk.pieces(), [Piece::Lesson], "once more");
    assert_eq!(desk.orders.iter().filter(|order| matches!(order, Order::Teach { .. })).count(), 2);
    desk.lesson(good);
    desk.things = page(&[("Archive", 300.0, 300.0)]);
    desk.click(Piece::Lesson, Spot::Strong);
    assert_eq!((desk.count(&Order::Leave { keep: true }), desk.count(&Order::Stop)), (1, 0));
    assert_eq!(desk.ticks("Click with my eyes"), Some(true));
    desk.blinks(300.0, 300.0);
    assert_eq!(desk.pressed, ["Archive"]);
}

// Once it knows their eyes.

/// Each camera stands elsewhere, so what was learnt by one is of no use for another.
#[test]
fn what_it_learnt_belongs_to_one_camera() {
    let mut desk = Desk::known(&[]);
    assert!(!desk.pieces().contains(&Piece::Intro) && desk.status.is_on, "it knows their eyes by this one");
    desk.choose(&["Camera", "OBS Virtual Camera"]);
    assert!(desk.pieces().contains(&Piece::Intro), "and not by the other one");
    desk.click(Piece::Intro, Spot::Weak);
    desk.choose(&["Camera", "USB Camera"]);
    assert!(!desk.status.is_on && !desk.pieces().contains(&Piece::Intro));
    assert_eq!((desk.ticks("Teach it my eyes again..."), desk.ticks("Forget my eyes")), (Some(false), Some(false)));
    desk.choose(&["Teach it my eyes again..."]);
    assert!(desk.pieces().contains(&Piece::Intro));
    desk.choose(&["Forget my eyes"]);
    assert!(desk.count(&Order::Forget) == 1 && !desk.status.is_on && !desk.pieces().contains(&Piece::Intro));
    assert_eq!(desk.ticks("Forget my eyes"), None);
}

/// They know that it knows their eyes. So the window only says what is wrong, and goes when that is over.
#[test]
fn a_camera_that_is_missing_is_told_and_then_it_goes_on_by_itself() {
    let mut desk = Desk::with(&[], Some("usb"), around());
    desk.choose(&["Click with my eyes"]);
    desk.wait(1_000);
    assert!(desk.hint().starts_with("No camera is connected."));
    desk.tell(|status| {
        (status.cameras, status.sight, status.turn) = (vec![camera("usb")], Sight::Sees, status.turn + 1);
    });
    assert!(!desk.pieces().contains(&Piece::Intro));
    assert_eq!((desk.count(&Order::Stop), desk.ticks("Click with my eyes")), (0, Some(true)));
    desk.things = page(&[("Archive", 300.0, 300.0)]);
    desk.blinks(300.0, 300.0);
    assert_eq!(desk.pressed, ["Archive"]);
}

#[test]
fn while_the_window_is_open_nothing_is_clicked() {
    let mut desk = Desk::known(&[("Archive", 300.0, 300.0)]);
    desk.choose(&["Teach it my eyes again..."]);
    desk.blinks(300.0, 300.0);
    assert!(desk.pressed.is_empty() && !desk.pieces().contains(&Piece::Mark));
}

// Clicking.

#[test]
fn what_they_look_at_is_marked_and_a_blink_clicks_it() {
    let mut desk = Desk::known(&[("Archive", 300.0, 300.0), ("Reply", 1500.0, 300.0)]);
    desk.looks(330.0, 340.0);
    desk.looks(330.0, 340.0);
    let mark = desk.find(Piece::Mark).expect("a mark");
    assert!(mark.piece.is_only_seen(), "clicks go through it");
    let around = mark.rect.grown(-mark.view.margin());
    assert!((around.x - 255.0).abs() < 1e-6 && (around.width - 90.0).abs() < 1e-6, "{around:?}");
    assert_eq!(desk.looks_at.as_deref(), Some("Archive"), "“click this” means it");
    desk.eyes(service::News::Armed);
    assert!(desk.others.contains(&Wish::Chime(Chime::Tap)));
    assert_ne!(desk.find(Piece::Mark).expect("a mark").view, mark.view, "it fills");
    assert!(desk.pressed.is_empty(), "it counts when they open their eyes");
    desk.eyes(service::News::Clicks(place(330.0, 340.0)));
    assert_eq!(desk.pressed, ["Archive"]);
    // Now it knows a little better where they look.
    let learnt = desk.orders.iter().find_map(|order| match order {
        Order::Correct { guess, real, trust } => Some((*guess, *real, *trust)),
        _ => None,
    });
    let (guess, real, trust) = learnt.expect("it learns");
    assert_eq!((guess, trust), (place(330.0, 340.0), 0.1));
    assert!((real[0] - 300.0 / 1920.0).abs() < 1e-6 && (real[1] - 300.0 / 1080.0).abs() < 1e-6);
    // Nothing can be clicked there.
    desk.looks(960.0, 900.0);
    let dot = desk.find(Piece::Mark).expect("a faint dot").rect.middle();
    assert!((dot.0 - 960.0).abs() < 1e-6 && desk.looks_at.is_none());
    desk.eyes(service::News::Lost);
    assert!(!desk.pieces().contains(&Piece::Mark));
}

#[test]
fn when_several_could_be_meant_they_are_shown_large() {
    let mut desk = Desk::known(BOLD);
    desk.blinks(370.0, 320.0);
    assert!(desk.pressed.is_empty() && !desk.pieces().contains(&Piece::Mark));
    let choice = desk.choice();
    let mut labels = choice.labels.clone();
    labels.sort();
    assert_eq!(labels, ["Bold", "Italic", "Underline"]);
    let number = choice.labels.iter().position(|label| label == "Underline").expect("it is there");
    // A webcam is beside it by a good deal.
    let (x, y) = choice.frames[number].middle();
    desk.looks(x + 40.0, y - 50.0);
    assert_eq!(desk.choice().lit, Some(number));
    desk.blinks(x + 40.0, y - 50.0);
    assert_eq!(desk.pressed, ["Underline"]);
    assert!(!desk.pieces().contains(&Piece::Choice));
    let is_sure = |order: &Order| matches!(order, Order::Correct { guess, trust, .. } if *trust == 0.35 && *guess == place(370.0, 320.0));
    assert!(desk.orders.iter().any(is_sure), "now it is certain where they looked at first");
}

#[test]
fn the_large_ones_can_be_clicked_as_usual_or_left() {
    let mut desk = Desk::known(BOLD);
    desk.blinks(370.0, 320.0);
    desk.by = By::Engine;
    desk.click(Piece::Choice, Spot::One(0));
    assert!(desk.pieces().contains(&Piece::Choice) && desk.pressed.is_empty());
    desk.by = By::Person;
    let first = desk.choice().labels[0].clone();
    desk.click(Piece::Choice, Spot::One(0));
    assert_eq!(desk.pressed, [first]);
    desk.blinks(370.0, 320.0);
    desk.click(Piece::Choice, Spot::Back);
    assert!(!desk.pieces().contains(&Piece::Choice));
    desk.blinks(370.0, 320.0);
    desk.wait(12_100);
    assert!(!desk.pieces().contains(&Piece::Choice) && desk.pressed.len() == 1, "nobody has wanted one");
}

#[test]
fn what_is_hard_to_take_back_needs_two_blinks() {
    let mut desk = Desk::known(&[("Delete", 300.0, 300.0)]);
    desk.blinks(300.0, 300.0);
    assert_eq!((desk.pressed.len(), desk.choice().labels), (0, vec!["Delete".to_string()]));
    // Looking away and blinking leaves it.
    desk.blinks(100.0, 1000.0);
    assert!(!desk.pieces().contains(&Piece::Choice) && desk.pressed.is_empty());
    desk.blinks(300.0, 300.0);
    desk.blinks(960.0, 540.0);
    assert_eq!(desk.pressed, ["Delete"]);
}

#[test]
fn what_has_gone_meanwhile_is_not_clicked() {
    let mut desk = Desk::known(&[("Archive", 300.0, 300.0)]);
    desk.looks(300.0, 300.0);
    desk.things = page(&[]);
    desk.blinks(300.0, 300.0);
    assert!(desk.pressed.is_empty());
}

/// Each reading costs the app in front a little.
#[test]
fn the_app_is_asked_rarely_and_once_more_before_a_click() {
    let mut desk = Desk::known(&[("Archive", 300.0, 300.0)]);
    for _ in 0..300 {
        desk.looks(300.0, 300.0);
        desk.wait(33);
    }
    assert!((4..=6).contains(&desk.looks), "{} times in ten seconds", desk.looks);
    let before = desk.looks;
    desk.blinks(300.0, 300.0);
    assert!(desk.looks > before && desk.pressed == ["Archive"]);
    desk.eyes(service::News::Lost);
    let before = desk.looks;
    desk.wait(30_000);
    assert_eq!(desk.looks, before, "nobody looks at the screen");
}

#[test]
fn a_click_that_would_come_late_does_not_come() {
    let mut desk = Desk::known(&[("Archive", 300.0, 300.0)]);
    desk.looks(300.0, 300.0);
    desk.panel.hear(News::Eyes(service::News::Clicks(place(300.0, 300.0))), desk.now);
    let id = desk.panel.wishes().into_iter().find_map(|wish| match wish {
        Wish::Act(Act::LookAround(id)) => Some(id),
        _ => None,
    });
    desk.now += MS(4_000);
    desk.panel.hear(News::Around { id: id.expect("it looks"), things: desk.things.clone() }, desk.now);
    desk.settle();
    assert!(desk.pressed.is_empty(), "the app was so slow that they look elsewhere by now");
}

/// The same as for spoken orders: the hands say why not. And here is where they can be allowed to.
#[test]
fn it_asks_whether_it_may_click_when_it_may_not() {
    let mut desk = Desk::known(&[("Archive", 300.0, 300.0)]);
    desk.panel.hear(News::State(State { may_click: Some(false), ..State::default() }), desk.now);
    desk.settle();
    assert!(!desk.pieces().contains(&Piece::Start));
    desk.blinks(300.0, 300.0);
    assert_eq!(desk.pressed, ["Archive"], "the hands know best whether they may");
    desk.wait(2_000);
    assert!(desk.pieces().contains(&Piece::Start));
    desk.click(Piece::Start, Spot::Strong);
    assert!(desk.others.contains(&Wish::Act(Act::MayClick(true))));
}

#[test]
fn switched_off_nothing_is_marked_or_meant_any_more() {
    let mut desk = Desk::known(BOLD);
    desk.looks(300.0, 300.0);
    desk.looks(300.0, 300.0);
    assert!(desk.looks_at.is_some());
    desk.blinks(370.0, 320.0);
    desk.choose(&["Click with my eyes"]);
    let pieces = desk.pieces();
    assert!(!pieces.contains(&Piece::Mark) && !pieces.contains(&Piece::Choice) && desk.looks_at.is_none());
    desk.looks(300.0, 300.0);
    assert!(!desk.pieces().contains(&Piece::Mark));
}
