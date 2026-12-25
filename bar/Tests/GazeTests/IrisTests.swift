import Foundation
import Testing
@testable import Gaze

@Test func theIrisIsFoundBetweenThePixels() throws {
    var dice = Dice(), misses: [Double] = []
    for step in 0..<40 {
        let real = SIMD2(56 + 8 * Double.random(in: 0..<1, using: &dice), 59 + 2 * Double.random(in: 0..<1, using: &dice))
        // What is known before is up to three pixels wrong.
        let near = real + [step.isMultiple(of: 2) ? 3 : -3, 1]
        let found = try #require(DrawnEye(centre: real).found(&dice, near: near))
        misses.append(abs(found.centre.x - real.x))
        #expect(abs(found.radius - 9.5) < 1.6)
    }
    let usual = misses.reduce(0, +) / Double(misses.count)
    #expect(usual < 0.25, "\(usual) of a pixel beside it on average")
}

@Test func aStepOfHalfAPixelIsSeen() throws {
    var dice = Dice()
    func place(_ x: Double) throws -> Double {
        try (0..<8).map { _ in try #require(DrawnEye(centre: [x, 60]).found(&dice, near: [60, 60], radius: 9.5)).centre.x }.reduce(0, +) / 8
    }
    let step = try place(60.5) - place(60)
    #expect(abs(step - 0.5) < 0.15, "\(step)")
}

@Test func skinHasNoIris() {
    var dice = Dice()
    let skin = DrawnEye(centre: [60, 60], dark: 150, white: 150, glint: false, pupil: false)
    #expect(skin.found(&dice) == nil)
    #expect(DrawnEye(centre: [60, 60], width: 12).found(&dice) == nil, "too far away")
}
