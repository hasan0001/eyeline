import AVFoundation
import BarCore

/// Knows the owner's voice among others. The numbers that describe it stay in a file on this Mac.
@MainActor protocol KnowsVoice {
    /// From -1 to 1: how much this sounds like the owner. Nil when it cannot say.
    func likeness(_ samples: [Float]) async -> Float?
    /// A sentence is over that was the owner's, or somebody else's.
    func sentenceEnded(isOwners: Bool)
}

/// How the owner sounds these days: people speak otherwise than they read aloud, and with another microphone. It learns that
/// from their sentences, but only from what is like the voice it was taught, so that it never drifts to somebody else.
struct LiveVoice {
    private(set) var looks: [[Float]]
    private var pending: [(voice: [Float], likeness: Float)] = []
    private var middle: [Float]?

    private static let needs = 4, most = 40, like: Float = 0.27

    init(_ looks: [[Float]] = []) {
        self.looks = looks
        middle = Self.middle(of: looks)
    }

    /// `likeness`: to the voice it was taught. What counts is the better one of both.
    mutating func see(_ voice: [Float], likeness: Float) -> Float {
        pending = (pending + [(voice, likeness)]).suffix(20)
        return max(likeness, middle.map { alike($0, voice) } ?? -1)
    }

    /// True when it has learnt something.
    mutating func sentenceEnded(isOwners: Bool) -> Bool {
        defer { pending = [] }
        let sure = pending.filter { $0.likeness >= Self.like }
        // Most of it, and more than one lucky look.
        guard isOwners, sure.count >= 3, sure.count * 2 > pending.count else { return false }
        looks = (looks + sure.map(\.voice)).suffix(Self.most)
        middle = Self.middle(of: looks)
        return true
    }

    private static func middle(of looks: [[Float]]) -> [Float]? {
        guard looks.count >= needs, let first = looks.first else { return nil }
        return VoiceModel.even(looks.dropFirst().reduce(first) { zip($0, $1).map(+) })
    }
}

func alike(_ a: [Float], _ b: [Float]) -> Float { zip(a, b).reduce(0) { $0 + $1.0 * $1.1 } }

@MainActor final class Owner: KnowsVoice {
    private let looker: Looker
    private let voice: [Float]
    private var live: LiveVoice
    /// Where it keeps what it learns along. Nil: nowhere.
    private let liveFile: URL?
    private var resting: Task<Void, Never>?

    private nonisolated static var file: URL { .applicationSupportDirectory.appending(path: "Eyeline/my-voice.json") }
    private nonisolated static var liveFile: URL { .applicationSupportDirectory.appending(path: "Eyeline/my-voice-live.json") }
    private nonisolated static var model: URL? { Models.folder("who", with: "README.md") }

    /// Nil when it has not learnt anybody's voice, or has no model for it.
    /// `learns`: what it hears of them is kept for the next time.
    static func find(learns: Bool = true) -> Owner? {
        guard let model, let data = try? Data(contentsOf: file), let voice = try? JSONDecoder().decode([Float].self, from: data),
            voice.count == 256
        else { return nil }
        let looks = (try? Data(contentsOf: liveFile)).flatMap { try? JSONDecoder().decode([[Float]].self, from: $0) } ?? []
        return Owner(model: model, voice: voice, live: looks.filter { $0.count == 256 }, liveFile: learns ? liveFile : nil)
    }

    init(model: URL, voice: [Float], live: [[Float]] = [], liveFile: URL? = nil) {
        looker = Looker(folder: model)
        (self.voice, self.live, self.liveFile) = (voice, LiveVoice(live), liveFile)
    }

    func likeness(_ samples: [Float]) async -> Float? {
        resting?.cancel()
        let heard = await looker.look(samples)
        resting = Task { [looker] in
            try? await Task.sleep(for: .seconds(300))
            if !Task.isCancelled { await looker.rest() }
        }
        return heard.map { live.see($0, likeness: alike($0, voice)) }
    }

    func sentenceEnded(isOwners: Bool) {
        guard live.sentenceEnded(isOwners: isOwners), let liveFile, let data = try? JSONEncoder().encode(live.looks) else { return }
        try? Self.keep(data, in: liveFile)
    }

    private static func keep(_ data: Data, in file: URL) throws {
        try data.write(to: file, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path(percentEncoded: false))
    }

    /// Somebody has just been found out to be the owner. Their voice is kept.
    static func new(_ voice: [Float], model: URL) throws -> Owner {
        try keep(JSONEncoder().encode(voice), in: file)
        try? FileManager.default.removeItem(at: liveFile)
        return Owner(model: model, voice: voice, liveFile: liveFile)
    }

    // MARK: Learning

    /// Learns a voice from recordings of it. What does not sound like the others is left out: somebody else in the room.
    static func learn(from sounds: [[Float]], model: URL) async throws -> (voice: [Float], kept: Int, of: Int) {
        let looker = Looker(folder: model)
        var looks: [[Float]] = []
        for sound in sounds {
            let speech = speech(in: sound), size = 24_000
            for start in stride(from: 0, to: max(speech.count - size / 2, 1), by: size) {
                let piece = Array(speech[start..<min(start + size, speech.count)])
                if piece.count >= size / 2, let look = await looker.look(piece) { looks.append(look) }
            }
        }
        // The one that is likest to all others is the owner for sure.
        guard looks.count >= 5, let middle = looks.max(by: { a, b in looks.reduce(0) { $0 + alike(a, $1) } < looks.reduce(0) { $0 + alike(b, $1) } })
        else { throw Trouble("That was not enough speech to learn a voice from.") }
        var voice = middle, kept: [[Float]] = []
        for limit in [Float(0.3), 0.4, 0.4] {
            kept = looks.filter { alike($0, voice) >= limit }
            voice = VoiceModel.even(kept.reduce([Float](repeating: 0, count: 256)) { zip($0, $1).map(+) })
        }
        guard kept.count >= 5 else { throw Trouble("These recordings do not sound like one person.") }
        return (voice, kept.count, looks.count)
    }

    static func learn(folder: URL) async throws -> String {
        guard let model else { throw Trouble("There is no model that knows voices on this Mac.") }
        let files = try FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil).filter { $0.pathExtension == "wav" }
        let (voice, kept, all) = try await learn(from: files.compactMap(samples), model: model)
        try keep(JSONEncoder().encode(voice), in: file)
        // What was learnt along may have been another person.
        try? FileManager.default.removeItem(at: liveFile)
        return "learnt your voice from \(kept) of \(all) pieces"
    }

    nonisolated static func samples(of file: URL) -> [Float]? {
        guard let sound = try? AVAudioFile(forReading: file),
            let buffer = AVAudioPCMBuffer(pcmFormat: sound.processingFormat, frameCapacity: AVAudioFrameCount(sound.length)),
            (try? sound.read(into: buffer)) != nil, let channel = buffer.floatChannelData?[0]
        else { return nil }
        var slicer = Slicer()
        let raw = RawSound(samples: Array(UnsafeBufferPointer(start: channel, count: Int(buffer.frameLength))), rate: sound.processingFormat.sampleRate)
        return slicer.cut(raw).flatMap(\.samples)
    }

    /// Without the pauses.
    nonisolated static func speech(in sound: [Float]) -> [Float] {
        let pieces = stride(from: 0, to: sound.count - Slicer.size + 1, by: Slicer.size).map { sound[$0..<$0 + Slicer.size] }
        let powers = pieces.map { $0.reduce(0) { $0 + $1 * $1 } }
        guard let loud = powers.sorted().dropLast(powers.count / 10).last else { return [] }
        return zip(pieces, powers).filter { $1 > loud * 0.03 }.flatMap { $0.0 }
    }
}

actor Looker {
    private let queue = DispatchSerialQueue(label: "eyeline.who", qos: .userInitiated)
    nonisolated var unownedExecutor: UnownedSerialExecutor { queue.asUnownedSerialExecutor() }

    private let folder: URL
    private var model: VoiceModel?

    init(folder: URL) { self.folder = folder }

    func look(_ samples: [Float]) -> [Float]? {
        if model == nil { model = try? VoiceModel(folder: folder) }
        return try? model?.look(samples)
    }

    func rest() { model = nil }
}

/// `--learn-voice FOLDER`: from now on Eyeline follows only the one who speaks in the recordings there.
@MainActor public func learnVoice(folder: URL) async throws -> String { try await Owner.learn(folder: folder) }
