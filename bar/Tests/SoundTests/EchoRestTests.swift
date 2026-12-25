import Testing
@testable import Sound

/// How long macOS goes on taking the voice out of the sound after it has spoken. Before, it was three seconds each time.
@Suite struct EchoRestTests {
    private static let piece = 0.05

    /// How many seconds after the voice it stops, in a room that sounds like this from then on.
    private func stops(latency: Double = 0, _ room: (Double) -> Float) -> Double? {
        var rest = EchoRest()
        // It has known the room for a while. The microphone gets 10 dB louder when macOS begins to take the voice out.
        for _ in 0..<400 { _ = rest.hear(room(100) - 10, for: Self.piece) }
        rest.voiceBegins()
        for _ in 0..<40 where rest.hear(-45, for: Self.piece) { Issue.record("the voice still speaks") }
        rest.voiceEnds(latency: latency)
        for step in 0..<200 {
            let time = Double(step + 1) * Self.piece
            if rest.hear(room(time), for: Self.piece) { return time }
        }
        return nil
    }

    @Test func soonInAQuietRoom() throws {
        let time = try #require(stops { _ in -72 })
        #expect(time > 0.75 && time < 1)
    }

    @Test func notBeforeTheSpeakersAreSilent() throws {
        let time = try #require(stops(latency: 0.3) { _ in -72 })
        #expect(time > 1.05 && time < 1.3)
    }

    @Test func notInTheMiddleOfAnAnswer() throws {
        // They answer at once, for two seconds, with a breath of a quarter of a second in it.
        let time = try #require(stops { $0 < 2 && !(1...1.25).contains($0) ? -40 : -72 })
        #expect(time > 2.4 && time < 2.7)
    }

    @Test func alsoWhereAFanIsLoud() throws {
        let time = try #require(stops { _ in -48 })
        #expect(time > 0.75 && time < 1)
    }

    @Test func aNewSentenceKeepsItOn() {
        var rest = EchoRest()
        rest.voiceEnds(latency: 0)
        let before = (0..<10).contains { _ in rest.hear(-72, for: Self.piece) }
        rest.voiceBegins()
        let after = (0..<100).contains { _ in rest.hear(-72, for: Self.piece) }
        #expect(!before && !after)
    }
}
