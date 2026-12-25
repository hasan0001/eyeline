/// Words that are likely here. A piece of a word that leads to one of them gets a little ahead of the others: "tab" and "tap"
/// are often nearly as good, and only one of them is something to say to a computer.
pub struct Hints(Vec<Vec<char>>);

/// What people say to this program. Tried with 200 recordings: more words, or more ahead, did harm.
const USUAL: [&str; 12] = [
    "tab",
    "next tab",
    "folder",
    "paste",
    "screenshot",
    "desktop",
    "downloads",
    "scroll down",
    "scroll up",
    "click on",
    "open",
    "undo",
];
const BEGINS: f32 = 2.0;
const GOES_ON: f32 = 3.0;

impl Hints {
    /// The most that a piece can get.
    pub const MOST: f32 = GOES_ON;

    pub fn new(names: &[String]) -> Self {
        let words = names.iter().map(String::as_str).chain(USUAL);
        Self(words.map(|word| format!(" {}", word.to_lowercase()).chars().collect()).collect())
    }

    pub fn bonus(&self, piece: &str, after: &str) -> f32 {
        let new: Vec<char> = piece.chars().flat_map(char::to_lowercase).collect();
        let Some(&first) = new.first().filter(|first| **first == ' ' || first.is_alphabetic()) else { return 0.0 };
        let mut last: Vec<char> = after.chars().rev().take(24).flat_map(char::to_lowercase).collect();
        last.reverse();
        let mut best: f32 = 0.0;
        for word in &self.0 {
            if first == ' ' && new.len() > 1 && word.starts_with(&new) {
                best = best.max(if new.len() == word.len() { GOES_ON } else { BEGINS });
            }
            for had in (2..=last.len().min(word.len() - 1)).rev() {
                if word[had..].starts_with(&new) && last.ends_with(&word[..had]) {
                    return GOES_ON;
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hints() -> Hints {
        Hints::new(&["ClickUp".to_owned(), "DaVinci Resolve".to_owned()])
    }

    #[test]
    fn helps_a_word_that_is_likely_here() {
        let hints = hints();
        assert!(hints.bonus(" ta", "Next") > 0.0);
        assert!(hints.bonus("b", "Close the ta") > hints.bonus(" ta", "Close the"));
        assert_eq!(hints.bonus("p", "Close the ta"), 0.0);
        assert!(hints.bonus("V", "Render it in Da") > 0.0);
        assert!(hints.bonus(" Res", "Render it in DaVinci") > 0.0);
    }

    #[test]
    fn helps_nothing_else() {
        let hints = hints();
        assert_eq!(hints.bonus(" the", "Open"), 0.0);
        assert_eq!(hints.bonus(".", "Next tab"), 0.0);
        // The middle of a word is not its beginning.
        assert_eq!(hints.bonus("b", "Go to the data"), 0.0);
    }
}
