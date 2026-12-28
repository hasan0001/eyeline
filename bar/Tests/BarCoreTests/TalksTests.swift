import Foundation
import Testing

@testable import BarCore

/// Whole talks, in the way people speak: with pauses, second thoughts and impatience. The ear, the voice, the engine and the AI take the
/// time that they really take. Nothing may be said twice, done twice, lost or silent.
@MainActor private final class Talk {
    /// What the AI does for a sentence: so many milliseconds after the step before, this.
    typealias Plan = [(Int, Thought)]

    let bar: Bar
    /// By the first of these words that is in the sentence.
    private let plans: [(String, Plan)]
    private var plan: Task<Void, Never>?
    private var voice: Task<Void, Never>?
    private let start = ContinuousClock.now
    /// What happened, with the time.
    private(set) var log: [(Int, String)] = []
    private var seen = (said: 0, order: 0, did: 0, interrupts: 0, doing: "")

    init(_ plans: [(String, Plan)]) async {
        bar = await Bar()
        self.plans = plans
        bar.mind.canHold = true
        bar.talk.speaksFor = .seconds(1)
        (bar.hands.answerDelay, bar.hands.delay, bar.screen.delay) = (.milliseconds(60), .milliseconds(120), .milliseconds(80))
        bar.hands.knows = [
            "Open the chats": Self.press("Chats", rest: "the chats"), "the chats": Known(isMore: true),
            "Skip the ad": Known(order: Order(steps: [#"{"name":"Skip","type":"click","within":20}"#], doing: "Skip the ad", done: "clicked “Skip”")),
        ]
        bar.hands.knowsAtTheEnd = ["the chats.": Known(order: Order(steps: [#"{"ms":1,"type":"wait"}"#], doing: "", done: ""))]
        bar.mind.onTold = { [weak self] in self?.hears() }
    }

    static func press(_ name: String, rest: String) -> Known {
        Known(order: Order(steps: [#"{"name":"\#(name)","type":"click"}"#], doing: "Clicking \(name)", done: "clicked “\(name)”", rest: rest, asksAgain: true))
    }

    private func note(_ what: String) { log.append((Int((ContinuousClock.now - start) / .milliseconds(1)), what)) }

    private func hears() {
        look()
        let text = bar.mind.told.last?.text ?? ""
        note("AI hears: \(text)")
        let plan = plans.first { text.lowercased().contains($0.0) }?.1 ?? [(2000, .saying("(nothing)")), (0, .done)]
        self.plan?.cancel()
        self.plan = Task {
            for (time, thought) in plan {
                try? await Task.sleep(for: .milliseconds(time))
                while !Task.isCancelled, case .doing = thought, bar.mind.isHolding || bar.mind.handsWait.last == true {
                    try? await Task.sleep(for: .milliseconds(20))
                }
                guard !Task.isCancelled else { return }
                if thought != .done { note("AI: \(thought)") }
                bar.think(thought)
                look()
            }
        }
    }

    /// What is new since the last look.
    func look() {
        for deed in bar.hands.did[seen.did...] { note("hands: \(deed)") }
        for what in bar.hands.order[seen.order...] where what != "act" { note("engine: \(what)") }
        if bar.mind.interrupts > seen.interrupts {
            seen.interrupts = bar.mind.interrupts
            plan?.cancel()
            note("AI is interrupted")
        }
        for sentence in bar.voice.said[seen.said...] {
            note("EYE: \(sentence)")
            let before = voice, bar = bar
            voice = Task {
                await before?.value
                for _ in 0..<(300 + 60 * sentence.count) / 20 {
                    repeat { try? await Task.sleep(for: .milliseconds(20)) } while bar.voice.isPaused
                }
                // Only the last one ends the voice.
                if bar.voice.said.last == sentence { bar.voice.onSilence?() }
            }
        }
        (seen.said, seen.order, seen.did) = (bar.voice.said.count, bar.hands.order.count, bar.hands.did.count)
        if seen.doing != bar.state.doing {
            seen.doing = bar.state.doing
            note("shows: \(seen.doing)")
        }
    }

    func pass(_ milliseconds: Int) async {
        let end = ContinuousClock.now + .milliseconds(milliseconds)
        while .now < end {
            try? await Task.sleep(until: min(end, .now + .milliseconds(20)))
            look()
        }
    }

    /// `|` is a pause in which they think. `ends`: the ear hears the whole of it once more at the end, and then it can be other words.
    func says(_ sentence: String, ends: String? = nil) async {
        note("THEY: \(sentence)")
        let marks = CharacterSet(charactersIn: ".?!,")
        var said = ""
        for (part, words) in sentence.split(separator: "|").enumerated() {
            bar.ears.onFlow?(.begins)
            await pass(part == 0 ? 400 : 200)
            for word in words.split(separator: " ") {
                said += (said.isEmpty ? "" : " ") + word
                bar.ears.onHeard?(.words(said.trimmingCharacters(in: marks)))
                await pass(240)
            }
            let heard = said.trimmingCharacters(in: marks)
            bar.ears.onFlow?(.breath(heard))
            await pass(160)
            bar.ears.onFlow?(.pause(heard))
            await pass(700)
        }
        note("(the ear is sure that it is over)")
        bar.ears.onHeard?(.said(ends ?? said))
        await pass(20)
    }

    /// What was said, done and told, in its order, without the steps of the AI and the labels.
    var came: [String] {
        let kinds = ["AI hears", "AI is", "EYE", "hands", "engine"]
        return log.map(\.1).filter { what in kinds.contains { what.hasPrefix($0) } }
    }

    /// Everything with its time, to read.
    var written: String { log.map { String(format: "%7.2f  ", Double($0) / 1000) + $1 + "\n" }.joined() }
}

@MainActor struct TalksTests {
    private static func quick(_ says: String) -> Talk.Plan { [(2500, .doing("Clicking")), (400, .saying(says + " ")), (0, .done)] }
    private static let plans: [(String, Talk.Plan)] = [
        ("slow", [(14_000, .doing("Clicking")), (400, .saying("There it is. ")), (0, .done)]), ("close", quick("Closed.")),
        ("mail", quick("Here is your mail.")), ("letter", quick("The letter is open.")),
        // It presses something, and then it watches what comes of it.
        ("game", [
            (3000, .doing("Clicking")), (600, .doing("Thinking")), (2000, .doing("Watching the screen")), (18_000, .doing("Thinking")),
            (2000, .saying("It is done. ")), (0, .done),
        ]), ("weather", [(3000, .saying("Sunny. ")), (0, .done)]),
        ("note", quick("It is written. Shall I send it?")), ("yes", quick("Sent.")),
        ("explain", [(1500, .saying("It is a tax on goods from abroad. ")), (300, .saying("Who buys them pays it. ")), (0, .done)]),
    ]

    private struct Case: Sendable {
        var name: String
        /// What they say, how long they wait after it, and what the ear hears at the very end if that is something else.
        var says: [(String, Int, String?)]
        var comes: [String]
    }

    private static let game = "AI hears: Play the game", still = "EYE: Still on it."
    private static let note = ["AI hears: Write a note to Kim", "EYE: It is written.", "EYE: Shall I send it?", "AI hears: Let me see"]
    private static let press = "hands: \(Deed.steps(Talk.press("Chats", rest: "").order?.steps ?? []))"
    private static let cases = [
        Case(name: "a pause first, and then the end", says: [("Open the letter | to Kim.", 5000, nil)], comes: [
            "AI hears: Open the letter", "AI is interrupted", "AI hears: Open the letter to Kim", "EYE: The letter is open.",
        ]),
        Case(name: "going on after the ear was sure", says: [("Open the letter.", 500, nil), ("to Kim.", 5000, nil)], comes: [
            "AI hears: Open the letter", "AI is interrupted", "AI hears: Open the letter, to Kim", "EYE: The letter is open.",
        ]),
        Case(name: "many pauses cost little", says: [("Can you | open the | uh | letter | to Kim?", 5000, nil)], comes: [
            "AI hears: Can you open the uh letter", "AI is interrupted", "AI hears: Can you open the uh letter to Kim", "EYE: The letter is open.",
        ]),
        Case(name: "taking it back while it watches", says: [("Play the game.", 7000, nil), ("No, not that one, close it.", 5000, nil)], comes: [
            game, "engine: break off", "AI hears: No, not that one, close it.", "EYE: Closed.",
        ]),
        Case(name: "a second thought while it watches", says: [("Play the game.", 7000, nil), ("Actually, | open my mail.", 5000, nil)], comes: [
            game, "engine: break off", "AI hears: Actually, open my mail.", "EYE: Here is your mail.",
        ]),
        Case(name: "a yes soon after they have thought aloud", says: [
            ("Write a note to Kim.", 7000, nil), ("Let me see.", 500, nil), ("Yes, please.", 5000, nil),
        ], comes: note + ["AI is interrupted", "AI hears: Let me see, yes, please", "EYE: Sent."]),
        Case(name: "a yes some time after that", says: [
            ("Write a note to Kim.", 7000, nil), ("Let me see.", 5000, nil), ("Yes, please.", 5000, nil),
        ], comes: note + ["AI hears: Yes, please", "EYE: Sent."]),
        Case(name: "hurrying it costs nothing", says: [
            ("Play the game.", 1000, nil), ("Hello?", 3000, nil), ("Come on.", 1000, nil), ("Okay.", 16_500, nil),
        ], comes: [game, still, still, "EYE: It is done."]),
        Case(name: "a stop in the middle, and then something new", says: [
            ("Play the game.", 6000, nil), ("Stop.", 3000, nil), ("Open my mail.", 5000, nil),
        ], comes: [game, "engine: halt talk", "AI is interrupted", "engine: lift", "AI hears: Open my mail.", "EYE: Here is your mail."]),
        Case(name: "an order on top ends nothing", says: [("Play the game.", 7000, nil), ("And then open my mail.", 5000, nil)], comes: [
            game, "AI hears: And then open my mail.", "EYE: Here is your mail.",
        ]),
        Case(name: "nor does a question", says: [("Play the game.", 7000, nil), ("What is the weather?", 5000, nil)], comes: [
            game, "AI hears: What is the weather?", "EYE: Sunny.",
        ]),
        Case(name: "an AI that takes long is not disturbed by an okay", says: [("Open the slow page.", 8500, nil), ("Okay.", 6000, nil)], comes: [
            "AI hears: Open the slow page", "EYE: This takes me a moment.", "EYE: There it is.",
        ]),
        Case(name: "a film during an answer takes nothing away", says: [
            ("Explain a tariff.", 1900, nil), ("He never came back to her.", 3000, nil),
        ], comes: [
            "AI hears: Explain a tariff", "EYE: It is a tax on goods from abroad.", "EYE: Who buys them pays it.", "AI hears: He never came back to her.",
        ]),
        Case(name: "the answer comes while they ask whether it is there", says: [
            ("What is the weather?", 1300, nil), ("Hello? | Are you there?", 3000, nil), ("Hello?", 1000, nil),
        ], comes: ["AI hears: What is the weather", "EYE: Sunny.", "EYE: I'm here."]),
        Case(name: "what the engine did too early is told", says: [("Open the chats.", 5000, "Close the chats.")], comes: [
            press, "AI hears: Close the chats.\n(Since your last answer, done for me without you: clicked “Chats”.)", "EYE: Closed.",
        ]),
    ]

    /// Side by side, since each of them takes the time that it takes: half a minute.
    @Test func nothingIsSaidTwiceDoneTwiceLostOrSilent() async {
        var talks: [Talk] = []
        await withTaskGroup(of: Void.self) { group in
            for one in Self.cases {
                let talk = await Talk(Self.plans)
                talks.append(talk)
                group.addTask {
                    for (sentence, time, ends) in one.says {
                        await talk.says(sentence, ends: ends)
                        await talk.pass(time)
                    }
                }
            }
        }
        for (one, talk) in zip(Self.cases, talks) {
            #expect(talk.came == one.comes, "\(one.name)\n\(talk.written)")
            #expect(talk.bar.state.doing == "", "a label that is stuck: \(one.name)\n\(talk.written)")
        }
        let film = talks[Self.cases.firstIndex { $0.name.contains("film") } ?? 0].bar.voice
        #expect(!film.isPaused && film.hushes == 0, "the voice goes on")
    }
}
