import Accelerate

/// Decides when macOS can stop taking the voice out of what the microphone hears. That is most of the work of the whole bar
/// while it goes on, so it ends soon after the voice does. But not in the middle of somebody's sentence, since the microphone is
/// about 10 dB quieter without it.
struct EchoRest {
    /// The last sound of the voice has to die away in the room, and to get to the speakers first.
    private static let diesAway = 0.8
    /// Nobody pauses that long inside of a sentence that is already said for the most part.
    private static let quiet = 0.5

    private var silentFor: Double?, quietFor = 0.0, waits = 0.0
    /// The loudness of the room without speech, as in `Turn`.
    private var floor: Float = -70

    mutating func voiceBegins() { silentFor = nil }

    /// `latency`: so many seconds the speakers are behind. Those without a wire can be far behind.
    mutating func voiceEnds(latency: Double) { (silentFor, quietFor, waits) = (0, 0, Self.diesAway + latency) }

    /// The microphone hears this. True when it can stop now.
    mutating func hear(_ samples: [Float], rate: Double) -> Bool {
        guard !samples.isEmpty else { return false }
        return hear(10 * log10(vDSP.meanSquare(samples) + 1e-10), for: Double(samples.count) / rate)
    }

    mutating func hear(_ loudness: Float, for seconds: Double) -> Bool {
        let isLoud = loudness > max(floor + 8, -62)
        floor = min(floor + 3 * Float(seconds), max(loudness, -75))
        quietFor = isLoud ? 0 : quietFor + seconds
        guard let before = silentFor else { return false }
        silentFor = before + seconds
        return before + seconds > waits && quietFor >= Self.quiet
    }
}
