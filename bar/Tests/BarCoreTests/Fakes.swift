import Foundation

@testable import BarCore

let sea = Data([1]), hill = Data([2])

@MainActor final class FakeEars: Ears {
    var onHeard: ((Heard) -> Void)?
    var onFlow: ((Flow) -> Void)?
    var isOpen = false
    var refusal: (any Error)?
    var delay = Duration.zero, opened = 0
    func open() async throws {
        opened += 1
        try? await Task.sleep(for: delay)
        if let refusal { throw refusal }
        isOpen = true
    }
    func close() { isOpen = false }
    var learned: [String] = []
    func learn(_ sentence: String, wasForEyeline: Bool) { learned.append("\(sentence) \(wasForEyeline)") }
}

@MainActor final class FakeVoice: Voice {
    var onSilence: (() -> Void)?
    var said: [String] = []
    var hushes = 0
    func say(_ sentence: String) { said.append(sentence) }
    func hush() {
        hushes += 1
        isPaused = false
    }
    var isPaused = false, pauses = 0
    func pause() { (isPaused, pauses) = (true, pauses + 1) }
    func resume() { isPaused = false }
}

@MainActor final class FakeMind: Mind {
    var handsWait: [Bool] = []
    func letHandsWait(_ on: Bool) { handsWait.append(on) }

    var onThought: ((Thought) -> Void)?
    var told: [Message] = []
    var answers: [String] = []
    var starts = 0, interrupts = 0, isRunning = false
    var refusal: String?
    var worksAlone = false
    var savesUsage = false, canSaveUsage = true
    /// It can begin before a sentence is over.
    var canHold = false
    var isHolding = false, releases = 0
    /// Whether what does no harm may go out before the end of the sentence.
    var letsHarmless: [Bool] = []
    func letHarmlessOut(_ on: Bool) { letsHarmless.append(on) }
    func hold() -> Bool {
        isHolding = canHold
        return canHold
    }
    func release() {
        isHolding = false
        releases += 1
    }
    func start() {
        starts += 1
        isRunning = true
        if let refusal { onThought?(.failed(refusal)) }
    }
    var onTold: (() -> Void)?
    func tell(_ message: Message) {
        told.append(message)
        onTold?()
    }
    func answer(id: String, allow: Bool) { answers.append("\(id) \(allow)") }
    var forgets = 0
    func forget() { forgets += 1 }
    func interrupt() {
        interrupts += 1
        isHolding = false
        onThought?(.done)
    }
    /// What it was told to end in the background.
    var stopped: [String] = []
    func stopTask(_ id: String) { stopped.append(id) }
    func stop() { isRunning = false }

    /// How often the page was opened, and what waits for the person there.
    var pages = 0
    private var page: CheckedContinuation<Bool, Never>?
    func signIn() async -> Bool {
        pages += 1
        return await withCheckedContinuation { page = $0 }
    }
    func cancelSignIn() { approve(false) }
    func approve(_ isDone: Bool) {
        page?.resume(returning: isDone)
        page = nil
    }
}

@MainActor final class FakeScreen: Screen {
    var views: [Sight] = []
    var delay = Duration.zero
    var warmed = 0, forgotten = 0
    func forget() { forgotten += 1 }
    func warm() { warmed += 1 }
    var trouble: String?
    func trouble() async -> String? {
        warmed += 1
        return trouble
    }
    func now() async -> Sight {
        let view = views.isEmpty ? .same : views.removeFirst()
        let delay = delay
        self.delay = .zero
        try? await Task.sleep(for: delay)
        return view
    }
}

@MainActor final class FakeHands: Hands {
    var apps = ["Notes", "Slack", "Mail"], front: String? = "com.apple.mail"
    var things: Things? = Things(app: "Mail", elements: [])
    var folders: [Folder] = []
    var outcome = Outcome.done(byMouse: false)
    var delay = Duration.zero, lookDelay = Duration.zero
    var did: [Deed] = [], looks = 0
    var staysReady = false, timesReady = 0
    var onAct: ((Deed) -> Void)?
    /// What the AI did, as the engine would tell it, how long it takes to tell that, and for which time it was asked last.
    var used: [Handled] = [], usedDelay = Duration.zero, usedWithin: Duration?
    func handled(within: Duration) async -> [Handled]? {
        usedWithin = within
        if usedDelay > .zero { try? await Task.sleep(for: usedDelay) }
        return used
    }
    func getReady() { timesReady += 1 }
    /// Stops, lifts and what was done, in their order.
    var order: [String] = []
    func halt(_ what: Halt) { order.append("halt \(what)") }
    var liftDelay = Duration.zero, lifts = true
    func lift() async -> Bool { await lift("lift") }
    func breakOff() async -> Bool { await lift("break off") }
    private func lift(_ what: String) async -> Bool {
        order.append(what)
        if liftDelay > .zero { try? await Task.sleep(for: liftDelay) }
        return lifts
    }
    /// How often the engine was told that they speak.
    var speaks = 0
    func theySpeak() { speaks += 1 }
    func look() async -> Things? {
        looks += 1
        try? await Task.sleep(for: lookDelay)
        return things
    }
    /// What can be used in apps that are not in front, how long they take, and which were looked at.
    var others: [String: Things] = [:], otherDelay = Duration.zero, looked: [String] = []
    var nameInFront: String? = "Mail"
    func look(in app: String) async -> Things? {
        looked.append(app)
        try? await Task.sleep(for: otherDelay)
        return Task.isCancelled ? nil : others[app]
    }
    func folders(named: String) async -> [Folder] { folders }
    /// What the engine knows by the words, and what only when no more come after them. An older one cannot be asked.
    var knows: [String: Known] = [:], knowsAtTheEnd: [String: Known] = [:], isOld = false
    var answerDelay = Duration.zero
    /// "open the bills, over", with the app in front when that is not Mail.
    var asked: [String] = []
    /// What it was told to learn and to forget.
    var lessons: [String] = [], hasLearnt = false
    func order(_ text: String, isOver: Bool) async -> Known? {
        asked.append(text + (isOver ? ", over" : "") + (front == "com.apple.mail" ? "" : " in \(front ?? "")"))
        let answer = (isOver ? knowsAtTheEnd[text] : nil) ?? knows[text] ?? Known()
        if answerDelay > .zero { try? await Task.sleep(for: answerDelay) }
        return isOld ? nil : answer
    }
    /// The first step of what they are still saying, by the words so far.
    var clear: [String: Order] = [:], askedMeanwhile: [String] = []
    func clearStep(of text: String) async -> Order? {
        askedMeanwhile.append(text)
        return clear[text]
    }
    func learn(_ text: String, reply: String) { lessons.append("\(text) -> \(reply)") }
    func wrong(all: Bool) { lessons.append(all ? "forget all" : "wrong") }
    func act(_ deed: Deed, in app: String?) async -> Outcome {
        did.append(deed)
        order.append("act")
        onAct?(deed)
        try? await Task.sleep(for: delay)
        // Nobody waits for it any more, so the engine has left it.
        return Task.isCancelled ? .failed("Eyeline does not answer.") : outcome
    }
}

@MainActor struct Bar {
    let ears = FakeEars(), voice = FakeVoice(), mind = FakeMind(), screen = FakeScreen(), hands = FakeHands()
    let talk: Conversation
    var state: BarState { talk.state }

    init(habits: URL? = nil, usage: URL? = nil) async {
        talk = Conversation(ears: ears, voice: voice, mind: mind, screen: screen, hands: hands, habits: habits, usage: usage, name: "Claude")
        talk.speaksFor = .milliseconds(30)
        talk.begin()
        await rest()
        mind.onThought?(.ready)
    }

    func rest() async { try? await Task.sleep(for: .milliseconds(20)) }
    /// At most 1.5 seconds. For what a busy Mac does not do within a rest.
    func until(_ isSo: () -> Bool) async { for _ in 0..<150 where !isSo() { try? await Task.sleep(for: .milliseconds(10)) } }
    func lookAtTheQuestion() async { try? await Task.sleep(for: .milliseconds(750)) }
    func hear(_ heard: Heard...) async {
        heard.forEach { ears.onHeard?($0) }
        await rest()
    }
    /// The words, a breath and a pause after them, all known.
    func pause(after text: String) async {
        ears.onHeard?(.words(text))
        ears.onFlow?(.breath(text))
        ears.onFlow?(.pause(text))
        await rest()
    }
    func think(_ thoughts: Thought...) { thoughts.forEach { mind.onThought?($0) } }
}
