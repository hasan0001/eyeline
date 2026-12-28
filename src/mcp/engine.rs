//! The connector's side of the engine: ask it for pictures, and start it when it is not running.

use crate::input::EYE;
use crate::launch;
use crate::token::{random_token, state_file};
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use std::thread::sleep;
use std::time::{Duration, Instant};

const DEFAULT_PORT: u16 = 7878;
const START_LIMIT: Duration = Duration::from_secs(10);
/// On top of the time a request may wait for a change.
pub const ANSWER_LIMIT: Duration = Duration::from_secs(10);
/// So much longer than `by` a request may take. The engine itself answers sooner, only a window that hangs does not.
const GRACE: Duration = Duration::from_millis(500);
/// How soon a cancelled request hangs up.
const STOP_CHECK: Duration = Duration::from_millis(50);
const MAX_ANSWER: u64 = 32 << 20;

/// Why a tool has no picture to give.
#[derive(Debug)]
pub enum Fault {
    /// In plain words, for the person at the computer.
    Problem(String),
    /// The engine refused, with its reason, and after how many actions.
    Refused(u16, String, usize),
    /// Nothing answers any more.
    Silent,
    /// Whoever answered is not an engine.
    Strange(String),
    /// The window went another way than the AI thought, and it has to look before it goes on: why, and after how many
    /// actions.
    Look(String, usize),
}

/// What goes with some actions.
#[derive(Clone, Copy)]
pub struct Order<'a> {
    /// What they belong to, if several things go on at once.
    pub task: Option<&'a Value>,
    /// So many steps of the same script went before them, and whether more may come.
    pub before: usize,
    pub more: bool,
    /// The person is told that it is done once the last one is seen to have worked.
    pub tells: bool,
    /// And they are told that something is deleted, sent, bought or saved.
    pub claims: bool,
    /// The AI gets a picture right after the last one, so the page that a link opens has to be there by then.
    pub loads: bool,
    /// For so many seconds after the last one the engine looks on, and its answer tells what has changed.
    pub watch: Option<f64>,
}

/// The picture whose pixels are the places that the engine tells: how it is asked for, and the app whose window it shows if it
/// is not the whole screen.
pub type Picture<'a> = (&'a str, Option<&'a str>);

pub struct Frame {
    pub jpeg: Vec<u8>,
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    /// Share of the screen that changed since the frame asked about.
    pub change: f64,
}

/// The picture of one window.
#[derive(Default)]
pub struct Window {
    pub jpeg: Vec<u8>,
    pub number: u64,
    pub width: u32,
    pub height: u32,
}

/// Where the engine is, and who is looking.
pub struct Engine<'a> {
    host: String,
    port: u16,
    token: Option<String>,
    client: String,
    session: String,
    /// Set when the AI no longer wants the answer. Every request then hangs up, which also ends the actions that the
    /// engine is still carrying out.
    stop: &'a AtomicBool,
    /// When the AI has to have its answer, whatever could still be asked for it.
    pub by: Option<Instant>,
}

/// Held while an engine is being started, so that two calls do not start two.
static STARTING: Mutex<()> = Mutex::new(());

impl<'a> Engine<'a> {
    /// The engine at `EYELINE_URL`, started first if it is not running. Made anew for each call,
    /// because the engine writes a new token whenever it starts.
    pub fn reach(client: &str, stop: &'a AtomicBool) -> Result<Engine<'a>, Fault> {
        let url = std::env::var("EYELINE_URL").unwrap_or_else(|_| format!("http://127.0.0.1:{DEFAULT_PORT}"));
        let (host, port) = address(&url).ok_or_else(|| {
            Fault::Problem(format!("EYELINE_URL is {url:?}, but it must look like http://HOST:PORT."))
        })?;
        let engine =
            Engine { host, port, token: None, client: client.into(), session: session().into(), stop, by: None };
        engine.ensure_running(&url)?;
        Ok(Engine { token: token(), ..engine })
    }

    #[cfg(test)]
    pub fn at(port: u16, token: &str, session: &str, stop: &'a AtomicBool) -> Engine<'a> {
        let (client, token) = (String::new(), Some(token.into()));
        Engine { host: "127.0.0.1".into(), port, token, client, session: session.into(), stop, by: None }
    }

    fn ensure_running(&self, url: &str) -> Result<(), Fault> {
        let _one_at_a_time = crate::hub::lock(&STARTING);
        if self.answers() {
            return Ok(());
        }
        if !matches!(self.host.as_str(), "127.0.0.1" | "localhost" | "::1") {
            return Err(Fault::Problem(format!("Eyeline is not answering at {url}. Start it on that computer.")));
        }
        start(self.port, "--background").map_err(Fault::Problem)?;
        let began = Instant::now();
        while began.elapsed() < START_LIMIT {
            if self.answers() {
                return Ok(());
            }
            sleep(Duration::from_millis(100));
        }
        Err(Fault::Problem(format!(
            "Eyeline was started but did not answer within {} seconds. Open Eyeline by hand to see what it says, then \
             try again.",
            START_LIMIT.as_secs()
        )))
    }

    fn answers(&self) -> bool {
        self.connect().is_ok()
    }

    fn connect(&self) -> io::Result<TcpStream> {
        let mut last = io::ErrorKind::NotFound.into();
        for address in (self.host.as_str(), self.port).to_socket_addrs()? {
            match TcpStream::connect_timeout(&address, Duration::from_secs(1)) {
                Ok(stream) => return Ok(stream),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// The newest frame, asked for with the parameters in `view`. With `after`, wait up to `wait` for a newer
    /// one that changed at least `min_change`; `None` means that none came.
    pub fn frame(
        &self,
        view: &str,
        after: Option<u64>,
        wait: Duration,
        min_change: f64,
    ) -> Result<Option<Frame>, Fault> {
        let after = after.map_or(String::new(), |seq| format!("&after={seq}&min_change={min_change}"));
        let path = format!("/frame?wait_ms={}{after}&{view}", wait.as_millis());
        let answer = self.ask("GET", &path, "", wait + ANSWER_LIMIT)?;
        if answer.status == 204 {
            return Ok(None);
        }
        let frame = (|| {
            Some(Frame {
                seq: answer.number("x-seq")?,
                width: answer.number("x-width")?,
                height: answer.number("x-height")?,
                change: answer.number("x-change")?,
                jpeg: answer.body,
            })
        })();
        frame.map(Some).ok_or_else(|| Fault::Strange("a picture without its number and size".into()))
    }

    /// The window in which `app` works, also when others cover it.
    pub fn window(&self, view: &str, app: &str) -> Result<Window, Fault> {
        let answer = self.ask("GET", &format!("/frame?{view}&app={}", encoded(app)), "", ANSWER_LIMIT)?;
        let window = (|| {
            Some(Window {
                number: answer.number("x-window")?,
                width: answer.number("x-width")?,
                height: answer.number("x-height")?,
                jpeg: answer.body,
            })
        })();
        window.ok_or_else(|| Fault::Strange("a picture of a window without its number and size".into()))
    }

    /// What can be used in the window of `app`, or of the app in front.
    pub fn elements(&self, app: Option<&str>, only_tabs: bool) -> Result<Value, Fault> {
        let only = if only_tabs { "&only=tabs" } else { "" };
        let answer = self.ask("GET", &format!("/elements?preset=claude{}{only}", of(app)), "", ANSWER_LIMIT)?;
        serde_json::from_slice(&answer.body).map_err(|e| Fault::Strange(e.to_string()))
    }

    /// The same for a page that has only just opened, but no later than that.
    pub fn elements_of_page(&self, app: &str, limit: Duration) -> Result<Value, Fault> {
        let answer = self.ask("GET", &format!("/elements?preset=claude&opened=1&app={}", encoded(app)), "", limit)?;
        serde_json::from_slice(&answer.body).map_err(|e| Fault::Strange(e.to_string()))
    }

    /// The same, and all the words that stand in that window.
    pub fn read(&self, app: Option<&str>, limit: Duration) -> Result<Value, Fault> {
        let answer = self.ask("GET", &format!("/elements?texts=1{}", of(app)), "", limit)?;
        serde_json::from_slice(&answer.body).map_err(|e| Fault::Strange(e.to_string()))
    }

    /// Whether these words stand in the window of `app`.
    pub fn says(&self, app: &str, words: &str) -> Result<bool, Fault> {
        let path = format!("/elements?app={}&says={}", encoded(app), encoded(words));
        let answer = self.ask("GET", &path, "", ANSWER_LIMIT)?;
        let said = serde_json::from_slice::<Value>(&answer.body).map_err(|e| Fault::Strange(e.to_string()))?;
        said["says"].as_bool().ok_or_else(|| Fault::Strange("no word on whether it says so".into()))
    }

    /// What tells whether the window of `app` has changed since the last time.
    pub fn marks(&self, app: &str) -> Result<Vec<u8>, Fault> {
        let path = format!("/frame?max_w=640&max_h=400&marks=1&app={}", encoded(app));
        Ok(self.ask("GET", &path, "", ANSWER_LIMIT)?.body)
    }

    pub fn stats(&self) -> Result<Value, Fault> {
        let answer = self.ask("GET", "/stats", "", ANSWER_LIMIT)?;
        serde_json::from_slice(&answer.body).map_err(|e| Fault::Strange(e.to_string()))
    }

    /// Carry out these actions, in order, until one is refused. The answer says how each of them went, and for whoever watches
    /// also what has changed, with places in this picture.
    pub fn act(&self, actions: &[Value], order: Order, (view, app): Picture, limit: Duration) -> Result<Value, Fault> {
        let mut body = json!({"actions": actions});
        let more = [
            ("task", order.task.cloned()),
            ("before", (order.before > 0).then(|| order.before.into())),
            ("more", order.more.then_some(true.into())),
            ("tells", order.tells.then_some(true.into())),
            ("claims", (order.tells && order.claims).then_some(true.into())),
            ("loads", order.loads.then_some(true.into())),
            ("watch", order.watch.map(Value::from)),
        ];
        more.into_iter().filter_map(|(name, value)| Some((name, value?))).for_each(|(name, value)| body[name] = value);
        let path = order.watch.map_or("/act".into(), |_| format!("/act?{view}{}", of(app)));
        let answer = self.ask("POST", &path, &body.to_string(), limit)?;
        serde_json::from_slice(&answer.body).map_err(|e| Fault::Strange(e.to_string()))
    }

    /// What changes in the next `seconds`, in words, with places in this picture. A stop of the user ends it, or one of this task.
    pub fn changes(&self, seconds: f64, (view, app): Picture, task: Option<&Value>) -> Result<Value, Fault> {
        let task =
            task.and_then(|task| task["id"].as_str()).map_or(String::new(), |id| format!("&task={}", encoded(id)));
        let path = format!("/changes?seconds={seconds}&{view}{}{task}", of(app));
        let answer = self.ask("GET", &path, "", Duration::from_secs_f64(seconds) + ANSWER_LIMIT)?;
        serde_json::from_slice(&answer.body).map_err(|e| Fault::Strange(e.to_string()))
    }

    /// How many stops of the user there have been, and whether everything or this task is stopped or was since the count
    /// `after`. The engine waits up to `wait` for one.
    pub fn halted(&self, task: Option<&str>, after: Option<u64>, wait: Duration) -> Result<(u64, bool), Fault> {
        let after = after.map_or(String::new(), |count| format!("&after={count}"));
        let task = task.map_or(String::new(), |id| format!("&task={}", encoded(id)));
        let path = format!("/halt?wait_ms={}{after}{task}", wait.as_millis());
        let answer = self.ask("GET", &path, "", wait + ANSWER_LIMIT)?;
        let said = serde_json::from_slice::<Value>(&answer.body).map_err(|e| Fault::Strange(e.to_string()))?;
        let told = said["count"].as_u64().zip(said["halted"].as_bool());
        told.ok_or_else(|| Fault::Strange("no word on whether the user said stop".into()))
    }

    /// Open Eyeline's window, where the owner decides.
    pub fn open_window(&self) -> Result<(), String> {
        start(self.port, "--window")
    }

    fn ask(&self, method: &str, path: &str, body: &str, limit: Duration) -> Result<Answer, Fault> {
        let left = self.by.map(|by| by.saturating_duration_since(Instant::now()) + GRACE);
        let limit = left.map_or(limit, |left| limit.min(left));
        let answer = self.exchange(method, path, body, limit).map_err(|_| Fault::Silent)?;
        let answer = Answer::parse(&answer).ok_or_else(|| Fault::Strange("no HTTP answer".into()))?;
        match answer.status {
            200 | 204 => Ok(answer),
            status => {
                let body = String::from_utf8_lossy(&answer.body).trim().to_string();
                let said = serde_json::from_str::<Value>(&body).unwrap_or_default();
                let reason = said["error"].as_str().map_or(body, str::to_string);
                let did = said["did"].as_array().map_or(0, Vec::len);
                if said["look"] == true {
                    return Err(Fault::Look(reason, did));
                }
                Err(Fault::Refused(status, reason, did))
            }
        }
    }

    fn exchange(&self, method: &str, path: &str, body: &str, limit: Duration) -> io::Result<Vec<u8>> {
        let mut stream = self.connect()?;
        stream.set_read_timeout(Some(STOP_CHECK))?;
        stream.set_write_timeout(Some(limit))?;
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {host}:{}\r\nConnection: close\r\n", self.port);
        if !body.is_empty() {
            request += &format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len());
        }
        if let Some(token) = &self.token {
            request += &format!("Authorization: Bearer {token}\r\n");
        }
        if !self.client.is_empty() {
            request += &format!("X-Eyeline-Client: {}\r\n", self.client);
        }
        request += &format!("X-Eyeline-Session: {}\r\n", self.session);
        let gone = || self.stop.load(SeqCst);
        if gone() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        stream.write_all((request + "\r\n" + body).as_bytes())?;
        let (began, mut stream, mut answer) = (Instant::now(), stream.take(MAX_ANSWER), Vec::new());
        while let Err(e) = stream.read_to_end(&mut answer) {
            // A read that times out is WouldBlock on Unix and TimedOut on Windows.
            let waiting = matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut);
            if !waiting || gone() || began.elapsed() >= limit {
                return Err(e);
            }
        }
        if answer.is_empty() { Err(io::ErrorKind::UnexpectedEof.into()) } else { Ok(answer) }
    }
}

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answer {
    /// The engine ends the connection after each answer, so what arrived is the whole of it, or it broke off.
    fn parse(raw: &[u8]) -> Option<Answer> {
        let end = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
        let mut lines = std::str::from_utf8(&raw[..end]).ok()?.split("\r\n");
        let status = lines.next()?.strip_prefix("HTTP/1.")?.split(' ').nth(1)?.parse().ok()?;
        let headers = lines.filter_map(|line| line.split_once(':'));
        let headers = headers.map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_string())).collect();
        let answer = Answer { status, headers, body: raw[end + 4..].to_vec() };
        let whole = answer.header("content-length").is_none_or(|n| n.parse() == Ok(answer.body.len()));
        whole.then_some(answer)
    }

    fn number<T: FromStr>(&self, name: &str) -> Option<T> {
        self.header(name)?.parse().ok()
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str())
    }
}

/// The part of an address that names an app, if one is meant.
fn of(app: Option<&str>) -> String {
    app.map_or(String::new(), |app| format!("&app={}", encoded(app)))
}

/// A name as it can stand in an address.
fn encoded(name: &str) -> String {
    let plain = |b: &u8| b.is_ascii_alphanumeric() || b"-._".contains(b);
    name.bytes().map(|b| if plain(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn address(url: &str) -> Option<(String, u16)> {
    let place = url.trim().strip_prefix("http://")?.trim_end_matches('/');
    let (host, port) = match place.rsplit_once(':') {
        Some((host, port)) if !port.ends_with(']') => (host, port.parse().ok()?),
        _ => (place, 80),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    (!host.is_empty() && !host.contains(['/', '@', '?', '#', '\r', '\n'])).then(|| (host.into(), port))
}

/// Tell the engine, if there is one, that an eye has started this connector just now, so that a "stop" which was meant for an
/// earlier one does not hold it.
pub fn announce() {
    let stop = AtomicBool::new(false);
    let url = std::env::var("EYELINE_URL").unwrap_or_else(|_| format!("http://127.0.0.1:{DEFAULT_PORT}"));
    if let Some((host, port)) = address(&url) {
        let (token, session) = (token(), session().into());
        let engine = Engine { host, port, token, client: String::new(), session, stop: &stop, by: None };
        let _ = engine.ask("GET", "/halt?new=1", "", ANSWER_LIMIT);
    }
}

/// Tells this connector from every other one, so that its keys go only where it clicked itself. The eye's own begins in a
/// way that the engine knows.
fn session() -> &'static str {
    static SESSION: OnceLock<String> = OnceLock::new();
    SESSION.get_or_init(|| {
        let own = random_token().unwrap_or_else(|_| std::process::id().to_string());
        if super::tools::is_of_the_eye() { format!("{EYE}{own}") } else { own }
    })
}

/// `EYELINE_TOKEN`, or the token the engine keeps for itself when it runs without `--token`.
fn token() -> Option<String> {
    let file = || std::fs::read_to_string(state_file("token").ok()?).ok();
    let token = std::env::var("EYELINE_TOKEN").ok().filter(|t| !t.is_empty()).or_else(file)?;
    let token = token.trim();
    (!token.is_empty() && !token.contains(['\r', '\n'])).then(|| token.into())
}

/// Start the engine on its own, so that it outlives this connector: the one at `EYELINE_APP`, or this very program.
/// `how` is `--background`, or `--window` to open the owner's window, of the running engine if there is one.
fn start(port: u16, how: &str) -> Result<(), String> {
    let place = match std::env::var_os("EYELINE_APP") {
        Some(named) => PathBuf::from(named),
        None => {
            let exe = std::env::current_exe().map_err(|e| format!("Eyeline cannot find itself ({e})."))?;
            // Opened as an app, Eyeline has its own screen permission. Started by the AI app, it would need that one's.
            let app = exe.ancestors().find(|p| cfg!(target_os = "macos") && p.extension() == Some("app".as_ref()));
            app.map_or_else(|| exe.clone(), Path::to_path_buf)
        }
    };
    if !place.exists() {
        return Err(format!(
            "Eyeline is not running and was not found. Looked in: {}. Install it, or set EYELINE_APP to where it is.",
            place.display()
        ));
    }
    let mut options = vec![how.to_string()];
    if port != DEFAULT_PORT {
        options.extend(["--port".into(), port.to_string()]);
    }
    let failed = |e: String| format!("Eyeline could not be started from {}: {e}", place.display());
    // stdin and stdout carry the messages of the connector, so no child may share them.
    if place.extension() == Some("app".as_ref()) {
        let mut open = Command::new("open");
        open.args(["-g", "-n"]).arg(&place).arg("--args").args(options).stdin(Stdio::null());
        let done = open.output().map_err(|e| failed(e.to_string()))?;
        let said = String::from_utf8_lossy(&done.stderr).trim().to_string();
        return if done.status.success() { Ok(()) } else { Err(failed(said)) };
    }
    let mut engine = Command::new(&place);
    engine.args(options).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    launch::outlive_us(&mut engine);
    engine.spawn().map(drop).map_err(|e| failed(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_a_host_and_a_port_and_nothing_else() {
        let is = |url: &str, host: &str, port| assert_eq!(address(url), Some((host.to_string(), port)), "{url}");
        is("http://127.0.0.1:7878", "127.0.0.1", 7878);
        is("http://localhost/", "localhost", 80);
        is("http://[::1]:9000/", "::1", 9000);
        for bad in ["127.0.0.1:7878", "https://127.0.0.1", "http://", "http://a:b", "http://me@host:1", "http://h/x:1"]
        {
            assert_eq!(address(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_name_of_an_app_cannot_add_anything_to_a_request() {
        assert_eq!(encoded("Mail"), "Mail");
        assert_eq!(encoded("Ö & Co\r\n?x=1"), "%C3%96%20%26%20Co%0D%0A%3Fx%3D1");
    }

    #[test]
    fn nobody_waits_for_a_window_that_hangs_when_the_ai_needs_its_answer() {
        // It takes every request and answers none.
        let hangs = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let stop = AtomicBool::new(false);
        let mut engine = Engine::at(hangs.local_addr().unwrap().port(), "client-token", "eye-1", &stop);
        for left in [Duration::ZERO, Duration::from_millis(400)] {
            let began = Instant::now();
            engine.by = Some(began + left);
            assert!(matches!(engine.window("preset=claude", "Mail"), Err(Fault::Silent)));
            let took = began.elapsed();
            assert!(took >= left + GRACE && took < left + 4 * GRACE, "{took:?}");
        }
    }

    #[test]
    fn an_answer_that_broke_off_is_not_taken_for_a_whole_one() {
        let answer = Answer::parse(b"HTTP/1.1 200 OK\r\nX-Seq: 7\r\nContent-Length: 3\r\n\r\nabc").unwrap();
        assert_eq!((answer.status, answer.header("x-seq"), &answer.body[..]), (200, Some("7"), &b"abc"[..]));
        assert!(Answer::parse(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabc").is_none());
        assert!(Answer::parse(b"SSH-2.0-OpenSSH\r\n\r\n").is_none() && Answer::parse(b"HTTP/1.1 200").is_none());
    }
}
