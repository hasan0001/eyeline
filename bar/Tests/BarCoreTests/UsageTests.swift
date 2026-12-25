import Foundation
import Testing
@testable import BarCore

/// How much somebody has used it, and how full their plan is.
@MainActor struct UsageTests {
    // Wednesday, December 23, 2026, noon where the test runs.
    private let noon = Calendar.current.date(from: DateComponents(year: 2026, month: 12, day: 23, hour: 12))!
    private func after(hours: Double) -> Double { noon.timeIntervalSince1970 + 3600 * hours }

    @Test func saysHowManyOrdersThereWereAndHowFullThePlanIs() {
        var usage = Usage()
        #expect(usage.lines("Claude", now: noon) == ["Today: 0 orders", "In 7 days: 0 orders", "Claude has not told how full your plan is"])
        usage.count(9, now: noon.addingTimeInterval(-8 * 86400))
        usage.count(1, now: noon.addingTimeInterval(-86400))
        usage.count(51, now: noon)
        usage.count(30, alone: true, now: noon)
        _ = usage.learn([Window(hours: 5, used: 62.4, until: after(hours: 3)), Window(hours: 168, used: 48, until: after(hours: 50))],
            of: "Claude", .never, canSave: true, now: noon)
        #expect(usage.lines("Claude", now: noon) == [
            "Today: 81 orders, 30 of them without Claude", "In 7 days: 82 orders, 30 of them without Claude",
            "Your Claude plan, with everything that uses it:", "These 5 hours: 62 % used, until 3:00 PM", "This week: 48 % used, until Friday 2:00 PM",
        ])
        #expect(usage.lines("Claude", now: noon.addingTimeInterval(4 * 3600)).last?.hasPrefix("This week") == true, "the five hours are over")
        #expect(usage.lines("ChatGPT", now: noon).last == "ChatGPT has not told how full your plan is")
    }

    @Test func saysOnceForEachWindowThatItIsNearlyFull() {
        var usage = Usage()
        func learn(_ used: Double, until: Double, _ saving: Saving = .never) -> String? {
            usage.learn([Window(hours: 5, used: used, until: until)], of: "Claude", saving, canSave: true, now: noon)
        }
        #expect(learn(89, until: after(hours: 3)) == nil)
        #expect(!usage.saves("Claude", .whenNearlyFull, now: noon))
        let said = learn(90, until: after(hours: 3))
        #expect(said?.hasPrefix("Your Claude plan is 90 percent used for these 5 hours, until 3:00 PM. If you switch on Save usage") == true)
        #expect(learn(95, until: after(hours: 3)) == nil)
        #expect(!usage.saves("Claude", .never, now: noon), "it offers it, and does not do it by itself")
        #expect(usage.saves("Claude", .whenNearlyFull, now: noon) && !usage.saves("Claude", .whenNearlyFull, now: noon.addingTimeInterval(4 * 3600)))
        #expect(learn(91, until: after(hours: 5), .whenNearlyFull)?.hasSuffix("I save usage until then.") == true)
        #expect(usage.saves("ChatGPT", .always, now: noon))
    }

    @Test func anOrderIsASentenceThatSomebodyHasFinished() async throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "usage-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let bar = await Bar(usage: file)
        await bar.hear(.said("What is this?"))
        bar.think(.saying("The sea. "), .doing("Clicking"), .saying("Done."), .done)
        // A note of its own, which nobody has ordered.
        bar.think(.doing("Making a note"), .saying("(nothing)"), .done)
        bar.voice.onSilence?()
        // Two parts that were one sentence.
        await bar.hear(.said("Write to Kim."))
        await bar.hear(.words("that I am late"), .said("That I am late."))
        #expect(bar.mind.interrupts == 1)
        bar.think(.saying("Writing. "), .done)
        bar.voice.onSilence?()
        // Somebody else.
        await bar.hear(.said("He never came back."))
        bar.think(.saying("(nothing)"), .done)
        #expect(bar.state.usage.today("Claude") == "Today: 2 orders")
        #expect(Usage.read(file) == bar.state.usage)
        #expect(try String(contentsOf: file, encoding: .utf8).contains("\"again\":1"), "the first part went to the AI in vain")
    }

    @Test func saysInAQuietMomentThatThePlanIsNearlyFullAndSavesOnlyIfAllowed() async {
        let bar = await Bar()
        await bar.hear(.said("What is this?"))
        let plan = [Window(hours: 5, used: 92, until: Date.now.timeIntervalSince1970 + 3600)]
        bar.think(.plan(plan), .saying("The sea. "), .done)
        #expect(bar.voice.said == ["The sea."], "not into an answer")
        bar.voice.onSilence?()
        #expect(bar.voice.said.count > 1 && bar.voice.said[1].hasPrefix("Your Claude plan is 92 percent used"), "\(bar.voice.said)")
        #expect(!bar.mind.savesUsage)
        var kept: [Saving] = []
        bar.talk.onSaving = { kept.append($0) }
        bar.talk.setSaving(.whenNearlyFull)
        #expect(bar.mind.savesUsage && kept == [.whenNearlyFull])
        bar.talk.setSaving(.never)
        #expect(!bar.mind.savesUsage)
    }
}
