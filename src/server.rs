//! HTTP on one port, a thread per connection. Clients are few and each request is short.

use crate::App;
use crate::bar;
use crate::capture;
use crate::changes::watching::{Wanted, Watching};
use crate::control;
use crate::encode::{Encoded, View, fit};
use crate::governor::{cpu_seconds, rss_mb};
use crate::hub::{Demand, Frame, Meta, PAUSED, lock};
use crate::input::{ActError, Asker, BAR_SESSION, Care, Item, Of, Outcome, Task, parse_items};
use crate::presets::{self, Params, Want};
use crate::rank::{Rank, this_thread};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{self, Cursor, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tungstenite::handshake::server::{Request as WsRequest, Response as WsResponse};
use tungstenite::http::HeaderValue;
use tungstenite::{Error as WsError, Message, WebSocket, protocol::WebSocketConfig};

const MAX_CLIENTS: usize = 64;
const MAX_ARRIVING: usize = 64;
const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 64 * 1024;
/// How long a client gets, in all, to send a request's head and body. Each single read is bounded by what is left,
/// so a client that drips one byte at a time cannot hold a connection slot.
const REQUEST_DEADLINE: Duration = Duration::from_secs(10);
/// How long capture keeps running after a plain /frame request, for the follow-up one.
const LINGER: Duration = Duration::from_secs(2);
const FIRST_FRAME_WAIT: Duration = Duration::from_secs(3);
const NO_PICTURE: &str = "the screen has not given a picture yet; the computer may be very busy, so ask again";
const MAX_WAIT_MS: u64 = 60_000;
/// The longest side that a picture needs for anybody to read it.
const READABLE: u32 = 100;
/// How long a request for the hand waits for news.
const HAND_WAIT: Duration = Duration::from_secs(20);
/// How often a WebSocket loop stops waiting for client messages to check for new frames.
const WS_TICK: Duration = Duration::from_millis(25);

pub struct Request {
    pub method: String,
    pub path: String,
    query: Params,
    /// Header names are lower-cased.
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Every byte read from the socket, for a WebSocket handshake to read again.
    raw: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    pub fn param(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    fn is_websocket(&self) -> bool {
        self.header("upgrade").is_some_and(|u| u.eq_ignore_ascii_case("websocket"))
    }
}

pub fn serve(app: Arc<App>, listener: TcpListener) -> ! {
    let arriving = Arc::new(Arriving::default());
    for stream in listener.incoming().flatten() {
        let Ok(place) = Arriving::enter(&arriving, &stream) else { continue };
        let app = app.clone();
        // If the thread cannot start, the closure is dropped, and the connection and its place with it.
        let _ = thread::Builder::new().name("conn".into()).stack_size(1 << 20).spawn(move || {
            this_thread(Rank::Answers);
            let _ = handle(&app, stream, place);
        });
    }
    unreachable!("the listener never ends")
}

/// Connections that have not sent their whole request yet, oldest first. When there are too many, the
/// oldest is cut off, so connections that say nothing never keep the owner from Pause.
#[derive(Default)]
struct Arriving {
    next: AtomicU64,
    list: Mutex<VecDeque<(u64, TcpStream)>>,
}

/// One connection's entry in the list, for as long as it exists.
struct Place(Arc<Arriving>, u64);

impl Arriving {
    fn enter(all: &Arc<Arriving>, stream: &TcpStream) -> io::Result<Place> {
        let id = all.next.fetch_add(1, Relaxed);
        let mut list = lock(&all.list);
        list.push_back((id, stream.try_clone()?));
        if list.len() > MAX_ARRIVING
            && let Some((_, oldest)) = list.pop_front()
        {
            let _ = oldest.shutdown(Shutdown::Both);
        }
        Ok(Place(all.clone(), id))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        lock(&self.0.list).retain(|(id, _)| *id != self.1);
    }
}

/// One of the `MAX_CLIENTS` clients that may be served at a time.
struct Seat<'a>(&'a App);

impl Seat<'_> {
    fn take(app: &App) -> Option<Seat<'_>> {
        let free = |taken: usize| (taken < MAX_CLIENTS).then_some(taken + 1);
        app.clients.fetch_update(SeqCst, SeqCst, free).ok().map(|_| Seat(app))
    }
}

impl Drop for Seat<'_> {
    fn drop(&mut self) {
        self.0.clients.fetch_sub(1, SeqCst);
    }
}

fn handle(app: &Arc<App>, mut stream: TcpStream, arriving: Place) -> io::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    stream.set_nodelay(true)?;
    let req = read_request(&mut stream, REQUEST_DEADLINE);
    drop(arriving);
    let req = match req {
        Ok(r) => r,
        Err(e) if e.kind() == io::ErrorKind::InvalidData => return error(&stream, 400, &e.to_string()),
        Err(e) => return Err(e),
    };
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    // The owner's window needs no seat: Pause has to work however many clients there are.
    if control::owns(&req.path) {
        return control::handle(app, &stream, &req);
    }
    let from_page = req.path == "/live" && req.header("origin").is_some();
    let refusal = if from_page { app.control.refuse_live(&req) } else { refuse(app, &req) };
    if let Some(refusal) = refusal {
        return error(&stream, refusal.0, refusal.1);
    }
    // Neither does the user's "stop".
    if req.method == "POST" && req.path == "/halt" {
        return post_halt(app, &stream, &req);
    }
    let Some(_seat) = Seat::take(app) else {
        return error(&stream, 503, "too many clients are connected at once");
    };
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/health") => json_response(&stream, 200, &json!({"ok": true})),
        ("GET", "/stats") => json_response(&stream, 200, &stats(app)),
        ("GET", "/presets") => json_response(&stream, 200, &presets::to_json()),
        ("GET", "/frame") => get_frame(app, &stream, &req),
        ("GET", "/elements") => get_elements(app, &stream, &req),
        ("POST", "/wake") => post_wake(app, &stream, &req),
        ("GET", "/hand") => get_hand(app, &stream, &req),
        ("GET", "/done") => get_done(app, &stream, &req),
        ("POST", "/act") => post_act(app, &stream, &req),
        ("GET", "/changes") => get_changes(app, &stream, &req),
        ("POST", "/changes/end") => {
            app.hub.changes.hears_them();
            json_response(&stream, 200, &json!({"ok": true}))
        }
        ("POST", "/order" | "/order/learn" | "/order/wrong") => post_order(app, &stream, &req),
        ("GET", "/halt") => get_halt(app, &stream, &req),
        ("GET", "/live") if req.is_websocket() => ws_live(app, stream, req),
        ("GET", "/live") => http_live(app, &stream, &req),
        ("GET", "/stream") if req.is_websocket() => ws_session(app, stream, req),
        ("GET", "/stream") => error(&stream, 426, "this endpoint speaks WebSocket"),
        (
            _,
            "/health" | "/stats" | "/presets" | "/frame" | "/elements" | "/wake" | "/hand" | "/done" | "/stream"
            | "/live" | "/act" | "/changes" | "/changes/end" | "/halt" | "/order" | "/order/learn" | "/order/wrong",
        ) => error(&stream, 405, "method not allowed"),
        _ => error(&stream, 404, "not found"),
    }
}

/// Why this request is not answered, if it is not. The token keeps out other users of this computer and
/// apps that may not read the owner's files. A page in a browser has no business here even with it.
fn refuse(app: &App, req: &Request) -> Option<(u16, &'static str)> {
    let other_site = req.header("sec-fetch-site").is_some_and(|s| s != "none" && s != "same-origin");
    if other_site || req.header("origin").is_some() {
        return Some((403, "browser requests are refused"));
    }
    let query_token = req.is_websocket().then(|| req.param("token")).flatten();
    let given = req.header("authorization").and_then(|v| v.strip_prefix("Bearer ")).or(query_token);
    let ok = given.is_some_and(|g| constant_time_eq(g.as_bytes(), app.token.as_bytes()));
    (!ok).then_some((
        401,
        "missing or wrong bearer token; it is in ~/.eyeline/token unless eyeline was given another one",
    ))
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn stats(app: &App) -> Value {
    let hub = &app.hub;
    let running = hub.running();
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "rss_mb": round(rss_mb(), 1),
        "cpu_pct": round(hub.cpu_pct() as f64, 2),
        "capture_fps_effective": if running { hub.effective_fps().unwrap_or(0.0) } else { 0.0 },
        "capture_running": running,
        "capture_error": hub.capture_error(),
        "frames_captured": hub.captured.load(Relaxed),
        "frames_dropped_interval": hub.dropped_interval.load(Relaxed),
        "frames_unchanged": hub.unchanged.load(Relaxed),
        "frames_published": hub.published.load(Relaxed),
        "encodes": app.encoder.encodes.load(Relaxed),
        "encode_cache_hits": app.encoder.cache_hits.load(Relaxed),
        "clients": hub.clients(),
        "input": app.input.state(),
        "halted": app.input.is_halted(),
        "cpu_budget_pct": app.budget,
        "demanded_fps": hub.demanded_fps(),
        "governor_limit_fps": round(hub.limit() as f64, 2),
        "live": {
            "viewers": app.live.viewers(),
            "pictures": app.live.units.load(Relaxed),
            "bytes": app.live.bytes.load(Relaxed),
            "error": app.live.error(),
        },
        "process_cpu_seconds": round(cpu_seconds(), 2),
    })
}

fn round(x: f64, places: i32) -> f64 {
    let m = 10f64.powi(places);
    (x * m).round() / m
}

fn get_frame(app: &App, stream: &TcpStream, req: &Request) -> io::Result<()> {
    let want = match Want::from_params(&req.query) {
        Ok(w) => w,
        Err(e) => return error(stream, 400, &e),
    };
    if let Some(name) = req.param("app") {
        return get_window(app, stream, req, name, &want.view);
    }
    let after = match req.param("after").map(str::parse::<u64>) {
        None => None,
        Some(Ok(n)) => Some(n),
        Some(Err(_)) => return error(stream, 400, "after must be a frame seq"),
    };
    // The numbers begin again with each start of eyeline, so nothing is known about a frame from the future.
    let after = after.filter(|n| app.hub.meta(None).is_some_and(|newest| *n <= newest.seq));
    let wait_ms = match req.param("wait_ms").map(str::parse::<u64>) {
        None => 0,
        Some(Ok(n)) => n.min(MAX_WAIT_MS),
        Some(Err(_)) => return error(stream, 400, "wait_ms must be a whole number"),
    };

    let _look = app.control.look(control::client_name(req));
    let demand = app.hub.join(want.fps);
    if after.is_none() || wait_ms == 0 {
        app.hub.catch_up();
    }
    let mut timeout = Duration::from_millis(wait_ms);
    // With capture stopped there is no frame yet: give it time to deliver the first one.
    if app.hub.latest().is_none() && timeout.is_zero() {
        timeout = FIRST_FRAME_WAIT;
    }
    let deadline = Instant::now() + timeout;
    let mut seen = after.unwrap_or(0);
    let found = loop {
        let Some(frame) = app.hub.wait_after(seen, deadline.saturating_duration_since(Instant::now())) else {
            break None;
        };
        let change = after.map_or(1.0, |a| app.hub.change_after(a, &frame));
        if change >= want.min_change {
            break Some((frame, change));
        }
        seen = frame.seq;
    };

    let result = match found {
        _ if app.hub.paused() => error(stream, 423, PAUSED),
        None => {
            // An answer without a picture has no room for words but this.
            let why = match after {
                Some(n) => format!("nothing has changed since picture {n}"),
                None => app.hub.capture_error().unwrap_or_else(|| NO_PICTURE.into()),
            };
            let why: String = why.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
            respond(stream, 204, &[("X-Reason", why)], b"")
        }
        Some((frame, change)) => match app.encoder.encode(&frame, &want.view) {
            Ok(enc) => {
                shown(app, req, Of::Screen, &frame, &enc);
                respond(stream, 200, &frame_headers(&frame, &enc, change), &enc.jpeg)
            }
            Err(e) => error(stream, 500, &e),
        },
    };
    demand.hold_for(LINGER);
    result
}

/// Whoever asked gets this picture now. One that is too small to read tells nobody anything, and with `unseen` the program
/// that asks keeps it to itself.
fn shown(app: &App, req: &Request, of: Of, frame: &Frame, picture: &Encoded) {
    if req.param("unseen").is_some() || picture.width.max(picture.height) < READABLE {
        return;
    }
    let session = session(req);
    // The eye gives the pictures that it asks for to its AI.
    let is_the_eye = session.is_empty() && control::client_name(req) == bar::NAME;
    app.input.shown(if is_the_eye { BAR_SESSION } else { &session }, of, frame);
}

/// A picture of the window in which an app works, also when others cover it.
fn get_window(app: &App, stream: &TcpStream, req: &Request, name: &str, view: &View) -> io::Result<()> {
    if req.param("after").is_some() {
        return error(stream, 400, "after goes with the picture of the whole screen only");
    }
    let paused = || app.settings.get().paused;
    if paused() {
        return error(stream, 423, PAUSED);
    }
    let _look = app.control.look(control::client_name(req));
    let window = match app.input.elements.in_picture(name) {
        Ok(window) => window,
        Err(e) => return act_error(stream, &e),
    };
    let place = window.place;
    let size = fit(place.width.max(1), place.height.max(1), view.max_w, view.max_h);
    if req.param("marks").is_some() {
        return match capture::window(window.number, place, size) {
            _ if paused() => error(stream, 423, PAUSED),
            Err(e) => error(stream, 503, &e),
            Ok(frame) => {
                respond(stream, 200, &[("Content-Type", "application/octet-stream".into())], &capture::marks(&frame))
            }
        };
    }
    let taken = capture::window(window.number, place, size).and_then(|frame| {
        let picture = app.encoder.encode_once(&frame, view)?;
        Ok((frame, picture))
    });
    match taken {
        _ if paused() => error(stream, 423, PAUSED),
        Err(e) => error(stream, 503, &e),
        Ok((frame, picture)) => {
            shown(app, req, Of::Window { number: window.number, pid: window.pid }, &frame, &picture);
            let mut headers = picture_headers(&frame, &picture);
            headers.push(("X-Window", window.number.to_string()));
            respond(stream, 200, &headers, &picture.jpeg)
        }
    }
}

/// `GET /elements` will come soon. A browser needs some time before it tells what its page holds.
fn post_wake(app: &App, stream: &TcpStream, req: &Request) -> io::Result<()> {
    if app.settings.get().paused {
        return error(stream, 423, PAUSED);
    }
    match app.input.elements.wake(req.param("app")) {
        Ok(()) => json_response(stream, 200, &json!({"ok": true})),
        Err(e) => act_error(stream, &e),
    }
}

/// What can be used in the window of an app, with places in the picture that `/frame` gives for the same request.
fn get_elements(app: &App, stream: &TcpStream, req: &Request) -> io::Result<()> {
    let want = match Want::from_params(&req.query) {
        Ok(w) => w,
        Err(e) => return error(stream, 400, &e),
    };
    let only_tabs = match req.param("only") {
        None => false,
        Some("tabs") => true,
        Some(_) => return error(stream, 400, "only can be tabs"),
    };
    if app.settings.get().paused {
        return error(stream, 423, PAUSED);
    }
    let _look = app.control.look(control::client_name(req));
    let named = req.param("app");
    if let Some(words) = req.param("says") {
        let Some(name) = named.filter(|_| !words.trim().is_empty()) else {
            return error(stream, 400, "says goes with app, and is not empty");
        };
        return match app.input.elements.says(name, words) {
            Ok(says) => json_response(stream, 200, &json!({"says": says})),
            Err(e) => act_error(stream, &e),
        };
    }
    let texts = match req.param("texts").map(|_| app.input.elements.texts(named)).transpose() {
        Ok(texts) => texts,
        Err(e) => return act_error(stream, &e),
    };
    let found = match req.param("opened") {
        Some(_) => app.input.elements.of_page(named),
        None => app.input.elements.of(named, only_tabs),
    };
    let window = match found {
        Ok(window) => window,
        Err(e) => return act_error(stream, &e),
    };
    let (seen, size) = match named {
        Some(_) => ((window.frame.x, window.frame.y, window.frame.w, window.frame.h), None),
        None => match app.camera.screen(app.hub.meta(None)) {
            Ok((s, size)) => ((s.x.into(), s.y.into(), s.width.into(), s.height.into()), Some(size)),
            Err(e) => return error(stream, 503, &e),
        },
    };
    let (w, h) = size.unwrap_or((seen.2.round() as u32, seen.3.round() as u32));
    let (w, h) = fit(w.max(1), h.max(1), want.view.max_w, want.view.max_h);
    let scale = (f64::from(w) / seen.2.max(1.0), f64::from(h) / seen.3.max(1.0));
    let elements: Vec<Value> = window
        .elements
        .iter()
        .map(|found| {
            let place = &found.place;
            let mut told = json!(found);
            told["x"] = json!(((place.x + place.w / 2.0 - seen.0) * scale.0).round() as i64);
            told["y"] = json!(((place.y + place.h / 2.0 - seen.1) * scale.1).round() as i64);
            told["w"] = json!((place.w * scale.0).round() as i64);
            told["h"] = json!((place.h * scale.1).round() as i64);
            told
        })
        .collect();
    let mut picture = json!({"w": w, "h": h});
    if named.is_some() {
        picture["window"] = json!(window.number);
    }
    let mut told = json!({"app": window.app, "window": window.title, "picture": picture, "elements": elements});
    if window.is_partial {
        told["partial"] = true.into();
    }
    if let Some(texts) = texts {
        told["texts"] = json!(texts);
    }
    json_response(stream, 200, &told)
}

/// What eyeline's own hand does next, for the bar that draws it.
fn get_hand(app: &App, stream: &TcpStream, req: &Request) -> io::Result<()> {
    let after = match req.param("after").map(str::parse::<u64>) {
        // Whoever knows nothing yet is told at once.
        None => return json_response(stream, 200, &json!(app.input.hand.now())),
        Some(Ok(n)) => n,
        Some(Err(_)) => return error(stream, 400, "after must be a number that /hand gave"),
    };
    json_response(stream, 200, &json!(app.input.hand.after(after, HAND_WAIT)))
}

/// What the eye's AI did in the last `within` milliseconds.
fn get_done(app: &App, stream: &TcpStream, req: &Request) -> io::Result<()> {
    let Some(within) = req.param("within").and_then(|ms| ms.parse().ok()) else {
        return error(stream, 400, "within must be a number of milliseconds");
    };
    json_response(stream, 200, &json!({"done": app.input.hand.done(Duration::from_millis(within))}))
}

/// The user said stop, or with `off` something new. With `task`, only that one of the AI's tasks is meant, and with an empty
/// one the conversation.
#[derive(Default, Deserialize)]
struct Halt {
    task: Option<String>,
    #[serde(default)]
    off: bool,
}

fn post_halt(app: &App, stream: &TcpStream, req: &Request) -> io::Result<()> {
    let halt = match req.body.as_slice() {
        [] => Halt::default(),
        body => match serde_json::from_slice::<Halt>(body) {
            Ok(halt) => halt,
            Err(e) => return error(stream, 400, &format!("bad JSON: {e}")),
        },
    };
    let task = halt.task.as_deref();
    if halt.off {
        app.input.lift(task)
    } else {
        app.input.halt(task)
    }
    json_response(stream, 200, &json!({"ok": true}))
}

/// Whether the user has stopped the client that asks, or this task of it. With `after`, a count from an earlier answer, a stop since then
/// counts too, and the answer waits up to `wait_ms` for one. `new=1` says that an eye has just started this client.
fn get_halt(app: &App, stream: &TcpStream, req: &Request) -> io::Result<()> {
    let (after, wait) = (req.param("after").map(str::parse), req.param("wait_ms").map(str::parse));
    let (Ok(after), Ok(wait)) = (after.transpose(), wait.transpose()) else {
        return error(stream, 400, "after and wait_ms must be whole numbers");
    };
    let wait = Duration::from_millis(wait.unwrap_or(0)).min(HAND_WAIT);
    let session = session(req);
    if req.param("new") == Some("1") {
        app.input.begins(&session);
    }
    let (count, halted) = app.input.halted((&session, req.param("task")), after, wait);
    json_response(stream, 200, &json!({"halted": halted, "count": count}))
}

/// What a sentence for the eye asks for, if no AI has to think about it. Nothing is done yet. And whether what the AI did for
/// one was right, so that it can be done without it the next time.
fn post_order(app: &App, stream: &TcpStream, req: &Request) -> io::Result<()> {
    let record = app.input.record();
    let told = match req.path.as_str() {
        "/order/learn" => serde_json::from_slice(&req.body).map(|carried| app.orders.learn(&carried, record)),
        "/order/wrong" => serde_json::from_slice(&req.body).map(|wrong| app.orders.wrong(&wrong)),
        _ => {
            let look = || {
                let _look = app.control.look(control::client_name(req));
                if app.settings.get().paused { None } else { app.input.elements.of(None, false).ok() }
            };
            serde_json::from_slice(&req.body).map(|asked| app.orders.look_up(&asked, record, look))
        }
    };
    match told {
        Ok(told) => json_response(stream, 200, &told),
        Err(e) => error(stream, 400, &format!("bad JSON: {e}")),
    }
}

/// Carry out some steps. With `watch`, so many seconds, the answer comes that long after the last of them and says as well
/// what has changed on the screen since that one, with places in the picture that `/frame` gives for the same parameters.
fn post_act(app: &App, stream: &TcpStream, req: &Request) -> io::Result<()> {
    let result = serde_json::from_slice::<Value>(&req.body)
        .map_err(|e| ActError::new(400, format!("bad JSON: {e}")))
        .and_then(|body| {
            let (items, task, care) = with_task(&body)?;
            let view = Want::from_params(&req.query).map_err(|e| ActError::new(400, e))?.view;
            let watch = watch_of(&body, view, req.param("app"))?;
            carry_out(app, stream, session(req), (task, care), items, watch)
        });
    match result {
        Ok(done) => json_response(stream, 200, &carried(done)),
        Err(e) => act_error(stream, &e),
    }
}

/// How long to watch after the steps, if they are to be watched.
fn watch_of(body: &Value, view: View, app: Option<&str>) -> Result<Option<Wanted>, ActError> {
    let Some(seconds) = body.get("watch").filter(|seconds| !seconds.is_null()) else { return Ok(None) };
    Wanted::new(seconds.as_f64(), view, app).map(Some).map_err(|e| ActError::new(400, e))
}

/// What changes on the screen in the next `seconds`, in words and as a list. It costs no picture, and catches what is over
/// before anybody could look.
fn get_changes(app: &App, stream: &TcpStream, req: &Request) -> io::Result<()> {
    let seconds = req.param("seconds").and_then(|seconds| seconds.parse().ok());
    let wanted = Want::from_params(&req.query).and_then(|want| Wanted::new(seconds, want.view, req.param("app")));
    let wanted = match wanted {
        Ok(wanted) => wanted,
        Err(e) => return error(stream, 400, &e),
    };
    if app.settings.get().paused {
        return error(stream, 423, PAUSED);
    }
    if let Some(Err(e)) = req.param("app").map(|name| app.input.elements.in_picture(name)) {
        return act_error(stream, &e);
    }
    let _look = app.control.look(control::client_name(req));
    let watched = while_it_waits(stream, |waits| {
        let (task, care) =
            (Task { id: req.param("task").unwrap_or_default().into(), ..Task::default() }, Care::default());
        let asker = Asker { session: session(req), task, waits, since: 0, care };
        let watching = Watching::begin(app, wanted, asker)?;
        match watching.blind() {
            Some(why) => Err(ActError::new(503, why)),
            None => watching.end(),
        }
    });
    match watched {
        Ok(told) => json_response(stream, 200, &told),
        Err(e) => act_error(stream, &e),
    }
}

/// What the steps came to, and what was seen after them.
type Carried = (Vec<Outcome>, Option<Value>);

fn carried((did, changes): Carried) -> Value {
    let mut told = json!({"ok": true, "did": did});
    if let Some(changes) = changes {
        told["changes"] = changes;
    }
    told
}

/// One action or a list of them, or `{"actions": [...]}` with the `task` of a client that does several things at once, and
/// with how closely they are watched.
fn with_task(body: &Value) -> Result<(Vec<Item>, Task, Care), ActError> {
    let Some(actions) = body.get("actions") else {
        return Ok((parse_items(body)?, Task::default(), Care::default()));
    };
    let task = body.get("task").map_or_else(|| Ok(Task::default()), |task| serde_json::from_value(task.clone()));
    let task = task.map_err(|e| ActError::new(400, format!("bad task: {e}")))?;
    let care = Care::deserialize(body).map_err(|e| ActError::new(400, format!("bad check, before or more: {e}")))?;
    Ok((parse_items(actions)?, task, care))
}

/// What a connector calls itself so that its keys go only where it clicked, not where another one did.
fn session(req: &Request) -> String {
    req.header("x-eyeline-session").unwrap_or_default().into()
}

/// Act for the client at the other end of `stream`, for as long as it waits for the answer.
fn carry_out(
    app: &App,
    stream: &TcpStream,
    session: String,
    (task, care): (Task, Care),
    items: Vec<Item>,
    watch: Option<Wanted>,
) -> Result<Carried, ActError> {
    while_it_waits(stream, |waits| {
        let asker = Asker { session, task, waits, since: 0, care };
        // Whoever may not act is told so, and nobody watches the screen for that.
        let Some(wanted) = watch.filter(|_| app.input.state() != "disabled" && !app.settings.get().paused) else {
            return Ok((app.input.act(&app.hub, items, asker)?, None));
        };
        let mut watching = Watching::begin(app, wanted, asker.clone())?;
        let did = watching.along(|| app.input.act(&app.hub, items, asker))?;
        match watching.end() {
            Ok(changes) => Ok((did, Some(changes))),
            Err(e) => Err(ActError { did, ..e }),
        }
    })
}

/// Do something for the client at the other end of `stream`, and tell it whether that one still waits for the answer.
fn while_it_waits<T>(
    stream: &TcpStream,
    work: impl FnOnce(Arc<dyn Fn() -> bool + Send + Sync>) -> Result<T, ActError>,
) -> Result<T, ActError> {
    let internal = |e: io::Error| ActError::new(500, e.to_string());
    let client = Arc::new(stream.try_clone().map_err(internal)?);
    let watched = Arc::downgrade(&client);
    stream.set_nonblocking(true).map_err(internal)?;
    let done = work(Arc::new(move || watched.upgrade().is_some_and(|client| !hung_up(&client))));
    drop(client);
    stream.set_nonblocking(false).map_err(internal)?;
    done
}

/// Whether the other end of a socket that does not block has closed it.
fn hung_up(stream: &TcpStream) -> bool {
    let mut next = [0];
    match stream.peek(&mut next) {
        // A WebSocket client says goodbye first, in a message that begins with this byte.
        Ok(read) => read == 0 || next == [0x88],
        Err(e) => e.kind() != io::ErrorKind::WouldBlock && e.kind() != io::ErrorKind::Interrupted,
    }
}

fn act_error(stream: &TcpStream, e: &ActError) -> io::Result<()> {
    json_response(stream, e.status, &refused(e))
}

fn refused(e: &ActError) -> Value {
    let mut told = json!({"ok": false, "error": e.message, "did": e.did});
    if e.look {
        told["look"] = true.into();
    }
    told
}

fn picture_headers(frame: &Frame, enc: &Encoded) -> Vec<(&'static str, String)> {
    let s = frame.screen;
    vec![
        ("Content-Type", "image/jpeg".into()),
        ("X-Width", enc.width.to_string()),
        ("X-Height", enc.height.to_string()),
        ("X-Screen", format!("{},{},{},{}", s.x, s.y, s.width, s.height)),
    ]
}

fn frame_headers(frame: &Frame, enc: &Encoded, change: f32) -> Vec<(&'static str, String)> {
    let mut headers = picture_headers(frame, enc);
    headers.extend([("X-Seq", frame.seq.to_string()), ("X-Change", format!("{change:.4}"))]);
    headers
}

/// A socket whose first bytes were already read: the WebSocket handshake reads them again.
struct Replay {
    pre: Cursor<Vec<u8>>,
    stream: TcpStream,
}

impl Read for Replay {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        match self.pre.read(out)? {
            0 => self.stream.read(out),
            n => Ok(n),
        }
    }
}

impl Write for Replay {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.stream.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// One connected /stream client: what it asked for and what it has been sent.
struct Client {
    session: String,
    want: Want,
    demand: Demand,
    last_seq: u64,
    /// Size and tile hashes of the last frame sent; pixels are not kept per client.
    last_sent: Option<Meta>,
    next_push: Instant,
    /// Takeovers already announced to this client.
    seen_takeovers: u64,
    /// Whether this client was last told that eyeline is paused.
    told_paused: bool,
}

fn ws_session(app: &Arc<App>, stream: TcpStream, req: Request) -> io::Result<()> {
    let (name, session) = (control::client_name(&req), session(&req));
    let want = match Want::from_params(&req.query) {
        Ok(w) => w,
        Err(e) => return error(&stream, 400, &e),
    };
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_BODY))
        .max_frame_size(Some(MAX_BODY))
        .read_buffer_size(8 * 1024)
        .write_buffer_size(0);
    let replay = Replay { pre: Cursor::new(req.raw), stream };
    let mut ws = tungstenite::accept_with_config(replay, Some(config)).map_err(|e| io::Error::other(e.to_string()))?;
    ws.get_ref().stream.set_read_timeout(Some(WS_TICK))?;

    let _look = app.control.look(name);
    let mut client = Client {
        session,
        demand: app.hub.join(want.fps),
        want,
        last_seq: 0,
        last_sent: None,
        next_push: Instant::now(),
        seen_takeovers: app.input.human_epoch(),
        told_paused: false,
    };
    loop {
        let step = client.push(app, &mut ws).and_then(|()| match ws.read() {
            Ok(Message::Text(text)) => client.handle_text(app, &mut ws, text.as_str()),
            Ok(Message::Close(_)) => Err(WsError::ConnectionClosed),
            Ok(_) => Ok(()),
            Err(WsError::Io(e)) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => Ok(()),
            Err(e) => Err(e),
        });
        if step.is_err() {
            return Ok(());
        }
    }
}

type Ws = WebSocket<Replay>;

/// How long a live viewer waits for a picture before the reason is looked up.
const LIVE_WAIT: Duration = Duration::from_secs(1);
/// How long a live viewer's socket is checked for a message between two pictures.
const LIVE_READ: Duration = Duration::from_millis(1);

/// The live video as one endless H.264 response, for players and programs that read a plain stream.
fn http_live(app: &App, mut stream: &TcpStream, req: &Request) -> io::Result<()> {
    let _look = app.control.look(control::client_name(req));
    let mut watch = app.live.watch();
    let mut started = false;
    loop {
        match watch.next(LIVE_WAIT, &app.settings) {
            Ok(unit) => {
                if !started {
                    let head = "HTTP/1.1 200 OK\r\nContent-Type: video/h264\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
                    stream.write_all(head.as_bytes())?;
                    started = true;
                }
                stream.write_all(&unit.data)?;
            }
            Err(RecvTimeoutError::Timeout) => match no_picture(app) {
                Some(reason) if started => return Err(io::Error::other(reason)),
                Some(reason) => return error(stream, 503, &reason),
                None => {}
            },
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn no_picture(app: &App) -> Option<String> {
    if app.settings.get().paused { Some("eyeline is paused by its owner".into()) } else { app.live.error() }
}

/// The live video over a WebSocket. Each picture is one binary message: a 20-byte header (big
/// endian: u32 flags with bit 0 set when decoding can start here, u64 microseconds, u32 width,
/// u32 height) and then the H.264 bytes in Annex B form. When there is no picture, a text
/// message says why: `{"type":"waiting","reason":...}`. A viewer that lost its place sends `key`
/// to get a picture it can start from.
fn ws_live(app: &Arc<App>, stream: TcpStream, req: Request) -> io::Result<()> {
    // The owner's own window is not one of the clients the owner wants to know about.
    let from_page = req.header("origin").is_some();
    let _look = (!from_page).then(|| app.control.look(control::client_name(&req)));
    let replay = Replay { pre: Cursor::new(req.raw), stream };
    let config = WebSocketConfig::default().max_message_size(Some(MAX_BODY)).write_buffer_size(0);
    let greet = |_: &WsRequest, mut response: WsResponse| {
        // A browser drops the connection unless one of the protocols it offered is confirmed.
        if from_page {
            response.headers_mut().insert("Sec-WebSocket-Protocol", HeaderValue::from_static(control::LIVE_PROTOCOL));
        }
        Ok(response)
    };
    let mut ws = tungstenite::accept_hdr_with_config(replay, greet, Some(config))
        .map_err(|e| io::Error::other(e.to_string()))?;
    ws.get_ref().stream.set_read_timeout(Some(LIVE_READ))?;
    let mut watch = app.live.watch();
    let mut told: Option<String> = None;
    loop {
        let sent = match watch.next(LIVE_WAIT, &app.settings) {
            Ok(unit) => {
                told = None;
                let mut message = Vec::with_capacity(20 + unit.data.len());
                message.extend_from_slice(&u32::from(unit.key).to_be_bytes());
                message.extend_from_slice(&unit.micros.to_be_bytes());
                message.extend_from_slice(&unit.width.to_be_bytes());
                message.extend_from_slice(&unit.height.to_be_bytes());
                message.extend_from_slice(&unit.data);
                ws.send(Message::binary(message))
            }
            Err(RecvTimeoutError::Timeout) => match no_picture(app) {
                Some(reason) if told.as_ref() != Some(&reason) => {
                    let text = json!({"type": "waiting", "reason": reason}).to_string();
                    told = Some(reason);
                    ws.send(Message::text(text))
                }
                // Finds out that a viewer left while there was nothing to send.
                _ => ws.send(Message::Ping(Default::default())),
            },
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        // Reading is how a closed window is noticed at once, so the screen is not recorded for it any longer.
        match sent.and_then(|()| ws.read()) {
            Ok(Message::Text(text)) if text.as_str() == "key" => app.live.ask_key(),
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => {}
            Err(WsError::Io(e)) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            Err(_) => return Ok(()),
        }
    }
}

fn ack(id: &Value, outcome: Result<Carried, ActError>) -> Value {
    let mut told = outcome.map_or_else(|e| refused(&e), carried);
    (told["type"], told["id"]) = ("ack".into(), id.clone());
    told
}

impl Client {
    /// Send the newest frame if this client is due one and it changed enough.
    fn push(&mut self, app: &App, ws: &mut Ws) -> Result<(), WsError> {
        let takeovers = app.input.human_epoch();
        if takeovers != self.seen_takeovers {
            self.seen_takeovers = takeovers;
            ws.send(Message::text(json!({"type": "takeover", "by": "human"}).to_string()))?;
        }
        let paused = app.hub.paused();
        if paused != self.told_paused {
            self.told_paused = paused;
            ws.send(Message::text(json!({"type": if paused { "paused" } else { "resumed" }}).to_string()))?;
        }
        if Instant::now() < self.next_push {
            return Ok(());
        }
        let Some(frame) = app.hub.latest().filter(|f| f.seq > self.last_seq) else { return Ok(()) };
        self.last_seq = frame.seq;
        self.next_push = Instant::now() + Duration::from_secs_f32(1.0 / self.want.fps);
        let change = frame.change_since(self.last_sent.as_ref());
        if change < self.want.min_change {
            return Ok(());
        }
        let enc = app.encoder.encode(&frame, &self.want.view).map_err(|e| WsError::Io(io::Error::other(e)))?;
        let s = frame.screen;
        let header = json!({
            "type": "frame", "seq": frame.seq, "width": enc.width, "height": enc.height,
            "change": round(change as f64, 4), "bytes": enc.jpeg.len(), "screen": [s.x, s.y, s.width, s.height],
        });
        // Whoever only watches needs nobody to remember what it saw.
        if app.input.state() != "disabled" && enc.width.max(enc.height) >= READABLE {
            app.input.shown(&self.session, Of::Screen, &frame);
        }
        ws.send(Message::text(header.to_string()))?;
        ws.send(Message::binary(enc.jpeg.to_vec()))?;
        self.last_sent = Some(frame.meta());
        Ok(())
    }

    fn handle_text(&mut self, app: &App, ws: &mut Ws, text: &str) -> Result<(), WsError> {
        let reply = match serde_json::from_str::<Value>(text) {
            Ok(msg) => match msg["op"].as_str() {
                Some("config") => self.config(&msg),
                Some("act") => {
                    let outcome = with_task(&msg).and_then(|(items, task, care)| {
                        let watch = watch_of(&msg, self.want.view, msg["app"].as_str())?;
                        carry_out(app, &ws.get_ref().stream, self.session.clone(), (task, care), items, watch)
                    });
                    ack(&msg["id"], outcome)
                }
                _ => json!({"type": "error", "error": "unknown op"}),
            },
            Err(e) => json!({"type": "error", "error": format!("bad JSON: {e}")}),
        };
        ws.send(Message::text(reply.to_string()))
    }

    fn config(&mut self, msg: &Value) -> Value {
        let params: Params = msg
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| match v {
                Value::String(s) => Some((k.clone(), s.clone())),
                Value::Number(n) => Some((k.clone(), n.to_string())),
                _ => None,
            })
            .collect();
        if let Err(e) = self.want.update(&params) {
            return json!({"type": "error", "error": e});
        }
        self.demand.set_fps(self.want.fps);
        // A new setting deserves a fresh frame right away.
        self.last_seq = 0;
        self.last_sent = None;
        let (w, v) = (&self.want, &self.want.view);
        json!({
            "type": "config", "max_w": v.max_w, "max_h": v.max_h, "q": v.quality,
            "max_bytes": v.max_bytes, "fps": w.fps, "min_change": w.min_change,
        })
    }
}

/// Read the request head and body, giving up (`TimedOut`) when `limit` has passed since the call began.
fn read_request(stream: &mut TcpStream, limit: Duration) -> io::Result<Request> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
    let deadline = Instant::now() + limit;
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    // One read, blocked for at most the time left.
    let read = |stream: &mut TcpStream, chunk: &mut [u8]| -> io::Result<usize> {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(left))?;
        // A read that times out is WouldBlock on Unix and TimedOut on Windows.
        stream
            .read(chunk)
            .map_err(|e| if e.kind() == io::ErrorKind::WouldBlock { io::ErrorKind::TimedOut.into() } else { e })
    };
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > MAX_HEAD {
            return Err(bad("request head too large"));
        }
        match read(stream, &mut chunk)? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    if method.is_empty() || !target.starts_with('/') {
        return Err(bad("malformed request line"));
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();

    let mut req = Request {
        method: method.to_string(),
        path: path.to_string(),
        query: parse_query(query),
        headers,
        body: Vec::new(),
        raw: Vec::new(),
    };
    let len: usize = req.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if len > MAX_BODY {
        return Err(bad("body too large"));
    }
    req.body = buf[head_end + 4..].to_vec();
    while req.body.len() < len {
        match read(stream, &mut chunk)? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => req.body.extend_from_slice(&chunk[..n]),
        }
    }
    req.body.truncate(len);
    req.raw = buf;
    Ok(req)
}

fn parse_query(q: &str) -> Params {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (percent_decode(k), percent_decode(v))
        })
        .collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match b[i] {
            b'+' => out.push(b' '),
            b'%' => match (b.get(i + 1).and_then(|c| hex(*c)), b.get(i + 2).and_then(|c| hex(*c))) {
                (Some(hi), Some(lo)) => {
                    out.push((hi * 16 + lo) as u8);
                    i += 2;
                }
                _ => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn respond(mut stream: &TcpStream, status: u16, headers: &[(&str, String)], body: &[u8]) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        423 => "Locked",
        426 => "Upgrade Required",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    let mut head = format!("HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)
}

pub fn json_response(stream: &TcpStream, status: u16, v: &Value) -> io::Result<()> {
    respond(stream, status, &[("Content-Type", "application/json".into())], v.to_string().as_bytes())
}

pub fn error(stream: &TcpStream, status: u16, msg: &str) -> io::Result<()> {
    json_response(stream, status, &json!({"error": msg}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::for_test(std::env::temp_dir().join("eyeline-no-such-settings.json"), "127.0.0.1:1")
    }

    /// A served app with one frame out, its owner's settings, and the directory to remove at the end.
    fn served(name: &str) -> (Arc<App>, std::net::SocketAddr, std::path::PathBuf) {
        let path = crate::settings::tests::temp(name);
        let app = Arc::new(App { settings: crate::settings::Store::open(path.clone()).unwrap(), ..app() });
        app.hub.set_owner(app.settings.clone());
        app.hub.publish(frame(1));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let serving = app.clone();
        thread::spawn(move || serve(serving, listener));
        (app, addr, path.parent().unwrap().into())
    }

    fn frame(seq: u64) -> Frame {
        let tiles = Arc::from(vec![seq; crate::hub::TILES]);
        Frame { seq, width: 64, height: 36, rgba: vec![9; 64 * 36 * 4], tiles, screen: Default::default() }
    }

    fn get_a_frame(addr: std::net::SocketAddr, query: &str) -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        let head = format!("GET /frame?{query} HTTP/1.1\r\nAuthorization: Bearer client-token\r\n\r\n");
        s.write_all(head.as_bytes()).unwrap();
        let mut reply = Vec::new();
        s.read_to_end(&mut reply).unwrap();
        String::from_utf8_lossy(&reply).into_owned()
    }

    #[test]
    fn a_frame_number_from_before_a_restart_is_unknown_so_everything_has_changed() {
        let (app, addr, _) = served("server-restart");
        app.hub.publish(frame(2));
        for wait_ms in [0, 10000] {
            let began = Instant::now();
            let reply = get_a_frame(addr, &format!("after=50&min_change=0.5&wait_ms={wait_ms}"));
            assert!(reply.starts_with("HTTP/1.1 200 "), "{reply}");
            assert!(reply.contains("X-Seq: 2\r\n") && reply.contains("X-Change: 1.0000\r\n"), "{reply}");
            assert!(began.elapsed() < Duration::from_secs(2));
        }

        // The newest number is known, so its client waits for the next frame.
        let unchanged = get_a_frame(addr, "after=2");
        assert!(unchanged.starts_with("HTTP/1.1 204 "));
        assert!(unchanged.contains("X-Reason: nothing has changed since picture 2\r\n"), "{unchanged}");
        let waiting = thread::spawn(move || get_a_frame(addr, "after=2&wait_ms=10000"));
        thread::sleep(Duration::from_millis(200));
        assert!(!waiting.is_finished());
        app.hub.publish(frame(3));
        assert!(waiting.join().unwrap().contains("X-Seq: 3\r\n"));
    }

    #[test]
    fn a_client_from_before_a_restart_waits_for_the_first_frame_of_the_new_run() {
        let app = Arc::new(app());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (addr, serving) = (listener.local_addr().unwrap(), app.clone());
        thread::spawn(move || serve(serving, listener));
        let waiting = thread::spawn(move || get_a_frame(addr, "after=50&wait_ms=10000"));
        thread::sleep(Duration::from_millis(200));
        app.hub.publish(frame(1));
        assert!(waiting.join().unwrap().contains("X-Seq: 1\r\n"));
    }

    #[test]
    fn a_pause_ends_a_waiting_frame_request_with_423_and_the_reason() {
        let (app, addr, dir) = served("server-frame");
        let get = move |query: &str| (get_a_frame(addr, query), Instant::now());
        assert!(get("").0.starts_with("HTTP/1.1 200"));

        let waiting = thread::spawn(move || get("after=1&wait_ms=10000"));
        thread::sleep(Duration::from_millis(100));
        let paused_at = Instant::now();
        app.settings.update(|s| s.paused = true).unwrap();
        let (reply, ended_at) = waiting.join().unwrap();
        assert!(reply.starts_with("HTTP/1.1 423 ") && reply.contains(PAUSED), "{reply}");
        assert!(ended_at - paused_at < Duration::from_millis(500), "{:?}", ended_at - paused_at);

        // The frame from before the pause is still in the slot here, and must not be handed out.
        assert!(get("").0.starts_with("HTTP/1.1 423 "));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_stream_is_told_once_of_a_pause_and_once_of_the_end_and_gets_no_frame_between() {
        let (app, addr, dir) = served("server-stream");
        let url = format!("ws://{addr}/stream?fps=20&token=client-token");
        let (mut ws, _) = tungstenite::client(url, TcpStream::connect(addr).unwrap()).unwrap();
        ws.get_ref().set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut next = || match ws.read().unwrap() {
            Message::Text(t) => {
                serde_json::from_str::<Value>(t.as_str()).unwrap()["type"].as_str().unwrap().to_string()
            }
            _ => "jpeg".into(),
        };
        assert_eq!([next(), next()], ["frame", "jpeg"]);

        app.settings.update(|s| s.paused = true).unwrap();
        assert_eq!(next(), "paused");
        app.hub.publish(frame(2));
        // Several push rounds, so a repeated notice or a frame would be queued ahead of "resumed".
        thread::sleep(WS_TICK * 8);
        app.hub.clear();
        app.settings.update(|s| s.paused = false).unwrap();
        assert_eq!(next(), "resumed");
        app.hub.publish(frame(3));
        assert_eq!([next(), next()], ["frame", "jpeg"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_client_that_drips_bytes_is_cut_off_at_the_overall_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        // One byte every 40 ms never trips a per-read timeout, and never finishes the request head either.
        let dripper = thread::spawn(move || {
            let mut s = TcpStream::connect(addr).unwrap();
            for byte in b"GET /health HTTP/1.1\r\nX-Slow: ".iter().chain(std::iter::repeat_n(&b'a', 200)) {
                if s.write_all(&[*byte]).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(40));
            }
        });
        let (mut stream, _) = listener.accept().unwrap();
        let began = Instant::now();
        let outcome = read_request(&mut stream, Duration::from_millis(300));
        let took = began.elapsed();
        assert_eq!(outcome.err().map(|e| e.kind()), Some(io::ErrorKind::TimedOut));
        assert!(took >= Duration::from_millis(250) && took < Duration::from_secs(2), "took {took:?}");
        drop(stream);
        dripper.join().unwrap();
    }

    #[test]
    fn a_prompt_client_is_still_served() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let client = thread::spawn(move || {
            let mut s = TcpStream::connect(addr).unwrap();
            s.write_all(b"POST /act?x=1 HTTP/1.1\r\nContent-Length: 5\r\n\r\n").unwrap();
            thread::sleep(Duration::from_millis(50));
            s.write_all(b"hello").unwrap();
        });
        let (mut stream, _) = listener.accept().unwrap();
        let req = read_request(&mut stream, Duration::from_secs(5)).unwrap();
        assert_eq!((req.method.as_str(), req.path.as_str(), req.body.as_slice()), ("POST", "/act", &b"hello"[..]));
        client.join().unwrap();
    }

    #[test]
    fn stats_report_why_capture_stopped_and_clear_it_when_it_works_again() {
        let app = app();
        assert_eq!(stats(&app)["capture_error"], Value::Null);
        app.hub.set_capture_error(Some("Screen Recording permission is missing".into()));
        assert_eq!(stats(&app)["capture_error"], "Screen Recording permission is missing");
        app.hub.set_capture_error(None);
        assert_eq!(stats(&app)["capture_error"], Value::Null);
    }
}
