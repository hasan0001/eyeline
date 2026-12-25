import AVFoundation

/// The best English voice of macOS.
@MainActor final class AppleVoice: NSObject, VoiceMaker {
    var onMade: ((Made) -> Void)?

    private let voice = AppleVoice.best()
    private let synthesizer = AVSpeechSynthesizer()
    /// Sentences that are still to be turned into sound. The synthesizer works on the first.
    private var sentences: [Sentence] = []
    /// The synthesizer works. It must not get the next sentence before it has finished or dropped this one.
    private var isBusy = true
    /// Sound of that one that was not given yet.
    private var samples: [Float] = []
    private var converter: AVAudioConverter?
    /// Grows with `drop`. What comes in from before it is ignored.
    private var time = 1

    override init() {
        super.init()
        synthesizer.delegate = self
        // The first sentence takes half a second to make, all others a few milliseconds.
        let first = sentence("Hello.")
        first.time = 0
        synthesizer.write(first) { @Sendable _ in }
    }

    func make(_ text: String) {
        sentences.append(sentence(text))
        make()
    }

    func drop() {
        time += 1
        sentences = []
        samples = []
        converter?.reset()
        synthesizer.stopSpeaking(at: .immediate)
    }

    private func make() {
        guard !isBusy, let sentence = sentences.first else { return }
        isBusy = true
        synthesizer.write(sentence) { @Sendable [weak self, time] buffer in
            guard let buffer = buffer as? AVAudioPCMBuffer, let channel = buffer.floatChannelData?[0] else { return }
            let samples = Array(UnsafeBufferPointer(start: channel, count: Int(buffer.frameLength)))
            let rate = buffer.format.sampleRate
            DispatchQueue.main.async { self?.made(samples, rate: rate, at: time) }
        }
    }

    private func sentence(_ text: String) -> Sentence {
        let sentence = Sentence(string: text)
        sentence.time = time
        sentence.voice = voice
        // A little faster than the default of 0.5.
        sentence.rate = 0.52
        return sentence
    }

    private func made(_ samples: [Float], rate: Double, at time: Int) {
        guard time == self.time else { return }
        self.samples += atRoomRate(samples, from: rate)
        if Double(self.samples.count) > Room.rate / 4 { give() }
    }

    private func give() {
        guard !samples.isEmpty else { return }
        onMade?(.sound(samples))
        samples = []
    }

    /// The converter goes on from one call to the next, so that nothing is heard where two pieces meet.
    private func atRoomRate(_ samples: [Float], from rate: Double) -> [Float] {
        guard rate != Room.rate, let input = Room.buffer(samples, rate: rate) else { return samples }
        if converter?.inputFormat != input.format { converter = AVAudioConverter(from: input.format, to: Room.format) }
        let output = AVAudioPCMBuffer(
            pcmFormat: Room.format, frameCapacity: AVAudioFrameCount(Double(samples.count) * Room.rate / rate) + 1_000)!
        nonisolated(unsafe) var next: AVAudioPCMBuffer? = input
        converter?.convert(to: output, error: nil) { _, status in
            defer { next = nil }
            status.pointee = next == nil ? .noDataNow : .haveData
            return next
        }
        return Array(UnsafeBufferPointer(start: output.floatChannelData![0], count: Int(output.frameLength)))
    }

    fileprivate func finished(at time: Int) {
        isBusy = false
        if time == self.time {
            sentences.removeFirst()
            give()
            onMade?(.done)
        }
        make()
    }

    /// Premium, then enhanced, then the one macOS uses itself. Of two equals, the English of this Mac.
    private static func best() -> AVSpeechSynthesisVoice? {
        let mine = Locale.preferredLanguages.first { $0.hasPrefix("en-") } ?? "en-US"
        let better = AVSpeechSynthesisVoice.speechVoices().filter {
            $0.language.hasPrefix("en") && $0.quality != .default && $0.voiceTraits.isEmpty
        }
        return better.max { ($0.quality.rawValue, $0.language == mine ? 1 : 0) < ($1.quality.rawValue, $1.language == mine ? 1 : 0) }
            ?? AVSpeechSynthesisVoice(language: mine) ?? AVSpeechSynthesisVoice(language: "en-US")
    }
}

extension AppleVoice: AVSpeechSynthesizerDelegate {
    nonisolated public func speechSynthesizer(_: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        end(of: utterance)
    }

    nonisolated public func speechSynthesizer(_: AVSpeechSynthesizer, didCancel utterance: AVSpeechUtterance) {
        end(of: utterance)
    }

    nonisolated private func end(of utterance: AVSpeechUtterance) {
        guard let time = (utterance as? Sentence)?.time else { return }
        DispatchQueue.main.async { self.finished(at: time) }
    }
}

private final class Sentence: AVSpeechUtterance {
    /// The voice's `time` when it was asked for.
    var time = 0
}
