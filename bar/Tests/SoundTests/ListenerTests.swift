import AVFoundation
import BarCore
import Speech
import Testing
@testable import Sound

let hasModel = ConditionTrait.enabled("Apple's English speech model is not on this Mac") {
    await SpeechTranscriber.installedLocales.contains { $0.identifier == "en_US" }
}

/// A microphone that hears what the test plays to it, twice as fast as a real one.
final class Tape: Microphone {
    private let sound = AsyncThrowingStream<RawSound, any Error>.makeStream()

    func open() async throws -> AsyncThrowingStream<RawSound, any Error> { sound.stream }
    func close() { sound.continuation.finish() }
    func breakDown() { sound.continuation.finish(throwing: Trouble("The microphone stopped working.")) }

    func play(_ samples: [Float], rate: Double) async throws {
        let size = Int(rate / 10)
        for start in stride(from: 0, to: samples.count, by: size) {
            let piece = Array(samples[start..<min(start + size, samples.count)])
            sound.continuation.yield(RawSound(samples: piece, rate: rate))
            try await Task.sleep(for: .milliseconds(50))
        }
    }

    /// Makes the words with `say`, which writes a file and plays nothing.
    func speak(_ text: String, volume: Float = 1, as voice: String = "Rishi") async throws {
        let (samples, rate) = try Self.voice(text, as: voice)
        try await play(samples.map { $0 * volume }, rate: rate)
    }

    static func voice(_ text: String, as voice: String) throws -> ([Float], Double) {
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID()).wav")
        defer { try? FileManager.default.removeItem(at: file) }
        let say = Process()
        say.executableURL = URL(filePath: "/usr/bin/say")
        say.arguments = ["-v", voice, "-o", file.path(), "--data-format=LEF32@22050", text]
        try say.run()
        say.waitUntilExit()
        let audio = try AVAudioFile(forReading: file)
        let buffer = AVAudioPCMBuffer(pcmFormat: audio.processingFormat, frameCapacity: AVAudioFrameCount(audio.length))!
        try audio.read(into: buffer)
        return (Array(UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength))), 22_050)
    }

    func beQuiet(for seconds: Double) async throws {
        try await play((0..<Int(seconds * 22_050)).map { _ in .random(in: -0.001...0.001) }, rate: 22_050)
    }
}

/// With the ear of macOS.
@MainActor @Suite(hasModel) struct ListenerTests {
    private let tape = Tape()
    private let listener: Listener
    private let heard = Notes()

    @MainActor private final class Notes {
        var all: [Heard] = []
        var flow: [Flow] = []
        var said: [String] { all.compactMap { if let text = $0.sentence { text } else { nil } } }
        var words: [String] { all.compactMap { if case .words(let text) = $0 { text } else { nil } } }
    }

    init() {
        listener = Listener(microphone: tape, names: ["ClickUp"], ear: nil)
        listener.onHeard = { [heard] in heard.all.append($0) }
        listener.onFlow = { [heard] in heard.flow.append($0) }
    }

    @Test func leavesAFilmInTheRoomToItself() async throws {
        try await listener.open()
        for sentence in ["Open the calendar.", "What is on my screen?", "Write a mail to Tom.", "Show me the next one."] {
            try await tape.speak(sentence)
            try await tape.beQuiet(for: 1.6)
        }
        try await Task.sleep(for: .milliseconds(400))
        let known = heard.said
        #expect(known.count >= 4)
        known.forEach { listener.learn($0, wasForEyeline: true) }
        // Thirty decibels less: from the other end of the room.
        try await tape.speak("He never came back to the little house by the river.", volume: 0.03)
        try await tape.beQuiet(for: 1.6)
        try await Task.sleep(for: .milliseconds(400))
        #expect(heard.said.count == known.count && !heard.words.contains { $0.contains("house") }, "\(heard.said)")
        // The person goes on.
        try await tape.speak("Open the calendar.")
        try await tape.beQuiet(for: 1.6)
        try await Task.sleep(for: .milliseconds(400))
        #expect(heard.said.count == known.count + 1)
        listener.close()
    }

    /// Somebody talks all the time, and louder than the owner. Only the owner is heard, and what they say is whole.
    /// Also when the Mac is so busy that each look at the voice takes a while: the tape runs twice as fast, so 0.3 seconds are 0.6.
    @Test(.enabled(if: Models.folder("who", with: "README.md") != nil && OwnEar.isHere), arguments: [0, 0.2, 0.35])
    func followsItsOwnerAmongOthers(lookTakes: Double) async throws {
        let model = Models.folder("who", with: "README.md")!
        let sentences = ["The calendar is on the left side of the screen.", "Please move the second clip a little to the right.",
                         "I would like to see the numbers of last week.", "Can you read the last message to me again?"]
        let sounds = try sentences.map { text in
            var slicer = Slicer()
            let (samples, rate) = try Tape.voice(text, as: "Rishi")
            return slicer.cut(RawSound(samples: samples, rate: rate)).flatMap(\.samples)
        }
        let voice = try await Owner.learn(from: sounds, model: model).voice
        let ear = try #require(OwnEar.find(names: []))
        for _ in 0..<20 where await !ear.prepare() {}
        let listener = Listener(microphone: tape, names: [], ear: ear, owner: Slow(Owner(model: model, voice: voice), by: lookTakes))
        listener.onHeard = { [heard] in heard.all.append($0) }
        listener.onFlow = { [heard] in heard.flow.append($0) }
        try await listener.open()
        try await tape.speak("He never came back to the little house by the river.", volume: 0.5, as: "Samantha")
        #expect(heard.said.isEmpty && heard.words.isEmpty && heard.flow.isEmpty, "\(heard.said)")
        try await tape.speak("Open the calendar and show me tomorrow.", volume: 0.5)
        try await tape.speak("And nobody knew where the old man had gone that night.", volume: 0.5, as: "Samantha")
        try await tape.beQuiet(for: 1.6)
        try await Task.sleep(for: .milliseconds(400))
        #expect(heard.said.count == 1 && heard.said[0].lowercased().contains("open the calendar and show me tomorrow"), "\(heard.said)")
        #expect(!heard.words.contains { $0.contains("river") || $0.contains("night") }, "\(heard.words)")

        // A short order in a quiet room.
        try await tape.speak("Scroll down.")
        try await tape.beQuiet(for: 1.6)
        try await Task.sleep(for: .milliseconds(400))
        #expect(heard.said.count == 2 && heard.said.last?.lowercased().contains("scroll down") == true, "\(heard.said)")
        listener.close()
    }

    /// Nobody has recorded anything. After some sentences that were for Eyeline it knows whom to follow.
    @Test(.enabled(if: Models.folder("who", with: "README.md") != nil && OwnEar.isHere)) func findsOutWhoseItIs() async throws {
        let model = Models.folder("who", with: "README.md")!
        let ear = try #require(OwnEar.find(names: []))
        for _ in 0..<20 where await !ear.prepare() {}
        let newcomer = Newcomer(model: model) { Owner(model: model, voice: $0) }
        let listener = Listener(microphone: tape, names: [], ear: ear, newcomer: newcomer)
        listener.onHeard = { [heard, listener] in
            heard.all.append($0)
            if let text = $0.sentence { listener.learn(text, wasForEyeline: !text.lowercased().contains("river")) }
        }
        try await listener.open()
        for (i, text) in ["Open the calendar for me.", "What do I have to do tomorrow?", "Please show me the last message.", "He came back to the river.",
                          "Move the second clip to the right.", "Now write a mail to a friend.", "Scroll down to the end of the page."].enumerated() {
            #expect(!listener.knowsOwner)
            try await tape.speak(text, as: i == 3 ? "Samantha" : "Rishi")
            try await tape.beQuiet(for: 1.7)
        }
        // The looks come one after the other, and the Mac may be busy.
        for _ in 0..<50 where !listener.knowsOwner { try await Task.sleep(for: .milliseconds(100)) }
        #expect(listener.knowsOwner && heard.all.count { $0 == .knowsOwner } == 1, "\(heard.said)")
        let known = heard.said.count
        try await tape.speak("And nobody knew where the old man had gone that night.", as: "Samantha")
        try await tape.beQuiet(for: 1.7)
        try await tape.speak("Close the window, please.", as: "Rishi")
        try await tape.beQuiet(for: 1.7)
        try await Task.sleep(for: .milliseconds(400))
        #expect(heard.said.count == known + 1 && heard.said.last?.contains("window") == true, "\(heard.said)")
        listener.close()
    }

    @Test func hearsOneThoughtOverAPauseAndThenTheNext() async throws {
        try await listener.open()
        try await tape.speak("Move this clip to the end and [[slnc 900]] then open click up.")
        try await tape.beQuiet(for: 1.7)
        try await tape.speak("What time is it now?")
        try await tape.beQuiet(for: 1.7)
        listener.close()

        try #require(heard.said.count == 2)
        // The "and" before the pause is sometimes lost.
        #expect(heard.said[0].hasPrefix("Move this clip to the end"))
        #expect(heard.said[0].hasSuffix("ClickUp."))
        #expect(heard.said[1] == "What time is it now?")
        // The words come while the person still speaks, and nothing comes twice.
        #expect(heard.words.count > 3 && heard.words[0].count < 40)
        #expect(Set(heard.words).count == heard.words.count)
    }

    @Test func bringsAllWordsInABreathBeforeTheTurnIsOver() async throws {
        try await listener.open()
        try await tape.beQuiet(for: 0.5)
        try await tape.speak("Go back.")
        try await tape.beQuiet(for: 1.7)
        #expect(heard.said.count == 1)
        let pause = try #require(heard.flow.first { if case .pause = $0 { true } else { false } })
        #expect(heard.flow.first == .begins && pause == .pause(heard.words.last!))
        #expect(heard.words.last!.lowercased().hasPrefix("go back"))
        #expect(heard.all.contains { if case .level(let level) = $0 { level > 0 } else { false } })
        #expect(heard.all.last { if case .level = $0 { true } else { false } } == .level(0))
    }

    @Test func hearsNothingInAQuietRoom() async throws {
        try await listener.open()
        try await tape.beQuiet(for: 2)
        #expect(heard.said.isEmpty && heard.words.isEmpty)
        // Nothing changes, so nothing is said.
        #expect(heard.all.isEmpty && heard.flow.isEmpty)
    }

    @Test func saysWhyItStopped() async throws {
        try await listener.open()
        tape.breakDown()
        try await Task.sleep(for: .milliseconds(100))
        #expect(heard.all == [.failed("The microphone stopped working.")])
    }

    @Test func isSilentOnceClosed() async throws {
        try await listener.open()
        try await tape.speak("Open the")
        listener.close()
        heard.all = []
        try await Task.sleep(for: .milliseconds(500))
        #expect(heard.all.isEmpty)
    }
}

/// With the ear of its own, if `scripts/ear.sh` has put its model on this Mac.
@MainActor @Suite(.enabled(if: OwnEar.isHere)) struct OwnEarTests {
    private let tape = Tape()

    /// Everything it said it heard, and whether each sentence was already known in the breath before its end.
    private func hear(_ play: (Tape) async throws -> Void) async throws -> (said: [String], breaths: [String]) {
        let ear = try #require(OwnEar.find(names: ["ClickUp"]))
        for _ in 0..<300 where await !ear.prepare() {}
        let listener = Listener(microphone: tape, names: ["ClickUp"], ear: ear)
        var said: [String] = [], breaths: [String] = []
        listener.onHeard = { if let text = $0.sentence { said.append(text) } }
        listener.onFlow = { if case .breath(let text) = $0 { breaths.append(text) } }
        try await listener.open()
        try await play(tape)
        listener.close()
        return (said, breaths)
    }

    @Test func hearsACommandInTheBreathAfterIt() async throws {
        let (said, breaths) = try await hear {
            try await $0.beQuiet(for: 0.5)
            try await $0.speak("Go to the next tab.")
            try await $0.beQuiet(for: 1.7)
        }
        #expect(said == ["Go to the next tab."] && breaths == said)
    }

    @Test func hearsQuietPeople() async throws {
        let (said, _) = try await hear {
            try await $0.speak("Open click up and show me my inbox.", volume: 0.02)
            try await $0.beQuiet(for: 1.7)
        }
        #expect(said == ["Open ClickUp and show me my inbox."])
    }

    /// Longer than the model takes at once.
    @Test func losesNothingOfALongStory() async throws {
        let story = "First open the folder with the pictures of last summer and look for the one with the red boat on the lake, "
            + "then make a copy of it because I want to keep the old one as it is, and write the name of the town under it in small "
            + "white letters, and when all of that is done send me a short message so that I know that I can print it tomorrow morning."
        let (said, _) = try await hear {
            try await $0.speak(story)
            try await $0.beQuiet(for: 2)
        }
        let all = said.joined(separator: " ").lowercased()
        for words in ["pictures of last summer", "red boat on the lake", "keep the old one", "name of the town", "white letters", "short message", "tomorrow morning"] {
            #expect(all.contains(words), "\(words) is missing in: \(all)")
        }
    }

    @Test func hearsNoWordsInABump() async throws {
        let (said, _) = try await hear {
            try await $0.beQuiet(for: 0.5)
            try await $0.play((0..<6_000).map { Float.random(in: -0.4...0.4) * exp(-Float($0) / 900) }, rate: 22_050)
            try await $0.beQuiet(for: 1.7)
        }
        #expect(said.isEmpty)
    }
}

extension Heard {
    /// Whether it is sure of the words or not.
    var sentence: String? {
        switch self {
        case .said(let text), .guess(let text): text
        case .level, .words, .failed, .knowsOwner: nil
        }
    }
}

/// Knows a voice as somebody does on a busy computer.
private struct Slow: KnowsVoice {
    let owner: any KnowsVoice, seconds: Double
    init(_ owner: any KnowsVoice, by seconds: Double) { (self.owner, self.seconds) = (owner, seconds) }
    func likeness(_ samples: [Float]) async -> Float? {
        try? await Task.sleep(for: .seconds(seconds))
        return await owner.likeness(samples)
    }
    func sentenceEnded(isOwners: Bool) { owner.sentenceEnded(isOwners: isOwners) }
}
