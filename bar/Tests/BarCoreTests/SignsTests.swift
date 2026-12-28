import Foundation
import Testing

@testable import BarCore

/// What they hear and see while they wait.
@MainActor struct SignsTests {
    private static let job = "Make a list of the invoices from May."
    private static func wait(_ milliseconds: Int) async { try? await Task.sleep(for: .milliseconds(milliseconds)) }

    /// The AI has got the sentence in a pause, before it was over.
    private func early() async -> Bar {
        let bar = await Bar()
        bar.talk.tellsAfter = .milliseconds(200)
        bar.mind.canHold = true
        await bar.pause(after: Self.job)
        await Self.wait(400)
        #expect(bar.mind.told.count == 1)
        await bar.hear(.said(Self.job))
        bar.think(.doing("Looking for the right button"))
        return bar
    }

    @Test func anEarlyOrderSaysThatItTakesAMoment() async {
        let bar = await early()
        await Self.wait(300)
        #expect(bar.voice.said == ["This takes me a moment."])
    }

    @Test func anEarlyOrderGoesOnWhenTheySayHello() async {
        let bar = await early()
        await bar.hear(.words("Hello?"), .said("Hello?"))
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0 && bar.voice.said == ["Still on it."])
    }

    /// They were kept because somebody spoke.
    @Test(arguments: [true, false]) func oldWordsAreNotSaidAfterANewOrder(isMeant: Bool) async {
        let bar = await Bar()
        await bar.hear(.said("Open the letter to Kim."))
        bar.think(.doing("Clicking"))
        await bar.hear(.words("We could"))
        bar.think(.saying("The letter is open. "), .done)
        await bar.hear(.said("We could take the other one."))
        #expect(bar.voice.isPaused && bar.voice.hushes == 0, "they wait")
        if isMeant { bar.think(.doing("Looking at the screen")) } else { bar.think(.saying("(nothing)"), .done) }
        #expect(!bar.voice.isPaused && bar.voice.hushes == (isMeant ? 1 : 0))
    }

    /// The old answer is complete before they pause, so the new order goes to the AI in the pause already. The engine has answered before
    /// the sentence is over, or takes its time.
    @Test(arguments: [0, 250, 600], ["Clicking", "The one to Tom is open.", "(nothing)"])
    func norWhenTheNewOrderWentOutEarly(engineTakes: Int, thought: String) async {
        let thoughts: [Thought] = thought == "Clicking" ? [.doing(thought)] : [.saying(thought + " "), .done]
        let old = "The letter to Kim is open."
        for isSoon in [true, false] {
            let bar = await Bar()
            bar.mind.canHold = true
            await bar.hear(.said("Open the letter to Kim."))
            await bar.until { bar.mind.told.count == 1 }
            bar.think(.doing("Clicking"))
            await bar.hear(.words("open the one"))
            bar.think(.saying(old + " "), .done)
            bar.hands.answerDelay = .milliseconds(engineTakes)
            await bar.pause(after: "Open the one to Tom")
            await bar.until { bar.mind.told.count == 2 }
            #expect(bar.mind.told.count == 2 && bar.voice.said.isEmpty, "it went out early")
            if isSoon { thoughts.forEach { bar.think($0) } }
            await bar.hear(.said("Open the one to Tom."))
            if !isSoon {
                #expect(bar.voice.isPaused && bar.voice.hushes == 0, "they wait")
                thoughts.forEach { bar.think($0) }
            }
            await bar.until { !bar.voice.isPaused }
            #expect(!bar.voice.isPaused && bar.voice.hushes == (thought == "(nothing)" ? 0 : 1))
            #expect(bar.voice.said == (thought.hasPrefix("The") ? [old, thought] : [old]))
        }
    }

    /// That is nothing new, whatever the AI has to say to it.
    @Test(arguments: ["Okay.", "Yes.", "Okay, thank you."], [true, false])
    func aMereOkayLeavesTheAnswerItsVoice(said: String, isEarly: Bool) async {
        let bar = await Bar()
        bar.mind.canHold = isEarly
        await bar.hear(.said("Look up when the meeting begins."))
        bar.think(.doing("Reading"))
        await bar.hear(.words("okay"))
        bar.think(.saying("The meeting begins at three. "), .done)
        await bar.pause(after: said)
        if isEarly { await bar.until { bar.mind.told.count == 2 } }
        await bar.hear(.said(said))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.told.count == 2 && !bar.voice.isPaused && bar.voice.hushes == 0)
        #expect(bar.voice.said == ["The meeting begins at three."])
    }

    /// The end of a task in the background, and what they have missed, is no answer to the sentence before.
    @Test func whatIsNewToThemIsSaidInAnyCase() async {
        let bar = await Bar()
        await bar.hear(.words("open the"))
        bar.think(.saying("The export is ready. "), .done)
        await bar.hear(.said("Open the letter to Kim."))
        bar.think(.doing("Clicking"))
        #expect(bar.voice.said == ["The export is ready."] && bar.voice.hushes == 0 && !bar.voice.isPaused)

        let aside = await Bar()
        await aside.hear(.said("Make the thumbnails."))
        aside.talk.setAside(true)
        aside.think(.saying("They are ready. "), .done)
        await aside.hear(.words("Eyeline I'm back"), .said("Eyeline, I'm back, open the calendar."))
        aside.think(.doing("Clicking"))
        #expect(aside.voice.said == ["They are ready."] && aside.voice.hushes == 0 && !aside.voice.isPaused)
    }

    /// Google has taken 14 seconds to begin.
    @Test(arguments: [("Open the one to Tom.", true), ("The one to Tom was nicer.", false)])
    func norWhenTheAITakesLong(said: String, isOrder: Bool) async {
        let bar = await Bar()
        (bar.talk.longestPause, bar.talk.tellsAfter) = (.milliseconds(300), .milliseconds(150))
        await bar.hear(.said("Open the letter to Kim."))
        bar.think(.doing("Clicking"))
        await bar.hear(.words("the one"))
        bar.think(.saying("The letter is open. "), .done)
        await bar.hear(.said(said))
        #expect(bar.voice.isPaused)
        await Self.wait(450)
        #expect(!bar.voice.isPaused && bar.voice.hushes == (isOrder ? 1 : 0))
        guard isOrder else { return }
        #expect(bar.voice.said.last == "This takes me a moment.")
        bar.think(.saying("It is open. "), .done)
        #expect(bar.voice.said.last == "It is open.")
    }

    /// A film, long after the last order is done. Whoever corrects what goes on waits for it like for an order.
    @Test(arguments: [("No, he never came back.", false), ("Not yet.", false), ("Don't open it!", false), ("No, no, no!", false), ("No, the blue one.", true)])
    func norIntoAFilm(said: String, isAtWork: Bool) async {
        let bar = await Bar()
        await bar.hear(.said("Open the letter to Kim."))
        await bar.until { bar.mind.told.count == 1 }
        bar.think(.doing("Clicking"))
        if !isAtWork { bar.think(.done) }
        bar.talk.tellsAfter = .milliseconds(100)
        await bar.hear(.words(said), .said(said))
        await Self.wait(300)
        #expect(bar.voice.said == (isAtWork ? ["This takes me a moment."] : []))
    }

    // MARK: One step that takes long

    /// A watch, a wait for a button, a place where the engine presses what appears.
    @Test(arguments: ["Watching the screen", "Clicking", "Waiting", "Running a command"]) func nobodyWaitsInSilenceForALongStep(what: String) async {
        let bar = await Bar()
        (bar.talk.stillAfter, bar.talk.rarely) = (.milliseconds(300), .seconds(60))
        await bar.hear(.said(Self.job))
        bar.think(.doing("Clicking"), .saying("Here we go. "), .doing(what))
        bar.voice.onSilence?()
        await Self.wait(150)
        #expect(bar.voice.said.count == 1)
        for count in 2...4 {
            await bar.until { bar.voice.said.count == count }
            // Not while it says so.
            await Self.wait(320)
            #expect(bar.voice.said.count == count && bar.voice.said.last == "Still on it." && bar.state.doing == what)
            bar.voice.onSilence?()
        }
        await Self.wait(400)
        #expect(bar.voice.said.count == 4, "from then on once a minute")
        // Whatever comes next is another step.
        bar.think(.doing("Typing"))
        await Self.wait(150)
        bar.think(.doing("Clicking"))
        await Self.wait(220)
        #expect(bar.voice.said.count == 4)
    }

    /// Each of these little things made it say so three times more.
    @Test func whatTheBarDoesItselfMeanwhileIsNoNewStep() async {
        let bar = await Bar()
        (bar.talk.stillAfter, bar.talk.rarely) = (.milliseconds(250), .seconds(60))
        await bar.hear(.said(Self.job))
        bar.think(.doing("Running a command"))
        for _ in 1...4 {
            await bar.pause(after: "Scroll down")
            await bar.hear(.said("Scroll down."))
        }
        var count = 0
        for _ in 0..<40 {
            await Self.wait(50)
            // It has said it.
            if bar.voice.said.count > count { bar.voice.onSilence?() }
            count = bar.voice.said.count
        }
        #expect(bar.hands.did.count == 4 && bar.voice.said == Array(repeating: "Still on it.", count: 3))
        // The next step has its own.
        bar.think(.doing("Clicking"))
        await bar.until { bar.voice.said.count == 4 }
        #expect(bar.voice.said.count == 4)
    }

    /// It is over, it only thinks, or it looks once more in silence.
    @Test(arguments: [
        [Thought.doing("Clicking"), .done], [.doing("Clicking"), .doing("Thinking")],
        [.doing("Clicking"), .saying("Done. "), .settled, .doing("Watching the screen")],
    ]) func aSignComesOnlyForWhatTheyWaitFor(thoughts: [Thought]) async {
        let bar = await Bar()
        bar.talk.stillAfter = .milliseconds(100)
        await bar.hear(.said(Self.job))
        thoughts.forEach { bar.think($0) }
        bar.voice.onSilence?()
        await Self.wait(300)
        #expect(!bar.voice.said.contains("Still on it."))
    }

    @Test func norWhenNobodyHasOrderedItOrIntoTheirWordsOrForWhoeverOnlyTypes() async {
        let background = await Bar(), speaking = await Bar(), typing = await Bar()
        for bar in [background, speaking, typing] { bar.talk.stillAfter = .milliseconds(100) }
        background.think(.doing("Watching the screen"))
        await speaking.hear(.said(Self.job))
        speaking.think(.doing("Clicking"))
        await speaking.hear(.words("well we could"))
        typing.talk.toggleMicrophone()
        typing.talk.send(Self.job)
        await typing.until { typing.mind.told.count == 1 }
        typing.think(.doing("Clicking"))
        await Self.wait(400)
        #expect(background.voice.said.isEmpty && speaking.voice.said.isEmpty && typing.voice.said.isEmpty)
    }

    /// They have begun to speak, and the ear knows no word of it yet. The sign for a long step, and the one for an AI that takes long.
    @Test(arguments: [true, false]) func noSignIsGivenIntoTheirFirstWord(isLong: Bool) async {
        let bar = await Bar()
        (bar.talk.stillAfter, bar.talk.tellsAfter) = (.milliseconds(200), .milliseconds(200))
        await bar.hear(.said(Self.job))
        if isLong { bar.think(.doing("Clicking")) }
        await Self.wait(100)
        bar.ears.onFlow?(.begins)
        await Self.wait(600)
        #expect(bar.voice.said.isEmpty)
        // It was only a noise.
        await bar.until { !bar.voice.said.isEmpty }
        #expect(bar.voice.said == [isLong ? "Still on it." : "This takes me a moment."])
    }

    /// The answer has come while they ask whether it is there, and that is the better sign.
    @Test func whoeverAsksWhetherItIsThereGetsTheAnswerThatHasCome() async {
        let bar = await Bar()
        bar.talk.answersCallAfter = .milliseconds(20)
        await bar.hear(.said("What time is it?"))
        await bar.hear(.words("hello"))
        bar.think(.saying("Ten past nine. "), .done)
        await bar.pause(after: "Hello?")
        await Self.wait(100)
        #expect(bar.voice.said.isEmpty, "they may still speak")
        await bar.hear(.said("Hello?"))
        #expect(bar.voice.said == ["Ten past nine."] && bar.mind.told.count == 1)
    }

    /// It may take the engine a moment to end what the bar itself was at.
    @Test func afterAStopNothingIsSaidToGoOn() async {
        let bar = await Bar()
        (bar.talk.stillAfter, bar.hands.delay) = (.milliseconds(200), .milliseconds(900))
        await bar.pause(after: "Scroll down")
        await bar.hear(.said("Scroll down."), .said("Stop."))
        await Self.wait(500)
        #expect(bar.voice.said.isEmpty)
    }

    /// The microphone hears it, and that must not end the watch.
    @Test func aSignDoesNotDisturbWhatItIsAbout() async {
        let bar = await Bar()
        bar.talk.stillAfter = .milliseconds(100)
        await bar.hear(.said(Self.job))
        bar.think(.doing("Clicking"), .doing("Watching the screen"))
        await bar.until { !bar.voice.said.isEmpty }
        #expect(bar.voice.said == ["Still on it."])
        for words in ["Still", "Still on", "Still on it"] { await bar.hear(.words(words)) }
        await bar.hear(.said("Still on it."))
        #expect(bar.hands.speaks == 0 && bar.mind.handsWait.isEmpty && bar.mind.interrupts == 0 && bar.mind.told.count == 1)
    }

    // MARK: "Hello?" when nothing goes on

    private nonisolated static let calls = [
        "Hello?", "Hey, hello!", "Can you hear me?", "Hello, can you hear me?", "Are you there?", "Eyeline, are you still there?", "Hi Eyeline.",
    ]

    @Test(arguments: calls) func whoeverCallsItHearsThatItIsThere(call: String) async {
        let bar = await Bar()
        bar.mind.canHold = true
        bar.ears.onHeard?(.words(call))
        bar.ears.onHeard?(.said(call))
        #expect(bar.voice.said == ["I'm here."] && bar.state.reply == "I'm here.", "at once")
        bar.voice.onSilence?()
        await Self.wait(100)
        #expect(bar.mind.told.isEmpty && bar.voice.said.count == 1 && bar.state.mode == .listening, "without any AI")
    }

    /// The ear waits up to two seconds before it calls a sentence over.
    @Test(arguments: calls) func theyHearItInTheirPauseAlreadyAndOnce(call: String) async {
        let bar = await Bar()
        bar.talk.answersCallAfter = .milliseconds(150)
        bar.mind.canHold = true
        await bar.pause(after: call)
        #expect(bar.voice.said.isEmpty, "they may go on")
        await Self.wait(250)
        #expect(bar.voice.said == ["I'm here."])
        await bar.pause(after: call)
        await Self.wait(250)
        await bar.hear(.said(call))
        #expect(bar.voice.said.count == 1 && bar.mind.told.isEmpty && bar.mind.interrupts == 0 && !bar.mind.isHolding, "the AI knows nothing of it")
        // They say it again.
        bar.voice.onSilence?()
        await bar.hear(.words(call), .said(call))
        #expect(bar.voice.said.count == 2 && bar.mind.told.isEmpty)
    }

    /// The sentence was not over for the ear, and the microphone has heard the eye.
    @Test func itsOwnAnswerBehindTheirCallIsNoOrder() async {
        let bar = await Bar()
        bar.talk.answersCallAfter = .milliseconds(20)
        await bar.pause(after: "Hello")
        await Self.wait(60)
        await bar.hear(.words("Hello I'm"), .words("Hello I'm here"), .said("Hello, I'm here."))
        #expect(bar.voice.said.count == 1 && bar.mind.told.isEmpty)
    }

    /// The ear listens to a sentence once more when it is over.
    @Test(arguments: ["Hi.", "Hey, hello?", "Hey, are you there?", "Hi, I'm here."])
    func aCallThatReadsDifferentlyAtTheEndIsAnsweredOnce(said: String) async {
        let bar = await Bar()
        bar.talk.answersCallAfter = .milliseconds(20)
        await bar.pause(after: "Hey")
        await bar.until { !bar.voice.said.isEmpty }
        await bar.hear(.said(said))
        #expect(bar.voice.said.count == 1 && bar.mind.told.isEmpty)
    }

    @Test func whoeverPressesStopHearsNoAnswerToTheirCall() async {
        let bar = await Bar()
        bar.talk.answersCallAfter = .milliseconds(100)
        bar.ears.onHeard?(.words("Hello"))
        bar.ears.onFlow?(.pause("Hello"))
        bar.talk.stop()
        await Self.wait(200)
        #expect(bar.voice.said.isEmpty)
        await bar.hear(.said("Hello?"))
        #expect(bar.voice.said.isEmpty && bar.mind.told.isEmpty)
        // The next one is a new one.
        await bar.hear(.words("Hello"), .said("Hello?"))
        #expect(bar.voice.said == ["I'm here."])
    }

    /// They say hello to it, and then answer what it has asked.
    @Test func itsQuestionStaysWhenItSaysThatItIsThere() async {
        let bar = await Bar()
        bar.talk.staysNear = .zero
        bar.talk.setSaving(.always)
        await bar.hear(.said("Open the letter."))
        bar.think(.saying("Which one do you mean, the red or the blue one? "), .done)
        bar.voice.onSilence?()
        await bar.hear(.words("Hello"), .said("Hello?"))
        #expect(bar.voice.said.last == "I'm here." && bar.state.reply.hasPrefix("Which one do you mean"))
        bar.voice.onSilence?()
        await bar.hear(.said("The small one."))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.told.map(\.text) == ["Open the letter.", "The small one."], "without any doubt")
    }

    /// The voice still says it.
    @Test func whoeverCallsTwiceHearsItTwice() async {
        let bar = await Bar()
        await bar.hear(.words("Hello"), .said("Hello?"))
        await bar.hear(.words("Can you hear me"), .said("Can you hear me?"))
        #expect(bar.voice.said.count == 2 && bar.mind.told.isEmpty)
    }

    @Test(arguments: [true, false]) func whoeverGoesOnAfterItIsLetFinish(isSoon: Bool) async {
        let bar = await Bar()
        bar.talk.answersCallAfter = .milliseconds(150)
        bar.mind.canHold = true
        await bar.pause(after: "Hello")
        if !isSoon { await Self.wait(200) }
        bar.ears.onFlow?(.begins)
        await Self.wait(200)
        #expect(bar.voice.said.count == (isSoon ? 0 : 1))
        await bar.hear(.words("Hello can you open the letter"), .said("Hello, can you open the letter?"))
        #expect(bar.mind.told.map(\.text) == ["Hello, can you open the letter?"])
    }

    @Test(arguments: ["Is it done?", "Come on.", "Why is it so slow?", "Hello Kim, how are you?", "Can you hear the bell?"])
    func whoeverAsksForSomethingElseGetsTheAI(said: String) async {
        let bar = await Bar()
        bar.talk.answersCallAfter = .milliseconds(20)
        bar.mind.canHold = true
        await bar.pause(after: said)
        await Self.wait(60)
        await bar.hear(.said(said))
        #expect(bar.mind.told.count == 1 && bar.voice.said.isEmpty)
    }

    @Test func itAnswersNoHelloThatIsForSomebodyElse() async {
        let bar = await Bar()
        bar.talk.answersCallAfter = .milliseconds(20)
        bar.talk.setAside(true)
        await bar.pause(after: "Hello?")
        await Self.wait(60)
        await bar.hear(.said("Hello?"))
        await bar.hear(.words("Can you hear me"), .said("Can you hear me?"))
        #expect(bar.voice.said.isEmpty && bar.mind.told.isEmpty)

        // A film has just spoken over its answer.
        let film = await Bar()
        film.talk.answersCallAfter = .milliseconds(20)
        film.think(.saying("The first leaves at seven. "), .done)
        await film.hear(.words("he never came back"), .said("He never came back."))
        film.think(.saying("(nothing)"), .done)
        film.voice.onSilence?()
        await film.pause(after: "Hello?")
        await Self.wait(60)
        await film.hear(.said("Hello?"))
        #expect(film.voice.said.count == 1 && film.mind.told.count == 2, "the AI decides, as before")
    }

    /// The AI has just had nothing to say to what it heard. On a large plan too, where nothing is counted.
    @Test(arguments: [true, false]) func norOneFromAFilm(goesEarly: Bool) async {
        let bar = await Bar()
        bar.talk.answersCallAfter = .milliseconds(20)
        bar.mind.canHold = goesEarly
        for count in 1...3 {
            await bar.pause(after: "He never came back")
            if goesEarly { await bar.until { bar.mind.told.count == 2 * count - 1 } }
            await bar.hear(.said("He never came back."))
            await bar.until { bar.mind.told.count == 2 * count - 1 }
            bar.think(.saying("(nothing)"), .done)
            await bar.pause(after: "Hello?")
            await Self.wait(60)
            await bar.hear(.said("Hello?"))
            await bar.until { bar.mind.told.count == 2 * count }
            bar.think(.saying("(nothing)"), .done)
        }
        #expect(bar.voice.said.isEmpty && bar.mind.told.count == 6, "the AI decides")
        // Whoever says it once more, or says the name, means it.
        await bar.hear(.said("Hello?"))
        await bar.hear(.said("He never came back."))
        await bar.until { bar.mind.told.count == 7 }
        bar.think(.saying("(nothing)"), .done)
        await bar.hear(.said("Hello, Eyeline?"))
        #expect(bar.voice.said == ["I'm here.", "I'm here."] && bar.mind.told.count == 7)

        // It has answered since.
        let other = await Bar()
        await other.hear(.said("He never came back."))
        await other.until { other.mind.told.count == 1 }
        other.think(.saying("(nothing)"), .done)
        await other.hear(.said("What time is it?"))
        await other.until { other.mind.told.count == 2 }
        other.think(.saying("Three. "), .done)
        other.voice.onSilence?()
        await other.hear(.said("Hello?"))
        #expect(other.voice.said == ["Three.", "I'm here."])
    }

    // MARK: The label

    @Test func aStepThatIsOverIsNotShownAnyMore() async {
        let bar = await Bar()
        await bar.hear(.said(Self.job))
        bar.think(.doing("Clicking"))
        #expect(bar.state.doing == "Clicking" && bar.state.mode == .thinking)
        // `eyeline-mind` says this when the last step is over.
        bar.think(.doing("Thinking"))
        #expect(bar.state.doing == "Thinking" && bar.state.mode == .thinking)
        // Others say nothing until it speaks.
        bar.think(.doing("Typing"), .saying("The list is "), .saying("ready. "))
        #expect(bar.state.doing == "" && bar.state.mode == .speaking)
        bar.voice.onSilence?()
        #expect(bar.state.doing == "" && bar.state.mode == .thinking)
        bar.think(.doing("Clicking"))
        #expect(bar.state.doing == "Clicking" && bar.state.mode == .thinking)
    }

    @Test func aStepForTheSentenceBeforeIsNotShownAnyMore() async {
        let bar = await Bar()
        await bar.hear(.said("Open the letter to Kim."))
        bar.think(.doing("Clicking"))
        await bar.hear(.words("no the one"), .said("No, the one to Tom."))
        #expect(bar.mind.told.count == 2 && bar.state.doing == "" && bar.state.mode == .thinking, "the eye says that it thinks")
        bar.think(.doing("Typing"))
        #expect(bar.state.doing == "Typing")
    }

    /// "Thinking" stood there for half a minute, and nobody knew whether it still did anything.
    @Test func whatItIsThinkingAboutIsShownAndForHowLong() async {
        let bar = await Bar()
        await bar.hear(.said(Self.job))
        #expect(bar.state.doing == "" && bar.state.mode == .thinking && bar.state.thinksFor == 0)
        bar.think(.doing("Thinking\nChecking the board"))
        #expect(bar.state.doing == "Checking the board")
        await Self.wait(3300)
        #expect(bar.state.thinksFor == 3 && bar.state.doing == "Checking the board")
        // A step is what it always was, with the AI's own words for it.
        bar.think(.doing("Typing\nFill in all rows"))
        await Self.wait(1100)
        #expect(bar.state.doing == "Fill in all rows" && bar.state.thinksFor == 0)
        bar.think(.doing("Thinking"))
        #expect(bar.state.doing == "Thinking" && bar.state.thinksFor == 0, "it counts anew, and what it thought before is over")
        bar.think(.saying("Done."), .done)
        #expect(bar.state.doing == "" && bar.state.thinksFor == 0)
    }

    /// They would read what it thought about the order before, and for how long.
    @Test func whatItThoughtAboutTheOrderBeforeIsNotShownForTheNextOne() async {
        let bar = await Bar()
        await bar.hear(.said(Self.job))
        bar.think(.doing("Thinking\nChecking the board"), .done)
        await Self.wait(500)
        await bar.hear(.said("Open the calendar and look for a free day."))
        #expect(bar.state.doing == "" && bar.state.mode == .thinking && bar.state.thinksFor == 0, "\(bar.state.doing)")
        // This one is not over yet when the next one comes.
        bar.think(.doing("Thinking\nLooking for a day"))
        await Self.wait(3300)
        #expect(bar.state.thinksFor == 3)
        await bar.hear(.said("Write a letter to the garden shop instead."))
        #expect(bar.state.doing == "" && bar.state.thinksFor == 0, "\(bar.state.doing) \(bar.state.thinksFor)")
    }

    @Test func whatItsOwnHandsHaveDoneIsNotShownForLongerThanHalfASecond() async {
        let bar = await Bar()
        bar.hands.delay = .milliseconds(300)
        await bar.pause(after: "Open Notes")
        await Self.wait(200)
        #expect(bar.state.doing == "Opening Notes", "it is still at it")
        await Self.wait(200)
        #expect(bar.state.doing == "Opening Notes", "long enough to read")
        await Self.wait(400)
        #expect(bar.state.doing == "")
    }
}
