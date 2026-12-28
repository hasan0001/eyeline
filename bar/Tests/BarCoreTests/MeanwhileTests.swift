import Foundation
import Testing

@testable import BarCore

private let open = #"{"path":"/Users/me/Bills","type":"open"}"#, click = #"{"element":4,"type":"click"}"#

/// "Open the bills and click on May": the bills are open before the sentence is over.
@MainActor struct MeanwhileTests {
    private func bar() async -> Bar {
        let bar = await Bar()
        bar.hands.clear["open the bills and click on"] = Order(steps: [open], doing: "Opening Bills", done: "opened Bills", rest: "click on", asksAgain: true)
        for end in ["click on May now", "click on May now."] { bar.hands.knowsAtTheEnd[end] = Known(order: Order(steps: [click], doing: "Clicking May", done: "clicked May")) }
        return bar
    }
    private func says(_ bar: Bar, _ parts: String...) async { for part in parts { await bar.hear(.words(part)) } }

    @Test func aStepIsDoneWhileTheySayTheNextOne() async {
        let bar = await bar()
        await says(bar, "open the bills", "open the bills and click on", "open the bills and click on May")
        #expect(bar.hands.did == [.steps([open])] && bar.state.doing == "Opening Bills", "they still speak")
        await bar.hear(.said("Open the bills and click on May now."))
        #expect(bar.hands.did == [.steps([open]), .steps([click])] && bar.hands.asked == ["click on May now., over"])
        #expect(bar.mind.told.isEmpty && bar.state.usage.today("Claude") == "Today: 1 order, 1 of them without Claude")
    }

    @Test func onlyWordsThatWereHeardTwiceCount() async {
        let bar = await bar()
        await says(bar, "open the pills", "open the bills and click on")
        #expect(bar.hands.askedMeanwhile.isEmpty && bar.hands.did.isEmpty)
        await says(bar, "open the bills and click on", "open the bills and click on")
        #expect(bar.hands.askedMeanwhile == ["open the bills and click on"] && bar.hands.did.count == 1, "asked once for the same words")
    }

    /// At the end the recogniser finds one more word at the beginning, and nothing is done twice or left out.
    @Test(arguments: ["Okay, open the bills and click on May now.", "Open bills and click on May now."])
    func theWordsMayStillChange(said: String) async {
        let bar = await bar()
        await says(bar, "open the bills and click on", "open the bills and click on May")
        #expect(bar.hands.did == [.steps([open])])
        await bar.hear(.said(said))
        #expect(bar.hands.did == [.steps([open]), .steps([click])] && bar.hands.asked == ["click on May now., over"])
    }

    /// They pause and go on while the engine still thinks about it.
    @Test func theAnswerForAPauseIsNotLost() async {
        let bar = await bar(), text = "open the bills of May"
        bar.mind.canHold = true
        bar.hands.answerDelay = .milliseconds(60)
        bar.hands.knows[text] = Known(order: Order(steps: [open], doing: "Opening Bills", done: "opened Bills"))
        await bar.pause(after: text)
        await says(bar, text, text + " and")
        await bar.hear(.said(text))
        try? await Task.sleep(for: .milliseconds(400))
        #expect(bar.hands.did == [.steps([open])] && bar.mind.told.isEmpty && bar.state.mode == .listening)
    }

    @Test func okayAndOkAreTheSameWord() async {
        let bar = await bar()
        bar.hands.clear["Ok, open the bills and click on"] = bar.hands.clear["open the bills and click on"]
        await says(bar, "Okay, open the bills and click on", "Ok, open the bills and click on May")
        #expect(bar.hands.did == [.steps([open])])
    }

    @Test func anAppOpensToo() async {
        let bar = await Bar()
        await says(bar, "open Slack and write", "open Slack and write to the", "open Slack and write to the team")
        #expect(bar.hands.did == [.openApp("Slack")])
        await bar.hear(.said("Open Slack and write to the team that I am late."))
        #expect(bar.hands.did.count == 1 && bar.mind.told.count == 1)
    }

    @Test func whatIsNoOrderWaitsForTheEnd() async {
        let bar = await bar()
        await says(bar, "she wants to open the bills and", "she wants to open the bills and click on", "she wants to open the bills and click on May")
        #expect(bar.hands.askedMeanwhile.isEmpty && bar.hands.did.isEmpty)
    }

    @Test func aStopWhileTheySpeakStopsItToo() async {
        let bar = await bar()
        bar.hands.delay = .milliseconds(80)
        await says(bar, "open the bills and click on", "open the bills and click on May")
        await bar.hear(.words("stop"), .said("Stop."))
        try? await Task.sleep(for: .milliseconds(150))
        #expect(bar.hands.did.count == 1 && bar.hands.asked.isEmpty && bar.state.doing.isEmpty)
    }
}
