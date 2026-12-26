//! Antigravity keeps every conversation on the disk, with all pictures of the screen. The other AIs keep nothing of Eyeline's, so
//! what Eyeline has begun there is deleted when it is over. Its name is written down first, so that also a conversation goes that
//! ended with a crash: the next start finds it.

use crate::child::output;
use crate::find::{Places, Program};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// To delete one takes a tenth of a second.
const TAKES: Duration = Duration::from_secs(5);

const FOLDER: &str = ".gemini/antigravity-cli";

#[derive(Clone)]
pub(crate) struct Kept {
    /// The names of those that Eyeline has begun, a line each.
    list: Arc<Mutex<PathBuf>>,
    /// Where Antigravity keeps them.
    folder: PathBuf,
    places: Places,
    program: Program,
}

impl Kept {
    pub fn new(folder: &Path, home: &Path, places: &Places, program: &Program) -> Kept {
        Kept {
            list: Arc::new(Mutex::new(folder.join("conversations"))),
            folder: home.join(FOLDER),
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
            if delete(&self.places, &self.program, &self.folder, id) {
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
        delete(places, program, &home.join(FOLDER), id);
    }
}

/// True when nothing is left of it.
fn delete(places: &Places, program: &Program, folder: &Path, id: &str) -> bool {
    let mut command = places.command(program);
    command.args(["conversations", "clean", "--yes", id]);
    output(command, TAKES);
    // It leaves the pictures and the words behind.
    let _ = fs::remove_dir_all(folder.join("brain").join(id));
    !folder.join("conversations").join(format!("{id}.db")).exists()
}

/// A whole name, such as 3bcbb449-38c4-4ff2-b5fd-5fd683e6f4ea. A part of one could mean one of the person's own conversations.
fn is_name(id: &str) -> bool {
    let parts: Vec<_> = id.split('-').map(str::len).collect();
    parts == [8, 4, 4, 4, 12] && id.chars().all(|letter| letter == '-' || letter.is_ascii_hexdigit())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::Stage;

    const ONE: &str = "3bcbb449-38c4-4ff2-b5fd-5fd683e6f4ea";
    const TWO: &str = "de14ec96-7451-45cb-94c8-e9e1d4018e02";

    #[test]
    fn deletes_what_eyeline_has_begun_and_nothing_else() {
        let stage = Stage::new();
        let program = stage.plays("");
        let of_google = stage.folder.join(".gemini/antigravity-cli");
        let theirs = "10d0ac92-a75f-4bcc-bd42-ca2c6157d3ef";
        for id in [ONE, TWO, theirs] {
            fs::create_dir_all(of_google.join("brain").join(id)).unwrap();
        }
        let kept = || Kept::new(&stage.folder, &stage.folder, &Places::all(), &program);
        for id in [ONE, TWO, TWO, "", "3bcbb449", "../../brain", "-y"] {
            kept().begun(id);
        }
        assert_eq!(stage.lines("conversations"), [ONE, TWO], "only whole names, and each one once");

        kept().tidy(&[TWO.into()]);
        assert_eq!(stage.lines("arguments"), ["conversations", "clean", "--yes", ONE]);
        assert_eq!(stage.lines("conversations"), [TWO]);
        let is_there = |id| of_google.join("brain").join(id).exists();
        assert_eq!([ONE, TWO, theirs].map(is_there), [false, true, true]);

        // As long as Antigravity still has it, it is tried again.
        fs::create_dir_all(of_google.join("conversations")).unwrap();
        let words = of_google.join("conversations").join(format!("{TWO}.db"));
        fs::write(&words, "").unwrap();
        kept().tidy(&[]);
        assert_eq!(stage.lines("conversations"), [TWO]);
        fs::remove_file(words).unwrap();
        kept().tidy(&[]);
        assert_eq!(stage.lines("conversations"), Vec::<String>::new());
    }
}
