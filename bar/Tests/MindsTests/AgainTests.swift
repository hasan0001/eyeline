import BarCore
import Foundation
import Testing

@testable import Minds

private let environment = ProcessInfo.processInfo.environment

@MainActor private final class NoEars: Ears {
    var onHeard: ((Heard) -> Void)?
    var onFlow: ((Flow) -> Void)?
    func open() async throws {}
    func close() {}
    func learn(_: String, wasForEyeline _: Bool) {}
}

@MainActor private final class NoVoice: Voice {
    var onSilence: (() -> Void)?
    func say(_: String) { Task { onSilence?() } }
    func hush() {}
    func pause() {}
    func resume() {}
}

/// Claude gets no picture of what else is on the screen. The list of what can be used is enough.
@MainActor private final class NoScreen: Screen {
    func warm() {}
    func now() async -> Sight { .same }
    func forget() {}
}

/// The real Claude, the real engine and the real hands; only the ears and the voice are stand-ins. It works in the app in front,
/// so it runs only when scripts/live/again.py has put a practice window there, and through its guard.
@MainActor @Test(.enabled(if: environment["EYELINE_LIVE_AGAIN"] != nil)) func theSecondTimeNeedsNoAI() async throws {
    let folder = FileManager.default.temporaryDirectory.appending(path: "again-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let url = try #require(environment["EYELINE_URL"].flatMap(URL.init)), token = { environment["EYELINE_TOKEN"] }
    #expect(url.port != 7878, "that is the owner's own engine")
    guard url.port != 7878 else { return }
    let mind = ClaudeMind(
        eyeline: URL(filePath: try #require(environment["EYELINE_PROGRAM"])), folder: folder.appending(path: "work"),
        memory: Memory(folder: folder.appending(path: "memory")))
    let ears = NoEars(), file = folder.appending(path: "habits.json")
    let talk = Conversation(
        ears: ears, voice: NoVoice(), mind: mind, screen: NoScreen(),
        hands: EngineHands(engine: url, token: token), habits: file, name: "Claude")
    talk.begin()
    defer { mind.stop() }
    func until(_ limit: Double, _ isSo: () -> Bool) async { for _ in 0..<Int(limit * 100) where !isSo() { try? await Task.sleep(for: .milliseconds(10)) } }
    await until(15) { talk.state.mode == .listening }
    for sentence in try #require(environment["EYELINE_LIVE_AGAIN"]).split(separator: "|").map(String.init) {
        ears.onFlow?(.begins)
        let words = sentence.split(separator: " ")
        for count in 1...words.count {
            ears.onHeard?(.words(words.prefix(count).joined(separator: " ")))
            try await Task.sleep(for: .milliseconds(150))
        }
        print("AGAIN\t\(sentence)\t\(Date().timeIntervalSince1970)")
        // As the ears do it: a breath after about 0.2 s, a pause, and then it is over.
        ears.onFlow?(.breath(sentence))
        try await Task.sleep(for: .milliseconds(100))
        ears.onFlow?(.pause(sentence))
        try await Task.sleep(for: .milliseconds(200))
        ears.onHeard?(.said(sentence + "."))
        try await Task.sleep(for: .milliseconds(300))
        await until(25) { talk.state.mode == .listening && talk.state.doing.isEmpty }
        print("AFTER\t\(talk.state.reply)\t\(talk.hasLearnt)")
    }
}
