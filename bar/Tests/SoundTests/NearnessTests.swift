import Testing

@testable import Sound

struct NearnessTests {
    private func knows(_ person: [Float], _ others: [Float] = []) -> Nearness {
        var nearness = Nearness()
        person.forEach { nearness.learn($0, isPerson: true) }
        others.forEach { nearness.learn($0, isPerson: false) }
        return nearness
    }

    @Test func everybodyIsHeardUntilItKnowsThePerson() {
        #expect(!Nearness().isFar(-70) && !knows([-40, -41, -39]).isFar(-70))
    }

    @Test func aFilmInTheRoomIsFar() {
        let nearness = knows([-40, -42, -38, -41, -39], [-58, -56, -60])
        #expect(nearness.isFar(-57) && nearness.isFar(-52) && !nearness.isFar(-43))
        // What is much quieter than the person ever was is far, also without an example.
        #expect(knows([-40, -42, -38, -41, -39]).isFar(-60))
    }

    /// Twenty sentences, from a whisper to a loud voice.
    @Test func somebodyWhoSpeaksNowLoudNowQuietlyIsNeverFar() {
        let owner: [Float] = [-54, -53, -52, -51, -50, -49, -48, -47, -46, -45, -44, -43, -42, -41, -40, -39, -38, -37, -36, -36]
        #expect(owner.allSatisfy { !knows(owner, [-55, -54, -56]).isFar($0) })
        #expect(knows(owner, [-62, -60, -61]).isFar(-61))
    }

    @Test func anotherMicrophoneMakesNobodyDeaf() {
        var nearness = knows([-30, -31, -29, -30], [-50, -51])
        for _ in 0..<5 { nearness.refuse() }
        #expect(nearness.isFar(-52))
        nearness.refuse()
        #expect(!nearness.isFar(-52))
    }
}
