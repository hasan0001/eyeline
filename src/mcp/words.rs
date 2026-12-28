//! The words of a window as they are told after each step. The AI keeps in its conversation what it was told, and reads all of
//! that again at every step. So of a window whose words it has it hears only what is new in them and what has gone.

use crate::hub::lock;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// So many letters of what stands in a window are told with its picture, where the AI does not see that one at once.
const READS: usize = 1500;
/// What was told longer ago is told anew, in case that the AI's program has shortened its conversation since.
const HAS: Duration = Duration::from_secs(180);
/// More places in a table of all pairs of lines than this are not compared.
const PAIRS: usize = 4_000_000;

/// The window that was told last, as a whole.
static TOLD: Mutex<Option<Told>> = Mutex::new(None);
struct Told {
    app: String,
    lines: Vec<String>,
    /// So many of them fitted in.
    fit: usize,
    at: Instant,
}

/// The next words are told as a whole: the AI has asked for them, or it never got the last ones.
pub fn forget() {
    *lock(&TOLD) = None;
}

/// What the AI hears of these lines, which stand in the window of `app`.
pub fn tell(app: &str, lines: Vec<String>) -> Option<String> {
    let (whole, fit) = whole(&lines);
    if whole.is_empty() {
        return None;
    }
    let whole = format!("The words in the window of {app} now: {whole}.");
    let mut told = lock(&TOLD);
    let had = told.as_ref().filter(|had| had.app == app && had.at.elapsed() < HAS);
    let news = had.and_then(|had| Some(as_before(app, &news(had, &lines)?)));
    // What costs half as much is worth that it stands in two places.
    if let Some(news) = news.filter(|news| 2 * news.len() <= whole.len()) {
        return Some(news);
    }
    *told = Some(Told { app: app.into(), lines, fit, at: Instant::now() });
    Some(whole)
}

/// All lines in one, as far as they fit in, and how many of them do.
fn whole(lines: &[String]) -> (String, usize) {
    let all = lines.join(" | ");
    let Some((end, _)) = all.char_indices().nth(READS) else { return (all, lines.len()) };
    let mut length = 0;
    let fits = |line: &&String| {
        length += line.len();
        let is_in = length <= end;
        length += " | ".len();
        is_in
    };
    let fit = lines.iter().take_while(fits).count();
    (format!("{} and more", &all[..end]), fit)
}

fn as_before(app: &str, news: &str) -> String {
    if news.is_empty() {
        return format!("The words in the window of {app} are still those that you were told.");
    }
    format!(
        "The words in the window of {app} are still those that you were told, but for these (+ is new, - is gone): {news}. look \
         tells all."
    )
}

/// Where the line `next` stands: after the fewest lines before it that stand together only once, or at the top. None if that
/// would take too many, as in a table that is full of the same numbers.
fn place(was: &[String], now: &[String], next: usize) -> Option<String> {
    if next == 0 {
        return Some("at the top".into());
    }
    let times = |lines: &[String], some: &[String]| lines.windows(some.len()).filter(|all| *all == some).count();
    let before = |many| now.get(next.checked_sub(many)?..next);
    let some = (1..=3).filter_map(before).find(|some| times(now, some) == 1 && times(was, some) < 2)?;
    Some(format!("after \"{}\"", some.join(" | ")))
}

/// What is new and what has gone since, and where. None if there is too much of both to compare, or it cannot be said where.
fn news(had: &Told, now: &[String]) -> Option<String> {
    let was = &had.lines;
    let start = was.iter().zip(now).take_while(|(a, b)| a == b).count();
    let end = was[start..].iter().rev().zip(now[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (old, new) = (&was[start..was.len() - end], &now[start..now.len() - end]);
    let width = new.len() + 1;
    if (old.len() + 1).saturating_mul(width) > PAIRS {
        return None;
    }
    // How many lines the two have in common from here to the end.
    let mut common = vec![0_u32; (old.len() + 1) * width];
    for (i, a) in old.iter().enumerate().rev() {
        for (j, b) in new.iter().enumerate().rev() {
            let (down, right) = (common[(i + 1) * width + j], common[i * width + j + 1]);
            common[i * width + j] = if a == b { common[(i + 1) * width + j + 1] + 1 } else { down.max(right) };
        }
    }
    let (mut i, mut j, mut groups, mut is_open) = (0, 0, Vec::<(String, Vec<String>)>::new(), false);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            (i, j, is_open) = (i + 1, j + 1, false);
            continue;
        }
        let is_gone = j == new.len() || (i < old.len() && common[(i + 1) * width + j] >= common[i * width + j + 1]);
        // Nobody has told of what did not fit in.
        let says =
            if is_gone { (start + i < had.fit).then(|| format!("-{}", old[i])) } else { Some(format!("+{}", new[j])) };
        if let Some(says) = says {
            if !is_open {
                groups.push((place(was, now, start + j)?, Vec::new()));
                is_open = true;
            }
            groups.last_mut()?.1.push(says);
        }
        (i, j) = if is_gone { (i + 1, j) } else { (i, j + 1) };
    }
    Some(groups.iter().map(|(at, group)| format!("{at}: {}", group.join(" | "))).collect::<Vec<_>>().join(" || "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One after the other, since they share what was told.
    static ONE: Mutex<()> = Mutex::new(());

    fn lines(text: &str) -> Vec<String> {
        text.split(" | ").map(str::to_string).collect()
    }

    /// The menu of a made-up shop, in which a basket fills.
    fn shop(basket: &str) -> String {
        let shelf: Vec<_> = (0..30).map(|n| format!("Tea number {n}")).collect();
        format!("Shop | Basket | {basket} | {} | Imprint", shelf.join(" | "))
    }

    #[test]
    fn of_a_window_that_was_told_only_what_is_new_and_what_has_gone_is_told_again() {
        let _one = lock(&ONE);
        forget();
        let tell = |app: &str, text: &str| super::tell(app, lines(text)).unwrap();
        let first = tell("Shop", &shop("0 | empty"));
        assert!(first.starts_with("The words in the window of Shop now: Shop | Basket | 0 | empty | Tea number 0 | "));
        assert_eq!(
            tell("Shop", &shop("0 | empty")),
            "The words in the window of Shop are still those that you were told."
        );
        let news = tell("Shop", &shop("1 | Tea number 7 | 3 euros"));
        assert!(
            news.ends_with(
                "(+ is new, - is gone): after \"Basket\": -0 | -empty | +1 | +Tea number 7 | +3 euros. look tells all."
            ),
            "{news}"
        );
        // Each time against what was told as a whole, so nobody has to put together what came after that.
        let news = tell("Shop", &(shop("1 | Tea number 7 | 3 euros") + " | Thank you"));
        assert!(news.contains("+3 euros || after \"Imprint\": +Thank you. look"), "{news}");
        assert!(tell("Shop", &shop("0 | empty")).ends_with(" that you were told."));
        // Another window, and then this one again.
        assert_eq!(tell("Mail", "Inbox | 3 unread"), "The words in the window of Mail now: Inbox | 3 unread.");
        assert_eq!(tell("Shop", &shop("0 | empty")), first);
        // Another page of the same app.
        let page: Vec<_> = (0..20).map(|n| format!("Coffee number {n}")).collect();
        assert!(tell("Shop", &page.join(" | ")).starts_with("The words in the window of Shop now: Coffee number 0 | "));
        // The AI asks for it, or never got the last answer.
        tell("Shop", &shop("0 | empty"));
        forget();
        assert_eq!(tell("Shop", &shop("0 | empty")), first);
        lock(&TOLD).as_mut().unwrap().at = Instant::now().checked_sub(HAS).unwrap();
        assert_eq!(tell("Shop", &shop("0 | empty")), first, "that was long ago");
        assert_eq!(super::tell("Shop", Vec::new()), None);
    }

    /// "7 | +4" says nothing where every second cell has a 7.
    #[test]
    fn where_something_is_new_can_always_be_told() {
        let _one = lock(&ONE);
        forget();
        let page = |cells: &str| lines(&format!("Prices | {cells} | {}", ["A line about the prices"; 9].join(" | ")));
        let first = tell("Shop", page("7 | 1 | 7 | -2 | 7 | 1 | 5")).unwrap();
        assert!(first.contains(" now: "));
        let news = tell("Shop", page("7 | 1 | 7 | -2 | 7 | +4 | 1 | 5")).unwrap();
        assert!(news.contains("(+ is new, - is gone): after \"-2 | 7\": ++4. look"), "{news}");
        let news =
            tell("Shop", lines(&page("7 | 1 | 7 | -2 | 7 | 1 | 5").join(" | ").replace("Prices", "Sale"))).unwrap();
        assert!(news.contains("(+ is new, - is gone): at the top: -Prices | +Sale. look"), "{news}");
        let row = |cells: usize, more: &str| lines(&(vec!["0"; cells].join(" | ") + more + &" | 0".repeat(cells)));
        tell("Board", row(40, "")).unwrap();
        let news = tell("Board", row(40, " | 3")).unwrap();
        assert!(news.starts_with("The words in the window of Board now: 0 | 0 | "), "{news}");
    }

    #[test]
    fn what_did_not_fit_in_is_not_said_to_be_gone_and_what_is_new_there_is_told() {
        let _one = lock(&ONE);
        forget();
        let page = |end: &str| {
            let all: Vec<_> = (0..200).map(|n| format!("Line {n} of a long page")).collect();
            lines(&(all.join(" | ") + end))
        };
        let first = tell("Shop", page(" | Loading")).unwrap();
        assert!(first.ends_with(" and more.") && !first.contains("Loading"));
        assert_eq!(first.chars().count(), "The words in the window of Shop now:  and more.".len() + READS);
        let news = tell("Shop", page(" | Sent, thank you")).unwrap();
        assert!(news.contains("(+ is new, - is gone): after \"Line 199 of a long page\": +Sent, thank you."), "{news}");
        assert!(!news.contains("Loading"), "{news}");
        assert!(tell("Shop", page("")).unwrap().ends_with("that you were told."));
    }
}
