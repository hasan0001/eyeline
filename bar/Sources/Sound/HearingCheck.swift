import AVFoundation
import BarCore

/// Plays recordings to the ears as if somebody spoke them now, and prints what they make of them and how long it takes from
/// the end of the last word. It opens no microphone and plays nothing aloud. "apple" as the first word takes the ear of macOS,
/// "anybody" listens to all voices, not only to its owner's, and "words" prints the words with their time as they come.
@MainActor public func checkHearing(_ files: [String], names: [String]) async throws {
    let isApple = files.first == "apple", ear = isApple ? nil : OwnEar.find(names: names)
    let isAnybody = files.contains("anybody"), tellsWords = files.contains("words"), owner = Owner.find(learns: false)
    let start = ContinuousClock.now
    print(owner == nil ? "it knows nobody's voice" : isAnybody ? "it listens to anybody" : "it listens to its owner")
    if let ear {
        while await !ear.prepare(), .now - start < .seconds(600) {}
        ear.onDoubt = { print("  \($0)") }
        print("\(ear.isReady ? "ready" : "NOT READY") after \(Int((ContinuousClock.now - start) / .milliseconds(1))) ms")
    } else {
        print("with the ear of macOS")
    }
    for file in files where !["apple", "anybody", "words"].contains(file) {
        let tape = Recording(), listener = Listener(microphone: tape, names: names, ear: ear, owner: isAnybody ? nil : owner)
        let sound = try AVAudioFile(forReading: URL(filePath: file))
        let buffer = AVAudioPCMBuffer(pcmFormat: sound.processingFormat, frameCapacity: AVAudioFrameCount(sound.length))!
        try sound.read(into: buffer)
        let samples = Array(UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength)))
        let begins = ContinuousClock.now
        var said: [String] = [], lastWord = ContinuousClock.now, known = Duration.zero, over = Duration.zero
        listener.onHeard = {
            switch $0 {
            case .level(let level): if level > 0 { lastWord = .now }
            case .words(let words): if tellsWords { print("WORDS\t\(Int((.now - begins) / .milliseconds(1)))\t\(words)") }
            case .knowsOwner: break
            case .said(let words), .guess(let words): (over, said) = (.now - lastWord, said + [words])
            case .failed(let reason): said.append("FAILED: \(reason)")
            }
        }
        listener.onFlow = { if case .breath = $0 { known = .now - lastWord } }
        try await listener.open()
        try await tape.play(samples, rate: sound.processingFormat.sampleRate)
        listener.close()
        let ms = [known, over].map { String(format: "%5d", Int($0 / .milliseconds(1))) }
        print("\(URL(filePath: file).lastPathComponent)\t\(said.joined(separator: " | "))\t\(ms[0]) ms\t\(ms[1]) ms")
    }
}

private final class Recording: Microphone {
    private let sound = AsyncThrowingStream<RawSound, any Error>.makeStream()
    func open() async throws -> AsyncThrowingStream<RawSound, any Error> { sound.stream }
    func close() { sound.continuation.finish() }

    /// As fast as somebody speaks, and two seconds of a quiet room after it.
    func play(_ samples: [Float], rate: Double) async throws {
        let size = Int(rate / 20), room = (0..<Int(rate * 2)).map { _ in Float.random(in: -0.0006...0.0006) }, all = samples + room
        let start = ContinuousClock.now
        for (i, from) in stride(from: 0, to: all.count, by: size).enumerated() {
            sound.continuation.yield(RawSound(samples: Array(all[from..<min(from + size, all.count)]), rate: rate))
            try await Task.sleep(until: start + .milliseconds(50 * (i + 1)))
        }
    }
}
