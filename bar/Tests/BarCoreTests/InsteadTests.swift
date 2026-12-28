import Foundation
import Testing

@testable import BarCore

/// What goes on for the sentence before when they say something else: a watch, a wait for a button, a step in which the engine presses
/// what appears.
@MainActor struct InsteadTests {
    private static let job = "Open the video and skip the ad when it comes."
    private static func wait(_ milliseconds: Int) async { try? await Task.sleep(for: .milliseconds(milliseconds)) }

    /// The AI has pressed something, and now it waits for the next thing to come. `order` tells what the engine and the AI got since.
    private func atWork() async -> Bar {
        let bar = await Bar()
        await bar.hear(.said(Self.job))
        bar.think(.doing("Clicking"))
        bar.mind.onTold = { [hands = bar.hands] in hands.order.append("told") }
        #expect(bar.mind.told.count == 1)
        return bar
    }

    // MARK: They begin to speak

    @Test func withTheirFirstWordTheEngineHearsThatTheySpeakAndTwiceASecondWhileTheyDo() async {
        let bar = await atWork(), words = "now open the other one with the blue door".split(separator: " ")
        for count in 1...4 { await bar.hear(.words(words.prefix(count).joined(separator: " "))) }
        #expect(bar.hands.speaks == 1 && bar.mind.handsWait == [true], "and its hands wait since then")
        await Self.wait(500)
        for count in 5...7 { await bar.hear(.words(words.prefix(count).joined(separator: " "))) }
        #expect(bar.hands.speaks == 2)
        // The next sentence is a new one.
        await Self.wait(500)
        await bar.hear(.said("Now open the other one with the blue door."))
        await bar.until { bar.mind.told.count == 2 }
        bar.think(.doing("Clicking"))
        await bar.hear(.words("and"))
        #expect(bar.hands.speaks == 3)
    }

    /// The engine takes them to speak for a second after it has heard so, and "come on" is over sooner. The next watch would end with that.
    @Test func itsHandsGoOnOnlyWhenTheEngineKnowsThatTheyHaveFinished() async {
        let bar = await atWork()
        bar.talk.speaksFor = .seconds(1)
        bar.ears.onHeard?(.words("come on"))
        await Self.wait(500)
        await bar.hear(.said("Come on!"))
        #expect(bar.voice.said == ["Still on it."] && bar.mind.handsWait == [true])
        await bar.until { bar.mind.handsWait.count == 2 }
        #expect(bar.mind.handsWait == [true, false])
        // They speak again before that.
        await bar.hear(.words("hurry"), .said("Hurry up!"))
        await bar.hear(.words("please hurry"))
        await Self.wait(1300)
        #expect(bar.mind.handsWait.last == true)
    }

    @Test func itHearsNothingOfThatWhenNothingGoesOnOrSomebodyElseIsMeant() async {
        let idle = await Bar()
        await idle.hear(.words("open the letter"), .said("Open the letter."))
        idle.think(.doing("Clicking"), .done)
        await idle.hear(.words("thanks a lot"))
        #expect(idle.hands.speaks == 0, "nothing goes on")

        let bar = await atWork()
        bar.talk.setAside(true)
        await bar.hear(.words("did you see the match"), .said("Did you see the match?"))
        #expect(bar.hands.speaks == 0, "they talk to a friend")
        await bar.hear(.words("Eyeline open the mail"))
        #expect(bar.hands.speaks == 1)
    }

    /// "Still on it." must not end what it is still on. The ear gives the words one by one, and the first of them says little.
    @Test func itsOwnVoiceEndsNothing() async {
        let bar = await atWork()
        await bar.hear(.words("is it done"), .said("Is it done?"))
        #expect(bar.voice.said == ["Still on it."] && bar.hands.speaks == 1)
        for words in ["Still", "Still on", "Still on it"] { await bar.hear(.words(words)) }
        await bar.hear(.said("Still on it."))
        await bar.until { bar.mind.handsWait.count == 2 }
        #expect(bar.hands.speaks == 1 && bar.mind.handsWait == [true, false])
        // They say something themselves meanwhile.
        await Self.wait(500)
        await bar.hear(.words("Still"), .words("Still no"))
        #expect(bar.hands.speaks == 2)
        // A stop counts whatever it says.
        let other = await atWork()
        other.think(.saying("Stop is the red button. "))
        await other.hear(.words("Stop"))
        #expect(other.mind.interrupts == 1)
    }

    // MARK: They have said something else

    @Test func aNewOrderEndsTheOldWorkBeforeTheAIHearsIt() async {
        let bar = await atWork()
        // It takes the engine a moment, and the picture too.
        (bar.screen.delay, bar.hands.liftDelay) = (.milliseconds(150), .milliseconds(150))
        await bar.hear(.words("open my mail"), .said("Open my mail instead."))
        #expect(bar.hands.order.isEmpty, "not before it can be told, or the AI goes on alone")
        await bar.until { !bar.hands.order.isEmpty }
        #expect(bar.hands.order == ["break off"] && bar.mind.handsWait == [true], "nothing of the old work begins meanwhile")
        await bar.until { bar.mind.handsWait.count == 2 }
        #expect(bar.hands.order == ["break off", "told"] && bar.mind.handsWait == [true, false])
        // One that is typed counts like any other.
        bar.think(.doing("Clicking"))
        bar.talk.send("Close it")
        await bar.until { bar.mind.told.count == 3 }
        #expect(bar.hands.order == ["break off", "told", "break off", "told"])
    }

    /// The AI goes on with what it does, and nobody has said that it shall not.
    @Test(arguments: [
        "Come on.", "Hello?", "Is it done?", "Okay.", "Thank you.", "What does it cost?", "And then close it.", "Go on.", "Tell me what it costs.",
        "He never came back.", "Don't stop.", "No, keep going.", "Take your time.", "Not yet.", "No, thanks.", "Let's go!", "Work faster!",
    ]) func whatIsNoOtherOrderEndsNothing(said: String) async {
        let bar = await atWork()
        await bar.hear(.words(said), .said(said))
        await Self.wait(40)
        #expect(!bar.hands.order.contains("break off"))
    }

    @Test(arguments: [
        "No, the blue one.", "Don't open it.", "Not that one.", "Eyeline, open the mail.", "Can you close it?", "No.", "Actually, open my mail.",
        "No open my mail.", "Never mind, open my mail.", "Good, now open my mail.",
    ])
    func aNoEndsItLikeAnotherOrder(said: String) async {
        let bar = await atWork()
        // While nobody is asked, a mere no goes another way.
        bar.talk.setWorksAlone(true)
        await bar.hear(.words(said), .said(said))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.hands.order == ["break off", "told"])
    }

    /// Perhaps it was said in a film. And who turns to a friend wants the work to go on.
    @Test func aSentenceForSomebodyElseEndsNothing() async {
        let film = await Bar()
        film.talk.staysNear = .zero
        film.talk.setSaving(.always)
        await film.hear(.said(Self.job))
        film.think(.doing("Clicking"))
        await film.hear(.words("don't open"), .said("Don't open it!"))
        await film.until { film.mind.told.count == 2 }
        #expect(film.mind.told.last?.text.contains("does not sound like an order") == true && !film.hands.order.contains("break off"))

        let bar = await atWork(), said = "Make the thumbnails while I talk to Sam, don't listen to us."
        await bar.hear(.words(said), .said(said))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.state.isAside && bar.hands.order == ["told"])
    }

    /// Nothing doubts the first one while the AI is at work.
    @Test(arguments: ["No, he never came back.", "No, that's not true.", "Not yet.", "But they said it was over."], [Saving.never, .always])
    func norDoesTheFirstOneOfAFilm(said: String, saving: Saving) async {
        let bar = await Bar()
        bar.talk.setSaving(saving)
        await bar.hear(.said(Self.job))
        bar.think(.doing("Watching the screen"))
        await bar.hear(.words(said), .said(said))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.told.last?.text == said && !bar.hands.order.contains("break off"))
    }

    @Test func nothingIsEndedWhereNothingGoesOn() async {
        let idle = await atWork()
        idle.think(.saying("It is gone. "), .done)
        idle.voice.onSilence?()
        await idle.hear(.words("open my mail"), .said("Open my mail."))
        await idle.until { idle.mind.told.count == 2 }
        #expect(idle.hands.order == ["told"])
        // What they order themselves while the AI works leaves that alone.
        let bar = await atWork()
        await bar.pause(after: "Scroll down")
        await bar.hear(.said("Scroll down."))
        #expect(bar.hands.order == ["act"] && bar.mind.told.count == 1)
    }

    /// The eye's own steps end with the work of the AI, so none of them may be under way.
    @Test func itNeverEndsWhatBelongsToTheNewSentence() async {
        let bar = await atWork()
        bar.hands.delay = .milliseconds(200)
        await bar.hear(.said("Scroll down and write to Kim."))
        await Self.wait(60)
        #expect(bar.hands.order == ["act"])
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.hands.order == ["act", "break off", "told"])

        // It is under way when the picture for the sentence before has come.
        let other = await atWork()
        (other.screen.delay, other.hands.delay) = (.milliseconds(200), .milliseconds(600))
        await other.hear(.said("Write to Kim."))
        await other.pause(after: "Scroll down")
        await Self.wait(400)
        #expect(!other.hands.order.contains("break off"))
    }

    @Test func aStopMeanwhileStaysAStop() async {
        let bar = await atWork()
        bar.hands.liftDelay = .milliseconds(100)
        bar.ears.onHeard?(.said("Open my mail."))
        await bar.until { bar.hands.order == ["break off"] }
        await bar.hear(.words("stop"), .said("Stop."))
        await Self.wait(200)
        #expect(bar.hands.order == ["break off", "halt talk"] && bar.mind.told.count == 1, "and the AI hears of neither")
        await bar.hear(.said("Open the letter."))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.hands.order.dropFirst(2) == ["lift", "told"])
    }

    @Test func anEngineThatSaysNothingHoldsNobodyUp() async {
        let bar = await atWork()
        bar.hands.lifts = false
        await bar.hear(.said("Open my mail."))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.hands.order == ["break off", "told"])
        // The next sentence makes sure that the hands may move.
        bar.hands.lifts = true
        bar.think(.doing("Clicking"), .done)
        await bar.hear(.said("Close it."))
        await bar.until { bar.mind.told.count == 3 }
        #expect(bar.hands.order.dropFirst(2) == ["lift", "told"])
    }

    @Test func knowsWhatTakesThePlaceOfTheWork() {
        for said in [
            "Open my mail.", "Now open the mail instead.", "Okay, close it.", "Could you please turn it off?", "I want you to write to Kim.",
            "Let's play the other one.", "Show me the calendar.", "No, no, the other one!", "Don't send it.", "Do not send it.", "No, don't.",
            "Hey Eyeline, search for cats.", "এটা খোলো", "Go back.", "Make it bigger.", "Start the second one.", "Take that one.",
            // They change their mind.
            "Actually, open my mail.", "Wait, open my mail.", "Wait a second, open my mail first.", "No open my mail",
            "No I said open the mail", "I said open the mail.", "Oh, open the mail.", "Never mind, open my mail.",
            "Never mind that, open my mail.", "Forget it, open the mail.", "Forget the game.", "Cancel that, open the mail.",
            "Hold on, open the mail.", "Sorry, the blue one.", "I meant the other one.", "No, look at the left one.", "No, tell me the time.",
            "Forget it.", "No.", "Actually, no.",
            // They are content, and now they want something else.
            "Good, now open my mail.", "Great. Open my mail.", "Thank you, now close it.", "All right, now close it.",
            "That's enough, go back.",
        ] {
            #expect(Aside.replaces(said), "\(said)")
        }
        for said in [
            "And open the mail.", "Then close it.", "Also write to Kim.", "Thanks, and now open the mail.", "What is this?",
            "Can you tell me what it costs?", "Tell me when it is ready.", "Is this the right one?", "Yes, please.", "Okay, thank you.",
            "Go on.", "Go ahead.", "Keep going.", "Continue.", "Eyeline, what does this mean?", "The second one was nicer.", "Eyeline?", "",
            // It is to go on.
            "Don't stop.", "No, don't stop!", "Don't give up.", "No, keep going.", "No, continue.", "No, go on.", "No, that's fine.",
            "No, thanks.", "Never mind, that's good.", "Take your time.", "Take it easy.", "Not yet.", "No, not yet.",
            // Or faster.
            "Let's go!", "Go!", "Go for it!", "Work faster.", "Start already!", "Make it quick.", "Finish it.", "Make sure it is saved.",
            // A film, or friends.
            "No, he never came back.", "No, that's not true.", "No, the kids are asleep.", "Not that I know of.", "Actually, she likes it.",
            "Don't say that.", "Do nothing.", "Oh no!", "Sorry.",
            // The words of an order are none here.
            "No answer yet.", "Good work!", "Nice find.",
        ] {
            #expect(!Aside.replaces(said), "\(said)")
        }
    }
}
