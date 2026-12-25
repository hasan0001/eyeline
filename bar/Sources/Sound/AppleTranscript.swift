import AVFoundation
import Speech

/// With the recogniser of macOS, for a Mac without the model of `OwnEar`, or until that is ready. Every turn gets a new one: a
/// recogniser that is asked for its last words in the middle often loses the words after them, and nothing piles up over the
/// hours.
@MainActor final class AppleTranscript: Transcript {
    private(set) var text = ""
    private(set) var isCaughtUp = false
    var onText: (() -> Void)?
    var onTrouble: (() -> Void)?

    private let analyzer: SpeechAnalyzer
    private let sound: AsyncStream<AnalyzerInput>.Continuation
    private var work: Task<Void, Never>?
    /// The words so far, each piece with the time it was spoken.
    private var pieces: [(range: CMTimeRange, text: String)] = []
    /// Seconds of sound it was given, and how many of them before the last `flush`.
    private var given = 0.0
    private var spoken = 0.0

    init(locale: Locale) {
        let (analyzer, transcriber) = Self.recogniser(for: locale)
        let (input, sound) = AsyncStream<AnalyzerInput>.makeStream()
        self.analyzer = analyzer
        self.sound = sound
        work = Task { [weak self] in
            do {
                try await analyzer.start(inputSequence: input)
                for try await result in transcriber.results { self?.read(result) }
            } catch {
                if !Task.isCancelled { self?.onTrouble?() }
            }
        }
    }

    /// Loads the model, so that the first phrase does not have to wait for it.
    static func warmUp(locale: Locale) {
        Task { try? await recogniser(for: locale).0.prepareToAnalyze(in: Piece.format) }
    }

    private static func recogniser(for locale: Locale) -> (SpeechAnalyzer, SpeechTranscriber) {
        let transcriber = SpeechTranscriber(
            locale: locale, transcriptionOptions: [], reportingOptions: [.volatileResults, .fastResults], attributeOptions: [])
        let options = SpeechAnalyzer.Options(priority: .userInitiated, modelRetention: .processLifetime)
        return (SpeechAnalyzer(modules: [transcriber], options: options), transcriber)
    }

    func add(_ piece: Piece) {
        sound.yield(piece.input)
        given += piece.seconds
    }

    /// Asks for the words of a sentence that has paused. The recogniser works in steps of 0.96 seconds and would keep the
    /// last words until the next one is full, so it gets silence up to there. It stays open for what follows.
    func flush() {
        spoken = given
        isCaughtUp = false
        var step = 1.09
        while step < given + 0.25 { step += 0.96 }
        while given < step { add(Self.silence) }
    }

    private static let silence = Slicer.piece(of: [Int16](repeating: 0, count: Slicer.size)[...])

    func finish() async {
        sound.finish()
        try? await analyzer.finalizeAndFinishThroughEndOfInput()
        await work?.value
    }

    func cancel() {
        onText = nil
        onTrouble = nil
        work?.cancel()
        sound.finish()
        Task { [analyzer] in await analyzer.cancelAndFinishNow() }
    }

    private func read(_ result: SpeechTranscriber.Result) {
        // A new piece takes the place of what was heard at the same time. The others stay as they are: the recogniser
        // does not always repeat a piece when it is sure of it.
        pieces.removeAll { $0.range.end > result.range.start }
        // After a pause a piece can begin with the end of the last sentence: ". And then".
        let text = String(result.text.characters).drop { !$0.isLetter && !$0.isNumber }
        if !text.isEmpty { pieces.append((result.range, String(text))) }
        self.text = pieces.map(\.text).joined(separator: " ")
        if result.range.end.seconds >= spoken { isCaughtUp = true }
        onText?()
    }
}
