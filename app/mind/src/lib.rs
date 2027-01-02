//! Every AI that Eyeline can use: Claude Code, Codex, and all programs that speak the Agent Client Protocol. Each one is the
//! person's own program with their own login. This finds it, starts it as one long conversation, gives it Eyeline's eyes and
//! hands, and asks the person before it does anything else.
//!
//! The same is in the program `eyeline-mind`, for the eye on the Mac, which is written in Swift.

mod accounts;
mod acp;
mod agents;
mod brake;
mod briefing;
mod child;
mod claude;
mod codex;
mod early;
mod find;
mod hands;
mod kept;
mod lines;
mod login;
mod memory;
mod models;
mod past;
mod rest;
mod running;
mod shown;
mod sight;
mod skills;
mod spent;
mod system;
mod talk;
mod tasks;
#[cfg(all(test, unix))]
mod testing;
mod turns;
mod watch;
mod words;

use agents::Agent;
use find::{Places, Program};
use parts::{Mind, Model, Provider, Tell, Thought};
use running::Running;
use std::path::{Path, PathBuf};
use system::System;

/// What a conversation needs.
#[derive(Clone, Debug)]
pub struct Setup {
    /// What the AI's program calls it. Empty: the first of the provider's models.
    pub model: String,
    /// The program `eyeline`, for its eyes and hands.
    pub eyeline: PathBuf,
    /// Where it works, a folder of Eyeline's own. Files anywhere else need the person's yes.
    pub folder: PathBuf,
    /// Its notes, which it reads and writes without a question.
    pub memory: PathBuf,
}

/// The conversation with an AI, which begins with `Order::Start`. Its program ends when this is dropped. None when there is
/// no such provider.
///
/// `program:` and a command line stand for a program of the person's own that speaks the Agent Client Protocol.
///
/// Every `Order::Hold` gets one `Thought::Holds`, and every `Order::Interrupt` one `Thought::Done` at once.
pub fn open(provider: &str, mut setup: Setup, tell: Tell<Thought>) -> Option<Box<dyn Mind + Send>> {
    let places = Places::all();
    let first = |models: Vec<Model>| models.into_iter().next().map(|model| model.id).unwrap_or_default();
    let running = match provider {
        "claude" => {
            if setup.model.is_empty() {
                setup.model = first(models::of_claude());
            }
            let program = places.find("claude");
            let settings = system::home().join(".claude/settings.json");
            Running::start(|queue| claude::Claude::new(queue, tell, setup, places, program, settings))
        }
        "codex" => {
            if setup.model.is_empty() {
                setup.model = first(models::of_codex());
            }
            let program = places.find("codex");
            Running::start(|queue| codex::Codex::new(queue, tell, setup, places, program))
        }
        other => {
            let agent = agents::with(other)?;
            let program = program(&places, &agent);
            Running::start(|queue| acp::Acp::new(queue, tell, setup, places, agent, program))
        }
    };
    Some(Box::new(running))
}

/// How this program is started by an AI's program that wants the picture of a tool's answer, and its answer to that. See `shown`.
pub use shown::WORD as SHOWS_PICTURE;

/// `about`: all that it is told.
pub fn shows_picture(about: &str) -> String {
    shown::picture(about).to_string()
}

/// Another AI that the person is signed in to, so that it can go on at once. It asks the programs of the usual ones, which can
/// take some seconds, and sends no message to an AI.
pub fn signed_in(besides: &str) -> Option<Provider> {
    let id = login::elsewhere(&Places::all(), besides)?;
    providers().into_iter().find(|provider| provider.id == id)
}

/// Every AI that Eyeline knows, those on this computer first. It only looks, and starts none of them.
pub fn providers() -> Vec<Provider> {
    let places = Places::all();
    let provider = |id: &str, name: &str, site: &str, models| Provider {
        id: id.into(),
        name: name.into(),
        installed: places.find(id).is_some(),
        site: site.into(),
        login: agents::OPENS.into(),
        models,
    };
    let mut all = vec![
        provider("claude", "Claude", "https://claude.com/claude-code", models::of_claude()),
        provider("codex", "ChatGPT", "https://chatgpt.com/codex", models::of_codex()),
    ];
    for agent in agents::all() {
        let installed = program(&places, &agent).is_some();
        let login = agent.how_to_log_in(System::THIS);
        let models = models::of_agent(&agent);
        // Whoever has the app Antigravity would not know what else to get.
        let name = agent.download.filter(|_| !installed).map_or(agent.name, Into::into);
        all.push(Provider { id: agent.id, name, installed, site: agent.site, login, models });
    }
    all.sort_by_key(|one| !one.installed);
    all
}

/// The models of one provider, the first one the default. This asks the program itself where it can tell, which can take
/// some seconds. It sends no message to an AI. None when there is no such provider.
pub fn models(provider: &str) -> Option<Vec<Model>> {
    let places = Places::all();
    Some(match provider {
        "claude" => models::of_claude(),
        "codex" => models::ask_codex(&places).unwrap_or_else(models::of_codex),
        other => {
            let agent = agents::with(other)?;
            models::ask_agent(&places, &agent).unwrap_or_else(|| models::of_agent(&agent))
        }
    })
}

/// By its name, or where the person says it is.
fn program(places: &Places, agent: &Agent) -> Option<Program> {
    let path = Path::new(&agent.program);
    if let Ok(rest) = path.strip_prefix("~") {
        return places.program(&system::home().join(rest));
    }
    if path.is_absolute() { places.program(path) } else { places.find(&agent.program) }
}
