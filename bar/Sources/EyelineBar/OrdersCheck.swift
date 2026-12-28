import AppKit
import BarCore
import Minds

/// Says orders to the real eye as somebody would, word by word, and measures how long that person waits. The microphone and the
/// voice are stand-ins, so nobody hears anything. The AI, the engine and the apps are real: somebody has to have allowed it, and
/// to keep their hands off meanwhile. `file` has one order in each line, `folder` is for the AI's notes.
@MainActor func checkOrders(_ file: URL, folder: URL) async throws {
    let orders = try String(contentsOf: file, encoding: .utf8).split(separator: "\n").map(String.init)
    let home = URL.homeDirectory.appending(path: ".eyeline"), engine = Engine()
    let token = { (try? String(contentsOf: home.appending(path: "token"), encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines) }
    let ears = ScriptedEars(), voice = ScriptedVoice(), hands = TimedHands(EngineHands(engine: engine.address, token: token))
    let mind = ClaudeMind(eyeline: engine.program, folder: folder, memory: Memory(folder: folder.appending(path: "memory")),
        // Something that writes down what goes in and out.
        claude: ProcessInfo.processInfo.environment["EYELINE_CHECK_CLAUDE"].map { URL(filePath: $0) })
    let talk = Conversation(
        ears: ears, voice: voice, mind: mind, screen: EngineScreen(engine: engine.address, token: token, start: engine.start),
        hands: hands, habits: folder.appending(path: "habits.json"), name: "Claude")
    var isAlone = true
    mind.onMoment = { if $0 == "speaks" || $0.hasPrefix("begins") { isAlone = false } }
    talk.begin()
    await wait(upTo: .seconds(40)) { talk.state.mode == .listening }
    try? await Task.sleep(for: .seconds(1))
    for order in orders {
        guard handsOff() > 3 else {
            print("SOMEBODY USES THE MAC: the rest is left out")
            break
        }
        await say(order, to: ears)
        let end = ContinuousClock.now, before = voice.said.count
        (hands.last, isAlone) = (nil, true)
        var first: ContinuousClock.Instant?, steps: [String] = [], doing = ""
        fallSilent(after: order, ears)
        // It is over when it neither thinks nor does anything for a moment.
        var calm: ContinuousClock.Instant?
        while .now - end < .seconds(60) {
            let state = talk.state
            if state.doing != doing {
                doing = state.doing
                if !doing.isEmpty {
                    first = first ?? .now
                    steps.append("\(seconds(.now - end)) \(doing)")
                }
            }
            if let question = state.question {
                steps.append("\(seconds(.now - end)) ASKS \(question.text.prefix(90))")
                talk.answer(question, allow: false)
            }
            // Nothing is certain before the sentence is over, which `fallSilent` says.
            let isBusy = state.mode == .thinking || state.mode == .asking || hands.isActing || .now - end < .milliseconds(650)
            calm = isBusy ? nil : calm ?? .now
            if let calm, .now - calm > .milliseconds(700) { break }
            try? await Task.sleep(for: .milliseconds(5))
        }
        // What the hands do alone is over when the engine says so, and nobody thinks before that.
        let done = isAlone ? hands.last ?? calm ?? .now : calm ?? .now
        print("ORDER \(order)\n  \(isAlone ? "without the AI, " : "")first \(first.map { seconds($0 - end) } ?? "-")  done \(seconds(done - end))  said \(voice.said.dropFirst(before).joined(separator: " "))")
        steps.forEach { print("    \($0)") }
        fflush(stdout)
        // What the AI still looks at on its own is not to be cut off, and the next order is another matter.
        try? await Task.sleep(for: .seconds(3))
    }
    talk.quit()
}

@MainActor private func say(_ order: String, to ears: ScriptedEars) async {
    ears.onFlow?(.begins)
    let words = order.split(separator: " ")
    for count in 1...words.count {
        ears.onHeard?(.words(words.prefix(count).joined(separator: " ")))
        try? await Task.sleep(for: .milliseconds(count == words.count ? 0 : 120))
    }
}

/// The silences after the last word, as `Turn` counts them.
@MainActor private func fallSilent(after order: String, _ ears: ScriptedEars) {
    Task {
        try? await Task.sleep(for: .milliseconds(140))
        ears.onFlow?(.breath(order))
        try? await Task.sleep(for: .milliseconds(100))
        ears.onFlow?(.pause(order))
        try? await Task.sleep(for: .milliseconds(360))
        ears.onHeard?(.said(order + "."))
    }
}

@MainActor private func wait(upTo time: Duration, until isSo: () -> Bool) async {
    let end = ContinuousClock.now + time
    while !isSo(), .now < end { try? await Task.sleep(for: .milliseconds(20)) }
}

private func seconds(_ time: Duration) -> String { String(format: "%.2f", time / .seconds(1)) }

/// How long nobody has touched the mouse or the keyboard, in seconds.
private func handsOff() -> Double {
    CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: CGEventType(rawValue: ~0)!)
}

@MainActor private final class ScriptedEars: Ears {
    var onHeard: ((Heard) -> Void)?
    var onFlow: ((Flow) -> Void)?
    func open() async throws {}
    func close() {}
}

/// The real hands, and when they have done something.
@MainActor private final class TimedHands: Hands {
    private let real: EngineHands
    private(set) var isActing = false
    var last: ContinuousClock.Instant?
    init(_ real: EngineHands) { self.real = real }

    func act(_ deed: Deed, in app: String?) async -> Outcome {
        isActing = true
        defer { (isActing, last) = (false, .now) }
        return await real.act(deed, in: app)
    }

    var apps: [String] { real.apps }
    var front: String? { real.front }
    var nameInFront: String? { real.nameInFront }
    var staysReady: Bool {
        get { real.staysReady }
        set { real.staysReady = newValue }
    }
    func getReady() { real.getReady() }
    func look() async -> Things? { await real.look() }
    func look(in app: String) async -> Things? { await real.look(in: app) }
    func folders(named name: String) async -> [Folder] { await real.folders(named: name) }
    func handled(within time: Duration) async -> [Handled]? { await real.handled(within: time) }
    func order(_ text: String, isOver: Bool) async -> Known? { await real.order(text, isOver: isOver) }
    func clearStep(of text: String) async -> Order? { await real.clearStep(of: text) }
    func learn(_ text: String, reply: String) { real.learn(text, reply: reply) }
    func wrong(all: Bool) { real.wrong(all: all) }
    var hasLearnt: Bool { real.hasLearnt }
    func halt(_ what: Halt) { real.halt(what) }
    func lift() async -> Bool { await real.lift() }
}

@MainActor private final class ScriptedVoice: Voice {
    var onSilence: (() -> Void)?
    var said: [String] = []
    func say(_ sentence: String) {
        said.append(sentence)
        Task { onSilence?() }
    }
    func hush() {}
    func pause() {}
    func resume() {}
}
