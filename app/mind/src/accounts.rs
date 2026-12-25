//! What the two say about the person's plan.

use parts::Account;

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
    }
}
