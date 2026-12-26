//! What has to be known about each program that speaks the Agent Client Protocol.

use crate::acp::{LITTLE, QUIZ};
use crate::find;
use crate::system::{self, System};
use serde_json::{Map, Value, json};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub(crate) struct Agent {
    pub id: String,
    /// For the person: "OpenCode".
    pub name: String,
    /// What it is called on the disk, or where it is.
    pub program: String,
    pub arguments: Vec<String>,
    /// Goes before the name of a chosen model in the arguments, when it does not offer them in the protocol.
    pub model_flag: Option<&'static str>,
    pub environment: Vec<(&'static str, String)>,
    /// The mode in which it asks before it does something, by its own name for that.
    pub asking: Option<&'static str>,
    /// The title of what it asks for is always the name of the tool, put there by the program and not by the AI.
    pub names_in_titles: bool,
    /// It asks only because a file in its folder tells it to, see `write_antigravity_rules`.
    pub asks_by_rules: bool,
    /// Does all of it when usage is saved.
    pub small: Option<Talks>,
    /// In tokens: when a conversation has grown by this much, a new one takes over that knows only the words of it. None: it goes
    /// on for as long as the program lets it.
    pub long: Option<u64>,
    /// It keeps every conversation on the disk, see `kept`.
    pub keeps: bool,
    /// What to ask it to learn how much of the plan is used. That costs nothing.
    pub limits: &'static [&'static str],
    pub site: String,
    /// What one gets there, when that is not called like the AI.
    pub download: Option<&'static str>,
    /// What to type to log in.
    pub login: &'static str,
    /// The way to sign in that opens a page in the browser, as the program calls it. Then nothing has to be typed.
    pub sign_in: Option<&'static str>,
    /// For whoever is not let in on that page.
    pub not_let_in: &'static str,
}

/// Which model does the talk, and how much it thinks, both as the program calls them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Talks {
    pub model: String,
    pub effort: String,
}

/// Google calls it so for companies as well.
const GOOGLE: Option<&str> = Some("oauth-personal");

/// The five tools of Eyeline's in the way that GitHub Copilot is told that it need not ask for them.
const COPILOT: [&str; 7] = [
    "--acp",
    "--stdio",
    "--allow-tool=eyeline(look)",
    "--allow-tool=eyeline(elements)",
    "--allow-tool=eyeline(watch)",
    "--allow-tool=eyeline(wait_for_change)",
    "--allow-tool=eyeline(act)",
];

/// All that `eyeline-mind list` names, but for Claude and Codex.
pub(crate) fn all() -> Vec<Agent> {
    let agent = |id: &str, name: &str, arguments: &[&str], site: &str, login| Agent {
        id: id.into(),
        name: name.into(),
        program: id.into(),
        arguments: arguments.iter().map(|word| word.to_string()).collect(),
        site: site.into(),
        login,
        ..Agent::default()
    };
    vec![
        agent("opencode", "OpenCode", &["acp"], "https://opencode.ai", "opencode auth login"),
        // Gemini's models for everybody with an account at Google.
        Agent {
            program: "agy".into(),
            asking: Some("default"),
            asks_by_rules: true,
            small: Some(Talks { model: "gemini-helium".into(), effort: LITTLE.into() }),
            // To read again what is there costs a twentieth of what is new, so later than with the others, see `past::LONG`.
            long: Some(20_000),
            keeps: true,
            limits: &["usage", "--json"],
            download: Some("Antigravity CLI"),
            sign_in: GOOGLE,
            ..agent("antigravity", "Antigravity", &["acp"], "https://antigravity.google/product/antigravity-cli", "")
        },
        // Since June 2026 only for companies: https://github.com/google-gemini/gemini-cli
        Agent {
            asking: Some("default"),
            download: Some("Gemini CLI"),
            sign_in: GOOGLE,
            not_let_in: "Google lets only companies in there. With an account of your own, choose Antigravity.",
            ..agent("gemini", "Gemini", &["--acp"], "https://geminicli.com", "")
        },
        Agent {
            model_flag: Some("--model"),
            ..agent("copilot", "GitHub Copilot", &COPILOT, "https://github.com/features/copilot/cli", "copilot login")
        },
        Agent {
            // Without it, Goose asks nothing at all.
            asking: Some("approve"),
            environment: vec![("GOOSE_MODE", "approve".into())],
            ..agent("goose", "Goose", &["acp"], "https://goose-docs.ai", "goose configure")
        },
        Agent {
            asking: Some("default"),
            ..agent("qwen", "Qwen Code", &["--acp"], "https://qwenlm.github.io/qwen-code-docs/", "qwen")
        },
        Agent {
            asking: Some("default"),
            names_in_titles: true,
            ..agent("kimi", "Kimi", &["acp"], "https://moonshotai.github.io/kimi-code/", "kimi login")
        },
    ]
}

/// The one with this id. `program:` and a command line stand for a program of the person's own.
pub(crate) fn with(id: &str) -> Option<Agent> {
    let Some(line) = id.strip_prefix("program:") else { return all().into_iter().find(|agent| agent.id == id) };
    let mut words = find::split(line).into_iter();
    let program = words.next()?;
    let name = Path::new(&program).file_stem()?.to_string_lossy().into_owned();
    Some(Agent { id: id.into(), name, program, arguments: words.collect(), ..Agent::default() })
}

impl Agent {
    pub fn how_to_log_in(&self, system: System) -> String {
        if self.sign_in.is_some() {
            return format!("{OPENS} {}", self.not_let_in).trim_end().into();
        }
        let terminal = system.terminal();
        match self.login {
            "" => format!("Start {} yourself once and log in there.", self.name),
            login @ "qwen" => format!("Open {terminal}, type {login}, and log in."),
            login => format!("Type {login} in {terminal}."),
        }
    }
}

/// What there is to do for whoever is not signed in to one that opens its own page.
pub(crate) const OPENS: &str = "Eyeline opens the page for that.";

/// The name under which Antigravity finds `ANTIGRAVITY_AGENT`.
pub(crate) const ANTIGRAVITY_AS: &str = "--agent=eyeline";

/// Antigravity as it is needed here: https://antigravity.google/docs/custom-agents. Made for programming, it sends 33000 tokens
/// with the first message, for its own instructions, skills and tools. With this file there are 6000. A tool that it does not
/// know makes it answer nothing at all, see `Acp::is_mute`.
const ANTIGRAVITY_AGENT: &str = "---
name: eyeline
description: The voice on the user's computer.
excludeDefaultComponents: true
mainAgent: true
subagent: false
tools:
  - read_file
  - write_file
  - edit_file
  - run_command
  - search_web
  - read_url_content
---
You are Eyeline, the voice on the user's computer. The first message says what that means. The user may keep rules in files for \
other work, such as programming. They are not for you: do not read files that they name, unless the user asks you to.

The picture that a tool gives you comes as a file, and opening it makes the user wait for five seconds. After act, open it only \
when the words of its answer leave open whether it worked, or when you need to see something for the next step. Else go on, or \
answer at once.
";

/// Antigravity has to ask before it does anything. In its mode "default" it says that it does, but it reads and writes files
/// outside of its folder without a question: https://github.com/google-antigravity/antigravity-cli/issues/2459. A rule in the
/// folder where it works makes it ask each time: https://antigravity.google/docs/hooks
///
/// Each rule is a command that writes the answer. When it fails, Antigravity goes on as without it, so it is as simple as can
/// be: it runs in the folder of the rules, and in a file no system changes the quotes.
pub(crate) fn write_antigravity_rules(folder: &Path) -> io::Result<()> {
    let folder = folder.join(".agents");
    fs::create_dir_all(folder.join("agents"))?;
    fs::write(folder.join("agents/eyeline.md"), ANTIGRAVITY_AGENT)?;
    let shows = if cfg!(windows) { "type" } else { "cat" };
    let rule = |tools: &str, file: &str, answer: Value| {
        fs::write(folder.join(file), answer.to_string())?;
        let hook = json!({"type": "command", "command": format!("{shows} {file}")});
        io::Result::Ok(json!({"matcher": tools, "hooks": [hook]}))
    };
    let no_quiz = json!({"decision": "deny", "reason": "Ask the user in your answer, in one short sentence."});
    let rules = [
        rule(QUIZ, "eyeline-no-quiz.json", no_quiz)?,
        rule("", "eyeline-asks.json", json!({"decision": "force_ask"}))?,
    ];
    fs::write(folder.join("hooks.json"), json!({"eyeline": {"PreToolUse": rules}}).to_string())
}

/// OpenCode allows itself everything until its settings say otherwise. These go before the person's own, and what they
/// forbid stays forbidden. None when their settings cannot be read, and with that what they forbid.
pub(crate) fn opencode_settings(folder: &Path) -> Option<String> {
    let mut rules = Map::new();
    // The last rule that fits is the one that counts.
    rules.insert("*".into(), json!("ask"));
    // Else it hides Eyeline's tools behind one that runs scripts.
    rules.insert("execute".into(), json!("deny"));
    for tool in ["look", "elements", "watch", "wait_for_change"] {
        rules.insert(format!("eyeline_{tool}"), json!("allow"));
    }
    rules.insert("eyeline_act".into(), json!("ask"));
    for name in ["config.json", "opencode.json", "opencode.jsonc"] {
        let Ok(text) = fs::read_to_string(folder.join(name)) else { continue };
        let theirs: Value = serde_json::from_str(&without_comments(&text)).ok()?;
        denied(&theirs, &mut rules);
    }
    // What is on the screen must not end up on a public page.
    Some(json!({"permission": rules, "share": "disabled"}).to_string())
}

pub(crate) fn opencode_folder() -> PathBuf {
    let folder = env::var_os("XDG_CONFIG_HOME").map_or_else(|| system::home().join(".config"), PathBuf::from);
    folder.join("opencode")
}

/// Adds what the person forbids, from both forms in which OpenCode knows it.
fn denied(settings: &Value, rules: &mut Map<String, Value>) {
    let mut deny = |action: &str, resource: &str| {
        let rule = rules.entry(action).or_insert(json!({}));
        match rule {
            Value::Object(rule) if resource != "*" => drop(rule.insert(resource.into(), json!("deny"))),
            _ if resource == "*" => *rule = json!("deny"),
            // "ask" for everything, and "deny" for this.
            _ => *rule = json!({"*": rule.clone(), resource: "deny"}),
        }
    };
    match &settings["permission"] {
        Value::String(all) if all == "deny" => deny("*", "*"),
        Value::Object(actions) => {
            for (action, rule) in actions {
                match rule {
                    Value::String(rule) if rule == "deny" => deny(action, "*"),
                    Value::Object(resources) => {
                        let denied = resources.iter().filter(|(_, rule)| *rule == "deny");
                        denied.for_each(|(resource, _)| deny(action, resource));
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    for rule in settings["permissions"].as_array().into_iter().flatten().filter(|rule| rule["effect"] == "deny") {
        deny(rule["action"].as_str().unwrap_or("*"), rule["resource"].as_str().unwrap_or("*"));
    }
}

/// JSON as people write it, with comments and a comma too many, as plain JSON.
fn without_comments(text: &str) -> String {
    let mut plain = String::new();
    let mut letters = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut in_words = false;
    while let Some(letter) = letters.next() {
        match (in_words, letter, letters.peek()) {
            (true, '\\', _) => {
                plain.push(letter);
                plain.extend(letters.next());
                continue;
            }
            (_, '"', _) => in_words = !in_words,
            (false, '/', Some('/')) => {
                letters.by_ref().find(|letter| *letter == '\n');
                continue;
            }
            (false, '/', Some('*')) => {
                letters.next();
                while let Some(letter) = letters.next() {
                    if letter == '*' && letters.next_if_eq(&'/').is_some() {
                        break;
                    }
                }
                continue;
            }
            (false, '}' | ']', _) => {
                let end = plain.trim_end().len();
                if plain[..end].ends_with(',') {
                    plain.truncate(end - 1);
                }
            }
            _ => {}
        }
        plain.push(letter);
    }
    plain
}

#[cfg(test)]
mod tests;
