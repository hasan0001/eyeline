//! Which models the person can choose from.

use crate::acp::{self, Offers};
use crate::agents::{self, Agent};
use crate::child::Ends;
use crate::find::Places;
use crate::kept;
use crate::system;
use crate::talk::Talk;
use crate::words::{list, text};
use parts::Model;
use serde_json::json;
use std::env;
use std::time::Duration;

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

/// For all of it, when usage is saved.
pub(crate) const SMALL_CLAUDE: &str = "claude-haiku-5-5";
pub(crate) const SMALL_CODEX: &str = "gpt-6-luna";

/// How much a model of Codex thinks. In a practice day of 80 sentences the small one pressed about 10 things that nobody had asked for
/// at "medium" ("Is the render done?" started another one), and 2 at "high". It cost the same, and half a second more. Claude's small
/// model needs none of that.
pub(crate) fn effort(model: &str) -> &'static str {
    if model == SMALL_CODEX { "high" } else { "low" }
}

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

/// What the person has set in the program itself, or the quickest one where Eyeline knows it.
pub(crate) fn of_agent(agent: &Agent) -> Vec<Model> {
    if agent.small.is_some() {
        return vec![model("", "Gemini Helium, the quickest")];
    }
    vec![model("", &format!("What is set in {}", agent.name))]
}

/// Asks Codex, which knows what the person's plan includes.
pub(crate) fn ask_codex(places: &Places) -> Option<Vec<Model>> {
    let mut command = places.command(&places.find("codex")?);
    command.arg("app-server");
    let (mut codex, _) = Talk::start(command, Ends::All, LIMIT)?;
    let client = json!({"name": "eyeline", "title": "eyeline", "version": "1.0"});
    codex.ask("initialize", json!({"clientInfo": client}))?.ok()?;
    codex.tell(&json!({"method": "initialized"}));
    let reply = codex.ask("model/list", json!({"limit": 100}))?.ok()?;
    let shown = list(&reply["data"]).iter().filter(|one| one["hidden"] != true);
    let all: Vec<_> = shown.map(|one| model(text(&one["model"]), text(&one["displayName"]))).collect();
    // Eyeline's own first choice stays the first one, for as long as there is this model.
    let first = &of_codex()[0].id;
    let (first, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|one| one.id == *first);
    Some([first, rest].concat()).filter(|all| !all.is_empty())
}

pub(crate) fn ask_agent(places: &Places, agent: &Agent) -> Option<Vec<Model>> {
    let program = places.find(&agent.program)?;
    let mut command = places.command(&program);
    command.args(&agent.arguments).envs(agent.environment.iter().map(|(name, value)| (name, value)));
    if agent.id == "opencode" {
        command.env("OPENCODE_CONFIG_CONTENT", agents::opencode_settings(&agents::opencode_folder())?);
    }
    if agent.id == "gemini" {
        // Whoever is signed out would see its page open without having asked for it.
        command.env("NO_BROWSER", "true");
    }
    let (mut talk, _) = Talk::start(command, Ends::All, LIMIT)?;
    let hello = talk.ask("initialize", acp::hello())?.ok()?;
    let has_options = hello["agentCapabilities"]["sessionCapabilities"]["options"].is_object();
    let folder = env::temp_dir();
    let session = if has_options {
        talk.ask("session/options", json!({"cwd": folder}))?
    } else {
        talk.ask("session/new", json!({"cwd": folder, "mcpServers": []}))?
    }
    .ok()?;
    if agent.keeps {
        drop(talk);
        kept::forget(&system::home(), places, &program, text(&session["sessionId"]));
    }
    let (Offers::Option { all, .. } | Offers::Old { all, .. }) = acp::offers(&session, "model") else { return None };
    let is_first = |id: &str| agent.small.as_ref().is_some_and(|small| small.model == id);
    let theirs = all.iter().filter(|(id, _)| !is_first(id)).map(|(id, name)| model(id, name));
    Some(of_agent(agent).into_iter().chain(theirs).collect())
}
