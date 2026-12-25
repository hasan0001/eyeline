//! Eyeline's own pointer, where Eyeline acts. The person's pointer stays theirs, so this one looks like nothing else: a teal
//! drop with an eye, whose tip is the place.

use crate::canvas::{Canvas, circle, path};
use crate::look::{fade, hex};
use crate::place::Rect;
use parts::Tell;
use serde::Deserialize;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tiny_skia::{Color, GradientStop, LinearGradient, Path, PathBuilder, Point, Shader, SpreadMode, Transform};

/// What Eyeline's hand did last, as its engine tells it.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(from = "Told")]
pub struct Hand {
    pub seq: u64,
    /// In the whole desktop, from the top left of the main screen. Keys have no place.
    pub place: Option<(f64, f64)>,
    pub doing: Doing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Doing {
    Click,
    Type,
    Scroll,
    Drag,
    Key,
    Open,
    /// Also what an engine tells that is newer than this.
    #[default]
    #[serde(other)]
    Still,
}

#[derive(Deserialize)]
struct Told {
    seq: u64,
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    #[serde(default)]
    doing: Doing,
}

impl From<Told> for Hand {
    fn from(Told { seq, x, y, doing }: Told) -> Hand {
        Hand { seq, place: (x != 0.0 || y != 0.0).then_some((x, y)), doing }
    }
}

/// How long it needs to get anywhere, how long its ring is seen, and how long it stays after the last action.
const GLIDE: Duration = Duration::from_millis(120);
const RIPPLE: Duration = Duration::from_millis(400);
const STAY: Duration = Duration::from_millis(1500);
/// Long work ends with news of its own, unless the engine is gone.
const STAY_LONG: Duration = Duration::from_secs(10);
const FADE: Duration = Duration::from_millis(200);
const FRAME: Duration = Duration::from_millis(16);

/// How the pointer moves and when it is there at all.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pointer {
    there: Option<There>,
    pub calm: bool,
}

#[derive(Clone, Copy, Debug)]
struct There {
    doing: Doing,
    from: (f64, f64),
    to: (f64, f64),
    began: Instant,
    /// When it has arrived and clicks.
    clicks: Option<Instant>,
    leaves: Instant,
}

/// How the pointer looks at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    /// Where its tip is, in the desktop.
    pub tip: (f64, f64),
    /// 0 when it has gone.
    pub opacity: f32,
    pub look: DropLook,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropLook {
    pub doing: Doing,
    /// How far the ring of a click has come, 0 to 1.
    pub ring: Option<f32>,
}

impl Pointer {
    pub fn show(&mut self, hand: Option<Hand>, now: Instant) {
        let Some(hand) = hand else {
            self.there = None;
            return;
        };
        if hand.doing == Doing::Still {
            let is_there = self.sight(now).is_some();
            if let Some(there) = self.there.as_mut().filter(|_| is_there) {
                there.leaves = now + STAY;
            }
            return;
        }
        let Some(to) = hand.place else { return };
        let from = self.sight(now).filter(|_| !self.calm).map_or(to, |drop| drop.tip);
        let arrives = if from == to { now } else { now + GLIDE };
        let clicks = (hand.doing == Doing::Click).then_some(arrives);
        let is_long = matches!(hand.doing, Doing::Type | Doing::Scroll | Doing::Drag);
        let leaves = now + if is_long { STAY_LONG } else { STAY };
        self.there = Some(There { doing: hand.doing, from, to, began: now, clicks, leaves });
    }

    pub fn sight(&self, now: Instant) -> Option<Drop> {
        let there = self.there?;
        let part = |since: Instant, time: Duration| {
            (now.saturating_duration_since(since).as_secs_f64() / time.as_secs_f64()).min(1.0)
        };
        let gone = part(there.leaves, if self.calm { Duration::from_nanos(1) } else { FADE });
        if gone >= 1.0 {
            return None;
        }
        let eased = 1.0 - (1.0 - part(there.began, GLIDE)).powi(3);
        let between = |from: f64, to: f64| if from == to { to } else { from + (to - from) * eased };
        let tip = (between(there.from.0, there.to.0), between(there.from.1, there.to.1));
        let ring = there.clicks.filter(|&clicks| now >= clicks).map(|clicks| part(clicks, RIPPLE) as f32);
        let ring = ring.filter(|&ring| ring < 1.0);
        Some(Drop { tip, opacity: 1.0 - gone as f32, look: DropLook { doing: there.doing, ring } })
    }

    /// When it looks different again, if nothing else happens.
    pub fn next(&self, now: Instant) -> Option<Instant> {
        let there = self.there?;
        let glides = there.from != there.to && now < there.began + GLIDE;
        let rings = there.clicks.is_some_and(|clicks| now < clicks + RIPPLE);
        if glides || rings || (now >= there.leaves && now < there.leaves + FADE) {
            return Some(now + FRAME);
        }
        (now < there.leaves).then_some(there.leaves)
    }
}

/// The side of its window. The tip is in the middle.
pub const SIDE: f64 = 84.0;
const MIDDLE: f64 = SIDE / 2.0;

pub fn draw(look: DropLook, dots: f64) -> Canvas {
    let mut canvas = Canvas::new((SIDE, SIDE), dots);
    if let Some(ring) = look.ring {
        let eased = 1.0 - (1.0 - f64::from(ring)).powi(2);
        let round = circle((MIDDLE, MIDDLE), (MIDDLE - 12.0) * (0.35 + 0.65 * eased));
        let left = 1.0 - eased as f32;
        canvas.line(&round, 6.0, fade(Color::WHITE, 0.9 * left));
        canvas.line(&round, 3.0, fade(teal(), left));
    }
    draw_drop(&mut canvas);
    draw_sign(look.doing, &mut canvas);
    canvas
}

fn teal() -> Color {
    hex(0x0B7580)
}

fn draw_drop(canvas: &mut Canvas) {
    // A circle with one corner, at the top left. The corner is the tip.
    let (x, y, radius) = (MIDDLE + 13.5, MIDDLE + 13.5, 12.0);
    let on = |angle: f64| (x + radius * angle.cos(), y + radius * angle.sin());
    let shape = path(|path| {
        path.move_to(MIDDLE as f32, MIDDLE as f32);
        // From the top of the circle all around to its left side.
        let (start, end) = (-std::f64::consts::FRAC_PI_2 + 0.12, std::f64::consts::PI - 0.12);
        for step in 0..=48 {
            let (x, y) = on(start + (end - start) * f64::from(step) / 48.0);
            path.line_to(x as f32, y as f32);
        }
        path.close();
    });
    canvas.shadow(&shape, 3.0, 1.0, 0.45);
    canvas.line(&shape, 4.0, Color::WHITE);
    let stops = vec![GradientStop::new(0.0, hex(0x36B7C1)), GradientStop::new(1.0, teal())];
    let (start, end) =
        (Point::from_xy(x as f32 - 8.0, y as f32 - 12.0), Point::from_xy(x as f32 + 4.0, y as f32 + 8.0));
    let light = LinearGradient::new(start, end, stops, SpreadMode::Pad, Transform::identity());
    canvas.fill_with(&shape, light.unwrap_or(Shader::SolidColor(teal())));

    let (x, y) = (x as f32, y as f32);
    let eye = path(|path| {
        path.move_to(x - 8.0, y);
        path.quad_to(x, y - 9.5, x + 8.0, y);
        path.quad_to(x, y + 9.5, x - 8.0, y);
        path.close();
    });
    canvas.fill(&eye, Color::WHITE);
    // It looks at the place.
    canvas.circle((f64::from(x) - 1.8, f64::from(y) - 0.9), 2.5, hex(0x063F46));
}

/// A tiny sign beside the drop for what cannot be seen from its place alone. A click has its ring.
fn draw_sign(doing: Doing, canvas: &mut Canvas) {
    let (x, y) = (MIDDLE + 29.0, MIDDLE + 27.0);
    let Some((lines, width)) = sign(doing, x as f32, y as f32) else { return };
    canvas.circle((x, y), 10.5, Color::WHITE);
    canvas.circle((x, y), 9.0, hex(0x0A1215));
    canvas.line(&lines, width, Color::WHITE);
}

fn sign(doing: Doing, x: f32, y: f32) -> Option<(Path, f64)> {
    let arrow = |path: &mut PathBuilder, (dx, dy): (f32, f32), reach: f32| {
        let (tip_x, tip_y) = (x + dx * reach, y + dy * reach);
        for side in [-1.0, 1.0] {
            path.move_to(tip_x, tip_y);
            path.line_to(tip_x - dx * 2.1 + dy * 2.1 * side, tip_y - dy * 2.1 + dx * 2.1 * side);
        }
    };
    let line = |path: &mut PathBuilder, from: (f32, f32), to: (f32, f32)| {
        path.move_to(x + from.0, y + from.1);
        path.line_to(x + to.0, y + to.1);
    };
    let lines = match doing {
        // A keyboard: its case, a row of keys and the space bar.
        Doing::Type => path(|path| {
            path.push_path(&crate::canvas::round(Rect::new(f64::from(x) - 5.5, f64::from(y) - 3.6, 11.0, 7.2), 1.6));
            for key in [-3.0, 0.0, 3.0] {
                line(path, (key, -1.1), (key + 0.01, -1.1));
            }
            line(path, (-1.8, 1.3), (1.8, 1.3));
        }),
        // One key with a letter.
        Doing::Key => path(|path| {
            path.push_path(&crate::canvas::round(Rect::new(f64::from(x) - 4.4, f64::from(y) - 4.4, 8.8, 8.8), 2.2));
            line(path, (-1.6, 1.8), (0.0, -1.8));
            line(path, (0.0, -1.8), (1.6, 1.8));
        }),
        Doing::Scroll => path(|path| {
            line(path, (0.0, -4.6), (0.0, 4.6));
            arrow(path, (0.0, -1.0), 4.6);
            arrow(path, (0.0, 1.0), 4.6);
        }),
        Doing::Drag => path(|path| {
            line(path, (0.0, -5.0), (0.0, 5.0));
            line(path, (-5.0, 0.0), (5.0, 0.0));
            for way in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                arrow(path, way, 5.0);
            }
        }),
        // An arrow out of a box.
        Doing::Open => path(|path| {
            line(path, (0.4, -3.8), (-3.8, -3.8));
            line(path, (-3.8, -3.8), (-3.8, 3.8));
            line(path, (-3.8, 3.8), (3.8, 3.8));
            line(path, (3.8, 3.8), (3.8, -0.4));
            line(path, (-0.6, 0.6), (4.4, -4.4));
            line(path, (4.4, -4.4), (1.4, -4.4));
            line(path, (4.4, -4.4), (4.4, -1.4));
        }),
        Doing::Click | Doing::Still => return None,
    };
    Some((lines, if doing == Doing::Type { 1.1 } else { 1.4 }))
}

/// Asks the engine what its hand does, for as long as this value lives. The engine answers when there is something new, so
/// nothing is asked over and over.
pub struct Following {
    rest: Arc<(Mutex<Rest>, Condvar)>,
}

#[derive(Default)]
struct Rest {
    woken: bool,
    over: bool,
}

/// Where the engine listens, on this computer only.
pub const ENGINE: ([u8; 4], u16) = ([127, 0, 0, 1], 7878);
/// An engine without a hand, or none, is asked again after this time.
pub const PAUSE: Duration = Duration::from_secs(30);
/// An answer that comes sooner did not wait for the hand.
const QUICK: Duration = Duration::from_millis(500);

impl Following {
    pub fn new(
        engine: SocketAddr,
        token: impl Fn() -> Option<String> + Send + 'static,
        pause: Duration,
        tell: Tell<Option<Hand>>,
    ) -> Following {
        let rest = Arc::new((Mutex::new(Rest::default()), Condvar::new()));
        let shared = rest.clone();
        // It mostly waits for one answer.
        let _ = std::thread::Builder::new().name("hand".into()).spawn(move || {
            let mut last: Option<u64> = None;
            loop {
                let began = Instant::now();
                let answer = ask(engine, token().unwrap_or_default().trim(), last.unwrap_or(0));
                if is_over(&shared) {
                    return;
                }
                let is_quick = began.elapsed() < QUICK;
                match answer {
                    Ok(Some(hand)) if last != Some(hand.seq) => {
                        // What it did before anyone looked is not shown.
                        if last.is_some() || !is_quick {
                            tell(Some(hand));
                        }
                        last = Some(hand.seq);
                    }
                    Ok(_) if is_quick => sleep(&shared, Duration::from_secs(1)),
                    Ok(_) => {}
                    Err(_) => {
                        last = None;
                        tell(None);
                        sleep(&shared, pause);
                    }
                }
            }
        });
        Following { rest }
    }

    /// The AI begins to work: there may be an engine now.
    pub fn wake(&self) {
        self.change(|rest| rest.woken = true);
    }

    fn change(&self, change: impl FnOnce(&mut Rest)) {
        change(&mut self.rest.0.lock().unwrap_or_else(PoisonError::into_inner));
        self.rest.1.notify_all();
    }
}

impl std::ops::Drop for Following {
    fn drop(&mut self) {
        self.change(|rest| rest.over = true);
    }
}

fn is_over(rest: &(Mutex<Rest>, Condvar)) -> bool {
    rest.0.lock().unwrap_or_else(PoisonError::into_inner).over
}

fn sleep((rest, changed): &(Mutex<Rest>, Condvar), time: Duration) {
    let rest = rest.lock().unwrap_or_else(PoisonError::into_inner);
    let waited = changed.wait_timeout_while(rest, time, |rest| !rest.woken && !rest.over);
    waited.unwrap_or_else(PoisonError::into_inner).0.woken = false;
}

/// The next thing that the hand does after `after`. None: nothing for a while.
fn ask(engine: SocketAddr, token: &str, after: u64) -> io::Result<Option<Hand>> {
    let mut stream = TcpStream::connect_timeout(&engine, Duration::from_secs(2))?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let question = format!(
        "GET /hand?after={after} HTTP/1.1\r\nHost: {engine}\r\nAuthorization: Bearer {token}\r\n\
         X-Eyeline-Client: Eyeline Bar\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(question.as_bytes())?;
    let mut answer = Vec::new();
    let mut part = [0; 2048];
    // The engine may leave the line open, so the length counts.
    while !is_whole(&answer) {
        match stream.read(&mut part)? {
            0 => break,
            read => answer.extend_from_slice(&part[..read]),
        }
        if answer.len() > 64 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    let answer = String::from_utf8_lossy(&answer);
    let (head, body) = answer.split_once("\r\n\r\n").ok_or(io::ErrorKind::UnexpectedEof)?;
    match head.split(' ').nth(1) {
        Some("204") => Ok(None),
        Some("200") => Ok(Some(serde_json::from_str(body)?)),
        _ => Err(io::ErrorKind::NotFound.into()),
    }
}

fn is_whole(answer: &[u8]) -> bool {
    let Some(end) = answer.windows(4).position(|four| four == b"\r\n\r\n") else { return false };
    let head = String::from_utf8_lossy(&answer[..end]).to_ascii_lowercase();
    if head.split(' ').nth(1) == Some("204") {
        return true;
    }
    let length = head.lines().find_map(|line| line.strip_prefix("content-length:")?.trim().parse::<usize>().ok());
    length.is_some_and(|length| answer.len() >= end + 4 + length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, channel};

    const LIMIT: Duration = Duration::from_secs(10);

    struct Reply {
        status: u16,
        body: String,
        after: Duration,
    }

    fn told(seq: u64, doing: &str, x: f64) -> Reply {
        let body = format!(r#"{{"seq":{seq},"x":{x},"y":200.0,"doing":"{doing}","app":"Mail","by":"background"}}"#);
        Reply { status: 200, body, after: Duration::ZERO }
    }

    /// Stands in for the engine. Each question gets the next reply, and after the last one there is no engine any more.
    fn engine(replies: Vec<Reply>) -> (SocketAddr, Receiver<String>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let place = listener.local_addr().expect("an address");
        let (send, asked) = channel();
        std::thread::spawn(move || {
            for reply in replies {
                let Ok((mut stream, _)) = listener.accept() else { return };
                let mut question = [0; 1024];
                let read = stream.read(&mut question).unwrap_or(0);
                let _ = send.send(String::from_utf8_lossy(&question[..read]).into_owned());
                std::thread::sleep(reply.after);
                let (status, length, body) = (reply.status, reply.body.len(), reply.body);
                let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\n\r\n{body}");
            }
        });
        (place, asked)
    }

    fn follow(engine: SocketAddr) -> (Following, Receiver<Option<Hand>>) {
        let (send, seen) = channel();
        let send = Mutex::new(send);
        let tell: Tell<Option<Hand>> = Arc::new(move |hand| {
            let _ = send.lock().expect("a lock").send(hand);
        });
        (Following::new(engine, || Some("secret\n".into()), Duration::from_secs(60), tell), seen)
    }

    #[test]
    fn what_it_did_before_anyone_looked_is_not_shown() {
        let (engine, asked) = engine(vec![told(7, "click", 100.0), told(8, "type", 30.0), told(9, "still", 30.0)]);
        let (_following, seen) = follow(engine);
        let hand = |seq, doing| Some(Hand { seq, place: Some((30.0, 200.0)), doing });
        assert_eq!(seen.recv_timeout(LIMIT), Ok(hand(8, Doing::Type)));
        assert_eq!(seen.recv_timeout(LIMIT), Ok(hand(9, Doing::Still)));
        assert_eq!(seen.recv_timeout(LIMIT), Ok(None));
        let asked: Vec<String> = asked.try_iter().collect();
        for (question, after) in asked.iter().zip([0, 7, 8]) {
            assert!(question.starts_with(&format!("GET /hand?after={after} HTTP/1.1\r\n")), "{question}");
            assert!(question.contains("\r\nAuthorization: Bearer secret\r\n"), "{question}");
        }
        assert_eq!(asked.len(), 3);
    }

    #[test]
    fn the_first_action_is_shown_when_somebody_waited_for_it() {
        let (engine, _asked) = engine(vec![Reply { after: Duration::from_millis(600), ..told(1, "click", 5.0) }]);
        let (_following, seen) = follow(engine);
        assert_eq!(seen.recv_timeout(LIMIT).ok().flatten().map(|hand| hand.seq), Some(1));
    }

    #[test]
    fn an_engine_without_a_hand_is_asked_rarely() {
        for status in [404, 403] {
            let nothing = Reply { status, body: "{}".into(), after: Duration::ZERO };
            let (engine, asked) = engine(vec![nothing, told(3, "click", 5.0), told(4, "click", 5.0)]);
            let (following, seen) = follow(engine);
            assert_eq!(seen.recv_timeout(LIMIT), Ok(None));
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(asked.try_iter().count(), 1);
            // It is asked again as soon as the AI begins to work.
            following.wake();
            assert_eq!(seen.recv_timeout(LIMIT).ok().flatten().map(|hand| hand.seq), Some(4));
        }
    }

    #[test]
    fn an_engine_that_does_not_wait_is_not_asked_all_the_time() {
        let (engine, asked) = engine((0..200).map(|_| told(0, "still", 0.0)).collect());
        let (_following, _seen) = follow(engine);
        std::thread::sleep(Duration::from_millis(700));
        assert!(asked.try_iter().count() <= 2);
    }

    #[test]
    fn what_is_new_is_no_error() {
        let hand = |text: &str| serde_json::from_str::<Hand>(text).expect("a hand");
        let juggles = hand(r#"{"seq":1,"x":5,"y":6,"doing":"juggle"}"#);
        assert_eq!(juggles, Hand { seq: 1, place: Some((5.0, 6.0)), doing: Doing::Still });
        assert_eq!(hand(r#"{"seq":2,"doing":"key"}"#), Hand { seq: 2, place: None, doing: Doing::Key });
        assert_eq!(hand(r#"{"seq":3,"x":0,"y":0,"doing":"open"}"#).place, None);
    }

    fn at(x: f64, doing: Doing) -> Option<Hand> {
        Some(Hand { seq: 1, place: Some((x, 10.0)), doing })
    }

    #[test]
    fn it_is_there_within_a_moment_and_goes_after_the_last_action() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut pointer = Pointer::default();
        assert_eq!((pointer.sight(start), pointer.next(start)), (None, None));
        pointer.show(at(10.0, Doing::Click), start);
        assert_eq!(pointer.sight(start).map(|drop| (drop.tip, drop.opacity)), Some(((10.0, 10.0), 1.0)));

        pointer.show(at(500.0, Doing::Click), after(1000));
        let glides = pointer.sight(after(1040)).expect("it is there").tip.0;
        assert!(glides > 100.0 && glides < 500.0, "{glides}");
        assert_eq!(pointer.sight(after(1040)).and_then(|drop| drop.look.ring), None);
        let there = pointer.sight(after(1150)).expect("it is there");
        assert!(there.tip.0 == 500.0 && there.look.ring.is_some());
        assert!(pointer.sight(after(2400)).is_some_and(|drop| drop.opacity == 1.0 && drop.look.ring.is_none()));
        assert!(pointer.sight(after(2600)).is_some_and(|drop| drop.opacity < 1.0));
        assert_eq!((pointer.sight(after(2750)), pointer.next(after(2750))), (None, None));
    }

    #[test]
    fn it_stays_while_it_types_and_leaves_when_that_is_over() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut pointer = Pointer { calm: true, ..Pointer::default() };
        pointer.show(at(10.0, Doing::Type), start);
        assert!(pointer.sight(after(5000)).is_some());
        let still = Some(Hand { seq: 2, place: None, doing: Doing::Still });
        pointer.show(still, after(5000));
        assert!(pointer.sight(after(6400)).is_some());
        assert_eq!(pointer.sight(after(6600)), None);
        // Nothing comes when only the end of something is told.
        pointer.show(still, after(7000));
        assert_eq!(pointer.sight(after(7000)), None);
        // Without a place it stays where it is.
        pointer.show(at(10.0, Doing::Click), after(7000));
        pointer.show(Some(Hand { seq: 3, place: None, doing: Doing::Key }), after(7100));
        assert_eq!(pointer.sight(after(7200)).map(|drop| drop.look.doing), Some(Doing::Click));
        pointer.show(None, after(7300));
        assert_eq!(pointer.sight(after(7300)), None);
    }

    #[test]
    fn nothing_is_drawn_while_it_waits() {
        let start = Instant::now();
        let mut pointer = Pointer::default();
        pointer.show(at(10.0, Doing::Click), start);
        let (mut now, mut count) = (start, 0);
        while let Some(next) = pointer.next(now) {
            assert!(next > now);
            (now, count) = (next, count + 1);
        }
        assert!(count < 50, "{count} pictures for one click");
        assert!(now < start + Duration::from_secs(2));
    }
}
