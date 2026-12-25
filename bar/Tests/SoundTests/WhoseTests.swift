import Testing

@testable import Sound

struct WhoseTests {
    private func after(_ looks: [(Float, Double)], from start: Whose = Whose()) -> Whose {
        looks.reduce(into: start) { $0.look($1.0, seconds: $1.1) }
    }

    @Test func oneGoodLookIsEnough() {
        #expect(after([(0.26, 0.6)]).answer == .owner && after([(0.31, 0.9)]).answer == .owner)
        #expect(after([(0.26, 0.9)]).answer == .unknown)
    }

    @Test func somebodyElseIsKnownAfterTwoLooks() {
        #expect(after([(0.02, 0.6)]).answer == .unknown)
        #expect(after([(0.02, 0.6), (0.05, 0.9)]).answer == .other)
    }

    /// A door, a cough, or a word at the same time.
    @Test func theOwnerIsNotGivenUpForOneBadLook() {
        #expect(after([(0.6, 0.9), (0.02, 0.9)]).answer == .owner)
        let gone = after([(0.6, 0.9), (0.02, 0.9), (0.01, 0.9)])
        #expect(gone.answer == .other && gone.wasOwner && gone.mayBeOwner(isAsLoud: false), "the sentence is still theirs")
    }

    @Test func aWordThatWasTooShortCountsWhenItIsAsLoudAsTheOwner() {
        #expect(after([(0.15, 0.4)]).mayBeOwner(isAsLoud: true) && !after([(0.15, 0.4)]).mayBeOwner(isAsLoud: false))
        #expect(!after([(0.05, 0.4)]).mayBeOwner(isAsLoud: true) && after([(0.24, 0.4)]).mayBeOwner(isAsLoud: false))
    }
}

struct LiveVoiceTests {
    /// Two directions are alike by the cosine of the angle between them.
    private func voice(_ likeness: Float, _ side: Int) -> [Float] {
        var all = [Float](repeating: 0, count: 256)
        (all[0], all[side]) = (likeness, (1 - likeness * likeness).squareRoot())
        return all
    }

    private func say(_ live: inout LiveVoice, _ likeness: Float, _ side: Int, isOwners: Bool = true, times: Int = 4) -> Bool {
        for _ in 0..<times { _ = live.see(voice(likeness, side), likeness: likeness) }
        return live.sentenceEnded(isOwners: isOwners)
    }

    @Test func learnsHowTheOwnerSoundsNow() {
        var live = LiveVoice()
        let first = live.see(voice(0.3, 1), likeness: 0.3), tooEarly = live.sentenceEnded(isOwners: true)
        #expect(first == 0.3 && !tooEarly, "one look is not enough")
        let learnt = say(&live, 0.3, 1)
        let same = live.see(voice(0.2, 1), likeness: 0.2), other = live.see(voice(0.1, 2), likeness: 0.1)
        #expect(learnt && same > 0.9 && other < 0.15)
    }

    @Test func neverLearnsSomebodyElse() {
        var live = LiveVoice()
        let first = say(&live, 0.3, 1, isOwners: false), second = say(&live, 0.2, 2)
        #expect(!first && !second && live.looks.isEmpty)
        // Once it knows the owner's way of speaking, only the taught voice decides what it learns.
        _ = say(&live, 0.35, 1)
        let third = say(&live, 0.2, 1)
        #expect(!third && live.looks.count == 4)
    }

    @Test func forgetsWhatIsLongAgo() {
        var live = LiveVoice()
        for _ in 0..<20 { _ = say(&live, 0.4, 1) }
        #expect(live.looks.count == 40)
    }
}
