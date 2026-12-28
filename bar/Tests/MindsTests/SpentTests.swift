import Foundation
import Testing

@testable import Minds

/// What `ClaudeMind` and `CodexMind` have written down beside the folder with the notes.
struct SpentFiles {
    let folder: URL

    static func today(_ day: Date = .now) -> String { day.formatted(Date.ISO8601FormatStyle(timeZone: .current).year().month().day()) }

    func lines(_ by: String) -> [[String: Any]] {
        let text = (try? String(contentsOf: folder.appending(path: "\(by)-\(Self.today()).jsonl"), encoding: .utf8)) ?? ""
        return text.split(separator: "\n").compactMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any] }
    }

    /// "2 5184 9545 8 some-model cancelled": requests, new, cached and written tokens, and what else there is to say.
    func inShort(_ by: String) -> [String] {
        lines(by).map { line in
            let numbers = ["requests", "new", "cached", "written", "model"].map { "\(line[$0] ?? "-")" }
            return (numbers + ["cancelled", "note"].filter { line[$0] as? Bool == true }).joined(separator: " ")
        }
    }

    /// The program tells it a moment after the last word.
    func until(_ count: Int, by: String) async throws -> [String] {
        for _ in 0..<300 where lines(by).count < count { try await Task.sleep(for: .milliseconds(10)) }
        return inShort(by)
    }
}

@Suite struct SpentTests {
    private let files = SpentFiles(folder: .temporaryDirectory.appending(path: "spent-\(UUID().uuidString)"))
    private func spent(_ by: String) -> Spent { Spent(folder: files.folder, by: by) }
    private func remove() { try? FileManager.default.removeItem(at: files.folder) }

    @Test func everyAnswerHasALineOfItsOwn() throws {
        defer { remove() }
        var spent = spent("codex")
        spent.model = "large"
        for _ in 0..<2 {
            spent.asked()
            spent.took(.init(new: 1000, cached: 0, written: 20))
        }
        spent.over(cancelled: false)
        (spent.model, spent.isNote) = ("small", true)
        spent.asked()
        spent.took(.init(new: 5, cached: 2000, written: 7))
        spent.over(cancelled: true)
        spent.over(cancelled: false)
        let lines = files.lines("codex")
        #expect(files.inShort("codex") == ["2 2000 0 40 large", "1 5 2000 7 small cancelled note", "- - - - -"], "nothing of the one before counts for the next")
        #expect(Set(lines[0].keys) == ["at", "by", "model", "requests", "new", "cached", "written", "cancelled", "note"])
        #expect(lines.allSatisfy { $0["by"] as? String == "codex" && abs(($0["at"] as? Double ?? 0) - Date.now.timeIntervalSince1970) < 60 })
    }

    @Test func aNumberThatNobodyTellsIsLeftOut() throws {
        defer { remove() }
        var spent = spent("claude")
        spent.over(cancelled: true)
        spent.asked()
        spent.took(.init(new: 3))
        spent.took(.init(cached: 4))
        spent.over(cancelled: false)
        #expect(files.lines("claude").map { Set($0.keys) } == [["at", "by", "cancelled", "note"], ["at", "by", "requests", "new", "cached", "cancelled", "note"]])
        #expect(files.inShort("claude") == ["- - - - - cancelled", "1 3 4 - -"])
    }

    @Test func anAnswerThatTheEndOfItsProgramCutsOffCountsToo() {
        defer { remove() }
        var spent = spent("claude")
        spent.isCutOff()
        #expect(!FileManager.default.fileExists(atPath: files.folder.path), "there was none")
        spent.asked()
        spent.isCutOff()
        #expect(files.inShort("claude") == ["1 - - - - cancelled"])
    }

    @Test func itIsForNobodyElse() throws {
        defer { remove() }
        var spent = spent("claude")
        spent.over(cancelled: false)
        let file = files.folder.appending(path: "claude-\(SpentFiles.today()).jsonl")
        let modes = try [files.folder, file].map { try FileManager.default.attributesOfItem(atPath: $0.path)[.posixPermissions] as? Int }
        #expect(modes == [0o700, 0o600])
    }

    @Test func aFileGoesAfterSixtyDays() throws {
        defer { remove() }
        try FileManager.default.createDirectory(at: files.folder, withIntermediateDirectories: true)
        for (name, days) in [("codex-2026-01-01.jsonl", 61.0), ("claude-2026-01-03.jsonl", 59), ("mine.txt", 61)] {
            let file = files.folder.appending(path: name)
            try Data().write(to: file)
            try FileManager.default.setAttributes([.modificationDate: Date.now - days * 24 * 60 * 60], ofItemAtPath: file.path)
        }
        var spent = spent("claude")
        spent.over(cancelled: false)
        let left = try FileManager.default.contentsOfDirectory(atPath: files.folder.path)
        #expect(Set(left) == ["claude-2026-01-03.jsonl", "mine.txt", "claude-\(SpentFiles.today()).jsonl"])
    }
}
