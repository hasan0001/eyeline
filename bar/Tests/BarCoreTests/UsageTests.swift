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

    @Test func saysOnceForEachWindowThatItIsHalfUsedAndNearlyFull() {
        var usage = Usage()
        func learn(_ used: Double, until: Double, hours: Int = 5, _ saving: Saving = .never) -> String? {
            usage.learn([Window(hours: hours, used: used, until: until)], of: "Claude", saving, canSave: true, now: noon)
        }
        #expect(learn(49, until: after(hours: 3)) == nil)
        #expect(learn(52, until: after(hours: 3)) == "Your Claude plan is 52 percent used for these 5 hours, until 3:00 PM. If you let me save usage, in my menu under Usage, I use much less.")
        #expect(learn(80, until: after(hours: 3)) == nil)
        #expect(learn(90, until: after(hours: 3))?.hasPrefix("Your Claude plan is 90 percent used") == true)
        #expect(learn(95, until: after(hours: 3)) == nil)
        #expect(learn(91, until: after(hours: 5), .automatic)?.hasSuffix(" I am saving usage already.") == true)
        #expect(learn(55, until: after(hours: 5)) == nil, "it has said more than that already")
        #expect(learn(60, until: after(hours: 50), hours: 168) == nil && learn(90, until: after(hours: 50), hours: 168) != nil, "half a week is no news")
    }

    @Test func savesByItselfWithASmallPlanAndWithAnyPlanThatGetsFull() {
        var usage = Usage()
        #expect(!usage.saves("Claude", .automatic, now: noon) && usage.saves("Claude", .always, now: noon))
        _ = usage.learn([Window(hours: 5, used: 75, until: after(hours: 3))], of: "Claude", .automatic, canSave: true, now: noon)
        #expect(usage.saves("Claude", .automatic, now: noon) && !usage.saves("Claude", .never, now: noon))
        #expect(!usage.saves("Claude", .automatic, now: noon.addingTimeInterval(4 * 3600)), "the five hours are over")

        let plus = Account(name: "ChatGPT Plus", isSmall: true)
        #expect(usage.learn(plus, of: "Codex", .never, canSave: true) == nil && !usage.saves("Codex", .never, now: noon))
        #expect(usage.learn(plus, of: "Codex", .automatic, canSave: true)?.hasPrefix("ChatGPT Plus is a small plan, so I use a small model") == true)
        #expect(usage.learn(plus, of: "Codex", .automatic, canSave: true) == nil, "once is enough")
        #expect(usage.saves("Codex", .automatic, now: noon))
        #expect(usage.learn(Account(name: "Claude Max", isSmall: false), of: "Claude", .automatic, canSave: true) == nil)
        _ = usage.learn([Window(hours: 5, used: 30, until: after(hours: 3))], of: "Codex", .automatic, canSave: true, now: noon)
        #expect(usage.lines("Codex", now: noon).contains("ChatGPT Plus, with everything that uses it:"))
    }

    @Test func aFileFromBeforeIsStillRead() throws {
        let old = #"{"days":{"2026-12-23":{"all":3,"alone":1,"again":0}},"plans":{"Claude":[{"hours":5,"used":40}]},"said":[]}"#
        let usage = try JSONDecoder().decode(Usage.self, from: Data(old.utf8))
        #expect(usage.today("Claude", now: noon) == "Today: 3 orders, 1 of them without Claude")
        #expect(Saving(kept: nil) == .automatic && Saving(kept: "whenNearlyFull") == .automatic && Saving(kept: "always") == .always)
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

    @Test func saysInAQuietMomentHowFullThePlanIsAndSavesUnlessForbidden() async {
        let bar = await Bar()
        await bar.hear(.said("What is this?"))
        let plan = [Window(hours: 5, used: 92, until: Date.now.timeIntervalSince1970 + 3600)]
        bar.think(.plan(plan), .saying("The sea. "), .done)
        #expect(bar.voice.said == ["The sea."], "not into an answer")
        bar.voice.onSilence?()
        #expect(bar.voice.said.count > 1 && bar.voice.said[1].hasPrefix("Your Claude plan is 92 percent used"), "\(bar.voice.said)")
        #expect(bar.mind.savesUsage)
        var kept: [Saving] = []
        bar.talk.onSaving = { kept.append($0) }
        bar.talk.setSaving(.never)
        #expect(!bar.mind.savesUsage && kept == [.never])
        bar.talk.setSaving(.automatic)
        #expect(bar.mind.savesUsage)
    }

    @Test func savesFromTheFirstWordOnWithASmallPlan() async {
        let bar = await Bar()
        bar.think(.account(Account(name: "Claude Pro", isSmall: true)))
        #expect(bar.mind.savesUsage)
        #expect(bar.voice.said.first?.hasPrefix("Claude Pro is a small plan") == true, "\(bar.voice.said)")
    }

    // MARK: What it does not send while it saves

    /// With a small plan. It has said so.
    private func small() async -> Bar {
        let bar = await Bar()
        bar.think(.account(Account(name: "Claude Pro", isSmall: true)))
        bar.voice.onSilence?()
        return bar
    }

    /// Somebody says it, and the AI finds that it was not meant for it, if it gets it.
    private func chat(_ bar: Bar, _ text: String) async {
        let before = bar.mind.told.count
        await bar.hear(.words(text), .said(text))
        if bar.mind.told.count > before { bar.think(.saying("(nothing)"), .done) }
    }

    private func talk(_ bar: Bar, _ text: String, _ answer: String = "Yes. ") async {
        let before = bar.mind.told.count
        await bar.hear(.said(text))
        #expect(bar.mind.told.count == before + 1, "\(text)")
        bar.think(.saying(answer), .done)
        bar.voice.onSilence?()
    }

    private static let film = [
        "He never came back.", "What did you eat yesterday?", "The rain was so loud that night.", "Nobody believed her.", "And then she left.",
        "It was a long way home.", "You look tired.", "I like it here.", "She never called again.", "We had a boat once.",
    ]

    @Test func aFilmCostsAFewSentencesAndNoMore() async {
        let bar = await small()
        for text in Self.film { await chat(bar, text) }
        #expect(bar.mind.told.count == 4, "\(bar.mind.told.map(\.text))")
        #expect(bar.state.isUnsure, "they can say its name")
        #expect(bar.ears.learned.count == 4, "it learns nothing about a voice from what nobody has judged")
        // What sounds like an order still gets through, but not for ever.
        for text in ["Open the door!", "Send him away.", "Tell me the truth.", "Look at this.", "Show me your hand.", "Close it.", "Open the letter.", "Read this."] {
            await chat(bar, text)
        }
        #expect(bar.mind.told.count == 10)
        // Whoever means it says the name, and from then on nobody needs it.
        await talk(bar, "Eyeline, what time is it?")
        await talk(bar, "The one from the left.")
        await talk(bar, "And the weather tomorrow?")
    }

    @Test func whoeverSaysItOnceMoreMeansIt() async {
        let bar = await small()
        for text in Self.film { await chat(bar, text) }
        let count = bar.mind.told.count
        await bar.hear(.said("What time is it?"))
        #expect(bar.mind.told.count == count)
        await talk(bar, "What time is it?")
        #expect(bar.mind.told.count == count + 1)
    }

    @Test func thanksNeedNoAnswer() async {
        let bar = await small()
        await talk(bar, "What time is it?")
        for text in ["Thank you.", "Okay, great.", "Nice!"] { await bar.hear(.said(text)) }
        #expect(bar.mind.told.count == 1 && !bar.state.isUnsure)
        // But to a question they are an answer.
        await talk(bar, "Write to Sam.", "Shall I say that we are late?")
        await talk(bar, "Okay, good.")
    }

    /// Somebody talks with it, and says something now and then that needs no answer.
    @Test func whoeverGetsAnswersIsHeardOn() async {
        let bar = await small()
        for _ in 0..<8 {
            await chat(bar, "The rain was so loud that night.")
            await talk(bar, "What time is it?")
        }
        #expect(bar.mind.told.count == 16)
    }

    @Test func theAIHearsThatItWasPerhapsNotForIt() async {
        let bar = await small()
        let note = "Perhaps it was said to a friend"
        let said = [
            ("The one from the left.", true), ("Open the calendar.", false), ("The one from the left.", true), ("What does this say?", false),
            ("Eyeline, the one from the left.", false), ("Why is it so slow?", false),
        ]
        for (text, isUnsure) in said {
            await bar.hear(.said(text))
            #expect(bar.mind.told.last?.text.contains(note) == isUnsure, "\(text)")
            bar.think(.saying("Yes. "), .done)
            bar.voice.onSilence?()
        }
        // It took it for that, and was wrong.
        bar.talk.staysNear = .zero
        await chat(bar, "Why is it so slow?")
        #expect(bar.state.isUnsure, "they can say its name")
        await bar.hear(.said("Why is it so slow?"))
        #expect(bar.mind.told.last?.text.contains(note) == false, "whoever says it once more means it")
        bar.think(.saying("Which one do you mean?"), .done)
        bar.voice.onSilence?()
        await bar.hear(.said("The one from the left."))
        #expect(bar.mind.told.last?.text.contains(note) == false, "it has asked")
    }

    /// "Stop" has ended the tasks already, and the AI has to hear of that.
    @Test func aStopForTheTasksIsNotDoubted() async {
        let bar = await small()
        await bar.hear(.said("Render the film."))
        bar.think(.background([Errand(id: "1", name: "Rendering")]), .saying("I tell you when it is ready. "), .done)
        bar.voice.onSilence?()
        for text in Self.film { await chat(bar, text) }
        await bar.hear(.said("Stop."))
        #expect(bar.mind.told.last?.text == "Stop.\n(All that went on in the background has just been stopped.)", "\(bar.mind.told.last?.text ?? "")")
    }

    @Test func afterAnOrderNobodyIsDoubtedForAWhile() async {
        let bar = await small()
        let hasNote = { bar.mind.told.last?.text.contains("Perhaps it was said to a friend") }
        await bar.hear(.said("Render the film."))
        bar.think(.doing("Clicking"), .saying("Done. "), .done)
        bar.voice.onSilence?()
        await talk(bar, "The one from the left.")
        #expect(hasNote() == false)
        // An answer alone does not make it longer: the small models answer films too.
        bar.talk.staysNear = .zero
        await talk(bar, "The one from the left.", "Which one do you mean?")
        #expect(hasNote() == true)
        await talk(bar, "It was a long way home.")
        #expect(hasNote() == true, "a film does not answer")
    }

    @Test func aLargePlanNeedsNoNote() async {
        let bar = await Bar()
        await bar.hear(.said("The one from the left."))
        #expect(bar.mind.told.map(\.text) == ["The one from the left."])
    }

    @Test func whatNeedsNoAIIsDoneAtAnyTime() async {
        let bar = await small()
        for text in Self.film { await chat(bar, text) }
        await bar.hear(.said("Next tab."))
        #expect(bar.hands.did.count == 1 && bar.mind.told.count == 4)
    }

    @Test func whatTheyTypeIsForItAndSoIsEverythingWithALargePlan() async {
        let bar = await small()
        for text in Self.film { await chat(bar, text) }
        bar.talk.send("he never came back")
        await bar.rest()
        #expect(bar.mind.told.count == 5)
        bar.think(.saying("(nothing)"), .done)
        bar.talk.setSaving(.never)
        await chat(bar, "He never came back.")
        await chat(bar, "Nobody believed her.")
        #expect(bar.mind.told.count == 7, "the AI knows better")
    }

    @Test func afterAWhileTheFilmIsOver() async throws {
        let bar = await small()
        for text in Self.film { await chat(bar, text) }
        #expect(bar.mind.told.count == 4)
        bar.talk.quietAfter = .milliseconds(50)
        try await Task.sleep(for: .milliseconds(80))
        await talk(bar, "What time is it?")
    }

    /// Whoever switches the microphone on is about to say something to it.
    @Test func theMicrophoneOpensItAgain() async {
        let bar = await small()
        for text in Self.film { await chat(bar, text) }
        bar.talk.toggleMicrophone()
        bar.talk.toggleMicrophone()
        await talk(bar, "What time is it?")
    }

    @Test func friendsWhoGoOnTalkingDoNotSeeTheHintAllTheTime() async throws {
        let bar = await small()
        for text in Self.film.prefix(5) { await chat(bar, text) }
        #expect(bar.state.isUnsure)
        try await Task.sleep(for: .seconds(3.1))
        #expect(!bar.state.isUnsure)
        await chat(bar, "It was a long way home.")
        #expect(!bar.state.isUnsure)
    }

    // MARK: News

    @Test func newsWaitForOneAnotherAndForAnAnswer() async {
        let bar = await Bar()
        await bar.hear(.said("Write to Sam."))
        let limits = [Window(hours: 5, used: 52, until: Date.now.timeIntervalSince1970 + 3600)]
        bar.think(.account(Account(name: "Claude Pro", isSmall: true)), .plan(limits), .saying("What do you want to say to him?"), .done)
        bar.voice.onSilence?()
        #expect(bar.state.reply == "What do you want to say to him? " && bar.voice.said.count == 1, "\(bar.state.reply) | \(bar.voice.said)")
        await bar.hear(.said("That we are late."))
        bar.think(.saying("Sent. "), .done)
        bar.voice.onSilence?()
        #expect(bar.voice.said.dropFirst(2).first?.hasPrefix("Claude Pro is a small plan") == true, "\(bar.voice.said)")
        bar.voice.onSilence?()
        #expect(bar.voice.said.last?.hasPrefix("Your Claude plan is 52 percent used") == true, "\(bar.voice.said)")
    }

    @Test func aPlanThatTheyNoLongerHaveCountsForNothing() async {
        let bar = await small()
        #expect(bar.mind.savesUsage)
        bar.think(.account(nil))
        #expect(!bar.mind.savesUsage)
    }

    /// The window has ended while nobody spoke.
    @Test func itStopsSavingWhenTheFullWindowHasEnded() async throws {
        let bar = await Bar()
        bar.think(.plan([Window(hours: 5, used: 95, until: Date.now.timeIntervalSince1970 + 0.6)]))
        bar.voice.onSilence?()
        #expect(bar.mind.savesUsage)
        for text in Self.film.prefix(5) { await chat(bar, text) }
        #expect(bar.mind.told.count == 4)
        try await Task.sleep(for: .milliseconds(700))
        await talk(bar, "What time is it?")
        #expect(!bar.mind.savesUsage)
    }
}
