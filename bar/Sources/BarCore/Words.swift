import Foundation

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

/// They only want to know whether it is there: "Hello?", "can you hear me?"
func asksWhetherItIsThere(_ text: String) -> Bool {
    let said = words(text), rest = said.filter { !fillers.contains($0) && !greets.contains($0) }
    return rest.isEmpty ? said.contains(where: greets.contains) : isMade(of: calls.contains, rest[...])
}

/// They only want to know whether it is still at it: "Hello?", "how long will it take?", "come on, hurry up".
func asksWhetherItWorks(_ text: String) -> Bool {
    let said = words(text), rest = said.filter(saysMore)
    return rest.isEmpty ? said.contains(where: greets.contains) : isMade(of: isNudge, rest[...])
}

/// With the next words it can still become that: "how", "come".
func mayAskWhetherItWorks(_ text: String) -> Bool {
    let said = words(text), rest = said.filter(saysMore)
    // "No" can take the order back.
    if said.contains("no") { return false }
    return rest.isEmpty || rest.indices.contains { beginsNudge(rest[$0...].joined(separator: " ")) && isMade(of: isNudge, rest[..<$0]) }
}

/// They can belong to the order that was just given, though they sound like "hurry up": "Write to Kim." "Hello."
func canEnd(_ order: String, with text: String) -> Bool {
    let said = words(order), how = words(text).filter { !fillers.contains($0) && !padding.contains($0) }
    let beginsStep = { (at: Int) in at == 0 || [beforeStep, fillers, greets, padding].contains { $0.contains(said[at - 1]) } }
    // "Tell me" is a question.
    let takesWords = said.indices.contains { takeWords.contains(said[$0]) && beginsStep($0) && !said[($0 + 1)...].starts(with: ["me"]) }
    // "Make the video." "Faster."
    return takesWords || how == ["faster"] || how == ["quicker"] || Ending(of: order) == .hanging
}

/// An "okay" or a "yes" can still belong to this order: many a button is called so, and a short order may lack its name. "Make the title."
/// Whatever lacks nothing is not begun anew because of that.
func takesName(_ order: String) -> Bool {
    let said = words(order)
    return (said.count < 5 && Ending(of: order) != .whole) || said.contains(where: presses.contains)
}
private let presses: Set = ["press", "click", "tap", "hit", "push", "select", "choose", "pick", "tick"]

private func saysMore(_ word: String) -> Bool { !fillers.contains(word) && !greets.contains(word) && !padding.contains(word) }

/// "How about a little?" names nothing that could be done.
private func isNudge(_ phrase: String) -> Bool {
    calls.contains(phrase) || nudges.contains(phrase) || amount(in: phrase).map(amounts.contains) ?? false
}

private func beginsNudge(_ words: String) -> Bool {
    if [calls, nudges, suggests].contains(where: { $0.contains { $0.hasPrefix(words) } }) { return true }
    return amount(in: words).map { begun in amounts.contains { $0.hasPrefix(begun) } } ?? false
}

private func amount(in words: String) -> String? {
    suggests.first(where: words.hasPrefix).map { words.dropFirst($0.count).trimmingCharacters(in: .whitespaces) }
}

/// Only such phrases, one after the other.
private func isMade(of isOne: (String) -> Bool, _ said: ArraySlice<String>) -> Bool {
    said.isEmpty || said.indices.contains { isOne(said[...$0].joined(separator: " ")) && isMade(of: isOne, said[($0 + 1)...]) }
}

/// Whether they say nothing that is not in the order it works on: "Can you open the letter?", "you opened the letter?".
func repeats(_ text: String, _ order: String) -> Bool {
    let said = words(text), order = words(order)
    // "Open that" means something that they see now.
    if let last = said.last, pointing.contains(last), !order.contains(last) { return false }
    guard said.allSatisfy({ !others.contains($0) }) else { return false }
    // "Turn the lights on" is not "turn them off".
    if opposites.contains(where: { said.contains($0) && !order.contains($0) && order.contains($1) }) { return false }
    let own = wanted(in: said), all = wanted(in: order)
    return !own.isEmpty && own.allSatisfy { word in all.contains { isSame(word, $0) } }
}

/// "Open" and "opened".
func isSame(_ a: String, _ b: String) -> Bool { a == b || (a.count > 3 && b.count > 3 && (a.hasPrefix(b) || b.hasPrefix(a))) }

/// It is no small word, such as "the" or "please".
func saysWhat(_ word: String) -> Bool { !small.contains(word) && !numbers.contains(word) }

/// The words that say what is wanted. A number is one of them, "the second game" too, but not "it's been one minute".
private func wanted(in said: [String]) -> [String] {
    let isTime = { (at: Int) in
        if said[at] == "second" { return at > 0 && numbers.contains(said[at - 1]) }
        return numbers.contains(said[at]) && at + 1 < said.count && times.contains(said[at + 1])
    }
    return said.indices.filter { !small.contains(said[$0]) && !isTime($0) }.map { said[$0] }
}

private let greets: Set = ["hello", "hi", "hey", "yo"]
private let calls: Set = [
    "are you there", "you there", "are you still there", "still there", "anybody there", "is anybody there", "anyone there", "is anyone there",
    "can you hear me", "do you hear me",
]
private let nudges: Set = [
    "are you working", "are you still working", "are you working on it", "are you still working on it", "are you doing it", "is it working",
    "still working", "what are you doing", "what you are doing", "what is taking so long", "what's taking so long",
    "what is taking you so long", "what's taking you so long", "why so slow", "why is it so slow", "why are you so slow",
    "why is it taking so long", "why are you taking so long", "why does it take so long", "how long", "how long will it take",
    "how long does it take", "how much longer", "how is it going", "how's it going", "are you done", "are you done yet", "are you finished",
    "is it done", "is it done yet", "is it finished", "is it ready", "done yet", "hurry", "hurry up", "can you hurry", "can you hurry up",
    "could you hurry", "could you hurry up", "faster", "be faster", "do it faster", "quicker", "quick", "come on", "i'm waiting",
    "i am waiting", "i'm still waiting", "i am still waiting", "still waiting", "are you stuck", "did you get stuck", "is it stuck",
    "what is going on", "what's going on", "what's happening", "what is happening",
]
private let suggests: Set = ["how about", "what about"], amounts: Set = ["a few", "a little", "a bit", "some"]
/// What people add to it.
private let padding: Set = ["so", "well", "oh", "alright", "already", "man", "dude", "bro", "buddy"]
/// Any words can follow these and belong to them.
private let takeWords: Set = [
    "type", "write", "say", "tell", "ask", "answer", "reply", "dictate", "remember", "note", "message", "text", "email", "post", "comment",
    "search", "google", "look",
]
/// What a step of an order begins behind. "Send Tom a message" too, but not "open the message".
private let beforeStep: Set = ["and", "then", "also", "to", "you", "let's", "a", "an"]
/// With one of these it is something else.
private let others: Set = [
    "not", "don't", "dont", "no", "never", "stop", "wait", "instead", "but", "cancel", "undo", "back", "again", "another", "other", "new",
    "next", "more",
]
private let small: Set = [
    "a", "an", "the", "to", "of", "in", "on", "at", "and", "or", "so", "i", "you", "we", "he", "she", "it", "its", "it's", "i'm", "you're",
    "this", "that", "these", "those", "my", "your", "me", "us", "can", "could", "would", "will", "do", "did", "does", "need", "want", "please",
    "say", "said", "saying", "tell", "told", "now", "just", "okay", "ok", "alright", "well", "be", "been", "is", "are", "was", "as", "fast",
    "quick", "quickly", "soon", "have", "has", "had", "got", "let's", "for", "with", "from", "eyeline", "um", "uh", "hello", "hey", "hi",
    "minute", "minutes", "seconds", "already", "still", "what", "about", "how",
]
private let numbers: Set = ["one", "two", "three", "five", "ten"], times: Set = ["minute", "minutes", "second", "seconds"]
/// The first one is a small word that `wanted` leaves out.
private let opposites = [("on", "off"), ("in", "out"), ("with", "without")]
private let pointing: Set = ["this", "that", "these", "those"]
