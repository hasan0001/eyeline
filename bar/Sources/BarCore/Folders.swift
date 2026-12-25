import CoreServices
import Foundation

public struct Folder: Sendable, Equatable {
    public var path: String
    public var used: Date?

    public init(path: String, used: Date? = nil) {
        self.path = path
        self.used = used
    }

    var name: String { (path as NSString).lastPathComponent }
    var depth: Int { path.count { $0 == "/" } }
}

/// Finds a folder by what somebody calls it, through Spotlight's index.
enum Folders {
    /// The likeliest first: the exact name, then what was used last, then what lies highest. Those that fit less well are left out.
    static func ranked(_ all: [Folder], for name: String) -> [Folder] {
        let said = Likeness.plain(name)
        let fits = all.filter { !isInside($0.path) }.compactMap { folder -> (folder: Folder, rank: Int)? in
            let its = Likeness.plain(folder.name)
            if Likeness.isSame(said, its) { return (folder, 0) }
            if Likeness.soundsSame(said, its) { return (folder, 1) }
            // "Invoices 2026" for "invoices", but nothing that merely has the word in it.
            return Set(said).isSubset(of: its) && its.count <= said.count + 1 ? (folder, 2) : nil
        }
        guard let best = fits.map(\.rank).min() else { return [] }
        return fits.filter { $0.rank == best }.map(\.folder).sorted {
            ($0.used ?? .distantPast, $1.depth) > ($1.used ?? .distantPast, $0.depth)
        }
    }

    /// The parts of apps, caches and code that nobody means when they speak of a folder.
    private static func isInside(_ path: String) -> Bool {
        let path = path.replacing("/Library/CloudStorage/", with: "/").replacing("/Library/Mobile Documents/", with: "/")
        return ["/Library/", "/node_modules/", ".app/", "/.", "/Temp/", "/tmp/", "/CacheClip/", "/System/", "/private/", "/usr/", "/target/"].contains { path.contains($0) }
    }

    static func find(_ name: String) async -> [Folder] {
        let said = Likeness.plain(name)
        guard !said.isEmpty else { return [] }
        let home = FileManager.default.homeDirectoryForCurrentUser
        if let usual = usual[said.joined()] { return [Folder(path: usual == "" ? home.path : home.appending(path: usual).path)] }
        return await Task.detached(priority: .userInitiated) {
            // Heard wrong, perhaps: "carla" for "Karla".
            ranked(search(said.map(spellings)), for: name)
        }.value
    }

    private static let usual = [
        "downloads": "Downloads", "download": "Downloads", "desktop": "Desktop", "documents": "Documents", "home": "",
        "pictures": "Pictures", "movies": "Movies", "music": "Music",
    ]

    /// The word, and how it could be written instead.
    private static func spellings(_ word: String) -> [String] {
        let same = [("c", "k"), ("k", "c"), ("ck", "k"), ("y", "i"), ("i", "y"), ("s", "z"), ("z", "s"), ("ph", "f"), ("f", "ph"), ("x", "ks")]
        return [word] + same.filter { word.contains($0.0) }.map { word.replacing($0.0, with: $0.1) }
    }

    private static func search(_ words: [[String]]) -> [Folder] {
        // Only letters and numbers are left in the words, so nothing in them can change the question.
        let names = words.map { "(" + $0.map { "kMDItemFSName == \"*\($0)*\"cd" }.joined(separator: " || ") + ")" }
        let question = "kMDItemContentType == \"public.folder\" && " + names.joined(separator: " && ")
        guard let query = MDQueryCreate(nil, question as CFString, nil, nil) else { return [] }
        MDQuerySetMaxCount(query, 1000)
        guard MDQueryExecute(query, CFOptionFlags(kMDQuerySynchronous.rawValue)) else { return [] }
        return (0..<MDQueryGetResultCount(query)).compactMap { index in
            guard let item = MDQueryGetResultAtIndex(query, index) else { return nil }
            let file = Unmanaged<MDItem>.fromOpaque(item).takeUnretainedValue()
            guard let path = MDItemCopyAttribute(file, kMDItemPath) as? String else { return nil }
            return Folder(path: path, used: MDItemCopyAttribute(file, kMDItemLastUsedDate) as? Date)
        }
    }
}
