//! The program `eyeline-mind`, as the eye on the Mac uses it, in a home folder where shell scripts play the AIs' programs.
#![cfg(unix)]

use parts::{Account, Model, Order, Provider, Thought};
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
*'"initialize"'*) echo '{"type":"control_response","response":{"subtype":"success","request_id":"start","response":{"account":{"tokenSource":"oauth"}}}}' ;;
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

/// Nobody is signed in to this one either. It opens its page when it is asked over the protocol, and lets in whoever has the
/// file `account`. What it offers is what Antigravity 1.5.30 does.
const AGENT_SIGNED_OUT: &str = r#"
cd "${0%/*}"
echo "$* $NO_BROWSER" >> words
answer() { echo '{"jsonrpc":"2.0","id":'$id',"'$1'":'"$2"'}'; }
while IFS= read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
case "$line" in
*'"initialize"'*) answer result '{"protocolVersion":1,"agentCapabilities":{"_meta":{"antigravity":{}}},"authMethods":[{"id":"oauth-personal","name":"Continue with Google"}]}' ;;
*'"session/new"'*) if [ -e page ]; then answer result '{"sessionId":"S","configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"gemini-4-neon","options":[{"value":"gemini-4-neon","name":"Gemini 4 Neon"},{"value":"claude-opus-5-5","name":"Claude Opus 5.5"}]},{"id":"mode","name":"Mode","category":"mode","type":"select","currentValue":"default","options":[{"value":"default","name":"Default"}]}]}'
    else answer error '{"code":-32000,"message":"Authentication required"}'; fi ;;
*'"session/set_config_option"'*) answer result '{"configOptions":[]}' ;;
*'"authenticate"'*'"oauth-personal"'*) if [ -e account ]; then echo opened > page; answer result '{}'
    else answer error '{"code":-32000,"message":"This client is not for individuals.\\n\\nSet a variable."}'; fi ;;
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
    for id in ["claude", "codex", "opencode", "antigravity", "gemini", "copilot", "goose", "qwen", "kimi"] {
        assert!(ids.contains(&id), "{id}");
    }
    // What there is to get for it, until it is there.
    let name = |all: &[Provider]| all.iter().find(|one| one.id == "antigravity").unwrap().name.clone();
    assert_eq!(name(&all), "Antigravity CLI");
    home.install(".local/bin/agy", "exit 1");
    let with_it: Vec<Provider> = serde_json::from_slice(&home.output(&["list"]).stdout).unwrap();
    assert_eq!(name(&with_it), "Antigravity");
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
    assert_eq!([claude.thought(), claude.thought()], [Thought::Account(None), Thought::Ready]);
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
    let max = Thought::Account(Some(Account { name: "Claude Max".into(), is_small: false }));
    assert_eq!([claude.thought(), claude.thought()], [max, Thought::Ready]);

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
fn one_word_signs_in_to_what_is_googles_too() {
    let home = Home::new();
    let folder = home.install(".local/bin/agy", AGENT_SIGNED_OUT);
    let set = "Gemini Helium, the quickest";
    assert_eq!(home.models("antigravity"), pairs(&[("", set)]), "nobody is signed in, and no page opens for that");
    assert!(!folder.join("page").exists());

    fs::write(folder.join("account"), "").unwrap();
    let mut antigravity = Conversation::with(&home, "antigravity", &[]);
    antigravity.order(&Order::Start);
    assert_eq!(antigravity.thought(), Thought::SignedOut);
    antigravity.order(&Order::SignIn);
    assert_eq!(antigravity.thought(), Thought::SignedIn(true));
    antigravity.order(&Order::Start);
    assert_eq!(antigravity.thought(), Thought::Account(None), "this one does not say what they pay for");
    assert_eq!(antigravity.thought(), Thought::Ready);
    let theirs = [("", set), ("gemini-4-neon", "Gemini 4 Neon"), ("claude-opus-5-5", "Claude Opus 5.5")];
    assert_eq!(home.models("antigravity"), pairs(&theirs));
    let words = fs::read_to_string(folder.join("words")).unwrap();
    // It is also asked how much of the plan is used, which opens no page either.
    let folder = format!("acp --gemini-dir={} ", home.0.join(".eyeline/google").display());
    let known = [folder.clone(), format!("{folder}--agent=eyeline "), "usage --json ".into()];
    assert!(words.lines().all(|line| known.iter().any(|one| one == line)), "{words}");
}

/// Antigravity keeps a list of what each conversation was about, and a log of each start. When the eye is closed nothing of it stays.
#[test]
fn nothing_that_was_said_stays_on_the_disk_when_the_eye_is_closed() {
    let script = r#"
for word in "$@"; do case $word in --gemini-dir=*) its=${word#--gemini-dir=}/antigravity-cli ;; esac; done
[ "$its" ] && mkdir -p "$its/log" && echo "Write to Kim that I am ill" > "$its/conversation_summaries.db" && echo started > "$its/log/one.log"
"#;
    let home = Home::new();
    let folder = home.install(".local/bin/agy", &(script.to_owned() + AGENT_SIGNED_OUT));
    fs::write(folder.join("page"), "").unwrap();
    let mut antigravity = Conversation::with(&home, "antigravity", &[]);
    antigravity.order(&Order::Start);
    assert_eq!([antigravity.thought(), antigravity.thought()], [Thought::Account(None), Thought::Ready]);
    let its = home.0.join(".eyeline/google/antigravity-cli");
    assert!(its.join("conversation_summaries.db").exists());
    antigravity.input = None;
    assert!(antigravity.program.wait().unwrap().success());
    let left: Vec<_> =
        ["conversation_summaries.db", "log"].into_iter().filter(|name| its.join(name).exists()).collect();
    assert!(left.is_empty(), "{left:?}");
}

/// Since June 2026 Gemini is only for companies.
#[test]
fn whoever_google_does_not_let_in_reads_what_else_there_is() {
    let home = Home::new();
    let folder = home.install(".local/bin/gemini", AGENT_SIGNED_OUT);
    let mut gemini = Conversation::with(&home, "gemini", &[]);
    gemini.order(&Order::Start);
    assert_eq!(gemini.thought(), Thought::SignedOut);
    gemini.order(&Order::SignIn);
    let why = "Gemini says: This client is not for individuals.\n\
        Google lets only companies in there. With an account of your own, choose Antigravity.";
    assert_eq!(gemini.thought(), Thought::Failed(why.into()));
    // And they can try again.
    gemini.order(&Order::Start);
    assert_eq!(gemini.thought(), Thought::SignedOut);
    // Gemini opens its page by itself when it is asked for its models, unless it is told not to.
    home.models("gemini");
    let words = fs::read_to_string(folder.join("words")).unwrap();
    assert_eq!(words.lines().collect::<Vec<_>>(), ["--acp ", "--acp ", "--acp ", "--acp true"]);
}

#[test]
fn nothing_is_left_when_it_is_killed() {
    let home = Home::new();
    let folder = home.install(".local/bin/claude", CLAUDE);
    let mut claude = Conversation::start(&home);
    claude.order(&Order::Start);
    assert_eq!([claude.thought(), claude.thought()], [Thought::Account(None), Thought::Ready]);
    let all = claude.processes(&folder);
    claude.program.kill().unwrap();
    claude.program.wait().unwrap();
    wait_until("all have ended", || !all.iter().any(|one| lives(one)));
}
