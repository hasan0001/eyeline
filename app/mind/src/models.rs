//! Which models the person can choose from.

use crate::acp::{self, Offers};
use crate::agents::{self, Agent};
use crate::child::Child;
use crate::find::Places;
use crate::running::Event;
use crate::words::{list, text};
use parts::Model;
use serde_json::{Value, json};
use std::env;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// Somebody waits for the list.
const LIMIT: Duration = Duration::from_secs(10);

fn model(id: &str, name: &str) -> Model {
    Model { id: id.into(), name: name.into() }
}

/// The first one is used until the person chooses.
pub(crate) fn of_claude() -> Vec<Model> {
    vec![
        model("claude-sonnet-5-6", "Sonnet 5.6"),
        model("claude-opus-5-6", "Opus 5.6"),
        model("claude-fable-5-2", "Fable 5.2"),
        model("claude-haiku-5-5", "Haiku 5.5"),
    ]
}

/// For the talk, when the person wants to save usage.
pub(crate) const SMALL_CLAUDE: &str = "claude-haiku-5-5";
pub(crate) const SMALL_CODEX: &str = "gpt-6-luna";

pub(crate) fn of_codex() -> Vec<Model> {
    vec![
        model("gpt-6.1-terra", "GPT-6.1 Terra"),
        model("gpt-6.3-astra", "GPT-6.3 Astra"),
        model("gpt-6.2-astra", "GPT-6.2 Astra"),
        model("gpt-6.2-sol", "GPT-6.2 Sol"),
        model("gpt-6.1-sol", "GPT-6.1 Sol"),
        model("gpt-6-luna", "GPT-6 Luna"),
    ]
}

/// What the person has set in the program itself.
pub(crate) fn of_agent(agent: &Agent) -> Vec<Model> {
    vec![model("", &format!("What is set in {}", agent.name))]
}

/// Asks Codex, which knows what the person's plan includes.
pub(crate) fn ask_codex(places: &Places) -> Option<Vec<Model>> {
    let mut command = places.command(&places.find("codex")?);
    command.arg("app-server");
    let mut codex = Talk::start(command)?;
    let client = json!({"name": "eyeline", "title": "eyeline", "version": "1.0"});
    codex.ask("initialize", json!({"clientInfo": client}))?;
    codex.child.write(&json!({"method": "initialized"}));
    let reply = codex.ask("model/list", json!({"limit": 100}))?;
    let shown = list(&reply["data"]).iter().filter(|one| one["hidden"] != true);
    let all: Vec<_> = shown.map(|one| model(text(&one["model"]), text(&one["displayName"]))).collect();
    // Eyeline's own first choice stays the first one, for as long as there is this model.
    let first = &of_codex()[0].id;
    let (first, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|one| one.id == *first);
    Some([first, rest].concat()).filter(|all| !all.is_empty())
}

pub(crate) fn ask_agent(places: &Places, agent: &Agent) -> Option<Vec<Model>> {
    let mut command = places.command(&places.find(&agent.program)?);
    command.args(&agent.arguments).envs(agent.environment.iter().map(|(name, value)| (name, value)));
    if agent.id == "opencode" {
        command.env("OPENCODE_CONFIG_CONTENT", agents::opencode_settings(&agents::opencode_folder())?);
    }
    let mut talk = Talk::start(command)?;
    let hello = talk.ask("initialize", acp::hello())?;
    let has_options = hello["agentCapabilities"]["sessionCapabilities"]["options"].is_object();
    let folder = env::temp_dir();
    let session = if has_options {
        talk.ask("session/options", json!({"cwd": folder}))?
    } else {
        talk.ask("session/new", json!({"cwd": folder, "mcpServers": []}))?
    };
    let (Offers::Option { all, .. } | Offers::Old { all, .. }) = acp::offers(&session, "model") else { return None };
    let theirs = all.iter().map(|(id, name)| model(id, name));
    Some(of_agent(agent).into_iter().chain(theirs).collect())
}

/// A short conversation of questions and answers with a program.
struct Talk {
    child: Child,
    queue: Receiver<Event>,
    last_id: u64,
    end: Instant,
}

impl Talk {
    fn start(mut command: Command) -> Option<Talk> {
        let (sender, queue) = mpsc::channel();
        command.current_dir(env::temp_dir());
        let child = Child::start(command, &sender).ok()?;
        Some(Talk { child, queue, last_id: 0, end: Instant::now() + LIMIT })
    }

    /// None when it refuses, ends or takes too long.
    fn ask(&mut self, method: &str, params: Value) -> Option<Value> {
        self.last_id += 1;
        self.child.write(&json!({"jsonrpc": "2.0", "id": self.last_id, "method": method, "params": params}));
        loop {
            let left = self.end.saturating_duration_since(Instant::now());
            let Event::Said(_, mut said) = self.queue.recv_timeout(left).ok()? else { return None };
            if said["id"] == self.last_id && said["method"].is_null() {
                return said.get_mut("result").map(Value::take);
            }
        }
    }
}
