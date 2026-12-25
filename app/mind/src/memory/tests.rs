use super::*;
use std::env;
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Duration;

const TODAY: &str = "Wednesday, December 23, 2026";

struct Notes {
    folder: PathBuf,
    memory: Memory,
}

impl Notes {
    fn new() -> Notes {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("eye-memory-{}-{}", process::id(), COUNT.fetch_add(1, SeqCst));
        let folder = env::temp_dir().join(name);
        Notes { memory: Memory::new(folder.clone()), folder }
    }

    fn text(&mut self) -> String {
        self.memory.text(TODAY)
    }

    /// `age` in seconds.
    fn write(&self, name: &str, text: impl AsRef<[u8]>, age: u64) {
        fs::create_dir_all(&self.folder).unwrap();
        let file = self.folder.join(name);
        fs::write(&file, text).unwrap();
        let then = SystemTime::now() - Duration::from_secs(age);
        fs::File::options().write(true).open(&file).unwrap().set_modified(then).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.folder.join(name)).unwrap()
    }

    fn holds(&self, name: &str) -> bool {
        self.memory.holds(self.folder.join(name).to_str().unwrap())
    }
}

impl Drop for Notes {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn begins_with_an_empty_folder() {
    let mut notes = Notes::new();
    let text = notes.text();
    assert!(text.contains(notes.folder.to_str().unwrap()) && text.contains(TODAY));
    assert!(notes.folder.is_dir());
}

#[test]
fn knows_at_the_start_what_there_is_and_how_the_person_likes_things() {
    let mut notes = Notes::new();
    let plants = "# Water the plants\n\nFor the balcony, with the app Drip.\n\n## Steps\n- Press Start\n";
    notes.write("Water the plants.md", plants, 60);
    notes.write("Send the week report.md", "What Ada gets on Fridays.\n", 0);
    notes.write(FACTS, "- Always at nine in the evening.\n", 0);
    let text = notes.text();
    let index = notes.read("Index.md");
    let newer = index.find("- Send the week report.md: What Ada gets on Fridays.").unwrap();
    let older = index.find("- Water the plants.md: For the balcony, with the app Drip.").unwrap();
    assert!(newer < older);
    assert!(text.contains("Press Start") && text.contains("Always at nine in the evening."));
    assert!(!index.contains("- Index.md"));
}

#[test]
fn a_folder_full_of_notes_stays_short_and_says_what_is_missing() {
    let mut notes = Notes::new();
    for number in 1..=200 {
        notes.write(&format!("Process {number}.md"), "word ".repeat(90), number);
    }
    let text = notes.text();
    assert!(text.len() < 12_000, "{}", text.len());
    let index = notes.read("Index.md");
    assert!(index.len() < 4500, "{}", index.len());
    assert!(index.contains("- Process 1.md") && !index.contains("- Process 200.md"));
    assert!(text.contains("- Process 20.md: word"));
    let listed = index.lines().filter(|line| line.starts_with("- ")).count();
    assert!(index.contains(&format!("{} more", 200 - listed)));
}

#[test]
fn broken_and_huge_files_do_not_stop_the_start() {
    let mut notes = Notes::new();
    notes.write("Fine.md", "Still here.", 0);
    notes.write("Broken.md", [0xFF, 0xFE, 0x00, 0xC3], 0);
    notes.write(FACTS, format!("First.\n{}", "x".repeat(3_000_000)), 0);
    fs::create_dir_all(notes.folder.join("A folder.md")).unwrap();
    let text = notes.text();
    assert!(text.contains("Still here.") && text.contains("Broken.md") && text.contains("First."));
    assert!(text.len() < 8000, "{}", text.len());
}

#[test]
fn what_the_person_changed_by_hand_stays() {
    let mut notes = Notes::new();
    notes.write("Water the plants.md", "  My own words, badly\tspaced \r\n\r\n", 60);
    notes.text();
    assert_eq!(notes.memory.changed(), [""; 0]);
    notes.write("Water the plants.md", "Other words.\r\n", 0);
    assert_eq!(notes.memory.changed(), ["Water the plants.md"]);
    assert_eq!(notes.memory.changed(), [""; 0]);
    notes.write("Water the plants.md", "Other words.\r\n", 5);
    notes.memory.tidy();
    assert_eq!(notes.read("Water the plants.md"), "Other words.\r\n");
    assert!(notes.read("Index.md").contains("- Water the plants.md: Other words."));
}

#[test]
fn only_the_notes_themselves_are_its_to_change() {
    let notes = Notes::new();
    notes.write("Water the plants.md", "For the balcony.", 0);
    assert!(notes.holds("Water the plants.md") && notes.holds("Not there yet.md"));
    let same = Memory::new(notes.folder.join(""));
    assert!(same.holds(notes.folder.join("Water the plants.md").to_str().unwrap()));
    for name in ["../a.md", "run.sh", "a/b.md"] {
        assert!(!notes.holds(name), "{name}");
    }
    assert!(!notes.memory.holds(&format!("{}-elsewhere.md", notes.folder.display())));
    assert!(!notes.memory.holds("Water the plants.md") && !notes.memory.holds(""));
}

#[cfg(unix)]
#[test]
fn a_link_that_leads_elsewhere_is_not_a_note() {
    let notes = Notes::new();
    notes.write("Water the plants.md", "For the balcony.", 0);
    std::os::unix::fs::symlink("/etc/hosts", notes.folder.join("Link.md")).unwrap();
    assert!(!notes.holds("Link.md"));
}

#[test]
fn what_is_forgotten_is_gone() {
    let mut notes = Notes::new();
    notes.write("Water the plants.md", "For the balcony.", 0);
    notes.text();
    notes.write("Water the plants.md", " \n", 0);
    notes.memory.tidy();
    assert_eq!(notes.memory.changed(), [""; 0]);
    assert!(!notes.folder.join("Water the plants.md").exists());
    assert!(!notes.read("Index.md").contains("Water"));
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_not_taken_for_an_empty_one() {
    use std::os::unix::fs::PermissionsExt;
    let mut notes = Notes::new();
    notes.write("Locked.md", "Mine.", 0);
    let locked = notes.folder.join("Locked.md");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    notes.text();
    notes.write("Other.md", "Fine.", 0);
    notes.memory.tidy();
    assert!(notes.read("Index.md").contains("- Locked.md"));
    assert!(locked.exists());
}
