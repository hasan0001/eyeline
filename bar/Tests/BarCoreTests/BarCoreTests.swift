import Testing
@testable import BarCore

private func cut(_ pieces: String...) -> [String] {
    var sentences = Sentences()
    return pieces.flatMap { sentences.add($0) } + sentences.rest()
}

@Test func anAnswerIsCutWhereASentenceEnds() {
    #expect(cut("Sure. I op", "en Safari", "! Do you want ", "3.5 or 4?") == ["Sure.", "I open Safari!", "Do you want 3.5 or 4?"])
    #expect(cut("Ask Dr. Khan, e.g. today. \"Fine.\" Then go") == ["Ask Dr. Khan, e.g. today.", "\"Fine.\"", "Then go"])
    #expect(cut("1. **Open** `it`\n2. Close it\n\n") == ["1. Open it", "2. Close it"])
    #expect(cut(" \n", "...", "\n") == [])
}

@Test func aSentenceIsSpokenAsSoonAsItIsComplete() {
    var sentences = Sentences()
    #expect(sentences.add("One moment.") == [])
    #expect(sentences.add(" It") == ["One moment."])
}

@Test func theVoiceGetsTheBeginningOfALongFirstSentenceAtOnce() {
    var sentences = Sentences()
    #expect(sentences.add("The invoice from Ana, ") == ["The invoice from Ana,"], "it can begin while the rest is still written")
    #expect(sentences.add("which came today, is ready. ") == ["which came today, is ready."])
    #expect(sentences.add("The one from Tom, however, waits. ") == ["The one from Tom, however, waits."], "only the first one is cut")
    _ = sentences.rest()
    #expect(sentences.add("Tom has written again and wants to know today if ") == ["Tom has written again and wants to know today,"], "a place to breathe")
    #expect(sentences.add("it is ready. ") == ["if it is ready."])
    _ = sentences.rest()
    #expect(sentences.add("Two mails are open — one is") == ["Two mails are open,"])
}

@Test func aFirstSentenceIsNotCutWhereNobodyWouldBreathe() {
    #expect(cut("Yes, I can see it.") == ["Yes, I can see it."])
    #expect(cut("Ana, Tom and Lee are in the call.") == ["Ana, Tom and Lee are in the call."])
    #expect(cut("The second mail came from your bank today.") == ["The second mail came from your bank today."])
    #expect(cut("The wonderful old brown leather chair in the corner is gone.") == ["The wonderful old brown leather chair in the corner is gone."])
    #expect(cut("At 10,000 dollars it is cheap.") == ["At 10,000 dollars it is cheap."])
    #expect(cut("Okay. In Berlin, Tom waits.") == ["Okay.", "In Berlin, Tom waits."])
}

@Test(arguments: ["Stop.", "okay, stop", "Wait!", "Um, never mind, please.", "that’s enough"])
func stopMeansStop(text: String) { #expect(meansStop(text)) }

@Test(arguments: ["stop the video", "wait for the upload and then post it", "no", "", "okay"])
func otherWordsDoNotMeanStop(text: String) { #expect(!meansStop(text)) }

@Test func theBarKnowsItsOwnVoice() {
    let reply = ["Done.", "I opened Safari.", "Do you want me to post it now?"]
    #expect(isEcho("do you want me to post", of: reply))
    #expect(!isEcho("yes post it now", of: reply))
    #expect(!isEcho("post", of: reply))
    #expect(isEcho("done", of: reply) && isEcho("safari do you want", of: reply))
    #expect(!isEcho("post it", of: []))
}

@Test func aYesOrANoIsNothingElse() {
    #expect(agreement("Yes, go ahead.") == true && agreement("Okay, do it, Claude") == true)
    #expect(agreement("No!") == false && agreement("don’t do that") == false && agreement("do not allow it") == false)
    #expect(agreement("yes but only the first one") == nil && agreement("Claude") == nil && agreement("") == nil)
}
