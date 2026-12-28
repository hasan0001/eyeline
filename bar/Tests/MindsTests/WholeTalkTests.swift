import BarCore
import Foundation
import Testing

@testable import Minds

private let connector = ProcessInfo.processInfo.environment["EYELINE_MIND"]

/// The real talk and the real `eyeline-mind`, and behind it a made-up AI that wants to do three steps while somebody speaks:
/// `EYELINE_MIND=app/target/release/eyeline-mind swift test --filter WholeTalkTests`.
@MainActor @Suite(.timeLimit(.minutes(1))) struct WholeTalkTests {
    @Test(.enabled(if: connector != nil)) func nothingIsDoneWhileTheySpeak() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "whole-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let agent = folder.appending(path: "agent.py")
        try #"""
            #!/usr/bin/env python3
            import json, os, sys, threading, time

            here = os.path.dirname(os.path.abspath(__file__))
            lock, told, prompt, answers = threading.Lock(), 0, None, {}

            def log(what):
                with open(here + "/log", "a") as file: file.write(what + "\n")

            def send(message):
                with lock: print(json.dumps({"jsonrpc": "2.0", **message}), flush=True)

            def update(**what):
                send({"method": "session/update", "params": {"sessionId": "S", "update": what}})

            def work(mine):
                update(sessionUpdate="tool_call", toolCallId="c0", title="elements", name="eyeline_elements", kind="other", status="completed")
                time.sleep(0.8)
                for step in range(1, 4):
                    if prompt != mine: return
                    act = {"toolCallId": f"c{step}", "title": "act", "name": "eyeline_act", "kind": "other", "rawInput": {"actions": [{"type": "click"}]}}
                    options = [{"optionId": "once", "name": "Yes", "kind": "allow_once"}, {"optionId": "no", "name": "No", "kind": "reject_once"}]
                    log(f"wants step {step}")
                    send({"id": 100 + step, "method": "session/request_permission", "params": {"sessionId": "S", "toolCall": act, "options": options}})
                    while 100 + step not in answers: time.sleep(0.01)
                    if answers[100 + step] != "once": return log(f"drops step {step}")
                    log(f"does step {step}")
                    time.sleep(0.1)
                    update(sessionUpdate="tool_call_update", toolCallId=f"c{step}", status="completed")
                    time.sleep(0.5)

            for line in sys.stdin:
                message = json.loads(line)
                method, id = message.get("method"), message.get("id")
                if method == "initialize": send({"id": id, "result": {"protocolVersion": 1, "agentCapabilities": {}}})
                elif method == "session/new": send({"id": id, "result": {"sessionId": "S"}})
                elif method == "session/prompt":
                    prompt, told = id, told + 1
                    log(f"hears sentence {told}")
                    if told == 1: threading.Thread(target=work, args=(id,), daemon=True).start()
                elif method == "session/cancel":
                    send({"id": prompt, "result": {"stopReason": "cancelled"}})
                    prompt = None
                elif "result" in message: answers[id] = message["result"]["outcome"].get("optionId", "cancelled")
            """#.write(to: agent, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: agent.path)
        let mind = ProgramMind(
            program: URL(filePath: try #require(connector)), provider: "program:'\(agent.path)'", name: "agent", model: "",
            eyeline: URL(filePath: "/usr/bin/true"), folder: folder.appending(path: "work"),
            memory: Memory(folder: folder.appending(path: "memory")))
        let ears = NoEars(), talk = Conversation(ears: ears, voice: NoVoice(), mind: mind, screen: NoScreen(), name: "agent")
        func log() -> [String] {
            ((try? String(contentsOf: folder.appending(path: "log"), encoding: .utf8)) ?? "").split(separator: "\n").map(String.init)
        }
        func until(_ isSo: () -> Bool) async throws {
            for _ in 0..<1000 where !isSo() { try await Task.sleep(for: .milliseconds(10)) }
            try #require(isSo(), "\(log())")
        }

        talk.begin()
        defer { talk.quit() }
        try await until { talk.state.mode == .listening }
        ears.onHeard?(.said("Put all the books back on the shelf."))
        try await until { !talk.state.doing.isEmpty }
        for words in ["I have", "I have moved the first", "I have moved the first one myself."] {
            ears.onHeard?(.words(words))
            try await Task.sleep(for: .milliseconds(700))
        }
        #expect(log() == ["hears sentence 1", "wants step 1"], "and it does not get further")
        ears.onHeard?(.said("I have moved the first one myself."))
        try await until { log().contains("hears sentence 2") && log().contains("drops step 1") }
        try await Task.sleep(for: .milliseconds(300))
        #expect(!log().contains { $0.hasPrefix("does") }, "\(log())")
    }
}
