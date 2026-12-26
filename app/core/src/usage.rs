//! How much the person uses Eyeline, and how full their plan is. The plan is what the AI's own program tells: everything that
//! uses it counts there, not only Eyeline. The same as `Usage` in `bar/Sources/BarCore`.

use crate::habits::write;
use parts::{Account, Saving, Window};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// In percent. From `FULL` on it saves with every plan. Of the others the person is told.
const HALF: f64 = 50.0;
const FULL: f64 = 75.0;
const NEARLY_FULL: f64 = 90.0;
/// In hours.
const WEEK: u32 = 168;
const DAY: i64 = 24 * 60 * 60;
const WEEKDAYS: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];

/// Now, and how much later it is where the person is than in Greenwich, both in seconds.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub now: i64,
    pub ahead: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Day {
    all: u32,
    /// Of them, those that Eyeline has done without the AI. They use nothing.
    alone: u32,
    /// So often the AI had begun and the person went on speaking, so that it got the sentence once more. It costs as much as
    /// a sentence, and nobody sees it but in the file.
    #[serde(default)]
    again: u32,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    /// By the day, counted from 1970, for a week.
    days: BTreeMap<i64, Day>,
    /// By the name of the AI.
    plans: BTreeMap<String, Vec<Window>>,
    /// By the name of the AI. Kept, so that the right model talks from the first word on.
    accounts: BTreeMap<String, Account>,
    /// The names of the accounts of which it has been said that Eyeline saves for them.
    said_accounts: Vec<String>,
    /// The ends of the windows of which it has been said that they are half used, or more than that.
    said_half: Vec<u64>,
    /// The same, that they are nearly full.
    said: Vec<u64>,
    #[serde(skip)]
    file: Option<PathBuf>,
}

impl Clock {
    pub fn here() -> Clock {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
        Clock { now: now.try_into().unwrap_or(0), ahead: ahead() }
    }

    fn day(self) -> i64 {
        (self.now + self.ahead).div_euclid(DAY)
    }

    /// "10:10 PM", and with the day when that is not today.
    fn spell(self, time: u64) -> String {
        let there = i64::try_from(time).unwrap_or(0) + self.ahead;
        let (day, minute) = (there.div_euclid(DAY), there.rem_euclid(DAY) / 60);
        let (hour, half) = (minute / 60, if minute < 12 * 60 { "AM" } else { "PM" });
        let hour = format!("{}:{:02} {half}", if hour % 12 == 0 { 12 } else { hour % 12 }, minute % 60);
        if day == self.day() { hour } else { format!("{} {hour}", WEEKDAYS[day.rem_euclid(7) as usize]) }
    }
}

impl Usage {
    /// What cannot be read begins anew.
    pub fn read(file: PathBuf) -> Usage {
        let known = std::fs::read(&file).ok().and_then(|text| serde_json::from_slice(&text).ok());
        Usage { file: Some(file), ..known.unwrap_or_default() }
    }

    /// What cannot be written is known until the program ends.
    fn save(&self) {
        if let Some(file) = &self.file
            && let Ok(text) = serde_json::to_vec(self)
        {
            let _ = write(file, &text);
        }
    }

    /// Sentences that the person has finished and that something came of.
    pub fn count(&mut self, orders: u32, alone: bool, clock: Clock) {
        if orders == 0 {
            return;
        }
        let today = clock.day();
        self.days.retain(|day, _| *day > today - 7);
        let day = self.days.entry(today).or_default();
        day.all += orders;
        day.alone += if alone { orders } else { 0 };
        self.save();
    }

    pub fn sent_again(&mut self, clock: Clock) {
        self.days.entry(clock.day()).or_default().again += 1;
    }

    /// Gives what is to be said: once for each window that is half used, and once more when it is nearly full. `saving`: none when
    /// there is no small model.
    pub fn learn(&mut self, plan: Vec<Window>, mind: &str, saving: Option<Saving>, clock: Clock) -> Option<String> {
        for said in [&mut self.said, &mut self.said_half] {
            said.retain(|until| goes_on(Some(*until), clock));
        }
        let new = plan.iter().filter(|window| goes_on(window.until, clock)).find_map(|window| {
            let is_nearly_full = window.used >= NEARLY_FULL;
            // Half a week is no news, and half of five hours is.
            let counts = is_nearly_full || (window.used >= HALF && window.hours < WEEK);
            let said = if is_nearly_full { &self.said } else { &self.said_half };
            let until = window.until.filter(|until| counts && !said.contains(until))?;
            Some((until, is_nearly_full, window.used, window.hours))
        });
        self.plans.insert(mind.into(), plan);
        if let Some((until, is_nearly_full, ..)) = new {
            self.said_half.push(until);
            self.said.extend(is_nearly_full.then_some(until));
        }
        self.save();
        let (until, _, used, hours) = new?;
        let time = if hours == WEEK { "this week".into() } else { format!("these {hours} hours") };
        let used = format!("Your {mind} plan is {used:.0} percent used for {time}, until {}.", clock.spell(until));
        Some(match saving {
            _ if self.saves(mind, saving, clock) => format!("{used} I am saving usage already."),
            Some(Saving::Never) => {
                format!("{used} If you let me save usage, in my menu under Usage, I use much less.")
            }
            _ => used,
        })
    }

    /// Gives what is to be said, once for each account for which Eyeline saves by itself. None: its program does not know the plan, so
    /// what was known of an older one is over.
    pub fn learn_account(&mut self, account: Option<Account>, mind: &str, saving: Option<Saving>) -> Option<String> {
        let Some(account) = account else {
            self.accounts.remove(mind);
            self.save();
            return None;
        };
        let is_news =
            account.is_small && saving == Some(Saving::Automatic) && !self.said_accounts.contains(&account.name);
        let name = account.name.clone();
        self.accounts.insert(mind.into(), account);
        self.said_accounts.extend(is_news.then(|| name.clone()));
        self.save();
        is_news.then(|| {
            // Google's small plans only have small models.
            if mind == "Antigravity" {
                return format!(
                    "{name} is a small plan, so I save usage where I can. You can change that in my menu, under Usage."
                );
            }
            format!(
                "{name} is a small plan, so I use a small model, which makes it last about ten times longer. You can change that \
                 in my menu, under Usage."
            )
        })
    }

    pub fn knows_account(&self, mind: &str) -> bool {
        self.accounts.contains_key(mind)
    }

    pub fn saves(&self, mind: &str, saving: Option<Saving>, clock: Clock) -> bool {
        let is_full = |window: &Window| window.used >= FULL && goes_on(window.until, clock);
        match saving {
            Some(Saving::Always) => true,
            Some(Saving::Automatic) => {
                self.accounts.get(mind).is_some_and(|account| account.is_small)
                    || self.plans.get(mind).is_some_and(|plan| plan.iter().any(is_full))
            }
            Some(Saving::Never) | None => false,
        }
    }

    /// For the person to read.
    pub fn lines(&self, mind: &str, clock: Clock) -> Vec<String> {
        let today = clock.day();
        let sum = |from: i64| {
            let days = self.days.range(from..=today).map(|(_, day)| day);
            days.fold((0, 0), |(all, alone), day| (all + day.all, alone + day.alone))
        };
        let text = |when: &str, (all, alone): (u32, u32)| {
            let orders = if all == 1 { "order" } else { "orders" };
            let alone = if alone > 0 { format!(", {alone} of them without {mind}") } else { String::new() };
            format!("{when}: {all} {orders}{alone}")
        };
        let mut lines = vec![text("Today", sum(today)), text("In 7 days", sum(today - 6))];
        let is_current = |window: &&Window| window.until.is_none() || goes_on(window.until, clock);
        let mut plan = self.plans.get(mind).into_iter().flatten().filter(is_current).peekable();
        if plan.peek().is_none() {
            lines.push(format!("{mind} has not told how full your plan is"));
            return lines;
        }
        let plan_name = self.accounts.get(mind).map_or(format!("Your {mind} plan"), |account| account.name.clone());
        lines.push(format!("{plan_name}, with everything that uses it:"));
        lines.extend(plan.map(|window| {
            let time = if window.hours == WEEK { "This week".into() } else { format!("These {} hours", window.hours) };
            let until = window.until.map_or(String::new(), |until| format!(", until {}", clock.spell(until)));
            format!("{time}: {:.0} % used{until}", window.used)
        }));
        lines
    }
}

/// Whether a window that ends then has not ended yet.
fn goes_on(until: Option<u64>, clock: Clock) -> bool {
    until.and_then(|until| i64::try_from(until).ok()).is_some_and(|end| end > clock.now)
}

#[cfg(unix)]
fn ahead() -> i64 {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut there: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut there).is_null() { 0 } else { there.tm_gmtoff }
    }
}

#[cfg(windows)]
fn ahead() -> i64 {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    use windows::Win32::System::Time::SystemTimeToFileTime;
    let seconds = |time: SYSTEMTIME| {
        let mut file = FILETIME::default();
        unsafe { SystemTimeToFileTime(&time, &mut file) }.ok()?;
        Some((i64::from(file.dwHighDateTime) << 32 | i64::from(file.dwLowDateTime)) / 10_000_000)
    };
    let (there, greenwich) = unsafe { (GetLocalTime(), GetSystemTime()) };
    // To the quarter of an hour, because the two were not read at the same moment.
    let apart = seconds(there).zip(seconds(greenwich)).map_or(0, |(there, greenwich)| there - greenwich);
    (apart + 450).div_euclid(900) * 900
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wednesday, December 23, 2026, noon, two hours ahead of Greenwich.
    const NOON: Clock = Clock { now: 1_798_020_000, ahead: 2 * 3600 };

    fn after(hours: i64) -> Clock {
        Clock { now: NOON.now + hours * 3600, ..NOON }
    }

    fn window(hours: u32, used: f64, ends: i64) -> Window {
        Window { hours, used, until: u64::try_from(after(ends).now).ok() }
    }

    #[test]
    fn says_how_many_orders_there_were_and_how_full_the_plan_is() {
        let mut usage = Usage::default();
        let none = ["Today: 0 orders", "In 7 days: 0 orders", "Claude has not told how full your plan is"];
        assert_eq!(usage.lines("Claude", NOON), none);
        usage.count(9, false, after(-8 * 24));
        usage.count(1, false, after(-24));
        usage.count(51, false, NOON);
        usage.count(30, true, NOON);
        usage.learn(vec![window(5, 62.4, 3), window(168, 48.0, 50)], "Claude", Some(Saving::Never), NOON);
        assert_eq!(
            usage.lines("Claude", NOON),
            [
                "Today: 81 orders, 30 of them without Claude",
                "In 7 days: 82 orders, 30 of them without Claude",
                "Your Claude plan, with everything that uses it:",
                "These 5 hours: 62 % used, until 3:00 PM",
                "This week: 48 % used, until Friday 2:00 PM",
            ]
        );
        let later = usage.lines("Claude", after(4));
        assert!(later.len() == 4 && later[3].starts_with("This week"), "the five hours are over");
        assert_eq!(usage.lines("ChatGPT", NOON)[2], "ChatGPT has not told how full your plan is");
    }

    #[test]
    fn says_once_for_each_window_that_it_is_half_used_and_nearly_full() {
        let mut usage = Usage::default();
        let mut learn =
            |used, hours, ends, saving| usage.learn(vec![window(hours, used, ends)], "Claude", saving, NOON);
        let (never, automatic) = (Some(Saving::Never), Some(Saving::Automatic));
        assert_eq!(learn(49.0, 5, 3, never), None);
        assert_eq!(
            learn(52.0, 5, 3, never).as_deref(),
            Some(
                "Your Claude plan is 52 percent used for these 5 hours, until 3:00 PM. If you let me save usage, in my menu \
                 under Usage, I use much less."
            )
        );
        assert_eq!(learn(80.0, 5, 3, never), None);
        assert!(learn(90.0, 5, 3, never).is_some_and(|said| said.starts_with("Your Claude plan is 90 percent used")));
        assert_eq!(learn(95.0, 5, 3, never), None);
        let said = learn(91.0, 5, 5, automatic).expect("another window");
        assert!(said.ends_with("until 5:00 PM. I am saving usage already."), "{said}");
        assert_eq!(learn(55.0, 5, 5, automatic), None, "it has said more than that already");
        assert_eq!(learn(60.0, 168, 50, never), None, "half a week is no news");
        assert!(learn(90.0, 168, 50, never).is_some());
        assert!(
            learn(50.0, 5, 6, automatic).is_some_and(|said| said.ends_with("until 6:00 PM.")),
            "it does not save yet"
        );
        assert!(learn(50.0, 5, 7, None).is_some_and(|said| said.ends_with("until 7:00 PM.")), "it cannot");
    }

    #[test]
    fn saves_by_itself_with_a_small_plan_and_with_any_plan_that_gets_full() {
        let mut usage = Usage::default();
        let (never, automatic, always) = (Some(Saving::Never), Some(Saving::Automatic), Some(Saving::Always));
        assert!(!usage.saves("Claude", automatic, NOON) && usage.saves("Claude", always, NOON));
        usage.learn(vec![window(5, 74.0, 3)], "Claude", automatic, NOON);
        assert!(!usage.saves("Claude", automatic, NOON));
        usage.learn(vec![window(5, 75.0, 3)], "Claude", automatic, NOON);
        assert!(usage.saves("Claude", automatic, NOON) && !usage.saves("Claude", never, NOON));
        assert!(!usage.saves("Claude", None, NOON), "there is no small model");
        assert!(!usage.saves("Claude", automatic, after(4)), "the five hours are over");

        let plus = || Account { name: "ChatGPT Plus".into(), is_small: true };
        assert_eq!(usage.learn_account(Some(plus()), "ChatGPT", never), None);
        assert!(!usage.saves("ChatGPT", never, NOON));
        assert_eq!(
            usage.learn_account(Some(plus()), "ChatGPT", automatic).as_deref(),
            Some(
                "ChatGPT Plus is a small plan, so I use a small model, which makes it last about ten times longer. You can \
                 change that in my menu, under Usage."
            )
        );
        assert_eq!(usage.learn_account(Some(plus()), "ChatGPT", automatic), None, "once is enough");
        // It only has small models, so nothing is said of one.
        let googles = Account { name: "Google AI Plus".into(), is_small: true };
        assert_eq!(
            usage.learn_account(Some(googles), "Antigravity", automatic).as_deref(),
            Some(
                "Google AI Plus is a small plan, so I save usage where I can. You can change that in my menu, under Usage."
            )
        );
        assert!(usage.saves("ChatGPT", automatic, NOON));
        let max = Account { name: "Claude Max".into(), is_small: false };
        assert_eq!(usage.learn_account(Some(max), "Claude", automatic), None);
        usage.learn(vec![window(5, 30.0, 3)], "ChatGPT", automatic, NOON);
        assert_eq!(usage.lines("ChatGPT", NOON)[2], "ChatGPT Plus, with everything that uses it:");
        assert_eq!(usage.learn_account(None, "ChatGPT", automatic), None);
        assert!(!usage.saves("ChatGPT", automatic, NOON), "now they pay in another way");
    }

    #[test]
    fn a_file_from_before_is_still_read_and_the_account_is_kept() {
        let file = std::env::temp_dir().join(format!("eyeline-usage-old-{}.json", std::process::id()));
        let old = r#"{"days":{"20810":{"all":3,"alone":1}},"plans":{"Claude":[{"hours":5,"used":40,"until":null}]},"said":[]}"#;
        std::fs::write(&file, old).unwrap();
        let mut usage = Usage::read(file.clone());
        assert_eq!(usage.lines("Claude", NOON)[0], "Today: 3 orders, 1 of them without Claude");
        let pro = Account { name: "Claude Pro".into(), is_small: true };
        usage.learn_account(Some(pro.clone()), "Claude", Some(Saving::Automatic));
        let mut again = Usage::read(file.clone());
        std::fs::remove_file(file).unwrap();
        assert!(again.saves("Claude", Some(Saving::Automatic), NOON), "before its program has said anything");
        assert_eq!(
            again.learn_account(Some(pro), "Claude", Some(Saving::Automatic)),
            None,
            "it was said the last time"
        );
    }

    #[test]
    fn keeps_what_went_to_the_ai_in_vain() {
        let file = std::env::temp_dir().join(format!("eyeline-usage-{}.json", std::process::id()));
        let mut usage = Usage::read(file.clone());
        usage.sent_again(NOON);
        usage.count(1, false, NOON);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            r#"{"days":{"20810":{"all":1,"alone":0,"again":1}},"plans":{},"accounts":{},"said_accounts":[],"said_half":[],"said":[]}"#
        );
        assert_eq!(Usage::read(file.clone()), usage);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn this_computer_knows_how_late_it_is() {
        let here = Clock::here();
        assert!(here.now > 1_790_000_000 && here.ahead.abs() <= 14 * 3600 && here.ahead % 900 == 0, "{here:?}");
    }
}
