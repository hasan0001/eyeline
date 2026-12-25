//! Which AIs there are. The program `eyeline-mind` beside this one knows.

use parts::{Model, Provider, Tell};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

/// Asks on a thread of its own, since a program that looks for others may take a second. While there is no answer, the usual
/// ones are told, of which none is on this computer.
pub fn look_for(tell: Tell<Vec<Provider>>) {
    let _ = std::thread::Builder::new().name("providers".into()).spawn(move || {
        tell(ask().filter(|list| !list.is_empty()).unwrap_or_else(usual));
    });
}

/// Its place: in the same folder as this program.
pub fn program() -> Option<PathBuf> {
    let name = if cfg!(windows) { "eyeline-mind.exe" } else { "eyeline-mind" };
    let program = std::env::current_exe().ok()?.canonicalize().ok()?.with_file_name(name);
    program.is_file().then_some(program)
}

fn ask() -> Option<Vec<Provider>> {
    let mut command = Command::new(program()?);
    command.arg("list").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // No console window.
    let mut child = command.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let (send, answer) = channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut out, &mut text);
        let _ = send.send(text);
    });
    let answer = answer.recv_timeout(Duration::from_secs(20));
    if answer.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    serde_json::from_str(&answer.ok()?).ok()
}

/// What is offered when `eyeline-mind` does not answer: the same as it says when none is on this computer.
pub fn usual() -> Vec<Provider> {
    const OPENS: &str = "Eyeline opens the page for that.";
    let model = |(id, name): (&str, &str)| Model { id: id.into(), name: name.into() };
    let provider = |id: &str, name: &str, site: &str, login: &str, models: &[(&str, &str)]| Provider {
        id: id.into(),
        name: name.into(),
        installed: false,
        site: site.into(),
        login: login.into(),
        models: models.iter().copied().map(model).collect(),
    };
    vec![
        provider(
            "claude",
            "Claude",
            "https://claude.com/claude-code",
            OPENS,
            &[
                ("claude-sonnet-5-6", "Sonnet 5.6"),
                ("claude-opus-5-6", "Opus 5.6"),
                ("claude-fable-5-2", "Fable 5.2"),
                ("claude-haiku-5-5", "Haiku 5.5"),
            ],
        ),
        provider(
            "codex",
            "ChatGPT",
            "https://chatgpt.com/codex",
            OPENS,
            &[("gpt-6.1-terra", "GPT-6.1 Terra"), ("gpt-6.3-astra", "GPT-6.3 Astra"), ("gpt-6-luna", "GPT-6 Luna")],
        ),
        provider("opencode", "OpenCode", "https://opencode.ai", "Type opencode auth login in a terminal.", &[]),
        provider("antigravity", "Antigravity CLI", "https://antigravity.google/product/antigravity-cli", OPENS, &[]),
        provider("gemini", "Gemini CLI", "https://geminicli.com", OPENS, &[]),
        provider(
            "copilot",
            "GitHub Copilot",
            "https://github.com/features/copilot/cli",
            "Type copilot login in a terminal.",
            &[],
        ),
        provider("goose", "Goose", "https://goose-docs.ai", "Type goose configure in a terminal.", &[]),
        provider("qwen", "Qwen Code", "https://qwenlm.github.io/qwen-code-docs/", "Type qwen in a terminal.", &[]),
        provider("kimi", "Kimi", "https://moonshotai.github.io/kimi-code/", "Type kimi login in a terminal.", &[]),
    ]
}

/// For trying and for pictures: Claude and ChatGPT are on this computer.
pub fn sample() -> Vec<Provider> {
    let mut all = usual();
    for provider in &mut all[..2] {
        provider.installed = true;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{Font, lay};

    /// Whoever chose one that `eyeline-mind` does not know could not use it.
    #[test]
    fn the_usual_ones_are_those_that_there_are() {
        let ids_and_sites = |list: Vec<Provider>| {
            let mut all: Vec<_> = list.into_iter().map(|one| (one.id, one.site)).collect();
            all.sort();
            all
        };
        assert_eq!(ids_and_sites(usual()), ids_and_sites(eye_mind::providers()));
    }

    /// The window in which one chooses has two lines for it.
    #[test]
    fn what_to_do_to_sign_in_can_be_read_to_its_end() {
        let font = Font::regular(12.0);
        for one in eye_mind::providers() {
            let words = format!("Not logged in to {} yet? {}", one.name, one.login);
            assert!(lay(&words, font, Some(496.0)).height <= 2.0 * font.line() + 0.5, "{words}");
        }
    }
}
