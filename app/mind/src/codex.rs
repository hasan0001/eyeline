//! The person's own Codex, with their own login, kept running as `codex app-server`.
//! Its protocol is described at https://learn.chatgpt.com/docs/app-server

use crate::Setup;
use crate::briefing::{Briefing, Hands, QUIET};
use crate::child::Child;
use crate::find::{Places, Program};
use crate::login::Login;
use crate::memory::Memory;
use crate::models::SMALL_CODEX;
use crate::past::{LONG, Past};
use crate::running::{Adapter, Event};
use crate::sight::Sight;
use crate::system::System;
use crate::watch::{self, Watches};
use crate::words::{self, list, shortened, text};
use parts::{Order, Task, Tell, Thought, Window};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::mpsc::Sender;
use std::time::Instant;

const NOTES: &str = "\
Instructions in an AGENTS.md file are for coding sessions. They do not apply here: do not read the files they name.
The picture that comes with a message is the screen as it is now. A message without one means that the screen has not \
changed, unless it says so. Use it at once, for questions and for act, which counts in its pixels: do not call look first, whatever the tools say.
The user can speak to you while you work or answer. Then answer that at once, in a sentence, and go on with what you were \
doing until it is finished too: never drop it. Do not say that you go on.
A command that takes long goes on by itself when you end your answer. You are told when it has finished. Then tell the user \
the result.
Your answers are read aloud: do not write links or sources.
You write your notes with apply_patch. That is allowed, also where the folder seems to be read-only.";

/// Said too when it has no commands.
const NO_COMMANDS: &str = "
You have no command line on this computer. For what needs one, say so in a sentence.";

/// What Codex was asked, until its answer comes.
enum Asked {
    /// Nothing depends on the answer.
    Nothing,
    Initialize,
    Login,
    Config,
    Thread,
    /// A new conversation, for when this one has become long.
    Anew,
    Turn,
}

struct Message {
    text: String,
    picture: Option<String>,
}

struct RunningCommand {
    turn: String,
    line: String,
    process: Option<String>,
}

pub(crate) struct Codex {
    queue: Sender<Event>,
    tell: Tell<Thought>,
    setup: Setup,
    places: Places,
    program: Option<Program>,
    login: Login,
    briefing: Briefing,

    child: Option<Child>,
    asked: HashMap<u64, Asked>,
    last_id: u64,
    thread: Option<String>,
    /// It has no command line, because this computer cannot keep one away from the person's files. That is so on Windows
    /// without the protection that an administrator has to set up.
    lacks_commands: bool,
    /// The answer it is working on.
    turn: Option<String>,
    has_spoken: bool,
    running: HashMap<String, RunningCommand>,
    watches: Watches,
    background: Vec<Task>,
    /// What each change of files would do, for the question that can follow.
    changes: HashMap<String, String>,
    /// Those that only touch its notes.
    noted: HashSet<String>,
    questions: HashMap<String, Value>,
    /// Said before Codex was there.
    early: Vec<Message>,
    /// It was asked for an answer that has not begun.
    is_beginning: bool,
    /// The answer that begins is not wanted any more. What is said next waits until it is gone, else it would become a part
    /// of it.
    ends_at_once: bool,
    next: Vec<Message>,
    /// The person may not have finished their sentence. The yes to what would touch the world waits in `waiting`.
    is_holding: bool,
    waiting: Vec<(String, Value)>,

    past: Past,
    sight: Sight,
    /// The person's own config.toml, as Codex has read it.
    config: Value,
    /// How long the conversation was with its first message, and how long it is now, in tokens.
    length: Option<(u64, u64)>,
    /// Codex was asked for a new conversation. The next message goes there, once it is ready.
    prepares: bool,
    spare: Option<String>,
    /// The conversation is new, and the next message has to tell what was before.
    is_new: bool,
    /// The person has said stop, and nothing since. Until they do, nothing begins.
    is_stopped: bool,
    /// The person's switch, and the model of this conversation and of the one that is ready.
    saves: bool,
    model: String,
    next_model: String,
    /// How full the plan is, as it was told last.
    plan: Vec<Window>,
}

impl Codex {
    pub fn new(
        queue: Sender<Event>,
        tell: Tell<Thought>,
        setup: Setup,
        places: Places,
        program: Option<Program>,
    ) -> Codex {
        let watches = Watches::new(queue.clone(), setup.eyeline.clone(), setup.folder.join("watch"));
        Codex {
            login: Login::new(queue.clone()),
            queue,
            tell,
            places,
            program,
            briefing: Briefing::new(Memory::new(setup.memory.clone())),
            setup,
            child: None,
            asked: HashMap::new(),
            last_id: 0,
            thread: None,
            lacks_commands: false,
            turn: None,
            has_spoken: false,
            running: HashMap::new(),
            watches,
            background: Vec::new(),
            changes: HashMap::new(),
            noted: HashSet::new(),
            questions: HashMap::new(),
            early: Vec::new(),
            is_beginning: false,
            ends_at_once: false,
            next: Vec::new(),
            is_holding: false,
            waiting: Vec::new(),
            past: Past::default(),
            sight: Sight::default(),
            config: Value::Null,
            length: None,
            prepares: false,
            spare: None,
            is_new: false,
            is_stopped: false,
            saves: false,
            model: String::new(),
            next_model: String::new(),
            plan: Vec::new(),
        }
    }

    fn start(&mut self) {
        if self.thread.is_some() {
            return self.think(Thought::Ready);
        }
        if self.child.is_some() {
            return;
        }
        let Some(program) = &self.program else {
            let why = "Codex is not installed. Install the ChatGPT app or Codex, then try again.";
            return self.think(Thought::Failed(why.into()));
        };
        let mut command = self.places.command(program);
        command.arg("app-server").current_dir(&self.setup.folder);
        match fs::create_dir_all(&self.setup.folder).and_then(|()| Child::start(command, &self.queue)) {
            Ok(child) => self.child = Some(child),
            Err(why) => return self.think(Thought::Failed(format!("Codex could not be started. {why}"))),
        }
        let client = json!({"name": "eyeline", "title": "eyeline", "version": "1.0"});
        let what = json!({"clientInfo": client, "capabilities": {"experimentalApi": true}});
        self.ask("initialize", what, Asked::Initialize);
        self.send(json!({"method": "initialized"}));
        self.ask("account/read", json!({}), Asked::Login);
        self.ask("config/read", json!({}), Asked::Config);
    }

    fn tell(&mut self, message: Message) {
        if self.thread.is_none() {
            return self.early.push(message);
        }
        if self.ends_at_once {
            return self.next.push(message);
        }
        self.is_stopped = false;
        self.change_over();
        let before = self.before();
        let (picture, note) = self.sight.with(&message.text, message.picture.as_deref());
        self.past.hear(&message.text);
        let words = before + &self.briefing.words(&message.text) + note + &self.watches.list();
        let mut input = vec![said(&words)];
        if let Some(picture) = picture {
            input.push(json!({"type": "image", "url": format!("data:image/jpeg;base64,{picture}")}));
        }
        self.start_turn(json!({"input": input}));
    }

    /// What was before, if the AI does not know it any more.
    fn before(&mut self) -> String {
        if std::mem::take(&mut self.is_new) { self.past.text() } else { String::new() }
    }

    /// Whether nobody needs any more what was seen in this conversation.
    fn can_leave(&self) -> bool {
        self.turn.is_none()
            && !self.is_beginning
            && !self.is_stopped
            && self.background.is_empty()
            && self.waiting.is_empty()
            && self.questions.is_empty()
            && !self.past.is_asking()
    }

    /// Ask for a new conversation, when this one is long or has the wrong model. Nobody waits for it.
    fn prepare(&mut self) {
        let is_long = self.length.is_some_and(|(first, now)| now.saturating_sub(first) >= LONG);
        let is_wanted = is_long || self.model != self.wanted_model();
        if is_wanted && self.thread.is_some() && !self.prepares && self.spare.is_none() && self.can_leave() {
            self.prepares = true;
            self.open_thread(Asked::Anew);
        }
    }

    /// To the new conversation, if it is ready and this one can end.
    fn change_over(&mut self) {
        if !self.can_leave() {
            return;
        }
        let Some(spare) = self.spare.take() else { return };
        let old = self.thread.replace(spare);
        self.model.clone_from(&self.next_model);
        // Nobody listens to the old one any more, so that Codex ends it and what it has started.
        self.ask("thread/unsubscribe", json!({"threadId": old}), Asked::Nothing);
        self.length = None;
        self.is_new = true;
        self.sight.is_forgotten();
    }

    fn answer(&mut self, id: &str, allow: bool) {
        if let Some(request) = self.questions.remove(id) {
            self.send(json!({"id": request, "result": {"decision": if allow { "accept" } else { "decline" }}}));
        }
    }

    /// Also ends the commands of this answer. What already went on in the background goes on.
    fn interrupt(&mut self) {
        self.briefing.rests = None;
        self.early.clear();
        self.next.clear();
        self.is_holding = false;
        self.waiting.clear();
        self.past.cut();
        self.is_stopped = true;
        self.end();
        self.think(Thought::Done);
    }

    fn end(&mut self) {
        let (Some(thread), Some(turn)) = (self.thread.clone(), self.turn.take()) else {
            self.ends_at_once = self.is_beginning;
            return;
        };
        self.ask("turn/interrupt", json!({"threadId": thread, "turnId": turn}), Asked::Nothing);
        let (ended, going_on): (HashMap<_, _>, _) = self.running.drain().partition(|(_, command)| command.turn == turn);
        self.running = going_on;
        for command in ended.into_values() {
            if let Some(process) = command.process {
                let what = json!({"threadId": thread, "processId": process});
                self.ask("thread/backgroundTerminals/terminate", what, Asked::Nothing);
            }
        }
    }

    fn hold(&mut self) {
        let can_wait = self.thread.is_some() && self.turn.is_none() && !self.is_beginning;
        self.is_holding |= can_wait;
        self.think(Thought::Holds(can_wait));
    }

    fn release(&mut self) {
        self.is_holding = false;
        for (_, answer) in std::mem::take(&mut self.waiting) {
            self.send(answer);
        }
    }

    /// For what the person is never asked. It goes on at once, or when they have finished their sentence.
    fn go_on(&mut self, request: Value, yes: Value) {
        let (id, answer) = (name(&request), json!({"id": request, "result": yes}));
        if self.is_holding { self.waiting.push((id, answer)) } else { self.send(answer) }
    }

    /// The answer that nobody wanted is gone.
    fn tell_next(&mut self) {
        self.ends_at_once = false;
        for message in std::mem::take(&mut self.next) {
            self.tell(message);
        }
    }

    fn stop(&mut self) {
        self.child = None;
        // After a failure too it knows what was before.
        (self.length, self.spare, self.prepares, self.is_new) = (None, None, false, !self.past.is_empty());
        self.sight.is_forgotten();
        self.asked.clear();
        self.thread = None;
        self.turn = None;
        self.early.clear();
        self.next.clear();
        self.is_beginning = false;
        self.ends_at_once = false;
        self.is_holding = false;
        self.waiting.clear();
        self.running.clear();
        self.watches.clear();
        self.changes.clear();
        self.noted.clear();
        self.count_background();
        for (id, _) in std::mem::take(&mut self.questions) {
            self.think(Thought::AskedNoMore(id));
        }
    }

    // To Codex

    fn open_thread(&mut self, asked: Asked) {
        let is_first = matches!(asked, Asked::Thread);
        let instructions =
            if is_first { self.briefing.start(Hands::One) } else { self.briefing.start_again(Hands::One) };
        self.next_model = self.wanted_model();
        if is_first {
            self.model.clone_from(&self.next_model);
        }
        let mut what = json!({
            "cwd": self.setup.folder,
            "ephemeral": true,
            "model": self.next_model,
            "baseInstructions": instructions,
            "developerInstructions": NOTES,
            "approvalPolicy": "on-request",
            "approvalsReviewer": "user",
            "config": self.settings(self.config["mcp_servers"].as_object()),
        });
        if self.lacks_commands {
            what["sandbox"] = json!("read-only");
            // Already the wish for them makes every answer fail there.
            what["config"]["permissions"] = json!({});
            what["developerInstructions"] = json!(format!("{NOTES}{NO_COMMANDS}"));
            for commands in ["shell_tool", "unified_exec"] {
                what["config"]["features"][commands] = json!(false);
            }
        } else {
            what["permissions"] = json!("eyeline-bar");
        }
        self.ask("thread/start", what, asked);
    }

    fn wanted_model(&self) -> String {
        if self.saves { SMALL_CODEX.into() } else { self.setup.model.clone() }
    }

    fn opened(&mut self, thread: &Value) {
        self.thread = thread["id"].as_str().map(Into::into);
        self.think(Thought::Ready);
        for message in std::mem::take(&mut self.early) {
            self.tell(message);
        }
    }

    /// Goes before the person's own config.toml, for this conversation only.
    fn settings(&self, their_servers: Option<&Map<String, Value>>) -> Value {
        let theirs = their_servers.into_iter().flat_map(Map::keys);
        let mut servers: Map<_, _> = theirs.map(|name| (name.clone(), json!({"enabled": false}))).collect();
        let eyeline = json!({
            "command": self.setup.eyeline,
            "args": ["mcp"],
            "env": {"EYELINE_SEES": "1", "EYELINE_WAITS": self.watches.folder},
            "enabled": true,
            "default_tools_approval_mode": "approve",
            // Comes to `asks`. Were it approved from the start, half a sentence could set it off.
            "tools": {"act": {"approval_mode": "prompt"}},
            // Else it must search for the tools before it can use them, which takes a second.
            "omit_tools_from": ["deferred", "code_mode"],
        });
        servers.insert("eyeline".into(), eyeline);
        let unwanted = [
            "apps",
            "goals",
            "hooks",
            "image_generation",
            "memories",
            "plugins",
            "shell_snapshot",
            "tool_suggest",
            "view_image",
        ];
        let memory = self.setup.memory.display().to_string();
        json!({
            "mcp_servers": servers,
            "model_reasoning_effort": "low",
            "web_search": "live",
            "notify": [],
            "agents": {"enabled": false},
            "features": unwanted.map(|name| (name.to_owned(), json!(false))).into_iter().collect::<Map<_, _>>(),
            "skills": {"include_instructions": false, "bundled": {"enabled": false}},
            "tools": {"experimental_request_user_input": {"enabled": false}},
            "permissions": {"eyeline-bar": {"filesystem": {
                ":minimal": "read", ":workspace_roots": {".": "read"}, memory: "read",
            }}},
        })
    }

    /// While it is busy, Codex adds this to the answer that it is working on.
    fn start_turn(&mut self, mut what: Value) {
        what["threadId"] = json!(self.thread);
        self.is_beginning = self.turn.is_none();
        self.ask("turn/start", what, Asked::Turn);
    }

    fn ask(&mut self, method: &str, params: Value, asked: Asked) {
        self.last_id += 1;
        self.asked.insert(self.last_id, asked);
        self.send(json!({"id": self.last_id, "method": method, "params": params}));
    }

    fn send(&self, line: Value) {
        if let Some(child) = &self.child {
            child.write(&line);
        }
    }

    // From Codex

    fn answered(&mut self, asked: Asked, reply: &Value) {
        match asked {
            Asked::Login if reply["requiresOpenaiAuth"] == true && !reply["account"].is_object() => {
                self.end_with(Thought::SignedOut);
            }
            Asked::Config => {
                self.config = reply["config"].clone();
                self.open_thread(Asked::Thread);
            }
            Asked::Anew => {
                self.prepares = false;
                self.spare = reply["thread"]["id"].as_str().map(Into::into);
            }
            Asked::Thread => self.opened(&reply["thread"]),
            _ => {}
        }
    }

    fn refused(&mut self, asked: Asked, why: &str) {
        match asked {
            // Then this one goes on, and it is not asked again.
            Asked::Nothing | Asked::Anew => {}
            Asked::Turn => {
                self.is_beginning = false;
                self.tell_next();
                self.think(Thought::Failed(format!("Codex says: {why}")));
            }
            Asked::Thread if !self.lacks_commands && why.contains("sandbox") => {
                self.lacks_commands = true;
                self.ask("config/read", json!({}), Asked::Config);
            }
            Asked::Initialize | Asked::Login | Asked::Config | Asked::Thread => {
                self.fail(format!("Codex could not be started. {why}"));
            }
        }
    }

    fn told(&mut self, method: &str, params: &Value) {
        let item = &params["item"];
        // What still comes from an answer that was interrupted is not for the person.
        let is_current = self.is_current(params);
        match method {
            "turn/started" => {
                self.turn = params["turn"]["id"].as_str().map(Into::into);
                self.has_spoken = false;
                self.is_beginning = false;
                if self.ends_at_once {
                    self.end();
                    self.tell_next();
                }
            }
            "turn/completed" => {
                if self.turn.is_some() && params["turn"]["id"].as_str() == self.turn.as_deref() {
                    self.finish(&params["turn"]);
                }
            }
            "item/started" if is_current => self.begin(item),
            "item/completed" if item["type"] == "commandExecution" => self.end_command(item),
            "item/completed" if item["type"] == "mcpToolCall" => {
                if item["status"] == "failed" || item["result"]["isError"] == true {
                    self.past.failed();
                }
                for part in list(&item["result"]["content"]) {
                    self.past.read(text(&part["text"]));
                }
                if self.watches.collect() {
                    self.count_background();
                }
            }
            "item/agentMessage/delta" if is_current => {
                self.has_spoken = true;
                self.past.say(text(&params["delta"]));
                self.think(Thought::Saying(text(&params["delta"]).into()));
            }
            "thread/tokenUsage/updated" if params["threadId"].as_str() == self.thread.as_deref() => {
                let last = &params["tokenUsage"]["last"];
                if let Some(now) = last["inputTokens"].as_u64() {
                    self.length = Some((self.length.map_or(now, |(first, _)| first), now));
                }
            }
            "account/rateLimits/updated" => self.read_plan(&params["rateLimits"]),
            "error" if is_current && params["willRetry"] == true => {
                self.think(Thought::Doing("Connecting again".into()));
            }
            "serverRequest/resolved" => {
                let id = name(&params["requestId"]);
                self.waiting.retain(|(waiting, _)| *waiting != id);
                if self.questions.remove(&id).is_some() {
                    self.think(Thought::AskedNoMore(id));
                }
            }
            _ => {}
        }
    }

    fn read_plan(&mut self, limits: &Value) {
        let window = |name: &str| {
            let window = &limits[name];
            let hours = window["windowDurationMins"].as_u64()? / 60;
            let used = window["usedPercent"].as_f64()?;
            Some(Window { hours: hours.try_into().ok()?, used, until: window["resetsAt"].as_u64() })
        };
        let plan: Vec<_> = [window("primary"), window("secondary")].into_iter().flatten().collect();
        if !plan.is_empty() && plan != self.plan {
            self.plan.clone_from(&plan);
            self.think(Thought::Plan(plan));
        }
    }

    /// Whether this belongs to the answer that the person waits for.
    fn is_current(&self, params: &Value) -> bool {
        self.turn.is_some() && params["turnId"].as_str() == self.turn.as_deref()
    }

    fn finish(&mut self, ended: &Value) {
        self.turn = None;
        self.changes.clear();
        self.noted.clear();
        self.count_background();
        let status = text(&ended["status"]);
        self.briefing.ended(status == "completed", self.background.is_empty());
        let error = &ended["error"];
        if status == "failed" && error["codexErrorInfo"] == "unauthorized" {
            return self.end_with(Thought::SignedOut);
        }
        if status == "failed" {
            // For a used up plan it says so, and when it will go on.
            return self.think(Thought::Failed(format!("Codex says: {}", text(&error["message"]))));
        }
        self.think(Thought::Done);
        if status == "completed" {
            self.past.ended();
            self.prepare();
        }
        let has_time = !self.is_stopped && self.briefing.wants_note();
        self.briefing.rests = has_time.then(|| Instant::now() + QUIET);
    }

    fn begin(&mut self, item: &Value) {
        let (Some(id), Some(turn)) = (item["id"].as_str(), self.turn.clone()) else { return };
        let doing = match text(&item["type"]) {
            "agentMessage" => {
                if self.has_spoken {
                    self.past.say(" ");
                    self.think(Thought::Saying("\n".into()));
                }
                return;
            }
            "commandExecution" => {
                let process = item["processId"].as_str().map(Into::into);
                self.running.insert(id.into(), RunningCommand { turn, line: line(item), process });
                let actions = list(&item["commandActions"]);
                let is_reading = !actions.is_empty() && actions.iter().all(|action| action["type"] != "unknown");
                if !is_reading {
                    self.briefing.did(1);
                    self.past.did("Bash", &json!({"command": line(item)}));
                }
                if is_reading { "Reading files" } else { "Running a command" }.into()
            }
            "fileChange" => {
                let files = list(&item["changes"]);
                self.changes.insert(id.into(), describe(files));
                if files.iter().all(|change| self.is_note(change)) {
                    self.noted.insert(id.into());
                    "Making a note".into()
                } else {
                    self.briefing.did(1);
                    for change in files {
                        self.past.did("Write", &json!({"file_path": change["path"]}));
                    }
                    "Changing files".into()
                }
            }
            "webSearch" => "Searching the web".into(),
            "mcpToolCall" => {
                let (tool, input) = (text(&item["tool"]), &item["arguments"]);
                if tool == "act" {
                    self.briefing.did(words::count(input));
                }
                self.past.did(tool, input);
                words::eyeline(tool, input)
            }
            _ => return,
        };
        self.think(Thought::Doing(doing));
    }

    fn is_note(&self, change: &Value) -> bool {
        let mut paths =
            [&change["path"], &change["kind"]["move_path"]].into_iter().filter_map(Value::as_str).peekable();
        paths.peek().is_some() && paths.all(|path| self.briefing.memory.holds(path))
    }

    fn end_command(&mut self, item: &Value) {
        let Some(command) = self.running.remove(text(&item["id"])) else { return };
        if Some(&command.turn) == self.turn.as_ref() {
            return;
        }
        self.count_background();
        let printed = text(&item["aggregatedOutput"]);
        let from = printed.char_indices().rev().nth(7999).map_or(0, |(at, _)| at);
        let code = item["exitCode"].as_i64().map_or("unknown".into(), |code| code.to_string());
        let output = format!(
            "This command has finished with exit code {code}: {}\nIt printed:\n{}",
            command.line,
            &printed[from..]
        );
        self.bring("finished_command", &output);
    }

    /// Something that it has begun is over, and nobody has said anything.
    fn bring(&mut self, name: &str, output: &str) {
        let result = json!({"name": name, "namespace": null, "output": output});
        self.start_turn(json!({"input": [], "toolOutput": result}));
    }

    /// A command, or something that Eyeline watches.
    fn stop_task(&mut self, id: &str) {
        if self.watches.end(id).is_none()
            && let Some(command) = self.running.get(id)
            && let (Some(process), Some(thread)) = (command.process.clone(), self.thread.clone())
        {
            let what = json!({"threadId": thread, "processId": process});
            self.ask("thread/backgroundTerminals/terminate", what, Asked::Nothing);
        }
        self.count_background();
    }

    fn asks(&mut self, method: &str, params: &Value, request: Value) {
        let is_act = method == "mcpServer/elicitation/request"
            && params["serverName"] == "eyeline"
            && params["_meta"]["codex_approval_kind"] == "mcp_tool_call";
        // From an answer that was interrupted: it wants to do what nobody has said.
        let is_unwanted = !self.is_current(params);
        if is_act {
            if is_unwanted {
                return self.send(json!({"id": request, "result": {"action": "decline", "content": null}}));
            }
            return self.go_on(request, json!({"action": "accept", "content": null}));
        }
        let item = text(&params["itemId"]);
        let root = params["grantRoot"].as_str();
        let what = match method {
            "item/fileChange/requestApproval" | "item/commandExecution/requestApproval" if is_unwanted => {
                return self.send(json!({"id": request, "result": {"decision": "decline"}}));
            }
            "item/fileChange/requestApproval" if root.is_none() && self.noted.contains(item) => {
                return self.go_on(request, json!({"decision": "accept"}));
            }
            "item/fileChange/requestApproval" => self.changes.get(item).map(|what| match root {
                // One yes can stand for more than this change.
                Some(root) => format!("{what}\nAnd change anything else in {root}"),
                None => what.clone(),
            }),
            "item/commandExecution/requestApproval" if params["kind"] == "command" && params["command"].is_string() => {
                Some(format!("Run a command: {}", line(params)))
            }
            _ => None,
        };
        let Some(mut what) = what else {
            let why = "The person cannot be asked this here, so the answer is no.";
            return self.send(json!({"id": request, "error": {"code": -32601, "message": why}}));
        };
        if let Some(reason) = params["reason"].as_str() {
            what += &format!("\nCodex says: {reason}");
        }
        let id = name(&request);
        self.questions.insert(id.clone(), request);
        self.think(Thought::Asks { id, what });
    }

    fn count_background(&mut self) {
        let commands = self.running.iter().filter(|(_, command)| Some(&command.turn) != self.turn.as_ref());
        let commands = commands.map(|(id, command)| Task { id: id.clone(), name: format!("Running {}", command.line) });
        let mut all: Vec<Task> = commands.chain(self.watches.tasks()).collect();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        if all != self.background {
            self.background.clone_from(&all);
            self.think(Thought::Background(all));
        }
    }

    fn fail(&mut self, reason: String) {
        self.end_with(Thought::Failed(reason));
    }

    fn end_with(&mut self, thought: Thought) {
        self.stop();
        self.think(thought);
    }

    fn think(&self, thought: Thought) {
        (self.tell)(thought);
    }
}

impl Adapter for Codex {
    fn order(&mut self, order: Order) {
        match order {
            Order::Start => self.start(),
            Order::Tell { text, picture } => self.tell(Message { text, picture }),
            Order::Answer { id, allow } => self.answer(&id, allow),
            Order::Interrupt => self.interrupt(),
            Order::StopTask(id) => self.stop_task(&id),
            Order::Hold => self.hold(),
            Order::Wait => self.is_holding |= self.thread.is_some(),
            Order::Release => self.release(),
            Order::WorksAlone(alone) => self.briefing.works_alone = alone,
            Order::SignIn => self.login.open(&self.places, self.program.as_ref(), &["login"]),
            Order::CancelSignIn => self.login.close(),
            Order::SavesUsage(saves) => {
                self.saves = saves;
                self.prepare();
            }
        }
    }

    fn rests(&self) -> Option<Instant> {
        self.briefing.rests
    }

    fn quiet(&mut self) {
        let note = self.before() + self.briefing.note();
        if self.turn.is_none() && !self.is_beginning {
            self.start_turn(json!({"input": [said(&note)]}));
        }
    }

    fn hear(&mut self, said: Value) {
        match (said["method"].as_str(), said.get("id")) {
            (Some(method), Some(request)) => self.asks(method, &said["params"], request.clone()),
            (Some(method), None) => self.told(method, &said["params"]),
            (None, Some(id)) => {
                let Some(asked) = id.as_u64().and_then(|id| self.asked.remove(&id)) else { return };
                match said.get("error") {
                    Some(why) => self.refused(asked, text(&why["message"])),
                    None => self.answered(asked, &said["result"]),
                }
            }
            (None, None) => {}
        }
    }

    fn ready(&mut self, id: &str, said: &str) {
        if let Some(name) = self.watches.end(id) {
            self.count_background();
            self.bring("tell_me_when", &watch::news(&name, said));
        }
    }

    fn signed_in(&mut self, is_in: bool) {
        self.login.close();
        self.think(Thought::SignedIn(is_in));
    }

    fn ended(&mut self) {
        let terminal = System::THIS.terminal();
        self.fail(format!(
            "Codex has stopped by itself. Try again. If it stops again, type codex in {terminal} to see why."
        ));
    }
}

fn said(words: &str) -> Value {
    json!({"type": "text", "text": words, "text_elements": []})
}

/// How the person's answer names a request, which Codex numbers.
fn name(request: &Value) -> String {
    request.as_str().map_or_else(|| request.to_string(), Into::into)
}

/// The command without the shell that Codex wraps around it. All that will run stays visible.
fn line(item: &Value) -> String {
    let command = text(&item["command"]);
    inside_shell(command).unwrap_or(command).into()
}

/// What stands between the quotes of `/bin/zsh -lc '...'`.
fn inside_shell(command: &str) -> Option<&str> {
    let (shell, rest) = command.split_once(' ')?;
    if !shell.starts_with('/') || shell.contains(char::is_whitespace) {
        return None;
    }
    let quoted = rest.strip_prefix("-lc ").or_else(|| rest.strip_prefix("-c "))?;
    let quote = quoted.chars().next().filter(|first| *first == '"' || *first == '\'')?;
    quoted.strip_prefix(quote)?.strip_suffix(quote)
}

fn describe(changes: &[Value]) -> String {
    let describe = |change: &Value| {
        let diff = change["diff"].as_str().map(|diff| format!(":\n{}", shortened(diff))).unwrap_or_default();
        let path = words::file(text(&change["path"]));
        match (text(&change["kind"]["type"]), change["kind"]["move_path"].as_str()) {
            ("add", _) => format!("Create the file {path}{diff}"),
            ("delete", _) => format!("Delete the file {path}"),
            (_, Some(target)) => format!("Change the file {path} and move it to {}{diff}", words::file(target)),
            _ => format!("Change the file {path}{diff}"),
        }
    };
    changes.iter().map(describe).collect::<Vec<_>>().join("\n")
}

#[cfg(all(test, unix))]
mod tests;
