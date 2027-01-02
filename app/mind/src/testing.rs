//! AI programs for the tests, played by shell scripts.

use crate::Setup;
use crate::find::{Places, Program};
use crate::running::{Adapter, Event, Running};
use parts::{Mind, Order, Share, Tell, Thought};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

/// Answers each line that it hears by the branches of a shell `case`. After its input has ended it goes on, as Claude Code
/// does while something runs in the background.
const ANSWERS: &str = r#"
cd "${0%/*}"
echo $$ >> starts
printf '%s\n' "$@" > arguments
while IFS= read -r line; do
printf '%s\n' "$line" >> heard
case "$line" in
BRANCHES
esac
done
while :; do sleep 0.1; done
"#;

/// Plays a recording. After "< word" it waits for a line with that word, after "> " comes what it answers.
const PLAYS: &str = r#"
cd "${0%/*}"
[ "$1" = debug ] && { [ -e slow ] && sleep 0.3; exec cat list; }
[ "$1" = conversations ] && { printf '%s\n' "$@" > arguments; exit 0; }
[ "$1" = usage ] && { [ -e usage ] && exec cat usage; exit 1; }
echo $$ >> starts
printf '%s\n' "$@" > arguments
env > environment
[ -e old ] && [ "$3" ] && exit 2
exec 3< recording
while IFS= read -r step <&3; do
    case $step in
    "< "*)
        while IFS= read -r line; do
            printf '%s\n' "$line" >> heard
            case $line in *${step#< }*) break ;; esac
        done
        id=$(printf '%s' "$line" | sed -n 's/^[^"]*"id":\([0-9]*\).*/\1/p') ;;
    "> "*) printf '%s\n' "${step#> }" | sed "s/\"id\":ID/\"id\":$id/" ;;
    wait) sleep 0.3 ;;
    exit) exit 1 ;;
    esac
done
while IFS= read -r line; do printf '%s\n' "$line" >> heard; done
"#;

/// Eyeline's connector, as far as `hands` needs it.
const CONNECTOR: &str = r#"
cd "${0%/*}"
env > environment
exec 3< answers
while IFS= read -r line; do
    printf '%s\n' "$line" >> heard
    case $line in *tools/call*) ;; *) continue ;; esac
    id=$(printf '%s' "$line" | sed -n 's/.*"id":"\(lines-[0-9]*\)".*/\1/p')
    IFS= read -r answer <&3 || continue
    [ "$answer" = exit ] && exit 1
    [ "$answer" = wait ] && continue
    printf '{"jsonrpc":"2.0","id":"%s","result":{"content":[{"type":"text","text":"%s"}]}}\n' "$id" "$answer"
done
"#;

/// A folder of a test's own, with an AI's program in it.
pub(crate) struct Stage {
    pub folder: PathBuf,
    pub memory: PathBuf,
    mind: Option<Running>,
    sender: Arc<Mutex<Sender<Thought>>>,
    has_no_plan: Arc<AtomicBool>,
    share: Arc<Mutex<Option<Share>>>,
    thoughts: Receiver<Thought>,
}

impl Stage {
    pub fn new() -> Stage {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("eye-mind-{}-{}", process::id(), COUNT.fetch_add(1, SeqCst));
        let folder = env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        let (sender, thoughts) = mpsc::channel();
        let memory = folder.join("memory");
        Stage {
            folder,
            memory,
            mind: None,
            sender: Arc::new(Mutex::new(sender)),
            has_no_plan: Arc::default(),
            share: Arc::default(),
            thoughts,
        }
    }

    pub fn answers(&self, branches: &str) -> Program {
        self.script(&ANSWERS.replace("BRANCHES", &branches.replace("MEMORY", self.memory.to_str().unwrap())))
    }

    pub fn plays(&self, recording: &str) -> Program {
        let recording = recording.replace("MEMORY", self.memory.to_str().unwrap()) + "\n";
        fs::write(self.folder.join("recording"), recording).unwrap();
        self.script(PLAYS)
    }

    /// macOS checks every program that it has not seen, and everything waits for that. So all tests start the same one.
    fn script(&self, script: &str) -> Program {
        fs::write(self.folder.join("script"), script).unwrap();
        let (one, link) = (Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stand-in"), self.folder.join("ai"));
        std::os::unix::fs::symlink(one, &link).unwrap();
        Places::all().program(&link).unwrap()
    }

    /// Something slow that the AI wants to be told of, as Eyeline's connector writes it down, and a connector that says it is
    /// ready once `is_ready` was called.
    pub fn slow(&self) -> PathBuf {
        let (folder, wanted) = (self.folder.join("connector"), self.folder.join("work/watch"));
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&wanted).unwrap();
        fs::write(wanted.join("one.json"), r#"{"app":"Studio","says":"Render complete"}"#).unwrap();
        let script = r#"
cd "${0%/*}"
echo $$ > process
read -r line; printf '%s\n' "$line" > asked
while [ ! -e ready ]; do sleep 0.02; done
echo '{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"Ready after 9 seconds."}]}}'
"#;
        fs::write(folder.join("script"), script).unwrap();
        let link = folder.join("eyeline");
        std::os::unix::fs::symlink(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stand-in"), &link).unwrap();
        link
    }

    /// A connector that answers each act with the next of these, in the form in which they stand in JSON. "exit": it ends instead. "wait": it never answers.
    pub fn connector(&self, answers: &[&str]) -> PathBuf {
        let folder = self.folder.join("connector");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("answers"), answers.iter().map(|answer| format!("{answer}\n")).collect::<String>())
            .unwrap();
        fs::write(folder.join("script"), CONNECTOR).unwrap();
        let link = folder.join("eyeline");
        std::os::unix::fs::symlink(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stand-in"), &link).unwrap();
        link
    }

    /// What the connector was asked to do, one after the other, without what it is told besides.
    pub fn acts(&self) -> Vec<Value> {
        let said = fs::read_to_string(self.folder.join("connector/heard")).unwrap_or_default();
        let all = said.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok());
        let all = all.filter(|said| said["method"] == "tools/call").map(|said| said["params"]["arguments"].clone());
        let without = |mut act: Value| {
            let parts = act.as_object_mut().unwrap();
            parts.remove("before");
            parts.remove("more");
            act
        };
        all.map(without).collect()
    }

    /// Until this stands in the file.
    pub fn wait_for(&self, file: &str, words: &str) {
        let until = Instant::now() + Duration::from_secs(5);
        while !fs::read_to_string(self.folder.join(file)).is_ok_and(|text| text.contains(words)) {
            assert!(Instant::now() < until, "{words} never stood in {file}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn is_ready(&self) {
        fs::write(self.folder.join("connector/ready"), "").unwrap();
    }

    pub fn setup(&self) -> Setup {
        Setup {
            model: "some-model".into(),
            eyeline: "/Apps/eyeline".into(),
            folder: self.folder.join("work"),
            memory: self.memory.clone(),
        }
    }

    pub fn begin<A: Adapter>(&mut self, adapter: impl FnOnce(Sender<Event>, Tell<Thought>) -> A + Send + 'static) {
        let (sender, has_no_plan, share) = (self.sender.clone(), self.has_no_plan.clone(), self.share.clone());
        let tell: Tell<Thought> = Arc::new(move |thought| {
            // That is no news to most tests.
            if thought == Thought::Account(None) {
                return has_no_plan.store(true, SeqCst);
            }
            if let Thought::Share(new) = thought {
                return *share.lock().unwrap() = new;
            }
            sender.lock().unwrap().send(thought).unwrap_or_default();
        });
        self.mind = Some(Running::start(|queue| adapter(queue, tell)));
    }

    pub fn order(&mut self, order: Order) {
        self.mind.as_mut().unwrap().order(order);
    }

    pub fn tell(&mut self, words: &str) {
        self.order(Order::Tell { text: words.into(), picture: None });
    }

    pub fn answer(&mut self, id: &str, allow: bool) {
        self.order(Order::Answer { id: id.into(), allow });
    }

    pub fn drop_mind(&mut self) {
        self.mind = None;
    }

    /// What it has thought since the last time, up to this.
    pub fn until(&mut self, last: &Thought) -> Vec<Thought> {
        let mut all = Vec::new();
        while all.last() != Some(last) {
            match self.thoughts.recv_timeout(Duration::from_secs(10)) {
                Ok(thought) => all.push(thought),
                Err(_) => panic!("{last:?} did not come after {all:?}. It heard {:#?}", self.lines("heard")),
            }
        }
        all
    }

    /// What it thinks within a moment.
    pub fn soon(&mut self) -> Vec<Thought> {
        thread::sleep(Duration::from_millis(200));
        self.thoughts.try_iter().collect()
    }

    pub fn start(&mut self) {
        self.order(Order::Start);
        assert_eq!(self.until(&Thought::Ready), [Thought::Ready]);
    }

    /// Whether it can be told something early, which it answers before everything else.
    pub fn holds(&mut self) -> bool {
        self.order(Order::Hold);
        match self.thoughts.recv_timeout(Duration::from_secs(10)) {
            Ok(Thought::Holds(can_wait)) => can_wait,
            other => panic!("{other:?} instead of an answer to Hold"),
        }
    }

    pub fn wait_until_it_holds(&mut self) {
        eventually("it can wait", || self.holds());
    }

    pub fn lines(&self, file: &str) -> Vec<String> {
        let text = fs::read_to_string(self.folder.join(file)).unwrap_or_default();
        text.lines().map(Into::into).collect()
    }

    /// The word after this one, of what the program was started with.
    pub fn argument(&self, name: &str) -> String {
        let all = self.lines("arguments");
        all.iter().skip_while(|word| *word != name).nth(1).cloned().unwrap_or_default()
    }

    /// Every line that the program has heard.
    pub fn heard(&self) -> Vec<Value> {
        self.lines("heard").iter().filter_map(|line| serde_json::from_str(line).ok()).collect()
    }

    /// What was sent to the program with this method, once there are as many.
    pub fn asked(&self, method: &str, count: usize) -> Vec<Value> {
        let all =
            || self.heard().into_iter().filter(|line| line["method"] == method).map(|mut line| line["params"].take());
        eventually(&format!("{count} times {method} in {:#?}", self.lines("heard")), || all().count() >= count);
        all().collect()
    }

    /// What was written down of its answers, once there are as many: requests, new, cached and written, and a word for the rest.
    pub fn spent(&self, by: &str, count: usize) -> Vec<String> {
        let file = format!("spent/{by}-{}.jsonl", crate::system::day());
        eventually(&format!("{count} answers in {:#?}", self.lines(&file)), || self.lines(&file).len() >= count);
        let said = |line: &String| {
            let line: Value = serde_json::from_str(line).unwrap();
            assert_eq!(line["by"], by);
            let numbers = ["requests", "new", "cached", "written"].map(|name| line[name].to_string());
            let word = |name: &str| if line[name].as_bool().unwrap() { format!(" {name}") } else { String::new() };
            let model = line["model"].as_str().unwrap_or("no model");
            format!("{} {model}{}{}", numbers.join(" "), word("cancelled"), word("note"))
        };
        self.lines(&file).iter().map(said).collect()
    }

    /// How much of the plan was Eyeline, as it has said it last, once that is more than this.
    pub fn share_above(&self, week: f64) -> Share {
        let share = || self.share.lock().unwrap().filter(|share| share.week > week);
        eventually("it says how much it has used", || share().is_some());
        share().unwrap()
    }

    /// It has said that nobody knows what the person pays for.
    pub fn has_no_plan(&self) -> bool {
        self.has_no_plan.load(SeqCst)
    }

    pub fn starts(&self) -> usize {
        self.lines("starts").len()
    }

    pub fn note(&self, name: &str, text: &str) {
        fs::create_dir_all(&self.memory).unwrap();
        fs::write(self.memory.join(name), text).unwrap();
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.mind = None;
        let _ = fs::remove_dir_all(&self.folder);
    }
}

pub(crate) fn eventually(what: &str, mut is_so: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !is_so() {
        assert!(Instant::now() < end, "not after ten seconds: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Whether there is still a process with this number.
pub(crate) fn lives(process: &str) -> bool {
    unsafe { libc::kill(process.trim().parse().unwrap(), 0) == 0 }
}

/// Everything that goes on in the background.
pub(crate) fn background(all: &[(&str, &str)]) -> Thought {
    let all = all.iter().map(|(id, name)| parts::Task { id: (*id).into(), name: (*name).into() });
    Thought::Background(all.collect())
}

pub(crate) fn saying(words: &str) -> Thought {
    Thought::Saying(words.into())
}

pub(crate) fn doing(what: &str) -> Thought {
    Thought::Doing(what.into())
}

pub(crate) fn asks(id: &str, what: &str) -> Thought {
    Thought::Asks { id: id.into(), what: what.into() }
}

pub(crate) fn failed(why: &str) -> Thought {
    Thought::Failed(why.into())
}
