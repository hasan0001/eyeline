import Foundation

/// The apps on this Mac, and what people call them.
struct Apps {
    /// What people call an app, as plain words, and the app.
    private let names: [(said: [String], app: String)]

    enum Match: Equatable {
        /// This app, called with so many words. `goesOn` when more words could make it another one.
        case app(String, words: Int, goesOn: Bool)
        /// The beginning of a name: "Google".
        case begins
        case none
    }

    init(_ installed: [String]) {
        var names: [(said: [String], app: String)] = installed.map { (Likeness.plain($0), $0) }
        for (name, app) in names {
            for short in Self.shortNames(name) { names.append((short, app)) }
        }
        // A short name that means two apps means neither.
        let byName = Dictionary(grouping: names) { $0.said.joined() }
        self.names = names.filter { name in
            !name.said.isEmpty
                && (Likeness.plain(name.app) == name.said || Set(byName[name.said.joined()]!.map(\.app)).count == 1)
        }
    }

    /// The app that these words begin with.
    func match(_ said: [String]) -> Match {
        var best: (app: String, words: Int)?
        for count in (1...5).reversed() where count <= said.count && best == nil {
            let heard = Array(said.prefix(count))
            let same = names.filter { Likeness.isSame(heard, $0.said) }
            let found = same.isEmpty ? names.filter { Likeness.soundsSame(heard, $0.said) } : same
            if let app = found.first?.app, Set(found.map(\.app)).count == 1 { best = (app, count) }
        }
        func goesOn(_ heard: [String]) -> Bool {
            names.contains { $0.said.count > heard.count && Array($0.said.prefix(heard.count)) == heard && $0.app != best?.app }
        }
        if let best {
            return .app(best.app, words: best.words, goesOn: best.words == said.count && goesOn(said))
        }
        return !said.isEmpty && said.count < 4 && goesOn(said) ? .begins : .none
    }

    /// The app whose name these words begin with, just as it is written, and how many words that is.
    func named(_ said: [String]) -> (app: String, words: Int)? {
        for count in (1...5).reversed() where count <= said.count {
            let same = Set(names.filter { Likeness.isSame(Array(said.prefix(count)), $0.said) }.map(\.app))
            if same.count == 1 { return (same.first!, count) }
        }
        return nil
    }

    private static let makers: Set = ["adobe", "google", "microsoft", "davinci", "apple", "blackmagic"]
    private static let nicknames = [
        "visual studio code": ["vs code", "vscode"], "system settings": ["settings", "system preferences"], "zoom us": ["zoom"],
        "adobe premiere pro": ["premiere"], "google chrome": ["chrome"], "iterm": ["iterm 2"], "whatsapp": ["whats app"],
    ]

    /// "Adobe After Effects 2026" is After Effects, "DaVinci Resolve" is Resolve.
    private static func shortNames(_ name: [String]) -> [[String]] {
        var short = name
        while let last = short.last, short.count > 1, last.allSatisfy(\.isNumber) || last == "cc" { short.removeLast() }
        var all = short == name ? [] : [short]
        if let maker = short.first, short.count > 1, makers.contains(maker) { all.append(Array(short.dropFirst())) }
        return all + (nicknames[short.joined(separator: " ")] ?? []).map { $0.split(separator: " ").map(String.init) }
    }

    /// Looks into the usual folders, and one folder deeper: some apps come in a folder of their own.
    static func installed() -> [String] {
        let places = [
            "/Applications", "/System/Applications", "/System/Applications/Utilities", "/System/Library/CoreServices/Applications",
            NSHomeDirectory() + "/Applications",
        ]
        let files = FileManager.default
        var names: Set<String> = ["Finder"]
        for place in places {
            for file in (try? files.contentsOfDirectory(atPath: place)) ?? [] where !file.hasPrefix(".") {
                if file.hasSuffix(".app") {
                    names.insert(String(file.dropLast(4)))
                } else if !file.contains(".") {
                    for inner in (try? files.contentsOfDirectory(atPath: "\(place)/\(file)")) ?? [] where inner.hasSuffix(".app") {
                        names.insert(String(inner.dropLast(4)))
                    }
                }
            }
        }
        return names.filter { !$0.lowercased().contains("uninstall") }.sorted()
    }
}
