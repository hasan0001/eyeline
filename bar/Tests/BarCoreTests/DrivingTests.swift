import Foundation
import Testing

@testable import BarCore

/// What drives on, asks about the work or is something new. The sentences are those of the Rust eye.
@MainActor struct DrivingTests {
    private static let job = "Play the memory game and finish the first level."

    /// Each sentence with its order, the step of the AI and its sign.
    private static func sentences() throws -> [(order: String, doing: String, sign: Character, text: String)] {
        let file = URL(filePath: #filePath).appending(path: "../../../../app/core/src/tests/driving.txt").standardizedFileURL
        var order = "", doing = "", all: [(String, String, Character, String)] = []
        for line in try String(contentsOf: file, encoding: .utf8).split(separator: "\n") where !line.hasPrefix("#") {
            if let sign = line.first, "+?-".contains(sign), line.dropFirst().first == " " {
                all.append((order, doing, sign, String(line.dropFirst(2))))
            } else {
                let parts = line.components(separatedBy: " | ")
                (order, doing) = (parts[0], parts.count > 1 ? parts[1] : "")
            }
        }
        return all
    }

    /// Whoever wants something else must never hear "Still on it." for it. What is not known as a "hurry up" goes to the AI.
    @Test func noOrderIsTakenForAHurryUpAndMostThatDriveOnAreKnown() throws {
        let sentences = try Self.sentences(), start = ContinuousClock.now
        for (sign, least) in [("+", 85), ("?", 85), ("-", 0)] as [(Character, Int)] {
            let all = sentences.filter { $0.sign == sign }
            let known = all.filter { !meansStop($0.text) && Driving.nothingNew($0.text, order: $0.order, doing: $0.doing, isLate: true) != nil }
            print(sign, known.count, "of", all.count)
            #expect(sign != "-" || known.isEmpty, "\(known.map(\.text))")
            #expect(known.count * 100 >= all.count * least)
        }
        // Somebody waits for it.
        #expect(ContinuousClock.now - start < .milliseconds(5) * sentences.count)
    }

    /// The AI has asked for its next step, and the person speaks.
    private func atWork(_ doing: String = "Clicking") async -> Bar {
        let bar = await Bar()
        bar.talk.repeatsAfter = .zero
        await bar.hear(.said(Self.job))
        bar.think(.doing(doing))
        return bar
    }

    @Test(arguments: ["Three left, come on.", "Can you finish the level instead of thinking so much?", "Why do you take so long?", "Finish the game!",
        "Stop thinking so much and do it.", "Keep going.", "Take your time."])
    func whatDrivesOnLetsTheStepThatWaitsGoOut(said: String) async {
        let bar = await atWork(), words = said.split(separator: " ")
        // Whoever begins with "stop" has stopped it.
        for count in 2...words.count { bar.ears.onHeard?(.words(words.prefix(count).joined(separator: " "))) }
        await bar.hear(.said(said))
        await bar.until { bar.mind.handsWait.last == false }
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0 && bar.mind.handsWait == [true, false])
        #expect(bar.voice.said == ["Still on it."], "they hear that they were heard")
    }

    /// All of that sounds like a "hurry up", or names what they had ordered. But it says something else, and a "Still on it." would be the
    /// contrary of what they want.
    @Test(arguments: [
        ("Delete the old photos.", "Come on, I need the photos!"), ("Upload the film and wait for it, then write to Kim.", "You don't have to wait."),
        ("Close all windows and quit the calculator.", "Don't quit the calculator."),
        ("Write to Kim that the train is late.", "Write to Kim that it takes an hour."), ("Close the window when it rains.", "Close the window now."),
        ("Open the letter and the invoice.", "Just the letter, hurry."), ("Turn off the lights.", "Turn on the lights."),
        ("Set a timer for the eggs.", "It takes ten minutes."),
        ("Delete the old photos.", "I don't think so."),
        ("Buy two tickets for the concert.", "Come on, I already have them!"),
    ])
    func whatOnlySoundsLikeAHurryUpReachesTheAI(order: String, said: String) async {
        let bar = await Bar()
        bar.talk.repeatsAfter = .zero
        await bar.hear(.said(order))
        bar.think(.doing("Clicking"))
        await bar.hear(.said(said))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.told.map(\.text) == [order, said] && !bar.voice.said.contains("Still on it."))
    }

    /// Its program can hang, and then "Still on it." would be all that they ever hear. A command may take long, and tells nothing meanwhile.
    @Test(arguments: [("Thinking\nWorking it out", "Come on!", 2), ("Thinking", "Are you stuck?", 2), ("Running a command", "Come on!", 1)])
    func whoeverHurriesAnAIOfWhichNothingComesAnyMoreReachesIt(doing: String, said: String, times: Int) async {
        let bar = await atWork(doing)
        await bar.hear(.words(said), .said(said))
        #expect(bar.mind.told.count == 1, "it can think for so long")
        bar.talk.silentFor = .milliseconds(200)
        try? await Task.sleep(for: .milliseconds(250))
        bar.voice.onSilence?()
        await bar.hear(.words(said), .said(said))
        await bar.until { bar.mind.told.count == times }
        await bar.rest()
        #expect(bar.mind.told.count == times)
    }

    /// "Thinking 158 s", and nobody says anything. A command may take long, and it goes on by itself only once.
    @Test(arguments: [("Thinking\nWorking it out", true), ("Thinking", true), ("Running a command", false)])
    func anAIOfWhichNothingComesAnyMoreGoesOnByItself(doing: String, hangs: Bool) async {
        let bar = await atWork(doing)
        bar.talk.hangsAfter = .seconds(4)
        try? await Task.sleep(for: .milliseconds(3400))
        #expect(bar.mind.told.count == 1, "it can think for so long")
        bar.voice.onSilence?()
        bar.think(.doing(doing))
        try? await Task.sleep(for: .milliseconds(3000))
        #expect(bar.mind.told.count == 1, "something has come from it")
        // It has said that this takes a moment, and is quiet again.
        for _ in 0..<3 where bar.mind.told.count < 2 { await bar.until { bar.voice.onSilence?(); return bar.mind.told.count == 2 } }
        #expect(bar.mind.told.map(\.text) == (hangs ? [Self.job, "Go on."] : [Self.job]))
        #expect(bar.voice.said.contains("That took too long. I'm trying again.") == hangs)
        guard hangs else { return }
        bar.voice.onSilence?()
        try? await Task.sleep(for: .milliseconds(5500))
        #expect(bar.mind.told.count == 2, "once is enough")
        bar.think(.failed("Antigravity does not answer. Try again."))
        await bar.hear(.words("Try again."), .said("Try again."))
        bar.think(.ready)
        await bar.until { bar.mind.told.count == 3 }
        #expect(bar.mind.told.last?.text == Self.job)
    }

    @Test func whoeverHurriesItAgainHearsNothingForTenSeconds() async {
        let bar = await atWork()
        bar.talk.signsApart = .milliseconds(400)
        for said in ["Come on!", "Faster, please."] {
            await bar.hear(.words(said), .said(said))
            bar.voice.onSilence?()
            #expect(bar.voice.said.count == 1 && bar.mind.told.count == 1)
        }
        try? await Task.sleep(for: .milliseconds(450))
        await bar.hear(.words("Hurry up"), .said("Hurry up!"))
        #expect(bar.voice.said.count == 2 && bar.mind.told.count == 1)
    }

    /// The eye knows that itself, and the AI goes on.
    @Test(arguments: [
        ("What are you doing?", "Typing", "I'm typing."),
        ("What are you doing right now?", "Opening Mail, clicking", "I'm opening Mail, clicking."),
        ("What are you doing?", "Thinking", "I'm working out the next step."),
        ("What are you doing?", "Typing\nFill in all rows", "I'm typing."),
        ("How long is it going to take?", "Typing", "I can't say how long. I'm typing."),
        ("Are you stuck?", "Typing", "Still on it."),
    ])
    func aQuestionAboutTheWorkIsAnsweredAtOnce(said: String, step: String, answer: String) async {
        let bar = await atWork(step)
        await bar.hear(.words(said), .said(said))
        await bar.until { bar.mind.handsWait.last == false }
        #expect(bar.voice.said == [answer] && bar.mind.told.count == 1)
        #expect(bar.mind.interrupts == 0 && bar.mind.handsWait.last == false)
    }

    /// The voice says no answer then, but a sign of the eye itself, and the AI has not said a word yet.
    @Test func aNewOrderNeedNotWaitForItsOwnStillOnIt() async {
        let bar = await Bar()
        await bar.hear(.said("Finish the game."))
        // Sooner it would be the end of that sentence.
        try? await Task.sleep(for: .milliseconds(4100))
        await bar.hear(.words("come on"), .said("Come on!"))
        #expect(bar.voice.said == ["Still on it."] && bar.mind.told.count == 1)
        let began = ContinuousClock.now
        await bar.hear(.words("open my mail"), .said("Open my mail instead."))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.told.count == 2 && ContinuousClock.now - began < .seconds(1), "it waited for the end of an old answer")
    }

    @Test func askedWhileItThinksItSaysAboutWhat() async {
        let bar = await atWork("Thinking")
        bar.think(.doing("Thinking\nParsing the puzzle grid"))
        await bar.hear(.words("what are you doing"), .said("What are you doing?"))
        await bar.until { bar.mind.handsWait.last == false }
        #expect(bar.voice.said == ["I'm parsing the puzzle grid."] && bar.mind.told.count == 1)
    }

    /// The game goes on, whatever they have asked meanwhile. But not when they have ordered something else.
    @Test func itKnowsWhatItIsAtAlsoAfterAQuestion() async {
        let bar = await atWork()
        await bar.hear(.words("what does the red card mean"), .said("What does the red card mean?"))
        await bar.until { bar.mind.told.count == 2 }
        bar.think(.saying("It takes a turn from you. "), .doing("Clicking"))
        bar.voice.onSilence?()
        await bar.hear(.words("finish the game"), .said("Finish the game!"))
        #expect(bar.mind.told.count == 2 && bar.voice.said.last == "Still on it.")
        await bar.hear(.said("Open my mail."))
        await bar.until { bar.mind.told.count == 3 }
        bar.think(.doing("Opening Mail"))
        await bar.hear(.words("finish the game"), .said("Finish the game!"))
        await bar.until { bar.mind.told.count == 4 }
        #expect(bar.mind.told.last?.text.hasPrefix("Finish the game!") == true)
    }

    /// It has asked them something, and this is the answer.
    @Test(arguments: ["Go on.", "Do it now.", "Yes, keep going."])
    func aGoOnReachesTheAIThatHasAskedForIt(said: String) async {
        let bar = await atWork()
        bar.think(.saying("The first level is done. Shall I play the second one too? "))
        bar.voice.onSilence?()
        await bar.hear(.words(said), .said(said))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.told.last?.text.hasPrefix(said) == true)
    }

    /// It had not opened yet what it was to open, since the ear had not understood that word.
    @Test func theSameOrderSaidBetterChangesNothing() async {
        let bar = await Bar()
        bar.talk.repeatsAfter = .zero
        await bar.hear(.said("Okay, now I need to appen the weather."))
        bar.think(.doing("Opening a page"))
        await bar.hear(.words("I need you to open the weather"), .said("I need you to open the weather. Weather page."))
        #expect(bar.mind.told.count == 1 && bar.voice.said == ["Still on it."])
        await bar.hear(.words("open the weather for Sunday"), .said("Open the weather for Sunday."))
        await bar.until { bar.mind.told.count == 2 }
        #expect(bar.mind.told.count == 2)
    }

    /// The sentence is with the AI already when a "right?" comes behind it. That is no reason to begin anew, with one more picture.
    @Test(arguments: [("Right?", 1), ("Please.", 1), ("Thank you.", 1), ("Right now.", 2), ("On the right.", 2)])
    func aRightBehindTheSentenceSendsNothingAgain(tag: String, times: Int) async {
        let bar = await Bar(), first = "Can you play it once more and finish sooner", words = tag.split(separator: " ")
        bar.mind.canHold = true
        await bar.hear(.words(first))
        bar.ears.onFlow?(.pause(first + "?"))
        await bar.until { bar.mind.told.count == 1 }
        for count in 1...words.count { bar.ears.onHeard?(.words(first + "? " + words.prefix(count).joined(separator: " "))) }
        await bar.hear(.said(first + "? " + tag))
        await bar.until { bar.mind.told.count == times }
        #expect(bar.mind.told.count == times && bar.mind.interrupts == times - 1)
    }

    /// Mostly the order comes behind it.
    @Test func aGreatThanksIsNotSentBeforeTheyHaveFinished() async {
        let bar = await Bar()
        bar.mind.canHold = true
        await bar.hear(.words("Great, thanks."))
        bar.ears.onFlow?(.pause("Great, thanks."))
        await bar.rest()
        #expect(bar.mind.told.isEmpty)
        await bar.hear(.words("Great, thanks, now open the letter."))
        bar.ears.onFlow?(.pause("Great, thanks, now open the letter."))
        await bar.until { bar.mind.told.count == 1 }
        #expect(bar.mind.told.last?.text.hasPrefix("Great, thanks, now open the letter.") == true)
    }
}
