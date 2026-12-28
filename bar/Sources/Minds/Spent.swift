import Foundation

/// What each answer of an AI has taken from the person's plan, in the numbers that its own program tells. The percent of a plan counts
/// all that uses it, and only this shows how much of it was Eyeline.
///
/// One line of JSON for an answer, in one file for each AI and day, for the owner alone. No word of the talk is in there.
/// `eyeline-mind` writes the same for its AIs: `app/mind/src/spent.rs`.
struct Spent {
    /// What the AI has read for the first time, read again and written, thinking included. Nil: its program does not tell it.
    struct Tokens {
        var new: Int?, cached: Int?, written: Int?
    }

    /// So many seconds a file stays: 60 days.
    private static let kept = 60.0 * 24 * 60 * 60

    private let folder: URL
    private let by: String

    // Of the answer that is not over yet, as far as its program has told it.
    /// Which model it is. Empty: nobody knows it.
    var model = ""
    /// The AI writes a note for itself, and nobody has ordered anything.
    var isNote = false
    private var requests: Int?
    private var tokens = Tokens()

    /// `by`: "claude" or "codex".
    init(folder: URL, by: String) { (self.folder, self.by) = (folder, by) }

    /// The AI was asked once more.
    mutating func asked() { requests = Self.both(requests, 1) }

    /// And that has taken so much more.
    mutating func took(_ more: Tokens) {
        tokens = Tokens(
            new: Self.both(tokens.new, more.new), cached: Self.both(tokens.cached, more.cached),
            written: Self.both(tokens.written, more.written))
    }

    /// The answer is over, or was cut short.
    mutating func over(cancelled: Bool, now: Date = .now) {
        var line: [String: Any] = ["at": Int(now.timeIntervalSince1970), "by": by, "cancelled": cancelled, "note": isNote]
        if !model.isEmpty { line["model"] = model }
        line["requests"] = requests
        line["new"] = tokens.new
        line["cached"] = tokens.cached
        line["written"] = tokens.written
        (model, isNote, requests, tokens) = ("", false, nil, Tokens())
        write(line, now)
    }

    /// Its program has ended in the middle of an answer, or nobody needs it any more.
    mutating func isCutOff() {
        if requests != nil { over(cancelled: true) }
    }

    /// Nil only when both are.
    static func both(_ one: Int?, _ other: Int?) -> Int? { one.map { $0 + (other ?? 0) } ?? other }

    /// Whoever cannot keep count can still talk.
    private func write(_ line: [String: Any], _ now: Date) {
        guard let text = try? JSONSerialization.data(withJSONObject: line, options: .sortedKeys) else { return }
        try? FileManager.default.createDirectory(
            at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        // Where the person is.
        let day = now.formatted(Date.ISO8601FormatStyle(timeZone: .current).year().month().day())
        let file = folder.appending(path: "\(by)-\(day).jsonl"), isNew = !FileManager.default.fileExists(atPath: file.path)
        let number = open(file.path, O_WRONLY | O_APPEND | O_CREAT, 0o600)
        guard number >= 0 else { return }
        try? FileHandle(fileDescriptor: number, closeOnDealloc: true).write(contentsOf: text + Data("\n".utf8))
        // Once a day is enough.
        if isNew { tidy(now) }
    }

    /// The files of all AIs, also of one that is not used any more.
    private func tidy(_ now: Date) {
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
        for file in files where file.pathExtension == "jsonl" {
            guard let at = try? file.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate,
                now.timeIntervalSince(at) > Self.kept
            else { continue }
            try? FileManager.default.removeItem(at: file)
        }
    }
}
