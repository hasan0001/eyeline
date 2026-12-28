import Foundation
import Testing

@testable import BarCore

/// "Hello?" while it works. The AI would begin anew because of that, and lose what it has thought so far.
@MainActor struct NudgeTests {
    private static let job = "Please play the game and finish the first round as quickly as you can."

    private func atWork() async -> Bar {
        let bar = await Bar()
        bar.talk.repeatsAfter = .zero
        await bar.hear(.said(Self.job))
        bar.think(.doing("Looking at the screen"), .doing("Thinking"))
        return bar
    }

    @Test(arguments: ["Hello?", "Hello, hello?", "Are you there?", "Is it done?", "Hurry up!",
        "Could you play the game, please?", "You finished the round, it's been two minutes.", "Come on, come on!", "Come on, man, hurry up already!",
        "Can you hurry up, please?", "How about a little?", "I'm still waiting.", "How is it going?"])
    func itStaysOnItAndSaysSo(nudge: String) async {
        let bar = await atWork()
        await bar.hear(.words(nudge), .said(nudge))
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0, "the AI goes on")
        await bar.until { bar.mind.handsWait.last == false }
        #expect(bar.voice.said == ["Still on it."] && bar.mind.handsWait.last == false)
        bar.voice.onSilence?()
        bar.think(.doing("Typing"), .saying("Done."), .done)
        #expect(bar.voice.said == ["Still on it.", "Done."])
    }

    @Test(arguments: ["Stop the game and close it.", "Play the other game.", "No, not the game.", "Open my mail.", "Finish the letter to Kim.",
        // What it does is wrong.
        "This is the wrong game.", "That's not the game.", "The second game!", "Play this one.", "Play that.", "It didn't work.", "How about the other one?",
        "Come on, play the blue one.", "What does it cost?", "A bit more to the left."])
    func whateverIsNewReachesTheAI(text: String) async {
        let bar = await atWork()
        await bar.hear(.words(text), .said(text))
        #expect(bar.mind.told.count == 2 && bar.voice.said.isEmpty)
    }

    /// Whoever says it twice within some seconds can mean it twice.
    @Test func theSameOrderSoonAfterIsAnotherOne() async {
        let bar = await atWork()
        bar.talk.repeatsAfter = .seconds(60)
        await bar.hear(.words("Play the game"), .said("Play the game."))
        #expect(bar.mind.told.count == 2)
    }

    /// Nothing has come of the order yet, and what they say now could belong to it. But this does not.
    @Test(arguments: ["Hello?", "Come on!", "Hurry up.", "Is it done yet?", "Can you hear me?", "Do it now!", "Okay, come on!"])
    func itStaysOnItAlsoRightAfterTheOrder(nudge: String) async {
        let bar = await Bar()
        await bar.hear(.said(Self.job))
        let words = nudge.split(separator: " ")
        for count in 1...words.count { bar.ears.onHeard?(.words(words.prefix(count).joined(separator: " "))) }
        bar.ears.onFlow?(.pause(nudge))
        #expect(bar.mind.handsWait == [true], "nothing is clicked while they speak")
        await bar.hear(.said(nudge))
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0)
        await bar.until { bar.mind.handsWait.last == false }
        #expect(bar.voice.said == ["Still on it."] && bar.mind.handsWait == [true, false])
        // They had not finished after all.
        bar.voice.onSilence?()
        await bar.hear(.words("and close it"), .said("And close it."))
        #expect(bar.mind.interrupts == 1 && bar.mind.told.last?.text.contains("as you can, and close it.") == true)
    }

    /// The first word alone could be the name of the button.
    @Test func anOkayThatGoesOnAsANudgeIsNoName() async {
        let bar = await Bar()
        await bar.hear(.said("Press the button."))
        await bar.hear(.words("Okay"), .words("Okay come"), .words("Okay come on"), .said("Okay, come on!"))
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0 && bar.voice.said == ["Still on it."])
    }

    /// What they wait for has come while they said so.
    @Test(arguments: ["Come on.", "Is it done?", "Hurry up!", "How long will it take?", "Hello?", "Look up when the meeting begins!"], [true, false])
    func theAnswerThatComesWhileTheyHurryItIsSaid(nudge: String, canHold: Bool) async {
        let bar = await Bar()
        bar.talk.repeatsAfter = .zero
        bar.mind.canHold = canHold
        await bar.hear(.said("Look up when the meeting begins."))
        await bar.until { bar.mind.told.count == 1 }
        bar.think(.doing("Reading"))
        await bar.hear(.words(nudge))
        bar.think(.saying("The meeting begins at three. "), .done)
        if canHold {
            bar.ears.onFlow?(.pause(nudge))
            try? await Task.sleep(for: .milliseconds(100))
        }
        await bar.hear(.said(nudge))
        #expect(bar.voice.said == ["The meeting begins at three."] && !bar.voice.isPaused && bar.voice.hushes == 0)
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0, "without the AI")
    }

    /// So does the end of a task in the background.
    @Test func whoeverAsksForATaskAsItEndsHearsOfIt() async {
        let bar = await Bar()
        await bar.hear(.said("Export the film."))
        await bar.until { bar.mind.told.count == 1 }
        bar.think(.doing("Exporting"), .background([Errand(id: "task-1", name: "Export")]), .done)
        await bar.hear(.words("is it"))
        bar.think(.background([]), .saying("The film is ready. "), .done)
        await bar.hear(.said("Is it done?"))
        #expect(bar.voice.said == ["The film is ready."] && bar.mind.told.count == 1)
    }

    /// It has said one part, and works on.
    @Test func theFirstWordsOfAnAnswerAreSaidToo() async {
        let bar = await atWork()
        await bar.hear(.words("come on"))
        bar.think(.saying("The first round is over. "))
        await bar.hear(.said("Come on!"))
        #expect(bar.voice.said == ["The first round is over."] && bar.mind.told.count == 1)
    }

    /// The ear has called the order over too soon, and what sounds like a nudge is the rest of it.
    @Test(arguments: [
        ("Write to Kim.", "Hello.", "Write to Kim, hello."),
        ("Write to Kim.", "I'm still waiting.", "Write to Kim, I'm still waiting."),
        ("Can you ask Kim?", "How long does it take?", "Can you ask Kim, how long does it take?"),
        ("Ask Kim,", "Are you there?", "Ask Kim, are you there?"),
        ("Open the chat and tell Tom.", "Hurry up.", "Open the chat and tell Tom, hurry up."),
        ("Send a message to Tom.", "Are you there?", "Send a message to Tom, are you there?"),
        ("Tell Tom and", "Hurry up.", "Tell Tom and, hurry up."),
        ("Look up the train to the sea.", "How long does it take?", "Look up the train to the sea, how long does it take?"),
        ("Search for", "What is happening.", "Search for, what is happening."),
        ("Reply with", "I'm still waiting.", "Reply with, I'm still waiting."),
        ("Type", "Is it ready?", "Type, is it ready?"),
        ("Open the page called", "Are you there?", "Open the page called, are you there?"),
        ("Make the video.", "Faster.", "Make the video, faster."),
        // Many a button is called so.
        ("Press.", "Okay.", "Press, okay."), ("Click the button.", "Yes.", "Click the button, yes."),
        ("Open the page and tap.", "Done.", "Open the page and tap, done."), ("Select the option.", "Sure.", "Select the option, sure."),
        ("Choose the answer.", "Yes.", "Choose the answer, yes."), ("Make the title.", "Thank you.", "Make the title, thank you."),
    ])
    func theEndOfAnOrderIsNoNudge(first: String, rest: String, whole: String) async {
        let bar = await Bar()
        await bar.hear(.said(first))
        await bar.hear(.words(rest.trimmingCharacters(in: .punctuationCharacters)), .said(rest))
        await bar.until { bar.mind.told.last?.text == whole }
        #expect(bar.mind.told.last?.text == whole && bar.mind.interrupts == 1 && bar.voice.said.isEmpty)
    }

    @Test(arguments: ["Open the letter.", "Play the last message.", "Tell me what the text says.", "Make a list of the invoices."])
    func anOrderThatLacksNothingIsLeftAlone(first: String) async {
        let bar = await Bar()
        await bar.hear(.said(first))
        await bar.hear(.words("Come on"), .said("Come on!"))
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0 && bar.voice.said == ["Still on it."])
    }

    /// When the AI has begun to do it, nobody finishes it any more.
    @Test func aMessageThatIsBeingWrittenIsNotBegunAnew() async {
        let bar = await Bar()
        await bar.hear(.said("Write to Kim that the train is late."))
        bar.think(.doing("Typing"))
        await bar.hear(.words("Come on"), .said("Come on!"))
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0 && bar.voice.said == ["Still on it."])
    }

    /// It began like that and became something else.
    @Test(arguments: [("Come", "Come back to the start."), ("How", "How it was before."), ("Can", "Can.")])
    func whatOnlyBeginsLikeANudgeBelongsToTheOrder(first: String, said: String) async {
        let bar = await Bar()
        await bar.hear(.said("Open the letter."))
        await bar.hear(.words(first))
        #expect(bar.mind.interrupts == 0, "nobody knows yet")
        await bar.hear(.said(said))
        #expect(bar.mind.interrupts == 1 && bar.voice.said.isEmpty)
        let whole = "Open the letter, " + said.prefix(1).lowercased() + said.dropFirst()
        #expect(bar.mind.told.last?.text.hasPrefix(whole) == true, "\(bar.mind.told.map(\.text))")
    }

    /// Nobody waits for more words then.
    @Test func aNoTakesTheOrderBackAtOnce() async {
        let bar = await Bar()
        await bar.hear(.said("Open the letter."), .words("no"))
        #expect(bar.mind.interrupts == 1)
    }

    @Test func itStaysOnItWhenItWorksAlone() async {
        let bar = await Bar()
        bar.talk.setWorksAlone(true)
        await bar.hear(.said(Self.job))
        bar.think(.doing("Clicking"))
        await bar.hear(.words("Hurry up"))
        bar.think(.asks(id: "a", what: "Run a command"))
        await bar.hear(.said("Hurry up!"))
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0 && bar.voice.said == ["Still on it."] && bar.mind.answers == ["a true"])
    }

    /// It is not at it: it waits for them.
    @Test func whoeverAsksWhileItWaitsForTheirYesHearsThat() async {
        let bar = await Bar()
        await bar.hear(.said(Self.job))
        bar.think(.asks(id: "a", what: "Run a command"))
        bar.voice.onSilence?()
        await bar.hear(.words("Hello"), .said("Hello?"))
        #expect(bar.voice.said == ["I need your OK for this.", "I need your OK for this."])
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0 && bar.state.question?.id == "a")
    }

    @Test func onlySomeWordsSayNothingNew() {
        for call in ["Hello", "hey hello", "Eyeline, can you hear me?", "Hello, are you there?"] {
            #expect(asksWhetherItIsThere(call) && asksWhetherItWorks(call), "\(call)")
        }
        #expect(!asksWhetherItIsThere("Hey man."), "that is for a friend")
        for nudge in ["Is it done?", "Come on.", "Hello? Come on, hurry up!", "What about a bit?", "So, how much longer?"] {
            #expect(!asksWhetherItIsThere(nudge) && asksWhetherItWorks(nudge), "\(nudge)")
        }
        for other in ["", "Okay.", "No.", "Come on in", "How about", "How about this one?", "What about a few more?", "Up a bit", "A few", "How long is the film?",
            "What are you doing tomorrow?", "It is waiting", "Hurry up the video"]
        {
            #expect(!asksWhetherItWorks(other), "\(other)")
        }
        let order = "Open the letter and play the game."
        for same in ["Open the letter", "I said open the letter!", "It's been two minutes, open it", "it's been one second, play the game"] {
            #expect(repeats(same, order), "\(same)")
        }
        for other in ["the second letter", "open a second letter", "open letter two", "open one", "open these", "open that", "the wrong letter", "do that"] {
            #expect(!repeats(other, order), "\(other)")
        }
        #expect(repeats("Open that", "Open that, please."), "the same words are the same")
    }

    /// "This takes me a moment." "Okay." The AI would begin anew because of that too, and nothing is to be said to it.
    @Test(arguments: ["Okay.", "Yes, please.", "Thank you.", "Okay, great, thanks!", "Sure.", "Yeah."], [true, false])
    func anOkayWhileItWorksIsForNobody(okay: String, hasBegun: Bool) async {
        let bar = await Bar()
        await bar.hear(.said(Self.job))
        // It has done something already, or they say it right after the order.
        if hasBegun { bar.think(.doing("Clicking")) }
        let words = okay.split(separator: " ")
        for count in 1...words.count { bar.ears.onHeard?(.words(words.prefix(count).joined(separator: " "))) }
        bar.ears.onFlow?(.pause(okay))
        await bar.hear(.said(okay))
        await bar.until { bar.mind.handsWait.last == false }
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0 && bar.voice.said.isEmpty && bar.mind.handsWait == [true, false])
    }

    /// It has asked them something, or it belongs to the order.
    @Test func anOkayThatAnswersOrEndsAnOrderReachesTheAI() async {
        let bar = await Bar()
        await bar.hear(.said(Self.job))
        bar.think(.doing("Clicking"), .saying("Shall I play the second one too? "))
        bar.voice.onSilence?()
        await bar.hear(.words("yes"), .said("Yes, please."))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.told.count == 2)
        // That one has been answered since.
        bar.think(.doing("Clicking"), .done)
        await bar.hear(.said("Open the letter."))
        await bar.until { bar.mind.told.count == 3 }
        bar.think(.saying("Anything else? "), .done)
        bar.voice.onSilence?()
        await bar.hear(.said("Close the letter."))
        await bar.until { bar.mind.told.count == 4 }
        bar.think(.doing("Clicking"))
        await bar.hear(.words("okay"), .said("Okay."))
        #expect(bar.mind.told.count == 4)
        let other = await Bar()
        await other.hear(.said("Write to Kim."))
        await other.hear(.words("okay"), .said("Okay."))
        await other.until { other.mind.told.count == 2 }
        #expect(other.mind.told.last?.text == "Write to Kim, okay.")
    }

    /// The AI has written a letter and says this.
    private func asked(_ says: String) async -> Bar {
        let bar = await Bar()
        await bar.hear(.said("Write a letter to Kim."))
        await bar.until { bar.mind.told.count == 1 }
        bar.think(.doing("Clicking"), .saying(says))
        bar.voice.onSilence?()
        return bar
    }

    /// It has asked them something. They think aloud, look at it once more, or a film says something, and only then comes the yes.
    @Test(arguments: ["Let me see.", "Hmm, one moment.", "What does it say?", "He never came back.", "Scroll down."], ["Yes, please.", "Okay."])
    func aYesReachesTheAIAsLongAsItsQuestionIsOpen(between: String, yes: String) async {
        let bar = await asked("It is written. Shall I send it? ")
        bar.think(.done)
        await bar.pause(after: between)
        await bar.hear(.said(between))
        if between != "Scroll down." { await bar.until { bar.mind.told.count == 2 } }
        let count = bar.mind.told.count
        await bar.hear(.words(yes), .said(yes))
        await bar.until { bar.mind.told.count == count + 1 }
        #expect(bar.mind.told.count == count + 1 && bar.mind.told.last?.text.lowercased().contains(yes.lowercased()) == true)
    }

    /// It says more behind its question, or has asked in other words. And nobody knows yet that this was all of the answer.
    @Test(arguments: [
        ("Shall I send it? It goes to three people. ", "Okay."), ("Shall I send it? It goes to three people. ", "Yes."), ("Say yes and I send it. ", "Yes."),
    ]) func soItDoesWhenTheQuestionDoesNotStandAtTheEnd(says: String, yes: String) async {
        let bar = await asked(says)
        await bar.hear(.words(yes), .said(yes))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.told.count == 2)
        // They have answered now, and it does what they said.
        bar.think(.doing("Clicking"))
        await bar.hear(.words("okay"), .said("Okay."))
        #expect(bar.mind.told.count == 2)
    }

    @Test(arguments: ["I open the letter. ", "I have pressed “Save changes?” and go on. "]) func anOkayToWhatIsNoQuestionIsForNobody(says: String) async {
        let bar = await asked(says)
        await bar.hear(.words("Okay"), .said("Okay."))
        #expect(bar.mind.told.count == 1)
        bar.think(.doing("Clicking"))
        await bar.hear(.words("Yes"), .said("Yes."))
        #expect(bar.mind.told.count == 1, "it works on")
    }

    @Test func itSaysOnceThatItTakesAMoment() async {
        let bar = await Bar()
        bar.talk.tellsAfter = .milliseconds(40)
        await bar.hear(.said(Self.job))
        bar.think(.doing("Looking at the screen"))
        try? await Task.sleep(for: .milliseconds(200))
        #expect(bar.voice.said == ["This takes me a moment."])
    }

    @Test func itSaysSoForWhatTheyWantInsteadToo() async {
        let bar = await Bar()
        bar.talk.tellsAfter = .milliseconds(100)
        await bar.hear(.said("No, open my mail."))
        await bar.until { !bar.voice.said.isEmpty }
        #expect(bar.voice.said == ["This takes me a moment."])
    }

    /// They have asked, and heard that it is at it.
    @Test func itDoesNotSaySoTwiceInARow() async {
        let bar = await Bar()
        bar.talk.tellsAfter = .milliseconds(400)
        await bar.hear(.said(Self.job))
        bar.think(.doing("Looking at the screen"), .doing("Thinking"))
        try? await Task.sleep(for: .milliseconds(250))
        await bar.hear(.words("hello"), .said("Hello?"))
        #expect(bar.voice.said == ["Still on it."])
        bar.voice.onSilence?()
        try? await Task.sleep(for: .milliseconds(250))
        #expect(bar.voice.said.count == 1)
        await bar.until { bar.voice.said.count == 2 }
        #expect(bar.voice.said == ["Still on it.", "This takes me a moment."])
    }

    /// What the bar does itself meanwhile is not what the AI is at.
    @Test func anOrderThatNeedsNoAIChangesNothingAboutTheWork() async {
        let bar = await Bar()
        (bar.talk.tellsAfter, bar.talk.repeatsAfter) = (.milliseconds(100), .zero)
        await bar.hear(.said(Self.job))
        bar.think(.doing("Clicking"), .doing("Thinking"))
        await bar.pause(after: "Scroll down")
        await bar.hear(.said("Scroll down."))
        try? await Task.sleep(for: .milliseconds(300))
        #expect(bar.voice.said.isEmpty, "they have seen it done")
        // Once more is once more.
        await bar.pause(after: "Scroll down")
        await bar.hear(.said("Scroll down."))
        #expect(bar.hands.did.count == 2 && bar.voice.said.isEmpty)
        // And this is the work.
        await bar.hear(.words("play the game"), .said("Play the game!"))
        #expect(bar.mind.told.count == 1 && bar.voice.said == ["Still on it."])
    }

    @Test func notWhenItHasBegunOrNobodyMeantIt() async {
        let bar = await Bar()
        bar.talk.tellsAfter = .milliseconds(40)
        await bar.hear(.said(Self.job))
        bar.think(.doing("Typing"))
        let other = await Bar()
        other.talk.tellsAfter = .milliseconds(40)
        await other.hear(.said("My brother was at the game yesterday."))
        try? await Task.sleep(for: .milliseconds(200))
        #expect(bar.voice.said.isEmpty && other.voice.said.isEmpty)
    }
}
