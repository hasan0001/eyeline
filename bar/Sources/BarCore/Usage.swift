import Foundation

/// When the small model does the talk.
public enum Saving: String, Sendable, Codable {
    /// With a small plan always, and with a large one when it gets full.
    case automatic
    case never, always

    /// `kept`: what was chosen earlier. Before there was `automatic` one could choose "when the plan is 90 % used".
    public init(kept: String?) { self = kept.flatMap(Saving.init) ?? .automatic }

    /// For the person to read, before they choose it.
    public static func meaning(for mind: String) -> String {
        "Saving: a small model does it, and uses about \(mind == "Antigravity" ? "half as much" : "ten times less")."
    }
}

/// What the person pays for, as their AI's own program tells it.
public struct Account: Sendable, Equatable, Codable {
    /// "ChatGPT Plus"
    public var name: String
    /// A talk with a large model would use it up within the hour.
    public var isSmall: Bool

    public init(name: String, isSmall: Bool) { (self.name, self.isSmall) = (name, isSmall) }
}

/// How much the person uses Eyeline, and how full their plan is. The plan is what the AI's own program tells: everything that
/// uses it counts there, not only Eyeline.
public struct Usage: Codable, Equatable, Sendable {
    struct Day: Codable, Equatable, Sendable {
        var all = 0
        /// Of them, those that Eyeline has done without the AI. They use nothing.
        var alone = 0
        /// So often the AI had begun and the person went on speaking, so that it got the sentence once more. It costs as much
        /// as a sentence, and nobody sees it but in the file.
        var again = 0
    }

    /// By the day, "2026-12-23", for a week.
    private var days: [String: Day] = [:]
    /// By the name of the AI.
    private var plans: [String: [Window]] = [:]
    /// By the name of the AI. Kept, so that the right model talks from the first word on.
    private var accounts: [String: Account]?
    /// The accounts of which it has been said that Eyeline saves for them.
    private var saidSaves: [String]?
    /// The windows of which it has been said how full they are: their ends, and with a half, that they are half full.
    private var said: [Double] = []

    /// In percent. From `full` on it saves with every plan.
    static let half = 50.0, full = 75.0, nearlyFull = 90.0

    public init() {}

    // MARK: What happens

    /// Sentences that the person has finished and that something came of.
    public mutating func count(_ orders: Int, alone: Bool = false, now: Date = .now) {
        guard orders > 0 else { return }
        let week = Set(Self.week(now))
        days = days.filter { week.contains($0.key) }
        days[Self.name(now), default: Day()].all += orders
        if alone { days[Self.name(now)]!.alone += orders }
    }

    mutating func sentAgain(now: Date = .now) { days[Self.name(now), default: Day()].again += 1 }

    /// Gives what is to be said: once for each window that is half used, and once more when it is nearly full.
    public mutating func learn(_ plan: [Window], of mind: String, _ saving: Saving, canSave: Bool, now: Date = .now) -> String? {
        plans[mind] = plan
        said = said.filter { $0 > now.timeIntervalSince1970 }
        // Half a week is no news, and half of five hours is.
        let marks = plan.compactMap { window -> (Window, Double, Double)? in
            guard let until = window.until, until > now.timeIntervalSince1970 else { return nil }
            if window.used >= Self.nearlyFull { return (window, until, until) }
            return window.used >= Self.half && window.hours < 168 ? (window, until, until + 0.5) : nil
        }
        guard let (window, until, mark) = marks.first(where: { !said.contains($0.2) }) else { return nil }
        said += [mark, until + 0.5]
        let used = "Your \(mind) plan is \(Int(window.used)) percent used for \(window.hours == 168 ? "this week" : "these \(window.hours) hours"), until \(Self.spoken(until, now))."
        guard canSave else { return used }
        if saves(mind, saving, now: now) { return used + " I am saving usage already." }
        return saving == .never ? used + " If you let me save usage, in my menu under Usage, I use much less." : used
    }

    /// Gives what is to be said, once for each account for which Eyeline saves by itself. Nil: its program does not know the plan, so
    /// what was known of an older one is over.
    public mutating func learn(_ account: Account?, of mind: String, _ saving: Saving, canSave: Bool) -> String? {
        accounts = accounts ?? [:]
        accounts![mind] = account
        guard let account, account.isSmall, canSave, saving == .automatic, saidSaves?.contains(account.name) != true else { return nil }
        saidSaves = (saidSaves ?? []) + [account.name]
        // Google's small plans only have small models.
        if mind == "Antigravity" { return "\(account.name) is a small plan, so I save usage where I can. You can change that in my menu, under Usage." }
        return "\(account.name) is a small plan, so I use a small model, which makes it last about ten times longer. You can change that in my menu, under Usage."
    }

    func saves(_ mind: String, _ saving: Saving, now: Date = .now) -> Bool {
        switch saving {
        case .always: true
        case .never: false
        case .automatic:
            accounts?[mind]?.isSmall == true
                || (plans[mind] ?? []).contains { $0.used >= Self.full && ($0.until ?? 0) > now.timeIntervalSince1970 }
        }
    }

    // MARK: For the person to read

    /// "Today: 81 orders, 30 of them without Claude".
    public func today(_ mind: String, now: Date = .now) -> String { Self.text("Today", [days[Self.name(now)] ?? Day()], mind) }

    public func lines(_ mind: String, now: Date = .now) -> [String] {
        let plan = (plans[mind] ?? []).filter { ($0.until ?? .infinity) > now.timeIntervalSince1970 }
        let windows = plan.map { window in
            let until = window.until.map { ", until " + Self.spoken($0, now) } ?? ""
            return "\(window.hours == 168 ? "This week" : "These \(window.hours) hours"): \(Int(window.used.rounded())) % used\(until)"
        }
        let all = [today(mind, now: now), Self.text("In 7 days", Self.week(now).compactMap { days[$0] }, mind)]
        if windows.isEmpty { return all + ["\(mind) has not told how full your plan is"] }
        return all + ["\(accounts?[mind]?.name ?? "Your \(mind) plan"), with everything that uses it:"] + windows
    }

    private static func text(_ when: String, _ days: [Day], _ mind: String) -> String {
        let all = days.reduce(0) { $0 + $1.all }, alone = days.reduce(0) { $0 + $1.alone }
        return "\(when): \(all) \(all == 1 ? "order" : "orders")" + (alone > 0 ? ", \(alone) of them without \(mind)" : "")
    }

    /// "3:00 PM", and with the day when that is not today.
    private static func spoken(_ time: Double, _ now: Date) -> String {
        let date = Date(timeIntervalSince1970: time), english = Locale(identifier: "en_US")
        let hour = date.formatted(.dateTime.hour().minute().locale(english)).replacing("\u{202F}", with: " ")
        if Calendar.current.isDate(date, inSameDayAs: now) { return hour }
        return date.formatted(.dateTime.weekday(.wide).locale(english)) + " " + hour
    }

    private static func week(_ now: Date) -> [String] { (0..<7).map { name(now.addingTimeInterval(-86400 * Double($0))) } }

    private static func name(_ day: Date) -> String { day.formatted(.iso8601.year().month().day().dateSeparator(.dash).locale(Locale(identifier: "en_US_POSIX"))) }

    // MARK: Its file

    static func read(_ file: URL?) -> Usage {
        file.flatMap { try? Data(contentsOf: $0) }.flatMap { try? JSONDecoder().decode(Usage.self, from: $0) } ?? Usage()
    }

    /// What cannot be written is known until the program ends.
    func write(_ file: URL?) {
        guard let file, let data = try? JSONEncoder().encode(self) else { return }
        try? data.write(to: file, options: .atomic)
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }
}
