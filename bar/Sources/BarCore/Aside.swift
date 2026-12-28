import Foundation

/// The person talks to somebody else for a while and has said so: "Eyeline, I'm chatting with a neighbour, keep doing your work".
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

    /// It sounds as if it was said to Eyeline, though other people talk too: an order, a request, or a question about what is on the
    /// screen. The words are English, so nobody can say that of another language, and it counts.
    static func isMeant(_ text: String) -> Bool {
        if callsByName(text) || meansStop(text) || isForeign(text) { return true }
        let said = Array(words(text).drop(while: leads.contains))
        guard let first = said.first else { return false }
        if requests.contains(where: said.starts(with:)) || isOrder(first) { return true }
        return asking.contains(first.replacing("'s", with: "")) && !onScreen.isDisjoint(with: said)
    }

    private static func isForeign(_ text: String) -> Bool { text.unicodeScalars.contains { $0.properties.isAlphabetic && $0.value > 0x24F } }

    /// An order can begin with this word.
    static func isOrder(_ word: String) -> Bool { Reflexes.orders.contains(word) || work.contains(word) }

    /// It is meant for it, see `isMeant`, or an order stands behind a second thought: "Actually, open my mail."
    static func orders(_ text: String) -> Bool { isMeant(text) || Beginning(of: text).rest.first.map(isOrder) ?? false }

    /// It takes the place of what the AI is at: another order, or a no. Not a question, an "okay" or a "go on", nor what comes on top of
    /// that work: "And then close it." Work that is ended by mistake is lost, so it has to be clear: "No, he never came back" was said to
    /// somebody else. For another language see `isMeant`.
    static func replaces(_ text: String) -> Bool {
        let begins = Beginning(of: text), behind = begins.rest.dropFirst(), next = behind.first ?? ""
        // "No." But not "no, thanks".
        guard !begins.isOnTop, let first = begins.rest.first else { return begins.isNo && !begins.isContent && !begins.isOnTop }
        switch first {
        case "continue": return false
        // They want to hear something, and the work can go on meanwhile.
        case "tell", "say", "give": return begins.isNo
        case "look": return ["for", "up"].contains(next) || (begins.isNo && next == "at")
        case "go" where ["on", "ahead"].contains(next), "make" where next == "sure": return false
        // "Let's go", "work faster", "take your time": with the same work.
        case "go", "start", "finish", "make", "take", "work", "working": return !behind.allSatisfy(spurs.contains)
        case "not": return namesThing(behind)
        // "Don't stop." And "don't say that" is for a friend.
        case "don't", "dont": return behind.isEmpty || ["do", "touch"].contains(next) || (isOrder(next) && !notAgainst.contains(next))
        default: return isOrder(first) || isForeign(text) || ((begins.isNo || begins.turns) && namesThing(begins.rest))
        }
    }

    /// "The blue one", and nothing that is told about it: "The blue one was nicer."
    private static func namesThing(_ said: ArraySlice<String>) -> Bool {
        guard let first = said.first, pointing.contains(first) else { return false }
        return !said.contains { $0.contains("'") || tells.contains($0) }
    }

    /// How a sentence begins before it says what is to be done: "No, wait, could you please".
    private struct Beginning {
        /// What comes behind that.
        var rest: ArraySlice<String>
        var isNo = false
        /// "Actually": what goes on is not what they meant.
        var turns = false
        /// They are content with what was done, or only cry out.
        var isContent = false
        /// It comes on top of what goes on: "And then".
        var isOnTop = false

        init(of text: String) {
            let said = " " + (afterName(text) ?? words(text)).joined(separator: " ") + " "
            rest = said.replacing(" do not ", with: " don't ").split(separator: " ").map(String.init)[...]
            var last = ""
            while let first = rest.first {
                let begins = { [rest] (all: [[String]]) in all.first(where: rest.starts(with:))?.count }
                // "Show me" is an order.
                let asks = ["show", "tell"].contains(first) ? nil : begins(requests)
                let no = begins(noes), turn = begins(Aside.turns), content = begins(Aside.content)
                guard let count = no ?? turn ?? content ?? asks ?? begins(pauses) ?? (leads.contains(first) ? 1 : nil) else { break }
                isNo = isNo || no != nil
                turns = turns || turn != nil
                isContent = isContent || content != nil
                isOnTop = isOnTop || ["and", "then", "also"].contains(first)
                last = rest[rest.startIndex + count - 1]
                rest = rest.dropFirst(count)
            }
            // "No answer yet", "good work": that is a thing and no order, unless a mark stands between them or it has an object. The ear
            // leaves out many a comma: "No open my mail."
            let isApart = [",", ".", "!", ";"].contains { text.lowercased().contains(last + $0) }
            let hasObject = rest.dropFirst().first.map(objects.contains) ?? false
            let canBeThing = rest.first.map { $0 != "go" && isOrder($0) } ?? false
            if canBeThing, qualify.contains(last), !isApart, !hasObject { (rest, isNo) = ([], false) }
        }
    }

    /// It is over with this what the AI has asked them: a yes, a no, or another order.
    static func answers(_ text: String) -> Bool { agreement(text) != nil || replaces(text) }

    /// "Okay, great, thank you."
    static func isThanks(_ text: String) -> Bool {
        let said = afterName(text) ?? words(text)
        // These say nothing alone: "So, very well, you." And "done" is what they have done.
        guard !said.isEmpty, said != ["done"] else { return false }
        return said.allSatisfy(thanks.contains) && !said.allSatisfy(["you", "so", "it", "very", "that's", "well"].contains)
    }

    /// "Okay.", "yes, please", "thanks": where nobody has asked anything, that orders nothing. "Do it" can be the end of an order.
    static func onlyAgrees(_ text: String) -> Bool { isThanks(text) || saysYes(text) }

    /// "Yes", "sure", and not only "okay".
    static func saysYes(_ text: String) -> Bool {
        agreement(text) == true && words(text).contains(where: ["yes", "yeah", "yep", "yup", "sure", "please"].contains)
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
    /// What an order can begin with. Unlike in `fillers`, "you" and "are" are no part of these: "You look tired" is for a friend.
    private static let leads: Set = [
        "hey", "hi", "hello", "okay", "ok", "yo", "please", "now", "um", "uh", "so", "and", "yes", "yeah", "well", "alright", "right", "then",
        "just", "also", "first", "next",
    ]
    private static let requests = [
        ["can", "you"], ["could", "you"], ["would", "you"], ["will", "you"], ["i", "want", "you", "to"], ["i", "need", "you", "to"],
        ["i'd", "like", "you", "to"], ["i", "would", "like", "you", "to"], ["let's"], ["help", "me"], ["show", "me"], ["tell", "me"],
    ]
    private static let thanks: Set = [
        "thanks", "thank", "you", "okay", "ok", "nice", "cool", "great", "good", "perfect", "awesome", "wonderful", "super", "fine", "alright", "so", "very",
        "much", "that's", "it", "job", "well", "done", "lovely", "excellent", "hey", "a", "lot",
    ]
    /// What is going on is not what they want, whatever comes behind that.
    private static let noes = phrases(
        "no,nope,nah,never mind that,never mind,nevermind,forget about it,forget about that,forget about,forget it,forget that,forget,cancel it,cancel that,cancel")
    private static let turns = phrases("actually,instead,sorry,i meant")
    private static let content = phrases(
        "thank you,thanks,good job,well done,good,great,nice,perfect,cool,fine,that's fine,that's good,that's great,that's it,that's enough,oh")
    /// They say nothing about it either way.
    private static let pauses = phrases("wait a second,wait a minute,wait,hold on,hang on,all right,but,i said,i mean")
    /// With a word like "answer" or "work" behind them that is a thing.
    private static let qualify: Set = ["no", "good", "great", "nice", "perfect", "cool", "fine"]
    private static let objects: Set = ["the", "my", "me", "it", "this", "that", "these", "those", "them", "back", "down", "up"]
    /// Behind "make" or "go" these want the same, or want it sooner.
    private static let spurs: Set = [
        "it", "this", "that", "up", "on", "now", "already", "first", "please", "quick", "quickly", "fast", "faster", "harder", "sooner", "go", "for", "your",
        "time", "easy", "care",
    ]
    /// Behind "don't": it is to go on, or that was said to somebody else.
    private static let notAgainst: Set = ["stop", "pause", "give", "tell", "say", "look"]
    /// With these it is something in particular: "not that one", "no, the blue one".
    private static let pointing: Set = ["that", "this", "these", "those", "the", "there", "here", "now", "like"]
    private static let tells: Set = [
        "i", "you", "he", "she", "we", "they", "is", "are", "was", "were", "be", "has", "have", "had", "will", "would", "can", "could", "did", "does", "never",
    ]
    private static func phrases(_ list: String) -> [[String]] { list.split(separator: ",").map { $0.split(separator: " ").map(String.init) } }
    private static let asking: Set = ["what", "where", "which", "who", "how", "when", "why", "is", "are", "does", "do"]
    private static let onScreen: Set = ["this", "that", "here", "screen", "page", "window", "app"]
    private static let work: Set = [
        "start", "work", "working", "make", "create", "find", "research", "prepare", "finish", "build", "design", "edit", "render", "export",
        "organize", "summarize", "compare", "translate", "collect", "clean", "fix", "explain", "remind", "print", "reload", "google", "calculate", "order",
        "sort", "log", "continue", "define", "list", "count", "schedule", "hide", "skip",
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
