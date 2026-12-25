/// What is said, reduced to its words: "Stop, please!" is ["stop", "please"].
func words(_ text: String) -> [String] {
    text.lowercased().split { !$0.isLetter && !$0.isNumber && $0 != "'" && $0 != "’" }
        .map { String($0).replacing("’", with: "'") }
}

/// Eyeline is called by its name, also when that was heard a little wrong at the beginning: "Hey island, ...".
public func callsByName(_ text: String) -> Bool { afterName(text) != nil }

/// What is said after or around the name. Nil when it is not called.
func afterName(_ text: String) -> [String]? {
    var said = words(text)
    for name in names {
        if let at = said.indices.first(where: { said[$0...].starts(with: name) }) {
            said.removeSubrange(at..<at + name.count)
            return said
        }
    }
    let greeted = said.drop { greetings.contains($0) }
    for name in misheard where greeted.starts(with: name) && (greeted.count < said.count || greeted.count > name.count) {
        return Array(said.prefix(said.count - greeted.count)) + Array(greeted.dropFirst(name.count))
    }
    return nil
}
private let names = [["eyeline"], ["eye", "line"], ["eyelines"], ["iline"], ["i", "line"]]
private let greetings: Set = ["hey", "hi", "hello", "okay", "ok", "yo", "a", "and", "so"]
private let misheard = [["island"], ["highline"], ["high", "line"], ["my", "line"], ["airline"], ["ireland"], ["eyelid"], ["eyeliner"], ["online"], ["islands"]]

private let stops: Set = [
    "stop", "stop it", "stop that", "stop talking", "cancel", "cancel that", "never mind", "nevermind", "be quiet",
    "quiet", "shut up", "wait", "hold on", "enough", "that's enough",
]
private let fillers: Set = ["okay", "ok", "hey", "please", "eyeline", "no", "now", "just", "claude", "codex", "um", "uh"]

/// The person wants it to stop, and nothing else: "Okay, stop." but not "stop the video".
public func meansStop(_ text: String) -> Bool {
    let said = words(text).filter { !fillers.contains($0) }
    if stops.contains(said.joined(separator: " ")) { return true }
    // People say it again and again: "Stop, stop!", "wait wait", "I said stop doing that".
    let once = said.enumerated().filter { $0.offset == 0 || said[$0.offset - 1] != $0.element }.map(\.element)
    if stops.contains(once.joined(separator: " ")) { return true }
    guard let at = said.firstIndex(of: "stop"), said.count <= 9, said.allSatisfy(besideStop.contains) else { return false }
    return at == 0 || !["don't", "dont", "not", "never"].contains(said[at - 1])
}

/// Not only what it does now, but also what goes on in the background: "Stop, stop!", "stop everything".
func meansStopAll(_ text: String) -> Bool {
    let said = words(text)
    return meansStop(text) && (said.count { $0 == "stop" } > 1 || said.contains("everything") || said.contains("all"))
}

private let besideStop: Set = [
    "stop", "it", "that", "this", "talking", "doing", "everything", "all", "right", "there", "here", "immediately", "working", "on", "what",
    "whatever", "you're", "youre", "you", "are", "i", "said", "told", "to", "do", "don't", "dont", "anymore", "already", "at", "once", "clicking", "typing",
]

private let yes: Set = [
    "yes", "yeah", "yep", "yup", "sure", "okay", "ok", "allow", "it", "that", "go", "ahead", "do", "please", "fine", "alright",
]
private let no: Set = ["no", "nope", "nah", "don't", "not", "deny"]

/// A yes or a no and nothing else, or nil.
func agreement(_ text: String) -> Bool? {
    let said = Set(words(text)).subtracting(["eyeline", "claude", "codex", "thanks", "um", "uh"])
    guard !said.isEmpty, said.isSubset(of: yes.union(no)) else { return nil }
    return said.isDisjoint(with: no)
}

/// The microphone has heard the voice of the bar itself, which said these sentences.
func isEcho(_ heard: String, of sentences: [String]) -> Bool {
    let heard = words(heard), said = sentences.map(words)
    // Many answers are one word of the question: "Now or later?" "Later."
    guard heard.count > 1 else { return said.contains(heard) }
    let all = said.flatMap(\.self)
    guard all.count >= heard.count else { return false }
    return (0...(all.count - heard.count)).contains { all[$0..<($0 + heard.count)].elementsEqual(heard) }
}
