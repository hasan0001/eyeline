//! The owner's window: the page at `/`, the calls behind it, and the record of who is watching.
//! Every call needs the control key, which AI clients are never given.

use crate::App;
use crate::bar;
use crate::hub::lock;
use crate::server::{Request, constant_time_eq, error, json_response, respond};
use crate::token::{random_token, state_file};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io;
use std::net::{IpAddr, TcpStream};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PAGE: &str = include_str!("../web/control.html");
/// The WebSocket protocol the page speaks. It offers the control key as a second one, because a
/// browser cannot put a header on a WebSocket.
pub const LIVE_PROTOCOL: &str = "eyeline.live";
const KEY_PROTOCOL: &str = "eyeline.key.";
/// Clients remembered. More are kept only while they are all connected, so none is ever hidden.
const MAX_VIEWERS: usize = 20;
const MAX_NAME: usize = 40;
/// A client that comes back within this time is still on the same visit.
const SAME_VISIT: Duration = Duration::from_secs(60);
/// A single picture takes milliseconds. Show who took it for long enough to be read.
const STILL_WATCHING: Duration = Duration::from_secs(10);

pub struct Control {
    key: String,
    host: String,
    viewers: Mutex<Vec<Viewer>>,
}

struct Viewer {
    name: String,
    since: Instant,
    last: Instant,
    connections: usize,
}

/// A client looking at the screen. Dropping it ends the look.
pub struct Look<'a> {
    control: &'a Control,
    name: String,
}

#[derive(Deserialize)]
struct Do {
    #[serde(rename = "do")]
    command: Command,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Command {
    Pause,
    Resume,
    /// Let an AI that waits for the owner's hands to be still go on at once.
    ResumeInput,
    /// Let AIs use the mouse and keyboard at all, or no longer.
    AllowInput,
    ForbidInput,
    OpenBar,
    Quit,
}

/// The address the page is served from: this computer only, whatever else eyeline listens on.
pub fn page_host(bind: &str, port: u16) -> String {
    match bind.parse() {
        Ok(IpAddr::V6(ip)) if ip.is_loopback() => format!("[::1]:{port}"),
        _ => format!("127.0.0.1:{port}"),
    }
}

/// Where the engine at `host` keeps its control key. One file for each port, so that a second engine on
/// another port leaves the first one's window working.
pub fn key_file(host: &str) -> io::Result<PathBuf> {
    let port = host.rsplit_once(':').map_or(host, |(_, port)| port);
    state_file(&format!("control-{port}"))
}

/// Shows that whoever answers at `host` holds `key`, without sending it: a SHA-1 of all three,
/// taken from the WebSocket handshake. `host` keeps one eyeline from answering for another.
pub fn proof(key: &str, host: &str, nonce: &str) -> String {
    tungstenite::handshake::derive_accept_key(format!("{nonce}|{host}|{key}").as_bytes())
}

/// What a client calls itself, made safe to show: letters, digits and plain punctuation only, so
/// it cannot reorder or hide text around it.
pub fn client_name(req: &Request) -> String {
    let clean = |raw: &str| -> String {
        let kept = raw.chars().filter(|c| c.is_alphanumeric() || c.is_ascii_graphic() || *c == ' ');
        kept.collect::<String>().trim().chars().take(MAX_NAME).collect()
    };
    ["x-eyeline-client", "user-agent"]
        .iter()
        .filter_map(|h| req.header(h))
        .map(clean)
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

impl Control {
    pub fn new(key: String, host: String) -> Control {
        Control { key, host, viewers: Mutex::default() }
    }

    pub fn look(&self, name: String) -> Look<'_> {
        let now = Instant::now();
        let mut viewers = lock(&self.viewers);
        if let Some(v) = viewers.iter_mut().find(|v| v.name == name) {
            if v.connections == 0 && v.last.elapsed() > SAME_VISIT {
                v.since = now;
            }
            v.connections += 1;
        } else {
            let gone = viewers.iter().enumerate().filter(|(_, v)| v.connections == 0).min_by_key(|(_, v)| v.last);
            if let Some((oldest, _)) = gone.filter(|_| viewers.len() >= MAX_VIEWERS) {
                viewers.remove(oldest);
            }
            viewers.push(Viewer { name: name.clone(), since: now, last: now, connections: 1 });
        }
        Look { control: self, name }
    }

    /// Why this request cannot be the page's, if it cannot. Another site's page has another
    /// `Origin`, and a name made to point at this computer arrives as another `Host`.
    fn foreign(&self, req: &Request) -> Option<(u16, &'static str)> {
        if req.header("host") != Some(self.host.as_str()) {
            return Some((403, "unexpected Host header; the window lives at the address eyeline opened"));
        }
        let own = |origin: &str| origin.strip_prefix("http://") == Some(self.host.as_str());
        (!req.header("origin").is_none_or(own)).then_some((403, "requests from other pages are refused"))
    }

    fn is_key(&self, given: Option<&str>) -> bool {
        given.is_some_and(|g| constant_time_eq(g.as_bytes(), self.key.as_bytes()))
    }

    /// Why the page may not open the live video, if it may not.
    pub fn refuse_live(&self, req: &Request) -> Option<(u16, &'static str)> {
        let offered = req.header("sec-websocket-protocol").unwrap_or("");
        let key = offered.split(',').find_map(|p| p.trim().strip_prefix(KEY_PROTOCOL));
        self.foreign(req).or_else(|| (!self.is_key(key)).then_some((401, "missing or wrong control key")))
    }
}

impl Drop for Look<'_> {
    fn drop(&mut self) {
        if let Some(v) = lock(&self.control.viewers).iter_mut().find(|v| v.name == self.name) {
            v.connections -= 1;
            v.last = Instant::now();
        }
    }
}

pub fn owns(path: &str) -> bool {
    matches!(path, "/" | "/hello") || path.starts_with("/control/")
}

pub fn handle(app: &App, stream: &TcpStream, req: &Request) -> io::Result<()> {
    let me = &app.control;
    if let Some((status, why)) = me.foreign(req) {
        return error(stream, status, why);
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => return page(me, stream),
        ("GET", "/hello") => {
            let answer = proof(&me.key, &me.host, req.param("nonce").unwrap_or(""));
            return json_response(stream, 200, &json!({"eyeline": answer}));
        }
        _ => {}
    }
    if !me.is_key(req.header("authorization").and_then(|v| v.strip_prefix("Bearer "))) {
        return error(stream, 401, "missing or wrong control key");
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/control/state") => json_response(stream, 200, &state(app)),
        ("POST", "/control/do") => match serde_json::from_slice::<Do>(&req.body) {
            Ok(Do { command }) => run(app, stream, command),
            Err(e) => error(stream, 400, &format!("bad command: {e}")),
        },
        (_, "/" | "/hello" | "/control/state" | "/control/do") => error(stream, 405, "method not allowed"),
        _ => error(stream, 404, "not found"),
    }
}

fn run(app: &App, stream: &TcpStream, command: Command) -> io::Result<()> {
    let pause = |paused: bool| {
        app.settings.update(|s| s.paused = paused).map(drop).map_err(|e| match paused {
            true => format!("Eyeline is paused, but could not save this ({e}). After a restart it may not be paused."),
            false => format!("Eyeline could not save this ({e}), so it stays paused."),
        })
    };
    let done = match command {
        Command::Pause => pause(true),
        Command::Resume => pause(false),
        Command::ResumeInput => app.input.resume().map_err(|e| e.message),
        Command::AllowInput => app.input.allow(true),
        Command::ForbidInput => app.input.allow(false),
        Command::OpenBar => bar::open(None),
        Command::Quit => {
            let _ = json_response(stream, 200, &json!({"ok": true}));
            crate::end(app)
        }
    };
    match done {
        Ok(()) => json_response(stream, 200, &state(app)),
        Err(e) => error(stream, 500, &e),
    }
}

fn state(app: &App) -> Value {
    let mut viewers: Vec<(bool, Duration, Value)> = lock(&app.control.viewers)
        .iter()
        .map(|v| {
            let now = v.connections > 0 || v.last.elapsed() < STILL_WATCHING;
            let ago = if v.connections > 0 { Duration::ZERO } else { v.last.elapsed() };
            let shown = json!({
                "name": v.name, "now": now, "since_s": v.since.elapsed().as_secs(), "last_s": ago.as_secs(),
            });
            (now, ago, shown)
        })
        .collect();
    viewers.sort_by_key(|(now, ago, _)| (!now, *ago));

    // The open window keeps the live video running, so its answer is the fresher one. Where live
    // video does not exist yet, its error says nothing about the screen.
    let live = cfg!(any(target_os = "macos", windows)) && app.live.viewers() > 0;
    let problem = if live { app.live.error() } else { app.hub.capture_error() };
    let status = match () {
        _ if app.settings.get().paused => "paused",
        _ if problem.is_some() => "no_picture",
        _ if viewers.iter().any(|(now, ..)| *now) => "watching",
        _ => "idle",
    };
    json!({
        "status": status,
        "needs_permission": problem.is_some() && !may_capture(),
        "problem": problem,
        "input": app.input.state(),
        "viewers": viewers.into_iter().map(|(.., shown)| shown).collect::<Vec<_>>(),
        "system": std::env::consts::OS,
        "bar": bar::find().is_some(),
    })
}

/// Whether the owner has let eyeline record the screen. Asking does not show a prompt.
#[cfg(target_os = "macos")]
fn may_capture() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
    }
    unsafe { CGPreflightScreenCaptureAccess() }
}

#[cfg(not(target_os = "macos"))]
fn may_capture() -> bool {
    true
}

fn page(me: &Control, stream: &TcpStream) -> io::Result<()> {
    let nonce = random_token()?;
    let policy = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; img-src data:; \
         connect-src 'self' ws://{}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; \
         require-trusted-types-for 'script'; trusted-types 'none'",
        me.host
    );
    let headers = [
        ("Content-Type", "text/html; charset=utf-8".to_string()),
        ("Content-Security-Policy", policy),
        ("X-Frame-Options", "DENY".into()),
        ("X-Content-Type-Options", "nosniff".into()),
        ("Referrer-Policy", "no-referrer".into()),
        ("Cross-Origin-Opener-Policy", "same-origin".into()),
        ("Cross-Origin-Resource-Policy", "same-origin".into()),
        ("Cache-Control", "no-store".into()),
    ];
    respond(stream, 200, &headers, PAGE.replace("{{nonce}}", &nonce).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::{Frame, ScreenGeom, TILES};
    use crate::live::Unit;
    use crate::settings::Store;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::Arc;

    const KEY: &str = "Authorization: Bearer the-control-key";
    /// What an AI client sends, and what every request here sends that names no other key.
    const CLIENT: &str = "Authorization: Bearer client-token";
    const NO_KEY: &str = "X-None: 1";

    /// A real server on a free port, with its own settings file and no way to capture a screen.
    struct Engine {
        app: Arc<App>,
        host: String,
        settings: PathBuf,
    }

    fn engine(name: &str, change: impl FnOnce(&mut App)) -> Engine {
        let settings = std::env::temp_dir().join(format!("eyeline-control-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&settings);
        let settings = settings.join("settings.json");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let mut app = App::for_test(settings.clone(), &host);
        change(&mut app);
        let app = Arc::new(app);
        let serving = app.clone();
        std::thread::spawn(move || crate::server::serve(serving, listener));
        Engine { app, host, settings }
    }

    impl Drop for Engine {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.settings.parent().unwrap());
        }
    }

    impl Engine {
        fn send(&self, line: &str, headers: &[&str], body: &str) -> TcpStream {
            let mut s = TcpStream::connect(&self.host).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let host = if headers.iter().any(|h| h.starts_with("Host:")) {
                String::new()
            } else {
                format!("Host: {}\r\n", self.host)
            };
            let mut extra: String = headers.iter().map(|h| format!("{h}\r\n")).collect();
            if !headers.iter().any(|h| h.starts_with("Authorization:") || *h == NO_KEY) {
                extra += &format!("{CLIENT}\r\n");
            }
            let head = format!("{line} HTTP/1.1\r\n{host}{extra}Content-Length: {}\r\n\r\n{body}", body.len());
            s.write_all(head.as_bytes()).unwrap();
            s
        }

        fn ask(&self, line: &str, headers: &[&str], body: &str) -> (u16, String) {
            let mut reply = Vec::new();
            self.send(line, headers, body).read_to_end(&mut reply).unwrap();
            let reply = String::from_utf8_lossy(&reply).into_owned();
            (reply[9..12].parse().unwrap(), reply)
        }

        fn state(&self) -> Value {
            let (status, reply) = self.ask("GET /control/state", &[KEY], "");
            assert_eq!(status, 200, "{reply}");
            serde_json::from_str(reply.split_once("\r\n\r\n").unwrap().1).unwrap()
        }

        fn order(&self, what: &str, headers: &[&str]) -> u16 {
            self.ask("POST /control/do", headers, &format!("{{\"do\":\"{what}\"}}")).0
        }

        fn take_picture(&self, client: &str) {
            assert_eq!(self.ask("GET /frame", &[client], "").0, 200);
        }

        fn show_a_screen(&self) {
            self.app.hub.publish(Frame {
                seq: 1,
                width: 64,
                height: 36,
                rgba: vec![90; 64 * 36 * 4],
                tiles: vec![0; TILES].into(),
                screen: ScreenGeom::default(),
            });
        }

        /// Open /live the way the page does. Returns the response head and the socket after it.
        fn live(&self, headers: &[&str]) -> (String, TcpStream) {
            let mut all = vec![
                "Connection: Upgrade",
                "Upgrade: websocket",
                "Sec-WebSocket-Version: 13",
                "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==",
            ];
            all.extend(headers);
            let mut s = self.send("GET /live", &all, "");
            let (mut head, mut byte) = (Vec::new(), [0u8]);
            while !head.ends_with(b"\r\n\r\n") {
                s.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            (String::from_utf8(head).unwrap(), s)
        }
    }

    #[test]
    fn nobody_without_the_control_key_can_resume_a_paused_eyeline() {
        // The bearer token an AI client holds is not the control key.
        let e = engine("key", |_| ());
        assert_eq!(e.order("pause", &[KEY]), 200);
        for wrong in [NO_KEY, CLIENT, "Authorization: Bearer the-control-kez"] {
            assert_eq!(e.order("resume", &[wrong]), 401, "{wrong}");
            assert_eq!(e.ask("GET /control/state", &[wrong], "").0, 401, "{wrong}");
        }
        assert_eq!(e.ask("POST /control/do?key=the-control-key", &[], "{\"do\":\"resume\"}").0, 401);
        assert!(Store::open(e.settings.clone()).unwrap().get().paused);
        assert_eq!(e.state()["status"], "paused");
        assert_eq!(e.order("resume", &[KEY]), 200);
        assert!(!Store::open(e.settings.clone()).unwrap().get().paused);
        assert_eq!(e.state()["status"], "idle");
    }

    #[test]
    fn an_ai_cannot_hand_the_mouse_back_to_itself() {
        let e = engine("takeover", |_| ());
        assert_eq!(e.ask("POST /resume", &[CLIENT], "").0, 404);
        for order in ["resume_input", "allow_input"] {
            assert_eq!(e.order(order, &[CLIENT]), 401);
        }
        assert_eq!(e.ask("POST /act", &[CLIENT], r#"{"type":"wait","ms":1}"#).0, 403);
        assert_eq!(e.state()["input"], "disabled");
    }

    #[test]
    fn pause_and_turn_off_work_at_once_even_when_they_cannot_be_saved() {
        let e = engine("unsaved", |_| ());
        assert_eq!(e.order("allow_input", &[KEY]), 200);
        assert_eq!(e.state()["input"], "agent");
        let folder = e.settings.parent().unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        // A file where the folder was, so that nothing can be saved there.
        std::fs::write(folder, "").unwrap();
        for (order, says) in [("forbid_input", "no longer use the mouse"), ("pause", "Eyeline is paused")] {
            let (status, reply) = e.ask("POST /control/do", &[KEY], &json!({"do": order}).to_string());
            assert!(status == 500 && reply.contains(says) && reply.contains("could not save"), "{reply}");
        }
        assert_eq!((&e.state()["input"], &e.state()["status"]), (&json!("disabled"), &json!("paused")));
        std::fs::remove_file(folder).unwrap();
    }

    #[test]
    fn nobody_sees_the_screen_or_acts_without_the_token() {
        let e = engine("token", |_| ());
        e.show_a_screen();
        for path in ["GET /frame", "GET /live", "GET /stream", "GET /stats", "POST /act"] {
            // Not with the owner's key either: that one is for the window only.
            for wrong in [NO_KEY, KEY, "Authorization: Bearer client-toke"] {
                assert_eq!(e.ask(path, &[wrong], "").0, 401, "{path} {wrong}");
            }
        }
        e.take_picture(CLIENT);
    }

    #[test]
    fn connections_that_say_nothing_and_too_many_clients_do_not_keep_the_owner_from_pause() {
        let e = engine("crowded", |_| ());
        let silent: Vec<TcpStream> = (0..80).map(|_| TcpStream::connect(&e.host).unwrap()).collect();
        let watching: Vec<TcpStream> = (0..64).map(|_| e.send("GET /live", &[], "")).collect();
        let began = Instant::now();
        while e.app.live.viewers() < 64 {
            assert!(began.elapsed() < Duration::from_secs(5), "{} viewers", e.app.live.viewers());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(e.ask("GET /frame", &[], "").0, 503);
        assert_eq!(e.order("pause", &[KEY]), 200);
        assert!(e.app.settings.get().paused);
        drop((silent, watching));
    }

    #[test]
    fn live_video_ends_with_a_pause_and_goes_on_at_a_picture_that_can_be_decoded() {
        let e = engine("live-pause", |_| ());
        let picture = |name: &[u8], key| Unit { data: Arc::from(name), key, micros: 1, width: 4, height: 2 };
        let mut s = e.send("GET /live", &[], "");
        while e.app.live.viewers() == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        e.app.live.publish(picture(b"<first>", true));
        assert_eq!(e.order("pause", &[KEY]), 200);
        // The recorder goes on for a moment, until macOS has stopped it.
        e.app.live.publish(picture(b"<secret>", true));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(e.order("resume", &[KEY]), 200);
        e.app.live.publish(picture(b"<depends on the secret one>", false));
        e.app.live.publish(picture(b"<next>", true));
        let (mut got, mut chunk) = (String::new(), [0u8; 512]);
        while !got.contains("<next>") {
            let n = s.read(&mut chunk).unwrap();
            assert!(n > 0, "{got}");
            got += &String::from_utf8_lossy(&chunk[..n]);
        }
        assert!(got.ends_with("\r\n\r\n<first><next>"), "{got}");
    }

    #[test]
    fn only_the_engines_own_page_may_send_an_origin_and_only_to_the_window_calls() {
        let e = engine("origin", |_| ());
        let own = format!("Origin: http://{}", e.host);
        assert_eq!(e.order("pause", &[KEY, &own]), 200);
        let port = e.host.rsplit_once(':').unwrap().1;
        for foreign in [
            "Origin: https://example.com".to_string(),
            "Origin: null".into(),
            "Origin: http://127.0.0.1:1".into(),
            format!("Origin: https://{}", e.host),
            format!("Origin: http://localhost:{port}"),
            format!("Origin: http://{}.example.com", e.host),
        ] {
            assert_eq!(e.order("resume", &[KEY, &foreign]), 403, "{foreign}");
            assert!(e.live(&[&foreign, "Sec-WebSocket-Protocol: eyeline.key.the-control-key"]).0.contains(" 403 "));
        }
        assert_eq!(e.ask("GET /control/state", &[KEY, "Host: rebound.example.com"], "").0, 403);
        // The page gets no further than its own calls.
        for path in ["GET /frame", "GET /stats", "POST /act"] {
            assert_eq!(e.ask(path, &[KEY, &own], "").0, 403, "{path}");
        }
        assert_eq!(e.ask("GET /frame", &["Sec-Fetch-Site: cross-site"], "").0, 403, "an <img> on another site");
    }

    #[test]
    fn the_page_cannot_be_framed_and_runs_no_script_but_its_own() {
        // The client token never reaches the page, and the page needs no token to load.
        let e = engine("page", |_| ());
        let (status, first) = e.ask("GET /", &[], "");
        let nonce = |reply: &str| reply.split("'nonce-").nth(1).unwrap().split('\'').next().unwrap().to_string();
        assert_eq!(status, 200);
        assert!(first.contains("default-src 'none'") && first.contains("frame-ancestors 'none'"));
        assert!(first.contains("X-Frame-Options: DENY") && !first.contains("unsafe-"));
        assert!(first.contains(&format!("<script nonce=\"{}\">", nonce(&first))) && !first.contains("{{"));
        assert!(!first.contains("client-token") && !first.contains("the-control-key"));
        assert_ne!(nonce(&first), nonce(&e.ask("GET /", &[], "").1));
    }

    #[test]
    fn the_owner_sees_which_client_looks_and_that_it_left() {
        let e = engine("watching", |_| ());
        e.show_a_screen();
        assert_eq!(e.state()["status"], "idle");
        e.take_picture("X-Eyeline-Client: Claude Code");
        let state = e.state();
        assert_eq!((&state["status"], &state["viewers"][0]["name"]), (&json!("watching"), &json!("Claude Code")));
        e.app.control.viewers.lock().unwrap()[0].last -= Duration::from_secs(30);
        let state = e.state();
        assert_eq!((&state["status"], &state["viewers"][0]["now"]), (&json!("idle"), &json!(false)));
        assert_eq!(state["viewers"][0]["last_s"], 30);
    }

    #[test]
    fn a_client_is_named_by_its_header_then_its_program_then_unknown_and_never_by_hidden_characters() {
        let e = engine("names", |_| ());
        e.show_a_screen();
        e.take_picture("User-Agent: curl/8.7");
        e.take_picture("X-Eyeline-Client: \u{202e}\u{200b}");
        e.take_picture(&format!("X-Eyeline-Client: <b onclick=x>\u{202e}{}", "y".repeat(200)));
        let state = e.state();
        let names: Vec<&str> =
            state["viewers"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap()).collect();
        assert_eq!(names.len(), 3);
        assert!(names.contains(&"curl/8.7") && names.contains(&"unknown"));
        assert!(names.contains(&format!("<b onclick=x>{}", "y".repeat(27)).as_str()), "{names:?}");
    }

    #[test]
    fn many_made_up_names_do_not_grow_the_list_or_push_out_a_client_that_is_connected() {
        let e = engine("bounded", |_| ());
        e.show_a_screen();
        let (head, _still_open) = e.live(&["X-Eyeline-Client: Real one"]);
        assert!(head.contains(" 101 "), "{head}");
        for n in 0..MAX_VIEWERS + 10 {
            e.take_picture(&format!("X-Eyeline-Client: made up {n}"));
        }
        let state = e.state();
        let viewers = state["viewers"].as_array().unwrap();
        assert_eq!(viewers.len(), MAX_VIEWERS);
        assert!(viewers.iter().any(|v| v["name"] == "Real one" && v["now"] == true));
    }

    #[test]
    fn the_page_opens_the_live_video_with_its_key_and_is_not_listed_as_a_viewer() {
        let e = engine("live", |_| ());
        let own = format!("Origin: http://{}", e.host);
        for refused in [NO_KEY, "Sec-WebSocket-Protocol: eyeline.live, eyeline.key.client-token"] {
            assert!(e.live(&[&own, refused]).0.contains(" 401 "), "{refused}");
        }
        let (head, mut socket) = e.live(&[&own, "Sec-WebSocket-Protocol: eyeline.live, eyeline.key.the-control-key"]);
        assert!(head.contains(" 101 ") && !head.contains("the-control-key"), "{head}");
        assert!(head.to_lowercase().contains("sec-websocket-protocol: eyeline.live\r\n"), "{head}");

        while e.app.live.viewers() == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        e.app.live.publish(Unit { data: Arc::from([7u8; 10]), key: true, micros: 5, width: 4, height: 2 });
        let mut message = [0u8; 2 + 20 + 10];
        socket.read_exact(&mut message).unwrap();
        assert_eq!(message[..2], [0x82, 30]);
        assert_eq!(message[2..22], [0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 4, 0, 0, 0, 2]);
        assert_eq!(e.state()["viewers"], json!([]));

        // A close frame, masked as a browser sends it, ends the recording without waiting for an error.
        socket.write_all(&[0x88, 0x80, 0, 0, 0, 0]).unwrap();
        let closed = Instant::now();
        while e.app.live.viewers() > 0 {
            assert!(closed.elapsed() < Duration::from_millis(1500), "still recording for a closed window");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_failed_capture_is_explained_to_the_owner() {
        let e = engine("problem", |_| ());
        e.app.hub.set_capture_error(Some("the user declined".into()));
        let state = e.state();
        assert_eq!((&state["status"], &state["problem"]), (&json!("no_picture"), &json!("the user declined")));
        assert_eq!(e.order("pause", &[KEY]), 200);
        assert_eq!(e.state()["status"], "paused");
    }

    /// The real page on a made-up screen, to look at it in a browser without recording anything.
    /// Run: ffmpeg -f lavfi -i testsrc2=s=1280x720:r=30:d=10 -c:v libx264 -profile:v high -pix_fmt yuv420p \
    ///        -bf 0 -g 15 -x264-params aud=1:repeat-headers=1 -f h264 screen.h264
    ///      EYELINE_DEMO=screen.h264 cargo test demo_window -- --ignored --nocapture
    #[test]
    #[ignore = "serves until it is stopped"]
    fn demo_window() {
        let video = std::fs::read(std::env::var("EYELINE_DEMO").unwrap()).unwrap();
        // Every picture begins with an access unit delimiter, NAL type 9.
        let mut starts: Vec<usize> =
            (0..video.len() - 4).filter(|&i| video[i..i + 4] == [0, 0, 0, 1] && video[i + 4] & 31 == 9).collect();
        starts.push(video.len());
        let e = engine("demo", |_| ());
        e.show_a_screen();
        println!("http://{}/#the-control-key", e.host);
        for micros in (0u64..).step_by(33_333) {
            let n = (micros / 33_333) as usize % (starts.len() - 1);
            let data = &video[starts[n]..starts[n + 1]];
            let key = data.windows(5).any(|w| w[..4] == [0, 0, 0, 1] && w[4] & 31 == 7);
            if !e.app.settings.get().paused {
                e.app.live.publish(Unit { data: data.into(), key, micros, width: 1280, height: 720 });
            }
            std::thread::sleep(Duration::from_millis(33));
        }
    }
}
