import AppKit

/// Words on the screen: what the AI says, or what the person says.
struct Caption: Equatable {
    var text: String
    var isPerson = false
}

/// Decides which words are shown, and when they go.
struct Captions: Equatable {
    typealias Instant = ContinuousClock.Instant

    /// How long words stay after they have been said.
    static let rest = Duration.seconds(2)

    private(set) var shown: Caption?
    /// When the next one comes, or this one goes.
    private(set) var changesAt: Instant?
    /// The answer in pieces of at most two lines, and how many of them have been shown.
    private var cards: [String] = []
    private var next = 0
    /// What is shown has been said, so that the next piece may take its place at any time.
    private var isSaid = true
    private var last = Moment()

    mutating func see(_ moment: Moment, at now: Instant) {
        let before = last
        last = moment
        if moment.reply != before.reply {
            if !moment.reply.hasPrefix(before.reply) { next = 0 }
            cards = Self.cards(moment.reply)
        }
        let voiceBegins = moment.mode == .speaking && before.mode != .speaking
        let voiceEnds = moment.mode != .speaking && before.mode == .speaking

        if voiceEnds {
            // The voice has said all that there is, however far this has come. Or it has been interrupted.
            if shown?.isPerson == false, let end = cards.last {
                show(Caption(text: end), until: now + Self.rest)
                isSaid = true
            }
            next = cards.count
        }
        if moment.heard != before.heard, !moment.heard.isEmpty {
            show(Caption(text: moment.heard, isPerson: true), until: now + Self.rest)
        } else if next < cards.count, shown == nil || (shown?.isPerson == true ? voiceBegins : isSaid) {
            advance(at: now)
        }
    }

    mutating func wake(at now: Instant) {
        guard let changesAt, now >= changesAt else { return }
        self.changesAt = nil
        if next < cards.count {
            advance(at: now)
        } else if shown?.isPerson == false, last.mode == .speaking {
            isSaid = true
        } else {
            shown = nil
        }
    }

    /// The person has stopped the answer.
    mutating func clear() {
        (shown, changesAt, next) = (nil, nil, cards.count)
    }

    private mutating func show(_ caption: Caption, until time: Instant) {
        (shown, changesAt) = (caption, time)
    }

    private mutating func advance(at now: Instant) {
        let card = cards[next]
        next += 1
        isSaid = false
        show(Caption(text: card), until: now + Self.time(card) + (last.mode == .speaking ? .zero : Self.rest))
    }

    /// About how long the voice needs for it. macOS's voices say 17 to 18 letters a second. Rather a little early than late.
    static func time(_ text: String) -> Duration { .seconds(Double(text.count) / 18) }

    // MARK: Pieces

    /// An answer that is still being written ends with its last whole sentence, as the voice does.
    static func cards(_ answer: String) -> [String] {
        let isWhole = answer.last?.isWhitespace ?? true
        let text = answer.filter { !"*`#".contains($0) }
        var sentences: [String] = []
        text.enumerateSubstrings(in: text.startIndex..., options: .bySentences) { sentence, _, _, _ in
            guard let sentence = sentence?.split(whereSeparator: \.isWhitespace).joined(separator: " "), !sentence.isEmpty else { return }
            // One word alone is gone before it has been read. It goes with the sentence after it.
            if let last = sentences.last, !last.contains(" ") {
                sentences[sentences.count - 1] = last + " " + sentence
            } else {
                sentences.append(sentence)
            }
        }
        if !isWhole, !sentences.isEmpty { sentences.removeLast() }
        return sentences.flatMap(split)
    }

    /// A long sentence ends a piece where one would take a breath.
    private static func split(_ sentence: String) -> [String] {
        guard !fits(sentence) else { return [sentence] }
        let words = sentence.split(separator: " ").map(String.init)
        guard var most = words.indices.last(where: { $0 > 0 && fits(words[..<$0].joined(separator: " ")) }) else {
            // One word of more than two lines, such as an address.
            let half = sentence.index(sentence.startIndex, offsetBy: sentence.count / 2)
            return [String(sentence[..<half]), String(sentence[half...])].flatMap(split)
        }
        // Not one word alone at the end.
        if words.count - most == 1, most > 2 { most -= 1 }
        let late = (most / 2 + 1)..<(most + 1)
        let breath = late.last { ",;:–".contains(words[$0 - 1].last!) }
            ?? late.last { $0 < words.count && joints.contains(words[$0].lowercased()) } ?? most
        return [words[..<breath].joined(separator: " ")] + split(words[breath...].joined(separator: " "))
    }

    private static let joints: Set = [
        "and", "or", "but", "because", "so", "if", "when", "while", "which", "that", "who", "where", "with", "for", "from", "to", "in", "on", "at",
    ]

    // MARK: Size

    /// Fonts never change, but AppKit does not say so to the compiler.
    nonisolated(unsafe) static let font = NSFont.systemFont(ofSize: 16, weight: .medium)
    private static let twoLines = height(of: "a\nb", font, .infinity) + 1

    private static func fits(_ text: String) -> Bool { height(of: text, font, Look.caption) < twoLines }

    /// As wide as needed. Of two lines, neither is much longer than the other.
    static func width(_ caption: Caption) -> CGFloat {
        func even(_ width: CGFloat) -> CGFloat { (width / 2).rounded(.up) * 2 }
        let whole = even(NSAttributedString(string: caption.text, attributes: [.font: font]).size().width + 1)
        if whole <= Look.caption || caption.isPerson { return min(whole, Look.caption) }
        var (short, enough) = ((whole / 2).rounded(), Look.caption)
        while enough - short > 4 {
            let middle = ((short + enough) / 2).rounded()
            if height(of: caption.text, font, middle) < twoLines { enough = middle } else { short = middle }
        }
        // An even width keeps the words on whole points when they are centred.
        return even(enough)
    }
}

func height(of text: String, _ font: NSFont, _ width: CGFloat) -> CGFloat {
    NSAttributedString(string: text, attributes: [.font: font])
        .boundingRect(with: CGSize(width: width, height: .greatestFiniteMagnitude), options: .usesLineFragmentOrigin)
        .height.rounded(.up)
}
