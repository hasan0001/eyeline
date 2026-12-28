import BarCore
import Foundation
import Testing

@testable import Minds

/// Somebody speaks while an AI behind `eyeline-mind` works: the real talk, and a stand-in for that program.
@MainActor @Suite(.timeLimit(.minutes(1))) struct TalkTests {
    /// The new sentence has to be there before the hands may go on. Then the step that has waited is dropped and not done.
    @Test func itsHandsWaitAndHearTheNewSentenceFirst() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "talk-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let program = try standIn("eyeline-mind", in: folder, script: #"""
            cd "${0%/*}"
            while IFS= read -r line; do
            printf '%s\n' "$line" >> heard
            case "$line" in
            '"start"') echo '"ready"' ;;
            *shelf*) echo '{"doing":"Clicking"}' ;;
            esac
            done
            """#)
        let mind = ProgramMind(
            program: program, provider: "opencode", name: "OpenCode", model: "", eyeline: URL(filePath: "/usr/bin/true"),
            folder: folder.appending(path: "work"), memory: Memory(folder: folder.appending(path: "memory")))
        let ears = NoEars(), talk = Conversation(ears: ears, voice: NoVoice(), mind: mind, screen: NoScreen(), name: "OpenCode")
        talk.begin()
        defer { talk.quit() }
        /// "wait", "tell ...", and what else it is told.
        func heard() -> [String] {
            let lines = (try? String(contentsOf: folder.appending(path: "heard"), encoding: .utf8)) ?? ""
            return lines.split(separator: "\n").compactMap { line in
                let order = try? JSONSerialization.jsonObject(with: Data(line.utf8), options: .fragmentsAllowed)
                guard let tell = (order as? [String: Any])?["tell"] as? [String: String] else { return order as? String }
                return "tell \(tell["text"]?.split(separator: "\n").first ?? "")"
            }
        }
        func until(_ isSo: () -> Bool) async throws {
            for _ in 0..<500 where !isSo() { try await Task.sleep(for: .milliseconds(10)) }
            try #require(isSo(), "\(heard())")
        }

        try await until { talk.state.mode == .listening }
        ears.onHeard?(.said("Put all the books back on the shelf."))
        try await until { talk.state.doing == "Clicking" }
        ears.onHeard?(.words("Only the"))
        try await until { heard().last == "wait" }
        try await Task.sleep(for: .milliseconds(100))
        #expect(heard().last == "wait", "until they have finished")
        ears.onHeard?(.said("Only the red ones."))
        try await until { heard().last == "release" }
        #expect(heard() == ["start", "tell Put all the books back on the shelf.", "wait", "tell Only the red ones.", "release"])
    }
}
