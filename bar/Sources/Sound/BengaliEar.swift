import Speech

/// What the second ear has to say about a sound.
enum Opinion {
    case words(String, certainty: Double)
    /// There are no words in it.
    case nothing
    /// The answer came too late, or the recogniser did not work.
    case late, failed

    /// For the notes.
    var number: String {
        switch self {
        case .words(_, let certainty): String(format: "%.2f", certainty)
        case .nothing: "no words"
        case .late: "late"
        case .failed: "failed"
        }
    }
}

/// Hears Bengali with the recogniser of macOS, if Apple's model for it is on this Mac. It is only asked when the English ear does
/// not understand somebody, and until then it costs nothing.
@MainActor final class BengaliEar {
    private static let locale = Locale(identifier: "bn_IN")
    /// macOS holds the model for it, 300 MB, and needs half a second to get it back. When it was only English after all, it goes
    /// sooner.
    private static let restsAfter = Duration.seconds(300), restsAfterEnglish = Duration.seconds(20)
    /// Nobody waits longer than this for a second opinion. It is only needed on a very busy Mac, for the first sentence.
    private static let takes = Duration.seconds(2)
    private var waking: Task<Void, Never>?
    private var resting: Task<Void, Never>?
    private var rests = ContinuousClock.now
    /// It has been used a short time ago, and answers in a twentieth of a second.
    private(set) var isAwake = false

    /// Nil when the model is not here. It is never fetched by itself.
    static func find() async -> BengaliEar? {
        guard await SpeechTranscriber.installedLocales.contains(where: { $0.identifier == locale.identifier }) else { return nil }
        // So that macOS does not throw it away.
        _ = try? await AssetInventory.reserve(locale: locale)
        return BengaliEar()
    }

    /// The words in this sound, 16,000 samples a second, and how sure it is of them, from 0 to 1.
    func read(_ samples: [Float]) async -> Opinion {
        await withCheckedContinuation { continuation in
            var waits: CheckedContinuation<Opinion, Never>? = continuation
            func answer(_ opinion: Opinion) {
                waits?.resume(returning: opinion)
                waits = nil
            }
            Task {
                // Two at once would both load the model.
                await waking?.value
                do { answer(try await Self.hear(samples)) } catch { answer(.failed) }
                stayAwake()
            }
            Task {
                try? await Task.sleep(for: Self.takes)
                answer(.late)
            }
        }
    }

    private static func recogniser() -> (SpeechAnalyzer, SpeechTranscriber) {
        let transcriber = SpeechTranscriber(
            locale: locale, transcriptionOptions: [], reportingOptions: [], attributeOptions: [.transcriptionConfidence])
        let options = SpeechAnalyzer.Options(priority: .userInitiated, modelRetention: .lingering)
        return (SpeechAnalyzer(modules: [transcriber], options: options), transcriber)
    }

    private static func hear(_ samples: [Float]) async throws -> Opinion {
        let (analyzer, transcriber) = recogniser()
        let (input, sound) = AsyncStream<AnalyzerInput>.makeStream()
        let whole = samples.map { Int16(max(min($0, 0.9999), -1) * 32_768) }
        for start in stride(from: 0, to: whole.count - Slicer.size + 1, by: Slicer.size) {
            sound.yield(Slicer.piece(of: whole[start..<start + Slicer.size]).input)
        }
        sound.finish()
        try await analyzer.start(inputSequence: input)
        async let end: Void = analyzer.finalizeAndFinishThroughEndOfInput()
        var text = "", sure = 0.0, letters = 0
        for try await result in transcriber.results {
            text += String(result.text.characters)
            for run in result.text.runs {
                let count = result.text[run.range].characters.count
                sure += (run.transcriptionConfidence ?? 0) * Double(count)
                letters += count
            }
        }
        try await end
        text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return text.isEmpty ? .nothing : .words(text, certainty: sure / Double(letters))
    }

    /// It may be needed in a moment.
    func wake() {
        waking = waking ?? Task {
            try? await Self.recogniser().0.prepareToAnalyze(in: Piece.format)
            waking = nil
            stayAwake()
        }
    }

    /// Somebody speaks Bengali, and will go on in it.
    func wasRight() { stayAwake(for: Self.restsAfter) }

    private func stayAwake(for time: Duration = BengaliEar.restsAfterEnglish) {
        isAwake = true
        let until = max(rests, .now + time)
        rests = until
        resting?.cancel()
        resting = Task {
            try? await Task.sleep(until: until)
            guard !Task.isCancelled else { return }
            isAwake = false
            await SpeechModels.endRetention()
        }
    }
}
