import Testing
@testable import Sound

@Suite struct TidyTests {
    @Test(arguments: [
        ("Put this uh on the Message Board for Sunday at 3 in the in the afternoon.", "Put this on the Message Board for Sunday at 3 in the afternoon."),
        ("Reply to Robin and say, say that it is ready.", "Reply to Robin and say that it is ready."),
        ("Find the invoice and put it in put it in this folder.", "Find the invoice and put it in this folder."),
        ("Um, open Notes.", "open Notes."),
        ("Up and click up, show me the tasks.", "Open click up, show me the tasks."),
        ("Uh.", ""),
    ]) func leavesOutWhatNobodyMeant(_ said: String, _ meant: String) {
        #expect(Tidy.text(said) == meant)
    }

    /// Twice can mean twice.
    @Test(arguments: [
        "Next tab next tab", "Next tab. Next tab.", "Scroll down. Scroll down.", "It is very very big.", "Type 5 5 7.", "I know that that works.",
        "The server is up and running.", "Up and running again.", "Go up and click it.",
    ]) func leavesTheRestAlone(_ said: String) {
        #expect(Tidy.text(said) == said)
    }
}

@Suite struct HintsTests {
    private let hints = Hints(["ClickUp", "DaVinci Resolve"])

    @Test func helpsAWordThatIsLikelyHere() {
        #expect(hints.bonus(for: " ta", after: "Next") > 0)
        #expect(hints.bonus(for: "b", after: "Close the ta") > hints.bonus(for: " ta", after: "Close the"))
        #expect(hints.bonus(for: "p", after: "Close the ta") == 0)
        #expect(hints.bonus(for: "V", after: "Render it in Da") > 0)
        #expect(hints.bonus(for: " Res", after: "Render it in DaVinci") > 0)
    }

    @Test func helpsNothingElse() {
        #expect(hints.bonus(for: " the", after: "Open") == 0)
        #expect(hints.bonus(for: ".", after: "Next tab") == 0)
        // The middle of a word is not its beginning.
        #expect(hints.bonus(for: "b", after: "Go to the data") == 0)
    }
}
