import Foundation
import Testing
@testable import Sound

/// The program from `voice/`, built with `cargo build --release`, and the model that `scripts/voice.sh` has put there.
private let program = URL(filePath: #filePath).appending(path: "../../../../voice/target/release/eyeline-voice").standardizedFileURL
private let model = ProcessInfo.processInfo.environment["EYELINE_VOICE_MODEL"].map { URL(filePath: $0) }
    ?? URL.applicationSupportDirectory.appending(path: "Eyeline/voice/phonon")
private let hasVoice = ConditionTrait.enabled(
    if: [program, model].allSatisfy { FileManager.default.fileExists(atPath: $0.path(percentEncoded: false)) },
    "needs the natural voice: scripts/voice.sh")

@MainActor private func natural() -> NaturalVoice {
    NaturalVoice(program: program, arguments: [model.path(percentEncoded: false), "easton"])
}

/// A voice that does what this shell script does.
@MainActor private func broken(_ script: String) -> NaturalVoice {
    NaturalVoice(program: URL(filePath: "/bin/sh"), arguments: ["-c", script])
}

/// These speakers play twenty times as fast as real ones, and would leave gaps inside the words if they began at once.
private func untilItIsMade() async throws { try await Task.sleep(for: .seconds(1)) }

/// Only one of them at a time: they measure how long things take.
@MainActor @Suite(.serialized, .timeLimit(.minutes(1))) struct NaturalVoiceTests {
    @Test(hasModel, hasVoice) func saysEverySentenceInOrder() async throws {
        let talk = Talk(natural())
        talk.speaker.say("Your video is ready.")
        talk.speaker.say("It looks good.")
        talk.speaker.say("The title is on the left.")
        talk.speaker.say("Do you want to see it?")
        try await untilItIsMade()
        let text = "your video is ready. it looks good. the title is on the left. do you want to see it?"
        #expect(await talk.hears(text, in: try await talk.listen()) == text)
    }

    /// The next sentence starts it again, and nobody takes the end for a fault.
    @Test func itMayRestWhenItHasNothingToSay() async throws {
        let voice = broken(#"read order number text; printf "\\$number\0\0\0\0\0\0\0""#)
        var made: [String] = []
        voice.onMade = {
            switch $0 {
            case .sound: made.append("sound")
            case .done: made.append("done")
            case .failed: made.append("failed")
            }
        }
        for _ in 0..<3 {
            voice.make("Hello.")
            for _ in 0..<200 where voice.processNumber != nil { try await Task.sleep(for: .milliseconds(5)) }
            #expect(voice.processNumber == nil)
        }
        #expect(made == ["done", "done", "done"])
    }

    @Test(hasVoice) func startsToSpeakAtOnce() async throws {
        let voice = natural(), clock = ContinuousClock()
        var first: ContinuousClock.Instant?, isDone = false
        voice.onMade = {
            if case .sound = $0, first == nil { first = clock.now }
            if case .done = $0 { isDone = true }
        }
        func delay(_ text: String) async throws -> Duration {
            (first, isDone) = (nil, false)
            let start = clock.now
            voice.make(text)
            while !isDone { try await Task.sleep(for: .milliseconds(2)) }
            return start.duration(to: try #require(first))
        }
        _ = try await delay("Hello.")
        for text in ["Yes.", "I can see your browser with three tabs open.", "The video is ready, and I have put the title on the left side, so that you can see the bridge."] {
            var best = Duration.seconds(9)
            for _ in 0..<5 { best = min(best, try await delay(text)) }
            #expect(best < .milliseconds(100), "\(text)")
        }
    }

    @Test(hasModel, hasVoice) func hushForgetsTheRestAndTheNextSentenceIsHeard() async throws {
        let talk = Talk(natural())
        talk.speaker.say("The green elephant walks over the bridge, and then it goes on to the market in the old town.")
        talk.speaker.say("The yellow elephant follows it.")
        try await talk.untilItSpeaks()

        talk.speaker.hush()
        try await Task.sleep(for: .milliseconds(50))
        // Only the last wave dies away, in less than 5 ms.
        #expect(try talk.speakers.next().dropFirst(120).allSatisfy { $0 == 0 })

        talk.speaker.say("Now it is something else.")
        try await untilItIsMade()
        #expect(await talk.hears("now it is something else.", in: try await talk.listen()) == "now it is something else.")
    }

    @Test(hasVoice) func hushIsNotSilenceByItself() async throws {
        let talk = Talk(natural())
        var silences = 0
        talk.speaker.onSilence = { silences += 1 }
        talk.speaker.say("The green elephant walks over the bridge.")
        try await Task.sleep(for: .milliseconds(100))
        talk.speaker.hush()
        try await Task.sleep(for: .milliseconds(700))
        #expect(silences == 0)
    }

    @Test func aVoiceIsChosenByName() {
        #expect(NaturalVoice.speaker(chosen: nil) == "easton" && NaturalVoice.speaker(chosen: "Miles") == "miles")
        #expect(NaturalVoice.speaker(chosen: "nobody") == "easton")
    }

    @Test(hasVoice, arguments: ["", " ", "..."]) func aSentenceWithoutWordsEndsToo(_ text: String) async throws {
        let talk = Talk(natural())
        talk.speaker.say(text)
        _ = try await talk.listen()
    }

    @Test(hasModel) func anotherVoiceSpeaksWhenThisOneCannotStart() async throws {
        let talk = Talk(NaturalVoice(program: URL(filePath: "/nowhere/eyeline-voice"), arguments: []))
        talk.speaker.say("The video is ready.")
        talk.speaker.say("The title is on the left.")
        #expect(await talk.hears("the video is ready. the title is on the left.", in: try await talk.listen()) == "the video is ready. the title is on the left.")
    }

    /// It ends at the first order, says nothing at all, or gives something else than sound.
    @Test(hasModel, arguments: ["read line; exit 1", "sleep 20", "echo this is not sound; sleep 20"])
    func anotherVoiceSpeaksWhenThisOneFails(_ script: String) async throws {
        let voice = broken(script)
        voice.patience = .milliseconds(300)
        let talk = Talk(voice)
        talk.speaker.say("The video is ready.")
        talk.speaker.say("The title is on the left.")
        #expect(await talk.hears("the video is ready. the title is on the left.", in: try await talk.listen()) == "the video is ready. the title is on the left.")
    }

    @Test(hasVoice) func itEndsWithTheBar() async throws {
        var voice: NaturalVoice? = natural()
        let number = try #require(voice?.processNumber)
        #expect(kill(number, 0) == 0)
        voice = nil
        // The same happens when the bar crashes: macOS closes the pipe.
        for _ in 0..<100 where kill(number, 0) == 0 { try await Task.sleep(for: .milliseconds(20)) }
        #expect(kill(number, 0) != 0)
    }
}
