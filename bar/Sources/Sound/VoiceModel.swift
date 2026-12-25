import Accelerate
import CoreML

/// Hears whose voice it is. Two pieces of sound of the same person give nearly the same 256 numbers, whatever is said and
/// however loud it is. It is ResNet34 by the WeSpeaker project, on the neural chip of this Mac.
final class VoiceModel {
    /// So many samples it takes at once, 16,000 a second. A shorter piece is repeated until it is full, and a longer one is heard
    /// in parts.
    static let longest = 400 + (moments - 1) * 160

    private static let moments = 248, channels = 256, rows = 10

    private let network: MLModel
    /// The last step: a table with a row for each of the numbers, and what is added to them.
    private let table: [Float], added: [Float]
    private let pitches = Pitches()

    /// `folder` is what `scripts/voice-check.py` has written.
    init(folder: URL) throws {
        let configuration = MLModelConfiguration()
        configuration.computeUnits = .cpuAndNeuralEngine
        network = try MLModel(contentsOf: folder.appending(path: "voice.mlmodelc"), configuration: configuration)
        let numbers = try Data(contentsOf: folder.appending(path: "last.bin")).withUnsafeBytes { $0.bindMemory(to: Float16.self).map(Float.init) }
        let width = 2 * Self.channels * Self.rows
        guard numbers.count == 256 * width + 256 else { throw CocoaError(.fileReadCorruptFile) }
        (table, added) = (Array(numbers[..<(256 * width)]), Array(numbers[(256 * width)...]))
    }

    /// 256 numbers of length 1 for at least half a second of sound of any loudness.
    func look(_ samples: [Float]) throws -> [Float] {
        guard samples.count > Self.longest else { return try hear(samples) }
        let parts = (samples.count + Self.longest - 1) / Self.longest
        var sum = [Float](repeating: 0, count: 256)
        for part in 0..<parts {
            let start = (samples.count - Self.longest) * part / (parts - 1)
            sum = vDSP.add(sum, try hear(Array(samples[start..<start + Self.longest])))
        }
        return Self.even(sum)
    }

    /// With the length 1.
    static func even(_ voice: [Float]) -> [Float] {
        let length = sqrt(vDSP.sumOfSquares(voice))
        return length > 0 ? vDSP.divide(voice, length) : voice
    }

    private func hear(_ samples: [Float]) throws -> [Float] {
        guard !samples.isEmpty else { return [Float](repeating: 0, count: 256) }
        let full = (0..<Self.longest).map { samples[$0 % samples.count] }
        let input = try MLMultiArray(shape: [1, 1, 80, Self.moments as NSNumber], dataType: .float32)
        input.withUnsafeMutableBufferPointer(ofType: Float.self) { place, _ in pitches.write(full, moments: Self.moments, to: place) }
        let heard = try network.prediction(from: MLDictionaryFeatureProvider(dictionary: ["pitches": input]))
        guard let output = heard.featureValue(for: "heard")?.multiArrayValue else { throw CocoaError(.coderInvalidValue) }
        return Self.even(vDSP.add(Self.times(table, Self.pooled(output)), added))
    }

    /// The mean of each number over time, and how much it goes up and down.
    private static func pooled(_ heard: MLMultiArray) -> [Float] {
        let time = heard.shape[3].intValue, strides = heard.strides.map(\.intValue)
        var all = [Float](repeating: 0, count: 2 * channels * rows)
        heard.withUnsafeBufferPointer(ofType: Float.self) { from in
            for channel in 0..<channels {
                for row in 0..<rows {
                    let start = from.baseAddress! + channel * strides[1] + row * strides[2], at = channel * rows + row
                    var mean: Float = 0, squares: Float = 0
                    vDSP_meanv(start, strides[3], &mean, vDSP_Length(time))
                    vDSP_measqv(start, strides[3], &squares, vDSP_Length(time))
                    all[at] = mean
                    all[channels * rows + at] = sqrt(max(squares - mean * mean, 0) * Float(time) / Float(time - 1) + 1e-8)
                }
            }
        }
        return all
    }

    private static func times(_ table: [Float], _ numbers: [Float]) -> [Float] {
        var out = [Float](repeating: 0, count: 256)
        vDSP_mmul(table, 1, numbers, 1, &out, 1, 256, 1, vDSP_Length(numbers.count))
        return out
    }
}

/// How loud 80 pitches are at each moment, 10 ms apart, as Kaldi measures it: the network has learned with that.
private final class Pitches {
    private static let size = 512, window = 400, step = 160, count = 80
    private let setup = vDSP_create_fftsetup(9, FFTRadix(kFFTRadix2))!
    private let hamming = (0..<window).map { 0.54 - 0.46 * cos(2 * Float.pi * Float($0) / Float(window - 1)) }
    /// A row for each frequency and a column for each pitch.
    private let filters: [Float]

    init() {
        func pitch(_ hertz: Float) -> Float { 1_127 * log(1 + hertz / 700) }
        let low = pitch(20), width = (pitch(8_000) - low) / Float(Self.count + 1)
        var filters = [Float](repeating: 0, count: Self.size / 2 * Self.count)
        for frequency in 0..<Self.size / 2 {
            let place = (pitch(Float(frequency) * 16_000 / Float(Self.size)) - low) / width
            for i in 0..<Self.count { filters[frequency * Self.count + i] = max(0, min(place - Float(i), Float(i + 2) - place)) }
        }
        self.filters = filters
    }

    deinit { vDSP_destroy_fftsetup(setup) }

    /// A row for each pitch, with its mean taken away.
    func write(_ samples: [Float], moments: Int, to place: UnsafeMutableBufferPointer<Float>) {
        let half = Self.size / 2
        var energies = [Float](repeating: 0, count: moments * half), real = [Float](repeating: 0, count: half), imaginary = real
        for moment in 0..<moments {
            // The numbers have been made with sound of 16 bits.
            var piece = vDSP.multiply(32_768, samples[(moment * Self.step)..<(moment * Self.step + Self.window)])
            piece = vDSP.add(-vDSP.mean(piece), piece)
            var sharp = piece
            for i in 1..<Self.window { sharp[i] = piece[i] - 0.97 * piece[i - 1] }
            sharp[0] = piece[0] * 0.03
            vDSP.multiply(sharp, hamming, result: &sharp)
            sharp += [Float](repeating: 0, count: Self.size - Self.window)
            real.withUnsafeMutableBufferPointer { real in
                imaginary.withUnsafeMutableBufferPointer { imaginary in
                    var split = DSPSplitComplex(realp: real.baseAddress!, imagp: imaginary.baseAddress!)
                    sharp.withUnsafeBytes { vDSP_ctoz($0.bindMemory(to: DSPComplex.self).baseAddress!, 2, &split, 1, vDSP_Length(half)) }
                    vDSP_fft_zrip(setup, &split, 1, 9, FFTDirection(FFT_FORWARD))
                    // The highest frequency lies beside the lowest. Nobody needs it.
                    imaginary[0] = 0
                    energies.withUnsafeMutableBufferPointer { vDSP_zvmags(&split, 1, $0.baseAddress! + moment * half, 1, vDSP_Length(half)) }
                }
            }
        }
        var pitches = [Float](repeating: 0, count: moments * Self.count)
        vDSP_mmul(energies, 1, filters, 1, &pitches, 1, vDSP_Length(moments), vDSP_Length(Self.count), vDSP_Length(half))
        // The transform gives everything twice as large, and the energies are four times as large.
        pitches = vForce.log(vDSP.clip(vDSP.multiply(0.25, pitches), to: Float.ulpOfOne...Float.greatestFiniteMagnitude))
        for i in 0..<Self.count {
            let row = place.baseAddress! + i * moments
            pitches.withUnsafeBufferPointer { vDSP_mmov($0.baseAddress! + i, row, 1, vDSP_Length(moments), vDSP_Length(Self.count), 1) }
            var mean: Float = 0
            vDSP_meanv(row, 1, &mean, vDSP_Length(moments))
            mean = -mean
            vDSP_vsadd(row, 1, &mean, row, 1, vDSP_Length(moments))
        }
    }
}
