import Accelerate
import Foundation

/// The last step of `Parakeet`: which piece of a word comes next, for one moment of the sound after the words so far. It is asked
/// a dozen times for each second of speech, and each time again when the turn is read again. As a model of its own that took two
/// thirds of all the work of listening, most of it for the call. These are the same numbers, multiplied by the processor at once.
final class Joint {
    struct Choice {
        /// The 64 likeliest pieces, the likeliest first.
        var pieces: [(piece: Int, score: Float)]
        /// How many steps it wants to go on.
        var length: Int
    }

    static let pieces = 8193
    private static let sound = 1024, language = 640, inside = 640, lengths = 5, shown = 64

    private let fromSound, addSound, fromLanguage, addLanguage, toPieces, addPieces: [Float]
    /// The whole sound, step by step, and the words so far, as the last multiplication needs them.
    private var steps: [Float] = [], words = [Float](repeating: 0, count: inside)
    private var both = [Float](repeating: 0, count: inside), scores = [Float](repeating: 0, count: pieces + lengths)

    /// Nil when the file is not built as it is known here. Then the model itself has to do it.
    init?(folder: URL) {
        let out = Self.pieces + Self.lengths
        let sizes = [Self.inside * Self.sound, Self.inside, Self.inside * Self.language, Self.inside, out * Self.inside, out]
        guard let file = try? Data(contentsOf: folder.appending(path: "weights/weight.bin"), options: .mappedIfSafe) else { return nil }
        var parts: [[Float]] = [], at = 64
        for size in sizes {
            // A mark, the kind of numbers (1: 16 bits), how many bytes and where.
            guard file.count >= at + 64, file.number(at, UInt32.self) == 0xDEAD_BEEF, file.number(at + 4, UInt32.self) == 1,
                file.number(at + 8, UInt64.self) == 2 * size, file.number(at + 16, UInt64.self) == at + 64, file.count >= at + 64 + 2 * size
            else { return nil }
            parts.append(file.floats(at + 64, size))
            at = (at + 64 + 2 * size + 63) / 64 * 64
        }
        (fromSound, addSound, fromLanguage, addLanguage, toPieces, addPieces) = (parts[0], parts[1], parts[2], parts[3], parts[4], parts[5])
    }

    /// `heard`: 1,024 rows with a number for each of the `count` steps.
    func hear(_ heard: UnsafePointer<Float>, steps count: Int) {
        var across = Self.multiply(fromSound, heard, rows: Self.inside, by: Self.sound, columns: count)
        for row in 0..<Self.inside { across.withUnsafeMutableBufferPointer { vDSP.add(addSound[row], $0[row * count..<(row + 1) * count], result: &$0[row * count..<(row + 1) * count]) } }
        steps = [Float](repeating: 0, count: across.count)
        vDSP_mtrans(across, 1, &steps, 1, vDSP_Length(count), vDSP_Length(Self.inside))
    }

    private static func multiply(_ a: [Float], _ b: UnsafePointer<Float>, rows: Int, by inner: Int, columns: Int = 1) -> [Float] {
        [Float](unsafeUninitializedCapacity: rows * columns) { place, filled in
            vDSP_mmul(a, 1, b, 1, place.baseAddress!, 1, vDSP_Length(rows), vDSP_Length(columns), vDSP_Length(inner))
            filled = rows * columns
        }
    }

    /// What the words so far are, for the model.
    func follow(_ context: UnsafePointer<Float>) {
        words = vDSP.add(Self.multiply(fromLanguage, context, rows: Self.inside, by: Self.language), addLanguage)
    }

    func choose(at step: Int) -> Choice {
        steps.withUnsafeBufferPointer { vDSP.add($0[step * Self.inside..<(step + 1) * Self.inside], words, result: &both) }
        vDSP.threshold(both, to: 0, with: .clampToThreshold, result: &both)
        scores = vDSP.add(Self.multiply(toPieces, both, rows: scores.count, by: Self.inside), addPieces)
        let length = (0..<Self.lengths).max { scores[Self.pieces + $0] < scores[Self.pieces + $1] }!
        return Choice(pieces: likeliest(), length: length)
    }

    private func likeliest() -> [(piece: Int, score: Float)] {
        scores.withUnsafeBufferPointer { scores in
            let all = scores[..<Self.pieces], highest = vDSP.maximum(all)
            var below: Float = 12
            while true {
                let limit = highest - below
                var near: [(piece: Int, score: Float)] = []
                for piece in 0..<Self.pieces where scores[piece] >= limit { near.append((piece, scores[piece])) }
                if near.count >= Self.shown || near.count == Self.pieces { return Array(near.sorted { $0.score > $1.score }.prefix(Self.shown)) }
                below *= 2
            }
        }
    }
}

extension Data {
    fileprivate func number<T: FixedWidthInteger>(_ at: Int, _: T.Type) -> T { withUnsafeBytes { $0.loadUnaligned(fromByteOffset: at, as: T.self) } }

    /// Numbers of 16 bits, as those of 32 that the processor multiplies best.
    fileprivate func floats(_ at: Int, _ count: Int) -> [Float] {
        withUnsafeBytes { bytes in
            [Float](unsafeUninitializedCapacity: count) { place, filled in
                var from = vImage_Buffer(data: UnsafeMutableRawPointer(mutating: bytes.baseAddress! + at), height: 1, width: vImagePixelCount(count), rowBytes: 2 * count)
                var to = vImage_Buffer(data: place.baseAddress!, height: 1, width: vImagePixelCount(count), rowBytes: 4 * count)
                vImageConvert_Planar16FtoPlanarF(&from, &to, 0)
                filled = count
            }
        }
    }
}
