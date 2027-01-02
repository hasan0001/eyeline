//! The person's own Claude Code, as one long conversation with one `claude` program.
//! The protocol: https://code.claude.com/docs/en/agent-sdk/typescript

use crate::Setup;
use crate::accounts;
use crate::brake::Brake;
use crate::briefing::{self, Briefing, GOES_ON, Hands, QUIET, helper};
use crate::child::Child;
use crate::early::does_no_harm;
use crate::find::{Places, Program};
use crate::hands::{Hands as Doer, Next, Out};
use crate::lines;
use crate::login::{self, Login};
use crate::memory::Memory;
use crate::models::SMALL_CLAUDE;
use crate::past::{LONG, Past};
use crate::rest::{self, Rest};
use crate::running::{Adapter, Event, HEARS_WITHIN, STARTS_WITHIN};
use crate::sight::Sight;
use crate::skills::Skills;
use crate::spent::{Spent, Tokens, both};
use crate::system::{self, System};
use crate::tasks::{self, Work};
use crate::turns::Turns;
use crate::words::{self, NOTHING, list, shortened, text, told};
use parts::{Order, THINKING, Tell, Thought, Window};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// These come to `go_on`. Were they allowed from the start, half a sentence could set them off.
const FREE: [&str; 5] = [ACT, WATCH, "WebSearch", "Agent", "TaskStop"];
const ACT: &str = "mcp__eyeline__act";
const WATCH: &str = "mcp__eyeline__tell_me_when";
/// To an act that was ready when they said something new.
const SPOKE: &str = "Not done: the user has said something first.";
/// These change nothing.
const LOOKS: [&str; 5] =
    ["mcp__eyeline__look", "mcp__eyeline__elements", "mcp__eyeline__watch", "mcp__eyeline__wait_for_change", "Read"];
/// How Eyeline's connector begins to say that an `act` has finished the order. The words follow, as JSON.
/// What is ready this soon needs no message to the AI.
const AT_ONCE: Duration = Duration::from_millis(300);
/// In tokens: what is worth a new beginning after a pause, when all of it would have to be read as new.
const COLD: u64 = 4_000;
/// How long Anthropic keeps what it has read: the instructions, and the conversation itself, which costs less that way.
const KEPT: Duration = Duration::from_secs(55 * 60);
const KEPT_SHORT: Duration = Duration::from_secs(290);

/// Something that the AI, or one of its helpers in the background, wants to do.
struct Wish {
    id: String,
    tool: String,
    input: Value,
    tool_use: String,
    /// The id of the task in the background that wants it.
    agent: Option<String>,
}

impl Wish {
    /// What a helper in the background does has nothing to do with what the person says.
    fn is_act(&self) -> bool {
        self.tool == ACT && self.agent.is_none()
    }
}

struct Closing {
    /// What may have been told when it is done.
    words: Vec<String>,
    /// The person has said nothing else since.
    is_newest: bool,
}

pub(crate) struct Claude {
    queue: Sender<Event>,
    tell: Tell<Thought>,
    setup: Setup,
    places: Places,
    program: Option<Program>,
    /// The person's own settings, for what they forbid it.
    settings: PathBuf,
    login: Login,
    briefing: Briefing,
    child: Option<Child>,
    /// Something was said, and nothing has separated it yet from what is said next.
    mid_sentence: bool,
    /// The person has interrupted it, and it has not finished an answer since.
    has_interrupted: bool,
    /// Until when it has to have said that it has heard these, by the names of the messages and requests.
    limits: HashMap<String, Instant>,
    /// Why the last answer failed, in Claude Code's own word.
    problem: Option<String>,
    turns: Turns,
    /// What the person is to be told when an `act` has finished their order, by the id of the tool. The connector decides whether
    /// it has.
    closings: HashMap<String, Closing>,
    /// They have been told, and the AI has only had a last look since.
    is_settled: bool,
    /// What it writes during that look, for as long as it can still become `NOTHING`.
    muttered: String,
    /// The next message came during that look. What is still to come of the answer before counts for nothing.
    has_gone_on: bool,
    /// The person may not have finished their sentence. What would touch the world waits in `waiting`.
    is_holding: bool,
    /// They are silent and lack no word: what does no harm goes out all the same.
    lets_harmless: bool,
    waiting: Vec<Wish>,
    /// What goes on in the background.
    works: Vec<Work>,
    /// In words, what Eyeline watches for the AI until it is ready, by the id of the tool.
    watches: HashMap<String, String>,
    /// The one of them that still keeps the AI waiting, and until when it may.
    in_the_way: Option<(String, Instant)>,
    /// One of them is ready, and the AI has not gone on by itself since.
    is_ready: bool,
    messages: u64,
    past: Past,
    rest: Rest,
    sight: Sight,
    spent: Spent,
    /// The message that asks for a note.
    note: Option<String>,
    brake: Brake,
    /// What it does in this step and has no result of yet, by the id of the tool.
    steps: HashSet<String>,
    /// They read what a step does that may be over by now.
    shows_step: bool,
    /// What it has told of the thought that it is at, and what they read of that.
    thought: String,
    thinks: String,
    /// How long the conversation was with its first message, and how long it is now, in tokens.
    length: Option<(u64, u64)>,
    /// The message that makes Claude Code begin anew, and whether it is at it.
    anew: Option<(String, bool)>,
    /// It has begun anew, and the next message has to tell it what was before.
    is_new: bool,
    /// The person has said stop, and nothing since. Until they do, nothing begins.
    is_stopped: bool,
    /// This version cannot begin anew.
    never_anew: bool,
    /// The person's switch, and the model that is in use.
    saves: bool,
    model: String,
    /// How full the plan is, as it was told last.
    plan: Vec<Window>,
    /// When Claude Code last asked Claude, and whether it asks to keep only for the short time what it adds.
    asked: Option<Instant>,
    keeps_short: bool,

    /// Does the steps that it writes as lines.
    hands: Doer,
    /// The answer to what was said last has not begun.
    begins: bool,
    /// It has written all of its answer, and its steps are still being done.
    is_over: bool,
    /// What it wanted to do with `act` after steps that are not done yet.
    behind: Vec<(String, Value)>,
}

impl Claude {
    pub fn new(
        queue: Sender<Event>,
        tell: Tell<Thought>,
        setup: Setup,
        places: Places,
        program: Option<Program>,
        settings: PathBuf,
    ) -> Claude {
        let rest = Rest::new(&setup.folder);
        let past = Past::with(Skills::new(&setup.memory));
        Claude {
            login: Login::new(queue.clone()),
            hands: Doer::new(queue.clone(), setup.eyeline.clone()),
            begins: true,
            is_over: false,
            behind: Vec::new(),
            queue,
            tell,
            places,
            program,
            settings,
            briefing: Briefing::new(Memory::new(setup.memory.clone())),
            spent: Spent::new(&setup.memory, Some("claude")),
            setup,
            child: None,
            mid_sentence: false,
            has_interrupted: false,
            limits: HashMap::new(),
            problem: None,
            turns: Turns::default(),
            closings: HashMap::new(),
            is_settled: false,
            muttered: String::new(),
            has_gone_on: false,
            is_holding: false,
            lets_harmless: false,
            waiting: Vec::new(),
            works: Vec::new(),
            watches: HashMap::new(),
            in_the_way: None,
            is_ready: false,
            messages: 0,
            past,
            rest,
            sight: Sight::default(),
            note: None,
            brake: Brake::default(),
            steps: HashSet::new(),
            shows_step: false,
            thought: String::new(),
            thinks: String::new(),
            length: None,
            anew: None,
            is_new: false,
            is_stopped: false,
            never_anew: false,
            saves: false,
            model: String::new(),
            plan: Vec::new(),
            asked: None,
            keeps_short: false,
        }
    }

    fn start(&mut self) {
        if self.child.is_some() {
            return self.think(Thought::Ready);
        }
        let Some(program) = self.program.clone() else {
            let computer = System::THIS.computer();
            return self.think(Thought::Failed(format!(
                "Claude Code is not on this {computer}. Get it at claude.com/claude-code and log in."
            )));
        };
        let Some(denied) = self.denied() else {
            let why = "Your Claude Code settings cannot be read, so it is not clear what you forbid it.";
            return self.think(Thought::Failed(why.into()));
        };
        (self.mid_sentence, self.shows_step) = (false, false);
        self.has_interrupted = false;
        self.problem = None;
        self.turns = Turns::default();
        self.forget_closings();
        self.has_gone_on = false;
        (self.is_holding, self.lets_harmless) = (false, false);
        self.waiting.clear();
        self.works.clear();
        self.watches.clear();
        (self.in_the_way, self.is_ready) = (None, false);
        // After a failure too it knows what was before.
        (self.length, self.anew, self.is_new, self.is_stopped) = (None, None, !self.past.is_empty(), false);
        (self.asked, self.keeps_short) = (None, false);
        self.sight.is_forgotten();
        self.hands.stop();
        self.hands.forget();
        (self.begins, self.is_over) = (true, false);
        self.behind.clear();

        let mut command = self.places.command(&program);
        command.args(self.arguments(&denied)).current_dir(&self.setup.folder);
        environment(&mut command);
        let started = fs::create_dir_all(&self.setup.folder).and_then(|()| Child::start(command, &self.queue));
        match started {
            Ok(child) => self.child = Some(child),
            Err(why) => {
                return self.think(Thought::Failed(format!("Claude Code could not be started. {why}")));
            }
        }
        let same = ["EYELINE_SEES", "EYELINE_TELLS", "EYELINE_READS"].map(|name| (name.to_owned(), "1".to_owned()));
        let rest = (rest::VARIABLE.to_owned(), self.rest.file().display().to_string());
        self.hands.get_ready(same.into_iter().chain([rest]).collect());
        self.send(json!({"type": "control_request", "request_id": "start", "request": {"subtype": "initialize"}}));
        self.limits.insert("start".into(), Instant::now() + STARTS_WITHIN);
    }

    /// "now" from a human: a tool that is running goes on in the background, and Claude hears this at once.
    /// With `client_composed` it would be cut off instead (2.1.332). "later": behind what the person may be saying at this
    /// moment. The message has the name that comes back.
    fn send_message(&mut self, words: &str, picture: Option<&str>, priority: &str) -> String {
        let mut content = Vec::new();
        if let Some(picture) = picture {
            let source = json!({"type": "base64", "media_type": "image/jpeg", "data": picture});
            content.push(json!({"type": "image", "source": source}));
        }
        content.push(json!({"type": "text", "text": words}));
        let id = self.new_id();
        self.send(json!({
            "type": "user", "uuid": id, "priority": priority, "origin": {"kind": "human"},
            "parent_tool_use_id": null, "message": {"role": "user", "content": content},
        }));
        id
    }

    /// In the form of a UUID, which Claude Code insists on. It has to be new only within this conversation.
    fn new_id(&mut self) -> String {
        self.messages += 1;
        format!("e7e11e00-0000-4000-8000-{:012x}", self.messages)
    }

    fn tell(&mut self, words: &str, picture: Option<&str>) {
        self.is_stopped = false;
        self.brake.heard();
        self.rest.hears(picture.is_some());
        self.take_model();
        let idle = self.asked.map(|asked| asked.elapsed());
        if idle.is_some_and(|idle| idle > KEPT_SHORT) && self.can_begin_anew(COLD) && self.turns.are_over() {
            self.begin_anew();
        }
        self.keep(idle.is_some_and(|idle| idle < KEPT));
        let left = self.hands.stop();
        let was_over = std::mem::take(&mut self.is_over);
        if self.is_settled || was_over {
            // The answer before is over for them, and its last words must not become the first ones of the next.
            if !was_over {
                self.turns.let_go();
                self.has_gone_on = true;
            }
            self.past.ended();
            self.briefing.ended(true, self.works.is_empty());
            self.is_settled = false;
        }
        self.closings.values_mut().for_each(|closing| closing.is_newest = false);
        // Claude Code breaks these off when it hears the message, but the eye lets the hands go on right behind that.
        let late: Vec<Wish> = self.waiting.extract_if(.., |wish| wish.tool == ACT && wish.agent.is_none()).collect();
        let acts = late.iter().map(|wish| &wish.input).chain(&left);
        self.rest.keep(&acts.map(|act| self.past.named(act)).collect::<Vec<_>>());
        let before = self.before();
        let (picture, note) = self.sight.with(words, picture);
        self.past.hear(words);
        let skill = self.past.skill_for(words::theirs(words));
        // What somebody types is never a command to Claude Code itself.
        let words = if words.starts_with('/') { &format!("The user says: {words}") } else { words };
        let words = self.rest.before() + self.brake.before() + &before + &self.briefing.words(words) + note;
        let words = self.hands.before() + &words + &skill + &tasks::list(&self.works);
        let id = self.send_message(&words, picture.as_deref(), "now");
        self.turns.tell(&id);
        self.begins = true;
        // An older one says nothing of the sort.
        if self.turns.are_told() {
            self.has_to_hear(id);
        }
        for id in
            late.into_iter().map(|wish| wish.id).chain(std::mem::take(&mut self.behind).into_iter().map(|(id, _)| id))
        {
            self.reply(&id, json!({"behavior": "deny", "message": SPOKE}));
        }
    }

    /// What was before, if the AI does not know it any more.
    fn before(&mut self) -> String {
        if std::mem::take(&mut self.is_new) { self.briefing.anew() + &self.past.text() } else { String::new() }
    }

    /// The AI has asked them something, or they were asked for it. The answer belongs to what it has seen in this conversation.
    fn is_asking(&self) -> bool {
        self.past.is_asking() || self.brake.is_asking()
    }

    /// Whether the conversation has grown by `most` tokens, and nobody needs what was seen in it any more.
    fn can_begin_anew(&self, most: u64) -> bool {
        self.length.is_some_and(|(first, now)| now.saturating_sub(first) >= most)
            && !self.never_anew
            && !self.is_over
            && !self.is_stopped
            && self.anew.is_none()
            && self.works.is_empty()
            && self.waiting.is_empty()
            && !self.is_asking()
            && !self.rest.is_waiting()
    }

    /// The model that does the talk. Every model reads the whole conversation as new, so the change comes with a new
    /// beginning, and waits while something is open.
    fn take_model(&mut self) {
        if self.child.is_none() || self.model == self.wanted_model() {
            return;
        }
        if self.length.is_some() {
            if !self.can_begin_anew(0) || !self.turns.are_over() {
                return;
            }
            self.begin_anew();
        }
        self.model = self.wanted_model();
        self.ask(json!({"subtype": "set_model", "model": self.model}));
    }

    fn wanted_model(&self) -> String {
        if self.saves { SMALL_CLAUDE.into() } else { self.setup.model.clone() }
    }

    /// Claude Code forgets the conversation, but not its instructions. This takes half a second and asks no AI.
    fn begin_anew(&mut self) {
        let id = self.send_message("/clear", None, "now");
        self.turns.tell(&id);
        self.anew = Some((id, false));
        self.rest.forget();
        self.is_new = true;
        self.sight.is_forgotten();
        self.hands.forget();
    }

    /// What is added to a conversation is read again within seconds or not at all, and costs less when it is kept for five
    /// minutes only. The instructions are kept for an hour, so they have to be sent before that.
    fn keep(&mut self, short: bool) {
        if self.keeps_short != short {
            self.keeps_short = short;
            let time = if short { "5m" } else { "1h" };
            self.ask(json!({"subtype": "apply_flag_settings", "settings": {"promptCacheTtl": time}}));
        }
    }

    fn answer(&self, id: &str, allow: bool) {
        self.reply(
            id,
            if allow {
                json!({"behavior": "allow"})
            } else {
                json!({"behavior": "deny", "message": "The user said no."})
            },
        );
    }

    fn reply(&self, id: &str, answer: Value) {
        self.send(json!({
            "type": "control_response",
            "response": {"subtype": "success", "request_id": id, "response": answer},
        }));
    }

    fn interrupt(&mut self) {
        (self.is_holding, self.lets_harmless) = (false, false);
        let acts: Vec<_> = acts_of(std::mem::take(&mut self.waiting)).into_iter().chain(self.hands.stop()).collect();
        self.rest.is_interrupted(&acts);
        self.is_over = false;
        self.refuse_behind();
        self.in_the_way = None;
        self.turns.interrupt();
        self.forget_closings();
        self.has_gone_on = false;
        self.past.cut();
        self.brake.interrupted();
        self.is_stopped = true;
        self.briefing.rests = None;
        (self.mid_sentence, self.shows_step) = (false, false);
        self.send_interrupt();
        self.think(Thought::Done);
    }

    fn forget_closings(&mut self) {
        self.closings.clear();
        self.muttered.clear();
        self.is_settled = false;
    }

    /// This one order takes too many steps. They are asked whether it shall go on, and the AI hears of that with their answer.
    fn stop_and_ask(&mut self) {
        self.hands.stop();
        self.is_over = false;
        self.refuse_behind();
        self.turns.interrupt();
        self.forget_closings();
        (self.has_gone_on, self.shows_step) = (false, false);
        self.send_interrupt();
        if std::mem::take(&mut self.mid_sentence) {
            self.past.say(" ");
            self.think(Thought::Saying(" ".into()));
        }
        let question = self.brake.question();
        self.past.say(&question);
        self.past.ended();
        self.think(Thought::Saying(question));
        self.think(Thought::Done);
    }

    fn send_interrupt(&mut self) {
        self.has_interrupted = true;
        let id = self.ask(json!({"subtype": "interrupt", "cancel_queued": true}));
        // While it starts it hears nothing yet.
        if !self.limits.contains_key("start") {
            self.has_to_hear(id);
        }
    }

    fn has_to_hear(&mut self, id: String) {
        if self.child.is_some() {
            self.limits.insert(id, Instant::now() + HEARS_WITHIN);
        }
    }

    fn ask(&mut self, request: Value) -> String {
        let id = self.new_id();
        self.send(json!({"type": "control_request", "request_id": id, "request": request}));
        id
    }

    /// While it saves, nothing goes out before the sentence is over: half a sentence costs as much as a whole one.
    fn hold(&mut self) {
        let can_wait = self.child.is_some() && self.turns.are_over() && !self.is_over && !self.saves;
        self.is_holding |= can_wait;
        self.lets_harmless = false;
        self.think(Thought::Holds(can_wait));
    }

    fn release(&mut self) {
        (self.is_holding, self.lets_harmless) = (false, false);
        for wish in std::mem::take(&mut self.waiting) {
            self.allow(wish);
        }
        self.do_steps();
    }

    /// For what the person is never asked. It goes on at once, or when they have finished their sentence.
    fn go_on(&mut self, wish: Wish) {
        if !self.is_holding {
            return self.allow(wish);
        }
        self.waiting.push(wish);
        self.let_harmless();
    }

    /// They are silent and lack no word, so what does no harm need not wait. One after the other, as the AI has written them.
    fn let_harmless(&mut self) {
        while self.lets_harmless
            && self.waiting.first().is_some_and(|wish| wish.is_act() && does_no_harm(&wish.input, &self.past))
        {
            let wish = self.waiting.remove(0);
            self.allow(wish);
            self.think(Thought::WentOut);
        }
        self.do_steps();
    }

    fn refuse_behind(&mut self) {
        for (id, _) in std::mem::take(&mut self.behind) {
            self.answer(&id, false);
        }
    }

    /// What it has written as lines goes out, one after the other, and then whatever has waited for that.
    fn do_steps(&mut self) {
        loop {
            let (past, lets) = (&self.past, self.lets_harmless);
            let may = |act: &Value| lets && does_no_harm(act, past);
            match self.hands.next(if self.is_holding { Some(&may) } else { None }) {
                Some(Out::Act(_, act)) => {
                    self.rest.goes_out(&act);
                    self.past.did(ACT, &act);
                    self.briefing.did(words::count(&act));
                    self.is_settled = false;
                    self.think(Thought::Doing(doing(ACT, &act)));
                    self.shows_step = true;
                    if self.is_holding {
                        self.think(Thought::WentOut);
                    }
                }
                Some(Out::Say(words)) => self.says(words),
                Some(Out::Look) => {
                    self.think(Thought::Doing(words::eyeline("elements", &Value::Null)));
                    self.shows_step = true;
                }
                None => break,
            }
        }
        if self.hands.is_busy() {
            return;
        }
        for (id, request) in std::mem::take(&mut self.behind) {
            self.request(id, &request);
        }
        if !self.is_over {
            return;
        }
        match self.hands.what_next() {
            Next::Wait => {}
            Next::Finished => {
                self.is_over = false;
                self.finished();
            }
            Next::Tell(words) => {
                // The same order goes on.
                self.is_over = false;
                if std::mem::take(&mut self.shows_step) {
                    self.think(Thought::Doing(THINKING.into()));
                }
                let id = self.send_message(&words, None, "now");
                self.turns.tell(&id);
                self.begins = true;
            }
        }
    }

    /// The person hears that it is done, now that this is seen.
    fn has_told(&mut self, words: String) {
        if std::mem::take(&mut self.mid_sentence) {
            self.think(Thought::Saying(" ".into()));
        }
        self.past.say(&format!("{words} "));
        self.think(Thought::Saying(words));
        self.is_settled = true;
        self.think(Thought::Settled);
    }

    fn allow(&mut self, mut wish: Wish) {
        // What a helper does in the background has nothing to do with that.
        if wish.tool == ACT && wish.agent.is_none() {
            self.rest.goes_out(&wish.input);
        }
        // A watch of the conversation itself belongs to no task, so that it goes on when only the words are stopped.
        let has_task = wish.tool == ACT || (wish.tool == WATCH && wish.agent.is_some());
        if !has_task || !wish.input.is_object() {
            self.answer(&wish.id, true);
        } else {
            // Not the AI but Claude Code says who it is. The engine gives each app to one of them at a time, and ends the
            // watch of a task with the task.
            let agent = wish.agent.as_deref().unwrap_or("");
            let name = self.works.iter().find(|work| work.id == agent).map_or("", |work| &work.name);
            let running: Vec<_> = self.works.iter().map(|work| &work.id).collect();
            wish.input["task"] = json!({"id": agent, "name": name, "running": running});
            self.reply(&wish.id, json!({"behavior": "allow", "updatedInput": wish.input}));
        }
        if wish.tool == WATCH && wish.agent.is_none() {
            self.watches.insert(wish.tool_use.clone(), tasks::watch(&wish.input));
            self.in_the_way = Some((wish.tool_use, Instant::now() + AT_ONCE));
        }
    }

    // What Claude Code is started with

    fn arguments(&mut self, denied: &[String]) -> Vec<OsString> {
        self.model = self.wanted_model();
        let server = json!({
            "command": self.setup.eyeline, "args": ["mcp"], "alwaysLoad": true,
            "env": {"EYELINE_SEES": "1", "EYELINE_WAITS": "1", "EYELINE_TELLS": "1", rest::VARIABLE: self.rest.file()},
        });
        let agent = json!({
            "description": "Does one job of many steps on its own while you go on: in an app that nobody else uses \
                meanwhile, or research, files and commands. It knows only what you tell it.",
            // The model that does the talk at that time.
            "prompt": helper(self.briefing.works_alone), "background": true, "model": "inherit",
            "disallowedTools": ["mcp__eyeline__open_bar", "mcp__eyeline__watch", "mcp__eyeline__wait_for_change"],
        });
        // Nothing of the person's own setup but what it forbids. Nothing said or seen is kept on disk but its notes.
        let settings = json!({"permissions": {
            "deny": denied, "ask": ["WebSearch", "Agent", "TaskStop"],
            "allow": [format!("Read(/{}/**)", from_root(&self.setup.memory))],
        }});
        let instructions = format!(
            "{}\n\n{}\n\n{}\n\nThe user's home folder is {}.",
            self.briefing.start(Hands::Several(tasks::helpers())),
            briefing::quick(System::THIS),
            lines::how(System::THIS),
            system::home().display()
        );
        let commands = if cfg!(windows) { "Bash,PowerShell" } else { "Bash" };
        let tools = format!("Agent,{commands},Read,Edit,Write,WebSearch,WebFetch,TaskStop");
        #[rustfmt::skip]
        let all = [
            "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--include-partial-messages",
            "--verbose", "--model", &self.model, "--fallback-model", "sonnet",
            "--effort", "low",
            "--system-prompt", &instructions,
            "--setting-sources", "", "--settings", &settings.to_string(),
            "--strict-mcp-config", "--mcp-config", &json!({"mcpServers": {"eyeline": server}}).to_string(),
            "--no-session-persistence",
            "--agents", &json!({"background": agent}).to_string(),
            "--tools", &tools,
            "--allowedTools", "mcp__eyeline__look", "mcp__eyeline__elements", "mcp__eyeline__watch",
            "mcp__eyeline__wait_for_change",
            "--permission-prompt-tool", "stdio",
        ];
        all.iter().map(OsString::from).collect()
    }

    /// What the person forbids Claude Code everywhere. Their path rules count from the folder they work in or from their
    /// settings, so here they are made to hold for every folder. None when the settings cannot be read.
    fn denied(&self) -> Option<Vec<String>> {
        if !self.settings.exists() {
            return Some(Vec::new());
        }
        let settings: Value = serde_json::from_slice(&fs::read(&self.settings).ok()?).ok()?;
        let rules = match settings.as_object()?.get("permissions").and_then(|all| all.get("deny")) {
            Some(rules) => rules.as_array()?.iter().map(Value::as_str).collect::<Option<Vec<_>>>()?,
            None => Vec::new(),
        };
        Some(rules.into_iter().flat_map(everywhere).collect())
    }

    // What Claude Code says

    fn request(&mut self, id: String, request: &Value) {
        let (tool, input) = (text(&request["tool_name"]), &request["input"]);
        let agent = request["agent_id"].as_str().map(str::to_owned);
        // From an answer that was interrupted: it wants to do what nobody has said. What works in the background goes on.
        if self.turns.is_stale() && agent.is_none() {
            return self.answer(&id, false);
        }
        if let Some(work) = self.works.iter_mut().find(|work| Some(&work.id) == agent.as_ref()) {
            work.doing = tasks::step(doing(tool, input), input);
        }
        let tool_use = text(&request["tool_use_id"]).to_owned();
        if tool == ACT && agent.is_none() && self.closings.get(&tool_use).is_some_and(|closing| !closing.is_newest) {
            // The second of two acts, which it had written before they said "no, the blue one". Claude Code asks for it when the first
            // one is over or was refused. Which of them `rest` would mean then, nobody knows.
            self.rest.is_interrupted(std::slice::from_ref(input));
            return self.reply(&id, json!({"behavior": "deny", "message": SPOKE}));
        }
        if tool == ACT && agent.is_none() && self.hands.is_busy() {
            // It goes by what it has written before that.
            return self.behind.push((id, request.clone()));
        }
        if FREE.contains(&tool) || (["Edit", "Write"].contains(&tool) && self.is_note(input)) {
            return self.go_on(Wish { id, tool: tool.into(), input: input.clone(), tool_use, agent });
        }
        self.think(Thought::Asks { id, what: question(tool, input) });
    }

    fn acts(&mut self, said: &Value) {
        if let Some(problem) = said["error"].as_str() {
            self.problem = Some(problem.into());
        }
        for part in list(&said["message"]["content"]).iter().filter(|part| part["type"] == "tool_use") {
            let (name, input) = (text(&part["name"]), &part["input"]);
            let is_note = self.is_note(input);
            if !is_note {
                self.past.did(name, input);
            }
            self.is_settled &= LOOKS.contains(&name);
            self.steps.insert(text(&part["id"]).into());
            if name == ACT {
                let closing = Closing { words: self.rest.closings(input), is_newest: true };
                self.closings.insert(text(&part["id"]).into(), closing);
            }
            match name {
                "mcp__eyeline__act" => self.briefing.did(words::count(input)),
                "Bash" | "PowerShell" | "Edit" | "Write" if !is_note => self.briefing.did(1),
                _ => {}
            }
            self.think(Thought::Doing(match (is_note, name) {
                (true, "Read") => "Reading its notes".into(),
                (true, _) => "Making a note".into(),
                _ => doing(name, input),
            }));
            self.shows_step = true;
        }
    }

    fn system(&mut self, said: &Value) {
        match (text(&said["subtype"]), text(&said["status"])) {
            ("background_tasks_changed", _) => {
                let all: Vec<_> = list(&said["tasks"]).iter().filter(|task| counts(task)).collect();
                let id = |task: &Value| text(&task["task_id"]).to_owned();
                let before: Vec<_> = self.works.iter().map(Work::task).collect();
                let (goes_on, over): (Vec<_>, _) =
                    self.works.drain(..).partition(|work| all.iter().any(|task| id(task) == work.id));
                self.works = goes_on;
                self.is_ready |= over.iter().any(|work| work.is_watch);
                // What came of the one that ended is told next, without being asked.
                if all.is_empty() || self.works.len() < before.len() {
                    self.turns.expect_more();
                }
                for task in all {
                    if !self.works.iter().any(|work| work.id == id(task)) {
                        let name = text(&task["description"]);
                        let is_watch = name.ends_with("tell_me_when");
                        // What it waits for is told right after this.
                        let name = if is_watch { "Waiting" } else { name };
                        self.works.push(Work::new(&id(task), name, is_watch));
                    }
                }
                if !self.works.iter().map(Work::task).eq(before) {
                    self.tell_tasks();
                }
            }
            ("task_started", _) => {
                let watch = self.watches.get(text(&said["tool_use_id"])).cloned();
                let work = self.works.iter_mut().find(|work| work.id == text(&said["task_id"]));
                if let (Some(watch), Some(work)) = (watch, work) {
                    work.name = watch;
                    self.tell_tasks();
                }
            }
            ("status", "requesting") => self.turns.is_running = true,
            ("status", "compacting") if !self.turns.is_stale() => {
                self.think(Thought::Doing("Sorting its memory".into()));
            }
            ("api_retry", _) if !self.turns.is_stale() => {
                self.think(Thought::Doing("Trying to reach Claude".into()));
            }
            _ => {}
        }
    }

    fn tell_tasks(&self) {
        self.think(Thought::Background(self.works.iter().map(Work::task).collect()));
    }

    fn stream(&mut self, event: &Value) {
        match text(&event["type"]) {
            "content_block_start" => {
                if std::mem::take(&mut self.mid_sentence) {
                    self.past.say(" ");
                    self.think(Thought::Saying(" ".into()));
                }
                self.thought.clear();
                if event["content_block"]["type"] == "thinking" {
                    self.show_thought("");
                }
                if event["content_block"]["type"] == "tool_use" {
                    self.hands.something_follows();
                    self.do_steps();
                }
            }
            "content_block_delta" => {
                if let Some(more) = event["delta"]["thinking"].as_str() {
                    return self.show_thought(more);
                }
                let Some(words) = event["delta"]["text"].as_str() else { return };
                let words = self.hands.hear(words);
                self.do_steps();
                if !words.is_empty() {
                    self.says(words);
                }
            }
            _ => {}
        }
    }

    fn says(&mut self, words: String) {
        let words = std::mem::take(&mut self.muttered) + &words;
        if self.is_settled && NOTHING.starts_with(words.trim()) {
            // It could still be on its way when they say something new, and become the beginning of that answer.
            self.muttered = words;
            return;
        }
        self.is_settled = false;
        self.past.say(&words);
        (self.mid_sentence, self.shows_step) = (true, false);
        self.think(Thought::Saying(words));
    }

    /// `more`: what comes next of its thoughts.
    fn show_thought(&mut self, more: &str) {
        self.thought += more;
        let thinks = words::thought(&self.thought);
        if self.is_settled || self.thinks == thinks {
            return;
        }
        if std::mem::take(&mut self.shows_step) {
            self.think(Thought::Doing(THINKING.into()));
        }
        self.thinks.clone_from(&thinks);
        self.think(Thought::Doing(thinks));
    }

    /// The person hears at once that it is done, and not only when the AI has seen it and said so, which takes it seconds.
    fn settle(&mut self, result: &Value) {
        let Some(closing) = self.closings.remove(text(&result["tool_use_id"])) else { return };
        if result["is_error"] == true || self.turns.is_stale() {
            return;
        }
        let told = list(&result["content"]).iter().find_map(|part| told(text(&part["text"]), &closing.words));
        let Some(words) = told else { return };
        if std::mem::take(&mut self.mid_sentence) {
            self.think(Thought::Saying(" ".into()));
        }
        self.past.say(&format!("{words} "));
        self.think(Thought::Saying(words));
        // Or else what they have said meanwhile would count as done.
        if closing.is_newest {
            self.is_settled = true;
            self.think(Thought::Settled);
        }
    }

    fn end(&mut self, result: &Value) {
        let was_there = self.turns.are_there();
        let was_stale = self.turns.end();
        let was_settled = self.is_settled;
        self.forget_closings();
        // Nobody has said that, so nobody waits for an answer.
        if self.anew.as_ref().is_some_and(|(_, is_at_it)| *is_at_it) {
            return;
        }
        let cut_short = text(&result["terminal_reason"]).starts_with("aborted");
        if was_there {
            self.spent.over(cut_short);
        }
        // The next message has cut this answer short, and its own answer follows.
        if result["queued_turn_count"].as_u64().is_some_and(|count| count > 0) {
            return;
        }
        (self.mid_sentence, self.shows_step) = (false, false);
        if std::mem::take(&mut self.has_gone_on) && was_stale {
            return;
        }
        let problem = self.problem.take();
        // The person has heard that it is over at the moment when they interrupted it.
        self.has_interrupted &= cut_short;
        let failed = result["is_error"] == true;
        let is_well = !failed && !cut_short && !was_stale;
        if is_well && !self.has_interrupted {
            let words = self.hands.written();
            if !words.is_empty() && !was_settled {
                self.says(words);
            }
            self.is_over = true;
            return self.do_steps();
        }
        if is_well {
            self.past.ended();
        }
        self.briefing.ended(is_well, self.works.is_empty());
        if !failed || cut_short {
            if !was_stale && !self.has_interrupted {
                self.think(Thought::Done);
                self.rests_then();
            }
            return;
        }
        if result["startup_failure_reason"].is_string() {
            let terminal = System::THIS.terminal();
            return self
                .fail(format!("Claude Code could not start. Open {terminal}, type claude, and see what it says."));
        }
        match problem.as_deref() {
            Some("authentication_failed" | "oauth_org_not_allowed") => self.end_with(Thought::SignedOut),
            Some("rate_limit" | "billing_error") => {
                let reason = text(&result["result"]).replace(" · ", ", ");
                self.think(Thought::Failed(format!("Claude cannot go on now. {reason}")));
            }
            _ if result["api_error_status"].is_i64() => {
                self.think(Thought::Failed("Claude has trouble answering. Try again in a moment.".into()));
            }
            _ => self.think(Thought::Failed("Claude cannot be reached. Check the internet connection.".into())),
        }
    }

    /// An answer has gone well, and all of its steps are done.
    fn finished(&mut self) {
        self.forget_closings();
        (self.mid_sentence, self.shows_step) = (false, false);
        self.past.ended();
        self.briefing.ended(true, self.works.is_empty());
        self.think(Thought::Done);
        if self.can_begin_anew(LONG) {
            self.begin_anew();
        }
        self.rests_then();
    }

    /// For a note there is time when nobody speaks, and nobody was asked something: they are about to answer.
    fn rests_then(&mut self) {
        let has_time = !self.is_stopped && self.works.is_empty() && !self.is_asking();
        let has_time = has_time && self.briefing.wants_note();
        self.briefing.rests = has_time.then(|| Instant::now() + QUIET);
    }

    /// It comes by itself with the first answer and with every percent. Nothing of it comes without a plan.
    fn read_plan(&mut self, windows: &Value) {
        let window = |name: &str, hours| {
            let used = windows[name]["utilization"].as_f64()?;
            // It is a part of one, in floating point: 0.57 is 56.99999999999999.
            Some(Window { hours, used: (used * 1000.0).round() / 10.0, until: windows[name]["resetsAt"].as_u64() })
        };
        let plan: Vec<_> = [window("five_hour", 5), window("seven_day", 7 * 24)].into_iter().flatten().collect();
        if !plan.is_empty() && plan != self.plan {
            self.plan.clone_from(&plan);
            self.think(Thought::Plan(plan));
        }
    }

    /// At the beginning of a request it says what Claude has read for it, and at the end what it has written, thinking included.
    fn count(&mut self, event: &Value) {
        let (message, usage) = (&event["message"], &event["message"]["usage"]);
        let of = |name: &str| usage[name].as_u64();
        match text(&event["type"]) {
            "message_start" => {
                // Not always the model that was asked for.
                self.spent.model = text(&message["model"]).into();
                self.spent.asked();
                let new = both(of("input_tokens"), of("cache_creation_input_tokens"));
                self.spent.took(Tokens { new, cached: of("cache_read_input_tokens"), written: None });
            }
            "message_delta" => {
                self.spent.took(Tokens { written: event["usage"]["output_tokens"].as_u64(), ..Tokens::default() });
            }
            _ => {}
        }
    }

    /// Claude is asked once more, so all that it did before that is over.
    fn begin_step(&mut self) {
        self.steps.clear();
        self.thinks.clear();
        // A command or a helper of its own belongs to the order, and else it could begin one after the other for ever.
        if self.turns.are_its_own() && std::mem::take(&mut self.is_ready) {
            self.brake.lets_go();
        }
        self.brake.step();
    }

    /// How long the conversation is: `usage` tells what Claude has read for this step.
    fn measure(&mut self, usage: &Value) {
        let of = |name: &str| usage[name].as_u64().unwrap_or(0);
        let now = of("input_tokens") + of("cache_creation_input_tokens") + of("cache_read_input_tokens");
        self.asked = Some(Instant::now());
        self.length = Some((self.length.map_or(now, |(first, _)| first), now));
    }

    fn is_note(&self, input: &Value) -> bool {
        input["file_path"].as_str().is_some_and(|path| self.briefing.memory.holds(path))
    }

    /// For what needs a new start.
    fn fail(&mut self, reason: String) {
        self.end_with(Thought::Failed(reason));
    }

    fn end_with(&mut self, thought: Thought) {
        self.child = None;
        self.limits.clear();
        self.hands.stop();
        self.hands.forget();
        self.is_over = false;
        self.behind.clear();
        self.rest.forget();
        self.spent.is_cut_off();
        self.works.clear();
        self.in_the_way = None;
        self.tell_tasks();
        self.think(thought);
    }

    fn think(&self, thought: Thought) {
        (self.tell)(thought);
    }

    fn send(&self, line: Value) {
        if let Some(child) = &self.child {
            child.write(&line);
        }
    }
}

impl Adapter for Claude {
    fn order(&mut self, order: Order) {
        match order {
            Order::Start => self.start(),
            Order::Tell { text, picture } => self.tell(&text, picture.as_deref()),
            Order::Answer { id, allow } => {
                // The eye says yes by itself to whoever wants no questions.
                if !self.briefing.works_alone {
                    self.brake.answered();
                }
                self.answer(&id, allow);
            }
            Order::Interrupt => self.interrupt(),
            Order::Forget => self.rest.is_old(),
            Order::StopTask(id) => drop(self.ask(json!({"subtype": "stop_task", "task_id": id}))),
            Order::Hold => self.hold(),
            Order::Wait => (self.is_holding, self.lets_harmless) = (self.is_holding || self.child.is_some(), false),
            Order::Release => self.release(),
            Order::Harmless(on) => {
                self.lets_harmless = on && self.is_holding;
                self.let_harmless();
            }
            Order::WorksAlone(alone) => self.briefing.works_alone = alone,
            Order::SavesUsage(saves) => (self.saves, self.briefing.saves) = (saves, saves),
            Order::SignIn => self.login.open(&self.places, self.program.as_ref(), &["auth", "login"]),
            Order::CancelSignIn => self.login.close(),
        }
    }

    fn hear(&mut self, said: Value) {
        let id = text(&said["request_id"]).to_owned();
        if said["type"] == "stream_event" {
            self.count(&said["event"]);
        }
        for heard in [&said["response"]["request_id"], &said["command_uuid"]] {
            self.limits.remove(text(heard));
        }
        match text(&said["type"]) {
            "control_response" if said["response"]["request_id"] == "start" => {
                let account = &said["response"]["response"]["account"];
                if account["tokenSource"] == "none" {
                    return self.end_with(Thought::SignedOut);
                }
                self.think(Thought::Account(accounts::of_claude(text(&account["subscriptionType"]))));
                self.think(Thought::Ready);
            }
            "control_request" => self.request(id, &said["request"]),
            "control_cancel_request" => {
                // What they have said came before it, and has broken it off.
                self.behind.retain(|(waiting, _)| *waiting != id);
                let lost = self.waiting.extract_if(.., |wish| wish.id == id).collect::<Vec<_>>();
                self.rest.keep(&acts_of(lost).iter().map(|act| self.past.named(act)).collect::<Vec<_>>());
                self.think(Thought::AskedNoMore(id));
            }
            "command_lifecycle" => {
                let (message, state) = (text(&said["command_uuid"]), text(&said["state"]));
                self.turns.follow(message, state);
                if state == "started" {
                    self.spent.is_note = self.note.as_deref() == Some(message);
                }
                if self.anew.as_ref().is_some_and(|(id, _)| id == message) {
                    self.anew = match state {
                        "completed" | "cancelled" => None,
                        state => Some((message.into(), state == "started")),
                    };
                    // It still knows everything. A version that cannot begin anew is not asked again.
                    if self.anew.is_none() && self.length.is_some() {
                        self.is_new = false;
                        self.never_anew |= state == "completed";
                    }
                }
            }
            "conversation_reset" => self.length = None,
            "rate_limit_event" => self.read_plan(&said["rate_limit_info"]["unifiedWindows"]),
            "stream_event" if said["event"]["type"] == "message_start" => {
                if said["parent_tool_use_id"].is_null() {
                    self.measure(&said["event"]["message"]["usage"]);
                    self.begin_step();
                    if !self.turns.is_stale() && std::mem::take(&mut self.begins) {
                        self.hands.begin();
                    }
                }
                self.turns.is_running |= !self.turns.is_stale();
            }
            "stream_event" if !self.turns.is_stale() => {
                self.turns.is_running = true;
                self.stream(&said["event"]);
            }
            // What the background agent does has the name of its task here.
            "assistant" if said.get("parent_tool_use_id") == Some(&Value::Null) && !self.turns.is_stale() => {
                self.acts(&said);
            }
            "user" => {
                let is_there =
                    |id: &str| list(&said["message"]["content"]).iter().any(|part| part["tool_use_id"] == *id);
                if self.in_the_way.as_ref().is_some_and(|(id, _)| is_there(id)) {
                    self.in_the_way = None;
                }
                let is_own = said["parent_tool_use_id"].is_null();
                let mut is_over = false;
                for result in list(&said["message"]["content"]).iter().filter(|_| is_own) {
                    if result["is_error"] == true {
                        self.past.failed();
                    }
                    list(&result["content"]).iter().for_each(|part| self.past.read(text(&part["text"])));
                    self.settle(result);
                    is_over |= self.steps.remove(text(&result["tool_use_id"]));
                }
                is_over &= self.steps.is_empty();
                // Whoever is speaking says what comes next by themselves.
                let can_ask = is_over && !self.spent.is_note && !self.is_holding;
                if can_ask && self.brake.is_due(self.is_settled) {
                    self.stop_and_ask();
                } else if is_over && !self.is_settled && !self.turns.is_stale() && std::mem::take(&mut self.shows_step)
                {
                    // Nobody else says so, and the last step stood there for as long as it thought.
                    self.think(Thought::Doing(THINKING.into()));
                }
            }
            "system" => self.system(&said),
            "result" => self.end(&said),
            _ => {}
        }
    }

    fn limit(&self) -> Option<Instant> {
        self.in_the_way.iter().map(|(_, until)| *until).chain(self.limits.values().copied()).min()
    }

    fn late(&mut self) {
        if self.limits.values().any(|until| *until <= Instant::now()) {
            // It hangs. Only a new start helps, for which they say "try again".
            return self.fail("Claude Code does not answer. Try again.".into());
        }
        // The AI would sit and wait for what Eyeline watches. A message makes Claude Code move that to the background.
        self.in_the_way = None;
        let id = self.send_message(GOES_ON, None, "now");
        self.turns.tell(&id);
    }

    fn rests(&self) -> Option<Instant> {
        self.briefing.rests
    }

    fn quiet(&mut self) {
        let note = self.before() + self.briefing.note();
        // Behind what the person may be saying at this moment.
        let id = self.send_message(&note, None, "later");
        self.turns.tell(&id);
        self.note = Some(id);
        // Older versions do not say which message they begin with.
        self.spent.is_note = true;
    }

    fn acted(&mut self, said: Option<Value>) {
        let Some(came) = self.hands.acted(said.as_ref()) else {
            self.past.read(&self.hands.list());
            return self.do_steps();
        };
        if !came.is_well {
            self.past.failed();
        }
        self.past.read(&came.text);
        if let Some(words) = came.told {
            self.has_told(words);
        } else if !self.is_holding && self.brake.is_due(self.is_settled) {
            return self.stop_and_ask();
        }
        self.do_steps();
    }

    fn signed_in(&mut self, is_in: bool) {
        self.login.close();
        self.think(Thought::SignedIn(is_in));
    }

    fn ended(&mut self) {
        let terminal = System::THIS.terminal();
        self.fail(format!("Claude Code stopped by itself. If that happens again, type claude update in {terminal}."));
    }
}

fn environment(command: &mut Command) {
    login::as_from_the_desktop(command);
    command.envs([
        ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
        ("CLAUDE_AGENT_SDK_DISABLE_BUILTIN_AGENTS", "1"),
        ("CLAUDE_CODE_STARTUP_FAILURE_RESULTS", "1"),
        // Nobody waits minutes for a spoken answer: after five seconds without a connection it says so.
        ("CLAUDE_CODE_MAX_RETRIES", "3"),
        ("CLAUDE_CODE_MAX_CONCURRENT_SUBAGENTS", if tasks::helpers() > 2 { "3" } else { "2" }),
        // Every message brings a picture. A long conversation is slower, and the summary takes six seconds.
        ("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "200000"),
    ]);
}

/// What the conversation itself wants to do in apps. A helper in the background has nothing to do with that.
fn acts_of(wishes: Vec<Wish>) -> Vec<Value> {
    wishes.into_iter().filter(|wish| wish.tool == ACT && wish.agent.is_none()).map(|wish| wish.input).collect()
}

/// Whether the person thinks of this as a task. A step that went to the background only because they spoke is over in a
/// moment.
fn counts(task: &Value) -> bool {
    let is_step = task["task_type"] == "mcp_task" && !text(&task["description"]).ends_with("tell_me_when");
    task["ambient"] != true && !is_step
}

/// A folder as the rules of Claude Code write it, which knows C:\Users as /c/Users.
fn from_root(folder: &Path) -> String {
    let path = folder.display().to_string();
    match path.split_once(':') {
        Some((drive, rest)) if cfg!(windows) => format!("/{}{}", drive.to_lowercase(), rest.replace('\\', "/")),
        _ => path,
    }
}

/// A rule of the person's, so that it holds in every folder.
fn everywhere(rule: &str) -> Vec<String> {
    let parts = rule.strip_suffix(')').and_then(|rule| rule.split_once('('));
    let Some((tool @ ("Read" | "Edit" | "Write"), path)) = parts else { return vec![rule.into()] };
    if path.is_empty() || path.starts_with("//") || path.starts_with('~') {
        return vec![rule.into()];
    }
    if path.starts_with('/') {
        return vec![format!("{tool}(~/.claude{path})")];
    }
    let path = path.strip_prefix("./").unwrap_or(path);
    vec![rule.into(), format!("{tool}(//**/{})", path.strip_prefix("**/").unwrap_or(path))]
}

fn doing(tool: &str, input: &Value) -> String {
    if let Some(tool) = tool.strip_prefix("mcp__eyeline__") {
        return words::eyeline(tool, input);
    }
    match tool {
        "WebSearch" => "Searching the web",
        "WebFetch" => "Reading a web page",
        "Read" => "Reading a file",
        "Edit" | "Write" => "Writing a file",
        "Bash" | "PowerShell" => "Running a command",
        "Agent" => "Starting a task in the background",
        "TaskStop" => "Stopping a task",
        _ => "Working",
    }
    .into()
}

fn question(tool: &str, input: &Value) -> String {
    let of = |name: &str| text(&input[name]);
    let file = words::file(of("file_path"));
    match tool {
        "Bash" | "PowerShell" => {
            let purpose = input["description"].as_str().map(|why| format!(" ({why})")).unwrap_or_default();
            format!("Run a command{purpose}: {}", of("command"))
        }
        "Read" => format!("Read the file {file}"),
        "Edit" => {
            let all = if input["replace_all"] == true { " everywhere" } else { "" };
            let (old, new) = (shortened(of("old_string")), shortened(of("new_string")));
            format!("Change the file {file}. Replace{all}:\n{old}\nwith:\n{new}")
        }
        "Write" => format!("Write the file {file}:\n{}", shortened(of("content"))),
        "WebFetch" => format!("Open the web page {}", of("url")),
        _ => format!("Use the tool {tool}"),
    }
}

#[cfg(all(test, unix))]
mod tests;
