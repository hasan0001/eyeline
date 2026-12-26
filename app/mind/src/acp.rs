//! Every other AI program, over the Agent Client Protocol: https://agentclientprotocol.com

use crate::Setup;
use crate::accounts;
use crate::agents::{self, Agent, Talks};
use crate::briefing::{Briefing, Hands, QUIET};
use crate::child::{Child, Ends, Once};
use crate::find::{Places, Program};
use crate::kept::Kept;
use crate::login::Login;
use crate::memory::Memory;
use crate::past::Past;
use crate::running::{Adapter, Event};
use crate::system::{self, System};
use crate::watch::{self, Watches};
use crate::words::{self, list, shortened, text};
use parts::{Order, Tell, Thought, Window};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

/// Some look for updates first, or start a server.
const START: Duration = Duration::from_secs(60);
/// After that, one that does not stop is ended.
const STOP: Duration = Duration::from_secs(10);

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
}

/// What becomes of an answer.
#[derive(Clone, Copy, PartialEq)]
enum Fate {
    Wanted,
    /// The person has said something else, and the work goes on after that.
    Replaced,
    /// The person has stopped it.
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
}

struct Question {
    request: Value,
    yes: Value,
    no: Value,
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

    past: Past,
    /// How long the conversation was with its first message, and how long it is now, in tokens.
    length: Option<(u64, u64)>,
    /// With what a conversation is opened.
    opens: Value,
    /// It was asked for a new one, and what came. The next message goes there.
    prepares: bool,
    spare: Option<Value>,
    /// The conversation is new, and the next message has to tell what was before.
    is_new: bool,

    /// Who talks: as the person has chosen it, and now.
    chosen: Talks,
    talks: Talks,
    /// The small model does the talk.
    saves: bool,
    /// It is being asked how much of the plan is used, and when it was the last time.
    asks_limits: Option<Once>,
    limits_at: Option<Instant>,
    plan: Vec<Window>,

    prompt: Option<Prompt>,
    /// Said, and not yet told to it.
    next: Vec<Message>,
    watches: Watches,
    /// What came of those that are over. It hears that when it has finished its answer.
    ready: Vec<String>,
    calls: HashMap<String, Call>,
    questions: HashMap<String, Question>,
    /// Which message it is speaking, and whether something has separated it from what is said next.
    speaking: Option<(Option<String>, bool)>,

    /// It has asked before it used the mouse and keyboard, so they can wait for the end of a sentence.
    asks_first: bool,
    /// It has done something without asking, so they cannot.
    acts_unasked: bool,
    /// The person may not have finished their sentence. The yes to what would touch the world waits in `waiting`.
    is_holding: bool,
    waiting: Vec<Question>,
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
        Acp {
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
            briefing: Briefing::new(Memory::new(setup.memory.clone())),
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
            past: Past::default(),
            length: None,
            opens: Value::Null,
            prepares: false,
            spare: None,
            is_new: false,
            chosen: Talks::default(),
            talks: Talks::default(),
            saves: false,
            asks_limits: None,
            limits_at: None,
            plan: Vec::new(),
            prompt: None,
            next: Vec::new(),
            watches,
            ready: Vec::new(),
            calls: HashMap::new(),
            questions: HashMap::new(),
            speaking: None,
            asks_first: false,
            acts_unasked: false,
            is_holding: false,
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
            folder = folder.and_then(|()| agents::write_antigravity_rules(&self.setup.folder));
            if !self.is_plain {
                command.arg(agents::ANTIGRAVITY_AS);
            }
        }
        match folder.and_then(|()| Child::start(command, &self.queue)) {
            Ok(child) => self.child = Some(child),
            Err(why) => return self.think(Thought::Failed(format!("{name} could not be started. {why}"))),
        }
        self.limit = Some(Instant::now() + START);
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
        let mut text = if self.is_ready { self.briefing.words(&said) } else { said.clone() };
        text += &self.watches.list();
        if self.withdraw(Fate::Replaced) {
            text = format!("{SPOKE}\n\n{text}");
        }
        self.next.push(Message { said, text, picture });
        self.tell_next();
    }

    /// Tells it all that waits, when it can hear it.
    fn tell_next(&mut self) {
        if !self.is_ready || self.prompt.is_some() || (self.next.is_empty() && self.ready.is_empty()) {
            return;
        }
        let messages = std::mem::take(&mut self.next);
        // Whoever is to go on with something still needs what it has seen.
        if !messages.is_empty() && !messages.iter().any(|message| message.text.starts_with(SPOKE)) {
            self.change_over();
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
        if self.instructions.is_some() && self.agent.asks_by_rules && !self.is_plain {
            self.first = messages;
        }
        self.send_prompt(parts, false);
    }

    fn send_prompt(&mut self, parts: Vec<Value>, is_note: bool) {
        self.prompt = Some(Prompt { fate: Fate::Wanted, is_note });
        self.speaking = None;
        self.ask("session/prompt", json!({"sessionId": self.session, "prompt": parts}), Asked::Prompt);
    }

    fn answer(&mut self, id: &str, allow: bool) {
        if let Some(question) = self.questions.remove(id) {
            self.reply(question.request, if allow { question.yes } else { question.no });
        }
    }

    fn interrupt(&mut self) {
        self.briefing.rests = None;
        self.is_holding = false;
        self.next.clear();
        self.first.clear();
        let is_theirs = self.works_for_them();
        self.withdraw(Fate::Stopped);
        if is_theirs {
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
        let is_note = prompt.is_note;
        if before != Fate::Wanted {
            return false;
        }
        self.send(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": self.session}}));
        self.limit = Some(Instant::now() + STOP);
        for question in std::mem::take(&mut self.waiting) {
            self.reply(question.request, cancelled());
        }
        for (id, question) in std::mem::take(&mut self.questions) {
            self.reply(question.request, cancelled());
            self.think(Thought::AskedNoMore(id));
        }
        !is_note
    }

    fn hold(&mut self) {
        let is_quiet = self.is_ready && self.prompt.is_none();
        // While it saves, nothing goes out before the sentence is over: half a sentence costs as much as a whole one.
        let can_wait = is_quiet && self.asks_first && !self.acts_unasked && !self.saves;
        self.is_holding |= can_wait;
        self.think(Thought::Holds(can_wait));
    }

    fn release(&mut self) {
        self.is_holding = false;
        for question in std::mem::take(&mut self.waiting) {
            self.reply(question.request, question.yes);
        }
    }

    /// For what the person is not asked. It goes on at once, or when they have finished their sentence.
    fn go_on(&mut self, question: Question) {
        if self.is_holding { self.waiting.push(question) } else { self.reply(question.request, question.yes) }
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
            Asked::Setting(_) | Asked::Model => self.check_ready(),
            Asked::Anew => {
                self.begun(reply);
                (self.prepares, self.spare) = (false, Some(reply.clone()));
            }
            Asked::Close => self.tidy(),
            Asked::Prompt if self.is_mute(reply) => self.start_plain(),
            Asked::Prompt => self.finish(text(&reply["stopReason"]) != "cancelled", None),
        }
    }

    /// Antigravity answers nothing, and says that all is well, when the agent that Eyeline has written for it has a tool that it does
    /// not know. Its next version may call one of them something else.
    fn is_mute(&self, reply: &Value) -> bool {
        !self.first.is_empty() && self.instructions.is_some() && self.is_wanted() && reply["usage"].is_null()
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
            Asked::Model => self.check_ready(),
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
        instructions += &format!("\n\nThe user's home folder is {}.", system::home().display());
        if !self.sees {
            instructions += &format!("\n\n{BLIND}");
        }
        instructions
    }

    /// Whether nobody needs any more what was seen in this conversation.
    fn can_leave(&self) -> bool {
        self.prompt.is_none()
            && self.waiting.is_empty()
            && self.questions.is_empty()
            && self.ready.is_empty()
            && self.watches.tasks().next().is_none()
            && !self.past.is_asking()
    }

    /// Asks for a new conversation when this one is long: every step reads all of it again. Nobody waits for it.
    fn prepare(&mut self) {
        let Some(long) = self.agent.long else { return };
        let is_long = self.length.is_some_and(|(first, now)| now.saturating_sub(first) >= long);
        if is_long && !self.prepares && self.spare.is_none() && self.can_leave() {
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
        self.forget_conversation();
    }

    /// The next one knows only the words of it.
    fn forget_conversation(&mut self) {
        (self.length, self.prepares, self.spare) = (None, false, None);
        self.is_new = self.agent.long.is_some() && !self.past.is_empty();
    }

    fn set_up(&mut self, session: &Value) {
        self.choose(session);
        if self.agent.small.is_some() {
            let tier = &session["_meta"]["antigravity"]["tier"];
            self.think(Thought::Account(accounts::of_google(text(&tier["id"]), text(&tier["name"]))));
            self.ask_limits();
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
        if !model.is_empty() && self.agent.model_flag.is_none() {
            let why = format!("{name} does not offer the model {model} any more. Choose another one.");
            self.set(session, "model", &model, why);
        }
        if let Some(mode) = self.agent.asking {
            let why = format!("{name} cannot be made to ask before it does something. Update {name}, then try again.");
            self.set(session, "mode", mode, why);
        }
        if self.agent.small.is_some() {
            let now = |what| match offers(session, what) {
                Offers::Option { current, .. } => current,
                _ => String::new(),
            };
            let current = now("model");
            // What another model thinks nobody knows yet.
            let effort = if model.is_empty() || model == current { now("thought_level") } else { String::new() };
            self.talks = Talks { model: if model.is_empty() { current } else { model }, effort };
            if self.chosen.model.is_empty() {
                self.chosen = Talks { model: self.talks.model.clone(), effort: LITTLE.into() };
            }
            self.take_model();
        }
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
        for (what, value) in model.into_iter().chain([("thought_level", &wanted.effort)]) {
            let set = json!({"sessionId": self.session, "configId": what, "value": value});
            self.ask("session/set_config_option", set, Asked::Model);
        }
        self.talks = wanted;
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
            "agent_message_chunk" => {
                (self.instructions, self.is_new) = (None, false);
                let Some(words) = update["content"]["text"].as_str().filter(|words| !words.is_empty()) else { return };
                let message = update["messageId"].as_str().map(str::to_owned);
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
                self.think(Thought::Saying(words.into()));
            }
            "tool_call" | "tool_call_update" => {
                (self.instructions, self.is_new) = (None, false);
                if let Some((_, is_apart)) = &mut self.speaking {
                    *is_apart = true;
                }
                self.follow_call(update);
            }
            "usage_update" => {
                if let Some(now) = update["used"].as_u64().filter(|now| *now > 0) {
                    self.length = Some((self.length.map_or(now, |(first, _)| first), now));
                }
            }
            _ => {}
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
        let call = self.calls.entry(id.clone()).or_insert_with(|| Call {
            about: json!({}),
            has_asked: false,
            doing: String::new(),
            is_over: false,
        });
        for (name, value) in update.as_object().into_iter().flatten().filter(|(_, value)| !value.is_null()) {
            call.about[name] = value.clone();
        }
        let is_over = matches!(text(&call.about["status"]), "completed" | "failed");
        let has_ended = is_over && !std::mem::replace(&mut call.is_over, is_over);
        if has_ended && self.works_for_them() {
            let about = self.calls[&id].about.clone();
            self.remember(&about);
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
        if call.doing != doing {
            self.think(Thought::Doing(doing.clone()));
            if let Some(call) = self.calls.get_mut(&id) {
                call.doing = doing;
            }
        }
        id
    }

    fn permission(&mut self, params: &Value, request: Value) {
        let options = list(&params["options"]);
        let option =
            |kinds: [&str; 2]| kinds.iter().find_map(|kind| options.iter().find(|option| option["kind"] == *kind));
        let yes = option(["allow_once", "allow_always"]);
        // From an answer that was interrupted: it wants to do what nobody has said.
        let (true, Some(yes)) = (self.is_wanted(), yes) else { return self.reply(request, cancelled()) };
        let is_for_good = yes["kind"] == "allow_always";
        let question = Question {
            request,
            yes: selected(yes),
            no: option(["reject_once", "reject_always"]).map_or_else(cancelled, selected),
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

    fn finish(&mut self, well: bool, problem: Option<String>) {
        let Some(prompt) = self.prompt.take() else { return };
        self.limit = None;
        self.take_model();
        self.ask_limits();
        let steps = self.calls.values().map(|call| self.steps(&call.about)).sum();
        self.briefing.did(steps);
        self.calls.clear();
        self.waiting.clear();
        for (id, _) in std::mem::take(&mut self.questions) {
            self.think(Thought::AskedNoMore(id));
        }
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
        self.first.clear();
        self.think(Thought::Done);
        if well {
            if !prompt.is_note {
                self.past.ended();
            }
            self.prepare();
        }
        self.briefing.rests = self.briefing.wants_note().then(|| Instant::now() + QUIET);
        self.tell_next();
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

    /// Of Antigravity's own tools, those that neither touch nor show anything of the person's.
    fn is_harmless(&self, call: &Value) -> bool {
        if !self.agent.asks_by_rules {
            return false;
        }
        // It keeps what Eyeline's tools can do in files, and the pictures that they give it in this conversation, and reads there.
        let its = system::home().join(".gemini/antigravity-cli");
        let tools = its.join("mcp/eyeline");
        let steps = self.session.as_ref().map(|id| its.join("brain").join(id).join(".system_generated/steps"));
        let is_its = |path: &&str| {
            let path = Path::new(path);
            let is_picture = path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("media_"));
            let step = path.parent().and_then(Path::parent);
            path.parent() == Some(&tools) || is_picture && step.is_some() && step == steps.as_deref()
        };
        let paths = paths(call);
        call["name"] == "search_web" || call["kind"] == "read" && !paths.is_empty() && paths.iter().all(is_its)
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
            return words::eyeline(tool, input(call));
        }
        match kind(call) {
            "read" if self.is_note(call) => "Reading its notes",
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
        self.asked.clear();
        self.session = None;
        self.is_ready = false;
        self.limit = None;
        self.instructions = None;
        self.first.clear();
        self.briefing.rests = None;
        if self.works_for_them() {
            self.past.unanswered();
        }
        self.forget_conversation();
        self.prompt = None;
        self.next.clear();
        self.ready.clear();
        self.watches.clear();
        self.calls.clear();
        self.speaking = None;
        self.asks_first = false;
        self.acts_unasked = false;
        self.is_holding = false;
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
            Order::StopTask(id) => drop(self.stop_task(&id)),
            Order::Hold => self.hold(),
            Order::Wait => self.is_holding |= self.is_ready,
            Order::Release => self.release(),
            Order::WorksAlone(alone) => self.briefing.works_alone = alone,
            Order::SignIn => self.sign_in(),
            Order::CancelSignIn => self.login.close(),
            Order::SavesUsage(saves) => {
                let can = self.agent.small.is_some();
                (self.saves, self.briefing.saves) = (can && saves, can && saves);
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
        self.limit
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
