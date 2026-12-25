import AppKit
import BarCore
import QuartzCore
import Testing
@testable import Panel

/// The window server needs a millisecond or more for each picture it has to put together, however small the change. On a
/// screen that shows 144 a second, the smallest thing that glides without end is dear. So the orb is held to a few.
@MainActor private func pictures(_ orb: Orb, wait: Duration? = .milliseconds(400)) async throws -> Double {
    let view = OrbView()
    view.isCalm = false
    return try await Offscreen.pictures(of: view) {
        view.show(orb)
        if let wait { try await Task.sleep(for: wait) }
    }
}

@Test(arguments: [Face.drowsy, .closed, .open, .asks, .troubled])
@MainActor func nothingIsDrawnWhileNothingHappens(face: Face) async throws {
    #expect(try await pictures(Orb(face: face, isLit: true, isAlone: true)) == 0)
}

@Test @MainActor func aVoiceNeedsOnlyAFewPictures() async throws {
    let each = try await pictures(Orb(face: .speaks, isLit: true, isAlone: false))
    #expect(each > 4 && each <= 10, "\(each) a second")
}

/// While it works, the eye jumps about once a second.
@Test @MainActor func aJumpOfTheEyeNeedsOnlyAFewPictures() async throws {
    let view = OrbView()
    view.isCalm = false
    let each = try await Offscreen.pictures(of: view) {
        view.show(Orb(face: .works, isLit: true, isAlone: false))
        try await Task.sleep(for: .milliseconds(400))
        view.look(at: Drawing.aside[1])
    }
    #expect(each * 2 >= 2 && each * 2 <= 5, "\(each * 2)")
}

@Test @MainActor func aBlinkIsSeenAndThenOver() async throws {
    let each = try await pictures(Orb(face: .asks, isLit: true, isAlone: false), wait: nil)
    #expect(each > 2 && each < 15, "\(each) a second")
}

@Test @MainActor func thePupilJumpsWithALoudVoice() async throws {
    let view = OrbView()
    view.isCalm = false
    let each = try await Offscreen.pictures(of: view) {
        view.show(Orb(face: .open, isLit: true, isAlone: false))
        try await Task.sleep(for: .milliseconds(400))
        view.show(loudness: 1)
    }
    #expect(each < 1, "\(each) a second")
}
