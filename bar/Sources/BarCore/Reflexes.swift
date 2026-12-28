import Foundation

/// Something simple that needs no AI.
struct Reflex: Equatable {
    var deed: Deed
    /// "Opening Notes", for the bar.
    var doing: String
    /// "opened Notes", for the AI.
    var done: String
    /// It is repeated until the person says something.
    var goesOn = false
    /// Said aloud, when the person could not know which one it took.
    var says: String?
}

/// How far the sentence has come.
enum Moment: Int, Comparable {
    case speaking, breath, pause, over
    static func < (a: Self, b: Self) -> Bool { a.rawValue < b.rawValue }
}

/// Finds simple commands at the beginning of what somebody says, while they say it. It is certain or it leaves the words
/// to the AI: nothing here guesses.
struct Reflexes {
    var apps: Apps
    /// What can be clicked, when somebody has looked.
    var things: Things?
    /// The folders found for a name, when somebody has searched.
    var folders: [String: [Folder]] = [:]
    /// What their eyes rest on, when a camera follows them.
    var lookedAt: Thing?
    /// How far it scrolled last, for "keep going".
    var lastScroll = 0
    /// Something was done a moment ago, by the bar or by the AI. "Undo that" can mean that, and only the AI knows how.
    var hasActed = false

    struct Step: Equatable {
        var reflex: Reflex
        /// How many words of the sentence it ends after.
        var end: Int
    }

    enum Rest: Equatable {
        /// Every word has been used.
        case nothing
        /// It can still become a command.
        case more
        case needsThings
        case needsFolder(String)
        /// Nobody here knows it. Perhaps the engine does.
        case needsOrder
        case ai
    }

    struct Reading: Equatable {
        var steps: [Step] = []
        var rest: Rest
    }

    /// One command, or why there is none.
    private enum Found {
        /// Ends before the word `end`. When nothing follows, it can run from `moment` on.
        case one(Reflex, end: Int, from: Moment)
        case not(Rest)
    }

    private struct Word {
        var plain: String
        var raw: String
        /// "Wi-Fi" is two words here, and this is the first of them.
        var begins: Bool
        /// A comma or a full stop comes after it.
        var ends: Bool
    }

    /// It begins with "and" or "then".
    static func goesOn(_ text: String) -> Bool { split(text).first.map { links.contains($0.plain) } ?? false }

    /// `start`: the words before it have been dealt with, and `last` was the last thing done for them.
    func read(_ text: String, _ moment: Moment, from start: Int = 0, after last: Deed? = nil) -> Reading {
        let words = Self.split(text)
        var reading = Reading(rest: .nothing), at = start
        while start > 0, at < words.count, Self.tails.contains(words[at].plain) { at += 1 }
        while true {
            at = skipLeadIn(words, at)
            guard at < words.count else {
                if start == 0, reading.steps.isEmpty {
                    reading.rest = .ai
                } else if moment < .over, let last = words.last, Self.links.contains(last.plain) {
                    reading.rest = .more
                }
                return reading
            }
            var found = command(words, at, moment)
            // "Open Notes and Mail." But "and mail it to Tom" is not over yet.
            if case .not(.ai) = found, case .openApp? = reading.steps.last?.reflex.deed ?? last,
                case .one(let reflex, let end, _) = app(words, at, moment, isBare: true)
            { found = .one(reflex, end: end, from: .over) }
            switch found {
            case .not(let rest):
                reading.rest = rest == .more && moment == .over ? .ai : rest
                return reading
            case .one(let reflex, var end, let from):
                while end < words.count, Self.tails.contains(words[end].plain), !words[end - 1].ends { end += 1 }
                if end == words.count {
                    guard moment >= from else {
                        reading.rest = .more
                        return reading
                    }
                } else if !isSettled(words, end, moment, from) {
                    // One more word may show where it ends, but not after "Scroll down to".
                    let canWait = Self.links.contains(words[end].plain) && end + 2 >= words.count
                    reading.rest = canWait && moment < .over ? .more : .ai
                    return reading
                }
                reading.steps.append(Step(reflex: reflex, end: end))
                at = end
            }
        }
    }

    /// The apps that they call by their names, just as these are written.
    func appsNamed(in text: String) -> [String] {
        let words = Self.split(text), said = words.map(\.plain), start = skipLeadIn(words, 0)
        var found: [String] = [], at = 0
        while at < words.count {
            guard let (app, count) = apps.named(Array(said[at...])) else {
                at += 1
                continue
            }
            // "In Notes" and "Notes, add milk", but not "my notes".
            let isCalled = at == start && at + count < words.count && words[at + count - 1].ends
            if count > 1 || !Self.everyday.contains(said[at]) || isCalled || (at > 0 && Self.beforeNames.contains(said[at - 1])) { found.append(app) }
            at += count
        }
        return found
    }

    /// The command before the word `end` is complete: something new begins there.
    private func isSettled(_ words: [Word], _ end: Int, _ moment: Moment, _ from: Moment) -> Bool {
        let isLink = Self.links.contains(words[end].plain)
        guard isLink || words[end - 1].ends else { return false }
        var next = end
        while next < words.count, Self.links.contains(words[next].plain) { next += 1 }
        // The newest word can still change as long as somebody speaks.
        guard (next < words.count), moment > .speaking || (next + 1 < words.count) || (end + 1 < words.count) else { return false }
        if Self.turns.contains(words[next].plain) { return false }
        // "Go back and forth" is no command, "go back and open Notes" is.
        return from < .pause || Self.verbs.contains(words[next].plain)
    }

    // MARK: Single commands

    private func command(_ words: [Word], _ at: Int, _ moment: Moment) -> Found {
        let said = words[at...].map(\.plain)
        if let key = shortcut(said) {
            return .one(key.reflex, end: at + key.words, from: key.from)
        }
        if Self.shortcuts.contains(where: { $0.phrase.count > said.count && $0.phrase.starts(with: said) }), moment < .over {
            // "Next", "zoom": what it is comes with the next word.
            if !["go", "switch", "open", "select"].contains(said[0]) { return .not(.more) }
        }
        switch said[0] {
        case "scroll", "keep", "page": return scroll(said, at)
        case "type": return type(words, at, moment)
        case "send": return send(said, at)
        case let verb where verb.hasPrefix("click") || Self.presses.contains(verb): return click(words, at, moment)
        default: break
        }
        if said.starts(with: ["go", "to", "the", "top"]) || said.starts(with: ["go", "to", "the", "bottom"]) { return scroll(said, at) }
        guard let verb = Self.opens.first(where: { said.starts(with: $0) }) else {
            return .not(Self.opens.contains { $0.count > said.count && $0.starts(with: said) } ? .more : .ai)
        }
        guard said.count > verb.count else { return .not(.more) }
        return open(words, at + verb.count, moment, verb[0])
    }

    private func scroll(_ said: [String], _ at: Int) -> Found {
        var next = 1
        func has(_ phrase: String...) -> Bool {
            guard said[next...].starts(with: phrase) else { return false }
            next += phrase.count
            return true
        }
        func step(_ amount: Int, _ doing: String, _ done: String, goesOn: Bool = false) -> Found {
            _ = has("the", "page") || has("on", "the", "page") || has("of", "the", "page") || has("of", "this", "page")
            return .one(Reflex(deed: .scroll(amount), doing: doing, done: done, goesOn: goesOn), end: at + next, from: .breath)
        }
        if said[0] == "keep" {
            guard said.count > 1 else { return .not(.more) }
            let isScroll = has("scrolling")
            guard isScroll || (has("going") && lastScroll != 0) else { return .not(.ai) }
            let down = has("down") || (!has("up") && lastScroll >= 0)
            return step(down ? 5 : -5, down ? "Scrolling down" : "Scrolling up", down ? "kept scrolling down" : "kept scrolling up", goesOn: true)
        }
        if said[0] == "go" { next = 1 } else { _ = has("back") || has("all", "the", "way") }
        guard next < said.count else { return .not(.more) }
        let down = has("down") || has("town"), up = !down && has("up")
        _ = has("all", "the", "way")
        for (place, amount) in [("top", -1000), ("bottom", 1000), ("beginning", -1000), ("end", 1000)] {
            if has("to", "the", place) || has("to", "the", "very", place) {
                return step(amount, "Going to the \(place)", "scrolled to the \(place)")
            }
        }
        guard down || up else { return .not(said.count < 5 && "to the top".hasPrefix(said[next...].joined(separator: " ")) ? .more : .ai) }
        var amount = 10
        if has("a", "little", "bit") || has("a", "little") || has("a", "bit") || has("a", "tiny", "bit") || has("slightly") { amount = 3 }
        if has("a", "lot") { amount = 30 }
        if has("more") || has("some", "more") || has("further") || has("again") {}
        let way = down ? "down" : "up"
        return step(down ? amount : -amount, "Scrolling \(way)", "scrolled \(way)")
    }

    private func open(_ words: [Word], _ at: Int, _ moment: Moment, _ verb: String) -> Found {
        // The name ends where something new begins.
        let said = words[at...].map(\.plain)
        let clause = Array(said.prefix { !Self.links.contains($0) })
        if let end = clause.firstIndex(where: { ["folder", "directory"].contains($0) }) {
            var name = Array(clause[..<end]).drop(while: Self.articles.contains), after = end + 1
            if name.isEmpty {
                guard ["called", "named"].contains(clause.dropFirst(end + 1).first) else {
                    return .not(clause.count == end + 1 ? .more : .ai)
                }
                name = clause[(end + 2)...]
                after = clause.count
            }
            return folder(name.joined(separator: " "), end: at + after)
        }
        let isArticle = Self.articles.contains(said[0])
        let name = Array(clause.drop(while: Self.articles.contains))
        if name.count == 1, ["downloads", "desktop", "documents"].contains(name[0]), clause.count == name.count || said[0] == "my" {
            return folder(name[0], end: at + clause.count)
        }
        // "Tab" is often written as "time". Which tab it is has to be right anyway.
        if let end = clause.firstIndex(where: { ["tab", "tap", "time"].contains($0) }), end > 0, clause[end] == "tab" || end == clause.count - 1 {
            return tab(Array(clause[..<end].drop(while: Self.articles.contains)), end: at + end + 1)
        }
        let found = app(words, at, moment, isBare: !isArticle)
        if case .one(let reflex, _, _) = found, ["go", "jump", "take"].contains(verb) {
            // "Go to messages" can be a place in the app in front.
            guard let things else { return .not(.needsThings) }
            if case .openApp(let app) = reflex.deed, things.elements.contains(where: { Likeness.plain($0.label) == Likeness.plain(app) }) {
                return .not(.ai)
            }
        }
        guard case .not(.ai) = found, !isArticle, (1...3).contains(clause.count) else { return found }
        guard moment > .speaking else { return .not(.more) }
        guard let things else { return .not(.needsThings) }
        // "Open the second mail" is for the AI. A tab, a link or a button with just this name is not.
        let roles: Set = verb == "open" ? ["tab", "link", "button", "menu", "menuitem"] : ["tab"]
        return name.isEmpty ? .not(.ai) : thing(name, in: things, roles: roles, end: at + clause.count, whole: true)
    }

    private func app(_ words: [Word], _ at: Int, _ moment: Moment, isBare: Bool) -> Found {
        let start = at + words[at...].prefix { Self.articles.contains($0.plain) }.count
        guard start < words.count else { return .not(.more) }
        switch apps.match(words[start...].map(\.plain)) {
        case .none: return .not(.ai)
        case .begins: return .not(moment < .over ? .more : .ai)
        case .app(let app, let count, let goesOn):
            var end = start + count
            let isCalledApp = end < words.count && ["app", "application"].contains(words[end].plain)
            // "Open the calendar" can be one on the screen.
            guard isBare || isCalledApp else { return .not(end == words.count && moment < .over ? .more : .ai) }
            if isCalledApp { end += 1 }
            let reflex = Reflex(deed: .openApp(app), doing: "Opening \(app)", done: "opened the app \(app)")
            return .one(reflex, end: end, from: goesOn && !isCalledApp ? .over : .breath)
        }
    }

    private func folder(_ name: String, end: Int) -> Found {
        guard !name.isEmpty else { return .not(.more) }
        guard let found = folders[name] else { return .not(.needsFolder(name)) }
        guard let first = found.first else { return .not(.ai) }
        let said = Likeness.plain(name), its = Likeness.plain(first.name)
        // Several that only contain the name: somebody has to choose.
        let isExact = Likeness.isSame(said, its) || Likeness.soundsSame(said, its) || found.count == 1
        guard isExact else { return .not(.ai) }
        let above = ((first.path as NSString).deletingLastPathComponent as NSString).lastPathComponent
        let reflex = Reflex(
            deed: .openFolder(first.path), doing: "Opening \(first.name)", done: "opened the folder \(first.path)",
            says: found.count > 1 ? "I opened the \(first.name) folder in \(above)." : nil)
        return .one(reflex, end: end, from: .breath)
    }

    private func tab(_ name: [String], end: Int) -> Found {
        guard !name.isEmpty, name.allSatisfy({ !Self.vague.contains($0) }) else { return .not(.ai) }
        guard let things else { return .not(.needsThings) }
        let tabs = things.elements.filter { $0.role == "tab" && $0.enabled }
        let exact = tabs.filter { Likeness.isSame(name, Likeness.plain($0.label)) }
        let sounds = tabs.filter { Likeness.soundsSame(name, Likeness.plain($0.label)) }
        // The title of a page says more than anybody does: "Message Board | Dashboard".
        let partly = tabs.filter { Set(name).isSubset(of: Likeness.plain($0.label)) }
        guard let these = [exact, sounds, partly].first(where: { !$0.isEmpty }), these.count == 1 else { return .not(.ai) }
        return .one(Self.click(these[0]), end: end, from: .breath)
    }

    private func click(_ words: [Word], _ at: Int, _ moment: Moment) -> Found {
        var said = words[at...].map(\.plain), start = at + 1
        if said[0] != "click", said[0].hasPrefix("click") {
            // Heard as one word: "ClickInbox".
            guard !["clicked", "clicks", "clicking", "clicker"].contains(said[0]) else { return .not(.ai) }
            said = [String(said[0].dropFirst(5))] + said.dropFirst()
            start = at
        } else {
            said.removeFirst()
            if said.first == "on" { (said, start) = (Array(said.dropFirst()), start + 1) }
        }
        let articles = said.prefix { Self.articles.contains($0) }.count
        (said, start) = (Array(said.dropFirst(articles)), start + articles)
        // "Click", and they look at it. "Click this" is as clear, when nothing else follows.
        if let lookedAt, articles == 0 {
            let what = said.prefix { Self.pointing.contains($0) }.count
            if said.dropFirst(what).allSatisfy(Self.tails.contains) {
                // A webcam can be a button beside it, and this one would be hard to take back.
                guard !Risky.isRisky(lookedAt.label), !Risky.sends(lookedAt.label) else { return .not(.ai) }
                return .one(Self.click(lookedAt), end: start + said.count, from: what == 0 ? .pause : .breath)
            }
        }
        guard let things else { return .not(.needsThings) }
        guard !said.isEmpty else { return .not(.more) }
        guard !Self.vague.contains(said[0]) else { return .not(.ai) }
        // The longest name counts, since a name can have an "and" in it.
        for count in stride(from: min(said.count, 8), to: 0, by: -1) {
            let isAll = said.dropFirst(count).allSatisfy(Self.tails.contains)
            let found = thing(
                Array(said.prefix(count)), in: things, roles: nil, end: start + count, whole: said.count == count, isOrder: isAll)
            guard case .not(.ai) = found else { return found }
        }
        return .not(.ai)
    }

    /// "Send it", "send the message please", and nothing else.
    private static func sendsIt(_ said: [String]) -> Bool {
        let what = said.dropFirst().filter { !tails.contains($0) }
        return said.first == "send"
            && [[], ["it"], ["this"], ["that"], ["the", "message"], ["my", "message"], ["this", "message"]].contains(Array(what))
    }

    /// "Send it", when there is something to send and one button for it.
    private func send(_ said: [String], _ at: Int) -> Found {
        guard Self.sendsIt(said) else { return .not(.ai) }
        guard let things else { return .not(.needsThings) }
        let buttons = things.elements.filter { $0.enabled && $0.role == "button" && Risky.sends($0.label) }
        guard buttons.count == 1, things.hasDraft else { return .not(.ai) }
        return .one(Self.click(buttons[0]), end: at + said.count, from: .over)
    }

    /// The one thing with this name. Not when there are two, or another one that sounds nearly like it. `isOrder`: the person
    /// says nothing else than that it is to be clicked.
    private func thing(
        _ name: [String], in things: Things, roles: Set<String>?, end: Int, whole: Bool, isOrder: Bool = false
    ) -> Found {
        var name = name, kind: String?
        if name.count > 1, let last = name.last, let known = Self.kinds[last] { (name, kind) = (name.dropLast(), known) }
        let labels = things.elements.filter { $0.enabled && !$0.label.isEmpty }.map { (thing: $0, said: Likeness.plain($0.label)) }
        var same = labels.filter { Likeness.isSame(name, $0.said) }.map(\.thing)
        if let kind, same.contains(where: { $0.role == kind }) { same.removeAll { $0.role != kind } }
        if let roles { same.removeAll { !roles.contains($0.role) } }
        guard let first = same.first else {
            let canGoOn = whole && labels.contains { $0.said.count > name.count && $0.said.starts(with: name) }
            return .not(canGoOn && roles == nil ? .more : .ai)
        }
        // A button and the text on it are one thing.
        let best = same.first { Self.pressed.contains($0.role) } ?? first
        guard same.allSatisfy({ Self.isInside($0, best) || Self.isInside(best, $0) }),
            !labels.contains(where: { Likeness.isNear(name, $0.said) })
        else { return .not(.ai) }
        let isRisky = Risky.isRisky(best.label) || Risky.isRisky(name.joined(separator: " "))
        if isRisky {
            guard isOrder, best.role == "button", Risky.mayBeOrdered(best.label), !Risky.sends(best.label) || things.hasDraft else { return .not(.ai) }
        }
        let goesOn = whole && kind == nil && labels.contains { $0.said.count > name.count && $0.said.starts(with: name) }
        return .one(Self.click(best), end: end, from: goesOn || isRisky ? .over : .breath)
    }

    private func type(_ words: [Word], _ at: Int, _ moment: Moment) -> Found {
        // Nobody knows before the end how long the text is.
        guard moment == .over else { return .not(things == nil && moment == .pause ? .needsThings : .more) }
        guard let things else { return .not(.needsThings) }
        var rest = Array(words[(at + 1)...])
        // "Type I am late and send it": the last words are the second command, which comes when the text is there.
        let isLink = { (i: Int) in Self.links.contains(rest[i].plain) }
        if let link = rest.indices.last(where: isLink), link > 0, Self.sendsIt(rest[(link + 1)...].map(\.plain)) {
            rest = Array(rest[..<link].reversed().drop { Self.links.contains($0.plain) }.reversed())
        }
        let plain = rest.map(\.plain)
        for (i, word) in plain.enumerated() where Self.links.contains(word) {
            // "... and press Enter" is a second command. Whether it is one, the AI knows better.
            let next = plain[(i + 1)...].first { !Self.links.contains($0) } ?? ""
            if Self.verbs.contains(next) || Risky.isRisky(next) { return .not(.ai) }
        }
        let places: Set = ["field", "box", "bar", "search", "document", "chat", "note", "cell", "line"]
        let tail = Set(plain.suffix(4))
        guard !plain.isEmpty, tail.isDisjoint(with: places) || tail.isDisjoint(with: ["in", "into", "to"]),
            let field = things.field,
            Set(Likeness.plain(field.label)).isDisjoint(with: Self.secrets)
        else { return .not(.ai) }
        var text = rest.enumerated().filter { $0 == 0 || $1.begins }.map(\.element.raw).joined(separator: " ")
        text = text.trimmingCharacters(in: ["\"", "“", "”"])
        // The recogniser ends every sentence with a full stop.
        if text.hasSuffix("."), !text.dropLast().contains(where: ".?!".contains) { text.removeLast() }
        return .one(Reflex(deed: .type(text), doing: "Typing", done: "typed “\(text)”"), end: at + 1 + rest.count, from: .over)
    }

    private func shortcut(_ said: [String]) -> (reflex: Reflex, words: Int, from: Moment)? {
        guard let it = Self.shortcuts.filter({ said.starts(with: $0.phrase) }).max(by: { $0.phrase.count < $1.phrase.count }) else { return nil }
        // And "next step" can be one of what the AI is doing.
        if hasActed, it.phrase.count > 1, it.phrase[0] == "undo" || it.phrase == ["next", "step"] { return nil }
        return (Reflex(deed: .key(it.key, it.held), doing: it.doing, done: it.done), it.phrase.count, it.from)
    }

    // MARK: Words

    private static func split(_ text: String) -> [Word] {
        text.split(whereSeparator: \.isWhitespace).flatMap { raw -> [Word] in
            let plain = Likeness.plain(String(raw)), ends = raw.last.map { ",.?!;:".contains($0) } ?? false
            return plain.enumerated().map { Word(plain: $1, raw: String(raw), begins: $0 == 0, ends: ends && $0 == plain.count - 1) }
        }
    }

    /// The words of a sentence as they are counted here.
    static func count(_ text: String) -> [String] { split(text).map(\.plain) }

    /// What stands after so many of its words, as it was said.
    static func left(_ text: String, after read: Int) -> String {
        var rest = text[...], before = 0
        while before < read, let start = rest.firstIndex(where: { !$0.isWhitespace }) {
            let end = rest[start...].firstIndex(where: \.isWhitespace) ?? rest.endIndex
            before += Likeness.plain(String(rest[start..<end])).count
            rest = rest[end...]
        }
        return rest.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// So many of its words, as they were said.
    static func first(_ count: Int, of text: String) -> String {
        let left = left(text, after: count)
        return String(text.dropLast(left.count)).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func skipLeadIn(_ words: [Word], _ start: Int) -> Int {
        var at = start
        while at < words.count {
            let said = words[at...].map(\.plain)
            guard let lead = Self.leadIns.first(where: { said.starts(with: $0) }) else { break }
            at += lead.count
        }
        return at
    }

    private static func isInside(_ a: Thing, _ b: Thing) -> Bool {
        abs(a.x - b.x) <= b.w / 2 && abs(a.y - b.y) <= b.h / 2
    }

    static func click(_ thing: Thing) -> Reflex {
        guard !thing.label.isEmpty else { return Reflex(deed: .click(thing), doing: "Clicking", done: "clicked a \(thing.role) without a name") }
        let name = thing.label.count > 40 ? thing.label.prefix(38) + "…" : thing.label[...]
        return Reflex(deed: .click(thing), doing: "Clicking \(name)", done: "clicked “\(name)”")
    }

    private static func phrases(_ list: String) -> [[String]] {
        list.split(separator: ",").map { $0.split(separator: " ").map(String.init) }.sorted { $0.count > $1.count }
    }

    static let leadIns = phrases("""
        okay,ok,hey,please,eyeline,claude,codex,now,just,um,uh,so,alright,well,yes,yeah,and,then,them,also,first,quickly,\
        can you,could you,would you,will you,i want you to,i need you to,i would like you to,id like you to,go ahead and,lets,you can
        """)
    private static let opens = phrases("""
        open,open up,launch,switch to,switch over to,switch 2,go to,jump to,bring up,pull up,take me to,start,go into,go over to
        """)
    private static let beforeNames: Set = ["in", "on", "to", "open", "from"]
    /// Names of apps that are said every day without them.
    private static let everyday: Set = [
        "notes", "mail", "messages", "calendar", "photos", "music", "books", "maps", "home", "news", "weather", "clock", "reminders", "contacts", "stocks",
        "tips", "phone", "tv", "podcasts", "games", "journal", "preview", "shortcuts", "numbers", "pages", "console", "chess", "dictionary", "calculator",
        "passwords", "settings", "zoom", "resolve", "motion", "things", "code", "cursor", "craft", "spark", "bear", "arc", "screenshot",
    ]
    /// After "click". "One" is heard as a number.
    private static let pointing: Set = ["this", "that", "it", "here", "there", "one", "1"]
    /// In any sentence. "It" and "there" mostly mean nothing that can be seen.
    static let shows: Set = ["this", "that", "these", "those", "here"]
    private static let presses: Set = ["press", "tap", "hit", "push", "hid"]
    static let links: Set = ["and", "then", "them", "also"]
    static let tails: Set = ["please", "now", "for", "me", "thanks", "thank", "you", "quickly", "okay", "again"]
    private static let articles: Set = ["the", "my", "a", "an", "our"]
    /// After these the sentence turns against what came before.
    private static let turns: Set = [
        "or", "but", "no", "not", "dont", "unless", "if", "instead", "wait", "actually", "sorry", "never", "only", "when", "once", "after", "until",
    ]
    private static let vague: Set = [
        "it", "this", "that", "here", "there", "something", "anything", "everything", "them", "these", "those", "first", "second", "third",
        "last", "next", "other", "2nd", "3rd", "1st", "button", "link", "another", "right", "left", "through", "around",
    ]
    static let verbs: Set = [
        "open", "launch", "switch", "go", "click", "press", "tap", "hit", "scroll", "type", "write", "copy", "paste", "undo", "redo", "select", "zoom",
        "play", "pause", "close", "send", "delete", "move", "search", "find", "tell", "show", "read", "make", "create", "add", "turn", "start", "stop",
        "submit", "post", "save", "new", "next", "previous", "reply", "answer", "look", "check", "say", "give", "put", "set", "use", "bring", "take",
        "enter",
    ]
    private static let kinds = [
        "button": "button", "link": "link", "tab": "tab", "field": "field", "checkbox": "checkbox", "menu": "menu", "icon": "button", "row": "row",
        "option": "radio",
    ]
    private static let pressed: Set = ["button", "link", "tab", "menuitem", "menu", "checkbox", "radio", "row", "field", "disclosure", "combobox"]
    static let secrets: Set = ["password", "passcode", "passwort", "pin", "code", "card", "cvc", "cvv", "secret", "iban", "ssn", "token"]

    /// What asks for something to be done in an app, so that the AI will want to know what can be used there.
    static func wantsHands(_ text: String) -> Bool { !doing.isDisjoint(with: Likeness.plain(text)) }
    /// What an order begins with. "Next" and "new" do not begin one often enough.
    static let orders = verbs.union(doing).subtracting(["next", "new", "previous", "like"])
    private static let doing = verbs.subtracting(["tell", "show", "read", "look", "say", "give", "check"]).union([
        "comment", "message", "fill", "choose", "pick", "tick", "uncheck", "rename", "drag", "upload", "attach", "download", "share", "change",
        "edit", "remove", "clear", "mark", "book", "sign", "enable", "disable", "expand", "accept", "approve", "decline", "export", "import",
    ])

    private struct Shortcut {
        var phrase: [String]
        var key: String
        var held: [String]
        var doing: String
        var done: String
        var from: Moment
    }

    private static let shortcuts: [Shortcut] = {
        func all(_ list: String, _ key: String, _ held: [String], _ doing: String, _ done: String, _ from: Moment) -> [Shortcut] {
            phrases(list).map { Shortcut(phrase: $0, key: key, held: held, doing: doing, done: done, from: from) }
        }
        return [
            all("new tab,open new tab,open a new tab,make a new tab", "t", ["meta"], "Opening a new tab", "opened a new tab", .breath),
            all("next tab,go to the next tab,go to next tab,switch to the next tab", "tab", ["ctrl"], "Next tab", "went to the next tab", .breath),
            all(
                "previous tab,go to the previous tab,go to previous tab,switch to the previous tab", "tab", ["ctrl", "shift"], "Previous tab",
                "went to the previous tab", .breath),
            // How the recogniser writes "tab" when some people say it. Alone, "next time" could be the beginning of anything.
            all("next time,next tap,next step", "tab", ["ctrl"], "Next tab", "went to the next tab", .over),
            all("go to the next time,go to the next tap", "tab", ["ctrl"], "Next tab", "went to the next tab", .pause),
            all("previous time,previous tap,go to the previous time,go to the previous tap", "tab", ["ctrl", "shift"], "Previous tab",
                "went to the previous tab", .over),
            all("new time,new tap,open a new time,open a new tap,open new time", "t", ["meta"], "Opening a new tab", "opened a new tab", .over),
            all("go for what,go for word,go foreword", "]", ["meta"], "Going forward", "went forward", .over),
            all("close tab,close this tab,close the tab,close that tab,close this tap,close the tap", "w", ["meta"], "Closing the tab", "closed the tab", .pause),
            // What follows can change these: "go back to the inbox", "copy the link", "play some music".
            all("go back,go back a page,go back one page", "[", ["meta"], "Going back", "went back", .pause),
            all("go forward,go forward a page,go forward one page", "]", ["meta"], "Going forward", "went forward", .pause),
            all("zoom in,zoom in a bit,zoom in a little", "=", ["meta"], "Zooming in", "zoomed in", .pause),
            all("zoom out,zoom out a bit,zoom out a little", "-", ["meta"], "Zooming out", "zoomed out", .pause),
            all("copy,copy that,copy this,copy it", "c", ["meta"], "Copying", "copied the selection", .pause),
            all("undo,undo that,undo it", "z", ["meta"], "Undoing", "pressed undo", .pause),
            all("select all,select everything", "a", ["meta"], "Selecting all", "selected all", .pause),
            all(
                "play,pause,play it,pause it,play the video,pause the video,pause the music,play the music,pause the song", "playpause", [],
                "Play or pause", "pressed play or pause", .pause),
        ].flatMap(\.self)
    }()
}
