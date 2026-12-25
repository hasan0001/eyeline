//! What the person has chosen, in `eye.json` in Eyeline's folder.

use parts::{Choices, Saving};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io::{self, Write};
use std::path::PathBuf;

/// The choices that all parts know, and those that only the eye needs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(flatten)]
    pub choices: Choices,
    #[serde(default = "yes")]
    pub captions: bool,
    /// The person has read what "Work without asking" means.
    #[serde(default)]
    pub knows_alone: bool,
    /// The person has been asked whether Eyeline may click and type. Whatever they said, nobody asks a second time.
    #[serde(default)]
    pub asked_click: bool,
    /// The top left of the screen that the eye was on, in the desktop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<(f64, f64)>,
    /// The camera that the person has chosen for clicking with the eyes, by its id. Whether that is on is not kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<String>,
    /// What a newer Eyeline has written. It stays there.
    #[serde(flatten)]
    rest: Map<String, Value>,
}

fn yes() -> bool {
    true
}

impl Default for Kept {
    fn default() -> Kept {
        let choices = Choices::default();
        let (captions, rest) = (true, Map::new());
        Kept { choices, captions, knows_alone: false, asked_click: false, screen: None, camera: None, rest }
    }
}

/// Where the choices are kept.
#[derive(Clone, Debug)]
pub struct Store(PathBuf);

impl Store {
    pub fn new(folder: PathBuf) -> Store {
        Store(folder.join("eye.json"))
    }

    /// With nothing to read, or nothing that can be read, everything has its default.
    pub fn read(&self) -> Kept {
        let text = std::fs::read(&self.0).unwrap_or_default();
        let mut kept: Kept = serde_json::from_slice(&text).unwrap_or_default();
        // An older Eyeline has kept it under another name. Of that only "always" was certainly chosen.
        let is_new = serde_json::from_slice::<Value>(&text).is_ok_and(|all| all["save_usage"].is_string());
        if !is_new && kept.rest.get("saving").is_some_and(|old| old == "always") {
            kept.choices.saving = Saving::Always;
        }
        kept
    }

    /// All of it or nothing, even when the computer is switched off meanwhile.
    pub fn write(&self, kept: &Kept) -> io::Result<()> {
        let folder = self.0.parent().ok_or(io::ErrorKind::NotFound)?;
        std::fs::create_dir_all(folder)?;
        let new = folder.join(format!(".eye.json.{}", std::process::id()));
        let written = std::fs::File::create(&new).and_then(|mut file| {
            file.write_all(&serde_json::to_vec_pretty(kept)?)?;
            file.sync_all()
        });
        let done = written.and_then(|()| std::fs::rename(&new, &self.0));
        if done.is_err() {
            let _ = std::fs::remove_file(&new);
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder that is gone after the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            Folder(std::env::temp_dir().join(format!("eyeline-{name}-{}", std::process::id())))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_is_chosen_is_there_again() {
        let folder = Folder::new("again");
        let store = Store::new(folder.0.join("home"));
        assert_eq!(store.read(), Kept::default());
        let mut kept = Kept { captions: false, ..Kept::default() };
        kept.choices.provider = Some("claude".into());
        kept.choices.models.insert("claude".into(), "claude-opus-5-6".into());
        kept.choices.place = Some((734.0, 46.0));
        kept.camera = Some("usb".into());
        store.write(&kept).expect("it can be written");
        assert_eq!(store.read(), kept);
        // Every part reads the same file.
        let text = std::fs::read(folder.0.join("home/eye.json")).expect("a file");
        assert_eq!(serde_json::from_slice::<Choices>(&text).expect("choices"), kept.choices);
        assert_eq!(std::fs::read_dir(folder.0.join("home")).expect("a folder").count(), 1);
    }

    #[test]
    fn what_a_newer_one_wrote_stays() {
        let folder = Folder::new("newer");
        std::fs::create_dir_all(&folder.0).expect("a folder");
        let file = folder.0.join("eye.json");
        std::fs::write(&file, r#"{"voice":"zoey","colour":"teal"}"#).expect("a file");
        let store = Store::new(folder.0.clone());
        let mut kept = store.read();
        assert_eq!((kept.choices.voice.as_deref(), kept.captions), (Some("zoey"), true));
        kept.choices.voice = Some("miles".into());
        store.write(&kept).expect("it can be written");
        let text = std::fs::read_to_string(&file).expect("a file");
        assert!(text.contains("teal") && text.contains("miles"), "{text}");
    }

    #[test]
    fn a_file_from_an_older_one_is_kept_and_the_rest_has_its_default() {
        let folder = Folder::new("older");
        std::fs::create_dir_all(&folder.0).expect("a folder");
        let store = Store::new(folder.0.clone());
        let old = r#"{"provider":"claude","models":{"claude":"claude-opus-5-6"},"voice":null,"works_alone":true,
            "place":[930.0,38.0],"captions":false,"knows_alone":true}"#;
        std::fs::write(folder.0.join("eye.json"), old).expect("a file");
        let kept = store.read();
        assert_eq!((kept.choices.provider.as_deref(), kept.choices.works_alone), (Some("claude"), true));
        assert_eq!((kept.captions, kept.knows_alone, kept.asked_click, kept.screen), (false, true, false, None));
        std::fs::write(folder.0.join("eye.json"), "{}").expect("a file");
        assert_eq!(store.read(), Kept::default());
    }

    #[test]
    fn of_the_old_choice_to_save_usage_only_always_counts() {
        let folder = Folder::new("saving");
        std::fs::create_dir_all(&folder.0).expect("a folder");
        let store = Store::new(folder.0.clone());
        for (file, saving) in [
            (r#"{"voice":"zoey"}"#, Saving::Automatic),
            (r#"{"voice":"zoey","saving":"never"}"#, Saving::Automatic),
            (r#"{"voice":"zoey","saving":"when_nearly_full"}"#, Saving::Automatic),
            (r#"{"voice":"zoey","saving":"always"}"#, Saving::Always),
            (r#"{"voice":"zoey","saving":"always","save_usage":"never"}"#, Saving::Never),
            (r#"{"voice":"zoey","saving":"always","save_usage":"automatic"}"#, Saving::Automatic),
        ] {
            std::fs::write(folder.0.join("eye.json"), file).expect("a file");
            let kept = store.read();
            assert_eq!((kept.choices.saving, kept.choices.voice.as_deref()), (saving, Some("zoey")), "{file}");
            store.write(&kept).expect("it can be written");
            assert_eq!(store.read().choices.saving, saving, "{file}");
        }
    }

    #[test]
    fn a_broken_file_is_no_problem() {
        let folder = Folder::new("broken");
        std::fs::create_dir_all(&folder.0).expect("a folder");
        std::fs::write(folder.0.join("eye.json"), "{\"voice\":").expect("a file");
        assert_eq!(Store::new(folder.0.clone()).read(), Kept::default());
    }
}
