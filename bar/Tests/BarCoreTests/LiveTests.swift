import Foundation
import Testing

@testable import BarCore

private let environment = ProcessInfo.processInfo.environment

/// The bar with its real hands and a real engine; only the ears, the voice and the AI are stand-ins. It works in the app in
/// front, so it runs only when scripts/live/spoken.py has put a test window there.
@MainActor private final class WatchedHands: Hands {
    let real: EngineHands
    var did: [(deed: Deed, outcome: Outcome, over: ContinuousClock.Instant)] = []

    init(_ real: EngineHands) { self.real = real }
    var apps: [String] { real.apps }
    var front: String? { real.front }
    var staysReady: Bool {
        get { real.staysReady }
        set { real.staysReady = newValue }
    }
    func getReady() { real.getReady() }
    func look() async -> Things? { await real.look() }
    func folders(named name: String) async -> [Folder] { await real.folders(named: name) }
    func act(_ deed: Deed, in app: String?) async -> Outcome {
        let outcome = await real.act(deed, in: app)
        did.append((deed, outcome, .now))
        return outcome
    }
}

@MainActor @Test(.enabled(if: environment["EYELINE_LIVE_SAY"] != nil)) func whatIsSaidIsDoneByTheRealEngine() async throws {
    let url = try #require(environment["EYELINE_URL"].flatMap(URL.init))
    let hands = WatchedHands(EngineHands(engine: url, token: { environment["EYELINE_TOKEN"] }))
    let ears = FakeEars(), mind = FakeMind()
    let talk = Conversation(ears: ears, voice: FakeVoice(), mind: mind, screen: FakeScreen(), hands: hands, name: "Claude")
    talk.begin()
    try await Task.sleep(for: .milliseconds(300))
    mind.onThought?(.ready)
    for sentence in try #require(environment["EYELINE_LIVE_SAY"]).split(separator: "|").map(String.init) {
        let (deeds, told) = (hands.did.count, mind.told.count)
        // Word by word, as somebody says it.
        ears.onFlow?(.begins)
        let words = sentence.split(separator: " ")
        for count in 1...words.count {
            ears.onHeard?(.words(words.prefix(count).joined(separator: " ")))
            try await Task.sleep(for: .milliseconds(150))
        }
        let end = ContinuousClock.now
        ears.onFlow?(.breath(sentence))
        try await Task.sleep(for: .milliseconds(60))
        ears.onFlow?(.pause(sentence))
        try await Task.sleep(for: .milliseconds(240))
        ears.onHeard?(.said(sentence + "."))
        let deadline = end + .seconds(3)
        while hands.did.count == deeds, mind.told.count == told, .now < deadline { try await Task.sleep(for: .milliseconds(5)) }
        // After the last word the recogniser needs its own time, which is not in here.
        if hands.did.count > deeds, let last = hands.did.last {
            print("SPOKEN\t\(sentence)\t\(Int((last.over - end) / .milliseconds(1)))\t\(last.outcome)")
        } else {
            print("SPOKEN\t\(sentence)\t-\t\(mind.told.count > told ? "left to the AI" : "nothing happened")")
        }
        try await Task.sleep(for: .milliseconds(300))
    }
}
