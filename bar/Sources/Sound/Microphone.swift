import Foundation

/// A piece of sound, one channel.
public struct RawSound: Sendable {
    public var samples: [Float]
    /// Samples a second.
    public var rate: Double
    /// macOS has worked on it, to take the voice out. Then it says nothing about how near somebody is.
    public var isCleaned: Bool

    public init(samples: [Float], rate: Double, isCleaned: Bool = false) {
        self.samples = samples
        self.rate = rate
        self.isCleaned = isCleaned
    }
}

/// Where the ears get their sound. `Room` is the real one.
public protocol Microphone: Sendable {
    /// The sound from now on. It ends with an error, for the person to read, when the microphone is lost for good.
    func open() async throws -> AsyncThrowingStream<RawSound, any Error>
    func close()
}

/// Something went wrong, in words for the person to read.
struct Trouble: LocalizedError {
    var errorDescription: String?

    init(_ text: String) { errorDescription = text }
}
