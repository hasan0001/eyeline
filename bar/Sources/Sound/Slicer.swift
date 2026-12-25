import AVFoundation
import Speech

/// 50 ms of sound for the recogniser.
struct Piece: Sendable {
    /// Which one it is of all that came.
    var number = 0
    /// 16,000 whole numbers a second.
    static let format = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: false)!

    var input: AnalyzerInput
    /// In decibels: 0 is the loudest there is.
    var loudness: Float
    var seconds: Double
    var isCleaned = false

    var samples: [Float] {
        let buffer = input.buffer
        // The numbers go when the buffer does.
        return withExtendedLifetime(buffer) {
            UnsafeBufferPointer(start: buffer.int16ChannelData![0], count: Int(buffer.frameLength)).map { Float($0) / 32_768 }
        }
    }
}

/// Cuts sound of any rate into pieces for the recogniser.
struct Slicer {
    private var converter: AVAudioConverter?
    private var rest: [Int16] = []
    static let size = 800

    mutating func cut(_ sound: RawSound) -> [Piece] {
        rest += convert(sound)
        var pieces: [Piece] = []
        while rest.count >= Self.size {
            var piece = Self.piece(of: rest.prefix(Self.size))
            piece.isCleaned = sound.isCleaned
            pieces.append(piece)
            rest.removeFirst(Self.size)
        }
        return pieces
    }

    private mutating func convert(_ sound: RawSound) -> [Int16] {
        if converter?.inputFormat.sampleRate != sound.rate {
            let from = AVAudioFormat(standardFormatWithSampleRate: sound.rate, channels: 1)
            converter = from.flatMap { AVAudioConverter(from: $0, to: Piece.format) }
        }
        let count = AVAudioFrameCount(sound.samples.count)
        guard let converter, count > 0,
            let input = AVAudioPCMBuffer(pcmFormat: converter.inputFormat, frameCapacity: count),
            let output = AVAudioPCMBuffer(
                pcmFormat: Piece.format, frameCapacity: AVAudioFrameCount(Double(count) * 16_000 / sound.rate) + 64)
        else { return [] }
        input.frameLength = count
        input.floatChannelData![0].update(from: sound.samples, count: sound.samples.count)

        nonisolated(unsafe) var next: AVAudioPCMBuffer? = input
        converter.convert(to: output, error: nil) { _, status in
            defer { next = nil }
            status.pointee = next == nil ? .noDataNow : .haveData
            return next
        }
        return Array(UnsafeBufferPointer(start: output.int16ChannelData![0], count: Int(output.frameLength)))
    }

    static func piece(of samples: ArraySlice<Int16>) -> Piece {
        let buffer = AVAudioPCMBuffer(pcmFormat: Piece.format, frameCapacity: AVAudioFrameCount(size))!
        buffer.frameLength = AVAudioFrameCount(size)
        var energy: Float = 0
        for (i, sample) in samples.enumerated() {
            buffer.int16ChannelData![0][i] = sample
            energy += Float(sample) * Float(sample)
        }
        let loudness = 10 * log10(energy / Float(size) / (32_768 * 32_768) + 1e-10)
        return Piece(input: AnalyzerInput(buffer: buffer), loudness: loudness, seconds: Double(size) / 16_000)
    }
}
