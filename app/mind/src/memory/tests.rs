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

#[test]
fn gives_the_note_that_fits_once_and_only_if_the_ai_has_not_seen_it() {
    let mut notes = Notes::new();
    notes.write("Weekly report.md", "For: the report on Friday.\n".to_owned() + &"New. ".repeat(790), 1);
    notes.write(
        "Play the big crossword.md",
        "# Play\n\nFor: \"open the game\" (heard as \"cross world\").\nSteps\nSolve it.",
        2,
    );
    notes.write("Upload a video.md", "For: \"upload the video\", also a video game.", 3);
    let text = notes.text();
    assert!(text.contains("New. New.") && !text.contains("Solve it."), "only the newest is there as a whole");

    assert_eq!(notes.memory.fitting("What time is it?"), None);
    assert_eq!(notes.memory.fitting("Do the report again."), None, "it knows that one already");
    let crossword = notes.memory.fitting("Open a game tab, like the crossword.").unwrap();
    assert!(crossword.contains("\"Play the big crossword.md\"") && crossword.contains("Solve it."), "{crossword}");
    assert_eq!(notes.memory.fitting("Another crossword."), None, "once is enough");
    assert_eq!(notes.memory.fitting("Play a game of cards"), None, "a word of several notes tells nothing");
    notes.text();
    assert!(notes.memory.fitting("Another crossword.").is_some(), "a new conversation knows nothing");
}

#[test]
fn numbers_and_addresses_stay_here_and_one_common_word_brings_nothing() {
    let mut notes = Notes::new();
    notes.write(
        "Log time in Clockwork.md",
        "# Log time in Clockwork\n\nFor: logging the time of a task. Last worked 2026-01-05 at 08:30.\n\n1. Open it.",
        30,
    );
    for number in [
        "- +555 010 0123",
        "Anna: 05550100123, home",
        "**0555-010-0123**",
        "\"0555 0100123\"",
        "tel:+5550100123",
        "(0555) 010.0123",
        "\u{9e6}\u{9e7}\u{9ed}\u{9e7}\u{9e8}\u{9e9}\u{9ea}\u{9eb}\u{9ec}",
        "ann@example.com",
        "IBAN DE00 1000 0000 0123 4567 89",
    ] {
        let text = format!(
            "# Phone numbers of the choir\n\nFor: ringing the singers, whenever somebody wants \"the number\" of one.\n\n{number}"
        );
        notes.write("Phone numbers of the choir.md", &text, 60);
        let told = notes.text();
        assert!(
            told.contains("- Phone numbers of the choir.md: For: ringing") && !told.contains(number),
            "{number} goes out with a new conversation"
        );
        for said in [
            "Take number one, like the second song on the left",
            "Is my phone connected?",
            "Type the numbers one to ten",
        ] {
            assert_eq!(notes.memory.fitting(said), None, "{said}");
        }
    }
    assert!(notes.text().contains("1. Open it."), "a day and an hour are nothing private");
}

#[test]
fn a_note_goes_along_when_two_words_fit_or_it_is_called_so() {
    let mut notes = Notes::new();
    // So many that they do not all go out whole.
    notes.write("A long one.md", "Nothing. ".repeat(440), 5);
    notes.write(
        "Log time in Clockwork.md",
        "# Log time in Clockwork\n\nFor: logging the hours of a task in the tracker.\n\n1. Open it.",
        30,
    );
    notes.text();
    assert_eq!(notes.memory.fitting("The tracker is broken"), None, "one word is chance");
    assert!(notes.memory.fitting("Open Clockwork").is_some());
    notes.text();
    assert!(notes.memory.fitting("Put the hours into the tracker").is_some());
}

/// A note with rows of places in it stayed behind for that, and the AI had to open the file, which took it six seconds.
#[test]
fn a_row_of_places_on_the_screen_is_no_number_of_anybody() {
    for places in [
        "Columns at x 100, 160, 220, 280, 340, 400, 460, 520, 580",
        "area [30, 55, 1220, 345]",
        "(404, 128), (441, 128), (477, 165)",
        "100,160,220;128,165,202",
        "Window 1260 \u{d7} 649, 1254x784, 20 x 20",
        "0, 40, 80, 120",
        "Click the cards at 2560, 1440; 3840, 2160",
    ] {
        assert!(!is_private(places), "{places}");
        let mut notes = Notes::new();
        notes.write("A long one.md", "Nothing. ".repeat(440), 5);
        notes.write("Play an online puzzle.md", format!("For: \"open the puzzle\".\n\n{places}\n\nSolve it."), 30);
        notes.text();
        let fitting = notes.memory.fitting("Now open the puzzle").expect(places);
        assert!(fitting.contains(places) && fitting.contains("you need not read the file"), "{fitting}");
    }
    // In every usual way of writing, and beside such a row.
    for number in [
        "0202, 555, 0143",
        "+555 1712, 345678",
        "4000 1234 5678 9010",
        "4000-1234-5678-9010",
        "555-1143, 555-1199",
        "100, 160, 220, call 555 1143",
        "Account 1234, 5678 9012",
        "Account 12345678, 100, 200",
        "20 25 55 51 43",
        "\u{9e6}\u{9e7}\u{9ed}, \u{9e7}\u{9e8}\u{9e9}, \u{9ea}\u{9eb}\u{9ec}",
        "100, 160, ann@example.com",
        // As somebody says it, with a pause after each part.
        "Kim's phone: 555, 171, 2345",
        "Call Kim, +555, 171, 234",
        "555, 171, 6789",
        "4000, 1234, 5678, 9010",
        "Card 2000, 1234, 1567, 2010",
        "PIN 1, 2, 3, 4, 5, 6, 7",
        "The code of the locker: 12, 34, 56, 78",
        "Tax 123, 456, 789",
        "Amex 3712, 3456, 3895, 1006",
    ] {
        assert!(is_private(number), "{number}");
    }
}
