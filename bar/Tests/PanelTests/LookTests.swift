import AppKit
import BarCore
import SwiftUI
import Testing
@testable import Panel

/// How well one colour can be read on another, as WCAG counts it: 4.5 is enough for text.
private func contrast(_ a: Color.Resolved, _ b: Color.Resolved) -> Double {
    func light(_ c: Color.Resolved) -> Double {
        0.2126 * Double(c.linearRed) + 0.7152 * Double(c.linearGreen) + 0.0722 * Double(c.linearBlue)
    }
    let (high, low) = (max(light(a), light(b)), min(light(a), light(b)))
    return (high + 0.05) / (low + 0.05)
}

private enum Kind: CaseIterable { case light, dark, bubble }

@Test(arguments: Kind.allCases, [Color.black, .white])
private func textCanBeReadOnEveryBackground(kind: Kind, background: Color) {
    let look = kind == .bubble ? Look.bubble(contrast: false, opaque: false) : Look(dark: kind == .dark, contrast: false, opaque: false)
    let plain = EnvironmentValues(), over = look.surface.resolve(in: plain), under = background.resolve(in: plain)
    func mix(_ a: Float, _ b: Float) -> Float { a * Float(look.cover) + b * Float(1 - look.cover) }
    let ground = Color.Resolved(colorSpace: .sRGB, red: mix(over.red, under.red), green: mix(over.green, under.green),
                                blue: mix(over.blue, under.blue))
    #expect(contrast(look.ink.resolve(in: plain), ground) > 7)
    #expect(contrast(look.quiet.resolve(in: plain), ground) > 4.5)
    #expect(contrast(look.onAccent.resolve(in: plain), look.accent.resolve(in: plain)) > 4.5)
}

@Test func aQuietRoomMovesNothing() {
    #expect(Orb.loudness(0.05) == 0)
    #expect(Orb.loudness(0.02) == Orb.loudness(0.08))
    #expect(Orb.loudness(0.3) > 0)
    #expect(Orb.loudness(1) == 1)
}

@MainActor private func grey(_ orb: Orb) async throws -> [UInt8] {
    let view = OrbView()
    view.isCalm = true
    view.show(orb)
    let image = try await Offscreen.image(view, view.frame.size)
    var grey = [UInt8](repeating: 255, count: image.width * image.height)
    let context = try #require(CGContext(data: &grey, width: image.width, height: image.height, bitsPerComponent: 8,
                                         bytesPerRow: image.width, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0))
    context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
    return grey
}

@MainActor @Test func theFacesLookDifferentWithoutColourAndMotion() async throws {
    var pictures: [(Face, [UInt8])] = []
    for face in Face.allCases { pictures.append((face, try await grey(Orb(face: face, isLit: true)))) }
    for (index, a) in pictures.enumerated() {
        for b in pictures[(index + 1)...] {
            let different = zip(a.1, b.1).count { abs(Int($0) - Int($1)) > 60 }
            #expect(different > 200, "\(a.0) and \(b.0) differ in \(different) of \(a.1.count) points")
        }
    }
}

@MainActor @Test func workingWithoutAskingIsSeenAtAGlance() async throws {
    let (asks, alone) = (try await grey(Orb(face: .open, isLit: true)), try await grey(Orb(face: .open, isLit: true, isAlone: true)))
    #expect(zip(asks, alone).count { abs(Int($0) - Int($1)) > 60 } > 300)
}

@MainActor @Test func theEyeTellsWhatGoesOn() {
    func face(_ set: (BarState) -> Void) -> Face {
        let state = BarState()
        (state.mode, state.hears) = (.listening, true)
        set(state)
        return Orb(state).face
    }
    #expect(face { $0.mode = .waking } == .drowsy)
    #expect(face { _ in } == .open)
    #expect(face { $0.mode = .muted; $0.hears = false } == .closed)
    #expect(face { $0.mode = .thinking } == .works)
    #expect(face { $0.mode = .speaking } == .speaks)
    #expect(face { $0.mode = .asking } == .asks)
    #expect(face { $0.problem = "No connection" } == .troubled)
    // The person must always see that it does not hear them.
    #expect(face { $0.mode = .speaking; $0.hears = false } == .closed)
    // It has understood something before the person has finished.
    #expect(face { $0.heard = "Open Notes and"; $0.doing = "Opening Notes" } == .works)
    // Nobody is asked.
    #expect(face { $0.mode = .asking; $0.worksAlone = true } == .works)
}

@MainActor @Test func thePillSaysAWordOrTwo() {
    func status(news: Bool = false, _ set: (BarState) -> Void) -> Status? {
        let state = BarState()
        (state.mode, state.hears, state.mind) = (.listening, true, "Claude")
        set(state)
        return Status(state, isNews: news)
    }
    #expect(status { _ in } == nil)
    #expect(status(news: true) { _ in } == Status(text: "Listening"))
    #expect(status(news: true) { $0.mode = .muted } == Status(text: "Muted"))
    #expect(status { $0.mode = .waking } == Status(text: "Starting Claude"))
    #expect(status { $0.mode = .thinking } == Status(text: "Thinking", stops: true))
    #expect(status { $0.mode = .thinking; $0.thinksFor = 12 } == Status(text: "Thinking 12 s", stops: true))
    #expect(status { $0.doing = "Checking the board"; $0.thinksFor = 5 } == Status(text: "Checking the board 5 s", stops: true))
    #expect(status { $0.mode = .thinking; $0.doing = "Clicking" } == Status(text: "Clicking", stops: true))
    #expect(status { $0.doing = "Opening Notes" } == Status(text: "Opening Notes", stops: true))
    #expect(status { $0.mode = .speaking } == Status(text: "Speaking", stops: true))
    #expect(status { $0.tasks = [Errand(id: "1", name: "Write to Kim")] } == Status(text: "1 task", lists: true))
    // The card says it.
    #expect(status { $0.mode = .asking } == nil)
    #expect(status { $0.mode = .thinking; $0.problem = "No connection" } == nil)
}
