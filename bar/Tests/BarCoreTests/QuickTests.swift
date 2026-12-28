import Foundation
import Testing

@testable import BarCore

/// What happens at once, without the AI.
@MainActor struct ReactionsTests {
    @Test func nothingIsDoneWhileThePersonStillSpeaks() async {
        let bar = await Bar()
        bar.hands.things = Things(app: "Mail", elements: [Thing(id: 1, role: "button", label: "Archive", w: 9, h: 9)])
        for said in ["Open Notes and write", "Scroll down and then", "Click archive and open", "Go back and open Slack"] {
            await bar.hear(.words(said))
            bar.ears.onFlow?(.breath(said))
            await bar.rest()
        }
        #expect(bar.hands.did.isEmpty && bar.state.doing.isEmpty && bar.mind.told.isEmpty)
        await bar.pause(after: "Scroll down")
        #expect(bar.hands.did == [.scroll(10)], "but at once when they pause")
    }

    @Test func anAppOpensAsSoonAsThePersonPauses() async {
        let bar = await Bar()
        await bar.hear(.words("Open"), .words("Open Notes"))
        #expect(bar.hands.did.isEmpty, "it can become another name")
        bar.ears.onFlow?(.breath("Open Notes"))
        await bar.rest()
        #expect(bar.hands.did.isEmpty, "they may only be breathing")
        bar.ears.onFlow?(.pause("Open Notes"))
        await bar.rest()
        #expect(bar.hands.did == [.openApp("Notes")] && bar.state.doing == "Opening Notes")
        await bar.hear(.said("Open notes."))
        #expect(bar.mind.told.isEmpty && bar.voice.said.isEmpty && bar.state.mode == .listening)

        await bar.hear(.words("What is this"), .said("What is this?"))
        #expect(bar.mind.told.count == 1 && bar.mind.told[0].text.hasPrefix("What is this?\n"))
        #expect(bar.mind.told[0].text.contains("opened the app Notes"))
        bar.think(.done)
        await bar.hear(.said("And this?"))
        #expect(bar.mind.told.last?.text == "And this?")
    }

    @Test func theRestOfASentenceGoesToTheAIWithWhatIsDone() async {
        let bar = await Bar()
        await bar.hear(.words("Open Notes and"), .words("Open Notes and right"), .words("Open Notes and write hello"))
        #expect(bar.hands.did.isEmpty, "they still speak")
        // Heard once more, with another comma.
        await bar.hear(.said("Open Notes, and write hello."))
        #expect(bar.hands.did == [.openApp("Notes")] && bar.mind.told.count == 1)
        #expect(bar.mind.told[0].text == "Open Notes, and write hello.\n(Already done of this: opened the app Notes.)")
    }

    @Test func aTypedCommandIsJustAsQuick() async {
        let bar = await Bar()
        bar.talk.send("scroll down")
        await bar.rest()
        #expect(bar.hands.did == [.scroll(10)] && bar.mind.told.isEmpty)
    }

    @Test func whatIsNotAllowedIsSaidInOneSentence() async {
        let bar = await Bar()
        bar.hands.outcome = .refused("Clicking is switched off.")
        await bar.pause(after: "Scroll down")
        #expect(bar.voice.said.isEmpty, "not while they speak")
        await bar.hear(.said("Scroll down."))
        #expect(bar.voice.said == ["Clicking is switched off."] && bar.state.reply == "Clicking is switched off.")
        #expect(bar.mind.told.isEmpty)
    }

    @Test func theAITakesOverWhatDidNotWork() async {
        let bar = await Bar()
        bar.hands.outcome = .failed("no such app")
        await bar.pause(after: "Open Slack")
        await bar.hear(.said("Open Slack."))
        #expect(bar.hands.did.count == 1 && bar.mind.told.count == 1)
        #expect(bar.mind.told[0].text.contains("did not work: no such app"))
    }

    @Test func nobodyLooksAtTheScreenBeforeSomebodySpeaksOfIt() async {
        let bar = await Bar()
        bar.hands.things = Things(app: "Mail", elements: [Thing(id: 1, role: "button", label: "Archive", w: 9, h: 9)])
        await bar.hear(.level(0.1), .level(0))
        bar.ears.onFlow?(.begins)
        await bar.pause(after: "I think the archive is full")
        await bar.hear(.said("I think the archive is full."))
        #expect(bar.hands.looks == 0 && bar.hands.did.isEmpty)
        await bar.pause(after: "Click on archive")
        #expect(bar.hands.looks == 1 && bar.hands.did.count == 1)
    }

    @Test func itClicksOnlyWhatIsStillThere() async {
        let bar = await Bar()
        let archive = Thing(id: 1, role: "button", label: "Archive", x: 5, w: 9, h: 9)
        bar.hands.things = Things(app: "Mail", elements: [archive])
        await bar.hear(.words("Click on"))
        try? await Task.sleep(for: .milliseconds(600))
        bar.hands.things = Things(app: "Mail", elements: [Thing(id: 1, role: "button", label: "Delete", x: 5, w: 9, h: 9)])
        await bar.pause(after: "Click on archive")
        #expect(bar.hands.did.isEmpty)
        await bar.hear(.said("Click on archive."))
        #expect(bar.hands.did.isEmpty && bar.mind.told.count == 1)

        bar.think(.done)
        var moved = archive
        moved.x = 50
        bar.hands.things = Things(app: "Mail", elements: [archive])
        await bar.hear(.words("Click on"))
        try? await Task.sleep(for: .milliseconds(600))
        bar.hands.things = Things(app: "Mail", elements: [moved])
        await bar.pause(after: "Click on archive")
        #expect(bar.hands.did == [.click(moved)])
    }

    @Test func nothingIsClickedAfterStopWhileItStillLooks() async {
        let bar = await Bar()
        bar.hands.things = Things(app: "Mail", elements: [Thing(id: 1, role: "button", label: "Archive", w: 9, h: 9)])
        bar.hands.lookDelay = .milliseconds(100)
        await bar.hear(.words("Click archive"), .said("Click archive."))
        #expect(bar.hands.looks == 1)
        await bar.hear(.said("Stop."))
        try? await Task.sleep(for: .milliseconds(400))
        #expect(bar.hands.did.isEmpty && bar.mind.told.isEmpty)
    }

    @Test func nothingIsClickedAfterStopWhileItMakesSure() async {
        let bar = await Bar()
        bar.hands.things = Things(app: "Mail", elements: [Thing(id: 1, role: "button", label: "Archive", w: 9, h: 9)])
        // What was seen first is too old when the name is complete.
        await bar.hear(.words("Click on"))
        try? await Task.sleep(for: .milliseconds(600))
        bar.hands.lookDelay = .milliseconds(100)
        await bar.pause(after: "Click on archive")
        #expect(bar.hands.looks == 2)
        bar.talk.stop()
        try? await Task.sleep(for: .milliseconds(400))
        #expect(bar.hands.did.isEmpty)
    }

    @Test func whatWaitsBehindSomethingRefusedIsNotShownForEver() async {
        let bar = await Bar()
        bar.hands.delay = .milliseconds(50)
        bar.hands.outcome = .refused("Eyeline is paused.")
        await bar.hear(.said("Open Notes and scroll down."))
        #expect(bar.state.doing == "Scrolling down")
        try? await Task.sleep(for: .milliseconds(1600))
        #expect(bar.hands.did == [.openApp("Notes")] && bar.state.doing == "")
    }

    @Test func itTypesAndSendsWithoutTheAI() async {
        let bar = await Bar()
        let send = Thing(id: 20, role: "button", label: "Send")
        func chat(_ text: String) -> Things {
            Things(app: "Chat", elements: [Thing(id: 16, role: "textarea", label: "Message", value: text, focused: true), send])
        }
        bar.hands.things = chat("")
        bar.hands.onAct = { [hands = bar.hands] in if case .type(let text) = $0 { hands.things = chat(text) } }
        await bar.pause(after: "Type I am late and send it")
        #expect(bar.hands.did.isEmpty)
        await bar.hear(.said("Type I am late and send it."))
        try? await Task.sleep(for: .milliseconds(60))
        #expect(bar.hands.did == [.type("I am late"), .click(send)] && bar.mind.told.isEmpty)

        // It was not written there after all.
        bar.hands.did = []
        bar.hands.things = chat("")
        bar.hands.onAct = nil
        await bar.hear(.said("Type I am late and send it."))
        try? await Task.sleep(for: .milliseconds(60))
        #expect(bar.hands.did == [.type("I am late")] && bar.mind.told.count == 1)
        #expect(bar.mind.told[0].text.contains("Already done of this: typed “I am late”"))
    }

    @Test func itKeepsScrollingUntilSomebodySpeaks() async {
        let bar = await Bar()
        await bar.pause(after: "Keep scrolling")
        await bar.hear(.said("Keep scrolling."))
        try? await Task.sleep(for: .milliseconds(1100))
        #expect(bar.hands.did.count == 3)
        bar.ears.onFlow?(.begins)
        try? await Task.sleep(for: .milliseconds(600))
        #expect(bar.hands.did.count == 3)
        // This was for the scrolling, and a task in the background goes on.
        bar.think(.background([Errand(id: "1", name: "Look it up")]))
        await bar.hear(.words("stop"), .said("Stop."))
        #expect(bar.mind.told.isEmpty)
    }

    @Test func anAnswerToAQuestionIsNoCommand() async {
        let bar = await Bar()
        bar.think(.asks(id: "a", what: "Run a command"))
        bar.voice.onSilence?()
        await bar.pause(after: "Scroll down")
        #expect(bar.hands.did.isEmpty)
    }

    @Test func itsOwnVoiceIsNoCommand() async {
        let bar = await Bar()
        bar.think(.saying("You can say open Notes. "), .done)
        await bar.pause(after: "open Notes")
        bar.voice.onSilence?()
        await bar.hear(.said("Open Notes."))
        #expect(bar.hands.did.isEmpty && bar.mind.told.isEmpty)
    }

    /// Also one that is called otherwise in their language.
    @Test(arguments: ["com.1password.1password", "Passwörter"]) func aPasswordAppIsLeftToThePerson(front: String) async {
        let bar = await Bar()
        bar.hands.front = front
        await bar.pause(after: "Copy that")
        #expect(bar.hands.did.isEmpty)
        await bar.hear(.said("Copy that."))
        await bar.pause(after: "Open Notes")
        #expect(bar.hands.did == [.openApp("Notes")])
    }

    @Test func aRetryDoesNothingTwice() async {
        let bar = await Bar()
        await bar.hear(.words("Open Notes and write hello"), .said("Open Notes and write hello."))
        bar.think(.failed("No connection."))
        bar.talk.retry()
        await bar.rest()
        #expect(bar.hands.did == [.openApp("Notes")] && bar.mind.told.count == 2)
        #expect(bar.mind.told[1].text.contains("opened the app Notes"))
    }
}

/// The AI begins before the sentence is over.
@MainActor struct DraftTests {
    private func bar() async -> Bar {
        let bar = await Bar()
        bar.mind.canHold = true
        return bar
    }

    @Test func theAnswerIsReadyWhenTheSentenceEnds() async {
        let bar = await bar()
        bar.screen.views = [.picture(sea)]
        await bar.pause(after: "What is this")
        #expect(bar.mind.told == [Message(text: "What is this", picture: sea)] && bar.mind.isHolding)
        bar.think(.saying("The sea. "), .doing("Looking"), .asks(id: "a", what: "Run a command"))
        #expect(bar.voice.said.isEmpty && bar.state.reply.isEmpty && bar.state.doing.isEmpty && bar.state.question == nil)
        #expect(bar.state.mode == .listening)

        bar.ears.onHeard?(.said("What is this?"))
        #expect(bar.mind.releases == 1 && bar.mind.told.count == 1 && bar.mind.interrupts == 0)
        #expect(bar.voice.said.first == "The sea." && bar.state.question?.id == "a" && bar.state.doing == "Looking")
    }

    @Test func aSentenceThatGoesOnIsSentWhole() async {
        let bar = await bar()
        await bar.pause(after: "Delete this")
        bar.think(.saying("Deleting it. "), .done)
        await bar.hear(.words("Delete this never"))
        #expect(bar.mind.interrupts == 1 && bar.voice.said.isEmpty && bar.screen.forgotten == 1)
        await bar.hear(.said("Delete this never."))
        #expect(bar.mind.told.map(\.text) == ["Delete this", "Delete this never."] && bar.voice.said.isEmpty)
        bar.think(.saying("Okay. "), .done)
        #expect(bar.voice.said == ["Okay."])
    }

    @Test func theLastWordsDecide() async {
        let bar = await bar()
        await bar.pause(after: "What can do that")
        bar.think(.saying("Many things. "))
        await bar.hear(.said("Who can do that?"))
        #expect(bar.mind.interrupts == 1 && bar.mind.told.last?.text == "Who can do that?" && bar.voice.said.isEmpty)
    }

    @Test func whatHasNotLeftWaitsForNothing() async {
        let bar = await bar()
        bar.screen.delay = .milliseconds(60)
        await bar.pause(after: "What is this")
        #expect(bar.mind.told.isEmpty)
        await bar.hear(.said("What is this?"))
        #expect(bar.state.mode == .thinking && !bar.mind.isHolding)
        try? await Task.sleep(for: .milliseconds(80))
        #expect(bar.mind.told.count == 1)

        bar.think(.done)
        bar.screen.delay = .milliseconds(60)
        await bar.pause(after: "What is that")
        await bar.hear(.words("What is that man"))
        try? await Task.sleep(for: .milliseconds(80))
        #expect(bar.mind.told.count == 1 && !bar.mind.isHolding)
    }

    @Test func whatWasDoneIsToldEvenIfTheSentenceEndsWhileThePictureIsTaken() async {
        let bar = await bar()
        await bar.hear(.said("Open Notes."))
        bar.screen.delay = .milliseconds(80)
        await bar.pause(after: "What is this")
        await bar.hear(.said("What is this?"))
        try? await Task.sleep(for: .milliseconds(150))
        #expect(bar.mind.told.first?.text.contains("opened the app Notes") == true)
        bar.think(.done)
        await bar.hear(.said("And this?"))
        #expect(bar.mind.told.last?.text == "And this?", "it is told once")
    }

    @Test func nothingIsSentEarlyThatLacksItsEnd() async {
        let bar = await bar()
        for text in ["Send it to", "Open Notes", "Stop", "Call me at 5"] {
            await bar.pause(after: text)
            #expect(bar.mind.told.isEmpty, "\(text)")
            bar.talk.toggleMicrophone()
            bar.talk.toggleMicrophone()
            await bar.rest()
        }
        bar.think(.saying("One moment "))
        await bar.pause(after: "What is this")
        #expect(bar.mind.told.isEmpty, "it is busy")
    }

    @Test func somebodyWhoLooksForWordsIsNotSentAgainAndAgain() async {
        let bar = await bar()
        await bar.pause(after: "I see")
        await bar.pause(after: "I see this mail")
        await bar.pause(after: "I see this mail again")
        #expect(bar.mind.told.count == 2)
        await bar.hear(.said("I see this mail again."))
        #expect(bar.mind.told.count == 3)
    }

    /// The words lack nothing, and they are silent. It is ready a second before the ear is sure that this was all.
    @Test(arguments: [("What is this", true, false), ("The blue one", true, true), ("Delete the blue one", false, true), ("What is this and type hello", false, false)])
    func whatDoesNoHarmWaitsOnlyForAMoment(said: String, goesOut: Bool, isOpen: Bool) async {
        let bar = await bar()
        (bar.talk.lacksNothing, bar.talk.couldBeAll) = (.milliseconds(isOpen ? 5000 : 200), .milliseconds(isOpen ? 200 : 5000))
        await bar.pause(after: said)
        #expect(bar.mind.told.count == 1 && bar.mind.letsHarmless.isEmpty, "not at once")
        if goesOut { await bar.until { bar.mind.letsHarmless == [true] } } else { try? await Task.sleep(for: .milliseconds(400)) }
        #expect(bar.mind.letsHarmless == (goesOut ? [true] : []))
        bar.ears.onFlow?(.begins)
        #expect(bar.mind.letsHarmless.last == false && bar.mind.interrupts == 0, "they speak again")
    }

    @Test(arguments: [true, false]) func whatWasDoneInAPauseStaysAndTheRestIsTold(goesOn: Bool) async {
        let bar = await bar()
        bar.talk.speaksFor = .zero
        await bar.pause(after: "What is this")
        bar.think(.doing("Clicking"), .wentOut, .saying("A garden. "))
        #expect(bar.voice.said.isEmpty, "nothing is said into their pause")
        if goesOn {
            bar.ears.onFlow?(.begins)
            await bar.hear(.words("What is this and who made it"))
            #expect(bar.mind.handsWait == [true] && bar.mind.releases == 0, "its next step waits for them")
        }
        await bar.hear(.said(goesOn ? "What is this and who made it?" : "What is this?"))
        await bar.until { goesOn ? bar.mind.handsWait == [true, false] : bar.mind.releases == 1 }
        #expect(bar.mind.interrupts == 0 && bar.mind.told.count == (goesOn ? 2 : 1))
        #expect(!goesOn || bar.mind.told[1].text.hasPrefix("What is this and who made it?\n(You had “What is this” of this already"))
    }

    /// The ear was too quick, and they go on. The first step is done already, so nothing begins anew.
    @Test func whatWasDoneInAPauseStaysWhenTheyGoOnAfterTheEnd() async {
        let bar = await bar()
        await bar.pause(after: "What is this")
        bar.think(.wentOut)
        await bar.hear(.said("What is this?"))
        await bar.hear(.words("and who made it"))
        #expect(bar.mind.interrupts == 0 && bar.mind.handsWait.last == true)
        await bar.hear(.said("And who made it?"))
        #expect(bar.mind.told.map(\.text) == ["What is this", "And who made it?"])
    }

    /// The ear had heard another word for a moment.
    @Test func nobodyHearsTwiceWhatWasBegunInAPause() async {
        let bar = await bar()
        await bar.pause(after: "What is this")
        bar.think(.wentOut)
        await bar.hear(.words("What is this and"))
        await bar.hear(.said("What is this?"))
        #expect(bar.mind.interrupts == 0 && bar.mind.told.count == 1)
    }

    @Test func itBeginsInAPauseAsSoonAsTheAnswerBeforeHasEnded() async {
        let bar = await bar()
        await bar.hear(.said("Where do I put it?"))
        bar.think(.saying("Which one do you mean? "))
        bar.voice.onSilence?()
        await bar.pause(after: "I mean the blue one")
        #expect(bar.mind.told.count == 1, "it is busy")
        bar.think(.done)
        await bar.rest()
        #expect(bar.mind.told.map(\.text) == ["Where do I put it?", "I mean the blue one"] && bar.mind.isHolding)
        await bar.hear(.said("I mean the blue one."))
        #expect(bar.mind.told.count == 2 && !bar.mind.isHolding)
    }

    /// They answer while the voice still asks.
    @Test func itBeginsWhileTheVoiceIsSilentForThem() async {
        let bar = await bar()
        await bar.hear(.said("Where do I put it?"))
        bar.think(.saying("Which one do you mean? There are two of them. "), .done)
        await bar.hear(.words("I mean the blue one"))
        #expect(bar.voice.isPaused)
        await bar.pause(after: "I mean the blue one")
        #expect(bar.mind.told.count == 2)
        await bar.hear(.said("I mean the blue one."))
        #expect(bar.voice.isPaused, "the new answer takes the place of the old one")
        bar.think(.saying("On the shelf. "))
        #expect(bar.voice.hushes == 1 && bar.voice.said.last == "On the shelf.")
    }

    @Test func closingTheMicrophoneTakesItBack() async {
        let bar = await bar()
        await bar.pause(after: "Delete this")
        bar.think(.saying("Deleting. "))
        bar.talk.toggleMicrophone()
        #expect(bar.mind.interrupts == 1 && bar.voice.said.isEmpty)
    }

    /// Everything in every order: a mind that acts and speaks as fast as it can, and a person who goes on, stops, types,
    /// or is only noise.
    @Test func halfASentenceNeverCausesAnything() async {
        for seed in 1...400 {
            var chance = Seeded(seed: UInt64(seed))
            let world = World(seed: UInt64(seed))
            await world.settle()
            for _ in 0..<Int.random(in: 1...3, using: &chance) {
                await world.speak(&chance)
            }
            for _ in 0..<30 { await world.settle() }
            #expect(world.wrongs.isEmpty, "\(seed): \(world.wrongs)")
        }
    }
}

/// The owner wants no questions.
@MainActor struct WorksAloneTests {
    @Test func everyQuestionIsAnsweredWithoutBeingShown() async {
        let bar = await Bar()
        var kept: [Bool] = []
        bar.talk.onWorksAlone = { kept.append($0) }
        bar.talk.setWorksAlone(true)
        #expect(bar.state.worksAlone && bar.mind.worksAlone && kept == [true])
        await bar.hear(.said("Tidy up."))
        bar.think(.asks(id: "a", what: "Delete a file"))
        #expect(bar.mind.answers == ["a true"] && bar.state.question == nil && bar.voice.said.isEmpty)
        #expect(bar.state.mode == .thinking)
        bar.talk.setWorksAlone(false)
        bar.think(.asks(id: "b", what: "Run a command"))
        #expect(bar.mind.answers == ["a true"] && bar.state.question?.id == "b")
        // The question that is open is the reason to switch it on.
        bar.talk.setWorksAlone(true)
        #expect(bar.mind.answers == ["a true", "b true"] && bar.state.question == nil)
    }

    @Test func nothingIsAllowedWhileThePersonSpeaks() async {
        let bar = await Bar()
        bar.talk.setWorksAlone(true)
        await bar.hear(.said("Tidy up."))
        bar.ears.onFlow?(.begins)
        bar.think(.asks(id: "a", what: "Delete a file"))
        #expect(bar.mind.answers.isEmpty)
        await bar.hear(.words("stop"))
        #expect(bar.mind.answers == ["a false"], "at once")
        await bar.hear(.said("Stop."))
        #expect(bar.mind.answers == ["a false"])

        await bar.hear(.said("Tidy up."), .words("no don't"))
        bar.think(.asks(id: "b", what: "Delete a file"))
        await bar.hear(.said("No, don't."))
        #expect(bar.mind.answers == ["a false", "b false"] && bar.mind.told.last?.text == "No, don't.")
    }

    @Test func aNoiseHoldsItUpOnlyForAMoment() async {
        let bar = await Bar()
        bar.talk.setWorksAlone(true)
        bar.ears.onFlow?(.begins)
        bar.think(.asks(id: "a", what: "Run a command"))
        #expect(bar.mind.answers.isEmpty)
        try? await Task.sleep(for: .milliseconds(1150))
        #expect(bar.mind.answers == ["a true"])
    }

    @Test func aSpokenYesIsForTheAI() async {
        let bar = await Bar()
        bar.talk.setWorksAlone(true)
        bar.think(.saying("Shall I post it? "), .done)
        bar.voice.onSilence?()
        await bar.hear(.said("Yes."))
        #expect(bar.mind.told.map(\.text) == ["Yes."])
    }
}

private struct Seeded: RandomNumberGenerator {
    var state: UInt64
    init(seed: UInt64) { state = seed &* 0x9E37_79B9_7F4A_7C15 | 1 }
    mutating func next() -> UInt64 {
        state ^= state << 13
        state ^= state >> 7
        state ^= state << 17
        return state &* 0x2545_F491_4F6C_DD1D
    }
}

/// A person, a mind that keeps the promises of `Mind` and nothing more, and what went wrong between them.
@MainActor private final class World: Mind {
    var onThought: ((Thought) -> Void)?
    private let ears = FakeEars(), voice = FakeVoice(), screen = FakeScreen()
    private var talk: Conversation!
    private var chance: Seeded
    /// What the AI still wants to do for the message it works on: the message, and what comes.
    private var plan: [(text: String, step: String)] = []
    private var asked: [String: String] = [:]
    private var held: [String] = []
    private var isHolding = false
    /// Everything the person has finished saying.
    private var meant: Set<String> = []
    private(set) var wrongs: [String] = []
    private var spoken = 0, ids = 0

    init(seed: UInt64) {
        chance = Seeded(seed: seed &+ 7777)
        talk = Conversation(ears: ears, voice: voice, mind: self, screen: screen, name: "Claude")
        talk.setWorksAlone(seed % 2 == 0)
        talk.begin()
        onThought?(.ready)
    }

    func start() {}
    func stop() {}
    func tell(_ message: Message) {
        let text = message.text
        // The newest message counts, and it can want everything at once.
        plan = ["say", "act", "ask", "say", "act", "done"].map { (text, $0) }
    }
    func hold() -> Bool {
        guard plan.isEmpty else { return false }
        isHolding = true
        return true
    }
    func release() {
        isHolding = false
        held.forEach { act($0) }
        held = []
    }
    func interrupt() {
        (plan, held, asked, isHolding) = ([], [], [:], false)
        onThought?(.done)
    }
    func answer(id: String, allow: Bool) {
        if let text = asked.removeValue(forKey: id), allow { act(text) }
    }

    private func act(_ text: String) { check(text, "did something") }
    /// One sentence, or some of them that were said soon after each other.
    private func isMeant(_ said: ArraySlice<String>) -> Bool {
        said.isEmpty || said.indices.contains { end in
            meant.contains(said[said.startIndex...end].joined(separator: " ")) && isMeant(said[(end + 1)...])
        }
    }

    private func check(_ text: String, _ what: String) {
        if !isMeant(words(text)[...]) { wrongs.append("\(what) for “\(text)”") }
    }

    /// Time passes: the mind takes some of its steps, and the bar what it was given.
    func settle() async {
        for _ in 0..<Int.random(in: 0...4, using: &chance) where !plan.isEmpty {
            let (text, step) = plan.removeFirst()
            switch step {
            case "say": onThought?(.saying("(\(text)). "))
            case "act": if isHolding { held.append(text) } else { act(text) }
            case "ask":
                ids += 1
                asked["\(ids)"] = text
                onThought?(.asks(id: "\(ids)", what: text))
            default: onThought?(.done)
            }
        }
        for _ in 0..<Int.random(in: 1...12, using: &chance) { await Task.yield() }
        for sentence in voice.said[spoken...] where sentence.hasPrefix("(") {
            check(String(sentence.dropFirst().prefix { $0 != ")" }), "said something")
        }
        spoken = voice.said.count
        if Bool.random(using: &chance) { voice.onSilence?() }
    }

    func speak(_ chance: inout Seeded) async {
        let all = ["please", "tidy", "this", "folder", "now", "carefully", "never"].shuffled(using: &chance)
        var said: [String] = []
        ears.onFlow?(.begins)
        await settle()
        for word in all.prefix(Int.random(in: 1...5, using: &chance)) {
            said.append(word)
            let text = said.joined(separator: " ")
            ears.onHeard?(.words(text))
            await settle()
            if Bool.random(using: &chance) {
                ears.onFlow?(.breath(text))
                ears.onFlow?(.pause(text))
                for _ in 0..<Int.random(in: 0...6, using: &chance) { await settle() }
            }
            if Int.random(in: 0..<12, using: &chance) == 0 { return talk.stop() }
        }
        // Heard once more, it can be another word.
        if Int.random(in: 0..<4, using: &chance) == 0 { said[said.count - 1] = "gently" }
        meant.insert(said.joined(separator: " "))
        // The AI may have it without the "please" behind it.
        if said.count > 1, said.last == "please" { meant.insert(said.dropLast().joined(separator: " ")) }
        ears.onHeard?(.said(said.joined(separator: " ").capitalized + "."))
        await settle()
    }
}
