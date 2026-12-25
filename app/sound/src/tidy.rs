/// What was meant, out of what was said: without "uh", and without the words that somebody says twice while they think.
pub fn tidy(text: &str) -> String {
    let mut words: Vec<&str> =
        text.split_whitespace().filter(|word| !FILLERS.contains(&plain(word).as_str())).collect();
    // "In the in the morning", "say say that". Not "Next tab next tab": at the beginning, twice can mean twice.
    for size in 1..=4 {
        let mut at = 1;
        while at + 2 * size <= words.len() {
            let (first, again) = (&words[at..at + size], &words[at + size..at + 2 * size]);
            let is_twice = !ends_sentence(words[at - 1])
                && !first.iter().any(|word| ends_sentence(word))
                && first.iter().zip(again).all(|(one, other)| plain(one) == plain(other))
                && (size > 1 || !meant_twice(&plain(words[at])));
            if is_twice {
                words.drain(at..at + size);
            } else {
                at += 1;
            }
        }
    }
    // How the recognisers write "Open" when some people say it. No sentence begins like that.
    if words.len() > 2 && plain(words[0]) == "up" && plain(words[1]) == "and" && plain(words[2]) != "running" {
        words.splice(0..2, ["Open"]);
    }
    words.join(" ")
}

/// Whether there is a word in it, and not only "um".
pub fn is_speech(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .any(|word| !word.is_empty() && !["um", "uh", "uhm", "umm", "hm", "hmm", "mm", "ah", "er"].contains(&word))
}

const FILLERS: [&str; 5] = ["uh", "um", "uhm", "umm", "erm"];
const INTENSIFIERS: [&str; 13] =
    ["very", "really", "so", "much", "far", "no", "yes", "bye", "ha", "long", "that", "had", ""];

fn meant_twice(word: &str) -> bool {
    INTENSIFIERS.contains(&word) || word.contains(char::is_numeric)
}

fn plain(word: &str) -> String {
    word.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '\'').collect()
}

fn ends_sentence(word: &str) -> bool {
    word.ends_with(['.', '?', '!'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_what_nobody_meant() {
        for (said, meant) in [
            (
                "Put this uh on the Message Board for Sunday at 3 in the in the afternoon.",
                "Put this on the Message Board for Sunday at 3 in the afternoon.",
            ),
            ("Reply to Robin and say, say that it is ready.", "Reply to Robin and say that it is ready."),
            ("Find the invoice and put it in put it in this folder.", "Find the invoice and put it in this folder."),
            ("Um, open Notes.", "open Notes."),
            ("Up and click up, show me the tasks.", "Open click up, show me the tasks."),
            ("Uh.", ""),
        ] {
            assert_eq!(tidy(said), meant);
        }
    }

    #[test]
    fn leaves_the_rest_alone_because_twice_can_mean_twice() {
        for said in [
            "Next tab next tab",
            "Next tab. Next tab.",
            "Scroll down. Scroll down.",
            "It is very very big.",
            "Type 5 5 7.",
            "I know that that works.",
            "The server is up and running.",
            "Up and running again.",
            "Go up and click it.",
        ] {
            assert_eq!(tidy(said), said);
        }
    }

    #[test]
    fn um_is_no_speech() {
        assert!(!is_speech("Um, hmm.") && !is_speech("") && !is_speech(" ... "));
        assert!(is_speech("Um, go") && is_speech("5"));
    }
}
