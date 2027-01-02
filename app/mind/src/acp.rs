//! Every other AI program, over the Agent Client Protocol: https://agentclientprotocol.com

use crate::Setup;
use crate::accounts;
use crate::agents::{self, Agent, Talks};
use crate::brake::Brake;
use crate::briefing::{Briefing, Hands, QUIET};
use crate::child::{Child, Ends, Once};
use crate::early::does_no_harm;
use crate::find::{Places, Program};
use crate::hands::{self, Hands as Doer, Next, Out};
use crate::kept::Kept;
use crate::lines;
use crate::login::Login;
use crate::memory::Memory;
use crate::past::Past;
use crate::rest::{self, Rest};
use crate::running::{Adapter, Event, HEARS_WITHIN, STARTS_WITHIN};
use crate::sight::Sight;
use crate::skills::Skills;
use crate::spent::{Spent, Tokens};
use crate::system::{self, System};
use crate::watch::{self, Watches};
use crate::words::{self, NOTHING, list, shortened, text};
use parts::{Order, Share, THINKING, Tell, Thought, Window};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

/// So long a message waits for the model and for how much it thinks. Antigravity has taken some milliseconds.
const SETS: Duration = Duration::from_secs(1);
/// A message that was out for so long has been read, also if it was taken back then. Antigravity puts it into the conversation within 0.07
/// seconds, and kept all that were out for 0.22. What is told a second time is read twice with every step from then on.
const KEEPS: Duration = Duration::from_millis(200);
const READ: Duration = if cfg!(test) { Duration::ZERO } else { KEEPS };

/// How much every model of Antigravity thinks. Somebody waits for it, and the large one was no better with more.
pub(crate) const LITTLE: &str = "low";

/// How often it is asked how much of the plan is used, and how long that may take.
const LIMITS_HOLD: Duration = Duration::from_secs(180);
const LIMITS_TAKE: Duration = Duration::from_secs(30);

/// The user speaks while it works. Most programs can take only one message at a time, so what they were doing ends.
const SPOKE: &str = "(The user says this while you were working, and it has stopped you. Answer it first, then go on with \
    what you were doing until it is finished, unless they want something else now. Do not say that you go on.)";
/// Eyeline's tools for the AI.
const TOOLS: [&str; 6] = ["look", "elements", "watch", "wait_for_change", "tell_me_when", "act"];
/// These change nothing.
const LOOKS: [&str; 4] = ["look", "elements", "watch", "wait_for_change"];
/// How Antigravity names the tool through which it uses those that it has not loaded yet.
const PROXY: &str = "call_mcp_tool";
/// How it names the one that shows the person a question with several answers.
pub(crate) const QUIZ: &str = "ask_question";

const BLIND: &str = "This program cannot be sent pictures with a message, so look at the screen with the tool look \
    whenever a message is about it or you are to do something there.";

enum Asked {
    Initialize,
    Session,
    /// To set the model, or that it asks before it does something. With the words for the person when it refuses.
    Setting(String),
    /// To let another model talk. When it refuses, the one before goes on.
    Model,
    /// A new conversation, for later.
    Anew,
    /// To end the one before.
    Close,
    Prompt,
}

struct Message {
    /// What the person has said, and with all that Eyeline adds to it.
    said: String,
    text: String,
    picture: Option<String>,
}

/// The message that it is working on.
struct Prompt {
    fate: Fate,
    is_note: bool,
    since: Instant,
    /// The person has only gone on speaking, and nobody has said stop.
    is_broken_off: bool,
}

/// What becomes of an answer.
#[derive(Clone, Copy, PartialEq)]
enum Fate {
    Wanted,
    /// The person has said something else, and the work goes on after that.
    Replaced,
    /// The person has stopped it, or it took too many steps.
    Stopped,
}

/// Something that it does with a tool.
struct Call {
    /// All that it has said about it.
    about: Value,
    /// It has asked before it began.
    has_asked: bool,
    /// What the person has read about it.
    doing: String,
    is_over: bool,
    /// In which step it has begun.
    step: usize,
}

struct Question {
    request: Value,
    yes: Value,
    no: Value,
    /// What `act` was given.
    act: Option<Value>,
}

pub(crate) struct Acp {
    queue: Sender<Event>,
    tell: Tell<Thought>,
    setup: Setup,
    places: Places,
    agent: Agent,
    program: Option<Program>,
    briefing: Briefing,
    login: Login,
    kept: Option<Kept>,

    child: Option<Child>,
    asked: HashMap<u64, Asked>,
    last_id: u64,
    session: Option<String>,
    is_ready: bool,
    /// When it has to have answered.
    limit: Option<Instant>,
    /// It can be sent pictures.
    sees: bool,
    /// What it has to know, until it has heard it.
    instructions: Option<String>,
    /// It does not know the agent that Eyeline has written for it, so it works as it always does.
    is_plain: bool,
    /// What it was told first, until something comes back.
    first: Vec<Message>,
    /// Something has come back in this conversation, so it can speak.
    has_answered: bool,
    /// What to set yet, one after the other: Antigravity works on two at once, and one undoes the other.
    settings: VecDeque<(&'static str, String)>,
    /// So long a message waits for them.
    sets_until: Option<Instant>,

    past: Past,
    rest: Rest,
    spent: Spent,
    brake: Brake,
    /// It says when it has asked its AI.
    tells_requests: bool,
    /// Its steps, counted. The next one begins with the first call after one is over.
    step: usize,
    /// How long the conversation was with its first message, and how long it is now, in tokens.
    length: Option<(u64, u64)>,
    /// With what a conversation is opened.
    opens: Value,
    /// It was asked for a new one, and what came. The next message goes there.
    prepares: bool,
    spare: Option<Value>,
    /// The conversation is new, and the next message has to tell what was before.
    is_new: bool,
    /// They have broken off what it was at, and may want it to go on with that. Then it still needs what it has seen.
    is_in_the_middle: bool,

    /// Who talks: as the person has chosen it, and now.
    chosen: Talks,
    talks: Talks,
    /// The small model does the talk.
    saves: bool,
    /// It is being asked how much of the plan is used, and when it was the last time.
    asks_limits: Option<Once>,
    limits_at: Option<Instant>,
    plan: Vec<Window>,
    /// What the plan is called, and how much of it was Eyeline, as it was told last.
    plan_name: String,
    share: Option<Share>,

    prompt: Option<Prompt>,
    /// Said, and not yet told to it.
    next: Vec<Message>,
    watches: Watches,
    /// What came of those that are over. It hears that when it has finished its answer.
    ready: Vec<String>,
    calls: HashMap<String, Call>,
    questions: HashMap<String, Question>,
    sight: Sight,
    /// What they have ordered is done, and they have been told so. It only looks whether all is well.
    is_settled: bool,
    /// What it says then, as long as it could become `NOTHING`.
    muttered: String,
    /// Which message it is speaking, and whether something has separated it from what is said next.
    speaking: Option<(Option<String>, bool)>,
    /// They read what a step does that may be over by now.
    shows_step: bool,
    /// What it has told of its thoughts since its last step, and what they read of that.
    thought: String,
    thinks: String,

    /// It has asked before it used the mouse and keyboard, so they can wait for the end of a sentence.
    asks_first: bool,
    /// It has done something without asking, so they cannot.
    acts_unasked: bool,
    /// The person may not have finished their sentence. The yes to what would touch the world waits in `waiting`.
    is_holding: bool,
    /// They are silent and lack no word: what does no harm goes out all the same.
    lets_harmless: bool,
    waiting: Vec<Question>,

    /// Does the steps that it writes as lines.
    hands: Doer,
    /// It has written all of its answer, and its steps are still being done.
    is_over: bool,
    /// What it wanted to do with a tool after steps that are not done yet.
    behind: Vec<(Value, Value)>,
}

impl Acp {
    pub fn new(
        queue: Sender<Event>,
        tell: Tell<Thought>,
        setup: Setup,
        places: Places,
        agent: Agent,
        program: Option<Program>,
    ) -> Acp {
        let watches = Watches::new(queue.clone(), setup.eyeline.clone(), setup.folder.join("watch"));
        // Of the others nobody has looked up whether what was read again is a part of what was read.
        let counted = (agent.id == "antigravity").then_some("antigravity");
        let mut briefing = Briefing::new(Memory::new(setup.memory.clone()));
        // With such an AI each step costs the same, however small, so only a whole job is worth a note.
        briefing.saves = agent.small.is_some();
        let past = Past::with(Skills::new(&setup.memory));
        Acp {
            hands: Doer::new(queue.clone(), setup.eyeline.clone()),
            is_over: false,
            behind: Vec::new(),
            login: Login::new(queue.clone()),
            kept: program
                .as_ref()
                .filter(|_| agent.keeps)
                .map(|program| Kept::new(&setup.folder, &system::home(), &places, program)),
            queue,
            tell,
            places,
            agent,
            program,
            briefing,
            spent: Spent::new(&setup.memory, counted),
            rest: Rest::new(&setup.folder),
            setup,
            child: None,
            asked: HashMap::new(),
            last_id: 0,
            session: None,
            is_ready: false,
            limit: None,
            sees: false,
            instructions: None,
            is_plain: false,
            first: Vec::new(),
            has_answered: false,
            settings: VecDeque::new(),
            sets_until: None,
            past,
            brake: Brake::default(),
            tells_requests: false,
            step: 0,
            length: None,
            opens: Value::Null,
            prepares: false,
            spare: None,
            is_new: false,
            is_in_the_middle: false,
            chosen: Talks::default(),
            talks: Talks::default(),
            saves: false,
            asks_limits: None,
            limits_at: None,
            plan: Vec::new(),
            plan_name: String::new(),
            share: None,
            prompt: None,
            next: Vec::new(),
            watches,
            ready: Vec::new(),
            calls: HashMap::new(),
            questions: HashMap::new(),
            speaking: None,
            shows_step: false,
            thought: String::new(),
            thinks: String::new(),
            sight: Sight::default(),
            is_settled: false,
            muttered: String::new(),
            asks_first: false,
            acts_unasked: false,
            is_holding: false,
            lets_harmless: false,
            waiting: Vec::new(),
        }
    }

    fn start(&mut self) {
        if self.is_ready {
            return self.think(Thought::Ready);
        }
        if self.child.is_some() {
            return;
        }
        let name = &self.agent.name;
        let Some(mut command) = self.command() else {
            let what = self.agent.download.map_or_else(|| name.clone(), |download| format!("The {download}"));
            let from = if self.agent.site.is_empty() { "" } else { &format!(" Get it at {}.", self.agent.site) };
            let computer = System::THIS.computer();
            return self.think(Thought::Failed(format!("{what} is not on this {computer}.{from}")));
        };
        command.current_dir(&self.setup.folder);
        if let Some(flag) = self.agent.model_flag.filter(|_| !self.setup.model.is_empty()) {
            command.args([flag, &self.setup.model]);
        }
        command.envs(self.agent.environment.iter().map(|(name, value)| (name, value)));
        if self.agent.id == "opencode" {
            let Some(settings) = agents::opencode_settings(&agents::opencode_folder()) else {
                let why = "Your OpenCode settings cannot be read, so it is not clear what you forbid it.";
                return self.think(Thought::Failed(why.into()));
            };
            command.env("OPENCODE_CONFIG_CONTENT", settings);
        }
        let mut folder = fs::create_dir_all(&self.setup.folder);
        if self.agent.asks_by_rules {
            folder = folder
                .and_then(|()| agents::write_antigravity_rules(&self.setup.folder, agents::helper().as_deref()))
                // Tests have no home of their own.
                .and_then(|()| if cfg!(test) { Ok(()) } else { agents::prepare_google_folder(&system::home()) });
            if !self.is_plain {
                command.arg(agents::ANTIGRAVITY_AS);
            }
        }
        match folder.and_then(|()| Child::start(command, &self.queue)) {
            Ok(child) => self.child = Some(child),
            Err(why) => return self.think(Thought::Failed(format!("{name} could not be started. {why}"))),
        }
        self.limit = Some(Instant::now() + STARTS_WITHIN);
        self.ask("initialize", hello(), Asked::Initialize);
    }

    fn command(&self) -> Option<Command> {
        let mut command = self.places.command(self.program.as_ref()?);
        command.args(&self.agent.arguments);
        Some(command)
    }

    fn sign_in(&mut self) {
        // The others are never said to be signed out.
        if let (Some(method), Some(command)) = (self.agent.sign_in, self.command()) {
            self.login.ask(command, method);
        }
    }

    fn tell(&mut self, said: String, picture: Option<String>) {
        self.brake.heard();
        self.rest.hears(picture.is_some());
        let mut text = if self.is_ready { self.briefing.words(&said) } else { said.clone() };
        text += &self.watches.list();
        let was_settled = std::mem::take(&mut self.is_settled);
        if was_settled {
            self.is_in_the_middle = false;
            self.count_steps();
            // The answer before is over for them.
            self.past.ended();
            self.briefing.ended(true, self.ready.is_empty() && self.watches.tasks().next().is_none());
        }
        if self.withdraw(Fate::Replaced) && !was_settled {
            text = format!("{SPOKE}\n\n{text}");
            self.is_in_the_middle = true;
        }
        self.next.push(Message { said, text, picture });
        self.tell_next();
    }

    /// Eyeline knows this one well enough to spare it steps.
    fn is_slow(&self) -> bool {
        self.agent.long.is_some()
    }

    /// Tells it all that waits, when it can hear it.
    fn tell_next(&mut self) {
        if !self.is_ready || self.prompt.is_some() || (self.next.is_empty() && self.ready.is_empty()) {
            return;
        }
        let mut messages = std::mem::take(&mut self.next);
        if !messages.is_empty() && !self.is_in_the_middle {
            self.change_over();
        }
        if self.sets_until.is_some() {
            messages.append(&mut self.next);
            self.next = messages;
            return;
        }
        // Here each step takes the AI some seconds, and a picture almost one of them. Only now is it certain which conversation hears it.
        if self.is_slow() {
            for message in &mut messages {
                let (seen, note) = self.sight.with_answers(&message.said, message.picture.as_deref());
                message.picture = seen;
                message.text += note;
                message.text += &self.briefing.memory.fitting(words::theirs(&message.said)).unwrap_or_default();
            }
        }
        for message in &mut messages {
            message.text += &self.past.skill_for(words::theirs(&message.said));
        }
        // Once, however much they have said meanwhile.
        if let Some(first) = messages.first_mut() {
            first.text.insert_str(0, &(self.hands.before() + &self.rest.before() + self.brake.before()));
        } else if let Some(first) = self.ready.first_mut() {
            first.insert_str(0, self.brake.before_news());
            self.brake.lets_go();
        }
        let mut parts: Vec<_> = self.instructions.iter().map(|words| said(words)).collect();
        parts.extend(std::mem::take(&mut self.ready).iter().map(|words| said(words)));
        if !messages.is_empty() && self.is_new {
            parts.push(said(&self.past.text()));
        }
        for message in &messages {
            self.past.hear(&message.said);
            if let Some(picture) = message.picture.as_ref().filter(|_| self.sees) {
                parts.push(json!({"type": "image", "mimeType": "image/jpeg", "data": picture}));
            }
            parts.push(said(&message.text));
        }
        if !self.has_answered && self.agent.asks_by_rules && !self.is_plain {
            self.first = messages;
        }
        self.send_prompt(parts, false);
    }

    fn send_prompt(&mut self, parts: Vec<Value>, is_note: bool) {
        self.prompt = Some(Prompt { fate: Fate::Wanted, is_note, since: Instant::now(), is_broken_off: false });
        self.spent.model.clone_from(&self.talks.model);
        self.spent.is_note = is_note;
        let letters = parts.iter().map(|part| text(&part["text"]).len()).sum();
        self.spent.adds(letters, parts.iter().filter(|part| part["type"] == "image").count());
        self.spent.goes_out();
        (self.speaking, self.shows_step) = (None, false);
        self.thinks_anew();
        (self.is_over, self.is_settled) = (false, false);
        self.hands.begin();
        self.ask("session/prompt", json!({"sessionId": self.session, "prompt": parts}), Asked::Prompt);
    }

    fn answer(&mut self, id: &str, allow: bool) {
        // The eye says yes by itself to whoever wants no questions.
        if !self.briefing.works_alone {
            self.brake.answered();
        }
        if let Some(question) = self.questions.remove(id) {
            self.reply(question.request, if allow { question.yes } else { question.no });
        }
    }

    fn interrupt(&mut self) {
        self.briefing.rests = None;
        (self.is_holding, self.lets_harmless) = (false, false);
        let last = std::mem::take(&mut self.next).into_iter().filter_map(|message| message.picture).next_back();
        last.into_iter().for_each(|picture| self.sight.is_held_back(picture));
        self.first.clear();
        let (is_theirs, is_no) = (self.works_for_them(), self.brake.interrupted());
        let was_settled = self.is_settled;
        self.is_in_the_middle = (self.withdraw(Fate::Stopped) || self.is_in_the_middle) && !was_settled;
        // Also when nothing was left to withdraw.
        self.rest.is_interrupted(&[]);
        if is_theirs || is_no {
            self.past.cut();
        }
        self.think(Thought::Done);
    }

    /// Nobody wants the answer that it is working on any more. True when that takes it from work for the person.
    fn withdraw(&mut self, fate: Fate) -> bool {
        if self.works_for_them() && self.waiting.is_empty() && self.questions.is_empty() {
            let on_its_way: Vec<_> =
                self.calls.values().filter(|call| !call.is_over).map(|call| call.about.clone()).collect();
            on_its_way.iter().for_each(|call| self.remember(call));
        }
        let Some(prompt) = &mut self.prompt else { return false };
        let before = std::mem::replace(&mut prompt.fate, fate);
        let (is_note, was_read) = (prompt.is_note, prompt.since.elapsed() >= READ);
        prompt.is_broken_off = !is_note && before == Fate::Wanted && fate == Fate::Replaced;
        let is_broken_off = prompt.is_broken_off;
        if before != Fate::Wanted {
            return false;
        }
        let was_over = std::mem::take(&mut self.is_over);
        if !was_over {
            self.send(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": self.session}}));
            self.limit = Some(Instant::now() + HEARS_WITHIN);
        }
        let left = self.hands.stop();
        for (_, request) in std::mem::take(&mut self.behind) {
            self.reply(request, cancelled());
        }
        if self.agent.keeps && was_read {
            // It has read the message all the same, and reads it again with every step.
            (self.instructions, self.is_new) = (None, false);
        }
        let waiting = std::mem::take(&mut self.waiting);
        let acts = waiting.iter().filter_map(|question| question.act.as_ref()).chain(&left);
        let acts: Vec<_> = acts.map(|act| self.past.named(act)).collect();
        // It was ready, and only waited for the end of what they are saying. Whoever says stop wants nothing of it.
        if is_broken_off {
            self.rest.keep(&acts);
        } else {
            self.rest.is_interrupted(&acts);
        }
        for question in waiting {
            self.reply(question.request, cancelled());
        }
        for (id, question) in std::mem::take(&mut self.questions) {
            self.reply(question.request, cancelled());
            self.think(Thought::AskedNoMore(id));
        }
        if was_over {
            // Its program has nothing more to say to that.
            self.close(false, false);
        }
        !is_note
    }

    fn hold(&mut self) {
        // What waits for a new conversation to be ready is as good as told.
        let is_quiet = self.is_ready && self.next.is_empty() && (self.prompt.is_none() || self.is_settled);
        // While it saves, nothing goes out before the sentence is over: half a sentence costs as much as a whole one.
        let can_wait = is_quiet && self.asks_first && !self.acts_unasked && !self.saves;
        self.is_holding |= can_wait;
        self.lets_harmless = false;
        self.think(Thought::Holds(can_wait));
    }

    fn release(&mut self) {
        (self.is_holding, self.lets_harmless) = (false, false);
        for question in std::mem::take(&mut self.waiting) {
            self.carry_out(question);
        }
        self.do_steps();
    }

    /// For what the person is not asked. It goes on at once, or when they have finished their sentence.
    fn go_on(&mut self, question: Question) {
        if !self.is_holding {
            return self.carry_out(question);
        }
        self.waiting.push(question);
        self.let_harmless();
    }

    /// They are silent and lack no word, so what does no harm need not wait. One after the other, as the AI has written them.
    fn let_harmless(&mut self) {
        let is_harmless = |question: &Question| question.act.as_ref().is_some_and(|act| does_no_harm(act, &self.past));
        let count = if self.lets_harmless { self.waiting.iter().take_while(|one| is_harmless(one)).count() } else { 0 };
        for question in self.waiting.drain(..count).collect::<Vec<_>>() {
            self.carry_out(question);
            self.think(Thought::WentOut);
        }
        self.do_steps();
    }

    /// What it has written as lines goes out, one after the other, and then whatever has waited for that.
    fn do_steps(&mut self) {
        loop {
            let (past, lets) = (&self.past, self.lets_harmless);
            let may = |act: &Value| lets && does_no_harm(act, past);
            match self.hands.next(if self.is_holding { Some(&may) } else { None }) {
                Some(Out::Act(id, act)) => {
                    self.rest.goes_out(&act);
                    self.follow_call(&hands::call(&id, &act));
                    if let Some(call) = self.calls.get_mut(&id) {
                        call.has_asked = true;
                    }
                    if self.is_holding {
                        self.think(Thought::WentOut);
                    }
                }
                Some(Out::Say(words)) => self.says(&words, None),
                Some(Out::Look) => self.think(Thought::Doing(words::eyeline("elements", &Value::Null))),
                None => break,
            }
        }
        if self.hands.is_busy() {
            return;
        }
        for (params, request) in std::mem::take(&mut self.behind) {
            self.permission(&params, request);
        }
        if !self.is_over {
            return;
        }
        match self.hands.what_next() {
            Next::Wait => {}
            Next::Finished => self.finish(true, None),
            Next::Tell(words) => {
                // The same order goes on.
                let is_note = self.prompt.as_ref().is_some_and(|prompt| prompt.is_note);
                self.spent.over(false);
                self.count_steps();
                self.calls.clear();
                if std::mem::take(&mut self.shows_step) {
                    self.think(Thought::Doing(THINKING.into()));
                }
                self.send_prompt(vec![said(&words)], is_note);
            }
        }
    }

    fn carry_out(&mut self, question: Question) {
        question.act.iter().for_each(|act| self.rest.goes_out(act));
        self.reply(question.request, question.yes);
    }

    // To the program

    fn ask(&mut self, method: &str, params: Value, asked: Asked) {
        self.last_id += 1;
        self.asked.insert(self.last_id, asked);
        self.send(json!({"jsonrpc": "2.0", "id": self.last_id, "method": method, "params": params}));
    }

    fn reply(&self, request: Value, result: Value) {
        self.send(json!({"jsonrpc": "2.0", "id": request, "result": result}));
    }

    fn send(&self, line: Value) {
        if let Some(child) = &self.child {
            child.write(&line);
        }
    }

    // From the program

    fn answered(&mut self, asked: Asked, reply: &Value) {
        match asked {
            Asked::Initialize => self.open_session(reply),
            Asked::Session => self.set_up(reply),
            Asked::Setting(_) | Asked::Model => self.set_next(),
            Asked::Anew => {
                self.begun(reply);
                (self.prepares, self.spare) = (false, Some(reply.clone()));
            }
            Asked::Close => self.tidy(),
            Asked::Prompt if self.is_mute(reply) => self.start_plain(),
            Asked::Prompt => {
                self.spent.has_taken(tokens(&reply["usage"]));
                if text(&reply["stopReason"]) == "cancelled" || !self.is_wanted() {
                    return self.finish(false, None);
                }
                self.limit = None;
                let words = self.hands.written();
                if !words.is_empty() {
                    self.says(&words, None);
                }
                self.is_over = true;
                self.do_steps();
            }
        }
    }

    /// Antigravity answers nothing, and says that all is well, when the agent that Eyeline has written for it has a tool that it does
    /// not know. Its next version may call one of them something else.
    fn is_mute(&self, reply: &Value) -> bool {
        !self.first.is_empty() && !self.has_answered && self.is_wanted() && reply["usage"].is_null()
    }

    /// Asks it the same again, without that agent.
    fn start_plain(&mut self) {
        let mut first = std::mem::take(&mut self.first);
        for message in &mut first {
            self.past.cut();
            message.text.clone_from(&message.said);
        }
        (self.child, self.session, self.prompt) = (None, None, None);
        (self.is_ready, self.is_plain) = (false, true);
        self.forget_conversation();
        self.next.splice(0..0, first);
        self.start();
    }

    fn refused(&mut self, asked: Asked, error: &Value) {
        let name = &self.agent.name;
        let why = reason(error);
        let is_needed = matches!(asked, Asked::Initialize | Asked::Session | Asked::Prompt);
        if is_signed_out(error) && is_needed {
            if self.agent.sign_in.is_some() {
                return self.end_with(Thought::SignedOut);
            }
            let login = self.agent.how_to_log_in(System::THIS);
            return self.fail(format!("{name} is not logged in. {login}"));
        }
        match asked {
            Asked::Initialize | Asked::Session => self.fail(format!("{name} could not be started. {why}")),
            Asked::Setting(why) => self.fail(why),
            Asked::Model => self.set_next(),
            // Then this one goes on, and after the next answer it is asked again.
            Asked::Anew => self.prepares = false,
            Asked::Close => {}
            Asked::Prompt => self.finish(false, Some(format!("{name} says: {why}"))),
        }
    }

    fn open_session(&mut self, reply: &Value) {
        if reply["protocolVersion"] != 1 {
            let name = &self.agent.name;
            return self.fail(format!("This version of {name} does not fit Eyeline. Update {name}, then try again."));
        }
        let can = &reply["agentCapabilities"];
        self.sees = can["promptCapabilities"]["image"] == true;
        let instructions = self.briefing.start(Hands::One);
        let instructions = self.completed(instructions);
        let mut environment = vec![json!({"name": "EYELINE_WAITS", "value": self.watches.folder})];
        if self.sees {
            environment.push(json!({"name": "EYELINE_SEES", "value": "1"}));
        }
        if self.is_slow() {
            environment.push(json!({"name": "EYELINE_TELLS", "value": "1"}));
            environment.push(json!({"name": "EYELINE_READS", "value": "1"}));
        }
        environment.push(json!({"name": rest::VARIABLE, "value": self.rest.file()}));
        // Whatever its program can show it, of its lines it hears in words.
        let more = ["EYELINE_TELLS", "EYELINE_READS"].map(|name| (name.to_owned(), "1".to_owned()));
        let same = environment.iter().map(|one| (text(&one["name"]).into(), text(&one["value"]).into()));
        self.hands.get_ready(same.chain(more).collect());
        // By its rules it asks before everything, so they can be heard before they have finished.
        self.asks_first |= self.agent.asks_by_rules;
        let mut session = json!({
            "cwd": self.setup.folder,
            "mcpServers": [{"name": "eyeline", "command": self.setup.eyeline, "args": ["mcp"], "env": environment}],
        });
        if can["_meta"]["antigravity"].is_object() {
            // Else it reads in a file how to use each tool before it does, and takes twice as long.
            session["_meta"] = json!({"antigravity": {"eagerMcpServers": ["eyeline"]}});
        }
        if can["sessionCapabilities"]["additionalDirectories"].is_object() {
            session["additionalDirectories"] = json!([self.setup.memory]);
        }
        if can["sessionCapabilities"]["systemPrompt"].is_object() {
            session["systemPrompt"] = json!({"mode": "append", "content": [said(&instructions)]});
        } else {
            self.instructions = Some(as_message(&instructions));
        }
        self.opens = session.clone();
        self.ask("session/new", session, Asked::Session);
    }

    fn completed(&self, mut instructions: String) -> String {
        instructions += &format!("\n\n{}", lines::how(System::THIS));
        instructions += &format!("\n\nThe user's home folder is {}.", system::home().display());
        if !self.sees {
            instructions += &format!("\n\n{BLIND}");
        }
        instructions
    }

    /// The AI has asked them something, or they were asked for it. The answer belongs to what it has seen in this conversation.
    fn is_asking(&self) -> bool {
        self.past.is_asking() || self.brake.is_asking()
    }

    /// Whether nobody needs any more what was seen in this conversation.
    fn can_leave(&self) -> bool {
        self.prompt.is_none()
            && self.waiting.is_empty()
            && self.questions.is_empty()
            && self.ready.is_empty()
            && self.watches.tasks().next().is_none()
            && !self.is_asking()
            && !self.rest.is_waiting()
    }

    /// Asks for a new conversation when this one is long: every step reads all of it again. Nobody waits for it. That is done while it
    /// still works, since between two orders of a busy talk there is no time, and one answer after the other is broken off.
    fn prepare(&mut self) {
        let Some(long) = self.agent.long else { return };
        let is_long = self.length.is_some_and(|(first, now)| now.saturating_sub(first) >= long);
        if is_long && !self.prepares && self.spare.is_none() {
            self.prepares = true;
            self.ask("session/new", self.opens.clone(), Asked::Anew);
        }
    }

    /// To the new conversation, if it is ready and this one can end.
    fn change_over(&mut self) {
        if !self.can_leave() {
            return;
        }
        let Some(spare) = self.spare.take() else { return };
        self.ask("session/close", json!({"sessionId": self.session}), Asked::Close);
        self.choose(&spare);
        let instructions = self.briefing.start_again(Hands::One);
        self.instructions = Some(as_message(&self.completed(instructions)));
        // The new one has never seen what was to be done.
        self.rest.forget();
        self.forget_conversation();
    }

    /// The next one knows only the words of it.
    fn forget_conversation(&mut self) {
        (self.length, self.prepares, self.spare, self.has_answered) = (None, false, None, false);
        self.is_in_the_middle = false;
        self.spent.begins_anew();
        self.sight.is_forgotten();
        self.hands.forget();
        self.is_new = self.agent.long.is_some() && !self.past.is_empty();
    }

    fn set_up(&mut self, session: &Value) {
        self.choose(session);
        if self.agent.small.is_some() {
            let tier = &session["_meta"]["antigravity"]["tier"];
            self.think(Thought::Account(accounts::of_google(text(&tier["id"]), text(&tier["name"]))));
            self.plan_name = text(&tier["name"]).trim().into();
            self.ask_limits();
            self.tell_share();
        }
        // What the last time has left.
        self.tidy();
        self.check_ready();
    }

    fn begun(&self, session: &Value) {
        if let (Some(kept), Some(id)) = (&self.kept, session["sessionId"].as_str()) {
            kept.begun(id);
        }
    }

    /// Deletes the conversations that are over. Nobody waits for it.
    fn tidy(&self) {
        let Some(kept) = self.kept.clone() else { return };
        let next = self.spare.as_ref().and_then(|spare| spare["sessionId"].as_str()).map(String::from);
        let now: Vec<_> = self.session.iter().cloned().chain(next).collect();
        thread::spawn(move || kept.tidy(&now));
    }

    /// Goes to this conversation, and chooses the model, and that it asks before it does something.
    fn choose(&mut self, session: &Value) {
        self.session = session["sessionId"].as_str().map(Into::into);
        self.begun(session);
        let name = self.agent.name.clone();
        let model = self.setup.model.clone();
        if !model.is_empty() && self.agent.model_flag.is_none() && self.agent.small.is_none() {
            let why = self.no_such_model(&model);
            self.set(session, "model", &model, why);
        }
        if let Some(mode) = self.agent.asking {
            let why = format!("{name} cannot be made to ask before it does something. Update {name}, then try again.");
            self.set(session, "mode", mode, why);
        }
        let Some(small) = &self.agent.small else { return };
        // It says nothing of models.
        let Offers::Option { current, .. } = offers(session, "model") else { return };
        let effort = match offers(session, "thought_level") {
            Offers::Option { current, .. } => current,
            _ => String::new(),
        };
        self.talks = Talks { model: current, effort };
        // The large one of Google takes twice as long until it says or does something, and at times a quarter of a minute.
        let model = if model.is_empty() { small.model.clone() } else { model };
        self.chosen = Talks { model, effort: LITTLE.into() };
        self.take_model();
    }

    fn no_such_model(&self, model: &str) -> String {
        format!("{} does not offer the model {model} any more. Choose another one.", self.agent.name)
    }

    /// Lets the small model talk, or the chosen one again. Not in the middle of an answer.
    fn take_model(&mut self) {
        let Some(small) = &self.agent.small else { return };
        let wanted = if self.saves { small.clone() } else { self.chosen.clone() };
        // It does not say which one it has.
        if self.session.is_none() || self.prompt.is_some() || self.chosen.model.is_empty() || self.talks == wanted {
            return;
        }
        // Another model thinks as much as it did the last time.
        let model = (self.talks.model != wanted.model).then_some(("model", &wanted.model));
        let all = model.into_iter().chain([("thought_level", &wanted.effort)]);
        self.settings = all.map(|(what, value)| (what, value.clone())).collect();
        self.talks = wanted;
        self.sets_until = Some(Instant::now() + SETS);
        self.set_next();
    }

    /// The next setting when the one before is done, and after the last one what waits for them.
    fn set_next(&mut self) {
        let is_waiting = self.asked.values().any(|asked| matches!(asked, Asked::Setting(_) | Asked::Model));
        if is_waiting && self.sets_until.is_some_and(|until| until > Instant::now()) {
            return;
        }
        if let Some((what, value)) = self.settings.pop_front() {
            let set = json!({"sessionId": self.session, "configId": what, "value": value});
            // Of what they have chosen themselves they hear when it is gone.
            let is_theirs = what == "model" && value == self.setup.model;
            let asked = if is_theirs { Asked::Setting(self.no_such_model(&value)) } else { Asked::Model };
            return self.ask("session/set_config_option", set, asked);
        }
        self.sets_until = None;
        self.check_ready();
        self.tell_next();
    }

    /// Asks its program how much of the plan is used, if that is some time ago.
    fn ask_limits(&mut self) {
        let is_old = self.limits_at.is_none_or(|at| at.elapsed() >= LIMITS_HOLD);
        let (Some(program), true, true) = (&self.program, is_old, self.asks_limits.is_none()) else { return };
        if self.agent.limits.is_empty() {
            return;
        }
        let mut command = self.places.command(program);
        command.args(self.agent.limits).current_dir(&self.setup.folder).stdout(Stdio::piped());
        let (queue, model) = (self.queue.clone(), self.chosen.model.clone());
        let done = move |said: Option<Vec<u8>>| {
            let _ = queue.send(Event::Plan(said.and_then(|said| accounts::google_plan(&said, &model))));
        };
        self.limits_at = Some(Instant::now());
        self.asks_limits = Once::start(command, Ends::All, LIMITS_TAKE, done).ok();
    }

    /// How much of the plan was Eyeline itself, if that is known and has changed.
    fn tell_share(&mut self) {
        let share = self.spent.share(&self.plan_name);
        if self.share != share {
            self.share = share;
            self.think(Thought::Share(share));
        }
    }

    /// In the two ways that programs offer it. One that offers neither goes on as it is.
    fn set(&mut self, session: &Value, what: &str, value: &str, why: String) {
        let id = &self.session;
        let request = match offers(session, what) {
            Offers::Nothing => return,
            Offers::Option { current, .. } | Offers::Old { current, .. } if current == value => return,
            Offers::Option { id: option, .. } => {
                ("session/set_config_option", json!({"sessionId": id, "configId": option, "value": value}))
            }
            Offers::Old { .. } if what == "mode" => ("session/set_mode", json!({"sessionId": id, "modeId": value})),
            Offers::Old { .. } => ("session/set_model", json!({"sessionId": id, "modelId": value})),
        };
        self.ask(request.0, request.1, Asked::Setting(why));
    }

    fn check_ready(&mut self) {
        // Refused in the meantime, or still something to answer.
        if self.is_ready || self.child.is_none() || !self.asked.is_empty() {
            return;
        }
        self.limit = None;
        self.is_ready = true;
        for message in &mut self.next {
            message.text = self.briefing.words(&message.text);
        }
        self.think(Thought::Ready);
        self.tell_next();
    }

    fn told(&mut self, method: &str, params: &Value) {
        match method {
            "session/update" if params["sessionId"].as_str() == self.session.as_deref() => {
                self.count(&params["update"]);
                // What still comes from an answer that was interrupted is not for the person.
                if self.is_wanted() {
                    self.follow(&params["update"]);
                }
            }
            "$/cancel_request" => {
                let id = name(&params["requestId"]);
                self.waiting.retain(|question| name(&question.request) != id);
                if let Some(question) = self.questions.remove(&id) {
                    self.reply(question.request, cancelled());
                    self.think(Thought::AskedNoMore(id));
                }
            }
            _ => {}
        }
    }

    /// After each request Antigravity says what the whole answer has taken until now, also when nobody wants that answer any more.
    fn count(&mut self, update: &Value) {
        let all = &update["_meta"]["antigravity"]["turnUsage"];
        if update["sessionUpdate"] == "usage_update" && all.is_object() {
            self.spent.asked();
            self.spent.has_taken(tokens(all));
            self.spent.is_back(update["used"].as_u64());
            self.tells_requests = true;
            if self.works_for_them() {
                self.brake.step();
            }
        }
    }

    /// What it does now is what they have asked for, and no note.
    fn works_for_them(&self) -> bool {
        self.is_wanted() && self.prompt.as_ref().is_some_and(|prompt| !prompt.is_note)
    }

    /// What comes now is for the person.
    fn is_wanted(&self) -> bool {
        self.prompt.as_ref().is_some_and(|prompt| prompt.fate == Fate::Wanted)
    }

    fn follow(&mut self, update: &Value) {
        match text(&update["sessionUpdate"]) {
            "agent_thought_chunk" => {
                if self.is_wanted() && !self.is_settled {
                    if std::mem::take(&mut self.shows_step) {
                        self.think(Thought::Doing(THINKING.into()));
                    }
                    self.thought += text(&update["content"]["text"]);
                    let thinks = words::thought(&self.thought);
                    if self.thinks != thinks {
                        self.thinks.clone_from(&thinks);
                        self.think(Thought::Doing(thinks));
                    }
                }
            }
            "agent_message_chunk" => {
                (self.shows_step, self.has_answered) = (false, true);
                (self.instructions, self.is_new) = (None, false);
                let Some(words) = update["content"]["text"].as_str().filter(|words| !words.is_empty()) else { return };
                let words = self.hands.hear(words);
                self.do_steps();
                if !words.is_empty() {
                    self.says(&words, update["messageId"].as_str());
                }
            }
            "tool_call" | "tool_call_update" => {
                self.has_answered = true;
                (self.instructions, self.is_new) = (None, false);
                if let Some((_, is_apart)) = &mut self.speaking {
                    *is_apart = true;
                }
                if update["sessionUpdate"] == "tool_call" {
                    self.hands.something_follows();
                    self.do_steps();
                }
                self.follow_call(update);
            }
            "usage_update" => {
                if let Some(now) = update["used"].as_u64().filter(|now| *now > 0) {
                    self.length = Some((self.length.map_or(now, |(first, _)| first), now));
                    self.prepare();
                }
            }
            _ => {}
        }
    }

    /// The person hears this. `message`: in which of its messages it stands.
    fn says(&mut self, words: &str, message: Option<&str>) {
        let words = &(std::mem::take(&mut self.muttered) + words);
        if self.is_settled && NOTHING.starts_with(words.trim()) {
            self.muttered.clone_from(words);
            return;
        }
        self.is_settled = false;
        let message = message.map(str::to_owned);
        let is_for_them = self.works_for_them();
        if self.speaking.as_ref().is_some_and(|(last, is_apart)| *is_apart || *last != message) {
            self.think(Thought::Saying(" ".into()));
            if is_for_them {
                self.past.say(" ");
            }
        }
        self.speaking = Some((message, false));
        if is_for_them {
            self.past.say(words);
        }
        self.think(Thought::Saying(words.clone()));
    }

    /// The person hears at once that it is done, and not only when the AI has seen it and said so, which takes it seconds.
    fn settle(&mut self, call: &Value) {
        if self.eyeline(call) != Some("act") || call["status"] != "completed" {
            return;
        }
        let closings = self.rest.closings(input(call));
        // Antigravity makes one text of all parts of an answer.
        let mut lines = list(&call["content"]).iter().flat_map(|part| text(&part["content"]["text"]).lines());
        let Some(words) = lines.find_map(|line| words::told(line, &closings)) else { return };
        if self.speaking.take().is_some() {
            self.think(Thought::Saying(" ".into()));
        }
        self.past.say(&format!("{words} "));
        self.think(Thought::Saying(words));
        self.speaking = Some((None, true));
        // Another call of the same step can still be at work.
        if self.calls.values().all(|other| other.is_over || self.only_looks(&other.about)) {
            self.is_settled = true;
            self.sight.has_missed();
            self.think(Thought::Settled);
        }
    }

    /// For the next conversation: what it has done, and what came of it.
    fn remember(&mut self, call: &Value) {
        let input = input(call);
        match (self.eyeline(call), kind(call)) {
            (Some(tool), _) => self.past.did(tool, input),
            (None, "execute") => {
                let command = ["CommandLine", "command"].into_iter().find_map(|name| input[name].as_str());
                self.past.did("Bash", &json!({"command": command}));
            }
            (None, "edit") => self.past.did("Write", &json!({"file_path": paths(call).first()})),
            _ => return,
        }
        if call["status"] == "failed" {
            self.past.failed();
        }
        for part in list(&call["content"]) {
            self.past.read(text(&part["content"]["text"]));
        }
    }

    /// Adds what is new about a call, and says it when it changes what the person reads. Its name comes back.
    fn follow_call(&mut self, update: &Value) -> String {
        let id = text(&update["toolCallId"]).to_owned();
        let is_new = !self.calls.contains_key(&id);
        if is_new && self.calls.values().any(|call| call.is_over && call.step == self.step) {
            self.step += 1;
        }
        let call = self.calls.entry(id.clone()).or_insert_with(|| Call {
            about: json!({}),
            has_asked: false,
            doing: String::new(),
            is_over: false,
            step: self.step,
        });
        for (name, value) in update.as_object().into_iter().flatten().filter(|(_, value)| !value.is_null()) {
            call.about[name] = value.clone();
        }
        let is_over = matches!(text(&call.about["status"]), "completed" | "failed");
        let has_ended = is_over && !std::mem::replace(&mut call.is_over, is_over);
        if has_ended && self.works_for_them() {
            let about = self.calls[&id].about.clone();
            self.spent.adds(list(&about["content"]).iter().map(|part| text(&part["content"]["text"]).len()).sum(), 0);
            self.remember(&about);
            self.settle(&about);
        }
        if is_new && self.is_settled {
            self.is_settled = self.only_looks(&self.calls[&id].about);
            if !self.is_settled {
                self.muttered.clear();
            }
        }
        let call = &self.calls[&id];
        let doing = self.doing(&call.about);
        if call.about["status"] == "completed" && !call.has_asked {
            let has_to_ask = self.agent.asks_by_rules && !self.briefing.works_alone;
            if has_to_ask && self.breaks_rules(&call.about) {
                self.stop_for(&question_about(&call.about));
                return id;
            }
            self.acts_unasked |= self.touches(&call.about);
        }
        // Whichever tool it was: not every program says what the AI gave it.
        if call.about["status"] == "completed" && self.watches.collect() {
            self.think(Thought::Background(self.watches.tasks().collect()));
        }
        let call = &self.calls[&id];
        // It is over for them, so what it looks at now is not for them to read.
        if call.doing != doing && !self.is_settled {
            self.think(Thought::Doing(doing.clone()));
            self.shows_step = true;
            self.thinks_anew();
            if let Some(call) = self.calls.get_mut(&id) {
                call.doing = doing;
            }
        }
        // Something slow can go on for as long as it likes, or nobody is told that it is over.
        let goes_on = |call: &Call| !call.is_over && call.step == self.step;
        if has_ended && !self.calls.values().any(goes_on) {
            // Nobody is asked after the steps that it has written as lines.
            let asks = !hands::is_line(&id);
            if asks {
                self.spent.goes_out();
            }
            // After each step it asks its AI, also when it does not say so.
            if asks && !self.tells_requests && self.works_for_them() {
                self.brake.step();
            }
            // Whoever is speaking says what comes next by themselves.
            if self.works_for_them() && !self.is_holding && self.brake.is_due(self.is_settled) {
                self.stop_and_ask();
            } else if !self.is_settled && std::mem::take(&mut self.shows_step) {
                // Not every AI sends its thoughts, and then the last step stood there for as long as it thought.
                self.think(Thought::Doing(THINKING.into()));
            }
        }
        id
    }

    fn thinks_anew(&mut self) {
        self.thought.clear();
        self.thinks.clear();
    }

    /// This one order takes too many steps. They are asked whether it shall go on, and the AI hears of that with their answer.
    fn stop_and_ask(&mut self) {
        self.withdraw(Fate::Stopped);
        (self.is_settled, self.shows_step) = (false, false);
        self.muttered.clear();
        if self.speaking.take().is_some() {
            self.past.say(" ");
            self.think(Thought::Saying(" ".into()));
        }
        let question = self.brake.question();
        self.past.say(&question);
        self.past.ended();
        self.think(Thought::Saying(question));
        self.think(Thought::Done);
    }

    fn permission(&mut self, params: &Value, request: Value) {
        if self.is_wanted() && self.hands.is_busy() {
            // It goes by what it has written before that.
            return self.behind.push((params.clone(), request));
        }
        let options = list(&params["options"]);
        let option =
            |kinds: [&str; 2]| kinds.iter().find_map(|kind| options.iter().find(|option| option["kind"] == *kind));
        let yes = option(["allow_once", "allow_always"]);
        // From an answer that was interrupted: it wants to do what nobody has said.
        let act = self.act_of(&params["toolCall"]);
        let (true, Some(yes)) = (self.is_wanted(), yes) else {
            // It has written it while they began to speak.
            if self.prompt.as_ref().is_some_and(|prompt| prompt.is_broken_off) {
                self.rest.keep(act.map(|act| self.past.named(&act)).as_slice());
            }
            return self.reply(request, cancelled());
        };
        let is_for_good = yes["kind"] == "allow_always";
        let question = Question {
            request,
            yes: selected(yes),
            no: option(["reject_once", "reject_always"]).map_or_else(cancelled, selected),
            act,
        };

        let id = self.follow_call(&params["toolCall"]);
        if let Some(call) = self.calls.get_mut(&id) {
            call.has_asked = true;
        }
        let Some(call) = self.calls.get(&id) else { return };
        let (is_note, is_harmless) = (self.is_note(&call.about), self.is_harmless(&call.about));
        let what = question_about(&call.about);
        match (self.eyeline(&call.about), text(&call.about["kind"])) {
            (Some("act"), _) => {
                self.asks_first = true;
                // It will not ask a second time.
                self.acts_unasked |= is_for_good;
                self.go_on(question);
            }
            (Some(_), _) => self.reply(question.request, question.yes),
            // A yes would be the first of its answers.
            _ if call.about["name"] == QUIZ => self.reply(question.request, question.no),
            _ if is_harmless => self.reply(question.request, question.yes),
            (_, "read") if is_note => self.reply(question.request, question.yes),
            (_, "edit") if is_note => self.go_on(question),
            _ if self.briefing.works_alone => self.go_on(question),
            _ => {
                let more = if is_for_good { "\nThis yes counts for the whole conversation." } else { "" };
                let id = name(&question.request);
                self.questions.insert(id.clone(), question);
                self.think(Thought::Asks { id, what: what + more });
            }
        }
    }

    /// An answer is over, and nothing of it is left.
    fn close(&mut self, well: bool, has_failed: bool) -> Option<Prompt> {
        let prompt = self.prompt.take()?;
        if !well {
            self.hands.stop();
        }
        self.is_over = false;
        for (_, request) in std::mem::take(&mut self.behind) {
            self.reply(request, cancelled());
        }
        self.spent.over(!well && !has_failed);
        self.tell_share();
        self.limit = None;
        self.is_settled = false;
        self.muttered.clear();
        self.take_model();
        self.ask_limits();
        self.count_steps();
        self.calls.clear();
        self.waiting.clear();
        for (id, _) in std::mem::take(&mut self.questions) {
            self.think(Thought::AskedNoMore(id));
        }
        Some(prompt)
    }

    fn finish(&mut self, well: bool, problem: Option<String>) {
        let Some(prompt) = self.close(well, problem.is_some()) else { return };
        if prompt.fate == Fate::Replaced {
            return self.tell_next();
        }
        let is_all = self.ready.is_empty() && self.watches.tasks().next().is_none();
        self.briefing.ended(well && prompt.fate == Fate::Wanted, is_all);
        if prompt.fate == Fate::Stopped {
            return self.tell_next();
        }
        if let Some(problem) = problem {
            if !prompt.is_note {
                self.past.unanswered();
            }
            return self.think(Thought::Failed(problem));
        }
        (self.instructions, self.is_new) = (None, false);
        self.is_in_the_middle &= prompt.is_note;
        self.first.clear();
        self.think(Thought::Done);
        if well {
            if !prompt.is_note {
                self.past.ended();
                // Not every one says how often it asks its AI.
                self.brake.told();
            }
            self.prepare();
        }
        // Whoever was asked something is about to answer.
        let is_time = self.briefing.wants_note() && !self.is_asking();
        self.briefing.rests = is_time.then(|| Instant::now() + QUIET);
        self.tell_next();
    }

    /// Of all that it has done since the last time.
    fn count_steps(&mut self) {
        let steps = self.calls.values().map(|call| self.steps(&call.about)).sum();
        self.briefing.did(steps);
        self.calls.retain(|_, call| !call.is_over);
    }

    fn stop_task(&mut self, id: &str) -> Option<String> {
        let name = self.watches.end(id)?;
        self.think(Thought::Background(self.watches.tasks().collect()));
        Some(name)
    }

    // What it does

    /// Which of Eyeline's tools this is. Only by what the program itself has put there: what the AI writes, such as a title,
    /// could claim anything.
    fn eyeline<'a>(&self, call: &'a Value) -> Option<&'a str> {
        // Another program could be called "eyeline_too", and then the names of its tools would begin like those of ours.
        let is_ours = |tool: &&str| TOOLS.contains(tool);
        let (gemini, goose) = (&call["_meta"]["gemini-cli"]["mcp"], &call["_meta"]["goose"]["toolCall"]);
        if gemini["server_name"] == "eyeline" {
            return gemini["tool_name"].as_str();
        }
        if goose["extensionName"] == "eyeline" {
            return goose["toolName"].as_str().map(|name| name.strip_prefix("eyeline__").unwrap_or(name));
        }
        if call["name"] == PROXY && call["rawInput"]["ServerName"] == "eyeline" {
            return call["rawInput"]["ToolName"].as_str().filter(is_ours);
        }
        let title = self.agent.names_in_titles.then_some(&call["title"]);
        let names = [&call["name"], &call["_meta"]["toolName"]].into_iter().chain(title);
        let prefixes = ["mcp__eyeline__", "mcp_eyeline_", "eyeline__", "eyeline_"];
        let tool = |name: &'a str| prefixes.iter().find_map(|prefix| name.strip_prefix(prefix));
        names.filter_map(Value::as_str).filter_map(tool).find(is_ours)
    }

    /// What `act` is given in this call. Not every program says that again when it asks.
    fn act_of(&self, call: &Value) -> Option<Value> {
        let known = self.calls.get(text(&call["toolCallId"])).map(|known| &known.about);
        let act = |call: &Value| {
            let input = input(call);
            (self.eyeline(call) == Some("act") && input.is_object()).then(|| input.clone())
        };
        act(call).or_else(|| act(known?))
    }

    /// Of Antigravity's own tools, those that neither touch nor show anything of the person's.
    fn is_harmless(&self, call: &Value) -> bool {
        if !self.agent.asks_by_rules {
            return false;
        }
        // It keeps what Eyeline's tools can do in files, and the pictures that they give it in this conversation, and reads there.
        let tools = agents::google_folder(&system::home()).join("antigravity-cli/mcp/eyeline");
        let paths = paths(call);
        let is_about_tools = !paths.is_empty() && paths.iter().all(|path| Path::new(path).parent() == Some(&tools));
        call["name"] == "search_web" || call["kind"] == "read" && is_about_tools || self.is_picture(call)
    }

    /// One that Eyeline has given it in this conversation. Antigravity puts them into files, and the AI has to open them there.
    fn is_picture(&self, call: &Value) -> bool {
        let Some(id) = self.session.as_ref().filter(|_| self.agent.asks_by_rules) else { return false };
        let its = agents::google_folder(&system::home()).join("antigravity-cli/brain").join(id);
        let steps = its.join(".system_generated/steps");
        let is_one = |path: &&str| {
            let path = Path::new(path);
            let is_named = path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("media_"));
            is_named && path.parent().and_then(Path::parent) == Some(&steps)
        };
        let paths = paths(call);
        call["kind"] == "read" && !paths.is_empty() && paths.iter().all(is_one)
    }

    /// To see whether all is well. To search the web is work.
    fn only_looks(&self, call: &Value) -> bool {
        self.eyeline(call).is_some_and(|tool| LOOKS.contains(&tool))
            || self.is_harmless(call) && call["name"] != "search_web"
    }

    /// Whether it has done, without a question, what it must never do without one.
    fn breaks_rules(&self, call: &Value) -> bool {
        let can_do_harm = matches!(text(&call["kind"]), "read" | "edit" | "delete" | "move" | "execute")
            || text(&call["name"]).starts_with("mcp_");
        can_do_harm && self.eyeline(call).is_none() && !self.is_harmless(call) && !self.is_note(call)
    }

    fn stop_for(&mut self, what: &str) {
        let name = &self.agent.name;
        self.fail(format!(
            "{name} has done something without asking you first, so Eyeline has stopped it. Update {name}, then try again. \
             It was: {what}"
        ));
    }

    /// Whether it only reads or changes notes.
    fn is_note(&self, call: &Value) -> bool {
        let paths = paths(call);
        !paths.is_empty() && paths.iter().all(|path| self.briefing.memory.holds(path))
    }

    /// Whether this can change something.
    fn touches(&self, call: &Value) -> bool {
        match self.eyeline(call) {
            Some(tool) => tool == "act",
            None => !matches!(text(&call["kind"]), "read" | "search" | "think" | "fetch") && !self.is_note(call),
        }
    }

    fn steps(&self, call: &Value) -> usize {
        match (self.eyeline(call), text(&call["kind"])) {
            (Some("act"), _) => words::count(input(call)),
            (None, "edit" | "delete" | "move" | "execute") if !self.is_note(call) => 1,
            _ => 0,
        }
    }

    fn doing(&self, call: &Value) -> String {
        if let Some(tool) = self.eyeline(call) {
            return words::with_summary(words::eyeline(tool, input(call)), input(call));
        }
        match kind(call) {
            "read" if self.is_note(call) => "Reading its notes",
            "read" if self.is_picture(call) => "Looking at the screen",
            "edit" if self.is_note(call) => "Making a note",
            "read" => "Reading a file",
            "edit" => "Writing a file",
            "delete" => "Deleting a file",
            "move" => "Moving a file",
            "search" => "Searching",
            "execute" => "Running a command",
            "think" => "Thinking",
            "fetch" => "Reading a web page",
            _ => "Working",
        }
        .into()
    }

    fn fail(&mut self, reason: String) {
        self.end_with(Thought::Failed(reason));
    }

    /// For what needs a new start.
    fn end_with(&mut self, why: Thought) {
        self.child = None;
        self.spent.is_cut_off();
        self.asked.clear();
        self.session = None;
        self.is_ready = false;
        self.limit = None;
        self.instructions = None;
        self.settings.clear();
        self.sets_until = None;
        self.first.clear();
        self.briefing.rests = None;
        if self.works_for_them() {
            self.past.unanswered();
        }
        self.forget_conversation();
        self.rest.forget();
        self.prompt = None;
        self.hands.stop();
        self.hands.forget();
        self.is_over = false;
        self.behind.clear();
        self.next.clear();
        self.ready.clear();
        self.watches.clear();
        self.calls.clear();
        self.speaking = None;
        self.asks_first = false;
        self.acts_unasked = false;
        self.is_settled = false;
        self.muttered.clear();
        (self.is_holding, self.lets_harmless) = (false, false);
        self.waiting.clear();
        for (id, _) in std::mem::take(&mut self.questions) {
            self.think(Thought::AskedNoMore(id));
        }
        self.think(why);
    }

    fn think(&self, thought: Thought) {
        (self.tell)(thought);
    }
}

impl Drop for Acp {
    fn drop(&mut self) {
        self.child = None;
        if let Some(kept) = &self.kept {
            kept.tidy(&[]);
            // Tests have no home of their own.
            if !cfg!(test) {
                agents::forget_google_talks(&system::home());
            }
        }
    }
}

impl Adapter for Acp {
    fn order(&mut self, order: Order) {
        match order {
            Order::Start => self.start(),
            Order::Tell { text, picture } => self.tell(text, picture),
            Order::Answer { id, allow } => self.answer(&id, allow),
            Order::Interrupt => self.interrupt(),
            Order::Forget => self.rest.is_old(),
            Order::StopTask(id) => drop(self.stop_task(&id)),
            Order::Hold => self.hold(),
            Order::Wait => (self.is_holding, self.lets_harmless) = (self.is_holding || self.is_ready, false),
            Order::Release => self.release(),
            Order::Harmless(on) => {
                self.lets_harmless = on && self.is_holding;
                self.let_harmless();
            }
            Order::WorksAlone(alone) => self.briefing.works_alone = alone,
            Order::SignIn => self.sign_in(),
            Order::CancelSignIn => self.login.close(),
            Order::SavesUsage(saves) => {
                self.saves = self.agent.small.is_some() && saves;
                self.take_model();
            }
        }
    }

    fn hear(&mut self, said: Value) {
        match (said["method"].as_str(), said.get("id")) {
            (Some("session/request_permission"), Some(request)) => self.permission(&said["params"], request.clone()),
            (Some(_), Some(request)) => {
                let error = json!({"code": -32601, "message": "Method not found"});
                self.send(json!({"jsonrpc": "2.0", "id": request, "error": error}));
            }
            (Some(method), None) => self.told(method, &said["params"]),
            (None, Some(id)) => {
                let Some(asked) = id.as_u64().and_then(|id| self.asked.remove(&id)) else { return };
                match said.get("error") {
                    Some(error) => self.refused(asked, error),
                    None => self.answered(asked, &said["result"]),
                }
            }
            (None, None) => {}
        }
    }

    fn ready(&mut self, id: &str, said: &str) {
        if let Some(name) = self.stop_task(id) {
            self.ready.push(watch::news(&name, said));
            self.tell_next();
        }
    }

    fn signed_in(&mut self, is_in: bool) {
        self.login.close();
        self.think(Thought::SignedIn(is_in));
    }

    fn turned_away(&mut self, why: &str) {
        self.login.close();
        let (name, more) = (&self.agent.name, self.agent.not_let_in);
        // Below that Gemini explains which variables a company has to set.
        let why = why.split("\n\n").next().unwrap_or_default();
        self.think(Thought::Failed(format!("{name} says: {why}\n{more}").trim_end().into()));
    }

    fn acted(&mut self, said: Option<Value>) {
        if let Some(came) = self.hands.acted(said.as_ref()) {
            self.follow_call(&hands::result(&came));
        }
        self.past.read(&self.hands.list());
        self.do_steps();
    }

    fn planned(&mut self, plan: Option<Vec<Window>>) {
        self.asks_limits = None;
        if let Some(plan) = plan.filter(|plan| *plan != self.plan) {
            self.plan.clone_from(&plan);
            self.think(Thought::Plan(plan));
        }
    }

    fn ended(&mut self) {
        // An older one ends at once when it is started with an agent.
        let has_said_nothing = self.asked.values().any(|asked| matches!(asked, Asked::Initialize));
        if self.agent.asks_by_rules && !self.is_plain && has_said_nothing {
            self.asked.clear();
            return self.start_plain();
        }
        let name = &self.agent.name;
        self.fail(format!("{name} has stopped by itself. Try again. If it stops again, start it yourself to see why."));
    }

    fn limit(&self) -> Option<Instant> {
        self.limit.into_iter().chain(self.sets_until).min()
    }

    fn rests(&self) -> Option<Instant> {
        self.briefing.rests
    }

    fn quiet(&mut self) {
        let note = self.briefing.note();
        if self.prompt.is_none() {
            self.send_prompt(vec![said(note)], true);
        }
    }

    fn late(&mut self) {
        if self.sets_until.is_some_and(|until| until <= Instant::now()) {
            // It does not say that it has set them. Nobody waits longer for that: what is left goes out unasked, and then the message.
            while self.sets_until.is_some() {
                self.set_next();
            }
            return;
        }
        let name = &self.agent.name;
        self.fail(format!("{name} does not answer. Try again."));
    }
}

/// What a client says first.
pub(crate) fn hello() -> Value {
    let client = json!({"name": "eyeline", "title": "Eyeline", "version": env!("CARGO_PKG_VERSION")});
    json!({"protocolVersion": 1, "clientCapabilities": {}, "clientInfo": client})
}

/// How a session offers a choice between models or modes, with each one's id and name.
pub(crate) enum Offers {
    Nothing,
    Option {
        id: String,
        current: String,
        all: Vec<(String, String)>,
    },
    /// Before there were options.
    Old {
        current: String,
        all: Vec<(String, String)>,
    },
}

/// `what` is "model" or "mode".
pub(crate) fn offers(session: &Value, what: &str) -> Offers {
    let pair = |id: &Value, name: &Value| Some((id.as_str()?.to_owned(), name.as_str().or(id.as_str())?.to_owned()));
    let option =
        list(&session["configOptions"]).iter().find(|option| option["category"] == what && option["type"] == "select");
    if let Some(option) = option {
        // They can also be in groups.
        let all = list(&option["options"]).iter().flat_map(|one| match one["options"].as_array() {
            Some(group) => group.iter().collect(),
            None => vec![one],
        });
        return Offers::Option {
            id: text(&option["id"]).into(),
            current: text(&option["currentValue"]).into(),
            all: all.filter_map(|one| pair(&one["value"], &one["name"])).collect(),
        };
    }
    let (state, current, all, id) = match what {
        "mode" => (&session["modes"], "currentModeId", "availableModes", "id"),
        _ => (&session["models"], "currentModelId", "availableModels", "modelId"),
    };
    if !state.is_object() {
        return Offers::Nothing;
    }
    let all = list(&state[all]).iter().filter_map(|one| pair(&one[id], &one["name"])).collect();
    Offers::Old { current: text(&state[current]).into(), all }
}

/// By the protocol's own number, or because the service itself does not know them any more: the number of HTTP for that, or
/// the word of OAuth, which Gemini passes on.
fn is_signed_out(error: &Value) -> bool {
    error["code"] == -32000 || error["code"] == 401 || text(&error["message"]).contains("invalid_grant")
}

pub(crate) fn reason(error: &Value) -> String {
    let (message, data) = (text(&error["message"]), &error["data"]);
    let more = [data, &data["message"], &data["details"]].into_iter().find_map(Value::as_str);
    more.map_or_else(|| message.into(), |more| format!("{message}: {more}"))
}

/// For a program that has no other place for them.
fn as_message(instructions: &str) -> String {
    format!("{instructions}\n\nWhat follows is the user's first message.")
}

fn said(words: &str) -> Value {
    json!({"type": "text", "text": words})
}

/// Thinking is a part of what it has written.
fn tokens(usage: &Value) -> Tokens {
    let of = |name: &str| usage[name].as_u64();
    Tokens { new: of("inputTokens"), cached: of("cachedReadTokens"), written: of("outputTokens") }
}

/// How the person's answer names a request.
fn name(request: &Value) -> String {
    request.as_str().map_or_else(|| request.to_string(), Into::into)
}

fn selected(option: &Value) -> Value {
    json!({"outcome": {"outcome": "selected", "optionId": option["optionId"]}})
}

fn cancelled() -> Value {
    json!({"outcome": {"outcome": "cancelled"}})
}

/// What is behind the proxy is a tool, though Antigravity calls it a command.
fn kind(call: &Value) -> &str {
    if call["name"] == PROXY { "other" } else { text(&call["kind"]) }
}

/// What a tool of Eyeline's is given.
fn input(call: &Value) -> &Value {
    if call["name"] == PROXY { &call["rawInput"]["Arguments"] } else { &call["rawInput"] }
}

/// Every file that a call says it is about.
fn paths(call: &Value) -> Vec<&str> {
    let changed = list(&call["content"]).iter().map(|part| &part["path"]);
    let places = list(&call["locations"]).iter().map(|place| &place["path"]);
    let input = ["file_path", "filePath", "absolute_path", "path", "Path"].map(|name| &call["rawInput"][name]);
    changed.chain(places).chain(input).filter_map(Value::as_str).collect()
}

/// All that a yes would allow, for the person to read.
fn question_about(call: &Value) -> String {
    let (input, title) = (&call["rawInput"], text(&call["title"]));
    let command = match &input["command"] {
        Value::Array(words) => words.iter().map(text).collect::<Vec<_>>().join(" "),
        command => command.as_str().unwrap_or(text(&input["CommandLine"])).into(),
    };
    let changes: Vec<_> = list(&call["content"]).iter().filter(|part| part["type"] == "diff").map(change).collect();
    match kind(call) {
        "execute" if !command.is_empty() => {
            let purpose = [&input["description"], &input["toolSummary"]].into_iter().find_map(Value::as_str);
            let purpose = purpose.map(|why| format!(" ({why})")).unwrap_or_default();
            format!("Run a command{purpose}: {command}")
        }
        "edit" | "delete" | "move" if !changes.is_empty() => changes.join("\n"),
        "fetch" if input["url"].is_string() => format!("Open the web page {}", text(&input["url"])),
        "read" if !paths(call).is_empty() => {
            let mut files: Vec<_> = paths(call).into_iter().map(words::file).collect();
            files.dedup();
            format!("Read the file {}", files.join(", "))
        }
        kind => {
            let what = if kind == "execute" { "Run a command" } else { "Use a tool" };
            let mut details: Vec<_> = paths(call).into_iter().map(words::file).collect();
            details.dedup();
            details.extend(
                list(&call["content"]).iter().filter_map(|part| part["content"]["text"].as_str()).map(shortened),
            );
            if input.as_object().is_some_and(|input| !input.is_empty()) {
                details.push(shortened(&input.to_string()));
            }
            details.insert(0, format!("{what}: {title}"));
            details.join("\n")
        }
    }
}

fn change(diff: &Value) -> String {
    let (file, old, new) = (words::file(text(&diff["path"])), text(&diff["oldText"]), text(&diff["newText"]));
    if old.is_empty() {
        return format!("Write the file {file}:\n{}", shortened(new));
    }
    if new.is_empty() {
        return format!("Empty or delete the file {file}");
    }
    let (old, new) = different(old, new);
    format!("Change the file {file}. Replace:\n{}\nwith:\n{}", shortened(old), shortened(new))
}

/// Without the lines at the beginning and the end that stay the same. Some programs send the whole file twice, and nobody
/// would find the change in there.
fn different<'a>(old: &'a str, new: &'a str) -> (&'a str, &'a str) {
    let same = |a: &mut dyn Iterator<Item = &'a str>, b: &mut dyn Iterator<Item = &'a str>| {
        a.zip(b).take_while(|(a, b)| a == b).map(|(line, _)| line.len()).sum::<usize>()
    };
    let start = same(&mut old.split_inclusive('\n'), &mut new.split_inclusive('\n'));
    let (old, new) = (&old[start..], &new[start..]);
    let end = same(&mut old.split_inclusive('\n').rev(), &mut new.split_inclusive('\n').rev());
    (old[..old.len() - end].trim_end_matches('\n'), new[..new.len() - end].trim_end_matches('\n'))
}

#[cfg(all(test, unix))]
mod tests;
