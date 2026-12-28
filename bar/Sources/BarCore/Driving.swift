import Foundation

/// What somebody says while the AI works and that changes nothing about the work: "Come on, three left", "finish it instead of thinking
/// so much", "how long is it going to take?". The AI would begin anew because of it, and what it was about to do would be lost.
///
/// A list of whole sentences would never be complete, and a list of words would take a new order for a "hurry up". So every word has to be
/// explained: it belongs to such a phrase, says nothing by itself, or stands in the order that goes on. One that is left over makes a new
/// message of the sentence. The same as `driving.rs`.
enum Driving {
    /// It is to go on, and sooner: "Hurry up."
    case on
    /// "How long will it take?"
    case howLong
    /// "What are you doing?"
    case what
    /// "Are you still there?", "is it done?"
    case whether

    /// Nil: there is something new in what they say while the AI works, or there could be. `order`: all that it is at. `doing`: its step
    /// now, as they read it. `isLate`: whoever says the same again so soon can mean it twice.
    static func nothingNew(_ text: String, order: String, doing: String, isLate: Bool) -> Driving? {
        if wantsOtherSpeed(text, order) || wantsToKnow(text, order) { return nil }
        if let what = driving(text, order) { return what }
        if asksWhetherItWorks(text) { return .whether }
        return isLate && isOrderedAgain(text, order, doing) ? .on : nil
    }

    /// The AI has failed at this order, and they want nothing but that it does it after all: "Try again." "Come on."
    static func wantsAgain(_ text: String, order: String) -> Bool {
        let left = split(plain(text)).filter { !saysNothing.contains($0) }.joined(separator: " ")
        return again.contains(left) || nothingNew(text, order: order, doing: "", isLate: true) != nil
    }

    /// "Scroll down slowly." "Faster."
    private static func wantsOtherSpeed(_ text: String, _ order: String) -> Bool {
        words(order).contains(where: haveSpeed.contains) && speed.isFound(in: plain(text))
    }

    /// "Look up the train." "How long does it take?"
    private static func wantsToKnow(_ text: String, _ order: String) -> Bool {
        words(order).contains(where: lookUp.contains) && takes.isFound(in: plain(text))
    }

    /// There is nothing in it but such phrases.
    private static func driving(_ text: String, _ order: String) -> Driving? {
        let said = plain(text), order = plain(order)
        // "Click when I say go." "Let me do it." "Don't think so."
        let hasDoubts = [" dont think so ", " dont think that "].contains(where: said.hasSuffix)
        if cue.isFound(in: order) || themselves.isFound(in: said) || tellsHowItIs(said, order) || hasDoubts { return nil }
        let ofOrder = split(withoutLimits(order)).filter(saysWhat)
        // "Come on, again!" can be one time more.
        let isOrdered = { (word: String) in !onceMore.contains(word) && ofOrder.contains { isSame(word, $0) } }
        let begun = asks.replace(in: said, with: " ")
        for (asks, what) in [(asksHowLong, Driving.howLong), (asksWhat, .what), (asksWhether, .whether)] {
            let rest = asks.replace(in: begun, with: " + ")
            // "How long is it?" is about the film, and "I'm still working on it" is no question.
            if what == .howLong, thingIs.isFound(in: rest) { continue }
            if rest.contains("+"), Set(split(rest)).isDisjoint(with: ["i", "im"]), explains(rest, { _ in false }) { return what }
        }
        let isReady = ready.replace(in: begun, with: " + ", keeping: ["what", "its"])
        if isReady.contains("+"), explains(isReady, isOrdered) { return .whether }

        let ordered = Set(split(order)), hasLimits = !limits.isDisjoint(with: ordered)
        // "It takes an hour" can belong into the letter, and "I'm in a hurry" to the train that they look for. And whoever needs it now does
        // not want to have it deleted.
        let takesFacts = !takeFacts.isDisjoint(with: ordered), takesAway = !takeAway.isDisjoint(with: ordered)
        let isFact = { (found: String) in
            !ofIt.isFound(in: found) && (takesFacts || (takesAway && (found.contains("need ") || found.contains("want "))))
        }
        let isAsked = why.isFound(in: said)
        var rest = long.replace(in: said) { isFact($0) && !isAsked ? " " : " + " }
        // "Why does one letter take so long?"
        if rest.contains("+") { rest = why.replace(in: rest, with: " ") }
        rest = needed.replace(in: rest, with: " + ", keeping: ["what"])
        rest = states.replace(in: rest) { isFact($0) ? " " : " » " }
        rest = alone.replace(in: rest, with: " » ")
        // Not "let's go home".
        rest = haste.replace(in: rest, with: " + ").replacing(" lets go", with: " »")
        // "Scroll slowly." "Faster." And "go on" is more than they had ordered.
        let isOpen = !hasLimits && !hasToWait(order)
        if haveSpeed.isDisjoint(with: ordered) {
            rest = speed.replace(in: rest, with: " » ")
            if isOpen { rest = goOn.replace(in: dontStop.replace(in: rest, with: " » "), with: " + ") }
        }
        // "Finish with the letter" is the end of it.
        if isOpen, endedByPress.isDisjoint(with: split(said)), !said.contains(" finish with ") {
            rest = finish.replace(in: rest, with: " + ")
            if rest.contains("+") { rest = inTime.replace(in: rest, with: " ") }
        }
        guard rest.contains("+") || rest.contains("»") else { return nil }
        rest = left.replace(in: rest, with: " ")
        // "Make it quick, thirty minutes" says how long the meeting is.
        if !takesFacts { rest = time.replace(in: rest, with: " ") }
        rest = beside.replace(in: rest, with: " ")
        // "Come on, my photos!" is no reason to delete them sooner.
        if takesAway, !ordered.contains("my"), rest.contains(" my ") { return nil }
        return explains(rest, isOrdered) && !ordersOtherwise(rest, order) ? .on : nil
    }

    /// With the next words it can still become that. `order` as above.
    static func mayBe(_ text: String, order: String) -> Bool {
        let said = split(plain(text)), ofOrder = split(plain(order)).filter(saysWhat)
        // "Open the folder." "With the red ones." That must not wait.
        if let first = said.first, noBegin.contains(first) || few.contains(first) { return false }
        return said.allSatisfy { word in saysNothing.contains(word) || begin.contains(word) || ofOrder.contains { isSame(word, $0) } }
    }

    /// No word is left that says something.
    private static func explains(_ rest: String, _ isOrdered: (String) -> Bool) -> Bool {
        let said = split(rest), marks: Set = ["+", "»"]
        return said.indices.allSatisfy { at in
            let word = said[at], before = at > 0 ? said[at - 1] : "", next = at + 1 < said.count ? said[at + 1] : ""
            switch word {
            // "Say hurry up" is a text, and so is "write to Kim that it takes forever". Not "write the letter, come on".
            case "+", "»":
                guard let from = said[..<at].lastIndex(where: takeWords.contains) else { return true }
                return said[(from + 1)..<at].contains(where: haveThing.contains) && before != "that"
            // "Come on, that" is something that they see now, and "this is" was cut off from what they say about it.
            case "this", "that", "these", "those":
                let about = said[(at + 1)...].first { !["is", "are", "just", "really", "all"].contains($0) }
                return isOrdered(next) || about.map(marks.contains) ?? false
            // "Four more, come on!" But one more is one more.
            case "more": return few.contains(before) && (next.isEmpty || marks.contains(next))
            case _ where few.contains(word): return next == "more" || isOrdered(word)
            // "Finish all the levels" is more than the first one.
            case "all": return before == "it" || next == "good" || isOrdered("all") || isOrdered("every")
            // "Just the letter" is less than they had ordered.
            case "just": return !["the", "my", "this", "that", "these", "those"].contains(next)
            // Whoever still needs the photos does not want to have them deleted.
            case "need", "want": return ["you", "to", "+", "»", ""].contains(next)
            // "I'm tired of the game."
            case "of": return !["", "+", "»"].contains(before)
            // "First the letter."
            case "first", "last": return isOrdered(word) && isOrdered(next)
            // "Fill it in!"
            case "in", "out", "off": return ["it", "them"].contains(before)
            // "Go on, then."
            case "then": return next.isEmpty && marks.contains(before)
            // "Come on, go!"
            case "go": return (next.isEmpty || marks.contains(next)) && marks.contains(before)
            // At the beginning it comes on top of the order: "And that I'm waiting."
            case "and": return at > 0
            default: return saysNothing.contains(word) || (isOrdered(word) && isDriven(said, at))
            }
        }
    }

    /// "No time for the letter" and "let's go with the letter" say something else about it, "the film is too slow" too, and "faster trains"
    /// are trains. But "finish the letter faster" and "play it faster" drive on.
    private static func isDriven(_ said: [String], _ at: Int) -> Bool {
        let marks: Set = ["+", "»"]
        if let before = said[..<at].last(where: marks.contains) { return before == "+" }
        return said[at...].first(where: marks.contains) != "»" || said[...at].contains(where: Aside.isOrder)
    }

    /// "It's open already": then it has not to be opened. And of "come on, it's perfect" nothing more has to be done, but "it's good, keep
    /// going" drives on.
    private static func tellsHowItIs(_ said: String, _ order: String) -> Bool {
        let said = split(said), verbs = split(order).filter(Aside.isOrder)
        return said.indices.contains { at in
            // "I deleted them already."
            if ["i", "we"].contains(said[at]), let done = said[(at + 1)...].first(where: { !["already", "have", "just"].contains($0) }) {
                return done.hasSuffix("ed") && verbs.contains { isSame(done, $0) }
            }
            guard ["its", "thats", "theyre"].contains(said[at]) else { return false }
            let left = said[(at + 1)...].filter { !["already", "still", "now", "all", "really", "so"].contains($0) }
            if said[at] == "its", left.count == 1, praises.contains(left[0]) { return true }
            let behind = said[(at + 1)...].first { !["already", "still", "now"].contains($0) }
            return behind.map { word in verbs.contains { isSame(word, $0) } } ?? false
        }
    }

    /// They say something else about it than the order did: "Open the letter and close the window." "Come on, close the letter."
    private static func ordersOtherwise(_ rest: String, _ order: String) -> Bool {
        let said = split(rest), order = split(order), marks: Set = ["+", "»"]
        return said.indices.contains { at in
            guard saysWhat(said[at]), !Aside.isOrder(said[at]), !marks.contains(said[at]) else { return false }
            let phrase = said[..<at].split(omittingEmptySubsequences: false, whereSeparator: marks.contains).last ?? []
            guard let verb = phrase.last(where: Aside.isOrder) else { return false }
            let places = order.indices.filter { isSame(said[at], order[$0]) }, first = order.first(where: saysWhat)
            return !places.contains { place in (order[..<place].last(where: Aside.isOrder) ?? first).map { $0 == verb } ?? true }
        }
    }

    /// "Order a pizza and stop before you pay": to pay is not ordered. And of "close the window when it rains" nothing is ordered yet.
    private static func withoutLimits(_ order: String) -> String {
        steps(order).filter { !waitsForSomething($0) }.flatMap { $0.prefix { !limits.contains($0) } }.joined(separator: " ")
    }

    private static func steps(_ order: String) -> [ArraySlice<String>] { split(order).split { ["and", "then"].contains($0) } }

    /// But "look up when it begins" and "tell me when it is full" can begin at once.
    private static func waitsForSomething(_ step: ArraySlice<String>) -> Bool {
        step.indices.contains { conditions.contains(step[$0]) && !($0 > step.startIndex && beforeQuestion.contains(step[$0 - 1])) }
    }

    /// "Do it now" says something new then.
    private static func hasToWait(_ order: String) -> Bool { steps(order).contains(where: waitsForSomething) }

    /// The same order once more: "Open the letter!" With `doing` also while it opens that and the ear had not understood the word: "Append
    /// the letter." "I need you to open the letter."
    private static func isOrderedAgain(_ text: String, _ order: String, _ doing: String) -> Bool {
        let all = plain(text), order = plain(order)
        if cue.isFound(in: order) || themselves.isFound(in: all) || tellsHowItIs(all, order) { return false }
        let ordered = withoutLimits(order), said = beside.replace(in: all, with: " ").replacing(" yet ", with: " ").replacing(" them ", with: " it ")
        let wanted = split(said).filter(saysWhat)
        if !wanted.isEmpty, wanted.allSatisfy(["first", "last"].contains) { return false }
        if wanted.contains(where: onceMore.contains) { return false }
        // Whoever has it compare two pages means one of them.
        let isHeard = !split(ordered).contains { Aside.isOrder($0) && !["go", "open"].contains($0) }
        let opens = isHeard && doing.lowercased().contains("opening") && said.contains(" open ")
        // "The old ones" can be another wish, however often the order names them.
        let verbs = split(ordered).filter(saysWhat).enumerated().filter { $0.offset == 0 || Aside.isOrder($0.element) }.map(\.element)
        guard opens || verbs.contains(where: { verb in wanted.contains { isSame($0, verb) } }) else { return false }
        // "Close the folder" is not "put it into the folder and close the window".
        if !ordersOtherwise(said, order), repeats(said, ordered) { return true }
        guard opens else { return false }
        let what = split(said).filter { !["open", "game", "page", "site", "website"].contains($0) }
        return repeats(what.joined(separator: " "), ordered)
    }

    /// Small words with a space around each, and always the short form.
    private static func plain(_ text: String) -> String {
        shortForms.reduce(" " + words(text).joined(separator: " ").replacing("'", with: "") + " ") { $0.replacing($1.0, with: $1.1) }
    }

    private static func split(_ said: String) -> [String] { said.split(separator: " ").map(String.init) }

    private static let shortForms = [
        (" i am ", " im "), (" do not ", " dont "), (" you are ", " youre "), (" it is ", " its "), (" that is ", " thats "),
        (" what is ", " whats "), (" there is ", " theres "), (" it has been ", " its been "), (" gonna ", " going to "),
        (" gotta ", " got to "), (" whys ", " why is "), (" whens ", " when is "), (" hows ", " how is "), (" youve ", " you have "),
        (" ive ", " i have "), (" cmon ", " come on "), (" comon ", " come on "), (" hurryup ", " hurry up "),
    ]
    /// They mean something by themselves only together with others.
    private static let saysNothing: Set = [
        "okay", "ok", "hey", "hi", "hello", "yo", "please", "eyeline", "claude", "codex", "now", "just", "um", "uh", "so", "well", "oh",
        "ah", "alright", "already", "man", "dude", "bro", "buddy", "mate", "god", "jesus", "jeez", "gosh", "ugh", "wow", "seriously",
        "honestly", "literally", "like", "even", "finally", "today", "i", "im", "you", "lets", "them", "youre", "we", "it", "its", "is",
        "are", "be", "been", "can", "could", "would", "will", "do", "does", "to", "the", "a", "an", "of", "for", "with", "my", "your", "all",
        "really", "actually", "still", "need", "want", "got", "have", "yes", "yeah", "said", "and", "good", "nice", "great", "perfect",
        "cool", "+", "»",
    ]
    /// What is left then of "please try it again now".
    private static let again: Set = [
        "try again", "try that again", "try this again", "try once more", "try one more time", "again", "once more", "one more time", "retry",
    ]
    /// Such a phrase can begin with these, besides.
    private static let begin: Set = [
        "come", "one", "hurry", "harry", "app", "go", "lets", "quick", "quickly", "faster", "quicker", "speed", "little", "bit", "too",
        "slow", "why", "what", "whats", "how", "long", "longer", "much", "many", "when", "taking", "take", "takes", "time", "waiting",
        "dont", "stop", "instead", "thinking", "think", "enough", "less", "keep", "going", "continue", "carry", "on", "get", "finish",
        "complete", "done", "finished", "ready", "almost", "nearly", "there", "left", "remaining", "two", "three", "four", "five", "ten",
        "minutes", "seconds", "this", "that", "did", "stuck", "working", "doing", "happening", "any", "nothing", "far", "at", "or",
        "something", "hear", "me",
    ]
    /// With one of these they go on with the sentence before.
    private static let noBegin: Set = [
        "and", "with", "for", "of", "to", "the", "a", "an", "or", "at", "like", "all", "one", "left", "me", "something", "minutes",
        "seconds", "my", "your", "this", "that", "there", "them",
    ]
    private static let praises: Set = ["good", "nice", "great", "perfect", "cool"]
    private static let few: Set = ["two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"]
    /// They take any words behind them as a text.
    private static let takeWords: Set = [
        "say", "tell", "type", "write", "reply", "answer", "post", "text", "ask", "message", "translate", "spell", "google", "search",
        "note", "comment", "dictate", "remember",
    ]
    /// Then what comes behind that is no text: "Write the letter, come on."
    private static let haveThing: Set = ["the", "a", "an", "my", "your", "this", "that", "it", "them"]
    /// What they say of themselves and of the time can belong to such an order.
    private static let takeFacts: Set = [
        "say", "tell", "type", "write", "reply", "answer", "post", "text", "ask", "message", "email", "mail", "send", "note", "remind",
        "invite", "comment", "find", "look", "search", "check", "book", "plan", "schedule", "compare", "choose", "buy", "order",
        "reserve", "calculate", "timer", "alarm", "reminder", "calendar",
    ]
    private static let takeAway: Set = [
        "delete", "remove", "trash", "empty", "close", "quit", "archive", "uninstall", "clear", "erase", "cancel", "throw", "replace",
    ]
    private static let lookUp: Set = ["find", "look", "search", "check", "compare", "calculate", "plan"]
    /// Also when the order has the same word, that is one more, or something else.
    private static let onceMore: Set = ["again", "another", "other", "next", "more", "back", "undo", "later"]
    /// It was not to begin before that.
    private static let conditions: Set = ["when", "if", "once", "after", "whenever"]
    private static let beforeQuestion: Set = ["me", "us", "him", "her", "them", "up", "out", "see", "check", "ask", "know"]
    /// Work with one of these goes on and on, or at a speed.
    private static let haveSpeed: Set = [
        "scroll", "scrolling", "zoom", "volume", "louder", "quieter", "brighter", "darker", "brightness", "video", "film", "movie",
        "music", "song", "track", "clip", "audio", "sound", "voice", "speed", "playback", "animation", "slow", "slowly", "slower",
        "faster", "drag", "move", "swipe", "skip", "turn", "walk", "drive", "read", "reading", "reel", "gif", "podcast", "playlist",
        "timelapse", "footage", "shot", "scene", "timeline", "intro", "outro", "transition", "slideshow", "slides", "presentation",
        "recording", "record", "animate", "tempo", "mouse", "cursor", "pointer", "scrolls", "videos", "clips", "reels", "shorts",
    ]
    /// It was not to go beyond something.
    private static let limits: Set = [
        "before", "until", "till", "unless", "dont", "not", "never", "but", "except", "only", "stop", "wait", "ask", "without",
    ]
    /// Whoever finishes one of these presses a last button, or hangs up.
    private static let endedByPress: Set = [
        "order", "purchase", "payment", "checkout", "booking", "call", "meeting", "recording", "stream", "chat", "session", "form",
        "registration", "signup", "subscription", "trial", "transaction", "transfer", "timer", "auction", "exam", "test", "quiz", "survey",
    ]

    /// Whole words, however they stand together. N is a number and S a time.
    private static func pattern(_ parts: [String]) -> Pattern {
        let number =
            "(\\d+|a|an|one|two|three|four|five|six|seven|eight|nine|ten|twelve|fifteen|twenty|thirty|forty|"
            + "fifty|sixty|hundred|thousand|half an|a few|few|a couple of|the whole|a whole|one whole|whole|all)"
        let span = "(seconds?|secs?|minutes?|mins?|hours?|days?|weeks?|months?|years?|night|morning|evening|century|eternity)"
        let all = parts.joined(separator: "|").replacing("{N}", with: number).replacing("{S}", with: span)
        return Pattern("\\b(\(all))\\b")
    }

    private static let cue = pattern([
        "(when|until|till|if|once|as soon as|whenever) i (say|tell|shout|give|ask|nod|clap)",
        "on my (mark|signal|command|word)",
    ])
    private static let themselves = pattern([
        "let me (do|finish|play|try|have|go)",
        "(can|may|should|could) i",
        "i (can|will|want to|would like to)",
        "ill",
        "myself",
        "yourself",
        "i (do|finish|get) (it|them|this|that)",
        "im (doing|finishing)",
        // They have it already, or have not made up their mind.
        "(i|we) (already |still )*(have |got )*(have|got) (it|them|one|this|that)",
        "(i|we) dont think",
        "im (still |just |only |always |already )*thinking",
        "i have been thinking",
    ])
    private static let haste = pattern([
        "come (on|one)",
        "(hurry|harry|curry) (it |the (hell|heck|fuck) )?(up|app)( (a|some) (little|bit|more))?",
        "hurry",
        "be quick( about it)?",
        "quick(ly)?",
        "chop chop",
        "(lets )?go( go)+",
        "(lets |just )?go already",
        "go for it",
        "(get a|lets|lets get a) move( on)?",
        "step on it",
        "pick up the pace",
        "fast( fast)*( please)",
        "fast( fast)+",
        "(a bit |a little |some )?more speed",
        "what are you waiting for",
        "(dont )?(keep|keeping|let|letting|make|making) me wait(ing)?( so long| this long| forever)?",
        "any (day|time|moment|minute) now",
        "taking your (sweet |own )?time",
        "(make it|be) (quick|fast)",
        "(work )+work",
        // It thinks.
        "(instead of|stop|no|no more|without|enough|enough with|less|quit|with|done|still|keep|always|only|just) (just |only |all |the |this |that |your |of |like )*(over ?)?thinking( about it)?( so| too| that)?( much| long| hard)?( all (day|night|the time))?",
        "dont (over ?)?think( about it)?( so| too| that| this)?( much| long| hard)?",
        "((why|how come) (do|are) )?(you|youre|you have been) (just |only |still |always |keep )*(over ?)?thinking( so| too| that| way too)?( much| long)?",
        "you (just |only |still |always )*think (so|too|that|way too) (much|long)",
        "you (just |only |still |always )*think (for|like) (for |a |like )*(whole )?({N} )?({S}|ages|ever|forever)",
        "(thinking )+thinking",
        "(too much|so much|all this|all the) thinking",
        "((why|how come) (do|are) (you|we) )?(have to |need to |must |all this |so much )?think(ing)? (so|too|that|way too|this) (much|long|hard)",
        "(you have |youre )?been thinking",
        "think (less|faster|quicker)",
        "(youre |its )?(almost|nearly) there",
        "youre (almost|nearly|so close|close|half ?way)( there| done| finished| through| to it)?",
        "you dont (need|have) to think( about it)?( so much)?",
    ])
    /// With something that they have ordered behind it, that is to be left out, or has time: "Stop wasting time with the letter."
    private static let alone = pattern([
        "(stop |dont |youre )?(waste|wasting) (my |our |any |so much )?time",
        // It has time. That changes nothing either.
        "take (your|you|youre) time",
        "(theres |im in |in )?no (rush|hurry|stress|pressure)",
        "(theres )?no need to (rush|hurry|think)",
        "dont (rush|hurry|stress)( it| yourself)?",
    ])
    /// They say something of themselves and of the time. See `takeFacts`.
    private static let states = pattern([
        // How long they have waited. But whoever has not to wait orders something.
        "(im|i have been|we have been|been|still|were) (still |just |been )*waiting( here| for (you|it|this|so long|too long|that long|ages))*",
        "i have to wait( so long| this long| forever)?",
        "we have to wait (so long|this long|forever)",
        "its been (like |almost |already |over |more than |about )*({N} )?({S}|ages|forever)( now| already)*",
        "(its|it has) been (a|quite a|such a)? ?(while|long time|long enough)",
        "(cant|i dont|we dont) wait( (all (day|night)|any longer|any more|forever|that long))?",
        // There is no time.
        "(dont|havent|havent got|aint got|not) (have |got )?(all (day|night|morning)|the whole (day|night)|(any |the |much |that much )?time|forever)( for (this|that|it))?",
        "(have |got |theres )?no time( for (this|that|it))?",
        "(the |our |my )?time is running( out)?",
        "running out of time",
        "(the )?clock is ticking",
        "in a (hurry|rush)",
        "(needs|has|have) to be (done|finished|ready) (right |by )?(now|today|soon|fast)",
        "(need|want) (it|this|that|this thing) (right |very |really )*(now|fast|quickly|quick|asap|soon|today|immediately|done|finished|ready)",
    ])
    /// It takes long.
    private static let long = pattern([
        "(it |you |this |that |dont )?(always |just |still |even )*(take|takes|taking|took|need|needs)( you| it| me| this)*( (so|too|way too|that|this|really|such) (damn |fucking |freaking |very )?(long|much time)| (like |literally |about )*(forever|ages|years|hours|days|all (day|night)|a long time|an eternity|an age))( (to|for) (think|do it|do this|do that|finish|finish it|answer|respond|react|start|get going|this|that|it))?( to| for)?",
        // "It takes ten minutes" is something that has to be known, and "I need a minute" is a wait.
        "(it |you |this |that |dont )?(always |just |still |even )*(taking|took|(take|takes)( you)? (like|literally))( you| it| me| this)*( like| literally| about)* {N} {S}( (to|for) (think|do it|do this|do that|finish|finish it|answer|respond|react|start|get going|this|that|it))?( to| for)?",
        "(whats taking|what takes)( you| it| this)*( so| that| this)?( damn)?( long)?",
    ])
    /// The AI takes it, and nothing else.
    private static let ofIt = pattern([
        "you|think|answer|respond|react|taking|whats?|all (day|night)",
    ])
    private static let thingIs = pattern([
        "is|was|be|last",
    ])
    private static let takes = pattern([
        "how long does (it|this|that) take",
    ])
    private static let why = pattern([
        "(why|how|how come) (is|does|do|are|can|could|did)",
    ])
    /// "I need that letter done."
    private static let needed = pattern([
        "(need|want) (?<what>((the|my|this|that|these|those) )?[a-z]+) (done|finished|ready)",
    ])
    private static let speed = pattern([
        "(go |do it |work |be |think )?(a |just a )?(little |bit |lot |much |little bit )?(faster|quicker)( than (this|that))?",
        "speed( it| this)? up( a)?( little| bit| lot)?( bit)?",
        "youre slow",
        "(could|can) you be any slower",
        "((why|how) (is|are|can) (it |you |this |that |everything )?(be )?)?(always |just )?(so|too|way too|very|really|such|super|damn|fucking|freaking|painfully|extremely)( damn| fucking| freaking| very)? slow( today)?",
        "why (is|are) (it|you|this|that|everything) (being )?(so )?slow",
    ])
    private static let goOn = pattern([
        "keep (on )?(going|working|at it|it up|pushing|doing it)( on it| with it)?",
        "(go|carry) on( with (it|this|that))?",
        "continue( with (it|this|that))?",
        "go ahead( and)?",
    ])
    /// But "don't stop the clock" is about the clock.
    private static let dontStop = pattern([
        "dont (you )?(stop|give up)( now| here| yet)?( (until|till) (youre|its) (done|finished|over|ready))?",
    ])
    private static let finish = pattern([
        "do it",
        "do (your|the) (job|work|thing)",
        "get (it|this|that|the (job|work|thing)) (done|over with|finished|going)",
        "get (going|moving|to work)",
        "get on with (it|this|that|your work|the work|the job)",
        "get (it|this|that|the (job|work|thing)) over with",
        "(finish|finishing|complete|wrap)( (it|this|that))?( up| off)?( (the|your) (job|work|task|rest|whole thing))?",
    ])
    /// Where something is to be finished, that is how soon. "Do it in ten minutes" can mean later.
    private static let inTime = pattern([
        "(within|in under|in less than|under) (like |about )?{N} (more )?{S}",
    ])
    private static let left = pattern([
        "(theres |there are |you have |only |just |still )*({N}|a couple)( of them| more)?( [a-z]+)? (left|remaining|to go|missing)( to go| now)?",
        "(youre |its )?(almost|nearly|half ?way|so close|close)( there| done| finished| ready| over| through)",
    ])
    private static let time = pattern([
        "(for |since |like |about |just )*{N} (more )?{S}( now| already)?",
        "(for )?(forever|ages|years|hours|all (day|night)|the whole (day|time))",
    ])
    private static let beside = pattern([
        "oh my god|for gods sake|for (fucks|fuck|christs) sake|what the (hell|heck|fuck)|right now|at once|as (fast|quick|quickly|soon) as (you can|possible)",
        "damn|dammit|omg|asap|immediately|on it|by now|wake up|lazy",
        "you (have )?got this|you can do (it|this)|(are )?you (kidding|serious)( me)?|are you kidding me",
        "relax|christ|yep|yup|mhm|for everything|over there|and (act|work)|(way |much )?too long|what you (have )?started",
        // Why it has to be soon.
        "im (so |really |very |getting |already )*(late|tired|bored|hungry|getting old here|impatient|annoyed|dying here|losing patience)",
        "i (need to|have to|must|got to|have got to) (go|leave|run|sleep)( soon| now)?( in {N} {S})?",
    ])
    /// "Can you tell me how long". But "wait, what are you doing?" is a stop.
    private static let asks = Pattern(
        "^ ((hey|so|but|okay|please|and|now|just|eyeline) )*((can|could|will|would) you )?((please|just) )*((tell|let) me (know )?)?")
    private static let asksHowLong = pattern([
        "(for )?how (much )?(long|longer|more time|time)( (more|will|does|do|is|are|did|would|itll|usually|normally|exactly|about|it|this|that|you|we|i|going to|have to|need to|still|even|really|need|needs|think|thinking))* (more|you|take|takes|taking|wait|think|thinking|need)( (you|this|that|it|to|now))*( (for|until) (it|this|that|youre done|its done))?",
        "(for )?how (much )?(long|longer|more time)( (more|now|still|exactly))*( until (youre|its) done)?",
        "how many (more )?(minutes|seconds|hours)( (more|will|do|does|it|you|this|that|need|still|take))*",
        "how long( more| you need)?",
        "do you need (much |any |a lot of |some )*(more|much|longer)( more)?( time)?",
        "(will|does|is|would|are) (it|this|that|you) (still )?(going to )?(be |take |need )(you |much |very |so |too |that |still )*(long|longer|a while|forever|ages)",
        "when (will|are|do|would) (you|it|this|that) (going to )?(be |get )?(done|finished|ready|finish)( with (it|this|that))?",
        "when is (it|this|that) (done|finished)",
    ])
    private static let asksWhat = pattern([
        "(what|whats) (the (hell|heck|fuck) |on earth |exactly )?(are |is )?(you |youre |eyeline )(actually |even |still |just )*(doing|up to|working on)( right now| now| over there| there| here| at the moment| all (this|the) time)?",
        "(what|whats) (the (hell|heck|fuck) )?(is )?(going on|happening)( there| here| now| right now| over there)*",
        "whats (the|your) (status|progress|hold ?up|delay)",
    ])
    private static let asksWhether = pattern([
        "(are )?(you|we) (still |even |actually |really |just |already )*(working|working on (it|this|that)|at it|on it|doing (it|something|anything)|there|alive|awake|asleep|sleeping|frozen|stuck|dead|busy|thinking|listening to me|listening|loading|okay|ok|alright|with me|broken|(almost |nearly )?(done|finished|ready|there|through))( or (something|what|not|sleeping|thinking))?( yet| now| already)?( with (it|this|that))?",
        "youre (still )?(stuck|frozen|sleeping|asleep)( or (something|what))?",
        "did you (get stuck|freeze|crash|die|fall asleep|hang|hear me|(already )?finish|(even |already )*start|(even |already )*begin)( it| this| that| or something)?( yet| already)?",
        "did you (hear|get|understand|catch) (me|that|it)",
        "(finished|ready) yet",
        "will (it|this|that|you) be (done|finished|ready)( soon| today| now)?",
        "have you (already |even )*(finished|started|done it)( it| this| that)?( yet| already)?",
        "is (it|this|that|everything) (still |even |all |almost |nearly )*(done|finished|ready|working|stuck)( or (something|what|not))?( yet| now| already)?",
        "(still working|done yet|almost done|nearly done|almost finished|almost ready)( on it)?",
        "how (is|are) (it|this|that|everything|things) (going|coming along|coming|looking)( over there| there| so far)?",
        "how are (we|you) (doing|coming along|getting on)( with (it|this|that))?( so far| there)?",
        "why (are|arent) you (not )?doing (anything|nothing)",
        "why (are you|arent you) (not )?moving",
        "(is )?everything (ok|okay|alright|fine|good)( there)?",
        "(status|progress)( report| update)?",
        "how far (are you|along (are you|is it))( now| already| with (it|this|that))*",
        "how far (have you|did you) (come|got|gotten|get)",
        "where are (we|you) at( now| with (it|this|that))?",
        "(is there )?any (progress|news|updates?|luck)( yet)?",
        "(is )?(anything|something) (even )?happening( at all| yet)?",
        "((why is|i see|theres|there) )?nothing( is|s)? happening( here| there| at all)?",
        "(can|do|did) you (even |still )?hear me",
        "(is )?(anybody|anyone|somebody) (there|here|home)",
    ])
    /// Whether that is ready which they have ordered: "Is the letter done?"
    private static let ready = pattern([
        "(is|are) (?<what>((the|my|your|all) )+[a-z]+) (done|finished|ready|complete)( yet| now| already)?",
        // Not "how is the weather looking?"
        "how (is|are) (?<its>((the|my|your) )+[a-z]+) coming( along)?( so far)?",
    ])
}

/// Swift's own `Regex` takes a hundred times as long with so many choices.
private struct Pattern: @unchecked Sendable {
    private let regex: NSRegularExpression

    init(_ pattern: String) { regex = try! NSRegularExpression(pattern: pattern) }

    func isFound(in text: String) -> Bool { regex.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)) != nil }

    /// `keeping`: the parts of what was found that stay before `with`.
    func replace(in text: String, with: String, keeping names: [String] = []) -> String { replace(in: text, keeping: names) { _ in with } }

    func replace(in text: String, keeping names: [String] = [], with: (String) -> String) -> String {
        var result = "", end = text.startIndex
        for found in regex.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
            guard let range = Range(found.range, in: text) else { continue }
            let kept = names.compactMap { Range(found.range(withName: $0), in: text) }.map { " " + text[$0] }
            result += text[end..<range.lowerBound] + kept.joined() + with(String(text[range]))
            end = range.upperBound
        }
        return result + text[end...]
    }
}
