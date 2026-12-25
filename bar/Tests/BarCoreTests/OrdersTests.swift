import Foundation
import Testing

@testable import BarCore

private let open = #"{"path":"/Users/me/Bills","type":"open"}"#, find = #"{"text":"cats","type":"type"}"#
private let bills = "Open the folder with bills"
private func known(_ steps: [String] = [open], rest: String = "", hint: String = "") -> Known {
    Known(order: Order(steps: steps, doing: "Opening Bills", done: "opened the folder /Users/me/Bills", rest: rest), hint: hint)
}
private func wait(_ milliseconds: Int) async { try? await Task.sleep(for: .milliseconds(milliseconds)) }

/// What the engine knows is done without the AI.
@MainActor struct OrdersTests {
    private func bar(canHold: Bool = true, usage: URL? = nil) async -> Bar {
        let bar = await Bar(usage: usage)
        bar.mind.canHold = canHold
        return bar
    }

    @Test func aKnownOrderIsDoneInThePauseAndTheAIHearsOfItLater() async {
        let bar = await bar()
        bar.hands.knows[bills] = known()
        await bar.hear(.words(bills))
        bar.ears.onFlow?(.breath(bills))
        await bar.rest()
        #expect(bar.hands.did.isEmpty && bar.hands.asked.isEmpty, "they still speak")
        bar.ears.onFlow?(.pause(bills))
        await bar.rest()
        #expect(bar.hands.did == [.steps([open])] && bar.state.doing == "Opening Bills" && bar.hands.asked == [bills])
        await bar.hear(.said(bills + "."))
        #expect(bar.hands.did.count == 1 && bar.mind.told.isEmpty && bar.hands.asked.count == 1 && bar.state.mode == .listening)
        #expect(bar.state.usage.today("Claude") == "Today: 1 order, 1 of them without Claude")
        #expect(bar.ears.learned == [bills + ". true"])
        await bar.hear(.said("What is in there?"))
        #expect(bar.mind.told.last?.text.contains("done for me without you: opened the folder /Users/me/Bills") == true)
    }

    @Test func whatCouldGoOnWaitsForTheEndAndTheAIIsNotAsked() async {
        let bar = await bar()
        bar.hands.knows[bills] = Known(isMore: true)
        bar.hands.knowsAtTheEnd[bills] = known()
        await bar.pause(after: bills)
        await wait(150)
        #expect(bar.hands.did.isEmpty && bar.mind.told.isEmpty && !bar.mind.isHolding)
        await bar.hear(.said(bills))
        #expect(bar.hands.asked == [bills, bills + ", over"] && bar.hands.did == [.steps([open])] && bar.mind.told.isEmpty)
    }

    @Test func whatIsNotKnownGoesToTheAIAtOnceAndIsAskedOnlyOnce() async {
        let bar = await bar()
        bar.hands.knows["What is this"] = Known(hint: "(This worked before.)")
        await bar.pause(after: "What is this")
        #expect(bar.mind.told.map(\.text) == ["What is this\n(This worked before.)"] && bar.mind.isHolding)
        await bar.hear(.said("What is this?"))
        #expect(bar.mind.releases == 1 && bar.mind.told.count == 1 && bar.hands.asked == ["What is this"])
        bar.think(.saying("(nothing)"), .done)
        #expect(bar.ears.learned == ["What is this false"], "the ear still learns what was not meant")
        #expect(bar.state.usage.today("Claude") == "Today: 0 orders")
    }

    @Test(arguments: [false, true]) func theEarLearnsAlsoWhenTheAIGotItOnlyAtTheEnd(isMeant: Bool) async {
        let bar = await bar(canHold: false)
        await bar.hear(.said("He never came back."))
        bar.think(.saying(isMeant ? "Who?" : "(nothing)"), .done)
        #expect(bar.ears.learned == ["He never came back. \(isMeant)"])
    }

    @Test func anOlderEngineChangesNothing() async {
        let bar = await bar()
        bar.hands.isOld = true
        bar.hands.knows[bills] = known()
        await bar.pause(after: bills)
        #expect(bar.mind.told.map(\.text) == [bills] && bar.hands.did.isEmpty)
        await bar.hear(.said(bills))
        bar.think(.doing("Typing"), .saying("Done."), .done)
        #expect(bar.hands.lessons.isEmpty && bar.voice.said == ["Done."], "it has kept no record")
    }

    // MARK: An engine that takes its time

    @Test func theAIDoesNotWaitForASlowAnswer() async {
        let bar = await bar()
        bar.hands.answerDelay = .milliseconds(400)
        await bar.pause(after: bills)
        #expect(bar.mind.told.isEmpty, "nearly always the engine has answered by then")
        await wait(150)
        #expect(bar.mind.told.count == 1 && bar.mind.isHolding)
        await wait(350)
        await bar.hear(.said(bills))
        #expect(bar.mind.releases == 1 && bar.mind.interrupts == 0 && bar.mind.told.count == 1 && bar.hands.asked.count == 1)
    }

    @Test func aLateAnswerTakesTheSentenceBackFromTheAI() async {
        let bar = await bar()
        bar.hands.answerDelay = .milliseconds(200)
        bar.hands.knows[bills] = known()
        await bar.pause(after: bills)
        await wait(120)
        #expect(bar.mind.told.count == 1 && bar.hands.did.isEmpty)
        bar.think(.saying("Opening it. "))
        await wait(120)
        #expect(bar.mind.interrupts == 1 && bar.hands.did == [.steps([open])])
        await bar.hear(.said(bills))
        #expect(bar.mind.told.count == 1 && bar.voice.said.isEmpty && bar.state.mode == .listening)
    }

    /// The sentence is over before the engine has answered. The hands and the voice of the AI wait for that.
    @Test(arguments: [true, false]) func theEndOfTheSentenceDoesNotDecideBeforeTheEngine(isKnown: Bool) async {
        let bar = await bar()
        bar.hands.answerDelay = .milliseconds(300)
        if isKnown { bar.hands.knows[bills] = known() }
        await bar.pause(after: bills)
        await wait(120)
        bar.think(.saying("Opening it. "))
        await bar.hear(.said(bills))
        #expect(bar.mind.told.count == 1 && bar.mind.releases == 0 && bar.voice.said.isEmpty && bar.state.mode == .thinking)
        await wait(250)
        #expect(bar.hands.did == (isKnown ? [.steps([open])] : []) && bar.mind.interrupts == (isKnown ? 1 : 0))
        #expect(bar.mind.releases == (isKnown ? 0 : 1) && bar.voice.said == (isKnown ? [] : ["Opening it."]))
        #expect(bar.mind.told.count == 1 && bar.hands.asked.count == 1)
        #expect(bar.state.mode == (isKnown ? .listening : .speaking))
    }

    @Test func aLateMoreIsAskedAgainAtTheEndWhileTheAIThinks() async {
        for isKnown in [true, false] {
            let bar = await bar()
            bar.hands.answerDelay = .milliseconds(120)
            bar.hands.knows[bills] = Known(isMore: true)
            bar.hands.knowsAtTheEnd[bills] = isKnown ? known() : Known()
            await bar.pause(after: bills)
            await wait(200)
            #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0)
            await bar.hear(.said(bills))
            #expect(bar.mind.releases == 0)
            await wait(200)
            #expect(bar.hands.did.count == (isKnown ? 1 : 0) && bar.mind.releases == (isKnown ? 0 : 1))
            #expect(bar.mind.told.count == 1 && bar.mind.interrupts == (isKnown ? 1 : 0))
        }
    }

    /// Without a pause before the end nobody has been asked yet.
    @Test(arguments: [true, false]) func theAIBeginsMeanwhileAlsoAtTheEnd(isKnown: Bool) async {
        let bar = await bar()
        bar.hands.answerDelay = .milliseconds(300)
        if isKnown { bar.hands.knows[bills] = known() }
        await bar.hear(.words(bills), .said(bills))
        #expect(bar.mind.told.isEmpty && bar.state.mode == .thinking)
        await wait(150)
        #expect(bar.mind.told.count == 1 && bar.mind.isHolding && bar.state.mode == .thinking)
        await wait(250)
        #expect(bar.hands.did.count == (isKnown ? 1 : 0) && bar.mind.releases == (isKnown ? 0 : 1) && bar.mind.told.count == 1)
        #expect(bar.state.mode == (isKnown ? .listening : .thinking))
        if !isKnown { bar.think(.saying("Done."), .done) }
        #expect(bar.voice.said == (isKnown ? [] : ["Done."]))
    }

    @Test func whoeverSpeaksAgainWhileTheEngineIsAskedLosesNothing() async {
        let bar = await bar()
        bar.hands.answerDelay = .milliseconds(300)
        bar.hands.knows[bills] = known()
        await bar.pause(after: bills)
        await wait(120)
        await bar.hear(.said(bills))
        // Soon after it, and nothing has come of it yet: it belongs to the same sentence.
        await bar.hear(.words("and the second"))
        await wait(300)
        #expect(bar.hands.did.isEmpty, "they still speak")
        bar.hands.answerDelay = .zero
        await bar.hear(.said("And the second one from Tom."))
        #expect(bar.hands.did.isEmpty && bar.mind.told.last?.text == bills + ", and the second one from Tom.")

        let typing = await self.bar()
        typing.hands.answerDelay = .milliseconds(300)
        typing.hands.knows[bills] = known()
        await typing.pause(after: bills)
        await wait(120)
        await typing.hear(.said(bills))
        typing.talk.send("What is this?")
        await wait(500)
        #expect(typing.mind.told.map(\.text) == [bills, "What is this?"] && typing.hands.did.isEmpty, "the AI has it, and nobody else")
    }

    @Test func aStopEndsTheQuestionToo() async {
        for isOver in [false, true] {
            let bar = await bar()
            bar.hands.answerDelay = .milliseconds(150)
            bar.hands.knows[bills] = known()
            await bar.pause(after: bills)
            if isOver { await bar.hear(.said(bills)) }
            bar.talk.stop()
            await wait(250)
            #expect(bar.hands.did.isEmpty && bar.mind.told.isEmpty && bar.state.mode == .listening)
        }
    }

    // MARK: Whoever speaks is let finish

    @Test func nothingIsDoneIntoASentenceThatGoesOn() async {
        let bar = await bar()
        bar.hands.answerDelay = .milliseconds(60)
        bar.hands.knows[bills] = known()
        bar.hands.knows[bills + " from May"] = known([find])
        await bar.pause(after: bills)
        bar.ears.onFlow?(.begins)
        await wait(120)
        #expect(bar.hands.did.isEmpty && bar.mind.told.isEmpty, "there are no words yet, but they speak")
        await bar.pause(after: bills + " from May")
        await wait(100)
        #expect(bar.hands.did == [.steps([find])])
    }

    /// "Open bill 5" can still become "open bill 5 4 2", which the engine cannot know.
    @Test func whatLacksItsEndWaitsForTheEnd() async {
        let bar = await bar()
        bar.hands.knows["Open bill 5"] = known()
        await bar.pause(after: "Open bill 5")
        #expect(bar.hands.did.isEmpty && bar.mind.told.isEmpty)
        await bar.hear(.said("Open bill 5."))
        #expect(bar.hands.did == [.steps([open])] && bar.hands.asked.count == 1 && bar.mind.told.isEmpty)
    }

    @Test func aCommaAfterThePauseIsNoNewWord() async {
        let bar = await bar()
        bar.hands.answerDelay = .milliseconds(50)
        bar.hands.knows[bills] = known()
        await bar.pause(after: bills)
        await bar.hear(.words(bills + "."))
        await wait(80)
        #expect(bar.hands.did.count == 1 && bar.hands.asked.count == 1)
    }

    @Test func aGuessAndWhatTheyTakeBackDoNothing() async {
        let bar = await bar(canHold: false)
        bar.hands.answerDelay = .milliseconds(60)
        bar.hands.knows[bills] = known()
        await bar.pause(after: bills)
        await bar.hear(.guess(bills))
        await wait(120)
        #expect(bar.hands.did.isEmpty && bar.mind.told.count == 1)
    }

    // MARK: Several orders in one sentence

    @Test func whatIsLeftGoesToTheAIWithANoteAndThePictureAfterTheSteps() async {
        let bar = await bar(canHold: false), said = bills + " and tell me what is new"
        bar.hands.knows[said] = known(rest: "and tell me what is new", hint: "(Look at the dates.)")
        bar.hands.delay = .milliseconds(60)
        bar.screen.views = [.picture(sea)]
        bar.hands.onAct = { [screen = bar.screen] _ in screen.views = [.picture(hill)] }
        await bar.hear(.said(said))
        #expect(bar.mind.told.isEmpty && bar.state.doing == "Opening Bills")
        await wait(100)
        let text = said + "\n(Already done of this: opened the folder /Users/me/Bills.)\n(Look at the dates.)"
        #expect(bar.mind.told == [Message(text: text, picture: hill)] && bar.hands.asked.count == 1 && bar.state.mode == .thinking)
        bar.think(.saying("A letter. "), .done)
        #expect(bar.voice.said == ["A letter."] && bar.hands.lessons.isEmpty, "half of it was done without the AI, so there is nothing to learn")
    }

    @Test func whatIsLeftReachesTheAIInThePauseToo() async {
        let bar = await bar(), said = bills + " and tell me what is new"
        bar.hands.knows[said] = known(rest: "and tell me what is new")
        await bar.pause(after: said)
        #expect(bar.hands.did.count == 1 && bar.mind.told.count == 1 && bar.mind.isHolding)
        #expect(bar.mind.told[0].text.hasSuffix("(Already done of this: opened the folder /Users/me/Bills.)"))
        await bar.hear(.said(said))
        #expect(bar.hands.did.count == 1 && bar.mind.told.count == 1 && bar.mind.releases == 1)
    }

    @Test func aQuestionIsForTheAIWhateverWasDoneFirst() async {
        let bar = await bar(canHold: false), said = "What is on my calendar"
        bar.hands.knows[said] = known(rest: said)
        bar.hands.knows[said + " tomorrow"] = known(rest: said + " tomorrow")
        await bar.pause(after: said)
        #expect(bar.hands.did.count == 1)
        await bar.pause(after: said + " tomorrow")
        await bar.hear(.said(said + " tomorrow?"))
        #expect(bar.hands.did.count == 1, "it is open already")
        #expect(bar.mind.told.map(\.text) == [said + " tomorrow?\n(Already done of this: opened the folder /Users/me/Bills.)"])
    }

    @Test func eachDoesWhatItKnows() async {
        let bar = await bar()
        // The first is a reflex, the second the engine's, the third a reflex again.
        bar.hands.knows["and look for cats and scroll down"] = known([find], rest: "and scroll down")
        bar.hands.delay = .milliseconds(50)
        bar.hands.onAct = { [hands = bar.hands] deed in
            Task {
                await wait(30)
                if deed == .openApp("Notes") { hands.front = "com.apple.Notes" }
            }
        }
        await bar.hear(.said("Open Notes and look for cats and scroll down"))
        await wait(250)
        #expect(bar.hands.asked == ["and look for cats and scroll down, over in com.apple.Notes"], "after the first, in the app that is in front then")
        #expect(bar.hands.did == [.openApp("Notes"), .steps([find]), .scroll(10)] && bar.mind.told.isEmpty)
    }

    @Test func whatTheyAddAfterThePauseIsAskedAlone() async {
        let bar = await bar()
        bar.hands.knows[bills] = known()
        bar.hands.knows["and look for cats"] = known([find])
        await bar.pause(after: bills)
        await bar.pause(after: bills + " and look for cats")
        await bar.hear(.said(bills + " and look for cats."))
        #expect(bar.hands.did == [.steps([open]), .steps([find])] && bar.hands.asked == [bills, "and look for cats"] && bar.mind.told.isEmpty)
    }

    // MARK: When it goes wrong

    @Test func aStopEndsTheStepsInTheirMiddle() async {
        let bar = await bar()
        bar.hands.knows[bills] = known()
        bar.hands.delay = .milliseconds(200)
        bar.hands.outcome = .failed("1 of 3 steps were done, then: stopped")
        await bar.pause(after: bills)
        await bar.hear(.said(bills))
        #expect(bar.state.doing == "Opening Bills" && bar.hands.order == ["act"])
        bar.ears.onHeard?(.words("stop"))
        #expect(bar.hands.order == ["act", "halt talk"] && bar.state.doing.isEmpty, "in the same moment")
        await bar.hear(.said("Stop."))
        #expect(!bar.hands.lessons.isEmpty && Set(bar.hands.lessons) == ["wrong"])
        bar.hands.lessons = []
        await wait(250)
        #expect(bar.mind.told.isEmpty && bar.state.mode == .listening && bar.hands.did.count == 1)
        #expect(bar.hands.lessons.isEmpty, "a second one could hit what they have ordered since")
    }

    @Test func theAIGoesOnWhereTheStepsWereStopped() async {
        for canHold in [false, true] {
            let bar = await bar(canHold: canHold), why = "1 of 2 steps were done, then: the window has moved Not done: [\(find)]"
            bar.hands.knows[bills] = known([open, find])
            bar.hands.outcome = .failed(why)
            await bar.pause(after: bills)
            #expect(bar.mind.told.count == (canHold ? 1 : 0), "an AI that can wait begins at once")
            await bar.hear(.said(bills))
            #expect(bar.hands.did.count == 1 && bar.hands.lessons == ["wrong"])
            #expect(bar.mind.told.map(\.text) == [bills + "\n(Opening Bills did not work: \(why))"])
            bar.think(.doing("Clicking"), .saying("Done."), .done)
            #expect(bar.hands.lessons == ["wrong"], "what the AI did is only half of it")
        }
    }

    @Test func whatOnlyThePersonCanAllowIsNotTheFaultOfTheOrder() async {
        let bar = await bar()
        bar.hands.knows[bills] = known()
        bar.hands.outcome = .refused("Eyeline is paused.")
        await bar.pause(after: bills)
        await bar.hear(.said(bills))
        #expect(bar.voice.said == ["Eyeline is paused."] && bar.hands.lessons.isEmpty && bar.mind.told.isEmpty)
    }

    @Test func aPasswordAppIsLeftAloneButNotLeft() async {
        let bar = await bar()
        bar.hands.front = "com.1password.1password"
        bar.hands.knows["look for cats"] = known([find])
        bar.hands.knows[bills] = known([open, find])
        await bar.hear(.said("look for cats"))
        #expect(bar.hands.did.isEmpty && bar.hands.lessons.isEmpty && bar.mind.told.count == 1)
        bar.think(.done)
        await bar.hear(.said(bills))
        #expect(bar.hands.did == [.steps([open, find])], "that begins with another app")
    }

    // MARK: Learning

    @Test func theEngineLearnsFromWhatTheAIDid() async {
        let bar = await bar()
        await bar.hear(.said("Write hello to Kim."))
        bar.think(.doing("Looking at the screen"), .doing("Opening Chat, clicking, typing"), .doing("Working it out"), .saying("Done. "), .done)
        #expect(bar.hands.lessons == ["Write hello to Kim. -> Done."])
    }

    @Test func itLearnsNothingFromWhatItCannotRepeat() async {
        for (why, said, thoughts) in [
            ("a command", "Make it black", [Thought.doing("Clicking"), .doing("Running a command"), .saying("Done.")]),
            ("a helper", "Make it black", [.doing("Starting a task in the background"), .doing("Clicking"), .saying("Done.")]),
            ("it asks back", "Make it black", [.doing("Clicking"), .saying("This one?")]), ("it could not", "Make it black", [.doing("Clicking"), .saying("Sorry, that is not there.")]),
            ("it did nothing", "What is this", [.doing("Looking at the screen"), .saying("The sea.")]),
            ("the first part was a reflex", "Scroll down and make it black", [.doing("Clicking"), .saying("Done.")]),
        ] {
            let bar = await bar()
            await bar.hear(.said(said))
            thoughts.forEach { bar.think($0) }
            bar.think(.done)
            #expect(bar.hands.lessons.isEmpty, "\(why)")
        }
        let bar = await bar()
        await bar.hear(.said("Make it black"))
        bar.think(.doing("Typing"))
        // The engine keeps a new record since it was asked for this one.
        await bar.pause(after: "Look for cats")
        bar.think(.saying("Done."), .done)
        #expect(bar.hands.lessons.isEmpty)
    }

    @Test func whatTheySayAgainstItIsPassedOn() async {
        let bar = await bar()
        bar.hands.knows[bills] = known()
        await bar.hear(.said(bills))
        await bar.hear(.said("No, not that."))
        #expect(bar.hands.lessons == ["wrong"])
        // Its own "not" speaks against nothing that was done for it.
        bar.think(.done)
        bar.hands.lessons = []
        let said = "Open the folder with bills, not the pictures"
        bar.hands.knows[said] = known()
        await bar.pause(after: said)
        await bar.hear(.said(said))
        #expect(bar.hands.did.count == 2 && bar.hands.lessons.isEmpty)
    }

    @Test func itCanForgetWhatTheEngineHasLearntToo() async {
        let bar = await bar()
        #expect(!bar.talk.hasLearnt)
        bar.hands.hasLearnt = true
        #expect(bar.talk.hasLearnt)
        bar.talk.forgetHabits()
        #expect(bar.hands.lessons == ["forget all"])
    }

    @Test func oldQuestionsOfTheAIAreAnsweredBesideAKnownOrder() async {
        let bar = await bar()
        bar.talk.setWorksAlone(true)
        await bar.hear(.said("Tidy up."))
        bar.hands.knows[bills] = known()
        bar.hands.delay = .milliseconds(200)
        bar.think(.doing("Clicking"))
        await bar.hear(.words(bills), .said(bills))
        bar.think(.asks(id: "a", what: "Delete a file"))
        #expect(bar.hands.did.count == 1 && bar.mind.answers == ["a true"], "the steps still run")
        bar.think(.saying("It is tidy. "), .done)
        #expect(bar.voice.said == ["It is tidy."], "the answer to the other sentence keeps its voice")
    }
}

/// Somebody who says one order after the other, pauses, goes on and changes nothing; an engine that knows some of them and takes
/// its time; and an AI that acts as soon as it may. In every order each sentence is done, and once.
@MainActor struct EveryOrderIsDoneOnceTests {
    @Test func whoeverIsQuicker() async {
        let days = (1...300).map { seed in Task { await Desk(seed: UInt64(seed)).day() } }
        for (seed, day) in days.enumerated() {
            let wrongs = await day.value
            #expect(wrongs.isEmpty, "\(seed + 1): \(wrongs)")
        }
    }
}

@MainActor private final class Desk: Mind, Hands {
    var onThought: ((Thought) -> Void)?
    private let ears = FakeEars(), voice = FakeVoice(), screen = FakeScreen()
    private var talk: Conversation!
    private var chance: Chance
    private var wrongs: [String] = []

    init(seed: UInt64) {
        chance = Chance(state: seed &* 0x9E37_79B9_7F4A_7C15 | 1)
        talk = Conversation(ears: ears, voice: voice, mind: self, screen: screen, hands: self, name: "Claude")
        talk.begin()
        onThought?(.ready)
    }

    /// What a mind promises, and nothing more.
    private var isHolding = false, work: Task<Void, Never>?
    private var held: [String] = [], byAI: [String] = []
    func start() {}
    func stop() {}
    func answer(id: String, allow: Bool) {}
    func hold() -> Bool {
        guard work == nil else { return false }
        isHolding = true
        return true
    }
    func release() {
        isHolding = false
        byAI += held
        held = []
    }
    func interrupt() {
        work?.cancel()
        (work, held, isHolding) = (nil, [], false)
        onThought?(.done)
    }
    func tell(_ message: Message) {
        let before = work, takes = Int.random(in: 0...150, using: &chance), settles = Bool.random(using: &chance)
        // The next message takes the place of a last look.
        if isLooking { before?.cancel() }
        isLooking = false
        work = Task {
            if !Task.isCancelled { await before?.value }
            try? await Task.sleep(for: .milliseconds(takes))
            guard !Task.isCancelled else { return }
            onThought?(.doing("Clicking"))
            if isHolding { held.append(message.text) } else { byAI.append(message.text) }
            while isHolding { try? await Task.sleep(for: .milliseconds(2)) }
            guard !Task.isCancelled else { return }
            onThought?(.saying("Done."))
            if settles {
                onThought?(.settled)
                isLooking = true
                try? await Task.sleep(for: .milliseconds(60))
                guard !Task.isCancelled else { return }
                onThought?(.saying("(nothing)"))
                isLooking = false
            }
            work = nil
            onThought?(.done)
        }
    }
    private var isLooking = false

    var apps: [String] = [], front: String?, staysReady = false
    private var byHands: [String] = []
    /// What they are in the middle of saying.
    private var speaks: String?
    func getReady() {}
    func look() async -> Things? { nil }
    func folders(named: String) async -> [Folder] { [] }
    func order(_ text: String, isOver: Bool) async -> Known? {
        let way = text.unicodeScalars.reduce(0) { $0 &+ Int($1.value) } % 4
        try? await Task.sleep(for: .milliseconds([0, 5, 60, 110, 180].randomElement(using: &chance)!))
        // It knows single sentences, some only at their end, and none that are two.
        guard way > 0, words(text).count == 3 else { return Known() }
        if way == 1, !isOver { return Known(isMore: true) }
        return Known(order: Order(steps: [text], doing: "Doing \(text)", done: "did \(text)"))
    }
    func act(_ deed: Deed, in app: String?) async -> Outcome {
        guard case .steps(let steps) = deed else { return .failed("what is this?") }
        if let speaks, steps[0].contains(speaks) { wrongs.append("\(steps[0]) before they have finished") }
        byHands += steps
        try? await Task.sleep(for: .milliseconds([0, 40, 120].randomElement(using: &chance)!))
        return .done(byMouse: false)
    }

    func day() async -> [String] {
        var said: [String] = []
        for number in 0..<5 {
            // "tidy box a1"
            let name = "\(["ab", "cd", "ef"].randomElement(using: &chance)!)\(["k", "l", "m", "n", "o"][number])", all = ["tidy", "box", name]
            speaks = name
            ears.onFlow?(.begins)
            for count in 1...3 {
                ears.onHeard?(.words(all.prefix(count).joined(separator: " ")))
                await wait(Int.random(in: 0...3, using: &chance))
                if count == 2, Bool.random(using: &chance) {
                    ears.onFlow?(.pause("tidy box"))
                    await wait(Int.random(in: 0...120, using: &chance))
                    ears.onFlow?(.begins)
                }
            }
            speaks = nil
            if Bool.random(using: &chance) {
                ears.onFlow?(.pause(all.joined(separator: " ")))
                await wait([0, 10, 90, 200].randomElement(using: &chance)!)
            }
            ears.onHeard?(.said(all.joined(separator: " ")))
            said.append(name)
            await wait([0, 20, 100, 300].randomElement(using: &chance)!)
            if Bool.random(using: &chance) { voice.onSilence?() }
        }
        await wait(2500)
        for name in said {
            let hands = byHands.count { $0.contains(name) }
            // What the hands have done already stands in its note.
            let mind = byAI.count { $0.components(separatedBy: "\n")[0].contains(name) && !$0.contains("did tidy box \(name)") }
            if hands + mind != 1 { wrongs.append("\(name): \(hands) times by the hands, \(mind) by the AI") }
        }
        if talk.state.mode == .thinking || !talk.state.doing.isEmpty { wrongs.append("it still looks busy: \(talk.state.mode) \(talk.state.doing)") }
        return wrongs
    }
}

private struct Chance: RandomNumberGenerator {
    var state: UInt64
    mutating func next() -> UInt64 {
        state ^= state << 13
        state ^= state >> 7
        state ^= state << 17
        return state &* 0x2545_F491_4F6C_DD1D
    }
}
