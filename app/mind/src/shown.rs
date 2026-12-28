//! Antigravity puts every picture of a tool's answer into a file, unless it is as small as a stamp, and its AI has to open that file: one
//! more request, five to seven seconds. But right before it asks its AI, it runs a program of ours and takes along what that one says:
//! https://antigravity.google/docs/hooks. So this gives it the picture there, and the AI sees it together with the answer.
//!
//! That a message of such a program can carry a picture stands nowhere in Google's description. It is in the form that Antigravity 1.6.4
//! reads. One that does not know it any more says so in its log and goes on without the message: then the AI opens the file as before.

use crate::words::{TOLD, text};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// As the connector says it.
const KEEPS_PASSWORDS: &str = "keeps passwords, so what stands there is told to nobody";

/// The word with which this program is started for that.
pub const WORD: &str = "shows-picture";

/// `about`: what Antigravity tells the program, as JSON. Gives what the program answers.
pub(crate) fn picture(about: &str) -> Value {
    let about: Value = serde_json::from_str(about).unwrap_or_default();
    let steps = Path::new(text(&about["artifactDirectoryPath"])).join(".system_generated/steps");
    let Some(count) = about["initialNumSteps"].as_u64() else { return json!({}) };
    // Backwards through the answers of the tools that its AI has not seen. What it has written itself, and what the person has said, has no
    // folder.
    let answers = (0..count).rev().map(|step| steps.join(step.to_string())).take_while(|folder| folder.is_dir());
    let Some((folder, picture)) = answers.into_iter().find_map(|folder| Some((folder.clone(), picture_in(&folder)?)))
    else {
        return json!({});
    };
    // The order is done, and they have been told so. Whether it worked the words show as well, and nobody waits any more. Of an app that
    // keeps passwords the connector tells no words, and so nobody sends its picture unasked.
    let words = fs::read_to_string(folder.join("output.txt")).unwrap_or_default();
    if words.contains(KEEPS_PASSWORDS) || words.lines().any(|line| line.starts_with(TOLD)) {
        return json!({});
    }
    let kind = if picture.ends_with(".png") { "image/png" } else { "image/jpeg" };
    let message =
        json!({"systemMessage": "The picture of that answer.", "media": [{"mimeType": kind, "uri": picture}]});
    json!({"injectSteps": [{"systemMessage": message}]})
}

fn picture_in(folder: &Path) -> Option<String> {
    let mut all: Vec<_> = fs::read_dir(folder).ok()?.flatten().map(|file| file.path()).collect();
    all.sort();
    let is_one = |path: &std::path::PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with("media_") && [".jpg", ".jpeg", ".png"].iter().any(|end| name.ends_with(end))
    };
    all.into_iter().rfind(is_one)?.into_os_string().into_string().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Talk(PathBuf);

    impl Talk {
        fn new(name: &str) -> Talk {
            let folder = std::env::temp_dir().join(format!("eye-mind-shown-{name}-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            Talk(folder)
        }

        fn step(&self, step: u64, words: &str, picture: Option<&str>) {
            let folder = self.0.join(".system_generated/steps").join(step.to_string());
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("output.txt"), words).unwrap();
            picture.into_iter().for_each(|name| fs::write(folder.join(name), "a picture").unwrap());
        }

        /// The picture that goes along when so many steps are there.
        fn shows(&self, count: u64) -> Option<String> {
            let about = json!({"artifactDirectoryPath": self.0, "initialNumSteps": count, "invocationNum": 1});
            let said = picture(&about.to_string());
            if said == json!({}) {
                return None;
            }
            let message = &said["injectSteps"][0]["systemMessage"];
            assert!(message["systemMessage"].is_string() && said.as_object().unwrap().len() == 1);
            let path = Path::new(text(&message["media"][0]["uri"])).strip_prefix(&self.0).unwrap().to_owned();
            let kind = text(&message["media"][0]["mimeType"]);
            Some(format!("{} {kind}", path.strip_prefix(".system_generated/steps").unwrap().display()))
        }
    }

    impl Drop for Talk {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_picture_of_a_tool_goes_along_with_its_answer() {
        let talk = Talk::new("goes-along");
        // 0: the order, 1: what the AI wants, 2: what came of it.
        assert_eq!(talk.shows(1), None);
        talk.step(2, "Window 12 of Shop.", Some("media_0.jpg"));
        assert_eq!(talk.shows(3).as_deref(), Some("2/media_0.jpg image/jpeg"));
        // 3: the picture, 4: the AI, 5 and 6: two tools at once, of which the last one gives none.
        assert_eq!(talk.shows(5), None, "it has seen that one");
        talk.step(5, "Window 13 of Mail.", Some("media_0.png"));
        talk.step(6, "Buttons: 1 Send", None);
        assert_eq!(talk.shows(7).as_deref(), Some("5/media_0.png image/png"));
        talk.step(9, &format!("Window 12.\n{TOLD}\"Opened it.\" Do not say it again."), Some("media_0.jpg"));
        assert_eq!(talk.shows(10), None, "nobody waits for that");
        let secret =
            "Done: 1. Window 9 of Passwords. Passwords keeps passwords, so what stands there is told to nobody.";
        talk.step(11, secret, Some("media_0.jpg"));
        assert_eq!(talk.shows(12), None, "the AI has to ask for that one");
        talk.step(12, "Heard.", Some("media_0.wav"));
        assert_eq!(talk.shows(13), None);
    }

    /// Whatever else comes back would end the answer.
    #[test]
    fn it_says_nothing_when_it_understands_nothing() {
        for about in
            ["", "no", "{}", r#"{"initialNumSteps":3}"#, r#"{"artifactDirectoryPath":"/nowhere","initialNumSteps":9}"#]
        {
            assert_eq!(picture(about), json!({}), "{about}");
        }
    }
}
