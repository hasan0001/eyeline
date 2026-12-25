import CoreML

/// Writes down up to 15 seconds of speech at once, on the neural chip of this Mac: NVIDIA's Parakeet, which Moondream has
/// trained further. It hears a sentence as a whole, and that is what people with an accent need.
final class Parakeet {
    static let longest = 240_000
    private static let blank = 8192

    private let sound, encoder, language: MLModel
    private let joint: Joint?, slowJoint: MLModel?
    /// The pieces that words are made of. One that begins a word begins with a space.
    private let pieces: [String]
    /// Those that English can need. It knows 25 languages, and a strong accent can sound like another one.
    private let isEnglish: [Bool]

    init(folder: URL) throws {
        func model(_ name: String, _ units: MLComputeUnits) throws -> MLModel {
            let configuration = MLModelConfiguration()
            configuration.computeUnits = units
            return try MLModel(contentsOf: folder.appending(path: name + ".mlmodelc"), configuration: configuration)
        }
        sound = try model("Preprocessor", .cpuOnly)
        encoder = try model("Encoder", .cpuAndNeuralEngine)
        language = try model("Decoder", .cpuOnly)
        joint = Joint(folder: folder.appending(path: "JointDecisionv3.mlmodelc"))
        slowJoint = joint == nil ? try model("JointDecisionv3", .cpuOnly) : nil
        let known = try JSONDecoder().decode([String: String].self, from: Data(contentsOf: folder.appending(path: "parakeet_vocab.json")))
        pieces = (0..<Self.blank).map { (known[String($0)] ?? "").replacing("\u{2581}", with: " ") }
        isEnglish = pieces.map { $0.allSatisfy(\.isASCII) }
    }

    /// 16,000 samples a second. `certainty` is how sure it was of the pieces, from 0 to 1.
    func read(_ samples: [Float], hints: Hints) throws -> (text: String, certainty: Float) {
        let signal = try Self.array([1, Self.longest as NSNumber]) { place in
            samples.withUnsafeBufferPointer { place.baseAddress!.update(from: $0.baseAddress!, count: min($0.count, Self.longest)) }
        }
        let count = try Self.number(min(samples.count, Self.longest))
        let mel = try sound.prediction(from: Inputs(["audio_signal": signal, "audio_length": count]))
        let heard = try encoder.prediction(from: Inputs(["mel": mel["mel"], "mel_length": mel["mel_length"]]))
        return try write(heard["encoder"], steps: heard["encoder_length"][0].intValue, hints)
    }

    /// Goes through the sound in steps of 0.08 seconds. At each one the model says what the next piece is, or that there is
    /// none, and how many steps it takes.
    private func write(_ heard: MLMultiArray, steps: Int, _ hints: Hints) throws -> (String, Float) {
        let width = heard.strides[1].intValue, next = heard.strides[2].intValue
        let choose: (Int, MLMultiArray) throws -> Joint.Choice
        if let joint, next == 1 {
            heard.withUnsafeBufferPointer(ofType: Float.self) { joint.hear($0.baseAddress!, steps: width) }
            var last: MLMultiArray?
            choose = { step, context in
                if last !== context { context.withUnsafeBufferPointer(ofType: Float.self) { joint.follow($0.baseAddress!) } }
                last = context
                return joint.choose(at: step)
            }
        } else {
            choose = { try self.choose(heard, at: $0, context: $1) }
        }
        var memory = [try Self.array([2, 1, 640]), try Self.array([2, 1, 640])]
        func follow(_ piece: Int) throws -> MLMultiArray {
            let after = try language.prediction(from: Inputs([
                "targets": Self.number(piece, [1, 1]), "target_length": Self.number(1), "h_in": memory[0], "c_in": memory[1],
            ]))
            memory = [after["h_out"], after["c_out"]]
            return after["decoder"]
        }
        var context = try follow(Self.blank), text = "", certainties: [Float] = [], at = 0, written = 0
        while at < steps {
            let choice = try choose(at, context)
            var length = choice.length
            let (piece, certainty) = best(choice.pieces, after: text, hints)
            if piece == Self.blank {
                at += max(length, 1)
                written = 0
                continue
            }
            // It wanted to pass over the piece that a hint has brought.
            if choice.pieces[0].piece == Self.blank { length = min(length, 1) }
            text += pieces[piece]
            certainties.append(certainty)
            context = try follow(piece)
            written = length == 0 ? written + 1 : 0
            if written > 5 { (length, written) = (1, 0) }
            at += length
        }
        return (text.trimmingCharacters(in: .whitespaces), certainties.reduce(0, +) / Float(max(certainties.count, 1)))
    }

    /// By the model itself, when `Joint` does not know how its file is built.
    private func choose(_ heard: MLMultiArray, at step: Int, context: MLMultiArray) throws -> Joint.Choice {
        let width = heard.strides[1].intValue, next = heard.strides[2].intValue
        let now = try Self.array([1, 1024, 1]) { place in
            heard.withUnsafeBufferPointer(ofType: Float.self) { from in
                for i in 0..<1024 { place[i] = from[i * width + step * next] }
            }
        }
        guard let slowJoint else { throw Trouble("The last step of the model is missing.") }
        let choice = try slowJoint.prediction(from: Inputs(["encoder_step": now, "decoder_step": context]))
        let ids = choice["top_k_ids"], scores = choice["top_k_logits"]
        return Joint.Choice(pieces: (0..<ids.count).map { (ids[$0].intValue, scores[$0].floatValue) }, length: choice["duration"][0].intValue)
    }

    /// The likeliest that English can need, where a hint brings one a little ahead of the others.
    private func best(_ likeliest: [(piece: Int, score: Float)], after text: String, _ hints: Hints) -> (Int, Float) {
        var best = Self.blank, highest = -Float.infinity, chance: Float = 0, all: Float = 0
        for (piece, score) in likeliest {
            let itsChance = exp(score - likeliest[0].score)
            all += itsChance
            // The others are less likely, and not even a hint brings them ahead.
            guard score + Hints.most > highest, piece == Self.blank || isEnglish[piece] else { continue }
            let hinted = score + (piece == Self.blank ? 0 : hints.bonus(for: pieces[piece], after: text))
            if hinted > highest { (highest, best, chance) = (hinted, piece, itsChance) }
        }
        return (best, chance / all)
    }

    private static func number(_ value: Int, _ shape: [NSNumber] = [1]) throws -> MLMultiArray {
        let array = try MLMultiArray(shape: shape, dataType: .int32)
        array[0] = value as NSNumber
        return array
    }

    /// Zeros, and then what `fill` writes.
    private static func array(_ shape: [NSNumber], fill: (UnsafeMutableBufferPointer<Float>) -> Void = { _ in }) throws -> MLMultiArray {
        let array = try MLMultiArray(shape: shape, dataType: .float32)
        array.withUnsafeMutableBufferPointer(ofType: Float.self) { place, _ in
            place.update(repeating: 0)
            fill(place)
        }
        return array
    }
}

private final class Inputs: MLFeatureProvider {
    private let values: [String: MLMultiArray]
    init(_ values: [String: MLMultiArray]) { self.values = values }
    var featureNames: Set<String> { Set(values.keys) }
    func featureValue(for name: String) -> MLFeatureValue? { values[name].map(MLFeatureValue.init(multiArray:)) }
}

extension MLFeatureProvider {
    fileprivate subscript(_ name: String) -> MLMultiArray { featureValue(for: name)!.multiArrayValue! }
}
