import Testing

@testable import Sound

struct FirstVoiceTests {
    /// A voice of its own for each person, and a little different each time.
    /// The shorter the sentence, the more.
    private func look(_ person: Int, _ time: Int, _ difference: Float = 0.6) -> [Float] {
        var all = [Float](repeating: 0, count: 256)
        all[person] = 1
        all[20 + time % 200] = difference
        return VoiceModel.even(all)
    }

    private func say(_ first: inout FirstVoice, _ person: Int, _ time: Int) -> [Float]? {
        first.heard(look(person, time))
    }

    @Test func knowsItsOwnerAfterSixSentences() {
        var first = FirstVoice(), voice: [Float]?
        for time in 0..<6 {
            #expect(voice == nil)
            voice = say(&first, 1, time)
        }
        #expect(voice.map { alike($0, look(1, 150)) } ?? 0 > 0.7 && voice.map { alike($0, look(2, 150)) } ?? 1 < 0.3)
    }

    @Test func aGuestInBetweenChangesNothing() {
        var first = FirstVoice(), voice: [Float]?
        for (time, person) in [1, 1, 2, 1, 1, 1, 1].enumerated() { voice = say(&first, person, time) }
        #expect(voice.map { alike($0, look(1, 150)) } ?? 0 > 0.7)
    }

    @Test func neverDecidesWhereSeveralPeopleUseIt() {
        var first = FirstVoice()
        for time in 0..<60 {
            let voice = say(&first, 1 + time % 2, time)
            #expect(voice == nil)
        }
    }

    /// "Scroll down." Two of these are hardly alike, but each is like the middle of the others.
    @Test func knowsItsOwnerFromShortOrders() {
        var first = FirstVoice(), voice: [Float]?
        for time in 0..<8 where voice == nil { voice = first.heard(look(1, time, 1.15)) }
        #expect(alike(look(1, 1, 1.15), look(1, 2, 1.15)) < 0.45)
        #expect(voice.map { alike($0, look(1, 150, 1.15)) } ?? 0 > 0.55)
    }
}
