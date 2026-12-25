import CoreML
import Foundation
import Testing
@testable import Sound

/// The last step of the ear, done directly, against the model that it stands for.
@Suite struct JointTests {
    private static let folder = Models.folder("ear", with: "parakeet_vocab.json")?.appending(path: "JointDecisionv3.mlmodelc")

    @Test(.enabled(if: folder != nil)) func choosesWhatTheModelChooses() throws {
        let folder = try #require(Self.folder), configuration = MLModelConfiguration()
        configuration.computeUnits = .cpuOnly
        let model = try MLModel(contentsOf: folder, configuration: configuration), joint = try #require(Joint(folder: folder))
        var chance = Chance()
        func numbers(_ count: Int, _ size: Float) -> [Float] { (0..<count).map { _ in chance.next() * size } }
        func array(_ numbers: [Float]) throws -> MLMultiArray {
            let array = try MLMultiArray(shape: [1, numbers.count as NSNumber, 1], dataType: .float32)
            for (i, number) in numbers.enumerated() { array[i] = number as NSNumber }
            return array
        }
        let steps = 5
        var otherLengths = 0
        for _ in 0..<20 {
            // Row after row, as the model before it gives them.
            let sounds = (0..<steps).map { _ in numbers(1_024, 0.05) }, words = numbers(640, 0.05)
            joint.hear((0..<1_024).flatMap { row in sounds.map { $0[row] } }, steps: steps)
            joint.follow(words)
            for step in 0..<steps {
                let mine = joint.choose(at: step)
                let its = try model.prediction(from: MLDictionaryFeatureProvider(dictionary: [
                    "encoder_step": array(sounds[step]), "decoder_step": array(words),
                ]))
                func values(_ name: String) throws -> MLMultiArray { try #require(its.featureValue(for: name)?.multiArrayValue) }
                let pieces = try values("top_k_ids"), scores = try values("top_k_logits"), length = try values("duration")
                #expect(mine.pieces.count == 64)
                // It reckons with 16 bits, so two that are equally likely can change places.
                if mine.length != length[0].intValue { otherLengths += 1 }
                #expect(abs(mine.pieces[0].score - scores[0].floatValue) < 0.2)
                let known = Dictionary(uniqueKeysWithValues: mine.pieces.map { ($0.piece, $0.score) })
                for i in 0..<10 { #expect(abs((known[pieces[i].intValue] ?? -100) - scores[i].floatValue) < 0.2) }
            }
        }
        #expect(otherLengths < 4, "of 100")
    }

    /// Another version of the model may be built in another way. Then the model does it itself, as before.
    @Test func aFileThatIsBuiltInAnotherWayIsLeftAlone() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString), weights = folder.appending(path: "weights")
        try FileManager.default.createDirectory(at: weights, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        #expect(Joint(folder: folder) == nil)
        for bytes in [Data(), Data(count: 64), Data(count: 13_000_000)] {
            try bytes.write(to: weights.appending(path: "weight.bin"))
            #expect(Joint(folder: folder) == nil)
        }
    }
}

/// The same numbers each time.
private struct Chance {
    private var state: UInt32 = 1
    mutating func next() -> Float {
        state = state &* 1_664_525 &+ 1_013_904_223
        return Float(state >> 8) / 8_388_608 - 1
    }
}
