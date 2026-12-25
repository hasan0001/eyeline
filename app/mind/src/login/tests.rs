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
    let other = |besides: &str, all: &[&PathBuf]| {
        elsewhere(&Places::only(all.iter().map(|one| one.to_path_buf()).collect()), besides)
    };
    assert_eq!(other("claude", &[&claude_in, &codex_in]), Some("codex"));
    assert_eq!(other("claude", &[&claude_in, &codex_out]), None);
    assert_eq!(other("codex", &[&claude_in, &codex_out]), Some("claude"));
    assert_eq!(other("codex", &[&claude_out, &codex_in]), None);
    assert_eq!(other("codex", &[&claude_fails]), None);
    assert_eq!(other("opencode", &[&claude_out, &codex_in]), Some("codex"));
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
./node 60 & echo $! > second
sleep 61 & echo $! > browser
wait"#;
    let places = Places::only(vec![folder.ai("waits", "codex", script)]);
    std::os::unix::fs::symlink("/bin/sleep", folder.0.join("waits/node")).unwrap();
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
