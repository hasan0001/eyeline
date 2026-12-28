//! Antigravity keeps every conversation on the disk, with all pictures of the screen. The other AIs keep nothing of Eyeline's, so
//! what Eyeline has begun there is deleted when it is over. Its name is written down first, so that also a conversation goes that
//! ended with a crash: the next start finds it.

use crate::agents::google_folder;
use crate::child::output;
use crate::find::{Places, Program};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// To delete one takes a tenth of a second.
const TAKES: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub(crate) struct Kept {
    /// The names of those that Eyeline has begun, a line each.
    list: Arc<Mutex<PathBuf>>,
    home: PathBuf,
    places: Places,
    program: Program,
}

impl Kept {
    pub fn new(folder: &Path, home: &Path, places: &Places, program: &Program) -> Kept {
        Kept {
            list: Arc::new(Mutex::new(folder.join("conversations"))),
            home: home.into(),
            places: places.clone(),
            program: program.clone(),
        }
    }

    pub fn begun(&self, id: &str) {
        if is_name(id) {
            self.change(|names| {
                names.retain(|name| name != id);
                names.push(id.into());
            });
        }
    }

    /// Deletes all but those that go on.
    pub fn tidy(&self, but: &[String]) {
        for id in self.change(|_| {}).iter().filter(|id| !but.contains(id)) {
            if delete(&self.places, &self.program, &self.home, id) {
                self.change(|names| names.retain(|name| name != id));
            }
        }
    }

    /// Changes the list, and gives what it is then.
    fn change(&self, change: impl FnOnce(&mut Vec<String>)) -> Vec<String> {
        let list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        let old = fs::read_to_string(&*list).unwrap_or_default();
        let mut names: Vec<_> = old.lines().filter(|id| is_name(id)).map(String::from).collect();
        change(&mut names);
        let new: String = names.iter().map(|name| format!("{name}\n")).collect();
        if new != old {
            let _ = fs::write(&*list, new);
        }
        names
    }
}

/// For a conversation that was only begun to learn something, and in which nothing was said.
pub(crate) fn forget(home: &Path, places: &Places, program: &Program, id: &str) {
    if is_name(id) {
        delete(places, program, home, id);
    }
}

/// True when nothing is left of it.
fn delete(places: &Places, program: &Program, home: &Path, id: &str) -> bool {
    // Version 0.4.1 had them in the person's own folder, and there Antigravity has to do it, for its list.
    let theirs = home.join(".gemini/antigravity-cli");
    if theirs.join("conversations").join(format!("{id}.db")).exists() {
        let mut command = places.command(program);
        command.args(["conversations", "clean", "--yes", id]);
        output(command, TAKES);
    }
    let ours = google_folder(home).join("antigravity-cli");
    for end in ["db-wal", "db-shm", "db"] {
        let _ = fs::remove_file(ours.join("conversations").join(format!("{id}.{end}")));
    }
    let is_gone = |folder: &PathBuf| {
        // Antigravity itself leaves the pictures and the words behind.
        let _ = fs::remove_dir_all(folder.join("brain").join(id));
        !folder.join("conversations").join(format!("{id}.db")).exists()
    };
    [theirs, ours].iter().all(is_gone)
}

/// A whole name, such as 11111111-2222-4333-8444-555555555555. A part of one could mean one of the person's own conversations.
fn is_name(id: &str) -> bool {
    let parts: Vec<_> = id.split('-').map(str::len).collect();
    parts == [8, 4, 4, 4, 12] && id.chars().all(|letter| letter == '-' || letter.is_ascii_hexdigit())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::Stage;

    const ONE: &str = "11111111-2222-4333-8444-555555555555";
    const TWO: &str = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";

    #[test]
    fn deletes_what_eyeline_has_begun_and_nothing_else() {
        let stage = Stage::new();
        let program = stage.plays("");
        let (theirs, ours) =
            (stage.folder.join(".gemini/antigravity-cli"), stage.folder.join(".eyeline/google/antigravity-cli"));
        let other = "33333333-4444-4555-8666-777777777777";
        for folder in [&theirs, &ours] {
            fs::create_dir_all(folder.join("conversations")).unwrap();
            for id in [ONE, TWO, other] {
                fs::create_dir_all(folder.join("brain").join(id)).unwrap();
            }
        }
        let words = |folder: &Path, id: &str| folder.join("conversations").join(format!("{id}.db"));
        for id in [ONE, TWO, other] {
            fs::write(words(&ours, id), "").unwrap();
        }
        let kept = || Kept::new(&stage.folder, &stage.folder, &Places::all(), &program);
        for id in [ONE, TWO, TWO, "", "11111111", "../../brain", "-y"] {
            kept().begun(id);
        }
        assert_eq!(stage.lines("conversations"), [ONE, TWO], "only whole names, and each one once");

        kept().tidy(&[TWO.into()]);
        assert_eq!(stage.lines("conversations"), [TWO]);
        let is_there = |id: &str| (ours.join("brain").join(id).exists(), words(&ours, id).exists());
        assert_eq!([ONE, TWO, other].map(is_there), [(false, false), (true, true), (true, true)]);
        assert!(stage.lines("arguments").is_empty(), "nothing of it is in the person's own folder");

        // From version 0.4.1, and as long as Antigravity still has it, it is tried again.
        fs::write(words(&theirs, TWO), "").unwrap();
        kept().tidy(&[]);
        assert_eq!(stage.lines("arguments"), ["conversations", "clean", "--yes", TWO]);
        assert_eq!(stage.lines("conversations"), [TWO]);
        fs::remove_file(words(&theirs, TWO)).unwrap();
        kept().tidy(&[]);
        assert_eq!(stage.lines("conversations"), Vec::<String>::new());
        assert!(!theirs.join("brain").join(TWO).exists() && theirs.join("brain").join(other).exists());
    }
}
