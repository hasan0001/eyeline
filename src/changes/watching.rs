//! A request during which the screen is watched: from before its first step until so long after its last one.

use super::told::Picture;
use crate::App;
use crate::encode::{View, fit};
use crate::hand::{Doing, Went};
use crate::hub::{ScreenGeom, Watch};
use crate::input::{ActError, Asker, STOPPED, desktop, is_bar};
use crate::quiet::Point;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// How long a request may watch, in seconds.
const LONG: std::ops::RangeInclusive<f64> = 1.0..=20.0;
/// How long the first picture may take. Until it is there, nobody could tell what a step has changed. When the system has said
/// that it gives none, that is tried again, but not for so long.
const FIRST: Duration = Duration::from_secs(3);
const AGAIN: Duration = Duration::from_millis(600);
/// How often it is looked whether anybody still wants to know.
const CHECKS: Duration = Duration::from_millis(25);
/// At so many places across a window and down it is looked whether something lies over it.
const SAMPLES: [f64; 3] = [1.0 / 6.0, 0.5, 5.0 / 6.0];

/// How long after the last step, and in which picture places are told: that of an app's window, or of the whole screen.
pub struct Wanted {
    time: Duration,
    view: View,
    app: Option<String>,
}

impl Wanted {
    pub fn new(seconds: Option<f64>, view: View, app: Option<&str>) -> Result<Wanted, String> {
        let seconds = seconds.filter(|seconds| LONG.contains(seconds));
        let seconds = seconds.ok_or_else(|| format!("watch for {} to {} seconds", LONG.start(), LONG.end()))?;
        Ok(Wanted { time: Duration::from_secs_f64(seconds), view, app: app.map(str::to_string) })
    }
}

pub struct Watching<'a> {
    app: &'a App,
    wanted: Wanted,
    asker: Asker,
    /// How often the person had said stop until it began.
    stops: u64,
    /// What the hand did for this client. Times are told from the last of it, or else from the first picture on.
    steps: Vec<Went>,
    since: Instant,
    /// When the steps were done.
    done: Instant,
    /// Why there is no picture of the screen.
    blind: Option<String>,
    _watch: Watch,
}

impl Watching<'_> {
    /// Returns once there is a picture of how the screen looks before anything is done, or when none comes.
    pub fn begin(app: &App, wanted: Wanted, asker: Asker) -> Result<Watching<'_>, ActError> {
        let (began, changes) = (Instant::now(), &app.hub.changes);
        let mut now = Watching {
            stops: app.input.halted((&asker.session, Some(&asker.task.id)), None, Duration::ZERO).0,
            steps: Vec::new(),
            _watch: app.hub.watch(),
            blind: None,
            since: began,
            done: began,
            app,
            wanted,
            asker,
        };
        while !changes.has_looked(CHECKS) {
            now.is_over(Duration::ZERO)?;
            let why = app.hub.capture_error();
            if began.elapsed() >= if why.is_some() { AGAIN } else { FIRST } {
                now.blind = Some(why.unwrap_or_else(|| "it has not given a picture yet".into()));
                break;
            }
        }
        (now.since, now.done) = (Instant::now(), Instant::now());
        Ok(now)
    }

    /// Why nobody can watch, if so.
    pub fn blind(&self) -> Option<&str> {
        self.blind.as_deref()
    }

    /// Have the steps go out, and see when and where the hand does something for this client.
    pub fn along<T>(&mut self, steps: impl FnOnce() -> T) -> T {
        let began = Instant::now();
        let done = steps();
        self.done = Instant::now();
        self.steps = self.app.input.hand.went(self.asker.who(), began);
        self.since = self.steps.last().map_or(self.since, |last| last.when);
        done
    }

    /// Watch on for as long as was asked, and tell what has changed since the last step. It is over at once when the person
    /// begins to speak, and with an error when they have said stop or nobody waits for it any more.
    pub fn end(self) -> Result<Value, ActError> {
        let mut is_early = false;
        while !is_early && self.blind.is_none() {
            let left = self.wanted.time.saturating_sub(self.done.elapsed());
            if left.is_zero() {
                break;
            }
            is_early = self.is_over(left.min(CHECKS))?;
        }
        let told = self.tell(is_early);
        // An app can take long to say where its window is, and the owner may have paused meanwhile.
        self.is_over(Duration::ZERO)?;
        Ok(told)
    }

    fn tell(&self, is_early: bool) -> Value {
        let nobody = |what: &str, why: &str| {
            let says = format!("Nobody could watch {what}: {}.", why.trim_end_matches('.'));
            json!({"says": says, "list": []})
        };
        if let Some(why) = self.blind.clone().or_else(|| self.app.hub.capture_error()) {
            return nobody("the screen", &why);
        }
        let (picture, window) = match self.picture() {
            Ok(found) => found,
            Err(why) => return nobody("the screen", &why),
        };
        let sight = window.map_or(Ok(None), |(_, pid)| self.sight(picture.of, pid));
        let hidden = match sight {
            Ok(hidden) => hidden,
            Err(why) => return nobody("this window", &why),
        };
        let is_press = |went: &&Went| matches!(went.doing, Doing::Click | Doing::Drag | Doing::Scroll);
        let own: Vec<_> = self.steps.iter().filter(is_press).map(|went| (went.when, went.at)).collect();
        // Another app may lie over the window, and what changes there is not the one that was asked for.
        let is_there = |at| window.is_none_or(|(_, pid)| lies_over(at, pid).is_none());
        let told = self.app.hub.changes.told(self.since, Instant::now(), &picture, &own, is_there);
        let mut told = json!(told);
        if let (Some(hidden), Value::String(says)) = (hidden, &mut told["says"]) {
            *says += &format!("\n{hidden}.");
        }
        told["picture"] = json!({"w": picture.size.0, "h": picture.size.1});
        if let Some((number, _)) = window {
            told["picture"]["window"] = number.into();
        }
        if is_early {
            told["early"] = true.into();
        }
        told
    }

    /// What keeps a part of this window from being seen on the screen that is watched, if anything does, or why nothing of it can
    /// be seen. An app is mostly worked with while it lies behind the one that the person is in.
    fn sight(&self, window: ScreenGeom, pid: u32) -> Result<Option<String>, String> {
        let (screen, _) = self.app.hub.changes.screen().ok_or("the screen gave no picture")?;
        let is_on = |at: f64, from: i32, size: u32| at >= f64::from(from) && at < f64::from(from) + f64::from(size);
        let across = |part: f64| f64::from(window.x) + f64::from(window.width) * part;
        let down = |part: f64| f64::from(window.y) + f64::from(window.height) * part;
        let (mut free, mut over) = (0, Vec::new());
        for (x, y) in SAMPLES.iter().flat_map(|y| SAMPLES.map(|x| (across(x), down(*y)))) {
            if is_on(x, screen.x, screen.width) && is_on(y, screen.y, screen.height) {
                let app = lies_over((x, y), pid);
                free += usize::from(app.is_none());
                over.extend(app);
            }
        }
        let is_beside = free + over.len() < SAMPLES.len() * SAMPLES.len();
        match (over.first(), free) {
            (Some(app), 0) => Err(format!("{} lies over it", app.name)),
            (None, 0) => Err("it is not on the screen that is watched".into()),
            (Some(app), _) => Ok(Some(format!("{} lies over a part of this window", app.name))),
            (None, _) => Ok(is_beside.then(|| "A part of this window is not on the screen that is watched".into())),
        }
    }

    /// The picture in which places are told, as `/frame` gives it, and which window it shows.
    fn picture(&self) -> Result<(Picture, Option<(i64, u32)>), String> {
        let View { max_w, max_h, .. } = self.wanted.view;
        let of = |of: ScreenGeom, (w, h): (u32, u32)| Picture { of, size: fit(w.max(1), h.max(1), max_w, max_h) };
        let Some(app) = &self.wanted.app else {
            let (screen, (w, h)) = self.app.hub.changes.screen().ok_or("the screen gave no picture")?;
            let most = self.app.camera.max_edge;
            return Ok((of(screen, fit(w, h, most, most)), None));
        };
        let window = self.app.input.elements.in_picture(app).map_err(|e| e.message)?;
        let place = window.place;
        Ok((of(place, (place.width, place.height)), Some((window.number, window.pid))))
    }

    /// Wait so long, and say whether the person speaks to the eye meanwhile.
    fn is_over(&self, wait: Duration) -> Result<bool, ActError> {
        let who = (self.asker.session.as_str(), Some(self.asker.task.id.as_str()));
        if self.app.input.halted(who, Some(self.stops), wait).1 {
            return Err(ActError::new(409, STOPPED));
        }
        if self.app.settings.get().paused {
            return Err(ActError::new(423, crate::hub::PAUSED));
        }
        if !(self.asker.waits)() {
            return Err(ActError::new(409, "the client hung up"));
        }
        // What goes on in the background is not what they speak about. What they said while the steps still went on has ended
        // those, or was not meant to end anything.
        Ok(self.asker.is_an_answer() && self.app.hub.changes.speaks_since(self.done))
    }
}

/// The app that covers this point of the desktop, if it is another one than this. Where the system does not say, none does.
fn lies_over((x, y): Point, pid: u32) -> Option<crate::apps::App> {
    let app = desktop::at(x, y).ok()?.app;
    (app.pid != pid && !is_bar(&app)).then_some(app)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{HALF, Page, SCREEN, middle, square};
    use super::*;
    use crate::capture::rig::{Rig, show};
    use crate::hub::lock;
    use crate::input::driver::{DESKTOP, desktop};
    use crate::input::tests::{TOKEN, acts, asked, served};
    use std::net::SocketAddr;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    use std::sync::{Arc, Mutex};
    use std::thread;

    const OF_THE_EYE: &str = "X-Eyeline-Session: eye-1\r\n";
    const START: (i32, i32, i32, i32) = (300, 700, 200, 60);

    /// A page with a button. It lights up as long as it is pressed, and some time later a square does.
    fn game(app: &Arc<App>, after: u32) -> Rig {
        let pressed = AtomicU32::new(u32::MAX);
        let shows = move |ms: u32| {
            if pressed.load(SeqCst) == u32::MAX && lock(&DESKTOP).got.iter().any(|got| got.contains("press")) {
                pressed.store(ms, SeqCst);
            }
            let since = ms.saturating_sub(pressed.load(SeqCst));
            (ms > pressed.load(SeqCst) && since < 120, (after..after + 300).contains(&since))
        };
        let page = Page::squares().with(START, [20, 20, 20]);
        show((&app.hub, &app.settings), (HALF, SCREEN), shows, move |(is_down, is_lit), raw| {
            let mut now = page.clone();
            if *is_down {
                now.put(START, [240, 220, 60]);
            }
            if *is_lit {
                now.put(square(4), [255; 3]);
            }
            *raw = now.raw;
        })
    }

    fn answer(reply: &str) -> Value {
        serde_json::from_str(reply.split("\r\n\r\n").nth(1).unwrap()).unwrap()
    }

    /// Press the button, and watch.
    fn press(watch: f64) -> Value {
        let (x, y) = middle(START);
        json!({"actions": [{"type": "click", "x": x / 2.0, "y": y / 2.0}], "watch": watch})
    }

    /// The AI has looked at the screen, and nobody does any more.
    fn looked_at(app: &Arc<App>) {
        let pictures = app.hub.join(30.0);
        while app.hub.latest().is_none() {
            thread::sleep(Duration::from_millis(2));
        }
        drop(pictures);
        while app.hub.latest().is_some() {
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn is_forgotten(app: &App) -> bool {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(2) {
            if app.hub.demanded_fps().is_none() && app.hub.changes.screen().is_none() {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn one_request_presses_and_tells_what_came_of_it_and_then_forgets_it() {
        let _one_at_a_time = desktop(&[("Games", 0..2020)]);
        let (app, addr) = served("watching");
        let _rig = game(&app, 500);
        looked_at(&app);
        let done = answer(&acts(addr, OF_THE_EYE, &press(1.0)));
        assert_eq!((done["ok"].as_bool(), done["did"].as_array().map(Vec::len)), (Some(true), Some(1)), "{done}");
        let told = &done["changes"];
        let list = told["list"].as_array().unwrap();
        assert_eq!(list.len(), 2, "{told}");
        assert_eq!((list[0]["yours"].as_bool(), list[1]["yours"].as_bool()), (Some(true), Some(false)), "{told}");
        let near = |what: &Value, wanted: f64, by: f64| (what.as_f64().unwrap() - wanted).abs() <= by;
        assert!(near(&list[1]["x"], 480.0, 2.0) && near(&list[1]["y"], 191.0, 2.0), "{told}");
        assert!(near(&list[1]["at"], 0.55, 0.15) && near(&list[1]["for"], 0.3, 0.11), "{told}");
        assert!(told["says"].as_str().unwrap().contains(": B at 480, 191 turned white for "), "{told}");
        assert_eq!(told["picture"], json!({"w": 960, "h": 540}));
        assert!(is_forgotten(&app));
        // The same over the socket on which the pictures come.
        let to = std::net::TcpStream::connect(addr).unwrap();
        let url = format!("ws://{addr}/stream?token=client-token&min_change=2");
        let (mut ws, _) = tungstenite::client(url, to).unwrap();
        ws.send(json!({"op": "act", "id": 1, "actions": [{"type": "wait", "ms": 1}], "watch": 1}).to_string().into())
            .unwrap();
        let ack: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
        assert_eq!((&ack["type"], &ack["changes"]["list"]), (&json!("ack"), &json!([])), "{ack}");
        drop(ws);
        assert!(is_forgotten(&app));
        // Without the word nobody watches.
        let done = answer(&acts(addr, OF_THE_EYE, &json!({"actions": [{"type": "wait", "ms": 1}]})));
        assert!(done["changes"].is_null() && app.hub.changes.screen().is_none());
    }

    #[test]
    fn watching_ends_with_the_stop_when_they_speak_and_when_nobody_waits_for_it() {
        let _one_at_a_time = desktop(&[("Games", 0..2020)]);
        let (app, addr) = served("watching-ends");
        let _rig = game(&app, 100);
        let ask = |session: &'static str| {
            let began = Instant::now();
            let asks = thread::spawn(move || {
                let reply = asked(addr, "GET", "/changes?seconds=15", &format!("{TOKEN}{session}"), "");
                (reply, began.elapsed())
            });
            assert!(app.hub.changes.has_looked(Duration::from_secs(3)));
            asks
        };
        let tell = |path: &str, body: &str| {
            assert!(asked(addr, "POST", path, TOKEN, body).starts_with("HTTP/1.1 200 "));
        };
        let watches = ask(OF_THE_EYE);
        tell("/halt", r#"{"task": ""}"#);
        let (reply, took) = watches.join().unwrap();
        assert!(reply.starts_with("HTTP/1.1 409 ") && reply.contains(STOPPED), "{reply}");
        tell("/halt", r#"{"task": "", "off": true}"#);
        // What they say to the eye does not concern another program.
        let (watches, other) = (ask(OF_THE_EYE), ask("X-Eyeline-Session: claude\r\n"));
        tell("/changes/end", "");
        let (reply, also) = watches.join().unwrap();
        assert_eq!(answer(&reply)["early"], true, "{reply}");
        assert!(took.max(also) < Duration::from_secs(5), "{took:?}, {also:?}");
        assert!(!other.is_finished() && app.hub.demanded_fps().is_some());
        app.settings.update(|s| s.paused = true).unwrap();
        assert!(other.join().unwrap().0.starts_with("HTTP/1.1 423 "));
        app.settings.update(|s| s.paused = false).unwrap();
        hangs_up(addr, &app);
    }

    fn hangs_up(addr: SocketAddr, app: &App) {
        use std::io::Write;
        let mut client = std::net::TcpStream::connect(addr).unwrap();
        client.write_all(format!("GET /changes?seconds=15 HTTP/1.1\r\n{TOKEN}\r\n").as_bytes()).unwrap();
        assert!(app.hub.changes.has_looked(Duration::from_secs(3)));
        drop(client);
        assert!(is_forgotten(app), "nobody waits for the answer");
    }

    #[test]
    fn places_are_told_in_the_picture_of_the_window_that_is_named() {
        use crate::quiet::{Facts, Rect, desk::Part};
        let _one_at_a_time = desktop(&[("Games", 0..2020)]);
        let frame = Rect { x: 733.0, y: 155.0, w: 800.0, h: 400.0 };
        let facts = Facts { role: "AXWindow".into(), label: "Board".into(), frame, ..Facts::default() };
        lock(&DESKTOP).parts = vec![Part::default(), Part { pid: 1, facts, ..Part::default() }];
        let (app, addr) = served("watching-window");
        let began = Arc::new(AtomicU32::new(u32::MAX));
        let from = began.clone();
        let shows = move |ms: u32| ms.checked_sub(from.load(SeqCst)).is_some_and(|ms| (300..600).contains(&ms));
        let rig = show((&app.hub, &app.settings), (HALF, SCREEN), shows, |is_lit, raw| {
            *raw = Page::squares().with(square(0), if *is_lit { [255; 3] } else { [37, 105, 170] }).raw;
        });
        let begins = || {
            assert!(app.hub.changes.has_looked(Duration::from_secs(3)));
            began.store(rig.began.elapsed().as_millis() as u32, SeqCst);
        };
        let told = thread::scope(|scope| {
            let asks =
                scope.spawn(|| asked(addr, "GET", "/changes?seconds=1&max_w=400&max_h=400&app=Games", TOKEN, ""));
            begins();
            answer(&asks.join().unwrap())
        });
        assert_eq!(told["picture"], json!({"w": 400, "h": 200, "window": 1}), "{told}");
        // A square 40 pixels away from the corner of the window, 114 wide, in half the size.
        let first = &told["list"][0];
        let is_there = |what: &str| (first[what].as_i64().unwrap() - 49).abs() <= 1;
        assert!(is_there("x") && is_there("y"), "{told}");
    }

    /// The windows of these apps, the uppermost first, on a desktop on which each covers this stretch from top to bottom.
    fn windows(all: &[(&str, std::ops::Range<i32>)]) -> std::sync::MutexGuard<'static, ()> {
        use crate::quiet::{Facts, Rect, desk::Part};
        let turn = desktop(all);
        let window = |(i, (name, stretch)): (usize, &(&str, std::ops::Range<i32>))| {
            let (x, w) = (f64::from(stretch.start), f64::from(stretch.end - stretch.start));
            let facts = Facts {
                role: "AXWindow".into(),
                label: (*name).into(),
                frame: Rect { x, y: 0.0, w, h: 762.0 },
                ..Facts::default()
            };
            Part { pid: i as u32 + 1, facts, ..Part::default() }
        };
        lock(&DESKTOP).parts = std::iter::once(Part::default()).chain(all.iter().enumerate().map(window)).collect();
        turn
    }

    /// The board, on which the square in the middle lights up for 300 ms so long after each time that the hand did this.
    fn lights(app: &Arc<App>, after: &'static [u32], hand: &'static str) -> Rig {
        let seen = Mutex::new(Vec::<u32>::new());
        let shows = move |ms: u32| {
            let times = lock(&DESKTOP).got.iter().filter(|got| got.contains(hand)).count();
            let mut seen = lock(&seen);
            while seen.len() < times {
                seen.push(ms);
            }
            seen.iter().any(|then| after.iter().any(|after| (*after..after + 300).contains(&(ms - then))))
        };
        show((&app.hub, &app.settings), (HALF, SCREEN), shows, |is_lit, raw| {
            *raw = Page::squares().with(square(4), if *is_lit { [255; 3] } else { [37, 105, 170] }).raw;
        })
    }

    #[test]
    fn a_window_that_nobody_can_see_is_not_told_as_one_in_which_nothing_has_changed() {
        let says = |name: &str| {
            let (app, addr) = served(name);
            let _rig = lights(&app, &[], "nothing");
            let told = answer(&asked(addr, "GET", "/changes?seconds=1&app=Games", TOKEN, ""));
            assert_eq!(told["list"], json!([]));
            told["says"].as_str().unwrap().to_string()
        };
        {
            let _one_at_a_time = windows(&[("Mail", 0..1500), ("Games", 100..1300)]);
            assert_eq!(says("watching-covered"), "Nobody could watch this window: Mail lies over it.");
        }
        {
            let _one_at_a_time = windows(&[("Games", 5000..6200)]);
            assert_eq!(
                says("watching-beside"),
                "Nobody could watch this window: it is not on the screen that is watched."
            );
        }
        {
            let _one_at_a_time = windows(&[("Mail", 0..500), ("Games", 100..1300)]);
            let wanted = "Watched for 1.0 s. Nothing changed.\nMail lies over a part of this window.";
            assert_eq!(says("watching-half"), wanted);
        }
        let _one_at_a_time = windows(&[("Games", 100..1300), ("Mail", 0..1500)]);
        assert_eq!(says("watching-free"), "Watched for 1.0 s. Nothing changed.");
    }

    #[test]
    fn times_count_from_the_own_last_step_and_not_from_that_of_somebody_else() {
        let _one_at_a_time = windows(&[("Games", 0..1000), ("Mail", 1000..2000)]);
        let (app, addr) = served("watching-two");
        let _rig = lights(&app, &[600], "Games got posted a");
        let steps = json!([{"type": "key", "key": "a", "app": "Games"}, {"type": "wait", "ms": 1500}]);
        let task = json!({"actions": steps, "watch": 1, "task": {"id": "t1", "name": "A game", "running": ["t1"]}});
        let done = thread::scope(|scope| {
            let plays = scope.spawn(|| answer(&acts(addr, OF_THE_EYE, &task)));
            while !lock(&DESKTOP).got.iter().any(|got| got.contains("Games")) {
                thread::sleep(Duration::from_millis(2));
            }
            thread::sleep(Duration::from_millis(1300));
            let key = answer(&acts(addr, OF_THE_EYE, &json!({"type": "key", "key": "b", "app": "Mail"})));
            assert_eq!(key["ok"], true, "{key}");
            plays.join().unwrap()
        });
        let list = done["changes"]["list"].as_array().unwrap();
        assert!(list.len() == 1 && (list[0]["at"].as_f64().unwrap() - 0.6).abs() < 0.15, "{done}");
    }

    #[test]
    fn of_several_steps_only_what_came_of_the_last_one_is_told() {
        let _one_at_a_time = windows(&[("Games", 0..1920)]);
        let (app, addr) = served("watching-twice");
        let _rig = lights(&app, &[400], "Games got Left press");
        looked_at(&app);
        let click = json!({"type": "click", "x": 480, "y": 191, "app": "Games"});
        let twice = json!({"actions": [click, {"type": "wait", "ms": 900}, click], "watch": 1});
        let done = answer(&acts(addr, OF_THE_EYE, &twice));
        let list = done["changes"]["list"].as_array().unwrap_or_else(|| panic!("{done}"));
        assert!(list.len() == 1 && (list[0]["at"].as_f64().unwrap() - 0.4).abs() < 0.15, "{done}");
        assert_eq!(list[0]["yours"], false, "nothing lights up so late because it was pressed");
    }

    #[test]
    fn a_key_has_no_place_so_nothing_that_lights_up_after_it_is_called_its_doing() {
        let _one_at_a_time = windows(&[("Games", 0..1920)]);
        let (app, addr) = served("watching-key");
        let _rig = lights(&app, &[200], "Games got posted space");
        let done = answer(&acts(
            addr,
            OF_THE_EYE,
            &json!({"actions": [{"type": "key", "key": "space", "app": "Games"}], "watch": 1}),
        ));
        let list = done["changes"]["list"].as_array().unwrap();
        assert!(list.len() == 1 && list[0]["yours"] == false, "{done}");
    }

    #[test]
    fn whoever_begins_to_watch_right_after_they_began_to_speak_ends_at_once() {
        let _one_at_a_time = desktop(&[("Games", 0..2020)]);
        let (app, addr) = served("watching-spoken");
        let _rig = lights(&app, &[], "nothing");
        assert!(asked(addr, "POST", "/changes/end", TOKEN, "").starts_with("HTTP/1.1 200 "));
        let began = Instant::now();
        let told = answer(&asked(addr, "GET", "/changes?seconds=4", &format!("{TOKEN}{OF_THE_EYE}"), ""));
        assert!(
            told["early"] == true && began.elapsed() < Duration::from_millis(1500),
            "{told}, {:?}",
            began.elapsed()
        );
        // That was some time ago, and they have long said what they want.
        thread::sleep(Duration::from_millis(1100));
        let told = answer(&asked(addr, "GET", "/changes?seconds=1", &format!("{TOKEN}{OF_THE_EYE}"), ""));
        assert!(told["early"].is_null(), "{told}");
    }

    #[test]
    fn what_they_said_while_a_button_had_yet_to_come_does_not_end_the_watching_after_its_press() {
        use crate::quiet::desk::Part;
        for still_speaks in [false, true] {
            let _one_at_a_time = windows(&[("Games", 0..1920)]);
            let (app, addr) = served("watching-come-on");
            let _rig = lights(&app, &[500], "AXPress");
            let skip = json!([{"type": "click", "name": "Skip", "within": 5, "app": "Games"}]);
            let speaks = || {
                assert!(asked(addr, "POST", "/changes/end", TOKEN, "").starts_with("HTTP/1.1 200 "));
            };
            let done = thread::scope(|scope| {
                let asks = scope.spawn(|| answer(&acts(addr, OF_THE_EYE, &json!({"actions": skip, "watch": 2}))));
                thread::sleep(Duration::from_millis(200));
                // "Come on."
                speaks();
                thread::sleep(Duration::from_millis(1500));
                if still_speaks {
                    speaks();
                }
                {
                    let mut now = lock(&DESKTOP);
                    let mut button: Part = now.parts[1].clone();
                    (button.inside, button.can) = (1, &["AXPress"]);
                    (button.facts.role, button.facts.label) = ("AXButton".into(), "Skip".into());
                    button.facts.enabled = true;
                    now.parts.push(button);
                }
                asks.join().unwrap()
            });
            let told = &done["changes"];
            assert_eq!((done["ok"] == true, told["early"] == true), (true, still_speaks), "{done}");
            assert_eq!(told["list"].as_array().map(Vec::len), Some(usize::from(!still_speaks)), "{done}");
        }
    }

    #[test]
    fn a_pause_while_the_words_are_made_holds_them_back() {
        let _one_at_a_time = windows(&[("Games", 0..1920)]);
        let (app, addr) = served("watching-paused");
        let _rig = lights(&app, &[], "nothing");
        let reply = thread::scope(|scope| {
            let asks = scope.spawn(|| asked(addr, "GET", "/changes?seconds=1&app=Games", TOKEN, ""));
            assert!(app.hub.changes.has_looked(Duration::from_secs(3)));
            thread::sleep(Duration::from_millis(850));
            // The app takes long to say where its window is.
            let held = lock(&DESKTOP);
            thread::sleep(Duration::from_millis(400));
            app.settings.update(|s| s.paused = true).unwrap();
            drop(held);
            asks.join().unwrap()
        });
        assert!(reply.starts_with("HTTP/1.1 423 "), "{reply}");
    }

    #[test]
    fn what_cannot_be_watched_is_refused_and_steps_are_taken_all_the_same() {
        let _one_at_a_time = desktop(&[("Games", 0..2020)]);
        let (app, addr) = served("watching-blind");
        for seconds in ["", "?seconds=0", "?seconds=21", "?seconds=x", "?seconds=3&max_w=1"] {
            let reply = asked(addr, "GET", &format!("/changes{seconds}"), TOKEN, "");
            assert!(reply.starts_with("HTTP/1.1 400 "), "{seconds}: {reply}");
        }
        let wait = json!([{"type": "wait", "ms": 1}]);
        for bad in [json!(0.5), json!("long"), json!(true)] {
            let reply = acts(addr, "", &json!({"actions": wait, "watch": bad}));
            assert!(reply.starts_with("HTTP/1.1 400 ") && reply.contains("watch for 1 to 20 seconds"), "{reply}");
        }
        assert!(asked(addr, "GET", "/changes?seconds=1&app=Nobody", TOKEN, "").starts_with("HTTP/1.1 409 "));
        // The screen gives no picture.
        app.hub.set_capture_error(Some("Screen Recording permission is missing".into()));
        let reply = asked(addr, "GET", "/changes?seconds=1", TOKEN, "");
        assert!(reply.starts_with("HTTP/1.1 503 ") && reply.contains("permission is missing"), "{reply}");
        let done = answer(&acts(addr, "", &json!({"actions": wait, "watch": 1})));
        assert_eq!(done["did"].as_array().map(Vec::len), Some(1));
        let says = "Nobody could watch the screen: Screen Recording permission is missing.";
        assert_eq!(done["changes"]["says"], says);
    }
}
