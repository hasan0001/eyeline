import Foundation
import Testing

@testable import Minds

@Suite struct MemoryTests {
    private let folder = FileManager.default.temporaryDirectory.appending(path: "memory-\(UUID().uuidString)")
    private var text: String {
        var memory = Memory(folder: folder)
        return memory.text()
    }

    @Test func beginsWithAnEmptyFolder() {
        defer { remove() }
        #expect(text.contains(folder.path))
        #expect(FileManager.default.fileExists(atPath: folder.path))
    }

    @Test func knowsAtTheStartWhatThereIsAndHowThePersonLikesThings() throws {
        defer { remove() }
        try write("Water the plants.md", "# Water the plants\n\nFor the balcony, with the app Drip.\n\n## Steps\n- Press Start\n", age: 60)
        try write("Send the week report.md", "What Ada gets on Fridays.\n")
        try write(Memory.facts, "- Always at nine in the evening.\n")
        let text = self.text
        let index = try read("Index.md")
        let newer = try #require(index.range(of: "- Send the week report.md: What Ada gets on Fridays."))
        let older = try #require(index.range(of: "- Water the plants.md: For the balcony, with the app Drip."))
        #expect(newer.lowerBound < older.lowerBound)
        #expect(text.contains("Press Start"))
        #expect(text.contains("Always at nine in the evening."))
        #expect(!index.contains("- Index.md"))
    }

    @Test func aFolderFullOfNotesStaysShortAndSaysWhatIsMissing() throws {
        defer { remove() }
        for number in 1...200 { try write("Process \(number).md", String(repeating: "word ", count: 90), age: Double(number)) }
        let before = self.text.utf8.count
        #expect(before < 12_000)
        let index = try read("Index.md")
        #expect(index.utf8.count < 4500)
        #expect(index.contains("- Process 1.md") && !index.contains("- Process 200.md"))
        #expect(text.contains("- Process 20.md: word"))
        let listed = index.split(separator: "\n").count { $0.hasPrefix("- ") }
        #expect(index.contains("\(200 - listed) more"))
    }

    @Test func brokenAndHugeFilesDoNotStopTheStart() throws {
        defer { remove() }
        try write("Fine.md", "Still here.")
        try Data([0xFF, 0xFE, 0x00, 0xC3]).write(to: folder.appending(path: "Broken.md"))
        try write(Memory.facts, "First.\n" + String(repeating: "x", count: 3_000_000))
        try FileManager.default.createDirectory(at: folder.appending(path: "A folder.md"), withIntermediateDirectories: true)
        let text = self.text
        #expect(text.contains("Still here.") && text.contains("Broken.md") && text.contains("First."))
        #expect(text.utf8.count < 8000)
    }

    /// The same examples as in `app/mind/src/memory/tests.rs`.
    @Test func aRowOfPlacesOnTheScreenIsNoNumberOfAnybody() {
        for places in [
            "Columns at x 100, 160, 220, 280, 340, 400, 460, 520, 580", "area [30, 55, 1220, 345]", "(404, 128), (441, 128), (477, 165)",
            "100,160,220;128,165,202", "Window 1260 \u{d7} 649, 1254x784, 20 x 20", "0, 40, 80, 120",
            "Click the cards at 2560, 1440; 3840, 2160",
        ] {
            #expect(!Memory.isPrivate(places), "\(places)")
        }
        for number in [
            "0202, 555, 0143", "+555 1712, 345678", "4000 1234 5678 9010", "4000-1234-5678-9010", "555-1143, 555-1199",
            "100, 160, 220, call 555 1143", "Account 1234, 5678 9012", "Account 12345678, 100, 200", "20 25 55 51 43",
            "\u{9e6}\u{9e7}\u{9ed}, \u{9e7}\u{9e8}\u{9e9}, \u{9ea}\u{9eb}\u{9ec}", "100, 160, ann@example.com",
            // As somebody says it, with a pause after each part.
            "Kim's phone: 555, 171, 2345", "Call Kim, +555, 171, 234", "555, 171, 6789", "4000, 1234, 5678, 9010", "Card 2000, 1234, 1567, 2010",
            "PIN 1, 2, 3, 4, 5, 6, 7", "The code of the locker: 12, 34, 56, 78", "Tax 123, 456, 789", "Amex 3712, 3456, 3895, 1006",
        ] {
            #expect(Memory.isPrivate(number), "\(number)")
        }
    }

    /// The same examples as in `app/mind/src/memory/tests.rs`.
    @Test func numbersAndAddressesStayHere() throws {
        defer { remove() }
        try write(
            "Log time in Clockwork.md",
            "# Log time in Clockwork\n\nFor: logging the time of a task. Last worked 2026-01-05 at 08:30.\n\n1. Open it.", age: 30)
        for number in [
            "- +555 010 0123", "Anna: 05550100123, home", "**0555-010-0123**", "\"0555 0100123\"", "tel:+5550100123", "(0555) 010.0123",
            "\u{9e6}\u{9e7}\u{9ed}\u{9e7}\u{9e8}\u{9e9}\u{9ea}\u{9eb}\u{9ec}", "ann@example.com", "IBAN DE00 1000 0000 0123 4567 89",
        ] {
            try write(
                "Phone numbers of the choir.md",
                "# Phone numbers of the choir\n\nFor: ringing the singers, whenever somebody wants \"the number\" of one.\r\n\r\n\(number)", age: 60)
            let told = text
            #expect(told.contains("- Phone numbers of the choir.md: For: ringing"), "its name is no secret")
            #expect(!told.contains(number), "\(number) goes out with a new conversation")
            #expect(told.contains("1. Open it."), "a day and an hour are nothing private")
        }
    }

    @Test func aLineWithANumberIsLeftOutOfWhatIsAlwaysTold() throws {
        defer { remove() }
        try write("Call the plumber.md", "On 0555 010 0123, before noon.\n\n1. Open Phone.")
        try write(Memory.facts, "- Always at nine in the evening.\n- Bills go to ann@example.com.\n")
        let text = self.text
        #expect(text.contains("- Call the plumber.md\n") && text.contains("Always at nine in the evening."))
        #expect(!text.contains("0123") && !text.contains("ann@"), "\(text.suffix(400))")
        #expect(try !read("Index.md").contains("0123"))
    }

    @Test func whatThePersonChangedByHandStays() throws {
        defer { remove() }
        try write("Water the plants.md", "  My own words, badly\tspaced \r\n\r\n", age: 60)
        var memory = Memory(folder: folder)
        _ = memory.text()
        #expect(memory.changed() == [])
        try write("Water the plants.md", "Other words.\r\n")
        #expect(memory.changed() == ["Water the plants.md"])
        #expect(memory.changed() == [])
        try write("Water the plants.md", "Other words.\r\n", age: 5)
        memory.tidy()
        #expect(try read("Water the plants.md") == "Other words.\r\n")
        #expect(try read("Index.md").contains("- Water the plants.md: Other words."))
    }

    @Test func anOrderIsBegunAtOnceAndAQuestionOnlyAnswered() {
        var briefing = Briefing(memory: Memory(folder: folder))
        for order in ["Win this game.", "do it now", "Can you open the first one?", "\u{986}\u{9ae}\u{9be}\u{995}\u{9c7}"] {
            #expect(briefing.words(order) == order + Briefing.atOnce)
        }
        for question in ["What is this page about?", "How\u{2019}s the render going", " is it ready?", "Who's that"] {
            #expect(briefing.words(question) == question)
        }
    }

    @Test func isAskedAgainWhenThePersonSpeaksBeforeTheNoteIsWritten() {
        defer { remove() }
        var briefing = Briefing(memory: Memory(folder: folder))
        _ = briefing.start("")
        briefing.did(Briefing.aJob)
        briefing.ended(well: true)
        #expect(briefing.wantsNote && briefing.note() == Briefing.noteNow && !briefing.wantsNote)
        let words = briefing.words("and this one")
        #expect(words.contains("answer this first") && words.contains("\n\nand this one\n("))
        briefing.ended(well: true)
        #expect(briefing.wantsNote, "it was not written")
        _ = briefing.note()
        briefing.ended(well: true)
        #expect(!briefing.wantsNote, "now it was")
        briefing.did(Briefing.aJob)
        briefing.ended(well: false)
        #expect(!briefing.wantsNote, "it did not work")
        briefing.did(Briefing.aJob)
        briefing.ended(well: true)
        _ = briefing.start("")
        #expect(briefing.words("after a new start") == "after a new start\(Briefing.atOnce)" && !briefing.wantsNote)
    }

    @Test func notesSmallThingsTogether() {
        defer { remove() }
        var briefing = Briefing(memory: Memory(folder: folder))
        for _ in 0..<7 {
            briefing.did(1)
            briefing.ended(well: true)
        }
        #expect(!briefing.wantsNote)
        briefing.did(1)
        briefing.ended(well: true)
        #expect(briefing.wantsNote)
    }

    @Test func aNewBeginningTellsWhatIsNotInTheInstructions() throws {
        defer { remove() }
        var briefing = Briefing(memory: Memory(folder: folder))
        _ = briefing.start("")
        #expect(briefing.anew() == "")
        try write("Water the plants.md", "For the balcony.")
        briefing.worksAlone = true
        _ = briefing.words("hello")
        #expect(briefing.anew().contains("Water the plants.md"))
        let words = briefing.words("go on")
        #expect(words.contains(asking(worksAlone: true)) && !words.contains("Water the plants"))
    }

    @Test func onlyTheNotesThemselvesAreItsToChange() throws {
        defer { remove() }
        let memory = Memory(folder: folder), elsewhere = folder.path + "-elsewhere.md"
        try write("Water the plants.md", "For the balcony.")
        try FileManager.default.createSymbolicLink(atPath: folder.path + "/Link.md", withDestinationPath: elsewhere)
        for same in [URL(filePath: folder.path, directoryHint: .notDirectory), URL(filePath: folder.path, directoryHint: .isDirectory)] {
            #expect(Memory(folder: same).holds(folder.path + "/Water the plants.md"))
            #expect(Memory(folder: same).holds(folder.path + "/Not there yet.md"))
        }
        for path in ["/../a.md", "/Link.md", "/run.sh", "/a/b.md", "-elsewhere.md"] {
            #expect(!memory.holds(folder.path + path), "\(path)")
        }
    }

    @Test func whatIsForgottenIsGone() throws {
        defer { remove() }
        try write("Water the plants.md", "For the balcony.")
        var memory = Memory(folder: folder)
        _ = memory.text()
        try write("Water the plants.md", " \n")
        memory.tidy()
        #expect(memory.changed() == [])
        #expect(!FileManager.default.fileExists(atPath: folder.appending(path: "Water the plants.md").path))
        #expect(try !read("Index.md").contains("Water"))
    }

    @Test func aFileThatCannotBeReadIsNotTakenForAnEmptyOne() throws {
        defer { remove() }
        try write("Locked.md", "Mine.")
        let path = folder.appending(path: "Locked.md").path
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: path)
        var memory = Memory(folder: folder)
        _ = memory.text()
        try write("Other.md", "Fine.")
        memory.tidy()
        #expect(try read("Index.md").contains("- Locked.md"))
        #expect(FileManager.default.fileExists(atPath: path))
    }

    private func write(_ name: String, _ text: String, age: Double = 0) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appending(path: name)
        try text.write(to: file, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.modificationDate: Date.now - age], ofItemAtPath: file.path)
    }

    private func read(_ name: String) throws -> String {
        try String(contentsOf: folder.appending(path: name), encoding: .utf8)
    }

    private func remove() { try? FileManager.default.removeItem(at: folder) }
}

extension Briefing {
    /// What was said, without the line that goes under every order.
    static func asSaid(_ words: String) -> String {
        words.replacing(atOnce, with: "")
    }
}
