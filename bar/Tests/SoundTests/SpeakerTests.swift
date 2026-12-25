import AVFoundation
import Synchronization
import Testing
@testable import Sound

/// Speakers that nobody hears: the engine gives its sound to the test, as fast as the test asks for it.
final class Loudspeakers: Sendable {
    private let engine = Mutex<Engine?>(nil)

    private struct Engine: @unchecked Sendable { let it: AVAudioEngine }

    func make() -> AVAudioEngine {
        let new = AVAudioEngine()
        try! new.enableManualRenderingMode(
            .offline, format: AVAudioFormat(standardFormatWithSampleRate: 24_000, channels: 1)!, maximumFrameCount: 2_400)
        engine.withLock { $0 = Engine(it: new) }
        return new
    }

    /// The next tenth of a second, or nothing while the engine rests.
    func next() throws -> [Float] {
        guard let engine = engine.withLock({ $0?.it }), engine.isRunning else { return [] }
        let buffer = AVAudioPCMBuffer(pcmFormat: engine.manualRenderingFormat, frameCapacity: 2_400)!
        guard try engine.renderOffline(2_400, to: buffer) == .success else { return [] }
        return Array(UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength)))
    }
}

/// A voice and the speakers that it uses.
@MainActor struct Talk {
    let speakers = Loudspeakers()
    let speaker: Speaker

    init(_ natural: NaturalVoice? = nil) {
        speaker = Speaker(room: Room(makeEngine: { [speakers] in speakers.make() }), natural: natural)
    }

    /// Everything the speakers play until the voice is silent.
    func listen() async throws -> [Float] {
        var isSilent = false
        speaker.onSilence = { isSilent = true }
        defer { speaker.onSilence = nil }
        var samples: [Float] = []
        let end = ContinuousClock.now + .seconds(10)
        while !isSilent, .now < end {
            samples += try speakers.next()
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(isSilent)
        return samples
    }

    /// What a recogniser understands. That of macOS sometimes loses a short word that is there, and another one when the same
    /// sound comes a little later: `expected` counts when it is heard once in four times. The better one is asked first, if it
    /// is on this Mac.
    func hears(_ expected: String, in samples: [Float]) async -> String {
        var text = ""
        let ear = OwnEar.find(names: []), hasEar = await ear?.prepare() == true
        for wait in 0..<4 where text != expected {
            let transcript: any Transcript = if wait == 0, hasEar, let ear { OwnTranscript(ear) } else {
                AppleTranscript(locale: Locale(identifier: "en_US"))
            }
            var slicer = Slicer()
            let sound = Array(repeating: 0, count: wait * 1_700) + samples.drop { $0 == 0 } + Array(repeating: 0, count: 12_000)
            slicer.cut(RawSound(samples: sound, rate: 24_000)).forEach(transcript.add)
            await transcript.finish()
            text = transcript.text.lowercased()
        }
        return text
    }

    func untilItSpeaks() async throws {
        while try speakers.next().allSatisfy({ abs($0) < 0.01 }) { try await Task.sleep(for: .milliseconds(5)) }
    }
}

/// With the voice of macOS.
@MainActor @Suite struct SpeakerTests {
    private let talk = Talk()
    private var speaker: Speaker { talk.speaker }

    @Test(hasModel) func saysEverySentenceInOrder() async throws {
        speaker.say("The video is ready.")
        speaker.say("The title is on the left.")
        speaker.say("Do you want to see it?")
        let text = "the video is ready. the title is on the left. do you want to see it?"
        #expect(await talk.hears(text, in: try await talk.listen()) == text)
    }

    @Test(hasModel, .timeLimit(.minutes(1))) func hushForgetsTheRestAndTheNextSentenceIsHeard() async throws {
        speaker.say("The green elephant walks over the bridge.")
        speaker.say("The yellow elephant follows it.")
        try await talk.untilItSpeaks()

        speaker.hush()
        try await Task.sleep(for: .milliseconds(50))
        // Only the last wave dies away, in less than 5 ms.
        #expect(try talk.speakers.next().dropFirst(110).allSatisfy { $0 == 0 })

        speaker.say("Now it is something else.")
        #expect(await talk.hears("now it is something else.", in: try await talk.listen()) == "now it is something else.")
    }

    /// Somebody spoke, but it was a film.
    @Test(hasModel, .timeLimit(.minutes(1))) func goesOnInTheMiddleOfTheWord() async throws {
        let text = "the green elephant walks over the bridge."
        speaker.say("The green elephant walks over the bridge.")
        var heard: [Float] = []
        while heard.filter({ abs($0) > 0.01 }).count < 9_000 {
            heard += try talk.speakers.next()
            try await Task.sleep(for: .milliseconds(5))
        }
        speaker.pause()
        try await Task.sleep(for: .milliseconds(50))
        var meanwhile: [Float] = []
        for _ in 0..<10 { meanwhile += try talk.speakers.next() }
        #expect(meanwhile.dropFirst(110).allSatisfy { $0 == 0 }, "it is silent")
        speaker.resume()
        #expect(await talk.hears(text, in: heard + (try await talk.listen())) == text)
        // Whatever comes later is heard as always.
        speaker.say("The video is ready.")
        #expect(await talk.hears("the video is ready.", in: try await talk.listen()) == "the video is ready.")
    }

    @Test func hushIsNotSilenceByItself() async throws {
        var silences = 0
        speaker.onSilence = { silences += 1 }
        speaker.say("The green elephant walks over the bridge.")
        speaker.hush()
        try await Task.sleep(for: .milliseconds(700))
        #expect(silences == 0)
    }

    @Test func aSentenceWithoutWordsEndsToo() async throws {
        speaker.say("")
        _ = try await talk.listen()
    }
}
