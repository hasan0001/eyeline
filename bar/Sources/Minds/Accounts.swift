import BarCore

/// What the two say about the person's plan.
extension Account {
    /// `subscriptionType` of Claude Code: "Claude Pro", and in other places of it only "pro".
    init?(claude type: String?) {
        let plan = (type ?? "").lowercased().trimmingPrefix("claude ")
        guard !plan.isEmpty else { return nil }
        self.init(name: "Claude " + plan.capitalized, isSmall: ["pro", "free"].contains(String(plan)))
    }

    /// `planType` of Codex. Those who pay for a middle one are not told its inner name.
    init?(codex type: String?) {
        guard let type, !type.isEmpty, type != "unknown" else { return nil }
        let name = type.hasPrefix("prolite") ? "Pro" : type.replacing("_", with: " ").capitalized
        self.init(name: "ChatGPT " + name, isSmall: ["free", "go", "plus"].contains(type.lowercased()))
    }
}
