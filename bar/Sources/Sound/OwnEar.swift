import BarCore
import Foundation

/// What has been heard so far.
struct Words {
    var text: String
    var isBengali = false
    /// So short and unclear that it can be a bump against the microphone, which sounds a little like "please".
    var isUnsure = false
}

/// How much it matters what somebody has said whom the English ear does not understand.
enum Interest {
    /// It is somebody else, or a noise.
    case none
    /// It may be the owner.
    case some
    /// It is speech for sure, also when the English ear has written nothing.
    case full
}

/// The model that understands people best, if it is on this Mac. `Models` says where.
@MainActor final class OwnEar {
    /// From when on it can be used. The first time ever, macOS takes some minutes to prepare it for the neural chip.
    private(set) var isReady = false

    private let worker: Worker
    private let hints: Hints
    /// It is asked when somebody does not seem to speak English. Nil without Apple's model for Bengali.
    private var bengali: BengaliEar?
    private let hearsBengali: Bool
    /// The beginning of this sentence did not sound English.
    private var wasStrange = false
    /// The other ear is asked right now.
    private(set) var isInDoubt = false
    private var loading: Task<Void, Never>?
    private var resting: Task<Void, Never>?
    /// It holds 600 MB, and is back in a tenth of a second.
    private static let restsAfter = Duration.seconds(300)
    /// 1.2 seconds. A door or a cough is shorter.
    private static let speech = 19_200

    private nonisolated static var folder: URL? { Models.folder("ear", with: "parakeet_vocab.json") }

    nonisolated static var isHere: Bool { folder != nil }

    static func find(names: [String], hearsBengali: Bool = true) -> OwnEar? {
        folder.map { OwnEar(folder: $0, names: names, hearsBengali: hearsBengali) }
    }

    /// How sure both ears were of a sentence that did not sound English, and what went on. Numbers, no words.
    var onDoubt: ((String) -> Void)?

    init(folder: URL, names: [String], hearsBengali: Bool = true) {
        self.hearsBengali = hearsBengali
        worker = Worker(folder: folder)
        hints = Hints(names)
    }

    /// True when it is ready within a second. Otherwise it goes on by itself.
    func prepare() async -> Bool {
        guard !isReady else { return true }
        loading = loading ?? Task {
            async let isLoaded = worker.load()
            if hearsBengali, bengali == nil { bengali = await BengaliEar.find() }
            isReady = await isLoaded
            loading = nil
            rest()
        }
        for _ in 0..<50 where !isReady && loading != nil { try? await Task.sleep(for: .milliseconds(20)) }
        return isReady
    }

    /// The words in this sound. Nil when the model does not work. `isWhole`: the person has paused.
    func read(_ samples: [Float], isWhole: Bool = true, interest: Interest = .full) async -> Words? {
        resting?.cancel()
        defer { rest() }
        guard let heard = await worker.read(samples, hints) else {
            isReady = false
            return nil
        }
        let isUnsure = Self.isUnsure(heard.text, Double(heard.certainty))
        let english = Words(text: heard.text, isUnsure: isUnsure)
        // Sometimes it writes nothing at all for clear Bengali.
        let isMissing = interest == .full && isWhole && heard.text.isEmpty && samples.count > Self.speech
        guard let bengali, interest != .none,
            isMissing || Bengali.isLikely(heard.text, certainty: heard.certainty, isWhole: isWhole)
        else {
            wasStrange = false
            return english
        }
        defer { wasStrange = !isWhole }
        guard isWhole || wasStrange || bengali.isAwake else {
            // English is hardly ever strange twice. No words are better than wrong ones as long as somebody speaks, but who
            // calls it is not to be missed.
            bengali.wake()
            return Words(text: callsByName(heard.text) ? "Eyeline" : "")
        }
        isInDoubt = true
        let second = await bengali.read(heard.sound)
        isInDoubt = false
        let (words, what) = Self.better(of: english, Double(heard.certainty), second)
        if words.isBengali { bengali.wasRight() }
        onDoubt?(String(format: "language\tEnglish %.2f\tBengali ", heard.certainty) + second.number + "\t" + what)
        return words
    }

    private static func isUnsure(_ text: String, _ certainty: Double) -> Bool { certainty < 0.6 && text.split(separator: " ").count < 3 }

    /// When neither ear is sure, the better guess goes on. The AI knows that words may be wrong, and somebody who has said
    /// something must not be left without an answer.
    static func better(of english: Words, _ certainty: Double, _ second: Opinion) -> (words: Words, what: String) {
        guard case .words(let text, let sure) = second else { return (english, "English") }
        let named = Bengali.withName(text, guess: english.text)
        if Bengali.isBengali(text, certainty: sure, guess: english.text) { return (Words(text: named, isBengali: true), "Bengali") }
        guard english.text.isEmpty || sure > certainty else { return (english, "English") }
        return (Words(text: named, isUnsure: isUnsure(text, sure)), "second guess")
    }

    private func rest() {
        resting?.cancel()
        resting = Task { [worker] in
            try? await Task.sleep(for: Self.restsAfter)
            if !Task.isCancelled { await worker.rest() }
        }
    }
}

/// Works on a thread of its own: loading the model for the first time takes minutes.
private actor Worker {
    private let queue = DispatchSerialQueue(label: "eyeline.ear", qos: .userInitiated)
    nonisolated var unownedExecutor: UnownedSerialExecutor { queue.asUnownedSerialExecutor() }

    private let folder: URL
    private var model: Parakeet?

    init(folder: URL) { self.folder = folder }

    func load() -> Bool {
        if model == nil { model = try? Parakeet(folder: folder) }
        return model != nil
    }

    func rest() { model = nil }

    /// `sound` is what it has heard, as loud as it needs it.
    func read(_ samples: [Float], _ hints: Hints) -> (text: String, certainty: Float, sound: [Float])? {
        guard load(), let model else { return nil }
        let sound = Self.evened(samples)
        return (try? model.read(sound, hints: hints)).map { ($0.text, $0.certainty, sound) }
    }

    /// As loud as somebody close to the microphone, with a little silence after it: the last word needs that.
    private static func evened(_ samples: [Float]) -> [Float] {
        let size = Slicer.size
        let powers = stride(from: 0, to: samples.count, by: size).map { start in
            let piece = samples[start..<min(start + size, samples.count)]
            return piece.reduce(0) { $0 + $1 * $1 } / Float(piece.count)
        }.sorted()
        guard !powers.isEmpty else { return samples }
        let gain = min(max(0.08 / sqrt(powers[powers.count * 4 / 5] + 1e-10), 0.3), 100)
        return samples.map { tanh($0 * gain) } + [Float](repeating: 0, count: 4_800)
    }
}
