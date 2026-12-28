//! The real windows: they show what the panel says and tell it what the person does.

use crate::choices::Store;
use crate::hand::Following;
use crate::line::{Held, Key};
use crate::orb;
use crate::panel::{By, Panel, Piece, Shown, Surroundings, Wish};
use crate::place::Rect;
use crate::providers;
use crate::stage::Stage;
use crate::state::{Act, Mode, News};
use crate::system::{self, Pane};
use parts::Tell;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as Pressed, ModifiersState, NamedKey};
use winit::window::{CursorIcon, WindowId};

/// The rest of the program, as the windows see it.
pub struct Rest {
    /// Does what the person wants. It must not wait for anything.
    pub act: Box<dyn FnMut(Act)>,
    /// Tells where Eyeline's own pointer is.
    pub hand: Option<Following>,
}

/// Shows the eye until the person quits. `start` gets the way to tell the news, from any thread.
pub fn run(store: Store, start: impl FnOnce(Tell<News>) -> Rest) -> Result<(), String> {
    let mut builder = EventLoop::<News>::with_user_event();
    system::prepare(&mut builder);
    let events = builder.build().map_err(|error| format!("There is no screen to show the eye on: {error}"))?;
    let proxy = events.create_proxy();
    let tell: Tell<News> = Arc::new(move |news| {
        // After the end nobody listens any more.
        let _ = proxy.send_event(news);
    });
    let rest = start(tell.clone());
    let mut program = Program {
        store,
        rest,
        tell,
        panel: None,
        stage: Stage::default(),
        panes: BTreeMap::new(),
        keys: ModifiersState::empty(),
        pointers: BTreeMap::new(),
        moved: None,
        last_press: None,
        wants_keys: None,
        finger: None,
        is_right: false,
        is_dark: false,
        problem: None,
    };
    events.run_app(&mut program).map_err(|error| error.to_string())?;
    program.problem.map_or(Ok(()), Err)
}

struct Program {
    store: Store,
    rest: Rest,
    tell: Tell<News>,
    /// There is none before the system tells of its screens.
    panel: Option<Panel>,
    stage: Stage,
    panes: BTreeMap<Piece, Drawn>,
    keys: ModifiersState,
    /// Where the pointer is in each window, in pixels.
    pointers: BTreeMap<Piece, PhysicalPosition<f64>>,
    /// The window in which it has moved since the last look. A mouse can tell a thousand times a second.
    moved: Option<Piece>,
    last_press: Option<(Instant, Piece, PhysicalPosition<f64>)>,
    /// This one is to get the keyboard as soon as it can be seen.
    wants_keys: Option<(Piece, Instant)>,
    finger: Option<u64>,
    /// The person holds the right button on the orb.
    is_right: bool,
    /// The main screen is dark while it learns their eyes. Esc ends that, wherever the keyboard is.
    is_dark: bool,
    problem: Option<String>,
}

/// A window and what it shows now.
struct Drawn {
    pane: Pane,
    /// None while it is hidden.
    shown: Option<Shown>,
    dots: f64,
    cursor: CursorIcon,
}

impl Program {
    fn surroundings(events: &ActiveEventLoop) -> Surroundings {
        Surroundings {
            screens: system::screens(events),
            taste: system::taste(),
            double: system::double_click(),
            high: system::height().filter(|high| (10.0..=100.0).contains(high)),
            is_wayland: system::is_wayland(),
        }
    }

    fn piece(&self, id: WindowId) -> Option<Piece> {
        self.panes.iter().find(|(_, drawn)| drawn.pane.window().id() == id).map(|(piece, _)| *piece)
    }

    /// From pixels to points.
    fn point(&self, piece: Piece, at: PhysicalPosition<f64>) -> (f64, f64) {
        let dots = self.panes.get(&piece).map_or(1.0, |drawn| drawn.dots);
        (at.x / dots, at.y / dots)
    }

    /// Where the pointer is: in this window, and in the desktop.
    fn places(&self, piece: Piece) -> ((f64, f64), (f64, f64)) {
        let at = self.pointers.get(&piece).copied().unwrap_or(PhysicalPosition::new(-1.0, -1.0));
        (self.point(piece, at), system::pointer().unwrap_or_default())
    }

    fn follow_pointer(&mut self, now: Instant) {
        let Some(piece) = self.moved.take() else { return };
        let (at, pointer) = self.places(piece);
        if let Some(panel) = &mut self.panel {
            panel.moved(piece, at, pointer, now);
        }
    }

    fn press(&mut self, piece: Piece, button: MouseButton, state: ElementState, by: By, now: Instant) {
        self.follow_pointer(now);
        let (at, pointer) = self.places(piece);
        let Some(panel) = &mut self.panel else { return };
        match (button, state) {
            (MouseButton::Left, ElementState::Pressed) => {
                panel.press(piece, at, pointer, by, now);
                let place = self.pointers.get(&piece).copied().unwrap_or_default();
                let is_near = |last: PhysicalPosition<f64>| (last.x - place.x).hypot(last.y - place.y) < 8.0;
                let last = self.last_press.take();
                if last.is_some_and(|(time, one, last)| {
                    one == piece && is_near(last) && now < time + system::double_click()
                }) {
                    panel.twice(piece);
                } else {
                    self.last_press = Some((now, piece, place));
                }
            }
            (MouseButton::Left, ElementState::Released) => panel.release(piece, at, now),
            (MouseButton::Right, ElementState::Pressed) => self.is_right = by == By::Person && piece == Piece::Orb,
            (MouseButton::Right, ElementState::Released) if std::mem::take(&mut self.is_right) => {
                panel.open_menu();
                (self.rest.act)(Act::Reckon);
                self.wants_keys = Some((Piece::Menu, now));
            }
            _ => {}
        }
    }

    fn key(&mut self, piece: Piece, pressed: &Pressed, text: Option<&str>, now: Instant) {
        let Some(panel) = &mut self.panel else { return };
        let mac = cfg!(target_os = "macos");
        let command = if mac { self.keys.super_key() } else { self.keys.control_key() && !self.keys.alt_key() };
        let word = if mac { self.keys.alt_key() } else { command };
        let held = Held { shift: self.keys.shift_key(), word };
        let far = mac && command;
        let key = match pressed {
            Pressed::Named(NamedKey::Enter) => Some(Key::Enter),
            Pressed::Named(NamedKey::Escape) => Some(Key::Escape),
            Pressed::Named(NamedKey::Backspace) => Some(Key::Backspace),
            Pressed::Named(NamedKey::Delete) => Some(Key::Delete),
            Pressed::Named(NamedKey::ArrowLeft) => Some(if far { Key::Home } else { Key::Left }),
            Pressed::Named(NamedKey::ArrowRight) => Some(if far { Key::End } else { Key::Right }),
            Pressed::Named(NamedKey::ArrowUp) => Some(Key::Up),
            Pressed::Named(NamedKey::ArrowDown) => Some(Key::Down),
            Pressed::Named(NamedKey::Home) => Some(Key::Home),
            Pressed::Named(NamedKey::End) => Some(Key::End),
            Pressed::Named(NamedKey::Tab) => Some(Key::Tab),
            Pressed::Character(letter) if command => match letter.to_lowercase().as_str() {
                "a" => Some(Key::SelectAll),
                "c" => Some(Key::Copy),
                "x" => Some(Key::Cut),
                "v" => Some(Key::Paste),
                _ => return,
            },
            _ => None,
        };
        if let Some(key) = key {
            panel.key(piece, key, held, now);
        } else if let Some(text) = text.filter(|text| !command && !text.chars().any(char::is_control)) {
            panel.write(piece, text);
        }
    }

    /// Does what the panel wants from the rest of the program, and says whether the person quits.
    fn grant(&mut self) -> bool {
        let mut quits = false;
        // A wish can bring another one.
        for _ in 0..4 {
            let Some(panel) = &mut self.panel else { break };
            let wishes = panel.wishes();
            if wishes.is_empty() {
                break;
            }
            for wish in wishes {
                match wish {
                    Wish::Act(act) => {
                        quits |= act == Act::Quit;
                        (self.rest.act)(act);
                    }
                    Wish::Save(kept) => {
                        if let Err(problem) = self.store.write(&kept) {
                            eprintln!("The choices could not be kept: {problem}");
                        }
                    }
                    Wish::Visit(site) => system::visit(&site),
                    Wish::Keys(piece) => self.wants_keys = Some((piece, Instant::now())),
                    Wish::Forward => {
                        let there = self.panes.values_mut().filter(|drawn| drawn.shown.is_some());
                        there.for_each(|drawn| drawn.pane.forward());
                    }
                    Wish::Chime(chime) => chime.play(),
                    Wish::CameraSettings => system::camera_settings(),
                    Wish::Providers => {
                        let tell = self.tell.clone();
                        providers::look_for(Arc::new(move |list| tell(News::Providers(list))));
                    }
                    Wish::Copy(text) => {
                        let _ = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(text));
                    }
                    Wish::Paste(piece) => {
                        if let Ok(text) = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
                            panel.write(piece, &text);
                        }
                    }
                }
            }
        }
        quits
    }

    fn show(&mut self, events: &ActiveEventLoop, now: Instant) {
        let Some(panel) = &mut self.panel else { return };
        let calm = panel.taste().calm;
        // Whoever wants to type does not wait, and whoever has sent something looks at the eye.
        let at_once = |piece| calm || !matches!(piece, Piece::Orb | Piece::Pill | Piece::Card | Piece::Caption);
        let mut scene = panel.scene(now);
        if system::MENU_IS_BELOW
            && let Some(menu) = scene.iter().find(|shown| shown.piece == Piece::Menu).map(|shown| shown.rect)
        {
            // What would lie on the menu waits until it is closed.
            let waits = [Piece::Pill, Piece::Card, Piece::Caption];
            scene.retain(|shown| !waits.contains(&shown.piece) || shown.rect.shares(&menu) == 0.0);
        }
        let is_dark = scene.iter().any(|shown| shown.piece == Piece::Lesson);
        self.stage.set(scene, at_once, now);
        let sight = self.stage.sight(now);
        for shown in &sight {
            let drawn = match self.panes.entry(shown.piece) {
                Entry::Occupied(drawn) => drawn.into_mut(),
                Entry::Vacant(place) => match Pane::new(events, shown.piece, panel.taste()) {
                    Ok(pane) => place.insert(Drawn { pane, shown: None, dots: 1.0, cursor: CursorIcon::Default }),
                    Err(problem) => {
                        self.problem = Some(format!("A window could not be opened: {problem}"));
                        return events.exit();
                    }
                },
            };
            drawn.show(shown);
        }
        if let Some((piece, since)) = self.wants_keys {
            let drawn = self.panes.get_mut(&piece).filter(|drawn| drawn.shown.is_some());
            // Whoever is not given the keyboard within a moment will not get it, and must not ask for ever.
            if drawn.is_some_and(|drawn| drawn.pane.take_keys()) || now > since + Duration::from_secs(1) {
                self.wants_keys = None;
            }
        }
        // Those that go are hidden only now, so that the keyboard goes from one of ours to the next without a detour.
        for (piece, drawn) in &mut self.panes {
            if drawn.shown.is_some() && sight.iter().all(|shown| shown.piece != *piece) {
                drawn.shown = None;
                drawn.pane.hide();
                self.pointers.remove(piece);
                self.wants_keys = self.wants_keys.filter(|(wants, _)| wants != piece);
            }
        }
        if is_dark != self.is_dark {
            self.is_dark = is_dark;
            let tell = self.tell.clone();
            system::hold_escape(is_dark.then(|| -> Tell<()> { Arc::new(move |()| tell(News::Escape)) }));
        }
        for piece in [Piece::Field, Piece::Start] {
            let cursor = if panel.is_over_line() { CursorIcon::Text } else { CursorIcon::Default };
            let Some(drawn) = self.panes.get_mut(&piece).filter(|drawn| drawn.shown.is_some()) else { continue };
            if drawn.cursor != cursor {
                drawn.cursor = cursor;
                drawn.pane.window().set_cursor(cursor);
            }
            if let Some(Rect { x, y, width, height }) = panel.cursor(piece) {
                let place = PhysicalPosition::new((x * drawn.dots) as i32, (y * drawn.dots) as i32);
                let size = PhysicalSize::new((width * drawn.dots).ceil() as u32, (height * drawn.dots).ceil() as u32);
                drawn.pane.window().set_ime_cursor_area(place, size);
            }
        }
    }
}

impl Drawn {
    /// Draws only what has changed.
    fn show(&mut self, shown: &Shown) {
        let dots = self.pane.dots(&shown.screen);
        let is_same = self.shown.as_ref().is_some_and(|last| last.view == shown.view)
            && self.dots == dots
            && !self.pane.is_stale();
        if is_same && self.shown.as_ref() == Some(shown) {
            return;
        }
        let picture = (!is_same).then(|| shown.view.draw(dots).picture);
        self.dots = dots;
        self.pane.show(picture, shown);
        self.shown = Some(shown.clone());
    }
}

impl ApplicationHandler<News> for Program {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.panel.is_none() {
            let panel = Panel::new(self.store.read(), Self::surroundings(events), Instant::now());
            self.panel = Some(panel);
            let tell = self.tell.clone();
            system::watch(Arc::new(move |()| tell(News::Surroundings)));
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, news: News) {
        let Some(panel) = &mut self.panel else { return };
        if matches!(news, News::Surroundings) {
            let around = Self::surroundings(events);
            // Systems tell of much that does not matter here.
            if around == *panel.around() {
                return;
            }
            for drawn in self.panes.values_mut() {
                drawn.pane.suit(around.taste);
            }
            return panel.surround(around);
        }
        let worked = is_working(panel);
        panel.hear(news, Instant::now());
        if let (Some(hand), false, true) = (&self.rest.hand, worked, is_working(panel)) {
            hand.wake();
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let (Some(piece), now) = (self.piece(id), Instant::now()) else { return };
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                if self.moved.is_some_and(|other| other != piece) {
                    self.follow_pointer(now);
                }
                self.pointers.insert(piece, position);
                self.moved = Some(piece);
            }
            WindowEvent::CursorLeft { .. } => {
                self.follow_pointer(now);
                if let Some(panel) = &mut self.panel {
                    panel.left(piece);
                }
            }
            WindowEvent::MouseInput { button, state, .. } => {
                let is_own = state == ElementState::Pressed && system::is_own_click();
                self.press(piece, button, state, if is_own { By::Engine } else { By::Person }, now);
            }
            WindowEvent::Touch(touch) if self.finger.is_none_or(|finger| finger == touch.id) => {
                self.pointers.insert(piece, touch.location);
                self.moved = Some(piece);
                self.finger = matches!(touch.phase, TouchPhase::Started | TouchPhase::Moved).then_some(touch.id);
                match touch.phase {
                    TouchPhase::Started => self.press(piece, MouseButton::Left, ElementState::Pressed, By::Person, now),
                    TouchPhase::Moved => {}
                    TouchPhase::Ended => self.press(piece, MouseButton::Left, ElementState::Released, By::Person, now),
                    // Not a click.
                    TouchPhase::Cancelled => {
                        self.pointers.insert(piece, PhysicalPosition::new(-1.0, -1.0));
                        self.press(piece, MouseButton::Left, ElementState::Released, By::Person, now);
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dots = self.panes.get(&piece).map_or(1.0, |drawn| drawn.dots);
                let by = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => f64::from(lines) * 40.0,
                    MouseScrollDelta::PixelDelta(by) => by.y / dots,
                };
                if let Some(panel) = &mut self.panel {
                    panel.wheel(piece, -by, now);
                }
            }
            WindowEvent::ModifiersChanged(keys) => self.keys = keys.state(),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                self.key(piece, &event.logical_key, event.text.as_deref(), now);
            }
            WindowEvent::Ime(ime) => {
                if let Some(panel) = &mut self.panel {
                    match ime {
                        Ime::Preedit(text, _) => panel.compose(piece, &text),
                        Ime::Commit(text) => panel.write(piece, &text),
                        Ime::Enabled | Ime::Disabled => {}
                    }
                }
            }
            WindowEvent::Focused(has) => {
                let Some(panel) = &mut self.panel else { return };
                if !has && self.wants_keys.is_some_and(|(wants, _)| wants == piece) {
                    // On its way to the window it can pass by another one.
                    return;
                }
                panel.keys(piece, has);
                if piece == Piece::Menu && !has {
                    panel.close_menu();
                }
                if has && self.wants_keys.is_some_and(|(wants, _)| wants == piece) {
                    self.wants_keys = None;
                }
            }
            WindowEvent::CloseRequested => {
                if let Some(panel) = &mut self.panel {
                    panel.close(piece);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(drawn) = self.panes.get_mut(&piece) {
                    drawn.pane.paint();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let now = Instant::now();
        self.follow_pointer(now);
        if let Some(panel) = &mut self.panel {
            panel.wake(now);
        }
        if self.grant() {
            return events.exit();
        }
        self.show(events, now);
        let next = self.panel.as_ref().and_then(|panel| panel.next(now));
        // The keyboard was not to be had yet.
        let again = self.wants_keys.map(|_| now + Duration::from_millis(50));
        let times = [next, self.stage.next(now), again];
        events.set_control_flow(times.into_iter().flatten().min().map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

fn is_working(panel: &Panel) -> bool {
    panel.state().mode == Mode::Thinking || !panel.state().doing.is_empty()
}

/// The eye as a picture for the title bar and the taskbar.
pub fn icon() -> Option<winit::window::Icon> {
    use crate::state::{Face, Orb};
    let eye = orb::Sight::still(Orb { face: Face::Open, is_lit: true, is_alone: false }, 0.0);
    // Without the room around it.
    let picture = orb::draw(&eye, 64.0 / crate::look::ORB).picture;
    let side = (picture.width() as i32 - 64) / 2;
    let part = tiny_skia::IntRect::from_xywh(side, side, 64, 64).and_then(|rect| picture.clone_rect(rect))?;
    let pixels = part.pixels().iter().flat_map(|pixel| {
        let pixel = pixel.demultiply();
        [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
    });
    winit::window::Icon::from_rgba(pixels.collect(), 64, 64).ok()
}
