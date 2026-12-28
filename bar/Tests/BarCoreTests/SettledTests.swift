import Foundation
import Testing

@testable import BarCore

/// They hear at once that it is done, while the AI may still have a last look by itself.
@MainActor struct SettledTests {
    /// Ordered, done and told, and the AI has not finished yet.
    private func settled(_ said: String = "Write hello to Kim.") async -> Bar {
        let bar = await Bar()
        bar.mind.canHold = true
        await bar.hear(.said(said))
        bar.think(.doing("Clicking, typing"), .saying("Done."), .settled)
        return bar
    }

    @Test func itLooksDoneAndTheLastLookIsNotShown() async {
        let bar = await settled()
        #expect(bar.voice.said == ["Done."] && bar.state.reply == "Done. " && bar.state.doing.isEmpty && bar.state.mode == .speaking)
        bar.voice.onSilence?()
        #expect(bar.state.mode == .listening)
        bar.think(.doing("Looking at the screen"))
        #expect(bar.state.mode == .listening && bar.state.doing.isEmpty)
        bar.think(.saying("(noth"), .saying("ing)"), .done)
        #expect(bar.voice.said == ["Done."] && bar.state.reply == "Done. " && bar.state.mode == .listening)
        #expect(bar.ears.learned == ["Write hello to Kim. true"], "it was meant for Eyeline, whatever the AI says after it")
        #expect(bar.hands.lessons == ["Write hello to Kim. -> Done."] && bar.state.usage.today("Claude") == "Today: 1 order")
    }

    /// Also when nothing was said before it.
    @Test func itAloneShowsThatTheSentenceWasMeant() async {
        let bar = await Bar()
        await bar.hear(.said("Write hello to Kim."))
        bar.think(.settled, .saying("(nothing)"), .done)
        #expect(bar.ears.learned == ["Write hello to Kim. true"])
    }

    @Test func whatIsWrongAfterAllIsSaid() async {
        let bar = await settled()
        bar.voice.onSilence?()
        bar.think(.doing("Clicking"))
        #expect(bar.state.mode == .thinking && bar.state.doing == "Clicking", "it works again")
        bar.think(.saying("Kim has not got it yet. "))
        #expect(bar.voice.said == ["Done.", "Kim has not got it yet."])
        bar.think(.done)
        #expect(bar.state.reply == "Done. Kim has not got it yet. ")
    }

    /// The voice may still say "Done." at that moment.
    @Test(arguments: [true, false]) func whatTheySayMeanwhileIsNew(isSpeaking: Bool) async {
        let bar = await settled()
        if !isSpeaking { bar.voice.onSilence?() }
        bar.ears.onFlow?(.begins)
        await bar.hear(.words("and what is"))
        #expect(bar.mind.handsWait == [true] && bar.mind.interrupts == 0, "it could go on in the middle of their words, and nothing is taken back")
        #expect(bar.state.heard == "and what is")
        await bar.pause(after: "And what is new")
        await bar.hear(.said("And what is new?"))
        try? await Task.sleep(for: .milliseconds(60))
        #expect(bar.mind.told.count == 2 && bar.mind.told[1].text == "And what is new?" && bar.state.mode == .thinking)
        // From now on the mind keeps back what still comes of the old answer.
        bar.think(.saying("A letter. "), .done)
        #expect(bar.voice.said == ["Done.", "A letter."] && bar.state.reply == "A letter. ")
    }

    @Test func theLastLookEndsWhileTheySpeak() async {
        let bar = await settled()
        bar.voice.onSilence?()
        await bar.hear(.words("and what is"))
        bar.think(.saying("(nothing)"), .done)
        await bar.hear(.said("And what is new?"))
        #expect(bar.mind.told.last?.text == "And what is new?" && bar.state.mode == .thinking && bar.ears.learned.count == 1)
    }

    @Test func aKnownOrderMeanwhileIsDoneAtOnce() async {
        let bar = await settled(), open = #"{"type":"open"}"#
        bar.voice.onSilence?()
        bar.hands.knows["Open the bills"] = Known(order: Order(steps: [open], doing: "Opening Bills", done: "opened Bills"))
        await bar.pause(after: "Open the bills")
        #expect(bar.hands.did == [.steps([open])])
        await bar.hear(.said("Open the bills."))
        bar.think(.saying("(nothing)"), .done)
        #expect(bar.mind.told.count == 1 && bar.state.mode == .listening)
        // With the next question the engine begins a new record, so it has to learn before that.
        #expect(bar.hands.lessons == ["Write hello to Kim. -> Done."])
    }

    /// That sentence got no answer of the AI, which still looks at what it did before.
    @Test func whatTheHandsDoDuringTheLastLookIsJoinedToNothing() async {
        let bar = await settled()
        bar.voice.onSilence?()
        bar.hands.knows["Open the bills."] = Known(order: Order(steps: [#"{"type":"open"}"#], doing: "Opening Bills", done: "opened Bills"))
        await bar.hear(.words("Open the bills"), .said("Open the bills."))
        #expect(bar.hands.did.count == 1 && bar.mind.told.count == 1)
        await bar.hear(.words("And what is new"), .said("And what is new?"))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.interrupts == 0 && bar.mind.told.last?.text.hasPrefix("And what is new?") == true)
    }

    /// "Done." has been said, and it finds that something is left. That waits until they have finished.
    @Test func itsHandsWaitWhileTheySpeak() async {
        let bar = await settled()
        bar.voice.onSilence?()
        await bar.hear(.words("and"))
        bar.think(.doing("Clicking"))
        await bar.hear(.words("and what is"))
        #expect(bar.mind.handsWait == [true] && bar.mind.interrupts == 0)
        await bar.hear(.said("And what is new?"))
        await bar.until { bar.mind.handsWait.count == 2 }
        #expect(bar.mind.handsWait == [true, false] && bar.mind.told.count == 2)
    }

    @Test func aCorrectionMeanwhileComesAfterTheLesson() async {
        let bar = await settled()
        await bar.pause(after: "No, to Tom")
        await bar.hear(.said("No, to Tom."))
        #expect(bar.hands.lessons == ["Write hello to Kim. -> Done.", "wrong"])
    }

    @Test func aStopEndsTheLastLookToo() async {
        let bar = await settled()
        bar.voice.onSilence?()
        await bar.hear(.words("stop"))
        #expect(bar.mind.interrupts == 1 && bar.hands.order.last == "halt talk", "at the word, and not only when the sentence is over")
        await bar.hear(.said("Stop."))
        #expect(bar.mind.interrupts == 1 && bar.hands.order.filter { $0 == "halt talk" }.count == 1 && bar.mind.told.count == 1)
    }

    /// Nobody sees the last look, so then they mean what goes on in the background.
    @Test func aStopIsForTheTasksWhenOnlyTheLastLookGoesOn() async {
        let bar = await settled()
        bar.voice.onSilence?()
        bar.think(.background([Errand(id: "t", name: "Rendering")]))
        await bar.hear(.words("stop"))
        #expect(bar.mind.interrupts == 0 && bar.mind.handsWait == [true])
        await bar.hear(.said("Stop."))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.stopped == ["t"] && bar.mind.told.last?.text.hasPrefix("Stop.") == true)
    }

    @Test func itWaitsWithTheRestOfTheDraft() async {
        let bar = await Bar()
        bar.mind.canHold = true
        await bar.pause(after: "What is this")
        bar.think(.doing("Clicking"), .saying("Done."), .settled)
        #expect(bar.voice.said.isEmpty && bar.state.mode == .listening)
        await bar.hear(.said("What is this?"))
        bar.voice.onSilence?()
        #expect(bar.voice.said == ["Done."] && bar.state.mode == .listening && bar.state.doing.isEmpty)
    }

    /// It comes from an answer that was stopped.
    @Test func nothingIsDoneThatNobodyWaitsFor() async {
        let bar = await Bar()
        bar.think(.settled)
        await bar.hear(.said("What is this?"))
        #expect(bar.state.mode == .thinking)
    }
}
