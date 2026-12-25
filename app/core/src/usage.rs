//! How much the person uses Eyeline, and how full their plan is. The plan is what the AI's own program tells: everything that
//! uses it counts there, not only Eyeline. The same as `Usage` in `bar/Sources/BarCore`.

use crate::habits::write;
use parts::{Saving, Window};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// In percent.
const NEARLY_FULL: f64 = 90.0;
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
    /// The ends of the windows of which it has been said that they are nearly full.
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

    /// Gives what is to be said, once for each window that is nearly full. `saving`: none when there is no small model.
    pub fn learn(&mut self, plan: Vec<Window>, mind: &str, saving: Option<Saving>, clock: Clock) -> Option<String> {
        self.said.retain(|until| i64::try_from(*until).is_ok_and(|until| until > clock.now));
        let new = full(&plan, clock).find_map(|window| {
            let until = window.until.filter(|until| !self.said.contains(until))?;
            Some((until, window.used, window.hours))
        });
        self.plans.insert(mind.into(), plan);
        if let Some((until, ..)) = new {
            self.said.push(until);
        }
        self.save();
        let (until, used, hours) = new?;
        let time = if hours == 168 { "this week".into() } else { format!("these {hours} hours") };
        let used = format!("Your {mind} plan is {used:.0} percent used for {time}, until {}.", clock.spell(until));
        Some(match saving {
            None => used,
            Some(Saving::Never) => format!(
                "{used} If you switch on Save usage in my menu, I use much less, but now and then I miss a step."
            ),
            Some(Saving::WhenNearlyFull) => format!("{used} I save usage until then."),
            Some(Saving::Always) => format!("{used} I am saving usage already."),
        })
    }

    pub fn saves(&self, mind: &str, saving: Option<Saving>, clock: Clock) -> bool {
        match saving {
            Some(Saving::Always) => true,
            Some(Saving::WhenNearlyFull) => self.plans.get(mind).is_some_and(|plan| full(plan, clock).next().is_some()),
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
        let goes_on =
            |window: &&Window| window.until.is_none_or(|until| i64::try_from(until).is_ok_and(|end| end > clock.now));
        let mut plan = self.plans.get(mind).into_iter().flatten().filter(goes_on).peekable();
        if plan.peek().is_none() {
            lines.push(format!("{mind} has not told how full your plan is"));
            return lines;
        }
        lines.push(format!("Your {mind} plan, with everything that uses it:"));
        lines.extend(plan.map(|window| {
            let time = if window.hours == 168 { "This week".into() } else { format!("These {} hours", window.hours) };
            let until = window.until.map_or(String::new(), |until| format!(", until {}", clock.spell(until)));
            format!("{time}: {:.0} % used{until}", window.used)
        }));
        lines
    }
}

fn full(plan: &[Window], clock: Clock) -> impl Iterator<Item = &Window> {
    let goes_on = move |window: &Window| {
        window.until.and_then(|until| i64::try_from(until).ok()).is_some_and(|end| end > clock.now)
    };
    plan.iter().filter(move |window| window.used >= NEARLY_FULL && goes_on(window))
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
    fn says_once_for_each_window_that_it_is_nearly_full() {
        let mut usage = Usage::default();
        let (never, nearly) = (Some(Saving::Never), Some(Saving::WhenNearlyFull));
        assert_eq!(usage.learn(vec![window(5, 89.0, 3)], "Claude", never, NOON), None);
        assert!(!usage.saves("Claude", nearly, NOON));
        let said = usage.learn(vec![window(5, 90.0, 3)], "Claude", never, NOON).expect("a sentence");
        let begins =
            "Your Claude plan is 90 percent used for these 5 hours, until 3:00 PM. If you switch on Save usage";
        assert!(said.starts_with(begins), "{said}");
        assert_eq!(usage.learn(vec![window(5, 95.0, 3)], "Claude", never, NOON), None);
        assert!(!usage.saves("Claude", never, NOON), "it offers it, and does not do it by itself");
        assert!(usage.saves("Claude", nearly, NOON) && !usage.saves("Claude", nearly, after(4)));
        let said = usage.learn(vec![window(5, 91.0, 5)], "Claude", nearly, NOON).expect("another window");
        assert!(said.ends_with("I save usage until then."));
        assert!(usage.saves("ChatGPT", Some(Saving::Always), NOON) && !usage.saves("ChatGPT", None, NOON));
    }

    #[test]
    fn keeps_what_went_to_the_ai_in_vain() {
        let file = std::env::temp_dir().join(format!("eyeline-usage-{}.json", std::process::id()));
        let mut usage = Usage::read(file.clone());
        usage.sent_again(NOON);
        usage.count(1, false, NOON);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            r#"{"days":{"20810":{"all":1,"alone":0,"again":1}},"plans":{},"said":[]}"#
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
