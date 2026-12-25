//! The program `eyeline-mind`, as the eye on the Mac uses it, in a home folder where shell scripts play the AIs' programs.
#![cfg(unix)]

use parts::{Model, Order, Provider, Thought};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{self, Child, ChildStdin, ChildStdout, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

/// Speaks as Claude Code does, and starts a program that starts another one.
const CLAUDE: &str = r#"
cd "${0%/*}"
echo $$ > first
sh -c 'echo $$ > second; sleep 60 & echo $! > third; wait' &
while IFS= read -r line; do
case "$line" in
*'"initialize"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"start","response":{"account":{"subscriptionType":"Claude Max"}}}}' ;;
*hello*) cat <<'END'
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi."}},"parent_tool_use_id":null}
{"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":"Hi."}
END
;;
esac
done
while :; do sleep 0.1; done
"#;

const CODEX: &str = r#"
while IFS= read -r line; do
case "$line" in
*'"initialize"'*) echo '{"id":1,"result":{}}' ;;
*'"model/list"'*) echo '{"id":2,"result":{"data":[{"model":"gpt-new","displayName":"GPT New","hidden":false},{"model":"gpt-secret","displayName":"No","hidden":true},{"model":"gpt-6.1-terra","displayName":"GPT-6.1 Terra","hidden":false}]}}' ;;
esac
done
"#;

const OPENCODE: &str = r#"
while IFS= read -r line; do
case "$line" in
*'"initialize"'*) echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"sessionCapabilities":{"options":{}}}}}' ;;
*'"session/options"'*) echo '{"jsonrpc":"2.0","id":2,"result":{"configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"a/one","options":[{"value":"a/one","name":"One"},{"group":"b","name":"B","options":[{"value":"b/two","name":"Two"}]}]}]}}' ;;
esac
done
"#;

/// Nobody is signed in to it, until it has opened its page. With somebody else's variables it would do nothing.
const SIGNED_OUT: &str = r#"
cd "${0%/*}"
[ -z "$CLAUDECODE$CLAUDE_CONFIG_DIR$ANTHROPIC_API_KEY" ] || exit 8
case "$*" in "auth login" | login) echo opened > page; exit 0 ;; esac
[ -e page ] && account='{"subscriptionType":"Claude Max"}' || account='{"tokenSource":"none"}'
while IFS= read -r line; do
case "$line" in
*'"initialize"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"start","response":{"account":'"$account"'}}}' ;;
esac
done
"#;

struct Home(PathBuf);

impl Home {
    fn new() -> Home {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let folder = env::temp_dir().join(format!("eye-program-{}-{}", process::id(), COUNT.fetch_add(1, SeqCst)));
        fs::create_dir_all(&folder).unwrap();
        Home(folder)
    }

    /// Puts an AI's program where its own installer does, in a folder that nobody has told `eyeline-mind` about.
    fn install(&self, at: &str, script: &str) -> PathBuf {
        let link = self.0.join(at);
        let folder = link.parent().unwrap();
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join("script"), script).unwrap();
        std::os::unix::fs::symlink(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stand-in"), &link).unwrap();
        folder.into()
    }

    /// As an app starts it that was not started from a terminal itself.
    fn command(&self, words: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_eyeline-mind"));
        command.args(words).env_clear().env("HOME", &self.0).env("PATH", "/usr/bin:/bin");
        command.env("TMPDIR", env::temp_dir());
        command
    }

    fn output(&self, words: &[&str]) -> Output {
        self.command(words).output().unwrap()
    }

    fn models(&self, provider: &str) -> Vec<(String, String)> {
        let models: Vec<Model> = serde_json::from_slice(&self.output(&["models", provider]).stdout).unwrap();
        models.into_iter().map(|model| (model.id, model.name)).collect()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter().map(|(id, name)| (id.to_string(), name.to_string())).collect()
}

#[test]
fn lists_what_is_on_this_computer_first() {
    let home = Home::new();
    home.install(".opencode/bin/opencode", "echo started > \"$HOME/started\"");
    // The first start of a new program takes macOS longer.
    home.output(&["list"]);
    let start = Instant::now();
    let output = home.output(&["list"]);
    let time = start.elapsed();
    assert!(time < Duration::from_millis(500), "{time:?}");
    let all: Vec<Provider> = serde_json::from_slice(&output.stdout).unwrap();
    let missing = all.iter().position(|one| !one.installed).unwrap();
    assert!(all[..missing].iter().any(|one| one.id == "opencode"));
    assert!(all[missing..].iter().all(|one| !one.installed));
    let ids: Vec<_> = all.iter().map(|one| one.id.as_str()).collect();
    for id in ["claude", "codex", "opencode", "gemini", "copilot", "goose", "qwen", "kimi"] {
        assert!(ids.contains(&id), "{id}");
    }
    assert!(all.iter().all(|one| !one.models.is_empty() && one.site.starts_with("https://") && !one.login.is_empty()));
    let opencode = all.iter().find(|one| one.id == "opencode").unwrap();
    assert_eq!((opencode.models[0].id.as_str(), opencode.models[0].name.as_str()), ("", "What is set in OpenCode"));
    assert!(!home.0.join("started").exists());
}

#[test]
fn asks_a_program_which_models_there_are() {
    let home = Home::new();
    home.install(".local/bin/codex", CODEX);
    home.install(".opencode/bin/opencode", OPENCODE);
    // Eyeline's own first choice stays the first one.
    assert_eq!(home.models("codex"), pairs(&[("gpt-6.1-terra", "GPT-6.1 Terra"), ("gpt-new", "GPT New")]));
    let theirs = [("", "What is set in OpenCode"), ("a/one", "One"), ("b/two", "Two")];
    assert_eq!(home.models("opencode"), pairs(&theirs));
    assert_eq!(home.models("claude")[0].0, "claude-sonnet-5-6");
    // It is not there, or does not say.
    assert_eq!(home.models("kimi"), pairs(&[("", "What is set in Kimi")]));
    home.install(".local/bin/goose", "exit 1");
    assert_eq!(home.models("goose"), pairs(&[("", "What is set in Goose")]));
}

#[test]
fn says_what_is_wrong_with_its_words() {
    let home = Home::new();
    for words in [&["models", "nobody"][..], &["run", "claude"], &["dance"], &[]] {
        let output = home.output(words);
        assert_eq!(output.status.code(), Some(2), "{words:?}");
        assert!(output.stdout.is_empty() && String::from_utf8_lossy(&output.stderr).contains("eyeline-mind list"));
    }
}

struct Conversation {
    program: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Conversation {
    fn start(home: &Home) -> Conversation {
        Conversation::with(home, "claude", &[])
    }

    fn with(home: &Home, provider: &str, variables: &[(&str, &str)]) -> Conversation {
        let (work, memory) = (home.0.join("work"), home.0.join("memory"));
        let mut command = home.command(&["run", provider, "some-model", "--eyeline", "/Apps/eyeline"]);
        command.arg("--folder").arg(work).arg("--memory").arg(memory).envs(variables.iter().copied());
        let mut program = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (input, output) = (program.stdin.take(), BufReader::new(program.stdout.take().unwrap()));
        Conversation { program, input, output }
    }

    fn order(&mut self, order: &Order) {
        let line = serde_json::to_string(order).unwrap() + "\n";
        self.input.as_mut().unwrap().write_all(line.as_bytes()).unwrap();
    }

    fn thought(&mut self) -> Thought {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    /// The numbers of the AI's program and of what it has started.
    fn processes(&self, folder: &Path) -> Vec<String> {
        let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap_or_default().trim().to_owned();
        wait_until("all are there", || !read("third").is_empty());
        let all = ["first", "second", "third"].map(read).to_vec();
        assert!(all.iter().all(|one| lives(one)), "{all:?}");
        all
    }
}

fn lives(process: &str) -> bool {
    Command::new("/bin/kill").args(["-0", process]).stderr(Stdio::null()).status().unwrap().success()
}

fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !is_so() {
        assert!(Instant::now() < end, "not after ten seconds: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn holds_a_conversation_until_its_input_ends() {
    let home = Home::new();
    let folder = home.install(".local/bin/claude", CLAUDE);
    let mut claude = Conversation::start(&home);
    claude.order(&Order::Start);
    assert_eq!(claude.thought(), Thought::Ready);
    // What it does not understand does not end it.
    claude.input.as_mut().unwrap().write_all(b"\nwhat?\n").unwrap();
    claude.order(&Order::Tell { text: "hello".into(), picture: None });
    assert_eq!(claude.thought(), Thought::Saying("Hi.".into()));
    assert_eq!(claude.thought(), Thought::Done);

    let all = claude.processes(&folder);
    claude.input = None;
    let start = Instant::now();
    assert!(claude.program.wait().unwrap().success());
    assert!(start.elapsed() < Duration::from_secs(1));
    wait_until("all have ended", || !all.iter().any(|one| lives(one)));
}

/// Also when the eye was started from a terminal inside Claude Code.
#[test]
fn one_word_signs_in_and_then_it_starts() {
    let theirs = [("CLAUDECODE", "1"), ("CLAUDE_CONFIG_DIR", "/nobody"), ("ANTHROPIC_API_KEY", "none")];
    let home = Home::new();
    home.install(".local/bin/claude", SIGNED_OUT);
    let mut claude = Conversation::with(&home, "claude", &theirs);
    claude.order(&Order::Start);
    assert_eq!([claude.thought(), claude.thought()], [Thought::Background(Vec::new()), Thought::SignedOut]);
    claude.order(&Order::SignIn);
    assert_eq!(claude.thought(), Thought::SignedIn(true));
    claude.order(&Order::Start);
    assert_eq!(claude.thought(), Thought::Ready);

    home.install("bin/codex", SIGNED_OUT);
    let path = format!("{}:/usr/bin:/bin", home.0.join("bin").display());
    let mut codex = Conversation::with(&home, "codex", &[&theirs[..], &[("PATH", &path)]].concat());
    codex.order(&Order::SignIn);
    assert_eq!(codex.thought(), Thought::SignedIn(true));
    // For whoever writes these words without Rust.
    let words = |thought: Thought| serde_json::to_string(&thought).unwrap();
    assert_eq!(
        [words(Thought::SignedOut), words(Thought::SignedIn(true))],
        [r#""signed_out""#, r#"{"signed_in":true}"#]
    );
    let words = |order: Order| serde_json::to_string(&order).unwrap();
    assert_eq!([words(Order::SignIn), words(Order::CancelSignIn)], [r#""sign_in""#, r#""cancel_sign_in""#]);
}

#[test]
fn nothing_is_left_when_it_is_killed() {
    let home = Home::new();
    let folder = home.install(".local/bin/claude", CLAUDE);
    let mut claude = Conversation::start(&home);
    claude.order(&Order::Start);
    assert_eq!(claude.thought(), Thought::Ready);
    let all = claude.processes(&folder);
    claude.program.kill().unwrap();
    claude.program.wait().unwrap();
    wait_until("all have ended", || !all.iter().any(|one| lives(one)));
}
