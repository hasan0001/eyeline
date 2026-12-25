import AVFoundation
import BarCore

/// Finds out what listening costs while nobody speaks, and which part of it. It takes 50 seconds, opens the microphone and
/// plays nothing. Run it with the Mac as it is in daily use, and be quiet.
@MainActor public func checkLoad() async throws {
    guard await AVAudioApplication.requestRecordPermission() else { return print("FAILED: Eyeline Bar may not use the microphone.") }
    print("Please be quiet for 50 seconds. In percent of one core:\n")
    print("  bar  macOS sound  loudness  longest gap")

    try await row("nothing is open") {}
    for kind in Ear.Kind.allCases {
        let ear = try Ear(kind)
        try await row(kind.rawValue, ear.notes) {}
        ear.close()
    }
    for isLight in [false, true] {
        let room = Room(isLight: isLight), ears = Listener(microphone: room), notes = SoundNotes()
        ears.onHeard = { if case .level = $0 { notes.took(Float.nan) } }
        try await ears.open()
        // `isLight` begins to save a few seconds after the last sound of the voice.
        if isLight { room.wake() }
        try await row(isLight ? "Eyeline, light" : "Eyeline as it is", notes, settle: isLight ? 4 : 1) {}
        ears.close()
    }

    let ear = try Ear(.processed)
    try await row("processing off and on again, five times", ear.notes) {
        for i in 0..<10 {
            ear.bypass(i.isMultiple(of: 2))
            try await Task.sleep(for: .milliseconds(500))
        }
    }
    ear.close()
    print("\nThe sound comes in every 50 to 100 ms. A longer gap in the last row would mean lost words.")
    print("Echo is taken out all the time with: defaults write dev.eyeline.bar lightListening -bool no")
}

@MainActor private func row(_ name: String, _ notes: SoundNotes? = nil, settle: Int = 1, _ work: () async throws -> Void) async throws {
    try await Task.sleep(for: .seconds(settle))
    notes?.begin()
    let before = Load.now(), start = ContinuousClock.now
    try await work()
    try await Task.sleep(until: start + .seconds(5))
    let load = Load.now().since(before, seconds: (ContinuousClock.now - start) / .seconds(1))
    let sound = notes?.end()
    let loudness = sound.flatMap { $0.loudness.isFinite ? String(format: "%5.0f dB", $0.loudness) : nil } ?? "       -"
    let gap = sound.map { String(format: "%6.0f ms", $0.gap * 1_000) } ?? "        -"
    print(String(format: "%5.1f %12.1f  ", load.bar, load.macOS) + loudness + "    " + gap + "   " + name)
}

/// Processor time of this program, and of the parts of macOS that work for sound and speech.
struct Load {
    var bar: Double, macOS: Double

    static func now() -> Load {
        var usage = rusage()
        getrusage(RUSAGE_SELF, &usage)
        let bar = Double(usage.ru_utime.tv_sec + usage.ru_stime.tv_sec) + Double(usage.ru_utime.tv_usec + usage.ru_stime.tv_usec) / 1e6
        let ps = Process(), output = Pipe()
        ps.executableURL = URL(filePath: "/bin/ps")
        ps.arguments = ["-axo", "time=,comm="]
        ps.standardOutput = output
        guard (try? ps.run()) != nil, let text = try? output.fileHandleForReading.readToEnd() else { return Load(bar: bar, macOS: 0) }
        return Load(bar: bar, macOS: seconds(ofSoundIn: String(decoding: text, as: UTF8.self)))
    }

    /// Lines such as "  1:02.53 /usr/sbin/coreaudiod".
    static func seconds(ofSoundIn list: String) -> Double {
        list.split(separator: "\n").reduce(0) { sum, line in
            let parts = line.split(separator: " ", maxSplits: 1)
            guard parts.count == 2, let name = parts[1].split(separator: "/").last?.lowercased(),
                ["coreaudio", "audiocomponent", "speech"].contains(where: name.contains)
            else { return sum }
            return sum + parts[0].split { ":-".contains($0) }.reduce(0) { $0 * 60 + (Double($1) ?? 0) }
        }
    }

    func since(_ before: Load, seconds: Double) -> Load {
        Load(bar: (bar - before.bar) / seconds * 100, macOS: (macOS - before.macOS) / seconds * 100)
    }
}

/// How loud the sound was that came in, and whether it came without gaps.
private final class SoundNotes: @unchecked Sendable {
    private let lock = NSLock()
    private var last: ContinuousClock.Instant?, gap = 0.0, energy: Float = 0, count: Float = 0

    func took(_ energy: Float) {
        lock.withLock {
            let now = ContinuousClock.now
            if let last { gap = max(gap, (now - last) / .seconds(1)) }
            (last, self.energy, count) = (now, self.energy + energy, count + 1)
        }
    }

    func begin() { lock.withLock { (last, gap, energy, count) = (nil, 0, 0, 0) } }
    func end() -> (loudness: Float, gap: Double) { lock.withLock { (10 * log10(energy / max(count, 1) + 1e-10), count > 0 ? gap : .infinity) } }
}

/// The microphone and nothing behind it.
@MainActor private final class Ear {
    enum Kind: String, CaseIterable {
        case plain = "microphone, no processing by macOS"
        case processed = "microphone with echo cancelling"
        case even = "the same, without automatic volume"
        case ducked = "the same, as Eyeline sets it for other sound"
        case bypassed = "the same, bypassed"
    }

    let notes = SoundNotes()
    private let engine = AVAudioEngine()

    init(_ kind: Kind) throws {
        let input = engine.inputNode
        if kind != .plain { try input.setVoiceProcessingEnabled(true) }
        if kind == .even { input.isVoiceProcessingAGCEnabled = false }
        if kind == .ducked { input.voiceProcessingOtherAudioDuckingConfiguration = .init(enableAdvancedDucking: true, duckingLevel: .min) }
        input.installTap(onBus: 0, bufferSize: 2_400, format: nil, block: Self.tap(notes))
        // Echo cancelling needs the speakers too. They stay silent.
        if kind != .plain { _ = engine.mainMixerNode }
        engine.prepare()
        try engine.start()
        bypass(kind == .bypassed)
    }

    nonisolated private static func tap(_ notes: SoundNotes) -> AVAudioNodeTapBlock {
        { buffer, _ in
            guard let channel = buffer.floatChannelData?[0] else { return }
            var energy: Float = 0
            for i in 0..<Int(buffer.frameLength) { energy += channel[i] * channel[i] }
            notes.took(energy / Float(max(buffer.frameLength, 1)))
        }
    }

    func bypass(_ isOff: Bool) {
        if engine.inputNode.isVoiceProcessingEnabled { engine.inputNode.isVoiceProcessingBypassed = isOff }
    }

    func close() {
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
    }
}
