import Testing
@testable import Minds

/// The same examples as in `app/mind/src/words.rs`.
@Test func tellsInAFewWordsWhatItIsThinkingAbout() {
    let out = "Working it out"
    for (thought, words) in [
        ("Parsing the puzzle grid yields initial placements. Row two needs", "Parsing the puzzle grid"),
        ("First.\n\nEvaluating column five constraints then isolates six.\n\n", "Evaluating column five"),
        ("Cross-referencing row three and column five then confirms it.", "Cross-referencing row three"),
        ("**Checking the board**\n\nI see that", "Checking the board"),
        ("**One thing**\n\nIt is so.\n\n**Comparing the two lists**", "Comparing the two lists"),
        ("Parsing the puz", out), ("**Checking the bo", out), ("Row constraints isolate 5 at coordinates one and two.", out), ("", out),
        ("Writing to Kim Miller about the money.", out), ("Typing 4000 into the field.", out),
        ("**Reading the mail from Kim**", "Reading the mail"), ("**Miller owes money**", out), ("**Checking the grid - row five**", "Checking the grid"), ("Typing \"I am ill\" into the field.", out),
    ] {
        #expect(Thinking.words(thought) == words, "\(thought)")
    }
}
