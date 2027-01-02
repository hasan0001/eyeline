//! Eyeline's engine, which sees the screen and acts on it, as the eye's own `Screen` and `Hands`. It is another program on
//! this computer, so each question to it has a thread of its own, and the answer comes back as `News`.

use crate::computer::{self, Front};
use crate::conversation::News;
use crate::hands::{Deed, Halt, Handled, Hands, Known, Outcome, Screen, Sight, Things};
use crate::http::{Answer, Question, ask, connect};
use crate::index::{Index, find};
use crate::system::System;
use base64::{Engine as _, prelude::BASE64_STANDARD};
use parts::Tell;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const ADDRESS: (&str, u16) = ("127.0.0.1", 7878);
/// How long an engine may take to start.
const STARTING_TAKES: Duration = Duration::from_secs(8);
/// The hands wait for it less long. `EngineScreen` starts it as soon as somebody speaks.
const HANDS_WAIT: Duration = Duration::from_secs(3);
/// It answers a "stop" at once. One that does not is not waited for.
const HALTING_TAKES: Duration = Duration::from_millis(500);
/// Somebody waits for each of the two with which the old work ends.
const BREAKING_TAKES: Duration = Duration::from_millis(250);
/// It knows at once whether it knows an order, or has to look for a file first. The AI has begun long before this.
const KNOWING_TAKES: Duration = Duration::from_millis(1000);
/// An older engine does not know the question what it knows. For so long it is not asked again.
const OLD_FOR: Duration = Duration::from_secs(60);
/// An app that has to start first takes its time, and several steps can have waits between them.
const ACTING_TAKES: Duration = Duration::from_secs(15);
const STEPS_TAKE: Duration = Duration::from_secs(60);
/// In letters: of the steps that were not done, and of a hint, the AI gets no more.
const MOST_LEFT: usize = 600;
const LONGEST_HINT: usize = 500;
/// In the words of `src/orders.rs`.
const NOTHING_MORE: &str = "nothing more";
/// Somebody may have installed an app since.
const APPS_LAST: Duration = Duration::from_secs(300);
/// Outside of a Mac the engine scrolls by notches of the wheel. One moves most apps by about 100 pixels.
const STEPS_PER_NOTCH: f64 = 100.0 / 40.0;
/// Windows cannot count more of them at once.
const MOST_NOTCHES: i32 = 250;

/// Where the engine is, and what opens its door.
#[derive(Clone)]
pub struct Engine {
    host: String,
    port: u16,
    token: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    /// When it has said that it does not know what orders are. Forgotten once nobody is there: the next one is a new engine.
    pub(crate) is_old: Arc<Mutex<Option<Instant>>>,
}

impl Engine {
    /// The one on this computer, or the one that `EYELINE_URL` names.
    pub fn here() -> Engine {
        let named = std::env::var("EYELINE_URL").ok().and_then(|url| place(&url));
        let (host, port) = named.unwrap_or_else(|| (ADDRESS.0.into(), ADDRESS.1));
        Engine::at(host, port, token)
    }

    /// `token` is asked anew each time, since a new engine may have a new one.
    pub fn at(host: String, port: u16, token: impl Fn() -> Option<String> + Send + Sync + 'static) -> Engine {
        Engine { host, port, token: Arc::new(token), is_old: Arc::default() }
    }

    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    pub(crate) fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    /// With the token that every client of the engine has.
    fn ask(&self, mut question: Question, patience: Patience, line: &Line) -> Option<Answer> {
        question.headers.push(("X-Eyeline-Client", "Eyeline Bar".into()));
        self.ask_with(&*self.token, question, patience, line)
    }

    /// None: there is no answer. While nobody is there it knocks again, for as long as `patience` says. Once a question has
    /// been sent it is not sent again: it may have been obeyed.
    pub(crate) fn ask_with(
        &self,
        key: &dyn Fn() -> Option<String>,
        mut question: Question,
        patience: Patience,
        line: &Line,
    ) -> Option<Answer> {
        let ends = Instant::now() + patience.lasts;
        let stream = loop {
            if line.is_cut() {
                return None;
            }
            match connect(&self.host, self.port) {
                Ok(stream) => break stream,
                Err(_) => {
                    *lock(&self.is_old) = None;
                    if Instant::now() >= ends {
                        return None;
                    }
                    (patience.nobody_there)();
                    thread::sleep(patience.again_after);
                }
            }
        };
        // Only now, since an engine that has just started has only just written it.
        question.headers.extend(key().map(|key| ("Authorization", format!("Bearer {key}"))));
        let answer = ask(line.hold(stream)?, &question);
        line.let_go();
        answer.ok()
    }

    /// What can be clicked now in the app in front. It takes a moment. None: that cannot be known, or there is no engine.
    pub fn in_front(&self) -> Option<Things> {
        self.things("", Duration::ZERO)
    }

    /// In the app in front when `of` names none. It is waited for an engine that has just been started, for so long.
    fn things(&self, of: &str, patience: Duration) -> Option<Things> {
        // The same size as the picture that the AI gets, so that both speak of the same places.
        let question = by_hand("GET", &format!("/elements?preset=claude{of}"), None, Duration::from_secs(2));
        let answer = self.ask(question, waiting(patience), &Line::default())?;
        serde_json::from_slice(&answer.body).ok().filter(|_| answer.status == 200)
    }

    /// About the orders that it knows. None: it has no answer, or it is too old for the question.
    fn ask_about_orders(&self, path: &str, body: &Value) -> Option<Answer> {
        if lock(&self.is_old).is_some_and(|since| since.elapsed() < OLD_FOR) {
            return None;
        }
        let question = by_hand("POST", path, Some(body.to_string()), KNOWING_TAKES);
        let answer = self.ask(question, waiting(Duration::ZERO), &Line::default())?;
        if [404, 405].contains(&answer.status) {
            *lock(&self.is_old) = Some(Instant::now());
        }
        (answer.status == 200).then_some(answer)
    }
}

pub(crate) struct Patience<'a> {
    pub lasts: Duration,
    pub again_after: Duration,
    pub nobody_there: &'a dyn Fn(),
}

/// The connection of a question, for whoever no longer wants the answer. The engine leaves out what it has not done yet once
/// nobody listens.
#[derive(Clone, Default)]
pub(crate) struct Line(Arc<Mutex<Option<TcpStream>>>, Arc<AtomicBool>);

impl Line {
    fn is_cut(&self) -> bool {
        self.1.load(SeqCst)
    }

    /// None when it has been cut in the meantime.
    fn hold(&self, stream: TcpStream) -> Option<TcpStream> {
        let mut held = lock(&self.0);
        *held = stream.try_clone().ok();
        (!self.is_cut()).then_some(stream)
    }

    fn let_go(&self) {
        *lock(&self.0) = None;
    }

    fn cut(&self) {
        let held = lock(&self.0);
        self.1.store(true, SeqCst);
        if let Some(stream) = &*held {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `http://HOST:PORT`
fn place(url: &str) -> Option<(String, u16)> {
    let (host, port) = url.trim().strip_prefix("http://")?.trim_end_matches('/').rsplit_once(':')?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let is_name = |c: char| c.is_ascii_alphanumeric() || "-._:".contains(c);
    (!host.is_empty() && host.chars().all(is_name)).then_some((host.into(), port.parse().ok()?))
}

/// `EYELINE_TOKEN`, or the one that the engine keeps in the person's own folder.
fn token() -> Option<String> {
    let kept = || std::fs::read_to_string(computer::home()?.join(".eyeline").join("token")).ok();
    let token = std::env::var("EYELINE_TOKEN").ok().filter(|token| !token.is_empty()).or_else(kept)?;
    let token = token.trim();
    (!token.is_empty() && token.chars().all(|c| c.is_ascii_graphic())).then(|| token.into())
}

/// An answer that somebody waits for. It comes in any case: `otherwise` when the work ends without one.
struct Promise {
    tell: Tell<News>,
    otherwise: Option<News>,
}

impl Promise {
    fn keep(mut self, news: News) {
        self.otherwise = None;
        (self.tell)(news);
    }
}

impl Drop for Promise {
    fn drop(&mut self) {
        if let Some(news) = self.otherwise.take() {
            (self.tell)(news);
        }
    }
}

/// Without a thread the work is dropped, and with it goes its promise.
fn in_background(work: impl FnOnce() + Send + 'static) {
    let _ = thread::Builder::new().name("eyeline engine".into()).spawn(work);
}

/// The screen as the engine sees it. Starts the engine when it does not run.
pub struct EngineScreen {
    engine: Engine,
    tell: Tell<News>,
    start: Arc<dyn Fn() + Send + Sync>,
    started: Arc<Mutex<Option<Instant>>>,
    /// The number of the last picture that the AI has seen, and how often that was forgotten.
    last: Arc<Mutex<(Option<String>, u64)>>,
}

impl EngineScreen {
    /// `start` starts the engine and does not wait for it. It is called from another thread.
    pub fn new(engine: Engine, tell: Tell<News>, start: impl Fn() + Send + Sync + 'static) -> EngineScreen {
        EngineScreen { engine, tell, start: Arc::new(start), started: Arc::default(), last: Arc::default() }
    }

    /// The picture has the size in which an AI that uses `eyeline mcp` gives the places for `act`.
    fn question(&self, with: String) -> impl FnOnce() -> Option<Answer> + Send + 'static {
        let path = format!("/frame?preset=claude&min_change=0.002{with}");
        let question = Question { method: "GET", path, headers: Vec::new(), body: None, limit: Duration::from_secs(5) };
        let (engine, start, started) = (self.engine.clone(), self.start.clone(), self.started.clone());
        move || {
            // Two questions at once start it only once.
            let nobody_there = || {
                let mut started = lock(&started);
                if started.is_none_or(|started| started.elapsed() > STARTING_TAKES) {
                    *started = Some(Instant::now());
                    start();
                }
            };
            let again_after = Duration::from_millis(150);
            let patience = Patience { lasts: STARTING_TAKES, again_after, nobody_there: &nobody_there };
            engine.ask(question, patience, &Line::default())
        }
    }
}

impl Screen for EngineScreen {
    fn warm(&mut self) {
        // Nobody gets this picture, so nobody knows from it how the screen looks.
        let ask = self.question("&unseen=1".into());
        in_background(move || drop(ask()));
    }

    fn look(&mut self) {
        let (last, forgotten) = lock(&self.last).clone();
        // Without an older picture there is nothing that it could be the same as.
        let (has_older, engine) = (last.is_some(), self.engine.clone());
        let after = last.map_or(String::new(), |number| format!("&after={number}"));
        let (ask, last) = (self.question(after), self.last.clone());
        let blind = |reason: &str| Sight::Failed(format!("I can't see the screen: {reason}."));
        let promise =
            Promise { tell: self.tell.clone(), otherwise: Some(News::Seen(blind("Eyeline does not answer"))) };
        in_background(move || {
            let Some(answer) = ask() else { return };
            let sight = match answer.status {
                200 => {
                    let mut last = lock(&last);
                    if last.1 == forgotten {
                        last.0 = answer.header("X-Seq").filter(|number| is_number(number)).map(String::from);
                    }
                    Sight::Picture(BASE64_STANDARD.encode(&answer.body))
                }
                204 if has_older => Sight::Same,
                204 => match why_blind(&engine) {
                    Some(reason) => blind(&reason),
                    None => Sight::Failed("I can't see the screen yet. Try again in a moment.".into()),
                },
                _ => blind(&reason(&answer).unwrap_or_else(|| "Eyeline gave no picture".into())),
            };
            promise.keep(News::Seen(sight));
        });
    }

    fn forget(&mut self) {
        let mut last = lock(&self.last);
        *last = (None, last.1 + 1);
    }
}

/// What keeps the engine from having any picture at all. None: it does not say.
fn why_blind(engine: &Engine) -> Option<String> {
    let question = by_hand("GET", "/stats", None, Duration::from_secs(2));
    let answer = engine.ask(question, waiting(Duration::ZERO), &Line::default())?;
    let stats = serde_json::from_slice::<Value>(&answer.body).ok()?;
    Some(stats["capture_error"].as_str()?.trim_end_matches('.').to_owned())
}

/// As a part of an address.
fn encoded(text: &str) -> String {
    let one = |byte: u8| match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
        _ => format!("%{byte:02X}"),
    };
    text.bytes().map(one).collect()
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Why the engine did not do it.
fn reason(answer: &Answer) -> Option<String> {
    #[derive(Deserialize)]
    struct Refusal {
        error: String,
    }
    let refusal: Refusal = serde_json::from_slice(&answer.body).ok()?;
    (!refusal.error.is_empty()).then_some(refusal.error)
}

/// Simple things on the screen, done by the engine.
pub struct EngineHands {
    engine: Engine,
    tell: Tell<News>,
    system: System,
    front: Front,
    index: Arc<Index>,
    apps: Arc<Mutex<Arc<Vec<String>>>>,
    looked_for_apps: Instant,
    /// Gets the names of the apps, those that are open first.
    on_apps: Tell<Vec<String>>,
    stays_ready: Arc<AtomicBool>,
    acting: HashMap<u64, Line>,
    /// To the thread that tells the engine of stops, each after the answer to the one before.
    halts: Sender<Halting>,
    /// To the thread that speaks with the engine about orders.
    orders: Sender<AboutOrders>,
    has_learnt: Arc<AtomicBool>,
    pub(crate) patience: Duration,
}

enum AboutOrders {
    Know { id: u64, body: Value },
    Learn(Value),
    Wrong { all: bool },
}

enum Halting {
    Halt(Halt),
    Lift(u64),
    BreakOff(u64),
}

impl EngineHands {
    /// `on_apps` is told the names of the apps on this computer, those that are open first: once they are known, and again when
    /// they have been looked up anew. It is called from another thread.
    pub fn new(engine: Engine, tell: Tell<News>, on_apps: Tell<Vec<String>>) -> EngineHands {
        let hands = EngineHands { on_apps, ..EngineHands::on(System::here(), engine, tell) };
        hands.find_apps();
        hands.index.clone().get_ready(hands.system);
        let learnt = computer::home().map(|home| home.join(".eyeline"));
        let is_there = |folder: &Path| folder.join("routines.json").exists() || folder.join("memory/skills").exists();
        hands.has_learnt.store(learnt.is_some_and(|folder| is_there(&folder)), SeqCst);
        let (engine, stays_ready) = (hands.engine.clone(), hands.stays_ready.clone());
        computer::watch_front(move || {
            if stays_ready.load(SeqCst) {
                wake(&engine, HANDS_WAIT);
            }
        });
        hands
    }

    /// Knows nothing of this computer yet.
    pub(crate) fn on(system: System, engine: Engine, tell: Tell<News>) -> EngineHands {
        let has_learnt = Arc::<AtomicBool>::default();
        EngineHands {
            halts: halting(engine.clone(), tell.clone()),
            orders: about_orders(engine.clone(), tell.clone(), has_learnt.clone()),
            has_learnt,
            engine,
            tell,
            system,
            front: Front::new(),
            index: Arc::default(),
            apps: Arc::default(),
            looked_for_apps: Instant::now(),
            on_apps: Arc::new(|_| ()),
            stays_ready: Arc::default(),
            acting: HashMap::new(),
            patience: HANDS_WAIT,
        }
    }

    /// What can be clicked, in the app in front when `of` names none.
    fn list(&self, id: u64, of: String) {
        let (engine, patience) = (self.engine.clone(), self.patience);
        let promise = Promise { tell: self.tell.clone(), otherwise: Some(News::Things { id, things: None }) };
        in_background(move || {
            let things = engine.things(&of, patience);
            promise.keep(News::Things { id, things });
        });
    }

    fn find_apps(&self) {
        let (known, on_apps) = (self.apps.clone(), self.on_apps.clone());
        in_background(move || {
            let apps = computer::apps();
            let names: Vec<String> = apps.iter().map(|app| app.name.clone()).collect();
            {
                let mut known = lock(&known);
                if **known != names {
                    *known = Arc::new(names);
                }
            }
            on_apps(computer::open_first(&apps, &computer::open()));
        });
    }
}

/// Without that thread nobody can be told, and `lift` has its answer at once.
fn halting(engine: Engine, tell: Tell<News>) -> Sender<Halting> {
    let (halts, asked) = channel();
    let work = move || {
        let lift_talk = |takes| post_halt(&engine, &json!({"task": "", "off": true}), takes);
        for halting in asked {
            match halting {
                Halting::Halt(what) => drop(post_halt(&engine, &halt(&what), HALTING_TAKES)),
                Halting::Lift(id) => {
                    let everything = post_halt(&engine, &json!({"off": true}), HALTING_TAKES);
                    let talk = lift_talk(HALTING_TAKES);
                    tell(News::Lifted { id, done: everything && talk });
                }
                // What was going on stays stopped, and only what begins from now on is free.
                Halting::BreakOff(id) => {
                    post_halt(&engine, &halt(&Halt::Talk), BREAKING_TAKES);
                    tell(News::Lifted { id, done: lift_talk(BREAKING_TAKES) });
                }
            }
        }
    };
    let _ = thread::Builder::new().name("eyeline halt".into()).spawn(work);
    halts
}

/// One after the other: what is learnt or forgotten belongs to what was said before the next question. Only the answer to a
/// question is not waited for.
fn about_orders(engine: Engine, tell: Tell<News>, has_learnt: Arc<AtomicBool>) -> Sender<AboutOrders> {
    let (orders, asked) = channel();
    let work = move || {
        for one in asked {
            match one {
                AboutOrders::Know { id, body } => {
                    let promise =
                        Promise { tell: tell.clone(), otherwise: Some(News::Known { id, known: Known::default() }) };
                    let engine = engine.clone();
                    in_background(move || {
                        let answer = engine.ask_about_orders("/order", &body);
                        let known = answer.and_then(|answer| known(&answer.body));
                        promise.keep(News::Known { id, known: known.unwrap_or_default() });
                    });
                }
                AboutOrders::Learn(body) => {
                    let answer = engine.ask_about_orders("/order/learn", &body);
                    let answer = answer.and_then(|answer| serde_json::from_slice::<Value>(&answer.body).ok());
                    if answer.is_some_and(|answer| answer["learnt"] == true) {
                        has_learnt.store(true, SeqCst);
                    }
                }
                AboutOrders::Wrong { all } => {
                    let body = if all { json!({"all": true}) } else { json!({}) };
                    let _ = engine.ask_about_orders("/order/wrong", &body);
                    if all {
                        has_learnt.store(false, SeqCst);
                    }
                }
            }
        }
    };
    let _ = thread::Builder::new().name("eyeline orders".into()).spawn(work);
    orders
}

/// As `POST /order` answers.
fn known(body: &[u8]) -> Option<Known> {
    let mut known: Known = serde_json::from_slice(body).ok()?;
    let say = |words: &mut String, otherwise: &str| {
        if words.trim().is_empty() {
            *words = otherwise.into();
        }
    };
    if known.done == NOTHING_MORE {
        // It was pressed before they had finished, and that was right. Nobody has to read or hear that nothing is left.
        (known.doing, known.done) = Default::default();
    } else {
        say(&mut known.doing, "Doing it");
        say(&mut known.done, "carried out what was known");
    }
    // One line, and not a long one, whatever is in it.
    let one_line = |hint: String| hint.replace(['\n', '\r'], " ").chars().take(LONGEST_HINT).collect::<String>();
    known.hint = known.hint.map(one_line).filter(|hint| !hint.trim().is_empty());
    Some(known)
}

/// As `POST /halt` takes it.
fn halt(what: &Halt) -> Value {
    match what {
        Halt::Talk => json!({"task": ""}),
        Halt::Everything => json!({}),
        Halt::Task(id) => json!({"task": id}),
    }
}

/// False when the engine does not answer. Where there is none, nothing is stopped, and a new one knows of no stop.
fn post_halt(engine: &Engine, body: &Value, takes: Duration) -> bool {
    let question = by_hand("POST", "/halt", Some(body.to_string()), takes);
    let answer = engine.ask(question, waiting(Duration::ZERO), &Line::default());
    answer.is_some() || connect(&engine.host, engine.port).is_err()
}

/// Slack or a browser needs two seconds before it tells what can be clicked.
fn wake(engine: &Engine, patience: Duration) {
    let engine = engine.clone();
    let question = by_hand("POST", "/wake", None, Duration::from_secs(2));
    in_background(move || drop(engine.ask(question, waiting(patience), &Line::default())));
}

fn waiting(lasts: Duration) -> Patience<'static> {
    Patience { lasts, again_after: Duration::from_millis(50), nobody_there: &|| {} }
}

/// The AI has a session of its own. The keys of one do not follow the clicks of the other.
fn by_hand(method: &'static str, path: &str, body: Option<String>, limit: Duration) -> Question {
    Question { method, path: path.into(), headers: vec![("X-Eyeline-Session", "bar".into())], body, limit }
}

impl Hands for EngineHands {
    fn apps(&mut self) -> Arc<Vec<String>> {
        if self.looked_for_apps.elapsed() > APPS_LAST {
            self.looked_for_apps = Instant::now();
            self.find_apps();
        }
        lock(&self.apps).clone()
    }

    fn front(&mut self) -> Option<String> {
        self.front.name()
    }

    fn stay_ready(&mut self, on: bool) {
        self.stays_ready.store(on, SeqCst);
        if on {
            self.get_ready();
        }
    }

    fn get_ready(&mut self) {
        wake(&self.engine, self.patience);
    }

    fn look(&mut self, id: u64) {
        self.list(id, String::new());
    }

    fn look_in(&mut self, id: u64, app: &str) {
        self.list(id, format!("&app={}", encoded(app)));
    }

    fn folders(&mut self, name: &str) {
        let (name, index, system) = (name.to_string(), self.index.clone(), self.system);
        let promise = Promise { tell: self.tell.clone(), otherwise: Some(News::Folders(Vec::new())) };
        in_background(move || promise.keep(News::Folders(find(index, &name, system))));
    }

    fn act(&mut self, id: u64, deed: &Deed, app: Option<&str>) {
        let steps = if let Deed::Steps(steps) = deed { steps.clone() } else { Vec::new() };
        let takes = if steps.is_empty() { ACTING_TAKES } else { STEPS_TAKE };
        let body = actions(deed, app, self.system).to_string();
        let question = by_hand("POST", "/act", Some(body), takes);
        let line = Line::default();
        self.acting.retain(|_, line| Arc::strong_count(&line.0) > 1);
        self.acting.insert(id, line.clone());
        let nobody = News::Acted { id, outcome: Outcome::Failed("Eyeline does not answer.".into()) };
        let promise = Promise { tell: self.tell.clone(), otherwise: Some(nobody) };
        let (engine, patience) = (self.engine.clone(), self.patience);
        in_background(move || {
            let Some(answer) = engine.ask(question, waiting(patience), &line) else { return };
            promise.keep(News::Acted { id, outcome: outcome(&answer, &steps) });
        });
    }

    fn handled(&mut self, id: u64, within: Duration) {
        #[derive(Deserialize)]
        struct Done {
            done: Vec<Handled>,
        }
        let path = format!("/done?within={}", within.as_millis());
        let question = by_hand("GET", &path, None, Duration::from_secs(2));
        let engine = self.engine.clone();
        let promise = Promise { tell: self.tell.clone(), otherwise: Some(News::Handled { id, done: Vec::new() }) };
        in_background(move || {
            let Some(answer) = engine.ask(question, waiting(Duration::ZERO), &Line::default()) else { return };
            // An older engine does not know the question.
            let done = serde_json::from_slice::<Done>(&answer.body).ok().filter(|_| answer.status == 200);
            promise.keep(News::Handled { id, done: done.map_or(Vec::new(), |done| done.done) });
        });
    }

    fn order(&mut self, id: u64, text: &str, front: Option<&str>, is_over: bool) {
        let body = json!({"text": text, "front": front, "is_over": is_over, "presses": true});
        if self.orders.send(AboutOrders::Know { id, body }).is_err() {
            (self.tell)(News::Known { id, known: Known::default() });
        }
    }

    fn clear_step(&mut self, id: u64, text: &str, front: Option<&str>) {
        let body = json!({"text": text, "front": front, "is_over": false, "presses": true, "flows": true});
        if self.orders.send(AboutOrders::Know { id, body }).is_err() {
            (self.tell)(News::Known { id, known: Known::default() });
        }
    }

    fn learn(&mut self, text: &str, reply: &str) {
        let _ = self.orders.send(AboutOrders::Learn(json!({"text": text, "reply": reply})));
    }

    fn wrong(&mut self, all: bool) {
        let _ = self.orders.send(AboutOrders::Wrong { all });
    }

    fn has_learnt(&self) -> bool {
        self.has_learnt.load(SeqCst)
    }

    fn leave(&mut self, id: u64) {
        if let Some(line) = self.acting.remove(&id) {
            line.cut();
        }
    }

    fn halt(&mut self, what: Halt) {
        let _ = self.halts.send(Halting::Halt(what));
    }

    fn lift(&mut self, id: u64) {
        if self.halts.send(Halting::Lift(id)).is_err() {
            (self.tell)(News::Lifted { id, done: true });
        }
    }

    fn break_off(&mut self, id: u64) {
        if self.halts.send(Halting::BreakOff(id)).is_err() {
            (self.tell)(News::Lifted { id, done: true });
        }
    }

    /// An older engine does not know it, and has nothing that would end.
    fn they_speak(&mut self) {
        let engine = self.engine.clone();
        let question = by_hand("POST", "/changes/end", None, HALTING_TAKES);
        in_background(move || drop(engine.ask(question, waiting(Duration::ZERO), &Line::default())));
    }
}

/// As `POST /act` takes them: one action, or some in an array.
fn actions(deed: &Deed, app: Option<&str>, system: System) -> Value {
    let mut action = match deed {
        Deed::OpenApp(name) => return json!({"type": "open_app", "app": name, "front": true}),
        Deed::OpenFolder(path) => return json!({"type": "open", "path": path, "front": true}),
        Deed::Click(thing) => return json!({"type": "click", "element": thing.id}),
        Deed::Scroll(steps) if system == System::Mac => json!({"type": "scroll", "dy": steps}),
        Deed::Scroll(steps) => return notches(*steps, app),
        Deed::Key { key, held } => json!({"type": "key", "key": key, "modifiers": held}),
        Deed::Type(text) => json!({"type": "type", "text": text}),
        Deed::Steps(steps) => return json!({"actions": steps}),
    };
    if let Some(app) = app {
        action["app"] = app.into();
    }
    action
}

fn notches(steps: i32, app: Option<&str>) -> Value {
    let mut left = ((f64::from(steps.abs()) / STEPS_PER_NOTCH).round() as i32).max(1);
    let mut all = Vec::new();
    while left > 0 {
        let some = left.min(MOST_NOTCHES);
        left -= some;
        let mut action = json!({"type": "scroll", "dy": some * steps.signum()});
        if let Some(app) = app {
            action["app"] = app.into();
        }
        all.push(action);
    }
    if all.len() == 1 { all.remove(0) } else { all.into() }
}

/// What only the person can change is told to them. For the rest, the AI may find another way. `steps`: those of an order that
/// the engine knows.
fn outcome(answer: &Answer, steps: &[Value]) -> Outcome {
    let said = serde_json::from_slice::<Value>(&answer.body).unwrap_or_default();
    let reason = reason(answer).unwrap_or_default();
    let failed = |why: &str| Outcome::Failed(how_far(steps, said["did"].as_array().map_or(0, Vec::len), why));
    let refused = |why: &str| Outcome::Refused(why.into());
    match answer.status {
        200 => Outcome::Done,
        // The engine has stopped it because the screen looks different than it should. Whoever can see it goes on from there.
        _ if said["look"] == true => failed(&reason),
        423 => refused("Eyeline is paused."),
        403 if reason.contains("paused") => refused("Eyeline is paused."),
        403 => refused("I may not click or type yet. You can allow it in the Eyeline window."),
        409 if reason.contains("password") => refused("That is a password field, so please type it yourself."),
        409 if reason.contains("the owner") => refused("You are busy there, so I left it alone."),
        _ if reason.is_empty() => failed("It did not work."),
        _ => failed(&reason),
    }
}

/// For the AI, which goes on from there.
fn how_far(steps: &[Value], did: usize, why: &str) -> String {
    if steps.is_empty() {
        return why.into();
    }
    let left: Vec<String> = steps.iter().skip(did).map(Value::to_string).collect();
    let left = left.join(", ");
    let is_told = !left.is_empty() && left.chars().count() <= MOST_LEFT;
    let left = if is_told { format!(" Not done: [{left}]") } else { String::new() };
    format!("{} of {} steps were done, then: {why}{left}", did.min(steps.len()), steps.len())
}
