import BarCore
import Foundation

/// Watches something slow for an AI whose program cannot let a tool go on in the background. The AI calls `tell_me_when`,
/// which Eyeline's connector only writes down. This starts a connector of its own that watches, and brings what it says.
@MainActor final class Watches {
    /// What came of one of them, as the AI is told, or that the list has changed.
    var onReady: ((String) -> Void)?
    var onChange: (() -> Void)?
    /// Where the connector writes down what the AI wants to be told.
    let folder: URL
    private(set) var works: [Work] = []
    private let eyeline: URL
    private var children: [String: Child] = [:]
    private var count = 0

    init(eyeline: URL, folder: URL) { (self.eyeline, self.folder) = (eyeline, folder) }

    /// Begins what has been written down since the last time.
    func collect() {
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        for file in files where file.pathExtension == "json" {
            let text = try? Data(contentsOf: file)
            guard (try? FileManager.default.removeItem(at: file)) != nil,
                let wanted = text.flatMap({ try? JSONSerialization.jsonObject(with: $0) }) as? [String: Any]
            else { continue }
            begin(wanted)
        }
    }

    private func begin(_ wanted: [String: Any]) {
        count += 1
        let id = "watch-\(count)"
        let environment = ProcessInfo.processInfo.environment.merging(["EYELINE_WAITS": "1"]) { $1 }
        let call: [String: Any] = [
            "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": "tell_me_when", "arguments": wanted],
        ]
        guard let line = try? JSONSerialization.data(withJSONObject: call),
            let child = try? Child(
                eyeline, arguments: ["mcp"], environment: environment, folder: .temporaryDirectory,
                onLine: { [weak self] in self?.hear(id, $0) }, onEnd: { [weak self] in self?.end(id) })
        else { return }
        child.write(line)
        children[id] = child
        works.append(Work(id: id, name: Work.watch(wanted)))
        onChange?()
    }

    private func hear(_ id: String, _ line: Data) {
        guard let name = works.first(where: { $0.id == id })?.name else { return }
        let said = (try? JSONSerialization.jsonObject(with: line) as? [String: Any])?["result"] as? [String: Any]
        let words = (said?["content"] as? [[String: Any]] ?? []).compactMap { $0["text"] as? String }.joined(separator: " ")
        end(id)
        onReady?("""
            (Eyeline says this, not the user. \(name): \(words) Finish what depends on it now, if anything does, and tell the \
            user in one sentence.)
            """)
    }

    /// One is over, or nobody wants it any more.
    func end(_ id: String) {
        guard let child = children.removeValue(forKey: id) else { return }
        child.stop()
        works.removeAll { $0.id == id }
        onChange?()
    }

    func clear() {
        children.values.forEach { $0.stop() }
        (children, works) = ([:], [])
        try? FileManager.default.removeItem(at: folder)
    }
}
