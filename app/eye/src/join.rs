//! Joins the eye with everything behind it: the conversation in `eye-core`, the ears and the voice, the AI, and the engine that
//! sees the screen and acts on it.
//!
//! One thread owns the conversation. Whatever the person does and whatever the parts report goes to it, and what the eye has
//! to show comes back from it.

use crate::menu::VOICES;
use crate::state::{Act, Mode, News, Other, Question, State, loudness};
use crate::strength::{self, NoEars, NoVoice, Trouble};
use eye_core::{BarState, Conversation, Engine, EngineHands, EngineScreen, Owner, Parts, Thing, Things, apps::spoken};
use eye_gaze::service;
use parts::{Choices, Ears, Heard, Mind, Order, Saving, SignIn, Tell, Thought, Voice};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// So long the eye waits at its end for the AI's program to end too.
const LAST_WAIT: Duration = Duration::from_secs(3);
const ENGINE_STARTS: Duration = Duration::from_secs(12);
const ASK_AGAIN: Duration = Duration::from_millis(300);

/// What speech recognition would not know how to write.
const NAMES: [&str; 10] = [
    "Eyeline",
    "Claude",
    "ChatGPT",
    "Codex",
    "Hermes",
    "Antigravity",
    "After Effects",
    "DaVinci Resolve",
    "Premiere Pro",
    "ClickUp",
];
/// With more names, too many other words sound like one of them.
const MOST_NAMES: usize = 90;

/// What the ears are told about the apps on this computer, besides `NAMES`: the first ones, the way people say them.
fn known(apps: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for app in apps {
        let name = spoken(app);
        let is_known =
            NAMES.iter().copied().chain(names.iter().map(String::as_str)).any(|it| it.eq_ignore_ascii_case(&name));
        if !is_known && names.len() + NAMES.len() < MOST_NAMES {
            names.push(name);
        }
    }
    names
}

/// Where the programs and models lie that belong to the eye.
#[derive(Clone, Debug)]
pub struct Places {
    /// This program.
    pub eye: PathBuf,
    /// The engine, the program `eyeline`.
    pub engine: PathBuf,
    /// The library that runs the ears, and the models of the ears and the voice.
    pub sound: PathBuf,
    /// Eyeline's folder at home.
    pub home: PathBuf,
}

impl Places {
    /// Everything lies beside this program. A `sound` folder at home comes first: it is a newer one.
    pub fn here(home: &Path) -> Option<Places> {
        let program = std::env::current_exe().ok()?.canonicalize().ok()?;
        let engine = program.with_file_name(format!("eyeline{}", std::env::consts::EXE_SUFFIX));
        let newer = home.join("sound");
        let sound = if newer.is_dir() { newer } else { program.with_file_name("sound") };
        Some(Places { eye: program, engine, sound, home: home.to_owned() })
    }
}

/// How the parts of a conversation report. What comes in after another conversation has begun is for nobody.
pub struct Lines {
    pub heard: Tell<Heard>,
    pub silence: Tell<()>,
    pub thought: Tell<Thought>,
    pub news: Tell<eye_core::News>,
}

/// The parts of a new conversation, and the name of its AI. None: there is no such AI.
pub type Make = Box<dyn FnMut(&Choices, Lines) -> Option<(Parts, String)> + Send>;

/// Asks the engine whether Eyeline may click and type, and switches it before when the person wants that. None: the engine
/// does not say. It takes a moment.
pub type Permit = Arc<dyn Fn(Option<bool>) -> Option<bool> + Send + Sync>;

/// Another AI than this one that the person is signed in to. It takes some seconds.
pub type Besides = Arc<dyn Fn(&str) -> Option<Other> + Send + Sync>;

/// What can be clicked now in the app in front. It takes a moment. None: that cannot be known.
pub type Around = Arc<dyn Fn() -> Option<Things> + Send + Sync>;

/// The part that has the camera and finds out where the person looks. It does not wait for anything, and tells its news to the
/// windows by itself.
pub type Eyes = Box<dyn FnMut(service::Order) + Send>;

/// All that is behind the eye. Tests have others.
pub struct Behind {
    pub make: Make,
    pub permit: Permit,
    pub besides: Besides,
    pub around: Around,
    pub eyes: Eyes,
}

enum Comes {
    Act(Act),
    /// They are signed out of their AI, in the conversation with this number, but not of this one.
    Other(u64, Option<Other>),
    /// Eyeline may click and type, or not, or nobody knows.
    MayClick(Option<bool>),
    /// Another program has begun to listen to the microphone too, or the last of them has ended.
    OthersListen(bool),
    /// From the parts of the conversation with this number.
    News(u64, eye_core::News),
    End,
}

/// Everything behind the eye. When it is dropped, the AI's program ends too.
pub struct Joined {
    line: Sender<Comes>,
    has_ended: Receiver<()>,
}

impl Joined {
    /// `choices` are those of the last time. With no AI chosen, nothing begins before `Act::Use`.
    pub fn new(tell: Tell<News>, choices: Choices, behind: Behind) -> Joined {
        let (line, comes) = channel();
        let (ended, has_ended) = channel();
        let back = line.clone();
        let _ = std::thread::Builder::new().name("conversation".into()).spawn(move || {
            let room = Room {
                tell,
                line: back,
                choices,
                behind,
                looks_at: None,
                talk: None,
                number: 0,
                others_listen: false,
                sign_in: SignIn::No,
                other: None,
                may_click: None,
                shown: None,
            };
            room.live(&comes);
            let _ = ended.send(());
        });
        Joined { line, has_ended }
    }

    pub fn act(&self, act: Act) {
        let _ = self.line.send(Comes::Act(act));
    }

    /// To be told when a call begins, and when it is over.
    pub fn others_listen(&self) -> Tell<bool> {
        let line = self.line.clone();
        Arc::new(move |on| {
            let _ = line.send(Comes::OthersListen(on));
        })
    }
}

impl Drop for Joined {
    fn drop(&mut self) {
        let _ = self.line.send(Comes::End);
        let _ = self.has_ended.recv_timeout(LAST_WAIT);
    }
}

struct Room {
    tell: Tell<News>,
    line: Sender<Comes>,
    choices: Choices,
    behind: Behind,
    /// What their eyes rest on now. The next conversation has to know it too.
    looks_at: Option<Thing>,
    talk: Option<Conversation>,
    number: u64,
    others_listen: bool,
    /// Whether they were signed out the last time, and which other AI there is.
    sign_in: SignIn,
    other: Option<Other>,
    may_click: Option<bool>,
    /// What the eye shows: the state with this number, how loud it is, whether it may click, and whether there is another AI.
    shown: Option<(u64, f32, Option<bool>, bool)>,
}

impl Room {
    fn live(mut self, comes: &Receiver<Comes>) {
        self.open(true);
        loop {
            let wake = self.talk.as_ref().and_then(Conversation::next_wake);
            let next = match wake {
                Some(at) => comes.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => comes.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(Comes::Act(act)) => self.act(act),
                Ok(Comes::News(number, news)) if number == self.number => self.pass(news),
                Ok(Comes::News(..)) => {}
                Ok(Comes::MayClick(may)) => self.may_click = may,
                Ok(Comes::Other(number, other)) if number == self.number => self.other = other,
                Ok(Comes::Other(..)) => {}
                Ok(Comes::OthersListen(on)) => {
                    self.others_listen = on;
                    self.pass(eye_core::News::OthersListen(on));
                }
                Err(RecvTimeoutError::Timeout) => self.pass(eye_core::News::Clock),
                Ok(Comes::End) | Err(RecvTimeoutError::Disconnected) => return self.pass(eye_core::News::Quit),
            }
            self.look_for_other();
            self.show();
        }
    }

    fn act(&mut self, act: Act) {
        use eye_core::News as To;
        let news = match act {
            Act::ToggleMicrophone => To::ToggleMicrophone,
            Act::Send(text) => To::Send(text),
            Act::Answer { id, allow } => To::Answer { id, allow },
            Act::WorksAlone(on) => {
                self.choices.works_alone = on;
                To::WorksAlone(on)
            }
            Act::Save(saving) => {
                self.choices.saving = saving;
                To::Saving(self.saving())
            }
            Act::Reckon => To::Saving(self.saving()),
            Act::Aside(on) => To::Aside(on),
            Act::HearsAnybody(on) => {
                self.choices.hears_anybody = on;
                To::HearsAnybody(on)
            }
            Act::Stop => To::Stop,
            Act::StopTask(id) => To::StopTask(id),
            Act::ForgetHabits => To::ForgetHabits,
            Act::Retry => To::Retry,
            Act::SignIn => To::SignIn,
            Act::CancelSignIn => To::CancelSignIn,
            Act::Quit => To::Quit,
            Act::Eyes(order) => return (self.behind.eyes)(order),
            Act::LookAround(id) => return self.look_around(id),
            Act::LooksAt(thing) => {
                self.looks_at.clone_from(&thing);
                To::LooksAt(thing)
            }
            Act::Press(thing) => To::Press(thing),
            Act::MayClick(on) => return self.ask_permit(Some(on)),
            Act::Use { provider, model } => {
                self.choices.models.insert(provider.clone(), model);
                self.choices.provider = Some(provider);
                return self.open_again();
            }
            Act::Speak(voice) => {
                self.choices.voice = Some(voice);
                return self.open_again();
            }
        };
        self.pass(news);
    }

    /// None where Eyeline knows no small model.
    fn saving(&self) -> Option<Saving> {
        matches!(self.choices.provider.as_deref(), Some("claude" | "codex" | "antigravity"))
            .then_some(self.choices.saving)
    }

    fn pass(&mut self, news: eye_core::News) {
        if let Some(talk) = &mut self.talk {
            talk.handle(news, Instant::now());
        }
    }

    /// With another AI or another voice. A microphone that is off stays off, and whoever talks to somebody else is left alone.
    fn open_again(&mut self) {
        use eye_core::News as To;
        let state = self.talk.as_ref().map(|talk| talk.state().clone());
        self.pass(To::Quit);
        self.open(state.as_ref().is_none_or(|state| state.hears));
        // By their own words, and then the end of a call does not end it.
        if state.as_ref().is_some_and(|state| state.is_aside && !state.is_in_call) {
            self.pass(To::Aside(true));
        }
        self.pass(To::OthersListen(self.others_listen));
        // They have turned it back in this call.
        if state.is_some_and(|state| !state.is_aside) {
            self.pass(To::Aside(false));
        }
    }

    fn open(&mut self, hears: bool) {
        self.talk = None;
        self.shown = None;
        (self.sign_in, self.other) = (SignIn::No, None);
        self.number += 1;
        if self.choices.provider.is_none() {
            return;
        }
        let lines = self.lines();
        let Some((mut parts, name)) = (self.behind.make)(&self.choices, lines) else {
            let problem = Some("This AI is not there any more. Please choose another one in the menu.".into());
            return (self.tell)(News::State(State { problem, ..State::default() }));
        };
        let is_shut = Rc::new(Cell::new(!hears));
        parts.ears = Box::new(Gate { ears: parts.ears, is_shut: is_shut.clone() });
        self.talk = Some(Conversation::new(parts, &name));
        let (is_alone, hears_anybody) = (self.choices.works_alone, self.choices.hears_anybody);
        self.pass(eye_core::News::WorksAlone(is_alone));
        self.pass(eye_core::News::HearsAnybody(hears_anybody));
        self.pass(eye_core::News::Saving(self.saving()));
        self.pass(eye_core::News::LooksAt(self.looks_at.clone()));
        self.pass(eye_core::News::Begin);
        if !hears {
            self.pass(eye_core::News::ToggleMicrophone);
        }
        is_shut.set(false);
        self.ask_permit(None);
    }

    /// The engine may only just be starting, so it is asked until it answers. What the person wants is said to it once.
    fn ask_permit(&self, mut wish: Option<bool>) {
        let (line, permit) = (self.line.clone(), self.behind.permit.clone());
        let _ = std::thread::Builder::new().name("permit".into()).spawn(move || {
            let start = Instant::now();
            let mut answer = permit(wish.take());
            while answer.is_none() && start.elapsed() < ENGINE_STARTS {
                std::thread::sleep(ASK_AGAIN);
                answer = permit(None);
            }
            let _ = line.send(Comes::MayClick(answer));
        });
    }

    /// An app can take its time to tell what is in it.
    fn look_around(&self, id: u64) {
        let (tell, around) = (self.tell.clone(), self.behind.around.clone());
        let look = move || tell(News::Around { id, things: around() });
        let _ = std::thread::Builder::new().name("around".into()).spawn(look);
    }

    fn lines(&self) -> Lines {
        let (line, number) = (self.line.clone(), self.number);
        let news: Tell<eye_core::News> = Arc::new(move |news| drop(line.send(Comes::News(number, news))));
        let (heard, silence, thought) = (news.clone(), news.clone(), news.clone());
        Lines {
            heard: Arc::new(move |what| heard(eye_core::News::Heard(what))),
            silence: Arc::new(move |()| silence(eye_core::News::Silence)),
            thought: Arc::new(move |what| thought(eye_core::News::Thought(what))),
            news,
        }
    }

    /// They have just been signed out. If they are signed in to another AI, a click is enough to go on with that.
    fn look_for_other(&mut self) {
        let now = self.talk.as_ref().map_or(SignIn::No, |talk| talk.state().sign_in);
        if std::mem::replace(&mut self.sign_in, now) != SignIn::No || now != SignIn::Needed {
            return;
        }
        self.other = None;
        let (line, number, besides) = (self.line.clone(), self.number, self.behind.besides.clone());
        let mine = self.choices.provider.clone().unwrap_or_default();
        let _ = std::thread::Builder::new().name("other AI".into()).spawn(move || {
            let _ = line.send(Comes::Other(number, besides(&mine)));
        });
    }

    /// Only what looks different is worth waking the windows.
    fn show(&mut self) {
        let Some(talk) = &self.talk else { return };
        let now = Some((talk.changes(), loudness(talk.state().level), self.may_click, self.other.is_some()));
        if self.shown != now {
            self.shown = now;
            let (may_click, other) = (self.may_click, self.other.clone().map(Box::new));
            (self.tell)(News::State(State { may_click, other, ..shown(talk.state()) }));
        }
    }
}

fn shown(state: &BarState) -> State {
    State {
        mode: match state.mode {
            eye_core::Mode::Waking => Mode::Waking,
            eye_core::Mode::Muted => Mode::Muted,
            eye_core::Mode::Listening => Mode::Listening,
            eye_core::Mode::Thinking => Mode::Thinking,
            eye_core::Mode::Speaking => Mode::Speaking,
            eye_core::Mode::Asking => Mode::Asking,
        },
        hears: state.hears,
        level: state.level,
        heard: state.heard.clone(),
        reply: state.reply.clone(),
        doing: state.doing.clone(),
        thinks_for: state.thinks_for,
        question: state.question.as_ref().map(|asked| Question { id: asked.id.clone(), text: asked.text.clone() }),
        works_alone: state.works_alone,
        usage: state.usage.clone(),
        week: state.week.clone(),
        saving: state.saving,
        is_aside: state.is_aside,
        is_in_call: state.is_in_call,
        is_unsure: state.is_unsure,
        knows_owner: state.knows_owner,
        has_learnt: state.has_learnt,
        tasks: state.tasks.clone(),
        problem: state.problem.clone(),
        sign_in: state.sign_in,
        mind: state.mind.clone(),
        ..State::default()
    }
}

/// Keeps the microphone closed while a conversation begins that is to be muted. Not for one moment does it hear the person.
struct Gate {
    ears: Box<dyn Ears>,
    is_shut: Rc<Cell<bool>>,
}

impl Ears for Gate {
    fn open(&mut self) {
        if !self.is_shut.get() {
            self.ears.open();
        }
    }

    fn close(&mut self) {
        self.ears.close();
    }

    fn learn(&mut self, sentence: &str, was_for_eyeline: bool) {
        self.ears.learn(sentence, was_for_eyeline);
    }

    fn knows_owner(&self) -> bool {
        self.ears.knows_owner()
    }

    fn set_hears_anybody(&mut self, on: bool) {
        self.ears.set_hears_anybody(on);
    }
}

/// The ears, the voice, and whom to tell the names of the apps.
type Sound = (Box<dyn Ears>, Box<dyn Voice>, Tell<Vec<String>>);

/// What the ears and the voice need, and where they keep what they find out.
fn settings(places: &Places, voice: Option<String>) -> eye_sound::Settings {
    let mut settings = eye_sound::Settings::beside(&places.sound);
    settings.speaker = Some(voice.unwrap_or_else(|| VOICES[0].into()));
    settings.names = NAMES.map(Into::into).to_vec();
    // The same name as on a Mac.
    settings.owner = Some(places.home.join("my-voice.json"));
    settings.notes = Some(places.home.join("hearing.log"));
    settings.speed = Some(places.home.join("speed"));
    settings
}

/// The real parts.
pub fn real(places: Places) -> Make {
    let running = Arc::new(Running::default());
    Box::new(move |choices, lines| {
        let provider = choices.provider.clone()?;
        let setup = eye_mind::Setup {
            model: choices.models.get(&provider).cloned().unwrap_or_default(),
            eyeline: places.engine.clone(),
            folder: folder(&places.home, "work"),
            memory: folder(&places.home, "memory"),
        };
        let mind = Sends(eye_mind::open(&provider, setup, lines.thought)?);
        let (ears, voice, on_apps): Sound = match strength::trouble(&places.sound, &places.home) {
            Some(Trouble::Both(why)) => {
                (Box::new(NoEars(lines.heard, why)), Box::new(NoVoice::new(lines.silence)), Arc::new(|_| ()))
            }
            trouble => {
                let settings = settings(&places, choices.voice.clone());
                let (ears, voice) = eye_sound::start(settings, lines.heard, lines.silence.clone());
                let voice: Box<dyn Voice> =
                    if trouble.is_none() { Box::new(voice) } else { Box::new(NoVoice::new(lines.silence)) };
                let ear = ears.clone();
                (Box::new(ears), voice, Arc::new(move |apps: Vec<String>| ear.know(known(&apps))))
            }
        };
        let (engine, program, running) = (Engine::here(), places.engine.clone(), running.clone());
        let screen = EngineScreen::new(engine.clone(), lines.news.clone(), move || running.start(&program));
        let hands = EngineHands::new(engine, lines.news, on_apps);
        let parts = Parts {
            ears,
            voice,
            mind: Box::new(mind),
            screen: Box::new(screen),
            hands: Some(Box::new(hands)),
            habits: Some(places.home.join("habits.json")),
            usage: Some(places.home.join("usage.json")),
        };
        Some((parts, name(&provider)))
    })
}

/// The switch in the engine on this computer.
pub fn permit() -> Permit {
    let owner = Owner::here(Engine::here());
    Arc::new(move |wish| {
        let owner = owner.as_ref()?;
        match wish {
            Some(on) => owner.let_click(on),
            None => owner.may_click(),
        }
    })
}

/// The usual AIs on this computer.
pub fn besides() -> Besides {
    Arc::new(|mine| eye_mind::signed_in(mine).map(|other| Other { id: other.id, name: other.name }))
}

/// The engine on this computer sees them.
pub fn around() -> Around {
    let engine = Engine::here();
    Arc::new(move || engine.in_front())
}

/// The eyes of the person, by a camera of this computer. The camera is off until they want it.
pub fn eyes(places: &Places, camera: Option<String>, tell: Tell<News>) -> Eyes {
    let tell: Tell<service::News> = Arc::new(move |news| tell(News::Eyes(news)));
    let (models, kept) = (places.sound.join("face"), places.home.join("eyes.json"));
    let library = eye_sound::Settings::beside(&places.sound).runtime;
    let gaze = service::Gaze::new(&library, &models, &kept, camera, tell);
    Box::new(move |order| gaze.order(order))
}

struct Sends(Box<dyn Mind + Send>);

impl Mind for Sends {
    fn order(&mut self, order: Order) {
        self.0.order(order);
    }
}

/// What the person calls the AI.
fn name(provider: &str) -> String {
    if let Some(command) = provider.strip_prefix("program:") {
        let program = command.split_whitespace().next().unwrap_or("your program");
        return Path::new(program).file_stem().map_or(program.into(), |stem| stem.to_string_lossy().into_owned());
    }
    let known = eye_mind::providers().into_iter().find(|one| one.id == provider);
    known.map_or_else(|| provider.to_owned(), |one| one.name)
}

fn folder(home: &Path, name: &str) -> PathBuf {
    let folder = home.join(name);
    // Without it the AI says what is wrong.
    let _ = std::fs::create_dir_all(&folder);
    folder
}

/// The engine, when it was this eye that has started it. It ends with the eye.
#[derive(Default)]
struct Running(Mutex<Option<Child>>);

impl Running {
    fn start(&self, program: &Path) {
        let mut engine = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if engine.as_mut().is_some_and(|engine| matches!(engine.try_wait(), Ok(None))) {
            return;
        }
        let mut command = Command::new(program);
        command.arg("--background").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // No console window.
        *engine = command.spawn().inspect_err(|error| eprintln!("{}: {error}", program.display())).ok();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(mut engine) = self.0.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = engine.kill();
            let _ = engine.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eye_core::Screen;

    /// Each of them is left out silently when it is not named, and the ears then work, only worse.
    #[test]
    fn the_ears_keep_what_they_find_out() {
        let home = Path::new("/home/someone/.eyeline");
        let places = Places { eye: "eye".into(), engine: "engine".into(), sound: "sound".into(), home: home.into() };
        let settings = settings(&places, None);
        assert_eq!(settings.owner, Some(home.join("my-voice.json")));
        assert_eq!(settings.notes, Some(home.join("hearing.log")));
        assert_eq!(settings.speed, Some(home.join("speed")));
        assert_eq!(settings.who, Path::new("sound").join("who"));
    }

    /// What the parts were asked, one line each, and how the newest and the older conversations report.
    #[derive(Clone, Default)]
    struct World {
        log: Arc<Mutex<Vec<String>>>,
        thoughts: Arc<Mutex<Vec<Tell<Thought>>>>,
    }

    /// An engine that is there from the second question on.
    fn slow_permit(world: &World) -> Permit {
        let (world, asked, allowed) = (world.clone(), Mutex::new(0), Mutex::new(false));
        Arc::new(move |wish| {
            let mut allowed = allowed.lock().expect("a switch");
            if let Some(on) = wish {
                world.note(format!("may click {on}"));
                *allowed = on;
            }
            *asked.lock().expect("a count") += 1;
            (*asked.lock().expect("a count") > 1).then_some(*allowed)
        })
    }

    /// Whoever uses Claude is signed in to ChatGPT too, and to nothing else.
    fn others(world: &World) -> Besides {
        let world = world.clone();
        Arc::new(move |mine| {
            world.note(format!("besides {mine}"));
            // Their programs have to be asked first.
            std::thread::sleep(Duration::from_millis(50));
            (mine == "claude").then(|| Other { id: "codex".into(), name: "ChatGPT".into() })
        })
    }

    struct Fake(World, Option<Tell<eye_core::News>>);

    impl World {
        fn note(&self, what: impl Into<String>) {
            self.log.lock().expect("a log").push(what.into());
        }

        fn wait_for(&self, what: &str) {
            let start = Instant::now();
            while !self.log.lock().expect("a log").iter().any(|line| line == what) {
                assert!(start.elapsed() < Duration::from_secs(5), "no {what} in {:?}", self.log);
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn count(&self, what: &str) -> usize {
            self.log.lock().expect("a log").iter().filter(|line| *line == what).count()
        }

        fn think(&self, conversation: usize, thought: Thought) {
            let tell = self.thoughts.lock().expect("thoughts")[conversation].clone();
            tell(thought);
        }

        /// One thing can be clicked, and whoever has the camera notes what it is told.
        fn behind(&self, make: Make) -> Behind {
            let (eyes, around) = (self.clone(), self.clone());
            Behind {
                make,
                permit: slow_permit(self),
                besides: others(self),
                around: Arc::new(move || {
                    around.note("looks around");
                    Some(Things { app: "Mail".into(), elements: vec![archive()], ..Things::default() })
                }),
                eyes: Box::new(move |order| eyes.note(format!("eyes {order:?}"))),
            }
        }

        fn make(&self) -> Make {
            let world = self.clone();
            Box::new(move |choices, lines| {
                let provider = choices.provider.clone().expect("only with an AI");
                if provider == "gone" {
                    return None;
                }
                world.note(format!("made {provider} {}", choices.models.get(&provider).map_or("", |model| model)));
                world.thoughts.lock().expect("thoughts").push(lines.thought);
                let fake = || Fake(world.clone(), None);
                let screen = Box::new(Fake(world.clone(), Some(lines.news)));
                let parts = Parts {
                    ears: Box::new(fake()),
                    voice: Box::new(fake()),
                    mind: Box::new(fake()),
                    screen,
                    hands: None,
                    habits: None,
                    usage: None,
                };
                Some((parts, provider))
            })
        }
    }

    impl Ears for Fake {
        fn open(&mut self) {
            self.0.note("ears open");
        }
        fn close(&mut self) {
            self.0.note("ears closed");
        }
        fn learn(&mut self, sentence: &str, was_for_eyeline: bool) {
            self.0.note(format!("learned {sentence} {was_for_eyeline}"));
        }
        fn knows_owner(&self) -> bool {
            true
        }
        fn set_hears_anybody(&mut self, on: bool) {
            self.0.note(format!("hears anybody {on}"));
        }
    }
    impl Voice for Fake {
        fn say(&mut self, sentence: &str) {
            self.0.note(format!("say {sentence}"));
        }
        fn hush(&mut self) {}
        fn pause(&mut self) {}
        fn resume(&mut self) {}
    }
    impl Mind for Fake {
        fn order(&mut self, order: Order) {
            self.0.note(match order {
                Order::Tell { text, .. } => format!("tell {text}"),
                other => format!("{other:?}"),
            });
        }
    }
    impl Screen for Fake {
        fn warm(&mut self) {}
        fn look(&mut self) {
            self.1.as_ref().expect("a line")(eye_core::News::Seen(eye_core::Sight::Same));
        }
        fn forget(&mut self) {}
    }

    fn archive() -> Thing {
        Thing { id: 7, role: "button".into(), label: "Archive".into(), enabled: true, ..Thing::default() }
    }

    struct Eye {
        world: World,
        joined: Joined,
        states: Receiver<State>,
    }

    impl Eye {
        fn new(choices: Choices) -> Eye {
            let world = World::default();
            let (send, states) = channel();
            let tell: Tell<News> = Arc::new(move |news| {
                if let News::State(state) = news {
                    let _ = send.send(state);
                }
            });
            Eye { joined: Joined::new(tell, choices, world.behind(world.make())), world, states }
        }

        fn with(provider: &str) -> Eye {
            Eye::new(Choices { provider: Some(provider.into()), ..Choices::default() })
        }

        fn until(&self, what: impl Fn(&State) -> bool) -> State {
            loop {
                let state = self.states.recv_timeout(Duration::from_secs(5)).expect("the eye shows it");
                if what(&state) {
                    return state;
                }
            }
        }
    }

    fn use_it(provider: &str, model: &str) -> Act {
        Act::Use { provider: provider.into(), model: model.into() }
    }

    #[test]
    fn nothing_begins_before_the_person_has_chosen_an_ai() {
        let eye = Eye::new(Choices::default());
        eye.joined.act(Act::Send("Hello".into()));
        eye.joined.act(use_it("claude", "opus"));
        eye.world.wait_for("ears open");
        assert_eq!(eye.world.log.lock().expect("a log")[0], "made claude opus");
    }

    #[test]
    fn the_windows_hear_that_it_was_not_sure() {
        let state = |is_unsure| shown(&BarState { is_unsure, ..BarState::default() });
        assert!(state(true).is_unsure && !state(false).is_unsure);
    }

    #[test]
    fn what_is_typed_is_answered() {
        let eye = Eye::with("claude");
        eye.world.wait_for("Start");
        eye.world.think(0, Thought::Ready);
        eye.until(|state| state.mode == Mode::Listening && state.mind == "claude");
        eye.joined.act(Act::Send("What time is it?".into()));
        eye.world.wait_for("tell What time is it?");
        eye.until(|state| state.mode == Mode::Thinking);
        eye.world.think(0, Thought::Saying("Ten past nine. ".into()));
        eye.world.think(0, Thought::Done);
        eye.world.wait_for("say Ten past nine.");
        eye.until(|state| state.reply.starts_with("Ten past nine."));
    }

    #[test]
    fn an_ai_that_was_left_is_not_heard_any_more() {
        let eye = Eye::with("claude");
        eye.world.wait_for("Start");
        eye.joined.act(use_it("codex", "terra"));
        eye.world.wait_for("made codex terra");
        eye.world.think(0, Thought::Saying("I am still here. ".into()));
        eye.world.think(1, Thought::Ready);
        eye.world.think(1, Thought::Saying("Now it is me. ".into()));
        eye.world.wait_for("say Now it is me.");
        assert_eq!(eye.world.count("say I am still here."), 0);
        eye.until(|state| state.mind == "codex");
    }

    #[test]
    fn a_microphone_that_is_off_stays_off_with_another_ai() {
        let eye = Eye::with("claude");
        eye.world.wait_for("ears open");
        eye.world.think(0, Thought::Ready);
        eye.joined.act(Act::ToggleMicrophone);
        eye.until(|state| state.mode == Mode::Muted);
        eye.joined.act(use_it("codex", ""));
        eye.world.wait_for("made codex ");
        eye.world.think(1, Thought::Ready);
        let state = eye.until(|state| state.mind == "codex" && state.mode != Mode::Waking);
        assert_eq!((state.mode, state.hears), (Mode::Muted, false));
        assert_eq!(eye.world.count("ears open"), 1);
        eye.joined.act(Act::ToggleMicrophone);
        eye.until(|state| state.hears);
        assert_eq!(eye.world.count("ears open"), 2);
    }

    /// Whoever opens the menu in the morning saw how full a week was that had ended in the night.
    #[test]
    fn what_stands_under_usage_is_reckoned_anew_for_the_menu() {
        let eye = Eye::with("claude");
        eye.world.wait_for("Start");
        eye.world.think(0, Thought::Ready);
        let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let end = now() + 3;
        eye.world.think(0, Thought::Plan(vec![parts::Window { hours: 168, used: 95.0, until: Some(end) }]));
        eye.until(|state| state.week == "95 % this week");
        while now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        eye.joined.act(Act::Reckon);
        let state = eye.until(|state| state.week.is_empty());
        assert_eq!(state.usage[0], "claude has not told how full your plan is");
    }

    #[test]
    fn working_without_asking_is_the_choice_of_the_person_and_stays() {
        let eye = Eye::with("claude");
        eye.joined.act(Act::WorksAlone(true));
        eye.until(|state| state.works_alone);
        eye.joined.act(Act::Speak("zoey".into()));
        eye.until(|state| state.mode == Mode::Waking && state.works_alone);
    }

    #[test]
    fn whose_voice_counts_is_the_choice_of_the_person_and_stays() {
        let eye = Eye::with("claude");
        eye.until(|state| state.knows_owner);
        eye.world.wait_for("ears open");
        let log = eye.world.log.lock().expect("a log").clone();
        let place = |what| log.iter().position(|line| line == what);
        assert!(place("hears anybody false") < place("ears open"), "{log:?}");
        eye.joined.act(Act::HearsAnybody(true));
        eye.joined.act(Act::Speak("zoey".into()));
        let world = eye.world.clone();
        drop(eye);
        assert_eq!(world.count("hears anybody true"), 2, "at once, and for the new voice too");
    }

    #[test]
    fn whoever_talks_to_somebody_else_is_left_alone_by_another_voice_too() {
        let eye = Eye::with("claude");
        eye.joined.act(Act::Aside(true));
        eye.until(|state| state.is_aside);
        eye.joined.act(use_it("codex", ""));
        eye.until(|state| state.mind == "codex" && state.is_aside);
        eye.joined.act(Act::Aside(false));
        eye.until(|state| !state.is_aside);
    }

    #[test]
    fn whoever_is_signed_out_can_sign_in_or_take_another_ai_at_once() {
        let eye = Eye::with("claude");
        eye.until(|state| state.may_click.is_some());
        eye.world.think(0, Thought::SignedOut);
        assert!(eye.until(|state| state.sign_in == SignIn::Needed).other.is_none(), "nobody waits for that");
        let state = eye.until(|state| state.other.is_some());
        assert_eq!((state.sign_in, state.other.expect("ChatGPT").name.as_str()), (SignIn::Needed, "ChatGPT"));
        eye.joined.act(Act::SignIn);
        eye.world.wait_for("SignIn");
        eye.world.think(0, Thought::SignedIn(false));
        eye.until(|state| state.sign_in == SignIn::Needed && state.other.is_some());
        eye.joined.act(Act::SignIn);
        eye.joined.act(Act::CancelSignIn);
        eye.world.wait_for("CancelSignIn");
        assert_eq!(eye.world.count("besides claude"), 1, "it knows that already");
        eye.joined.act(Act::SignIn);
        eye.world.think(0, Thought::SignedIn(true));
        eye.until(|state| state.sign_in == SignIn::No && state.problem.is_none());
        assert_eq!(eye.world.count("Start"), 2);

        eye.world.think(0, Thought::SignedOut);
        eye.until(|state| state.sign_in == SignIn::Needed && state.other.is_some());
        eye.joined.act(use_it("codex", ""));
        let state = eye.until(|state| state.mind == "codex");
        assert!(state.sign_in == SignIn::No && state.other.is_none());
        eye.world.think(1, Thought::SignedOut);
        eye.world.wait_for("besides codex");
        assert!(eye.until(|state| state.sign_in == SignIn::Needed).other.is_none());
    }

    #[test]
    fn a_call_goes_on_with_another_voice_too() {
        let eye = Eye::with("claude");
        let others_listen = eye.joined.others_listen();
        others_listen(true);
        eye.until(|state| state.is_aside && state.is_in_call);
        eye.joined.act(use_it("codex", ""));
        assert!(eye.until(|state| state.mind == "codex").is_in_call);
        others_listen(false);
        eye.until(|state| !state.is_aside);

        // Whoever has turned it back in the call is not turned away by the new voice.
        others_listen(true);
        eye.until(|state| state.is_in_call);
        eye.joined.act(Act::Aside(false));
        eye.until(|state| !state.is_aside);
        eye.joined.act(use_it("claude", ""));
        assert!(!eye.until(|state| state.mind == "claude").is_aside);
        others_listen(false);

        // And whoever had said so themselves stays aside after it.
        eye.joined.act(Act::Aside(true));
        others_listen(true);
        eye.joined.act(use_it("codex", ""));
        others_listen(false);
        eye.joined.act(Act::WorksAlone(true));
        let state = eye.until(|state| state.mind == "codex" && state.works_alone);
        assert!(state.is_aside && !state.is_in_call);
    }

    #[test]
    fn only_a_click_of_the_person_lets_it_click() {
        let eye = Eye::with("claude");
        eye.until(|state| state.may_click == Some(false));
        assert_eq!(eye.world.count("may click true"), 0);
        eye.joined.act(Act::MayClick(true));
        eye.until(|state| state.may_click == Some(true));
        eye.joined.act(Act::MayClick(false));
        eye.until(|state| state.may_click == Some(false));
        assert_eq!((eye.world.count("may click true"), eye.world.count("may click false")), (1, 1));
    }

    /// Also before an AI is chosen: the small window works then too.
    #[test]
    fn the_eyes_and_what_is_around_need_no_conversation() {
        let world = World::default();
        let (send, news) = channel();
        let tell: Tell<News> = Arc::new(move |news| drop(send.send(news)));
        let joined = Joined::new(tell, Choices::default(), world.behind(world.make()));
        joined.act(Act::Eyes(service::Order::Start));
        joined.act(Act::LookAround(3));
        world.wait_for("eyes Start");
        let Ok(News::Around { id: 3, things: Some(things) }) = news.recv_timeout(Duration::from_secs(5)) else {
            panic!("it does not tell what is around")
        };
        assert_eq!(things.elements, [archive()]);
        joined.act(Act::Press(archive()));
        assert_eq!(world.count("made claude "), 0);
    }

    #[test]
    fn an_ai_that_is_gone_is_said() {
        let eye = Eye::with("gone");
        assert!(eye.until(|state| state.problem.is_some()).problem.is_some_and(|text| text.contains("choose another")));
    }

    #[test]
    fn the_real_ears_learn_whose_sentence_it_was() {
        let world = World::default();
        let mut gate = Gate { ears: Box::new(Fake(world.clone(), None)), is_shut: Rc::default() };
        gate.learn("He never came back.", false);
        assert_eq!(world.count("learned He never came back. false"), 1);
    }

    #[test]
    fn the_ears_know_the_apps_the_way_people_say_them() {
        let apps = ["Thunar File Manager", "Thunar", "ClickUp", "Adobe After Effects 2026", "after effects", "Krita"];
        assert_eq!(known(&apps.map(String::from)), ["Thunar", "Adobe After Effects", "Krita"]);
        let many: Vec<String> = (0..200).map(|number| format!("App{number}")).collect();
        let names = known(&many);
        assert_eq!((names.len() + NAMES.len(), names[0].as_str()), (90, "App0"), "the first ones count");
    }

    #[test]
    fn at_the_end_everything_ends() {
        let eye = Eye::with("claude");
        eye.world.wait_for("ears open");
        let world = eye.world.clone();
        drop(eye);
        assert_eq!(world.count("ears closed"), 1);
    }

    /// It says why it does not listen, and can be typed to.
    #[test]
    fn a_computer_that_is_too_old_is_told_so_and_can_be_typed_to() {
        let world = World::default();
        let (send, states) = channel();
        let tell: Tell<News> = Arc::new(move |news| {
            if let News::State(state) = news {
                let _ = send.send(state);
            }
        });
        let old = world.clone();
        let make: Make = Box::new(move |choices, lines| {
            old.thoughts.lock().expect("thoughts").push(lines.thought.clone());
            let parts = Parts {
                ears: Box::new(NoEars(lines.heard, strength::TOO_WEAK)),
                voice: Box::new(NoVoice::new(lines.silence)),
                mind: Box::new(Fake(old.clone(), None)),
                screen: Box::new(Fake(old.clone(), Some(lines.news))),
                hands: None,
                habits: None,
                usage: None,
            };
            Some((parts, choices.provider.clone()?))
        });
        let choices = Choices { provider: Some("claude".into()), ..Choices::default() };
        let joined = Joined::new(tell, choices, world.behind(make));
        let eye = Eye { world, joined, states };
        eye.until(|state| state.problem.as_deref() == Some(strength::TOO_WEAK) && !state.hears);
        eye.joined.act(Act::Retry);
        eye.world.think(0, Thought::Ready);
        eye.until(|state| state.problem.is_none() && state.mode == Mode::Muted);
        eye.joined.act(Act::Send("What time is it?".into()));
        eye.world.wait_for("tell What time is it?");
        eye.world.think(0, Thought::Saying("Ten past nine. ".into()));
        eye.world.think(0, Thought::Done);
        eye.until(|state| state.reply.starts_with("Ten past nine.") && state.mode == Mode::Muted);
    }

    #[test]
    fn a_program_of_ones_own_has_the_name_of_its_file() {
        assert_eq!(name("program:/usr/local/bin/my-agent --acp"), "my-agent");
        assert_eq!(name("claude"), "Claude");
    }
}
