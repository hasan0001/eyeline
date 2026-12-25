import Foundation

/// Where the AIs' programs are. An app that the Finder starts does not know the places of the person's shell. `find.rs` in
/// `app/mind` looks in the same ones, so that whatever is offered as being on this Mac can also be started from here.
enum Places {
    static func find(_ name: String) -> URL? {
        folders.lazy.map { $0.appending(path: name) }.first { FileManager.default.isExecutableFile(atPath: $0.path) }
    }

    /// The likeliest first.
    static var folders: [URL] {
        let home = URL.homeDirectory
        let own = [
            ".claude/local", ".opencode/bin", ".bun/bin", ".npm-global/bin", ".volta/bin", ".local/share/pnpm",
            ".local/share/mise/shims", ".asdf/shims", "Library/pnpm",
        ]
        return [home.appending(path: ".local/bin"), URL(filePath: "/opt/homebrew/bin"), URL(filePath: "/usr/local/bin")]
            + own.map { home.appending(path: $0) } + versions(in: home.appending(path: ".nvm/versions/node"))
            // The ChatGPT app brings its own Codex.
            + [URL(filePath: "/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin")]
    }

    /// The folders for programs of each version of node, the newest first.
    private static func versions(in folder: URL) -> [URL] {
        let all = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return all.filter { $0.hasPrefix("v") }.sorted { $0.compare($1, options: .numeric) == .orderedDescending }
            .map { folder.appending(path: $0 + "/bin") }
    }
}
