use super::*;
use crate::testing::{eventually, lives};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

/// A folder with programs that shell scripts play.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("eye-login-{}-{}", std::process::id(), COUNT.fetch_add(1, SeqCst));
        Folder(env::temp_dir().join(name))
    }

    /// The program with this name, and where it is.
    fn ai(&self, at: &str, name: &str, script: &str) -> PathBuf {
        let folder = self.0.join(at);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("script"), script).unwrap();
        let one = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stand-in");
        std::os::unix::fs::symlink(one, folder.join(name)).unwrap();
        folder
    }

    fn number(&self, file: &str) -> String {
        let read = || fs::read_to_string(self.0.join(file)).unwrap_or_default();
        eventually(file, || read().ends_with('\n'));
        read()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// It knows only these words.
fn answers(words: &str, answer: &str, end: i32) -> String {
    format!("[ \"$*\" = \"{words}\" ] || exit 9\necho '{answer}'\nexit {end}\n")
}

#[test]
fn finds_another_ai_that_they_are_signed_in_to() {
    let folder = Folder::new();
    let claude =
        |at, is_in: bool| folder.ai(at, "claude", &answers("auth status", &format!(r#"{{"loggedIn": {is_in}}}"#), 0));
    let codex = |at, end| folder.ai(at, "codex", &answers("login status", "Logged in, or not", end));
    let (claude_in, claude_out, claude_fails) =
        (claude("in", true), claude("out", false), folder.ai("bad", "claude", "echo '{\"loggedIn\": true}'; exit 1"));
    let (codex_in, codex_out) = (codex("codex-in", 0), codex("codex-out", 1));
    let agy = |at, end| folder.ai(at, "agy", &answers("login --status", "Signed in, or not", end));
    let (agy_in, agy_out) = (agy("agy-in", 0), agy("agy-out", 1));
    let other = |besides: &str, all: &[&PathBuf]| {
        elsewhere(&Places::only(all.iter().map(|one| one.to_path_buf()).collect()), besides)
    };
    assert_eq!(other("claude", &[&claude_in, &codex_in]), Some("codex"));
    assert_eq!(other("claude", &[&claude_in, &codex_out]), None);
    assert_eq!(other("codex", &[&claude_in, &codex_out]), Some("claude"));
    assert_eq!(other("codex", &[&claude_out, &codex_in]), None);
    assert_eq!(other("codex", &[&claude_fails]), None);
    assert_eq!(other("opencode", &[&claude_out, &codex_in]), Some("codex"));
    assert_eq!(other("claude", &[&codex_out, &agy_in]), Some("antigravity"));
    assert_eq!(other("antigravity", &[&codex_out, &agy_in]), None);
    assert_eq!(other("gemini", &[&agy_out]), None);
    assert_eq!(other("claude", &[]), None);
}

fn login() -> (Login, Receiver<Event>) {
    let (queue, events) = channel();
    (Login::new(queue), events)
}

fn ended(events: &Receiver<Event>) -> bool {
    match events.recv_timeout(Duration::from_secs(10)) {
        Ok(Event::SignedIn(is_in)) => is_in,
        _ => panic!("it did not say how it ended"),
    }
}

#[test]
fn the_program_of_the_ai_signs_in() {
    let (folder, (mut login, events)) = (Folder::new(), login());
    for (at, end) in [("yes", 0), ("no", 1)] {
        let places = Places::only(vec![folder.ai(at, "claude", &answers("auth login", "Opening the browser", end))]);
        login.open(&places, places.find("claude").as_ref(), &["auth", "login"]);
        assert_eq!(ended(&events), end == 0);
    }
    login.open(&Places::only(Vec::new()), None, &["login"]);
    assert!(!ended(&events), "there is no program");
}

/// It waits for a code that nobody writes. An input that has ended would end some programs at once.
#[test]
fn a_page_that_nobody_answers_is_given_up() {
    let (folder, (mut login, events)) = (Folder::new(), login());
    login.longest = Duration::from_millis(400);
    let places = Places::only(vec![folder.ai("waits", "codex", "read -r code\nexit 0")]);
    let start = Instant::now();
    login.open(&places, places.find("codex").as_ref(), &["login"]);
    assert!(!ended(&events));
    assert!(start.elapsed() >= Duration::from_millis(400));
}

#[test]
fn whoever_cancels_keeps_the_browser_that_it_has_opened() {
    let (folder, (mut login, events)) = (Folder::new(), login());
    // A program from npm is one of node's that starts the real one, and "sleep" is the browser here.
    let script = r#"cd "${0%/*}"
echo $$ > first
./node WAITS & echo $! > second
sleep 61 & echo $! > browser
wait"#;
    // On some kinds of Linux "sleep" is one with many others, and does nothing under another name.
    let (node, waits) =
        if cfg!(target_os = "linux") { ("/bin/sh", "-c 'while :; do sleep 1; done'") } else { ("/bin/sleep", "60") };
    let places = Places::only(vec![folder.ai("waits", "codex", &script.replace("WAITS", waits))]);
    std::os::unix::fs::symlink(node, folder.0.join("waits/node")).unwrap();
    login.open(&places, places.find("codex").as_ref(), &["login"]);
    let [first, second, browser] = ["first", "second", "browser"].map(|file| folder.number(&format!("waits/{file}")));
    assert!(lives(&first) && lives(&second) && lives(&browser));
    login.close();
    eventually("the program has ended", || !lives(&first) && !lives(&second));
    std::thread::sleep(Duration::from_millis(100));
    assert!(lives(&browser), "that is the person's own");
    unsafe { libc::kill(browser.trim().parse().unwrap(), libc::SIGKILL) };
    assert!(events.recv_timeout(Duration::from_millis(100)).is_err(), "nobody waits for that any more");
}

/// Speaks the Agent Client Protocol, and does this when somebody is to sign in.
fn speaks(does: &str) -> String {
    let script = r#"
cd "${0%/*}"
while IFS= read -r line; do
id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
case "$line" in
*'"initialize"'*) echo '{"jsonrpc":"2.0","id":'$id',"result":{"protocolVersion":1,"authMethods":[{"id":"oauth-personal"}]}}' ;;
*'"authenticate"'*'"methodId":"oauth-personal"'*) DOES ;;
esac
done
"#;
    script.replace("DOES", does)
}

fn ask(login: &mut Login, places: &Places) {
    login.ask(places.command(&places.find("agy").unwrap()), "oauth-personal");
}

#[test]
fn an_agent_signs_in_and_has_time_to_keep_it() {
    let (folder, (mut login, events)) = (Folder::new(), login());
    let script = speaks(r#"echo '{"jsonrpc":"2.0","id":'$id',"result":{}}'"#) + "sleep 0.3\necho kept > kept\n";
    ask(&mut login, &Places::only(vec![folder.ai("yes", "agy", &script)]));
    assert!(ended(&events));
    assert!(folder.0.join("yes/kept").exists(), "whoever starts it next would have to sign in again");
}

#[test]
fn an_agent_says_why_somebody_is_not_let_in() {
    let (folder, (mut login, events)) = (Folder::new(), login());
    let script = speaks(r#"echo '{"jsonrpc":"2.0","id":'$id',"error":{"code":-32000,"message":"Not for you."}}'"#);
    ask(&mut login, &Places::only(vec![folder.ai("no", "agy", &script)]));
    let event = events.recv_timeout(Duration::from_secs(10));
    assert!(matches!(event, Ok(Event::TurnedAway(why)) if why == "Not for you."));
    // One that knows no protocol, or ends.
    ask(&mut login, &Places::only(vec![folder.ai("old", "agy", "exit 2")]));
    assert!(!ended(&events));
}

#[test]
fn the_page_of_an_agent_is_given_up_too() {
    let (folder, (mut login, events)) = (Folder::new(), login());
    login.longest = Duration::from_millis(400);
    ask(&mut login, &Places::only(vec![folder.ai("waits", "agy", &speaks(":"))]));
    assert!(!ended(&events));
}

#[test]
fn whoever_cancels_the_page_of_an_agent_keeps_the_browser_too() {
    let (folder, (mut login, events)) = (Folder::new(), login());
    let script = speaks("echo $$ > first; sleep 62 & echo $! > browser");
    ask(&mut login, &Places::only(vec![folder.ai("waits", "agy", &script)]));
    let [first, browser] = ["first", "browser"].map(|file| folder.number(&format!("waits/{file}")));
    assert!(lives(&first) && lives(&browser));
    login.close();
    eventually("the program has ended", || !lives(&first));
    std::thread::sleep(Duration::from_millis(100));
    assert!(lives(&browser), "that is the person's own");
    unsafe { libc::kill(browser.trim().parse().unwrap(), libc::SIGKILL) };
    assert!(events.recv_timeout(Duration::from_millis(100)).is_err(), "nobody waits for that any more");
}
