//! What each answer of an AI has taken from the person's plan, in the numbers that its own program tells. The percent of a plan counts
//! all that uses it, and only this shows how much of it was Eyeline.
//!
//! One line of JSON for an answer, in one file for each AI and day, for the owner alone. No word of the talk is in there. The eye on the
//! Mac writes the same for Claude and ChatGPT: `bar/Sources/Minds/Spent.swift`.

use crate::system;
use parts::Share;
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// So long a file stays.
const KEPT: Duration = Duration::from_secs(60 * 24 * 60 * 60);
const WEEK: u64 = 7 * 24 * 60 * 60;

/// In dollars for a million tokens, by Google's price list of December 2026: read for the first time, read again, written.
const PRICES: [(&str, [f64; 3]); 2] = [("gemini-helium", [1.5, 0.075, 7.5]), ("gemini-4-neon", [3.0, 0.15, 15.0])];
/// What a week of a plan holds by the same list. Google counts by the price of the tokens. As measured in December 2026: 85 to 100
/// dollars. Of the other plans nobody knows it.
const WEEKS: [(&str, f64); 1] = [("Google AI Pro", 90.0)];

// Antigravity tells nothing of a request that is broken off, but Google has got it by then. So it counts too, reckoned from what was sent,
// in tokens, as measured with version 1.6.4.
/// Its own instructions and the tools, before the first message.
const BASE: u64 = 7200;
const PICTURE: u64 = 1100;
const LETTERS: u64 = 4;
/// So much at the end of what the AI has read before is paid for as if it were new, with every request.
const TAIL: u64 = 2050;

/// What the AI has read for the first time, read again and written, thinking included. None: its program does not tell it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Tokens {
    pub new: Option<u64>,
    pub cached: Option<u64>,
    pub written: Option<u64>,
}

pub(crate) struct Spent {
    folder: PathBuf,
    /// As the file is called. None: nobody knows what the numbers of this program mean.
    by: Option<&'static str>,
    // Of the answer that is not over yet, as far as its program has told it.
    /// Which model it is. Empty: nobody knows it.
    pub model: String,
    /// The AI writes a note for itself, and nobody has ordered anything.
    pub is_note: bool,
    requests: Option<u64>,
    tokens: Tokens,

    // Of the conversation, to reckon a request that is broken off.
    /// How long it was after the last request.
    known: u64,
    /// What has come to it since then.
    more: u64,
    /// The AI has been asked, and nothing has come back.
    is_out: bool,
}

impl Spent {
    /// `memory`: the folder with the notes. The files are in one beside it.
    pub fn new(memory: &Path, by: Option<&'static str>) -> Spent {
        let folder = memory.with_file_name("spent");
        Spent {
            folder,
            by,
            model: String::new(),
            is_note: false,
            requests: None,
            tokens: Tokens::default(),
            known: 0,
            more: 0,
            is_out: false,
        }
    }

    /// The AI has not read this yet. It stays in the conversation, also when the request is broken off.
    pub fn adds(&mut self, letters: usize, pictures: usize) {
        self.more += letters as u64 / LETTERS + pictures as u64 * PICTURE;
    }

    pub fn goes_out(&mut self) {
        self.is_out = true;
    }

    /// The request is over, and the conversation is so long now.
    pub fn is_back(&mut self, length: Option<u64>) {
        self.is_out = false;
        if let Some(length) = length.filter(|length| *length > 0) {
            (self.known, self.more) = (length, 0);
        }
    }

    /// In another conversation.
    pub fn begins_anew(&mut self) {
        (self.known, self.more, self.is_out) = (0, 0, false);
    }

    /// What the request that is out has taken, new and read again.
    fn on_its_way(&self) -> (u64, u64) {
        if self.known == 0 {
            return (BASE + self.more, 0);
        }
        let again = self.known.saturating_sub(TAIL);
        (self.known - again + self.more, again)
    }

    /// The AI was asked once more.
    pub fn asked(&mut self) {
        self.requests = both(self.requests, Some(1));
    }

    /// And that has taken so much more.
    pub fn took(&mut self, more: Tokens) {
        let Tokens { new, cached, written } = self.tokens;
        self.tokens = Tokens {
            new: both(new, more.new),
            cached: both(cached, more.cached),
            written: both(written, more.written),
        };
    }

    /// The whole answer has taken so much until now.
    pub fn has_taken(&mut self, all: Tokens) {
        let Tokens { new, cached, written } = self.tokens;
        self.tokens = Tokens { new: all.new.or(new), cached: all.cached.or(cached), written: all.written.or(written) };
    }

    /// The answer is over, or was cut short.
    pub fn over(&mut self, cancelled: bool) {
        let (requests, tokens) = (self.requests.take(), std::mem::take(&mut self.tokens));
        let (model, note) = (std::mem::take(&mut self.model), std::mem::take(&mut self.is_note));
        let broken_off = (std::mem::take(&mut self.is_out) && cancelled).then(|| self.on_its_way());
        let Some(by) = self.by else { return };
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
        let mut line = json!({"at": at, "by": by, "cancelled": cancelled, "note": note});
        if !model.is_empty() {
            line["model"] = json!(model);
        }
        let numbers =
            [("requests", requests), ("new", tokens.new), ("cached", tokens.cached), ("written", tokens.written)];
        for (name, number) in numbers {
            if let Some(number) = number {
                line[name] = json!(number);
            }
        }
        // Apart from the others, which the program itself has told.
        if let Some((new, cached)) = broken_off {
            (line["about_new"], line["about_cached"]) = (json!(new), json!(cached));
        }
        // Whoever cannot keep count can still talk.
        let _ = self.write(by, &line);
    }

    /// About how much of a week of this plan all of it has taken, today and in seven days. None where the size of the plan or the price of
    /// the model is not known.
    pub fn share(&self, plan: &str) -> Option<Share> {
        let by = self.by?;
        let (_, week) = WEEKS.iter().find(|(name, _)| *name == plan)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        let today = format!("{by}-{}.jsonl", system::day());
        let mut share = Share::default();
        for file in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let is_old = age(&file).is_some_and(|age| age.as_secs() > WEEK);
            if is_old || !name.starts_with(&format!("{by}-")) {
                continue;
            }
            let text = fs::read_to_string(file.path()).unwrap_or_default();
            let lines = text.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok());
            for line in lines.filter(|line| line["at"].as_u64().is_some_and(|at| at + WEEK > now)) {
                let percent = 100.0 * price(&line)? / week;
                share.week += percent;
                share.today += if name == today { percent } else { 0.0 };
            }
        }
        Some(share)
    }

    /// Its program has ended in the middle of an answer, or nobody needs it any more.
    pub fn is_cut_off(&mut self) {
        if self.requests.is_some() || self.is_out {
            self.over(true);
        }
    }

    fn write(&self, by: &str, line: &Value) -> io::Result<()> {
        let mut maker = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut maker, 0o700);
        maker.recursive(true).create(&self.folder)?;
        let file = self.folder.join(format!("{by}-{}.jsonl", system::day()));
        let is_new = !file.exists();
        let mut options = fs::OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.append(true).create(true).open(file)?.write_all(format!("{line}\n").as_bytes())?;
        // Once a day is enough.
        if is_new {
            self.tidy();
        }
        Ok(())
    }

    /// The files of all AIs, also of one that is not used any more.
    fn tidy(&self) {
        for file in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let is_old = age(&file).is_some_and(|age| age > KEPT);
            if is_old && file.path().extension().is_some_and(|kind| kind == "jsonl") {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}

impl Drop for Spent {
    fn drop(&mut self) {
        self.is_cut_off();
    }
}

/// How long ago something was last written to it.
fn age(file: &fs::DirEntry) -> Option<Duration> {
    file.metadata().and_then(|about| about.modified()).ok()?.elapsed().ok()
}

/// Of one answer, in dollars. None when nobody knows it. One that has taken nothing costs nothing, whichever model it was.
fn price(line: &Value) -> Option<f64> {
    let of = |names: &[&str]| names.iter().filter_map(|name| line[*name].as_u64()).sum::<u64>() as f64;
    let tokens = [of(&["new", "about_new"]), of(&["cached", "about_cached"]), of(&["written"])];
    if tokens == [0.0; 3] {
        return Some(0.0);
    }
    let model = line["model"].as_str()?;
    let (_, prices) = PRICES.iter().find(|(name, _)| model.starts_with(name))?;
    Some(tokens.iter().zip(prices).map(|(tokens, price)| tokens * price).sum::<f64>() / 1e6)
}

/// None only when both are.
pub(crate) fn both(one: Option<u64>, other: Option<u64>) -> Option<u64> {
    one.into_iter().chain(other).reduce(u64::saturating_add)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Folder {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            let name = format!("eye-spent-{}-{}", std::process::id(), COUNT.fetch_add(1, SeqCst));
            Folder(std::env::temp_dir().join(name))
        }

        fn spent(&self, by: &'static str) -> Spent {
            Spent::new(&self.0.join("memory"), Some(by))
        }

        /// The file of today.
        fn file(&self, by: &str) -> PathBuf {
            self.0.join(format!("spent/{by}-{}.jsonl", system::day()))
        }

        fn lines(&self, by: &str) -> Vec<Value> {
            let text = fs::read_to_string(self.file(by)).unwrap_or_default();
            text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tokens(new: u64, cached: u64, written: u64) -> Tokens {
        Tokens { new: Some(new), cached: Some(cached), written: Some(written) }
    }

    /// Without the time, which it gives by itself.
    fn untimed(mut line: Value) -> (u64, Value) {
        let at = line.as_object_mut().unwrap().remove("at").unwrap();
        (at.as_u64().unwrap(), line)
    }

    #[test]
    fn every_answer_has_a_line_of_its_own() {
        let folder = Folder::new();
        let mut spent = folder.spent("codex");
        spent.model = "large".into();
        for _ in 0..2 {
            spent.asked();
            spent.took(tokens(1000, 0, 20));
        }
        spent.over(false);
        (spent.model, spent.is_note) = ("small".into(), true);
        spent.asked();
        spent.took(tokens(5, 2000, 7));
        spent.over(true);
        let (times, lines): (Vec<_>, Vec<_>) = folder.lines("codex").into_iter().map(untimed).unzip();
        assert_eq!(
            lines,
            [
                json!({"by": "codex", "model": "large", "requests": 2, "new": 2000, "cached": 0, "written": 40,
                    "cancelled": false, "note": false}),
                json!({"by": "codex", "model": "small", "requests": 1, "new": 5, "cached": 2000, "written": 7,
                    "cancelled": true, "note": true}),
            ]
        );
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        assert!(times.iter().all(|at| now - at < 60), "{times:?}");
        spent.over(false);
        let last = json!({"by": "codex", "cancelled": false, "note": false});
        assert_eq!(
            untimed(folder.lines("codex").pop().unwrap()).1,
            last,
            "nothing of the one before counts for the next"
        );
    }

    #[test]
    fn a_number_that_nobody_tells_is_left_out() {
        let folder = Folder::new();
        let mut spent = folder.spent("claude");
        spent.over(true);
        spent.asked();
        spent.took(Tokens { new: Some(3), ..Tokens::default() });
        spent.took(Tokens { cached: Some(4), ..Tokens::default() });
        spent.over(false);
        let lines: Vec<_> = folder.lines("claude").into_iter().map(|line| untimed(line).1).collect();
        assert_eq!(
            lines,
            [
                json!({"by": "claude", "cancelled": true, "note": false}),
                json!({"by": "claude", "requests": 1, "new": 3, "cached": 4, "cancelled": false, "note": false}),
            ]
        );
    }

    #[test]
    fn what_is_told_for_the_whole_answer_is_not_added_up() {
        let folder = Folder::new();
        let mut spent = folder.spent("antigravity");
        for all in [tokens(2840, 12_601, 96), tokens(5116, 25_993, 108)] {
            spent.asked();
            spent.has_taken(all);
        }
        spent.has_taken(Tokens::default());
        spent.over(false);
        let line = &folder.lines("antigravity")[0];
        assert_eq!([&line["requests"], &line["new"], &line["cached"], &line["written"]], [2, 5116, 25_993, 108]);
    }

    #[test]
    fn an_answer_that_the_end_of_its_program_cuts_off_counts_too() {
        let folder = Folder::new();
        let mut spent = folder.spent("claude");
        spent.is_cut_off();
        assert!(folder.lines("claude").is_empty(), "there was none");
        spent.asked();
        drop(spent);
        assert_eq!(folder.lines("claude").iter().map(|line| &line["cancelled"]).collect::<Vec<_>>(), [true]);
    }

    /// Only what the program tells was counted, and of a request that is broken off it tells nothing.
    #[test]
    fn what_is_broken_off_is_reckoned_apart_from_what_was_told() {
        let folder = Folder::new();
        let mut spent = folder.spent("antigravity");
        let about = |folder: &Folder| {
            let line = folder.lines("antigravity").pop().unwrap();
            ["about_new", "about_cached"].map(|name| line[name].as_u64())
        };
        // The first words of a conversation, with a picture. Nothing of them was read before.
        spent.adds(12_000, 1);
        spent.goes_out();
        spent.over(true);
        assert_eq!(about(&folder), [Some(BASE + 3000 + PICTURE), Some(0)]);
        // They stay in the conversation, so the next request takes them along.
        spent.adds(800, 0);
        spent.goes_out();
        spent.over(true);
        assert_eq!(about(&folder), [Some(BASE + 3200 + PICTURE), Some(0)]);
        spent.goes_out();
        spent.asked();
        spent.has_taken(tokens(12_000, 0, 50));
        spent.is_back(Some(12_050));
        spent.over(true);
        assert_eq!(about(&folder), [None, None], "it had come back");
        spent.adds(400, 0);
        spent.goes_out();
        spent.over(true);
        assert_eq!(about(&folder), [Some(TAIL + 100), Some(10_000)]);
        spent.goes_out();
        spent.over(false);
        assert_eq!(about(&folder), [None, None], "it was not broken off");
        spent.begins_anew();
        spent.goes_out();
        drop(spent);
        assert_eq!(about(&folder), [Some(BASE), Some(0)], "its program was ended");
    }

    #[test]
    fn knows_how_much_of_the_week_was_eyeline_where_plan_and_price_are_known() {
        let folder = Folder::new();
        let spent = folder.spent("antigravity");
        let place = folder.0.join("spent");
        fs::create_dir_all(&place).unwrap();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let line = |days: u64, model: &str, new: u64| {
            let at = now - days * 24 * 60 * 60;
            json!({"at": at, "model": model, "new": new, "cached": 4_000_000, "written": 40_000}).to_string() + "\n"
        };
        // 60 cents each.
        let helium = |days| line(days, "gemini-helium", 0);
        fs::write(folder.file("antigravity"), helium(0) + "no line\n").unwrap();
        fs::write(place.join("antigravity-2026-01-01.jsonl"), helium(3) + &helium(8)).unwrap();
        fs::write(place.join("claude-2026-01-01.jsonl"), line(1, "claude-sonnet-5-6", 9_000_000)).unwrap();
        let about =
            |share: Option<Share>| share.map(|share| [share.today, share.week].map(|part| (part * 100.0).round()));
        assert_eq!(about(spent.share("Google AI Pro")), Some([67.0, 133.0]), "in hundredths of a percent");
        assert_eq!(spent.share("Google AI Ultra"), None);
        // Another 40 cents for what was broken off.
        let broken = json!({"at": now, "model": "gemini-helium", "about_new": 250_000, "about_cached": 333_333});
        fs::write(place.join("antigravity-2026-01-02.jsonl"), format!("{broken}\n")).unwrap();
        assert_eq!(about(spent.share("Google AI Pro")), Some([67.0, 178.0]));
        // Without a number nothing was taken, whichever it was.
        fs::write(place.join("antigravity-2026-01-03.jsonl"), json!({"at": now}).to_string()).unwrap();
        assert!(spent.share("Google AI Pro").is_some());
        fs::write(place.join("antigravity-2026-01-04.jsonl"), line(1, "gemini-5-new", 5)).unwrap();
        assert_eq!(spent.share("Google AI Pro"), None, "nobody knows what that one costs");
    }

    #[test]
    fn nothing_is_written_of_a_program_whose_numbers_nobody_knows() {
        let folder = Folder::new();
        let mut spent = Spent::new(&folder.0.join("memory"), None);
        spent.asked();
        spent.over(false);
        assert!(!folder.0.exists());
    }

    #[cfg(unix)]
    #[test]
    fn it_is_for_nobody_else() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new();
        folder.spent("claude").over(false);
        let mode = |place: &Path| fs::metadata(place).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&folder.0.join("spent")), mode(&folder.file("claude"))), (0o700, 0o600));
    }

    #[test]
    fn a_file_goes_after_sixty_days() {
        let folder = Folder::new();
        let place = folder.0.join("spent");
        fs::create_dir_all(&place).unwrap();
        for (name, days) in [("codex-2026-01-01.jsonl", 61), ("claude-2026-01-03.jsonl", 59), ("mine.txt", 61)] {
            let file = fs::File::create(place.join(name)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60)).unwrap();
        }
        folder.spent("claude").over(false);
        let is_there = |name: &str| place.join(name).exists();
        assert!(!is_there("codex-2026-01-01.jsonl") && is_there("claude-2026-01-03.jsonl") && is_there("mine.txt"));
    }

    /// It is reckoned before the next message goes out. With the files of two months that took 14 ms each time.
    #[test]
    fn what_is_older_than_a_week_is_not_even_read() {
        let folder = Folder::new();
        let mut spent = folder.spent("antigravity");
        spent.model = "gemini-helium".into();
        spent.took(tokens(600_000, 0, 0));
        spent.over(false);
        let share = spent.share("Google AI Pro");
        assert!(share.is_some_and(|share| share.week == share.today && share.week > 0.99), "{share:?}");
        let (new, old) = (folder.file("antigravity"), folder.0.join("spent/antigravity-2026-01-01.jsonl"));
        fs::copy(new, &old).unwrap();
        let eight_days = Duration::from_secs(8 * 24 * 60 * 60);
        fs::File::options().append(true).open(old).unwrap().set_modified(SystemTime::now() - eight_days).unwrap();
        assert_eq!(spent.share("Google AI Pro"), share);
    }
}
