import AppKit
import BarCore
import Testing
@testable import Panel

private let start = ContinuousClock.now

/// A conversation in seconds, and the words that are on the screen.
private struct Story {
    var captions = Captions()
    var moment = Moment(mode: .listening)

    mutating func at(_ seconds: Double, _ change: (inout Moment) -> Void) {
        wake(until: seconds)
        change(&moment)
        captions.see(moment, at: start + .seconds(seconds))
    }

    private mutating func wake(until seconds: Double) {
        while let time = captions.changesAt, time <= start + .seconds(seconds) { captions.wake(at: time) }
    }

    func shown(at seconds: Double) -> String? {
        var story = self
        story.wake(until: seconds)
        return story.captions.shown?.text
    }
}

@Test func whatThePersonSaysIsShownWhileTheySpeak() {
    var story = Story()
    story.at(0) { $0.heard = "What is" }
    #expect(story.captions.shown == Caption(text: "What is", isPerson: true))
    story.at(1) { $0.heard = "What is this?"; $0.mode = .thinking }
    #expect(story.shown(at: 1) == "What is this?")
    #expect(story.shown(at: 2.9) == "What is this?")
    #expect(story.shown(at: 3) == nil)
}

@Test func theAnswerIsShownSentenceBySentence() {
    var story = Story()
    story.at(0) { $0.reply = "This is a map of Ro"; $0.mode = .thinking }
    #expect(story.shown(at: 1) == nil, "half a sentence, which the voice does not say yet")
    story.at(1) { $0.reply = "This is a map of Rome. "; $0.mode = .speaking }
    story.at(1.2) { $0.reply = "This is a map of Rome. It is from 1870. " }
    #expect(story.shown(at: 1.5) == "This is a map of Rome.")
    #expect(story.shown(at: 2.5) == "It is from 1870.")
    // The voice is slower than expected: the words stay.
    #expect(story.shown(at: 20) == "It is from 1870.")
}

@Test func theLastWordsGoTwoSecondsAfterTheVoice() {
    var story = Story()
    story.at(0) { $0.reply = "This is a map of Rome. It is from 1870. "; $0.mode = .speaking }
    // Faster than expected.
    story.at(1) { $0.mode = .listening }
    #expect(story.shown(at: 1) == "It is from 1870.")
    #expect(story.shown(at: 2.9) == "It is from 1870.")
    #expect(story.shown(at: 3) == nil)
}

@Test func theAnswerMakesRoomForThePerson() {
    var story = Story()
    story.at(0) { $0.reply = "This is a map of Rome. It is from 1870. "; $0.mode = .speaking }
    story.at(0.5) { $0.heard = "Stop"; $0.mode = .listening }
    #expect(story.captions.shown == Caption(text: "Stop", isPerson: true))
    #expect(story.shown(at: 3) == nil)
}

@Test func anOldAnswerIsNotShownForANewQuestion() {
    var story = Story()
    story.at(0) { $0.reply = "This is a map of Rome. "; $0.mode = .speaking }
    story.at(2) { $0.mode = .listening }
    story.at(9) { $0.heard = "And this?"; $0.mode = .thinking }
    #expect(story.shown(at: 9) == "And this?")
    #expect(story.shown(at: 12) == nil)
    story.at(13) { $0.reply = "That is a bill. "; $0.mode = .speaking }
    #expect(story.shown(at: 13) == "That is a bill.")
}

@Test func stoppingTakesTheWordsAwayAtOnce() {
    var story = Story()
    story.at(0) { $0.reply = "This is a map of Rome. It is from 1870. "; $0.mode = .speaking }
    story.captions.clear()
    #expect(story.shown(at: 0) == nil)
    story.at(0.1) { $0.mode = .listening }
    #expect(story.shown(at: 1) == nil)
}

@Test(arguments: [
    "I found three flights that fit, and the second one is forty euros cheaper, but it stops for two hours in Vienna and lands late in the evening, so I would take the first one if you want to have dinner there. ",
    "Look at https://example.com/a/very/long/address/that/has/no/spaces/and/goes/on/for/more/than/two/whole/lines/of/the/caption/at/this/size/whatever/one/does. ",
    "No. That is **not** it. Sure. ",
])
func noPieceIsLongerThanTwoLinesOrASingleWord(answer: String) {
    let cards = Captions.cards(answer)
    let one = height(of: "a", Captions.font, .infinity)
    for card in cards {
        #expect(height(of: card, Captions.font, Captions.width(Caption(text: card))) <= 2 * one + 1, "\(card)")
        #expect(Captions.width(Caption(text: card)) <= Look.caption + 2)
    }
    #expect(cards.dropLast().allSatisfy { $0.contains(" ") || $0.count > 40 })
    // Nothing is lost.
    let plain = answer.filter { !"*".contains($0) }
    #expect(cards.joined().filter { !$0.isWhitespace } == plain.filter { !$0.isWhitespace })
}

@Test func theAnswerIsToldToVoiceOverOnceWhenItIsComplete() {
    let speaking = Moment(mode: .speaking, reply: "A map of Rome.")
    var done = speaking
    done.mode = .listening
    #expect(news(from: Moment(mode: .thinking), to: speaking) == nil)
    #expect(news(from: speaking, to: done) == "A map of Rome.")
    #expect(news(from: done, to: done) == nil)
    #expect(news(from: speaking, to: Moment(mode: .asking, reply: "A", question: "Delete it?")) == "Delete it?")
}
