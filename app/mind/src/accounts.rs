//! What the two say about the person's plan.

use crate::words::{list, text};
use parts::{Account, Window};
use serde_json::Value;

/// `subscriptionType` of Claude Code: "Claude Pro", and in other places of it only "pro".
pub(crate) fn of_claude(plan: &str) -> Option<Account> {
    let plan = plan.trim();
    let (before, rest) = plan.split_at_checked("claude ".len()).unwrap_or(("", plan));
    let plan = if before.eq_ignore_ascii_case("claude ") { rest } else { plan };
    account("Claude", plan, &["pro", "free"])
}

/// `planType` of Codex. Those who pay for a middle one are not told its inner name.
pub(crate) fn of_codex(plan: &str) -> Option<Account> {
    let plan = if plan.starts_with("prolite") { "pro" } else { plan };
    account("ChatGPT", &plan.replace('_', " "), &["free", "go", "plus"])
}

/// `tier` of Antigravity: "g1-pro-tier" and "Google AI Pro". The one for 20 dollars is not small: five hours of it hold hundreds of
/// orders with the large model. Those below it have no large one, but a film in the room could use them up.
pub(crate) fn of_google(id: &str, name: &str) -> Option<Account> {
    let is_small = ["free", "plus"].iter().any(|small| id.contains(small) || name.to_lowercase().contains(small));
    let name = name.trim();
    (!name.is_empty()).then(|| Account { name: name.into(), is_small })
}

/// What `agy usage --json` says about the models of the same kind as this one: Google's own, or those of others.
pub(crate) fn google_plan(said: &[u8], model: &str) -> Option<Vec<Window>> {
    let said: Value = serde_json::from_slice(said).ok()?;
    let kind = if model.is_empty() || model.starts_with("gemini") { "gemini-" } else { "3p-" };
    let groups = list(&said["command"]["data"]["groups"]);
    let window = |one: &Value| {
        let hours = match text(&one["window"]) {
            "5h" => 5,
            "weekly" => 7 * 24,
            _ => return None,
        };
        let until = seconds(text(&one["reset_time"]));
        // Such programs leave out what is zero, and then nothing is left.
        let left = one["remaining_fraction"].as_f64().or(until.map(|_| 0.0))?;
        Some(Window { hours, used: (1000.0 * (1.0 - left)).round() / 10.0, until })
    };
    let all = groups.iter().flat_map(|group| list(&group["buckets"])).filter(|one| text(&one["id"]).starts_with(kind));
    let mut plan: Vec<_> = all.filter_map(window).collect();
    plan.sort_by_key(|window| window.hours);
    (!plan.is_empty()).then_some(plan)
}

/// "2026-12-29T07:03:18Z" in seconds since 1970.
fn seconds(time: &str) -> Option<u64> {
    let numbers: Vec<u64> = time
        .strip_suffix('Z')?
        .split(['-', 'T', ':'])
        .map(|part| part.split('.').next()?.parse().ok())
        .collect::<Option<_>>()?;
    let [year, month, day, hour, minute, second] = numbers[..] else { return None };
    let is_leap = |year: u64| year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let years: u64 = (1970..year).map(|year| 365 + u64::from(is_leap(year))).sum();
    let months = before.get(usize::try_from(month).ok()?.checked_sub(1)?)? + u64::from(month > 2 && is_leap(year));
    let days = years + months + day.checked_sub(1)?;
    Some(((days * 24 + hour) * 60 + minute) * 60 + second)
}

/// None when nobody knows what it is.
fn account(ai: &str, plan: &str, small: &[&str]) -> Option<Account> {
    let is_small = small.iter().any(|small| plan.eq_ignore_ascii_case(small));
    let name = plan.split_whitespace().map(capital).collect::<Vec<_>>().join(" ");
    let is_known = !plan.is_empty() && plan != "unknown";
    is_known.then(|| Account { name: format!("{ai} {name}"), is_small })
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_plans_are_small() {
        let of = |account: Option<Account>| account.map(|account| (account.name, account.is_small));
        let is = |name: &str, is_small| Some((name.to_string(), is_small));
        for (plan, account) in [
            ("Claude Pro", is("Claude Pro", true)),
            ("claude free", is("Claude Free", true)),
            ("pro", is("Claude Pro", true)),
            ("Claude Max", is("Claude Max", false)),
            ("max", is("Claude Max", false)),
            ("", None),
        ] {
            assert_eq!(of(of_claude(plan)), account, "{plan}");
        }
        for (plan, account) in [
            ("free", is("ChatGPT Free", true)),
            ("go", is("ChatGPT Go", true)),
            ("plus", is("ChatGPT Plus", true)),
            ("pro", is("ChatGPT Pro", false)),
            ("prolite", is("ChatGPT Pro", false)),
            ("edu_plus", is("ChatGPT Edu Plus", false)),
            ("unknown", None),
            ("", None),
        ] {
            assert_eq!(of(of_codex(plan)), account, "{plan}");
        }
        for (id, name, is_small) in [
            ("g1-pro-tier", "Google AI Pro", false),
            ("g1-ultra-tier", "Google AI Ultra", false),
            ("free-tier", "Antigravity", true),
            ("", "Google AI Plus", true),
        ] {
            assert_eq!(of(of_google(id, name)), is(name, is_small));
        }
        assert_eq!(of(of_google("", "")), None);
    }

    #[test]
    fn reads_what_is_left_of_a_plan_of_google() {
        // As version 1.6.4 says it, without the words around it.
        let said = r#"{"command":{"name":"usage","data":{"groups":[
            {"name":"Gemini Models","buckets":[
                {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.994327962398529,"reset_time":"2026-12-29T07:03:18Z"},
                {"id":"gemini-5h","window":"5h","remaining_fraction":0.25,"reset_time":"2026-12-26T13:47:18Z"}]},
            {"name":"Claude and GPT models","buckets":[
                {"id":"3p-weekly","window":"weekly","remaining_fraction":1}]}]}}}"#;
        let five_hours = Window { hours: 5, used: 75.0, until: Some(1_798_292_838) };
        let week = Window { hours: 168, used: 0.6, until: Some(1_798_527_798) };
        for model in ["", "gemini-4-neon"] {
            assert_eq!(google_plan(said.as_bytes(), model), Some(vec![five_hours.clone(), week.clone()]));
        }
        let of_others = Window { hours: 168, used: 0.0, until: None };
        assert_eq!(google_plan(said.as_bytes(), "claude-opus-5-5"), Some(vec![of_others]));
        let used_up = said.replace(r#""remaining_fraction":0.25,"#, "");
        assert_eq!(google_plan(used_up.as_bytes(), "").unwrap()[0].used, 100.0, "what is zero is left out");
        for nothing in ["", "{}", "Not signed in"] {
            assert_eq!(google_plan(nothing.as_bytes(), ""), None);
        }
        assert_eq!(seconds("2028-03-01T00:00:00Z"), Some(1_835_481_600), "after a leap day");
        assert_eq!(seconds("2026-12-29T07:03:18.5Z"), week.until);
        assert_eq!(
            (seconds("tomorrow"), seconds("2026-13-01T00:00:00Z"), seconds("2026-00-00T00:00:00Z")),
            (None, None, None)
        );
    }
}
