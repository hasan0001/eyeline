import Foundation

/// The person talks to somebody else for a while and has said so: "Eyeline, I'm talking to my friends, you do your job".
/// From then on only its name counts.
enum Aside {
    /// They turn away from Eyeline.
    static func begins(_ text: String) -> Bool {
        let said = plain(text)
        // It is a message to somebody: "Tell Tom that I'm on a call".
        if let first = order(said), dictated.contains(first) { return false }
        if said.contains(notYou) || said.contains(donts) { return true }
        return said.contains(others) && (callsByName(text) || said.contains(goOn))
    }

    /// They turn to it again: "Eyeline, I'm back", or only "Eyeline?".
    static func ends(_ text: String) -> Bool {
        let said = plain(text)
        if said.contains(youAgain) { return true }
        guard let rest = afterName(text) else { return false }
        return rest.allSatisfy(fillers.contains) || said.contains(back)
    }

    /// "Eyeline?" and nothing else.
    static func isOnlyItsName(_ text: String) -> Bool { afterName(text)?.allSatisfy(fillers.contains) ?? false }

    /// There is more in the sentence that ends it: "Eyeline, I'm back, open the calendar".
    static func hasMore(_ text: String) -> Bool {
        var said = plain(afterName(text)?.joined(separator: " ") ?? text)
        for part in [youAgain, back] { said = said.replacing(part, with: " ") }
        let words = said.split(separator: " ").filter { !fillers.contains(String($0)) }
        return words.count > 2 || (!words.isEmpty && Reflexes.wantsHands(said))
    }

    /// What there is to do in the sentence that begins it: "Make the thumbnails while I talk to Sam". Not "do your job".
    static func hasOrder(_ text: String) -> Bool {
        var said = plain(text)
        for part in [notYou, donts, others, goOn] { said = said.replacing(part, with: " ") }
        let words = said.split(separator: " ").map(String.init)
        return words.count > 2 && (Reflexes.wantsHands(said) || !work.isDisjoint(with: words))
    }

    private static func plain(_ text: String) -> String {
        var said = " " + words(text).joined(separator: " ").replacing("'", with: "") + " "
        for (long, short) in [(" i am ", " im "), (" do not ", " dont "), (" you are ", " youre "), (" until ", " till ")] {
            said = said.replacing(long, with: short)
        }
        return said
    }

    private static func order(_ said: String) -> String? {
        said.split(separator: " ").map(String.init).first { !fillers.contains($0) && $0 != "eyeline" && $0 != "can" && $0 != "could" && $0 != "you" }
    }

    private static let dictated: Set = ["tell", "write", "type", "reply", "send", "say", "post", "answer", "message", "comment", "text", "email", "mail"]
    private static let fillers: Set = [
        "hey", "hi", "hello", "okay", "ok", "yo", "please", "now", "um", "uh", "so", "and", "yes", "yeah", "there", "are", "you", "again", "eyeline",
    ]
    private static let work: Set = [
        "start", "work", "working", "make", "create", "find", "research", "prepare", "finish", "build", "design", "edit", "render", "export",
        "organize", "summarize", "compare", "translate", "collect", "clean", "fix",
    ]

    private static func pattern(_ text: String) -> Regex<AnyRegexOutput> { try! Regex(text) }

    // Compiled once; a pattern is not `Sendable`, but nobody changes it.
    nonisolated(unsafe) private static let notYou = pattern(
        "(im )?(not|wasnt|isnt|arent) (talking|speaking) (to|with) you|(this|that|its|it is|it) (is |was )?not for you")
    nonisolated(unsafe) private static let donts = pattern(
        "(stop|dont) listen(ing)?( to (me|us|this|that|it|them|what))?|dont (disturb|interrupt|bother) (me|us)|dont (talk|speak|answer|reply|respond) to (me|us|this|that)|dont (catch|hear|pay attention to|react to) (me|us|this|that|it|what|anything)|dont get (stopped|disturbed|distracted|interrupted)|ignore (me|us|this for|what im|what i|what we|everything i|everything we)|(only|just) listen (when|if) i (say|call)|wait till i (call|say your)")
    nonisolated(unsafe) private static let others = pattern(
        "im (just |now |still )*(talking|speaking|chatting) (to|with|on) (?!you )|im (on|in) (a|the|my) (call|phone|meeting|video call|zoom call)|let me (talk|speak) (to|with) (?!you )|while i (talk|speak) (to|with) (?!you )")
    nonisolated(unsafe) private static let goOn = pattern(
        "(you )?(just |can )*(do|keep doing|continue|go on with) (your|the) (own )?(job|work|thing|stuff)|(just )?(keep|go on|carry on|continue) (working|going|with it)|carry on|go around and do")
    nonisolated(unsafe) private static let youAgain = pattern(
        "(im |now im |im now )talking (to|with) you|you can (listen|hear me)( to me)?( again| now)|start listening( again)?|listen to me( again| now)")
    nonisolated(unsafe) private static let back = pattern(
        " im (back|done|finished|free|here)|call is over|im off the|listen|wake up|come back| back again")
}
