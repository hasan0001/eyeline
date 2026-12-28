import Foundation
import Testing
@testable import BarCore

@MainActor struct ConversationTests {
    @Test func whatIsSaidGoesOutWithTheScreenAndTheAnswerIsSpoken() async {
        let bar = await Bar()
        #expect(bar.state.mode == .listening && bar.ears.isOpen)
        bar.screen.views = [.picture(sea), .same]
        await bar.hear(.words("what is"), .words("what is this"), .said("What is this?"))
        #expect(bar.mind.told == [Message(text: "What is this?", picture: sea)])
        #expect(bar.screen.warmed == 2 && bar.state.mode == .thinking)

        bar.think(.saying("The sea. It is "), .saying("calm."))
        #expect(bar.voice.said == ["The sea."] && bar.state.mode == .speaking)
        bar.think(.done)
        #expect(bar.voice.said == ["The sea.", "It is calm."] && bar.state.mode == .speaking)
        bar.voice.onSilence?()
        #expect(bar.state.mode == .listening && bar.state.heard == "What is this?")

        await bar.hear(.said("And now?"))
        #expect(bar.mind.told.last == Message(text: "And now?"))
    }

    @Test func messagesKeepTheirOrderWhenAPictureTakesLonger() async {
        let bar = await Bar()
        bar.screen.views = [.picture(sea), .picture(hill)]
        bar.screen.delay = .milliseconds(30)
        await bar.hear(.said("One."), .said("Two."))
        try? await Task.sleep(for: .milliseconds(60))
        #expect(bar.mind.told == [Message(text: "One.", picture: sea), Message(text: "Two.", picture: hill)])
    }

    @Test func speakingOverTheVoicePausesItUntilTheNewAnswerComes() async {
        let bar = await Bar()
        bar.think(.saying("I will do it now. "), .done)
        await bar.hear(.words("uh"))
        #expect(!bar.voice.isPaused)
        await bar.hear(.words("also open the"))
        #expect(bar.voice.isPaused && bar.voice.hushes == 0 && bar.mind.interrupts == 0 && bar.state.mode == .listening)
        await bar.hear(.said("Also open the calendar."))
        #expect(bar.voice.isPaused && bar.voice.hushes == 0, "nobody knows yet whether it was for Eyeline")
        bar.think(.saying("Okay. "))
        #expect(bar.voice.hushes == 1 && bar.voice.said.last == "Okay.")
        #expect(bar.ears.learned == ["Also open the calendar. true"])
    }

    /// What it does next belongs to its work, and not to what somebody says beside it.
    @Test func itsOwnWorkDoesNotCutItsVoiceOff() async {
        let bar = await Bar()
        await bar.hear(.said("Make the thumbnails."))
        bar.think(.saying("I am opening the folder now. "), .doing("Clicking"))
        await bar.hear(.words("he never came back"), .said("He never came back."))
        bar.think(.doing("Typing"), .doing("Clicking"))
        #expect(bar.voice.hushes == 0 && bar.voice.isPaused)
        #expect(!bar.ears.learned.contains("He never came back. true"), "\(bar.ears.learned)")
        bar.think(.done)
        #expect(bar.voice.hushes == 0 && !bar.voice.isPaused, "it goes on")
    }

    @Test func aVoiceThatEndsWhileItIsPausedDoesNotSilenceTheNextAnswer() async {
        let bar = await Bar()
        bar.think(.saying("Done. "), .done)
        await bar.hear(.words("and then he said"))
        #expect(bar.voice.isPaused)
        bar.voice.onSilence?()
        #expect(!bar.voice.isPaused)
    }

    @Test func saysOnceInAQuietMomentThatItKnowsWhoseItIs() async {
        let bar = await Bar()
        await bar.hear(.said("What is this?"))
        bar.think(.saying("The sea. "))
        await bar.hear(.knowsOwner)
        #expect(bar.voice.said == ["The sea."], "not into an answer")
        bar.think(.done)
        bar.voice.onSilence?()
        #expect(bar.voice.said.count == 2 && bar.voice.said[1].contains("I know your voice now"))
        bar.voice.onSilence?()
        #expect(bar.voice.said.count == 2)
    }

    @Test(arguments: ["Stop, stop!", "stop stop stop", "Okay stop doing that.", "I said stop!", "Wait, wait.", "Stop what you're doing right now.", "Eyeline, stop stop."])
    func stopsAsSoonAsTheWordIsThere(_ text: String) async {
        let bar = await Bar()
        await bar.hear(.said("Make the thumbnails."))
        bar.think(.saying("On it. "), .doing("Clicking"))
        await bar.hear(.words(text))
        #expect(bar.mind.interrupts == 1 && bar.voice.hushes == 1 && bar.state.doing.isEmpty, "not only when the sentence is over")
        #expect(bar.mind.forgets == 1, "and nobody offers what was ready before")
        await bar.hear(.said(text))
        #expect(bar.mind.told.count == 1, "the AI does not get it as an order")
    }

    /// Also a text that is just being typed. The next sentence lets the hands move again before anybody gets it.
    @Test func stopEndsWhatTheHandsAreDoing() async {
        let bar = await Bar()
        await bar.hear(.said("Make the thumbnails."))
        bar.think(.doing("Typing"))
        #expect(bar.hands.order.isEmpty)
        bar.ears.onHeard?(.words("stop"))
        #expect(bar.hands.order == ["halt talk"], "in the same moment")
        await bar.hear(.said("Stop."))
        #expect(!bar.hands.order.contains("lift"))
        await bar.hear(.said("Make only the first one."))
        #expect(bar.hands.order.last == "lift" && bar.mind.told.count == 2)

        bar.think(.done)
        bar.hands.order = []
        await bar.hear(.words("stop stop"))
        #expect(bar.hands.order.contains("halt everything"))
        await bar.hear(.said("Stop, stop!"))
        await bar.pause(after: "Scroll down")
        #expect(bar.hands.order.suffix(2) == ["lift", "act"])
    }

    @Test func doesNotStopForWhatOnlySoundsLikeIt() async {
        for text in ["Don't stop.", "Stop the video", "Never stop doing that", "Go to the bus stop"] { #expect(!meansStop(text), "\(text)") }
    }

    /// Somebody pauses in the middle, and has not finished. An AI that can wait has the sentence already when it ends.
    @Test(arguments: [false, true])
    func whoeverGoesOnAfterAPauseHadNotFinished(canHold: Bool) async {
        let bar = await Bar()
        bar.mind.canHold = canHold
        await bar.pause(after: "Open the calendar")
        await bar.hear(.said("Open the calendar."))
        #expect(bar.mind.told.count == 1)
        await bar.hear(.words("and show me"))
        #expect(bar.mind.interrupts == 1, "nothing has come of the first part yet")
        #expect(bar.mind.forgets == 0, "what was ready is told with the whole of it")
        #expect(bar.state.heard == "Open the calendar, and show me")
        await bar.pause(after: "And show me tomorrow")
        await bar.hear(.said("And show me tomorrow."))
        #expect(bar.mind.told.last?.text.hasPrefix("Open the calendar, and show me tomorrow") == true)
        bar.think(.saying("Here it is. "), .done)
        #expect(bar.voice.said == ["Here it is."])
    }

    @Test func whatItHasBegunOnIsNotJoined() async {
        for thoughts in [[Thought.doing("Clicking")], [.saying("Here it is. "), .done]] {
            let bar = await Bar()
            await bar.hear(.said("Open the calendar."))
            thoughts.forEach { bar.think($0) }
            await bar.hear(.words("and show me"), .said("And show me tomorrow."))
            #expect(bar.mind.told.last?.text == "And show me tomorrow.")
        }
        let busy = await Bar()
        await busy.hear(.said("Make the thumbnails."))
        busy.think(.saying("On it. "), .doing("Clicking"))
        await busy.hear(.said("Also one for Tom."))
        await busy.hear(.words("and for Ana"), .said("And for Ana."))
        #expect(busy.mind.interrupts == 0, "the work goes on")
        #expect(busy.mind.told.dropFirst().map(\.text) == ["Also one for Tom.", "And for Ana."])
    }

    /// It must not wait for the AI, which is still busy with the sentence before.
    @Test func aSimpleOrderSoonAfterASentenceIsDoneAtOnce() async {
        let bar = await Bar()
        await bar.hear(.said("What does this mean?"))
        await bar.pause(after: "Scroll down")
        #expect(bar.hands.did == [.scroll(10)])
        await bar.hear(.said("Scroll down."))
        #expect(bar.hands.did == [.scroll(10)] && bar.mind.told.last?.text == "What does this mean?", "the AI still gets the first one")
        #expect(bar.state.mode == .thinking)

        let hanging = await Bar()
        await hanging.hear(.said("I want you to"))
        await hanging.pause(after: "open Notes")
        await hanging.hear(.said("Open Notes."))
        #expect(hanging.hands.did == [.openApp("Notes")] && hanging.mind.told.count == 1 && hanging.state.mode == .listening, "one order")

        let longer = await Bar()
        await longer.hear(.said("Tell me what is in the"))
        await longer.pause(after: "open Notes")
        await longer.hear(.said("Open notes."))
        #expect(longer.mind.told.last?.text.hasPrefix("Tell me what is in the, open") == true && longer.hands.did.isEmpty)
    }

    /// The AI can make sense of words that are not sure. A click cannot.
    @Test func aGuessStartsNothingByItself() async {
        let bar = await Bar()
        await bar.hear(.words("scroll down"), .guess("Scroll down."))
        #expect(bar.hands.did.isEmpty && bar.mind.told.map(\.text) == ["Scroll down."])
        bar.think(.saying("Scrolling. "), .doing("Scrolling"))
        await bar.hear(.words("stop"), .guess("Stop."))
        #expect(bar.mind.interrupts == 1 && bar.mind.told.count == 1, "a stop always counts")
    }

    /// Somebody asks, and scrolls on while they wait for the answer.
    @Test func aSimpleOrderDoesNotSilenceTheAnswer() async {
        let bar = await Bar()
        await bar.hear(.said("What does this mean?"))
        bar.think(.doing("Looking at the screen"))
        await bar.pause(after: "Scroll down")
        await bar.hear(.said("Scroll down."))
        #expect(bar.hands.did == [.scroll(10)])
        bar.think(.saying("It is an invoice. "), .done)
        #expect(bar.voice.said == ["It is an invoice."])
    }

    @Test func aFilmDoesNotBecomeOneLongSentence() async {
        let bar = await Bar()
        for number in 1...9 { await bar.hear(.words("sentence \(number) of it"), .said("Sentence \(number) of it.")) }
        let told = bar.mind.told.map(\.text)
        #expect(told[3] == "Sentence 1 of it, sentence 2 of it, sentence 3 of it, sentence 4 of it.")
        #expect(told[4] == "Sentence 5 of it." && told.count == 9 && bar.mind.interrupts == 3)
    }

    @Test func anOrderCanBeTakenBackAtOnce() async {
        let bar = await Bar()
        await bar.hear(.said("Open Notes and delete the first one."))
        #expect(bar.hands.did == [.openApp("Notes")])
        await bar.hear(.words("no don't"), .said("No, don't."))
        let last = bar.mind.told.last?.text ?? ""
        #expect(bar.mind.interrupts == 1)
        #expect(last.hasPrefix("No, don't.\n") && last.contains("done for me without you: opened the app Notes"), "\(last)")
    }

    @Test func whatWasDoneForTheFirstPartIsNotDoneAgain() async {
        let bar = await Bar()
        await bar.hear(.said("Scroll down and read it to me."))
        #expect(bar.hands.did == [.scroll(10)])
        await bar.pause(after: "and then go back")
        await bar.hear(.said("And then go back."))
        #expect(bar.hands.did == [.scroll(10)])
        #expect(bar.mind.told.last?.text == "Scroll down and read it to me, and then go back.\n(Already done of this: scrolled down.)")
    }

    @Test func theFirstPartIsNotLostWhenNothingFollows() async {
        let bar = await Bar()
        await bar.hear(.said("Open the calendar."), .words("and"))
        #expect(bar.mind.interrupts == 1)
        bar.talk.toggleMicrophone()
        await bar.rest()
        #expect(bar.mind.told.last?.text == "Open the calendar." && bar.state.mode == .thinking)

        let other = await Bar()
        await other.hear(.said("Open the calendar."))
        await other.hear(.words("Eyeline I'm chatting"), .said("Eyeline, I'm chatting with a neighbour, keep doing your work."))
        #expect(other.state.isAside && other.mind.told.contains { $0.text == "Open the calendar." })
    }

    @Test func aSecondStopEndsTheBackgroundAtOnce() async {
        let bar = await Bar()
        await bar.hear(.said("Make the thumbnails."))
        bar.think(.doing("Clicking"))
        bar.ears.onHeard?(.words("stop"))
        #expect(bar.hands.order == ["halt talk"])
        bar.ears.onHeard?(.words("stop stop"))
        #expect(bar.hands.order == ["halt talk", "halt everything"], "not only when the sentence is over")
        await bar.hear(.said("Stop, stop!"))
        #expect(bar.hands.order.count == 2 && bar.mind.told.count == 1)
    }

    @Test func itsHandsWaitWhileSomebodySpeaks() async {
        let bar = await Bar()
        await bar.hear(.said("Make the thumbnails."))
        bar.think(.doing("Clicking"))
        await bar.hear(.words("no the second"))
        #expect(bar.mind.handsWait == [true] && bar.mind.interrupts == 0)
        await bar.hear(.said("No, the second one first."))
        try? await Task.sleep(for: .milliseconds(30))
        await bar.until { bar.mind.handsWait.count == 2 }
        #expect(bar.mind.told.count == 2 && bar.mind.handsWait == [true, false])
    }

    /// A film, or somebody else in the room.
    @Test func whatWasNotForItOnlyPausesTheVoice() async {
        let bar = await Bar()
        bar.think(.saying("The first leaves at seven. "), .saying("The second at noon. "), .done)
        await bar.hear(.words("he never came back"), .said("He never came back."))
        #expect(bar.voice.isPaused && bar.mind.told.count == 1)
        bar.think(.saying("(nothing)"), .done)
        #expect(!bar.voice.isPaused && bar.voice.hushes == 0 && bar.state.mode == .speaking)
        #expect(bar.state.reply == "The first leaves at seven. The second at noon. ")
        #expect(bar.ears.learned == ["He never came back. false"])

        // The film goes on, and so does the voice. But not over "stop", and not over its name.
        await bar.hear(.words("because of the rain"), .said("Because of the rain."))
        #expect(!bar.voice.isPaused)
        bar.think(.saying("(nothing)"), .done)
        await bar.hear(.words("Eyeline, only the"))
        #expect(bar.voice.isPaused)
        await bar.hear(.said("Eyeline, only the second one."))
        bar.think(.saying("At noon. "), .done)
        #expect(bar.voice.hushes == 1 && bar.voice.said.last == "At noon.")
        await bar.hear(.words("stop"))
        #expect(bar.voice.hushes == 2, "at once")
        await bar.hear(.said("Stop."))
        #expect(bar.voice.hushes == 2)
    }

    @Test func aNoiseThatBecomesNoSentenceOnlyPausesTheVoice() async {
        let bar = await Bar()
        bar.think(.saying("Do you want me to post it? "), .done)
        await bar.hear(.words("and then he said"))
        #expect(bar.voice.isPaused)
        bar.talk.toggleMicrophone()
        #expect(!bar.voice.isPaused && bar.voice.hushes == 0)
    }

    @Test func anInstantCommandLeavesTheVoiceItsSentence() async {
        let bar = await Bar()
        bar.think(.saying("The first leaves at seven. "), .done)
        await bar.pause(after: "Scroll down please")
        #expect(bar.voice.isPaused)
        await bar.hear(.said("Scroll down please."))
        #expect(bar.hands.did == [.scroll(10)] && !bar.voice.isPaused && bar.voice.hushes == 0 && bar.mind.told.isEmpty)
    }

    /// The old answer still comes when the new sentence is over.
    @Test func whatIsSaidIntoAnAnswerWaitsForItsEnd() async {
        let bar = await Bar()
        bar.think(.saying("The first leaves at seven. The sec"))
        await bar.hear(.words("he never came back"), .said("He never came back."))
        #expect(bar.mind.told.isEmpty)
        bar.think(.saying("ond at noon. "), .done)
        try? await Task.sleep(for: .milliseconds(120))
        #expect(bar.mind.told.count == 1)
        bar.think(.saying("(nothing)"), .done)
        #expect(bar.voice.said == ["The first leaves at seven.", "The second at noon."] && !bar.voice.isPaused)
    }

    @Test func theAIHearsWhatCanBeUsedInTheAppInFront() async {
        let bar = await Bar()
        bar.hands.things = Things(app: "Chat", window: "general", elements: [
            Thing(id: 16, role: "textarea", label: "Message", focused: true), Thing(id: 20, role: "button", label: "Send"),
            Thing(id: 21, role: "button", label: "Old", enabled: false), Thing(id: 22, role: "button", label: ""),
        ])
        await bar.hear(.said("Write that the meeting starts at three."))
        let told = bar.mind.told[0].text
        #expect(told.hasPrefix("Write that the meeting starts at three.\n("))
        #expect(told.contains("app \"Chat\"") && told.contains("16 textarea \"Message\", focused | 20 button \"Send\""))
        #expect(!told.contains("Old") && !told.contains("22"))
        bar.think(.done)
        await bar.hear(.said("What time is it?"))
        #expect(bar.mind.told[1].text == "What time is it?" && bar.hands.looks == 1, "a question needs no buttons")
        // An app that takes long to answer holds nobody up.
        bar.think(.done)
        bar.hands.lookDelay = .seconds(5)
        await bar.hear(.said("Write it again."))
        try? await Task.sleep(for: .milliseconds(700))
        #expect(bar.mind.told.count == 3)
    }

    @Test func aResultFromTheBackgroundIsSpokenAfterTheVoiceWasSpokenOver() async {
        let bar = await Bar()
        bar.think(.saying("It runs. "), .done)
        await bar.hear(.words("thanks a lot"), .said("Thanks a lot."))
        bar.think(.saying("It is finished. "), .done)
        #expect(bar.voice.said.last == "It is finished.")
    }

    @Test func halfAWordFromACutAnswerIsNotSpoken() async {
        let bar = await Bar()
        bar.screen.delay = .milliseconds(30)
        bar.think(.saying("I will now exp"))
        await bar.hear(.said("Wait, open Safari."))
        bar.think(.saying("lain ho"))
        try? await Task.sleep(for: .milliseconds(60))
        bar.think(.saying("Opening Safari."), .done)
        #expect(bar.voice.said == ["Opening Safari."] && bar.state.reply == "Opening Safari. ")
    }

    @Test func itDoesNotAnswerItsOwnVoice() async {
        let bar = await Bar()
        bar.think(.saying("Do you want me to post it? "), .done)
        await bar.hear(.words("want me to"), .said("want me to post it"))
        bar.voice.onSilence?()
        await bar.hear(.said("you want me to post it"))
        #expect(bar.voice.hushes == 0 && bar.mind.told.isEmpty)
        await bar.hear(.said("Yes, post it."))
        #expect(bar.mind.told.map(\.text) == ["Yes, post it."])
    }

    @Test func stopEndsTheVoiceAndTheWork() async {
        let bar = await Bar()
        await bar.hear(.said("Post it."))
        bar.think(.saying("Posting. "), .doing("Clicking"))
        await bar.hear(.words("stop"), .said("Stop!"))
        #expect(bar.voice.hushes == 1 && bar.mind.interrupts == 1 && bar.mind.told.count == 1)
        #expect(bar.state.mode == .listening && bar.state.doing.isEmpty)
    }

    @Test func stopAlsoHoldsBackAMessageThatHasNotLeft() async {
        let bar = await Bar()
        bar.screen.delay = .milliseconds(300)
        await bar.hear(.said("Delete it."))
        bar.talk.stop()
        try? await Task.sleep(for: .milliseconds(500))
        #expect(bar.mind.told.isEmpty)
    }

    @Test func wordsThatWereNotMeantForItGetNoAnswer() async {
        let bar = await Bar()
        bar.think(.saying("Done. "), .done)
        bar.voice.onSilence?()
        await bar.hear(.said("Mum, dinner is ready."))
        bar.think(.saying("(noth"), .saying("ing)"), .done)
        #expect(bar.voice.said == ["Done."] && bar.state.reply == "Done. " && bar.state.mode == .listening)
        bar.think(.saying("("), .saying("Almost) there. "))
        #expect(bar.voice.said.last == "(Almost) there.")
    }

    @Test func aQuestionWaitsForAClickAndIsAskedAloud() async {
        let bar = await Bar()
        bar.think(.asks(id: "a", what: "Run a command"), .asks(id: "b", what: "Change a file"))
        let first = BarState.Question(id: "a", text: "Run a command")
        #expect(bar.state.mode == .asking && bar.state.question == first && bar.voice.said.count == 2)
        await bar.hear(.said("Yes."))
        #expect(bar.mind.answers.isEmpty && bar.mind.told.isEmpty && bar.voice.said.last == "Please press Allow.")
        await bar.lookAtTheQuestion()
        bar.talk.answer(first, allow: false)
        bar.talk.answer(first, allow: true)
        #expect(bar.mind.answers == ["a false"] && bar.state.question?.id == "b")
        bar.think(.askedNoMore(id: "b"))
        #expect(bar.state.question == nil)
    }

    @Test func theMicrophoneCanBeClosedAndTypingStillWorks() async {
        let bar = await Bar()
        bar.talk.toggleMicrophone()
        #expect(!bar.ears.isOpen && bar.state.mode == .muted)
        bar.talk.send(" Hello \n")
        bar.talk.send("  ")
        await bar.rest()
        #expect(bar.mind.told.map(\.text) == ["Hello"])
        bar.talk.toggleMicrophone()
        await bar.rest()
        #expect(bar.ears.isOpen && bar.state.hears)
    }

    @Test func theAppInFrontIsReadyBeforeTheFirstWordAndOnlyWhileTheMicrophoneIsOpen() async {
        let bar = await Bar()
        #expect(bar.hands.staysReady && bar.hands.timesReady == 0)
        bar.ears.onFlow?(.begins)
        #expect(bar.hands.timesReady == 1 && bar.hands.looks == 0)
        bar.talk.toggleMicrophone()
        #expect(!bar.hands.staysReady)
    }

    @Test func aScreenThatCannotBeSeenIsSaidAtOnce() async {
        let bar = await Bar()
        #expect(bar.state.problem == nil)
        bar.screen.trouble = "Switch on Eyeline."
        bar.talk.begin()
        await bar.rest()
        #expect(bar.state.problem == "Switch on Eyeline." && bar.mind.told.isEmpty && bar.state.hears)
        // It is still so.
        bar.talk.retry()
        #expect(bar.state.problem == nil)
        await bar.rest()
        #expect(bar.state.problem == "Switch on Eyeline.")
        bar.screen.trouble = nil
        bar.talk.retry()
        await bar.rest()
        #expect(bar.state.problem == nil)
        // Or the next picture shows that it is over.
        bar.screen.trouble = "Switch on Eyeline."
        bar.talk.begin()
        await bar.rest()
        bar.screen.views = [.picture(sea)]
        bar.talk.send("What is this?")
        await bar.rest()
        #expect(bar.state.problem == nil && bar.mind.told.last?.picture == sea)
    }

    @Test func oneClickSignsInAndWhatWasSaidIsNotLost() async {
        let bar = await Bar()
        var others = 0
        bar.talk.onSignedOut = { others += 1 }
        bar.think(.signedOut)
        #expect(bar.state.signIn == .needed && bar.state.problem == "You are signed out of Claude." && others == 1, "\(bar.state.problem ?? "")")
        bar.talk.signIn()
        await bar.rest()
        #expect(bar.state.signIn == .waiting && bar.mind.pages == 1 && bar.mind.starts == 1)
        // They say something while the page is open. It opens no second one, and starts nothing that has to fail.
        await bar.hear(.said("What is on my calendar?"))
        await bar.rest()
        #expect(bar.state.signIn == .waiting && bar.mind.pages == 1 && bar.mind.starts == 1 && bar.mind.told.isEmpty)

        bar.mind.approve(true)
        await bar.rest()
        #expect(bar.state.signIn == .no && bar.state.problem == nil && bar.mind.starts == 2)
        #expect(bar.mind.told.map(\.text) == ["What is on my calendar?"])
    }

    @Test func whoeverDoesNotSignInCanTryAgain() async {
        let bar = await Bar()
        bar.think(.signedOut)
        bar.talk.signIn()
        await bar.rest()
        bar.talk.cancelSignIn()
        await bar.rest()
        #expect(bar.state.signIn == .needed && bar.state.problem == "You are signed out of Claude.")
        bar.talk.signIn()
        await bar.rest()
        bar.mind.approve(false)
        await bar.rest()
        #expect(bar.state.signIn == .needed && bar.state.problem?.hasPrefix("That did not work.") == true && bar.mind.starts == 1)
        // Any other problem is none of the login.
        bar.think(.failed("No connection"))
        #expect(bar.state.signIn == .no && bar.state.problem == "No connection")
    }

    @Test func problemsAreShownAndCanBeTriedAgain() async {
        let bar = await Bar()
        bar.think(.background([Errand(id: "1", name: "Look it up")]), .failed("You are not logged in."))
        #expect(bar.state.problem == "You are not logged in." && bar.state.tasks.isEmpty)
        bar.talk.retry()
        #expect(bar.state.problem == nil && bar.mind.starts == 2 && bar.state.mode == .waking)

        bar.think(.ready)
        bar.screen.views = [.failed("Paused."), .picture(sea)]
        await bar.hear(.said("Look."))
        #expect(bar.state.problem == "Paused." && bar.mind.told.last?.text.contains("no picture") == true)
        await bar.hear(.said("And now?"))
        #expect(bar.state.problem == nil && bar.mind.told.last?.picture == sea)
    }

    @Test func aRefusedMicrophoneIsExplained() async {
        let bar = await Bar()
        bar.talk.toggleMicrophone()
        bar.ears.refusal = CocoaError(.userCancelled)
        bar.talk.toggleMicrophone()
        await bar.rest()
        #expect(!bar.state.hears && bar.state.problem != nil && bar.state.mode == .muted)
    }

    @Test func aClickMeantForSomethingElseAnswersNoQuestion() async {
        let bar = await Bar()
        bar.think(.asks(id: "a", what: "Run a command"), .asks(id: "b", what: "Delete a file"))
        bar.talk.answer(bar.state.question!, allow: true)
        #expect(bar.mind.answers.isEmpty && bar.state.questionIsNew)
        await bar.lookAtTheQuestion()
        // A double click: the second question comes up under the pointer.
        bar.talk.answer(bar.state.question!, allow: true)
        bar.talk.answer(bar.state.question!, allow: true)
        #expect(bar.mind.answers == ["a true"] && bar.state.question?.id == "b")
    }

    @Test func aSpokenNoAnswersTheQuestionAndStopDeniesThemAll() async {
        let bar = await Bar()
        await bar.hear(.said("Tidy up."))
        bar.think(.asks(id: "a", what: "Delete a file"), .asks(id: "b", what: "Run a command"), .asks(id: "c", what: "x"))
        bar.voice.onSilence?()
        await bar.hear(.said("No, don't do that."))
        #expect(bar.mind.answers == ["a false"] && bar.mind.told.count == 1)
        await bar.hear(.said("Stop."))
        #expect(bar.mind.answers == ["a false", "b false", "c false"] && bar.state.question == nil)
        #expect(bar.mind.interrupts == 1)
    }

    @Test func aMutedMicrophoneStaysOff() async {
        let bar = await Bar()
        bar.talk.toggleMicrophone()
        bar.think(.failed("Limit reached."))
        bar.talk.send("Are you there?")
        await bar.rest()
        bar.think(.failed("Limit reached."))
        bar.talk.retry()
        await bar.rest()
        #expect(!bar.ears.isOpen && !bar.state.hears && bar.mind.starts == 3)
    }

    @Test func whatCouldNotBeAnsweredIsSaidAgain() async {
        let bar = await Bar()
        bar.screen.delay = .milliseconds(30)
        await bar.hear(.said("What is this?"))
        bar.think(.failed("No connection."))
        try? await Task.sleep(for: .milliseconds(60))
        #expect(bar.mind.told.isEmpty && bar.state.mode == .listening && bar.screen.forgotten > 0)
        bar.talk.retry()
        await bar.rest()
        #expect(bar.mind.told.map(\.text) == ["What is this?"] && bar.state.problem == nil)
        bar.think(.ready, .saying("The sea."), .done, .failed("Gone."))
        bar.talk.retry()
        await bar.rest()
        #expect(bar.mind.told.count == 1 && bar.mind.starts == 3)
    }

    /// "It has stopped by itself. Try again." Whoever says that instead of pressing it means what they had ordered. A new start has never
    /// heard of it, and would get two words without any sense.
    @Test(arguments: [
        ("Try again.", true), ("Can you please try it again?", true), ("Come on.", true), ("Make the list of the invoices!", true),
        ("Are you still at it?", true), ("Open the letter.", false), ("What does the red card mean?", false),
        ("Make the list again, but of the letters.", false),
    ])
    func whoeverSaysTryAgainGetsWhatHadFailed(said: String, isAgain: Bool) async {
        let bar = await Bar(), order = "Make a list of the invoices."
        await bar.hear(.said(order))
        bar.think(.failed("It has stopped by itself. Try again."))
        await bar.hear(.words(said), .said(said))
        bar.think(.ready)
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.told.map(\.text) == [order, isAgain ? order : said] && bar.state.problem == nil)
    }

    /// The page to sign in is open, and they are impatient.
    @Test func whatWaitsForTheSignInIsNotForgottenForAComeOn() async {
        let bar = await Bar(), order = "Make a list of the invoices."
        await bar.hear(.said(order))
        bar.think(.signedOut)
        bar.talk.signIn()
        await bar.hear(.words("Come on"), .said("Come on."))
        #expect(bar.mind.told.count == 1 && bar.mind.starts == 1)
        bar.mind.approve(true)
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.told.map(\.text) == [order, order])
    }

    /// Its first step would wait for the end of a sentence that is long over, and "Clicking" would stand there until they speak once more.
    @Test(arguments: [false, true]) func afterAFailureNoStepWaitsForTheSentenceThatWasSpokenThen(isEarly: Bool) async {
        let bar = await Bar()
        if isEarly {
            // The AI has got it in the pause.
            bar.mind.canHold = true
            await bar.pause(after: "Open the letter")
            #expect(bar.mind.isHolding)
        } else {
            await bar.hear(.said("Look up when the meeting begins."))
            bar.think(.doing("Reading a web page"))
            await bar.hear(.words("Open the letter"))
            #expect(bar.mind.handsWait == [true])
        }
        bar.think(.failed("No connection."))
        await bar.hear(.said("Open the letter."))
        bar.think(.ready, .doing("Clicking"))
        await bar.until { bar.mind.handsWait.last != true }
        #expect(bar.mind.told.last?.text.hasPrefix("Open the letter.") == true)
        #expect(bar.mind.handsWait.last != true && !bar.mind.isHolding)
    }

    @Test func anAIThatIsNotThereLeavesNothingThinking() async {
        let bar = await Bar()
        bar.mind.refusal = "Claude Code is not installed."
        bar.think(.failed("It ended."))
        await bar.hear(.said("Hello?"))
        #expect(bar.state.mode == .listening && bar.state.problem == "Claude Code is not installed.")
        #expect(bar.mind.told.isEmpty)
    }

    @Test func stopReachesWorkThatBeganAfterTheLastAnswerEnded() async {
        let bar = await Bar()
        bar.screen.delay = .milliseconds(30)
        bar.think(.saying("Nearly "))
        await bar.hear(.said("Delete the mail."))
        bar.think(.done)
        #expect(bar.state.mode != .listening)
        try? await Task.sleep(for: .milliseconds(60))
        await bar.hear(.said("Stop."))
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 1)
    }

    @Test func stopHoldsBackEveryMessageThatWaits() async {
        let bar = await Bar()
        bar.screen.delay = .milliseconds(80)
        bar.screen.views = [.failed("Paused."), .same]
        await bar.hear(.said("One."), .said("Two."))
        await bar.hear(.said("Stop."))
        try? await Task.sleep(for: .milliseconds(120))
        #expect(bar.mind.told.isEmpty && bar.state.problem == nil && bar.state.mode == .listening)
        await bar.hear(.said("Three."))
        #expect(bar.mind.told.map(\.text) == ["Three."])
    }

    @Test func aStopIsForTheTasksInTheBackgroundWhenNothingElseGoesOn() async {
        let bar = await Bar()
        bar.think(.background([Errand(id: "kim", name: "Write to Kim"), Errand(id: "k7", name: "Waiting")]))
        bar.talk.stopTask("k7")
        #expect(bar.mind.stopped == ["k7"], "the others go on")
        await bar.hear(.said("Cancel that."))
        #expect(bar.mind.stopped == ["k7", "kim", "k7"] && bar.mind.interrupts == 0)
        #expect(bar.mind.told.map(\.text) == ["Cancel that.\n(All that went on in the background has just been stopped.)"])
        bar.think(.saying("It is a long story. "), .done)
        await bar.hear(.words("stop"), .said("Stop."))
        // This was for the voice alone.
        #expect(bar.mind.told.count == 1 && bar.voice.hushes == 1)
    }

    @Test func aResultWaitsUntilThePersonHasFinishedSpeaking() async {
        let bar = await Bar()
        await bar.hear(.words("and what about"))
        bar.think(.saying("The search is done. "), .done)
        #expect(bar.voice.said.isEmpty)
        await bar.hear(.said("And what about Ana?"))
        #expect(bar.voice.said == ["The search is done."] && bar.mind.told.count == 1)

        bar.voice.onSilence?()
        await bar.hear(.words("one more"))
        bar.think(.saying("Another one. "), .done)
        bar.talk.toggleMicrophone()
        #expect(bar.voice.said.last == "Another one.")
    }

    @Test func aResultIsSpokenAfterAnAnswerWasStopped() async {
        let bar = await Bar()
        bar.think(.saying("A long story. "))
        await bar.hear(.words("stop"), .said("Stop."))
        bar.think(.saying("Your search is done. "), .done)
        #expect(bar.voice.said == ["A long story.", "Your search is done."])
    }

    @Test func itKnowsAllThatItsVoiceSaid() async {
        let bar = await Bar()
        bar.think(.saying("Done. "), .done)
        await bar.hear(.words("done"), .said("Done."))
        bar.think(.asks(id: "a", what: "Run a command"))
        await bar.hear(.words("I need your"), .said("I need your OK for this."))
        #expect(bar.mind.told.isEmpty && bar.voice.hushes == 0)
        // An answer in the same words, begun after the voice had ended.
        bar.think(.askedNoMore(id: "a"), .saying("Should I send it or save it? "), .done)
        bar.voice.onSilence?()
        try? await Task.sleep(for: .milliseconds(1050))
        await bar.hear(.words("send it"), .said("Send it."))
        #expect(bar.mind.told.map(\.text) == ["Send it."])
    }

    @Test func aPromptForTheMicrophoneIsNotOpenedTwice() async {
        let bar = await Bar()
        bar.talk.toggleMicrophone()
        bar.ears.delay = .milliseconds(30)
        bar.ears.refusal = CocoaError(.userCancelled)
        bar.talk.toggleMicrophone()
        bar.talk.toggleMicrophone()
        try? await Task.sleep(for: .milliseconds(60))
        #expect(!bar.state.hears && bar.ears.opened == 2)
    }

    @Test func closingEndsEverything() async {
        let bar = await Bar()
        var closed = false
        bar.talk.onQuit = { closed = true }
        bar.talk.quit()
        #expect(closed && !bar.mind.isRunning && !bar.ears.isOpen)
    }
}
